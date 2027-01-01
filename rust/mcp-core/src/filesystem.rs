//! Filesystem tools with path sandboxing. Mirrors `servers/core/filesystem.py`.

use std::path::Path;

use serde_json::{json, Value};

use crate::config::Config;
use crate::security::SafePath;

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
    use crate::config::Config;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    fn test_config() -> (PathBuf, Config) {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("mcp-core-rs-test-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let config = Config {
            mcp_root: dir.clone(),
            allowed_directories: vec![dir.clone()],
            max_file_size_bytes: 10 * 1024 * 1024,
            git_timeout_seconds: 15,
            read_only: false,
            hindsight_url: None,
            hindsight_enabled: false,
            hindsight_timeout_seconds: 5.0,
        };
        (dir, config)
    }

    #[test]
    fn write_and_read_roundtrip() {
        let (dir, cfg) = test_config();
        let path = dir.join("a.txt").to_string_lossy().to_string();
        assert!(write_file(&path, "hello", "utf-8", &cfg)
            .unwrap()
            .contains("Wrote"));
        assert_eq!(read_file(&path, "utf-8", &cfg).unwrap(), "hello");
    }

    #[test]
    fn rejects_path_traversal() {
        let (dir, cfg) = test_config();
        let path = format!("{}/../../etc/hostname", dir.to_string_lossy());
        assert!(read_file(&path, "utf-8", &cfg).is_err());
    }

    #[test]
    fn rejects_path_outside_allowed() {
        let (_dir, cfg) = test_config();
        assert!(read_file("/etc/hostname", "utf-8", &cfg).is_err());
    }

    #[test]
    fn enforces_max_file_size() {
        let (dir, mut cfg) = test_config();
        cfg.max_file_size_bytes = 4;
        let path = dir.join("big.txt");
        std::fs::write(&path, "1234567890").unwrap();
        let s = path.to_string_lossy().to_string();
        assert!(read_file(&s, "utf-8", &cfg)
            .unwrap_err()
            .contains("too large"));
    }

    #[test]
    fn list_directory_and_search() {
        let (dir, cfg) = test_config();
        std::fs::write(dir.join("one.py"), "x").unwrap();
        std::fs::write(dir.join("two.txt"), "x").unwrap();
        std::fs::create_dir(dir.join("sub")).unwrap();
        let dir_s = dir.to_string_lossy().to_string();

        let listing = list_directory(&dir_s, false, &cfg).unwrap();
        let names: Vec<&str> = listing
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|v| v["name"].as_str())
            .collect();
        assert!(names.contains(&"one.py"));
        assert!(names.contains(&"two.txt"));
        assert!(names.contains(&"sub"));

        let found = search_files(&dir_s, "*.py", true, 50, &cfg).unwrap();
        let arr = found.as_array().unwrap();
        assert_eq!(arr.len(), 1);
        assert!(arr[0].as_str().unwrap().ends_with("one.py"));
    }

    #[test]
    fn delete_and_move() {
        let (dir, cfg) = test_config();
        let src = dir.join("src.txt");
        let dst = dir.join("dst.txt");
        std::fs::write(&src, "data").unwrap();
        let src_s = src.to_string_lossy().to_string();
        let dst_s = dst.to_string_lossy().to_string();
        move_file(&src_s, &dst_s, &cfg).unwrap();
        assert!(dst.exists() && !src.exists());
        delete_file(&dst_s, &cfg).unwrap();
        assert!(!dst.exists());
    }

    #[test]
    fn latin1_roundtrip() {
        let (dir, cfg) = test_config();
        let path = dir.join("l.txt").to_string_lossy().to_string();
        write_file(&path, "café", "latin-1", &cfg).unwrap();
        assert_eq!(read_file(&path, "latin-1", &cfg).unwrap(), "café");
    }

    #[test]
    fn unsupported_encoding_errors() {
        let (dir, cfg) = test_config();
        let path = dir.join("x.txt");
        std::fs::write(&path, "abc").unwrap();
        assert!(read_file(&path.to_string_lossy(), "not-a-real-codec", &cfg).is_err());
    }
}
