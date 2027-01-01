//! Path sandboxing — re-exported from `rust-common`, with the fs-mcp-specific
//! `resolve_path(config, path, root)` wrapper preserved for engine parity.

use std::path::{Path, PathBuf};

use rust_common::config::Config;
pub use rust_common::security::{is_path_allowed, resolve_allowed, SafePath};

/// Resolve a path relative to `root` (when given) and validate the result.
/// Mirrors `servers/octofs/engine.py::resolve_path`.
pub fn resolve_path(config: &Config, path: &str, root: Option<&str>) -> Result<PathBuf, String> {
    if let Some(root) = root {
        let base = SafePath::new(root, config)?.path;
        let candidate = Path::new(path);
        let joined = if candidate.is_absolute() {
            candidate.to_path_buf()
        } else {
            base.join(candidate)
        };
        let label = joined.to_string_lossy().into_owned();
        return Ok(SafePath::from_path(&joined, &label, config)?.path);
    }
    Ok(SafePath::new(path, config)?.path)
}
