//! Test helpers shared across modules (compiled only under `cfg(test)`).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::config::Config;

static COUNTER: AtomicUsize = AtomicUsize::new(0);

/// Build a fresh temp directory and a `Config` whose only allowed directory is it.
pub fn test_config(tag: &str) -> (PathBuf, Config) {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("rust-fs-mcp-{tag}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let canonical = std::fs::canonicalize(&dir).unwrap();
    let config = Config {
        mcp_root: canonical.clone(),
        allowed_directories: vec![canonical.clone()],
        max_file_size_bytes: 10 * 1024 * 1024,
        git_timeout_seconds: 10,
        read_only: false,
        hindsight_url: None,
        hindsight_enabled: true,
        hindsight_timeout_seconds: 1.0,
    };
    (canonical, config)
}

/// Create a temp dir + config then write a file inside it; returns (dir, cfg, path).
pub fn test_config_with_file(tag: &str, name: &str, content: &str) -> (PathBuf, Config, PathBuf) {
    let (dir, cfg) = test_config(tag);
    let file = dir.join(name);
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(&file, content).unwrap();
    (dir, cfg, file)
}

pub fn path_str(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}
