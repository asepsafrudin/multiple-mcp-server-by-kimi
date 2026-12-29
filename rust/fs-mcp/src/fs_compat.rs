//! `compat` toolset implementation: 24 tools mirroring the upstream
//! `rust-mcp-filesystem` surface (names, required params, property names) on
//! top of our sandbox.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command as StdCommand;

use regex::RegexBuilder;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::config::Config;
use crate::engine::{
    self, compile_glob, display_rel, iter_files, looks_binary, matches_glob, python_splitlines,
    Fnmatch,
};
use crate::fs_core;
use crate::sandbox::SafePath;
use crate::zip_min;

fn ensure_writable(config: &Config) -> Result<(), String> {
    if config.read_only {
        return Err("Server is in read-only mode".to_string());
    }
    Ok(())
}

fn size_bounds(min_bytes: Option<i64>, max_bytes: Option<i64>) -> (u64, Option<u64>) {
    let min = min_bytes.filter(|v| *v > 0).map(|v| v as u64).unwrap_or(0);
    let max = max_bytes.filter(|v| *v >= 0).map(|v| v as u64);
    (min, max)
}

fn build_excludes(patterns: Option<&[String]>) -> Vec<Fnmatch> {
    patterns
        .unwrap_or(&[])
        .iter()
        .filter(|p| !p.is_empty() && *p != "*")
        .map(|p| Fnmatch::new(p))
        .collect()
}

fn is_excluded(excludes: &[Fnmatch], rel: &str, name: &str) -> bool {
    excludes
        .iter()
        .any(|ex| ex.matches(rel) || ex.matches(name))
}

// ---------------------------------------------------------------------------
// Text reads
// ---------------------------------------------------------------------------

pub fn read_text_file(config: &Config, path: &str) -> Result<String, String> {
    fs_core::read_file(path, "utf-8", config)
}

pub fn read_multiple_text_files(config: &Config, paths: &[String]) -> Result<Value, String> {
    let mut out = Vec::new();
    for path in paths {
        match fs_core::read_file(path, "utf-8", config) {
            Ok(content) => out.push(json!({"path": path, "content": content})),
            Err(err) => out.push(json!({"path": path, "error": err})),
        }
    }
    Ok(Value::Array(out))
}

fn read_lines_for(config: &Config, path: &str) -> Result<(PathBuf, Vec<String>), String> {
    let safe = SafePath::new(path, config)?;
    let p = &safe.path;
    if !p.exists() {
        return Err(format!("File not found: {path}"));
    }
    if !p.is_file() {
        return Err(format!("Not a file: {path}"));
    }
    let md = std::fs::metadata(p).map_err(|e| e.to_string())?;
    if md.len() > config.max_file_size_bytes {
        let mb = 1024.0 * 1024.0;
        return Err(format!(
            "File too large: {:.1}MB (max {}MB)",
            md.len() as f64 / mb,
            config.max_file_size_bytes / (1024 * 1024)
        ));
    }
    let data = std::fs::read(p).map_err(|e| e.to_string())?;
    if looks_binary(&data) {
        return Err("Binary file is not supported".to_string());
    }
    let text = String::from_utf8_lossy(&data).into_owned();
    Ok((safe.path, python_splitlines(&text)))
}

pub fn head_file(config: &Config, path: &str, lines: i64) -> Result<String, String> {
    let (_path, all) = read_lines_for(config, path)?;
    let n = lines.max(0) as usize;
    Ok(all.iter().take(n).cloned().collect::<Vec<_>>().join("\n"))
}

pub fn tail_file(config: &Config, path: &str, lines: i64) -> Result<String, String> {
    let (_path, all) = read_lines_for(config, path)?;
    let n = lines.max(0) as usize;
    let start = all.len().saturating_sub(n);
    Ok(all[start..].join("\n"))
}

pub fn read_file_lines(
    config: &Config,
    path: &str,
    offset: i64,
    limit: Option<i64>,
) -> Result<String, String> {
    let (_path, all) = read_lines_for(config, path)?;
    let skip = offset.max(0) as usize;
    if skip >= all.len() {
        return Ok(String::new());
    }
    let take = match limit {
        Some(l) if l >= 0 => l as usize,
        _ => all.len() - skip,
    };
    let end = (skip + take).min(all.len());
    Ok(all[skip..end].join("\n"))
}

// ---------------------------------------------------------------------------
// Media
// ---------------------------------------------------------------------------

fn b64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn mime_for(path: &Path) -> &'static str {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        "json" => "application/json",
        "txt" => "text/plain",
        "md" => "text/markdown",
        "csv" => "text/csv",
        "html" | "htm" => "text/html",
        "xml" => "application/xml",
        "zip" => "application/zip",
        _ => "application/octet-stream",
    }
}

pub fn read_media_file(
    config: &Config,
    path: &str,
    max_bytes: Option<i64>,
) -> Result<Value, String> {
    let safe = SafePath::new(path, config)?;
    let p = &safe.path;
    if !p.exists() {
        return Err(format!("File not found: {path}"));
    }
    if !p.is_file() {
        return Err(format!("Not a file: {path}"));
    }
    let md = std::fs::metadata(p).map_err(|e| e.to_string())?;
    let limit = max_bytes
        .filter(|v| *v >= 0)
        .map(|v| v as u64)
        .unwrap_or(config.max_file_size_bytes);
    if md.len() > limit {
        return Err(format!(
            "File too large ({} bytes > limit {} bytes)",
            md.len(),
            limit
        ));
    }
    let data = std::fs::read(p).map_err(|e| e.to_string())?;
    Ok(json!({
        "path": p.to_string_lossy(),
        "size_bytes": data.len(),
        "mime": mime_for(p),
        "base64": b64_encode(&data),
    }))
}

pub fn read_multiple_media_files(
    config: &Config,
    paths: &[String],
    max_bytes: Option<i64>,
) -> Result<Value, String> {
    let mut out = Vec::new();
    for path in paths {
        match read_media_file(config, path, max_bytes) {
            Ok(value) => out.push(value),
            Err(err) => out.push(json!({"path": path, "error": err})),
        }
    }
    Ok(Value::Array(out))
}

// ---------------------------------------------------------------------------
// Directory helpers
// ---------------------------------------------------------------------------

pub fn list_directory(config: &Config, path: &str) -> Result<Value, String> {
    fs_core::list_directory(path, false, config)
}

pub fn directory_tree(
    config: &Config,
    path: &str,
    max_depth: Option<i64>,
) -> Result<Value, String> {
    engine::tree::tree(config, path, None, max_depth.unwrap_or(5), false, 5000)
}

// ---------------------------------------------------------------------------
// edit_file
// ---------------------------------------------------------------------------

pub fn edit_file(
    config: &Config,
    path: &str,
    edits: &[(String, String)],
    dry_run: bool,
) -> Result<Value, String> {
    if !dry_run {
        ensure_writable(config)?;
    }
    let safe = SafePath::new(path, config)?;
    let p = &safe.path;
    if !p.exists() {
        return Err(format!("File not found: {path}"));
    }
    if !p.is_file() {
        return Err(format!("Not a file: {path}"));
    }
    let data = std::fs::read(p).map_err(|e| e.to_string())?;
    let original = engine::decode(&data, false)?;
    let mut current = original.clone();
    let mut applied = Vec::new();
    for (idx, (old_text, new_text)) in edits.iter().enumerate() {
        if old_text.is_empty() {
            return Err(format!("Edit {}: oldText must not be empty", idx + 1));
        }
        if !current.contains(old_text.as_str()) {
            return Err(format!("Edit {}: oldText not found in file", idx + 1));
        }
        current = current.replacen(old_text.as_str(), new_text, 1);
        applied.push(json!({"index": idx, "replacements": 1}));
    }
    if !dry_run {
        engine::write::atomic_write(p, &current)?;
    }
    Ok(json!({
        "status": "ok",
        "path": p.to_string_lossy(),
        "dry_run": dry_run,
        "edits_applied": edits.len(),
        "edits": applied,
        "lines_before": python_splitlines(&original).len(),
        "lines_after": python_splitlines(&current).len(),
    }))
}

// ---------------------------------------------------------------------------
// search_files / search_files_content
// ---------------------------------------------------------------------------

pub fn search_files(
    config: &Config,
    path: &str,
    pattern: &str,
    exclude_patterns: Option<&[String]>,
    min_bytes: Option<i64>,
    max_bytes: Option<i64>,
) -> Result<Value, String> {
    let base = SafePath::new(path, config)?.path;
    if !base.exists() {
        return Err(format!("Path not found: {}", base.display()));
    }
    let pattern_glob = compile_glob(pattern);
    let excludes = build_excludes(exclude_patterns);
    let (min_b, max_b) = size_bounds(min_bytes, max_bytes);
    let mut out: Vec<Value> = Vec::new();

    for candidate in iter_files(&base, false) {
        let name = candidate
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let rel = display_rel(&base, &candidate, &name);
        if !matches_glob(&pattern_glob, &rel, &name) {
            continue;
        }
        if is_excluded(&excludes, &rel, &name) {
            continue;
        }
        let Ok(md) = std::fs::metadata(&candidate) else {
            continue;
        };
        if md.len() < min_b {
            continue;
        }
        if let Some(maxb) = max_b {
            if md.len() > maxb {
                continue;
            }
        }
        out.push(Value::String(candidate.to_string_lossy().into_owned()));
    }
    Ok(Value::Array(out))
}

#[allow(clippy::too_many_arguments)]
pub fn search_files_content(
    config: &Config,
    path: &str,
    pattern: &str,
    query: &str,
    exclude_patterns: Option<&[String]>,
    is_regex: Option<bool>,
    min_bytes: Option<i64>,
    max_bytes: Option<i64>,
) -> Result<Value, String> {
    let base = SafePath::new(path, config)?.path;
    if !base.exists() {
        return Err(format!("Path not found: {}", base.display()));
    }
    let pattern_glob = compile_glob(pattern);
    let excludes = build_excludes(exclude_patterns);
    let (min_b, max_b) = size_bounds(min_bytes, max_bytes);
    let matcher: Box<dyn Fn(&str) -> bool> = if is_regex.unwrap_or(false) {
        let re = RegexBuilder::new(query)
            .build()
            .map_err(|e| format!("Invalid regex: {e}"))?;
        Box::new(move |line: &str| re.is_match(line))
    } else {
        let needle = query.to_string();
        Box::new(move |line: &str| line.contains(&needle))
    };

    let mut matches: Vec<Value> = Vec::new();
    let mut truncated = false;
    for candidate in iter_files(&base, false) {
        let name = candidate
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let rel = display_rel(&base, &candidate, &name);
        if !matches_glob(&pattern_glob, &rel, &name) {
            continue;
        }
        if is_excluded(&excludes, &rel, &name) {
            continue;
        }
        let Ok(md) = std::fs::metadata(&candidate) else {
            continue;
        };
        if md.len() < min_b || max_b.is_some_and(|maxb| md.len() > maxb) {
            continue;
        }
        let Ok(data) = std::fs::read(&candidate) else {
            continue;
        };
        if looks_binary(&data) {
            continue;
        }
        let text = String::from_utf8_lossy(&data);
        for (idx, line) in python_splitlines(&text).iter().enumerate() {
            if matcher(line) {
                if matches.len() >= 1000 {
                    truncated = true;
                    break;
                }
                let snippet: String = line.chars().take(300).collect();
                matches.push(json!({"file": rel, "line": idx + 1, "text": snippet}));
            }
        }
        if truncated {
            break;
        }
    }
    Ok(json!({
        "status": "ok",
        "matches": matches,
        "match_count": matches.len(),
        "truncated": truncated,
    }))
}

// ---------------------------------------------------------------------------
// Directory analysis
// ---------------------------------------------------------------------------

pub fn find_empty_directories(
    config: &Config,
    path: &str,
    exclude_patterns: Option<&[String]>,
    output_format: Option<&str>,
) -> Result<String, String> {
    let base = SafePath::new(path, config)?.path;
    if !base.is_dir() {
        return Err(format!("Not a directory: {path}"));
    }
    let excludes = build_excludes(exclude_patterns);
    let mut empty: Vec<String> = Vec::new();
    collect_empty_dirs(&base, &base, &excludes, &mut empty);
    empty.sort();
    if output_format == Some("json") {
        let values: Vec<Value> = empty.into_iter().map(Value::String).collect();
        Ok(Value::Array(values).to_string())
    } else {
        Ok(empty.join("\n"))
    }
}

fn collect_empty_dirs(base: &Path, dir: &Path, excludes: &[Fnmatch], out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut children: Vec<PathBuf> = Vec::new();
    let mut count = 0usize;
    for entry in entries.flatten() {
        count += 1;
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_dir() && !ft.is_symlink() {
            children.push(entry.path());
        }
    }
    if count == 0 {
        out.push(dir.to_string_lossy().into_owned());
        return;
    }
    for child in children {
        let name = child
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let rel = display_rel(base, &child, &name);
        if is_excluded(excludes, &rel, &name) {
            continue;
        }
        collect_empty_dirs(base, &child, excludes, out);
    }
}

fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0usize;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.2} {}", UNITS[unit])
    }
}

pub fn calculate_directory_size(
    config: &Config,
    root_path: &str,
    output_format: Option<&str>,
) -> Result<String, String> {
    let base = SafePath::new(root_path, config)?.path;
    if !base.is_dir() {
        return Err(format!("Not a directory: {root_path}"));
    }
    let total = dir_total_bytes(&base)?;
    if output_format == Some("bytes") {
        Ok(format!("{total}"))
    } else {
        Ok(human_size(total))
    }
}

fn dir_total_bytes(dir: &Path) -> Result<u64, String> {
    let mut total = 0u64;
    let entries = std::fs::read_dir(dir).map_err(|e| e.to_string())?;
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            total += dir_total_bytes(&entry.path())?;
        } else if ft.is_file() {
            if let Ok(md) = entry.metadata() {
                total += md.len();
            }
        }
    }
    Ok(total)
}

#[allow(clippy::too_many_arguments)]
pub fn find_duplicate_files(
    config: &Config,
    root_path: &str,
    pattern: Option<&str>,
    min_bytes: Option<i64>,
    max_bytes: Option<i64>,
    exclude_patterns: Option<&[String]>,
    output_format: Option<&str>,
) -> Result<String, String> {
    let base = SafePath::new(root_path, config)?.path;
    if !base.is_dir() {
        return Err(format!("Not a directory: {root_path}"));
    }
    let pattern_glob = compile_glob(pattern.unwrap_or("*"));
    let excludes = build_excludes(exclude_patterns);
    let (min_b, max_b) = size_bounds(min_bytes.or(Some(1)), max_bytes);

    let mut by_size: HashMap<u64, Vec<PathBuf>> = HashMap::new();
    for candidate in iter_files(&base, false) {
        let name = candidate
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let rel = display_rel(&base, &candidate, &name);
        if !matches_glob(&pattern_glob, &rel, &name) || is_excluded(&excludes, &rel, &name) {
            continue;
        }
        let Ok(md) = std::fs::metadata(&candidate) else {
            continue;
        };
        let size = md.len();
        if size < min_b || max_b.is_some_and(|maxb| size > maxb) {
            continue;
        }
        by_size.entry(size).or_default().push(candidate);
    }

    let mut groups: Vec<Vec<String>> = Vec::new();
    for (_size, paths) in by_size {
        if paths.len() < 2 {
            continue;
        }
        let mut by_hash: HashMap<String, Vec<String>> = HashMap::new();
        for p in paths {
            let Ok(data) = std::fs::read(&p) else {
                continue;
            };
            let digest = format!("{:x}", Sha256::digest(&data));
            by_hash
                .entry(digest)
                .or_default()
                .push(p.to_string_lossy().into_owned());
        }
        for (_digest, mut group) in by_hash {
            if group.len() >= 2 {
                group.sort();
                groups.push(group);
            }
        }
    }
    groups.sort();

    if output_format == Some("json") {
        let values: Vec<Value> = groups
            .iter()
            .map(|g| Value::Array(g.iter().cloned().map(Value::String).collect()))
            .collect();
        Ok(json!({"groups": values, "group_count": groups.len()}).to_string())
    } else if groups.is_empty() {
        Ok("No duplicate files found.".to_string())
    } else {
        let rendered: Vec<String> = groups.iter().map(|g| g.join("\n")).collect();
        Ok(rendered.join("\n\n"))
    }
}

// ---------------------------------------------------------------------------
// Zip tools
// ---------------------------------------------------------------------------

pub fn zip_files(
    config: &Config,
    input_files: &[String],
    target_zip_file: &str,
) -> Result<Value, String> {
    ensure_writable(config)?;
    if input_files.is_empty() {
        return Err("input_files must not be empty".to_string());
    }
    let target = SafePath::new(target_zip_file, config)?.path;
    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    for input in input_files {
        let src = SafePath::new(input, config)?.path;
        if !src.is_file() {
            return Err(format!("Not a file: {input}"));
        }
        let name = src
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .ok_or_else(|| format!("Invalid file name: {input}"))?;
        if entries.iter().any(|(existing, _)| existing == &name) {
            return Err(format!("Duplicate entry name in zip: {name}"));
        }
        let data = std::fs::read(&src).map_err(|e| e.to_string())?;
        entries.push((name, data));
    }
    write_zip(&target, &entries)?;
    Ok(json!({
        "status": "ok",
        "target_zip_file": target.to_string_lossy(),
        "entries": entries.len(),
    }))
}

pub fn zip_directory(
    config: &Config,
    input_directory: &str,
    target_zip_file: &str,
    pattern: Option<&str>,
) -> Result<Value, String> {
    ensure_writable(config)?;
    let base = SafePath::new(input_directory, config)?.path;
    if !base.is_dir() {
        return Err(format!("Not a directory: {input_directory}"));
    }
    let target = SafePath::new(target_zip_file, config)?.path;
    let matcher = match pattern {
        None => None,
        Some(p) if p.is_empty() || p == "*" || p == "**/*" || p == "**" || p == "**/*.*" => None,
        Some(p) => Some(Fnmatch::new(p)),
    };

    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    for candidate in iter_files(&base, true) {
        if candidate == target {
            continue;
        }
        let name = candidate
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let rel = display_rel(&base, &candidate, &name);
        if let Some(m) = &matcher {
            if !(m.matches(&rel) || m.matches(&name)) {
                continue;
            }
        }
        let data = std::fs::read(&candidate).map_err(|e| e.to_string())?;
        entries.push((rel, data));
    }
    write_zip(&target, &entries)?;
    Ok(json!({
        "status": "ok",
        "target_zip_file": target.to_string_lossy(),
        "entries": entries.len(),
    }))
}

fn write_zip(target: &Path, entries: &[(String, Vec<u8>)]) -> Result<(), String> {
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let bytes = zip_min::build_stored_zip(entries);
    std::fs::write(target, bytes).map_err(|e| e.to_string())
}

pub fn unzip_file(config: &Config, zip_file: &str, target_path: &str) -> Result<Value, String> {
    ensure_writable(config)?;
    let zip_path = SafePath::new(zip_file, config)?.path;
    if !zip_path.is_file() {
        return Err(format!("File not found: {zip_file}"));
    }
    let data = std::fs::read(&zip_path).map_err(|e| e.to_string())?;
    let target = SafePath::new(target_path, config)?.path;
    std::fs::create_dir_all(&target).map_err(|e| e.to_string())?;

    let entries = zip_min::list_entries(&data)?;
    for entry in &entries {
        zip_min::validate_entry_name(&entry.name)?;
    }
    let file_entries = entries.iter().filter(|e| !e.name.ends_with('/')).count();

    match zip_min::extract_stored_zip(&data, &target) {
        Ok(written) => Ok(json!({
            "status": "ok",
            "target_path": target.to_string_lossy(),
            "entries": written,
        })),
        Err(err) if err.starts_with("ENTRY_NOT_STORED") => {
            // Compressed entries: delegate to the system `unzip` after name validation.
            let output = StdCommand::new("unzip")
                .arg("-o")
                .arg("-q")
                .arg(&zip_path)
                .arg("-d")
                .arg(&target)
                .output();
            match output {
                Ok(out) if out.status.success() => Ok(json!({
                    "status": "ok",
                    "target_path": target.to_string_lossy(),
                    "entries": file_entries,
                })),
                Ok(out) => {
                    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                    Err(format!(
                        "unzip failed ({}): {stderr}",
                        out.status.code().unwrap_or(-1)
                    ))
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    Err("unzip executable not found for compressed entries".to_string())
                }
                Err(e) => Err(e.to_string()),
            }
        }
        Err(err) => Err(err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{path_str, test_config, test_config_with_file};

    #[test]
    fn multiple_text_files_and_partial_errors() {
        let (dir, cfg, _f) = test_config_with_file("compat-multi", "a.txt", "hello");
        let paths = vec![
            path_str(&dir.join("a.txt")),
            path_str(&dir.join("missing.txt")),
        ];
        let value = read_multiple_text_files(&cfg, &paths).unwrap();
        let arr = value.as_array().unwrap();
        assert_eq!(arr[0]["content"], "hello");
        assert!(arr[1]["error"]
            .as_str()
            .unwrap()
            .starts_with("File not found:"));
    }

    #[test]
    fn head_tail_and_line_ranges() {
        let (_dir, cfg, file) = test_config_with_file("compat-lines", "a.txt", "1\n2\n3\n4\n5\n");
        let p = path_str(&file);
        assert_eq!(head_file(&cfg, &p, 2).unwrap(), "1\n2");
        assert_eq!(tail_file(&cfg, &p, 2).unwrap(), "4\n5");
        assert_eq!(read_file_lines(&cfg, &p, 1, Some(2)).unwrap(), "2\n3");
        assert_eq!(read_file_lines(&cfg, &p, 3, None).unwrap(), "4\n5");
        assert_eq!(read_file_lines(&cfg, &p, 99, None).unwrap(), "");
    }

    #[test]
    fn media_base64() {
        let (dir, cfg) = test_config("compat-media");
        std::fs::write(dir.join("img.png"), b"hi").unwrap();
        let value = read_media_file(&cfg, &path_str(&dir.join("img.png")), None).unwrap();
        assert_eq!(value["base64"], "aGk=");
        assert_eq!(value["mime"], "image/png");
        assert_eq!(value["size_bytes"], 2);

        let multi = read_multiple_media_files(
            &cfg,
            &[
                path_str(&dir.join("img.png")),
                path_str(&dir.join("nope.png")),
            ],
            None,
        )
        .unwrap();
        assert_eq!(multi.as_array().unwrap().len(), 2);
        assert!(multi[1]["error"].is_string());
    }

    #[test]
    fn edit_file_dry_run_and_real() {
        let (_dir, cfg, file) = test_config_with_file("compat-edit", "a.txt", "one\ntwo\nthree\n");
        let p = path_str(&file);
        let edits = vec![
            ("one".to_string(), "ONE".to_string()),
            ("three".to_string(), "THREE".to_string()),
        ];
        let dry = edit_file(&cfg, &p, &edits, true).unwrap();
        assert_eq!(dry["dry_run"], true);
        assert_eq!(dry["edits_applied"], 2);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "one\ntwo\nthree\n");

        edit_file(&cfg, &p, &edits, false).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "ONE\ntwo\nTHREE\n");

        let err = edit_file(&cfg, &p, &[("nope".into(), "x".into())], false).unwrap_err();
        assert!(err.contains("oldText not found"));
    }

    #[test]
    fn search_files_filters() {
        let (dir, cfg) = test_config("compat-search");
        std::fs::write(dir.join("big.py"), "x".repeat(100)).unwrap();
        std::fs::write(dir.join("small.py"), "x").unwrap();
        std::fs::write(dir.join("skip.py"), "y".repeat(50)).unwrap();
        std::fs::write(dir.join("note.txt"), "z").unwrap();

        let all = search_files(&cfg, &path_str(&dir), "*.py", None, None, None).unwrap();
        assert_eq!(all.as_array().unwrap().len(), 3);

        let excluded = search_files(
            &cfg,
            &path_str(&dir),
            "*.py",
            Some(&["skip.py".to_string()]),
            None,
            None,
        )
        .unwrap();
        assert_eq!(excluded.as_array().unwrap().len(), 2);

        let sized = search_files(&cfg, &path_str(&dir), "*.py", None, Some(10), Some(90)).unwrap();
        let paths: Vec<String> = sized
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect();
        assert_eq!(paths.len(), 1);
        assert!(paths[0].ends_with("skip.py"));
    }

    #[test]
    fn search_files_content_literal_and_regex() {
        let (dir, cfg) = test_config("compat-content");
        std::fs::write(dir.join("a.rs"), "fn main() {}\n// TODO: fix\n").unwrap();
        std::fs::write(dir.join("b.txt"), "TODO later\n").unwrap();

        let literal = search_files_content(
            &cfg,
            &path_str(&dir),
            "*.rs",
            "TODO",
            None,
            None,
            None,
            None,
        )
        .unwrap();
        assert_eq!(literal["match_count"], 1);
        assert_eq!(literal["matches"][0]["file"], "a.rs");
        assert_eq!(literal["matches"][0]["line"], 2);

        let regex = search_files_content(
            &cfg,
            &path_str(&dir),
            "*.rs",
            r"fn\s+main",
            None,
            Some(true),
            None,
            None,
        )
        .unwrap();
        assert_eq!(regex["match_count"], 1);
        assert_eq!(regex["matches"][0]["line"], 1);
    }

    #[test]
    fn empty_dirs_size_and_duplicates() {
        let (dir, cfg) = test_config("compat-dirs");
        std::fs::create_dir_all(dir.join("empty")).unwrap();
        std::fs::create_dir_all(dir.join("nested/emptychild")).unwrap();
        std::fs::write(dir.join("a.txt"), "same").unwrap();
        std::fs::write(dir.join("nested/b.txt"), "same").unwrap();
        std::fs::write(dir.join("c.txt"), "diff").unwrap();

        let empty_json = find_empty_directories(&cfg, &path_str(&dir), None, Some("json")).unwrap();
        let empty: Vec<String> = serde_json::from_str(&empty_json).unwrap();
        assert_eq!(empty.len(), 2);
        assert!(empty.iter().any(|p| p.ends_with("empty")));
        assert!(empty.iter().any(|p| p.ends_with("emptychild")));

        let text = find_empty_directories(&cfg, &path_str(&dir), None, None).unwrap();
        assert!(text.lines().count() == 2);

        let bytes = calculate_directory_size(&cfg, &path_str(&dir), Some("bytes")).unwrap();
        assert_eq!(bytes, "12"); // same(4)+same(4)+diff(4)
        let human = calculate_directory_size(&cfg, &path_str(&dir), None).unwrap();
        assert_eq!(human, "12 B");

        let dup_json =
            find_duplicate_files(&cfg, &path_str(&dir), None, None, None, None, Some("json"))
                .unwrap();
        let parsed: Value = serde_json::from_str(&dup_json).unwrap();
        assert_eq!(parsed["group_count"], 1);
        assert_eq!(parsed["groups"][0].as_array().unwrap().len(), 2);

        let dup_text =
            find_duplicate_files(&cfg, &path_str(&dir), None, None, None, None, None).unwrap();
        assert!(dup_text.contains("a.txt") && dup_text.contains("nested/b.txt"));
    }

    #[test]
    fn zip_roundtrip_and_zip_slip_rejected() {
        let (dir, cfg) = test_config("compat-zip");
        std::fs::write(dir.join("x.txt"), "hello").unwrap();
        std::fs::write(dir.join("y.txt"), "world").unwrap();
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("sub/z.txt"), "deep").unwrap();

        let z1 = path_str(&dir.join("files.zip"));
        let value = zip_files(
            &cfg,
            &[path_str(&dir.join("x.txt")), path_str(&dir.join("y.txt"))],
            &z1,
        )
        .unwrap();
        assert_eq!(value["entries"], 2);
        assert!(Path::new(&z1).is_file());

        let out1 = path_str(&dir.join("out1"));
        let extracted = unzip_file(&cfg, &z1, &out1).unwrap();
        assert_eq!(extracted["entries"], 2);
        assert_eq!(
            std::fs::read_to_string(dir.join("out1/x.txt")).unwrap(),
            "hello"
        );

        let z2 = path_str(&dir.join("dir.zip"));
        let value = zip_directory(&cfg, &path_str(&dir.join("sub")), &z2, Some("*.txt")).unwrap();
        assert_eq!(value["entries"], 1);
        let out2 = path_str(&dir.join("out2"));
        unzip_file(&cfg, &z2, &out2).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("out2/z.txt")).unwrap(),
            "deep"
        );

        // Zip-slip: archive member escaping the target must be rejected.
        let evil = zip_min::build_stored_zip(&[("../escape.txt".to_string(), b"x".to_vec())]);
        let evil_path = dir.join("evil.zip");
        std::fs::write(&evil_path, evil).unwrap();
        let err =
            unzip_file(&cfg, &path_str(&evil_path), &path_str(&dir.join("out3"))).unwrap_err();
        assert!(err.contains("Unsafe zip entry name"));
    }
}
