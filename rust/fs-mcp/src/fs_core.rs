//! Core filesystem tools with path sandboxing.
//!
//! The first six tools are a 1:1 port of `rust/mcp-core/src/filesystem.rs`
//! (same messages, encodings, glob semantics) so `core` toolset output is
//! contract-compatible with `mcp-core-rs`. Three additive helpers round out the
//! toolset: `create_directory`, `get_file_info`, `list_allowed_directories`.

use std::path::Path;

use serde_json::{json, Value};

use crate::config::Config;
use crate::sandbox::SafePath;

fn ensure_writable(config: &Config) -> Result<(), String> {
    if config.read_only {
        return Err("Server is in read-only mode".to_string());
    }
    Ok(())
}

pub fn read_file(path: &str, encoding: &str, config: &Config) -> Result<String, String> {
    let safe = SafePath::new(path, config)?;
    let p = &safe.path;
    if !p.exists() {
        return Err(format!("File not found: {path}"));
    }
    if !p.is_file() {
        return Err(format!("Not a file: {path}"));
    }
    check_size(p, config)?;
    let bytes = std::fs::read(p).map_err(|e| e.to_string())?;
    decode(&bytes, encoding)
}

pub fn write_file(
    path: &str,
    content: &str,
    encoding: &str,
    config: &Config,
) -> Result<String, String> {
    ensure_writable(config)?;
    let safe = SafePath::new(path, config)?;
    let p = &safe.path;
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let bytes = encode(content, encoding)?;
    std::fs::write(p, &bytes).map_err(|e| e.to_string())?;
    Ok(format!("Wrote {} bytes to {}", bytes.len(), p.display()))
}

pub fn list_directory(path: &str, show_hidden: bool, config: &Config) -> Result<Value, String> {
    let safe = SafePath::new(path, config)?;
    if !safe.path.is_dir() {
        return Err(format!("Not a directory: {path}"));
    }

    let mut items: Vec<Value> = Vec::new();
    for entry in std::fs::read_dir(&safe.path).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name().to_string_lossy().to_string();
        if !show_hidden && name.starts_with('.') {
            continue;
        }
        let md = entry.metadata().map_err(|e| e.to_string())?;
        let is_file = md.is_file();
        let kind = if md.is_dir() { "directory" } else { "file" };
        let size_bytes = if is_file { Some(md.len()) } else { None };
        let modified = md
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs_f64());
        items.push(json!({
            "name": name,
            "type": kind,
            "size_bytes": size_bytes,
            "modified": modified,
        }));
    }

    items.sort_by(|a, b| {
        let an = a["name"].as_str().unwrap_or_default();
        let bn = b["name"].as_str().unwrap_or_default();
        an.cmp(bn)
    });

    Ok(Value::Array(items))
}

pub fn search_files(
    directory: &str,
    pattern: &str,
    recursive: bool,
    max_results: usize,
    config: &Config,
) -> Result<Value, String> {
    let safe = SafePath::new(directory, config)?;
    if !safe.path.is_dir() {
        return Err(format!("Not a directory: {directory}"));
    }

    let dir = safe.path.to_string_lossy();
    let glob_pattern = if recursive {
        format!("{dir}/**/{pattern}")
    } else {
        format!("{dir}/{pattern}")
    };

    let mut results: Vec<Value> = Vec::new();
    for entry in glob::glob(&glob_pattern).map_err(|e| e.to_string())? {
        match entry {
            Ok(p) if p.is_file() => {
                results.push(Value::String(p.to_string_lossy().to_string()));
                if results.len() >= max_results {
                    break;
                }
            }
            Ok(_) => {}
            Err(_) => continue,
        }
    }

    Ok(Value::Array(results))
}

pub fn delete_file(path: &str, config: &Config) -> Result<String, String> {
    ensure_writable(config)?;
    let safe = SafePath::new(path, config)?;
    let p = &safe.path;
    if !p.exists() {
        return Err(format!("File not found: {path}"));
    }
    if !p.is_file() {
        return Err(format!("Not a file: {path}"));
    }
    std::fs::remove_file(p).map_err(|e| e.to_string())?;
    Ok(format!("Deleted: {}", p.display()))
}

pub fn move_file(source: &str, destination: &str, config: &Config) -> Result<String, String> {
    ensure_writable(config)?;
    let src = SafePath::new(source, config)?;
    let dst = SafePath::new(destination, config)?;
    if !src.path.exists() {
        return Err(format!("Source not found: {source}"));
    }
    if let Some(parent) = dst.path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::rename(&src.path, &dst.path).map_err(|e| e.to_string())?;
    Ok(format!(
        "Moved {} -> {}",
        src.path.display(),
        dst.path.display()
    ))
}

// ---------------------------------------------------------------------------
// Additive helpers (not present in mcp-core)
// ---------------------------------------------------------------------------

pub fn create_directory(path: &str, config: &Config) -> Result<String, String> {
    ensure_writable(config)?;
    let safe = SafePath::new(path, config)?;
    let p = &safe.path;
    if p.exists() {
        if p.is_dir() {
            return Ok(format!("Directory already exists: {}", p.display()));
        }
        return Err(format!("Path is not a directory: {path}"));
    }
    std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
    Ok(format!("Created directory: {}", p.display()))
}

pub fn get_file_info(path: &str, config: &Config) -> Result<Value, String> {
    let safe = SafePath::new(path, config)?;
    let p = &safe.path;
    if !p.exists() {
        return Err(format!("File not found: {path}"));
    }
    let md = std::fs::metadata(p).map_err(|e| e.to_string())?;
    let kind = if md.is_dir() { "directory" } else { "file" };
    let size_bytes = if md.is_file() { Some(md.len()) } else { None };
    let modified = md
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs_f64());
    Ok(json!({
        "path": p.to_string_lossy(),
        "name": p.file_name().map(|n| n.to_string_lossy().into_owned()),
        "type": kind,
        "size_bytes": size_bytes,
        "modified": modified,
    }))
}

pub fn list_allowed_directories(config: &Config) -> Value {
    let dirs: Vec<Value> = crate::sandbox::resolve_allowed(config)
        .iter()
        .map(|p| Value::String(p.to_string_lossy().into_owned()))
        .collect();
    Value::Array(dirs)
}

// ---------------------------------------------------------------------------
// Helpers (ported from rust/mcp-core/src/filesystem.rs)
// ---------------------------------------------------------------------------

fn check_size(path: &Path, config: &Config) -> Result<(), String> {
    if let Ok(md) = std::fs::metadata(path) {
        if md.is_file() && md.len() > config.max_file_size_bytes {
            let mb = 1024.0 * 1024.0;
            return Err(format!(
                "File too large: {:.1}MB (max {}MB)",
                md.len() as f64 / mb,
                config.max_file_size_bytes / (1024 * 1024)
            ));
        }
    }
    Ok(())
}

/// Resolve a Python-style codec name to an `encoding_rs` encoding.
fn resolve_encoding(name: &str) -> Option<&'static encoding_rs::Encoding> {
    match name.trim().to_ascii_lowercase().as_str() {
        "utf-8" | "utf8" => Some(encoding_rs::UTF_8),
        "latin-1" | "latin1" | "iso-8859-1" | "iso8859-1" | "cp1252" | "windows-1252" => {
            Some(encoding_rs::WINDOWS_1252)
        }
        "utf-16le" | "utf-16" => Some(encoding_rs::UTF_16LE),
        "utf-16be" => Some(encoding_rs::UTF_16BE),
        other => encoding_rs::Encoding::for_label(other.as_bytes()),
    }
}

/// Decode bytes into text, erroring on invalid input (like Python's codecs).
fn decode(bytes: &[u8], encoding: &str) -> Result<String, String> {
    let enc =
        resolve_encoding(encoding).ok_or_else(|| format!("Unsupported encoding: {encoding}"))?;
    let (text, _, had_errors) = enc.decode(bytes);
    if had_errors {
        return Err(format!("Could not decode bytes as {encoding}"));
    }
    Ok(text.into_owned())
}

fn encode(text: &str, encoding: &str) -> Result<Vec<u8>, String> {
    let enc =
        resolve_encoding(encoding).ok_or_else(|| format!("Unsupported encoding: {encoding}"))?;
    let (bytes, _, had_errors) = enc.encode(text);
    if had_errors {
        return Err(format!("Could not encode text as {encoding}"));
    }
    Ok(bytes.into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{path_str, test_config};

    #[test]
    fn write_and_read_roundtrip() {
        let (dir, cfg) = test_config("fs-core");
        let path = path_str(&dir.join("a.txt"));
        let msg = write_file(&path, "hello", "utf-8", &cfg).unwrap();
        assert!(msg.starts_with("Wrote 5 bytes to "));
        assert_eq!(read_file(&path, "utf-8", &cfg).unwrap(), "hello");
    }

    #[test]
    fn rejects_path_traversal_and_outside() {
        let (dir, cfg) = test_config("fs-core-sec");
        let path = format!("{}/../../etc/hostname", dir.display());
        assert!(read_file(&path, "utf-8", &cfg).is_err());
        assert!(read_file("/etc/hostname", "utf-8", &cfg).is_err());
    }

    #[test]
    fn enforces_max_file_size() {
        let (dir, mut cfg) = test_config("fs-core-size");
        cfg.max_file_size_bytes = 4;
        let path = dir.join("big.txt");
        std::fs::write(&path, "1234567890").unwrap();
        let err = read_file(&path_str(&path), "utf-8", &cfg).unwrap_err();
        assert!(err.contains("too large"));
    }

    #[test]
    fn list_directory_and_search() {
        let (dir, cfg) = test_config("fs-core-list");
        std::fs::write(dir.join("one.py"), "x").unwrap();
        std::fs::write(dir.join("two.txt"), "x").unwrap();
        std::fs::write(dir.join(".hidden"), "x").unwrap();
        std::fs::create_dir(dir.join("sub")).unwrap();
        std::fs::write(dir.join("sub/three.py"), "x").unwrap();
        let dir_s = path_str(&dir);

        let listing = list_directory(&dir_s, false, &cfg).unwrap();
        let names: Vec<&str> = listing
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|v| v["name"].as_str())
            .collect();
        assert_eq!(names, vec!["one.py", "sub", "two.txt"]);

        let with_hidden = list_directory(&dir_s, true, &cfg).unwrap();
        assert!(with_hidden
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["name"] == ".hidden"));

        let found = search_files(&dir_s, "*.py", true, 50, &cfg).unwrap();
        let paths: Vec<String> = found
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect();
        assert_eq!(paths.len(), 2);
        assert!(paths.iter().any(|p| p.ends_with("one.py")));
        assert!(paths.iter().any(|p| p.ends_with("sub/three.py")));

        let flat = search_files(&dir_s, "*.py", false, 50, &cfg).unwrap();
        assert_eq!(flat.as_array().unwrap().len(), 1);
    }

    #[test]
    fn delete_and_move() {
        let (dir, cfg) = test_config("fs-core-move");
        let src = dir.join("src.txt");
        let dst = dir.join("dst.txt");
        std::fs::write(&src, "data").unwrap();
        let src_s = path_str(&src);
        let dst_s = path_str(&dst);
        move_file(&src_s, &dst_s, &cfg).unwrap();
        assert!(dst.exists() && !src.exists());
        delete_file(&dst_s, &cfg).unwrap();
        assert!(!dst.exists());
        assert!(delete_file(&dst_s, &cfg)
            .unwrap_err()
            .starts_with("File not found:"));
    }

    #[test]
    fn encodings_roundtrip_and_errors() {
        let (dir, cfg) = test_config("fs-core-enc");
        let path = path_str(&dir.join("l.txt"));
        write_file(&path, "café", "latin-1", &cfg).unwrap();
        assert_eq!(read_file(&path, "latin-1", &cfg).unwrap(), "café");

        let bad = dir.join("x.txt");
        std::fs::write(&bad, "abc").unwrap();
        assert!(read_file(&path_str(&bad), "not-a-real-codec", &cfg).is_err());
    }

    #[test]
    fn create_directory_and_get_file_info() {
        let (dir, cfg) = test_config("fs-core-add");
        let nested = dir.join("a/b");
        let msg = create_directory(&path_str(&nested), &cfg).unwrap();
        assert!(msg.starts_with("Created directory: "));
        assert!(nested.is_dir());

        let again = create_directory(&path_str(&nested), &cfg).unwrap();
        assert!(again.starts_with("Directory already exists: "));

        let file = dir.join("f.txt");
        std::fs::write(&file, "12345").unwrap();
        let err = create_directory(&path_str(&file), &cfg).unwrap_err();
        assert!(err.starts_with("Path is not a directory:"));

        let info = get_file_info(&path_str(&file), &cfg).unwrap();
        assert_eq!(info["type"], "file");
        assert_eq!(info["size_bytes"], 5);
        assert_eq!(info["name"], "f.txt");
        assert!(info["modified"].as_f64().is_some());

        let dir_info = get_file_info(&path_str(&dir), &cfg).unwrap();
        assert_eq!(dir_info["type"], "directory");
        assert!(dir_info["size_bytes"].is_null());

        assert!(get_file_info(&path_str(&dir.join("nope")), &cfg)
            .unwrap_err()
            .starts_with("File not found:"));
    }

    #[test]
    fn lists_allowed_directories_resolved() {
        let (dir, cfg) = test_config("fs-core-allowed");
        let dirs = list_allowed_directories(&cfg);
        assert_eq!(dirs, json!([path_str(&dir)]));
    }

    #[test]
    fn read_only_blocks_core_mutations() {
        let (dir, mut cfg) = test_config("fs-core-ro");
        cfg.read_only = true;
        let target = path_str(&dir.join("x.txt"));
        assert_eq!(
            write_file(&target, "x", "utf-8", &cfg).unwrap_err(),
            "Server is in read-only mode"
        );
        assert_eq!(
            create_directory(&path_str(&dir.join("d")), &cfg).unwrap_err(),
            "Server is in read-only mode"
        );
        std::fs::write(dir.join("exists.txt"), "x").unwrap();
        assert_eq!(
            delete_file(&path_str(&dir.join("exists.txt")), &cfg).unwrap_err(),
            "Server is in read-only mode"
        );
        assert_eq!(
            move_file(
                &path_str(&dir.join("exists.txt")),
                &path_str(&dir.join("y.txt")),
                &cfg
            )
            .unwrap_err(),
            "Server is in read-only mode"
        );
    }
}
