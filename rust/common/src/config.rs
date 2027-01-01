//! Environment-driven configuration with parity to `shared/config.py`.
//!
//! Values are loaded from, in priority order: process environment, then
//! `.env` at the repo root, then `env/.env` — matching the Python
//! `pydantic-settings` precedence. The repo root is anchored at compile time
//! from `CARGO_MANIFEST_DIR` so the server behaves the same regardless of the
//! process working directory (e.g. when spawned by an editor).

use std::path::{Path, PathBuf};

/// Runtime settings consumed by both MCP core and filesystem tools.
#[derive(Debug, Clone)]
pub struct Config {
    pub mcp_root: PathBuf,
    pub allowed_directories: Vec<PathBuf>,
    pub max_file_size_bytes: u64,
    pub git_timeout_seconds: u64,
    pub read_only: bool,
    /// Optional HTTP hook for Hindsight retention (memory server custom route).
    pub hindsight_url: Option<String>,
    pub hindsight_enabled: bool,
    pub hindsight_timeout_seconds: f64,
}

const DEFAULT_MCP_ROOT: &str = "/home/aseps/MCP";

pub fn load() -> Config {
    // Anchor `.env` to the repository root (this file is at <root>/rust/common/src),
    // mirroring `shared/config.py`'s `_PROJECT_ROOT`.
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));

    let _ = dotenvy::from_path(repo_root.join(".env"));
    let _ = dotenvy::from_path(repo_root.join("env").join(".env"));

    let mcp_root = env("MCP_ROOT").unwrap_or_else(|| DEFAULT_MCP_ROOT.to_string());

    let allowed_directories = env("ALLOWED_DIRECTORIES")
        .map(|s| parse_allowed(&s))
        .unwrap_or_else(|| {
            vec![
                "/home/aseps/MCP".to_string(),
                "/home/aseps/Workspace".to_string(),
                "/tmp".to_string(),
            ]
        });

    let max_file_size_mb: u64 = env("MAX_FILE_SIZE_MB")
        .and_then(|s| s.parse().ok())
        .unwrap_or(10);

    let git_timeout_seconds: u64 = env("OCTOFS_GIT_TIMEOUT_SECONDS")
        .and_then(|s| s.parse().ok())
        .unwrap_or(15);

    let read_only = env("FS_MCP_READ_ONLY")
        .map(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"))
        .unwrap_or(false);

    let hindsight_url = env("FS_MCP_HINDSIGHT_URL");
    let hindsight_enabled = env("FS_MCP_HINDSIGHT_ENABLED")
        .or_else(|| env("OCTOFS_HINDSIGHT_ENABLED"))
        .map(|v| {
            !matches!(
                v.to_ascii_lowercase().as_str(),
                "0" | "false" | "no" | "off"
            )
        })
        .unwrap_or(true);
    let hindsight_timeout_seconds = env("FS_MCP_HINDSIGHT_TIMEOUT_SECONDS")
        .or_else(|| env("OCTOFS_HINDSIGHT_TIMEOUT_SECONDS"))
        .and_then(|v| v.parse().ok())
        .unwrap_or(5.0);

    Config {
        mcp_root: PathBuf::from(mcp_root),
        allowed_directories: allowed_directories.into_iter().map(PathBuf::from).collect(),
        max_file_size_bytes: max_file_size_mb * 1024 * 1024,
        git_timeout_seconds,
        read_only,
        hindsight_url,
        hindsight_enabled,
        hindsight_timeout_seconds,
    }
}

fn env(key: &str) -> Option<String> {
    std::env::var(key).ok().filter(|v| !v.is_empty())
}

/// `pydantic-settings` reads list-typed fields as JSON. Accept JSON first and
/// fall back to comma-separated for developer convenience.
fn parse_allowed(s: &str) -> Vec<String> {
    if let Ok(list) = serde_json::from_str::<Vec<String>>(s) {
        return list;
    }
    s.split(',')
        .map(|part| part.trim().to_string())
        .filter(|part| !part.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_allowed_json_list() {
        let parsed = parse_allowed("[\"/home/aseps/MCP\",\"/tmp\"]");
        assert_eq!(parsed, vec!["/home/aseps/MCP", "/tmp"]);
    }

    #[test]
    fn parse_allowed_comma_fallback() {
        let parsed = parse_allowed("/a, /b ,,");
        assert_eq!(parsed, vec!["/a", "/b"]);
    }
}
