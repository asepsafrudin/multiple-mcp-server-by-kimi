//! `octofs_write` — atomic file write (temp file + fsync + rename).

use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use super::resolve_path;
use crate::config::Config;

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

pub fn write(
    config: &Config,
    path: &str,
    content: &str,
    root: Option<&str>,
) -> Result<Value, String> {
    if config.read_only {
        return Err("Server is in read-only mode".to_string());
    }
    let target = resolve_path(config, path, root)?;
    if target.exists() && target.is_dir() {
        return Err(format!("Path is a directory: {}", target.display()));
    }
    let encoded_len = content.len();
    if encoded_len as u64 > config.max_file_size_bytes {
        return Err(format!(
            "Content too large ({encoded_len} bytes > limit {} bytes)",
            config.max_file_size_bytes
        ));
    }
    let existed = target.exists();
    atomic_write(&target, content)?;
    Ok(json!({
        "status": "ok",
        "path": target.to_string_lossy(),
        "bytes": encoded_len,
        "created": !existed,
    }))
}

/// Write `content` to `path` via a temp file in the same directory, preserving
/// the previous file mode (or `0644` for new files), then rename into place.
pub fn atomic_write(path: &Path, content: &str) -> Result<(), String> {
    let mode = std::fs::metadata(path)
        .map(|m| m.permissions().mode() & 0o7777)
        .unwrap_or(0o644);

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }

    let tmp = temp_path(path);
    let write_result = (|| -> Result<(), String> {
        let mut file = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
        file.write_all(content.as_bytes())
            .map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())?;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(mode))
            .map_err(|e| e.to_string())?;
        Ok(())
    })();
    if let Err(err) = write_result {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }

    if let Err(err) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(err.to_string());
    }
    Ok(())
}

fn temp_path(path: &Path) -> PathBuf {
    let counter = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_string());
    path.with_file_name(format!(
        ".{name}.{}.{nanos}.{counter}.tmp",
        std::process::id()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{path_str, test_config};

    #[test]
    fn creates_file_and_parents() {
        let (dir, cfg) = test_config("write");
        let target = dir.join("nested/deep/out.txt");
        let value = write(&cfg, &path_str(&target), "héllo", None).unwrap();
        assert_eq!(value["status"], "ok");
        assert_eq!(value["bytes"], 6); // "héllo" is 6 UTF-8 bytes
        assert_eq!(value["created"], true);
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "héllo");
        // No leftover temp files.
        let leftovers: Vec<_> = std::fs::read_dir(target.parent().unwrap())
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty());
    }

    #[test]
    fn overwrite_reports_created_false_and_keeps_mode() {
        let (dir, cfg) = test_config("write-over");
        let target = dir.join("a.txt");
        std::fs::write(&target, "old").unwrap();
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o600)).unwrap();
        let value = write(&cfg, &path_str(&target), "new", None).unwrap();
        assert_eq!(value["created"], false);
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "new");
        let mode = std::fs::metadata(&target).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    #[test]
    fn rejects_directory_and_oversize_and_read_only() {
        let (dir, cfg) = test_config("write-err");
        let err = write(&cfg, &path_str(&dir), "x", None).unwrap_err();
        assert!(err.starts_with("Path is a directory:"));

        let (small_dir, mut small_cfg) = test_config("write-size");
        small_cfg.max_file_size_bytes = 3;
        let err = write(
            &small_cfg,
            &path_str(&small_dir.join("x.txt")),
            "four",
            None,
        )
        .unwrap_err();
        assert!(err.contains("Content too large"));

        let (_d2, mut ro_cfg) = test_config("write-ro");
        ro_cfg.read_only = true;
        let err = write(&ro_cfg, &path_str(&dir.join("y.txt")), "y", None).unwrap_err();
        assert_eq!(err, "Server is in read-only mode");
    }
}
