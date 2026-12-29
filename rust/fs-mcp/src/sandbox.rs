//! Path sandboxing with parity to `shared/security.py::SafePath`.
//!
//! Rules: reject `..` components before resolution, expand `~`, canonicalise
//! (resolving symlinks), then require the candidate to be an allowed directory
//! itself or a component-wise descendant of one.

use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

use crate::config::Config;

/// A path validated against the configured allowed directories.
#[derive(Debug, Clone)]
pub struct SafePath {
    pub path: PathBuf,
}

impl SafePath {
    /// Resolve and validate a raw path string, rejecting `..` components.
    pub fn new(raw: &str, config: &Config) -> Result<SafePath, String> {
        Self::from_path(Path::new(raw), raw, config)
    }

    /// Resolve and validate an already-constructed path (used for root-joined
    /// candidates). `raw_label` is the string shown in error messages.
    pub fn from_path(
        raw_path: &Path,
        raw_label: &str,
        config: &Config,
    ) -> Result<SafePath, String> {
        if raw_path
            .components()
            .any(|c| matches!(c, Component::ParentDir))
        {
            return Err(format!("Path traversal not allowed: {raw_label}"));
        }

        let resolved = resolve_safe(&expand_tilde(raw_path));
        let roots = resolve_allowed(config);
        if !roots.iter().any(|root| is_within(&resolved, root)) {
            return Err(format!("Access to path not allowed: {raw_label}"));
        }

        Ok(SafePath { path: resolved })
    }
}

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

pub fn resolve_allowed(config: &Config) -> Vec<PathBuf> {
    config
        .allowed_directories
        .iter()
        .map(|d| resolve_safe(&expand_tilde(d)))
        .collect()
}

/// Component-aware containment check (not a string-prefix check), so a sibling
/// directory such as `/allowed-evil` is not accepted for root `/allowed`.
fn is_within(candidate: &Path, root: &Path) -> bool {
    candidate == root || candidate.starts_with(root)
}

fn expand_tilde(path: &Path) -> PathBuf {
    if let Some(home) = std::env::var_os("HOME") {
        let home = PathBuf::from(home);
        if path == Path::new("~") {
            return home;
        }
        if let Some(rest) = path.to_str().and_then(|s| s.strip_prefix("~/")) {
            return home.join(rest);
        }
    }
    path.to_path_buf()
}

/// Resolve a path to an absolute, symlink-safe path. Existing components are
/// canonicalised (resolving symlinks); a non-existent suffix is appended to the
/// canonicalised nearest existing ancestor.
fn resolve_safe(path: &Path) -> PathBuf {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("/"))
            .join(path)
    };
    let abs = lexical_normalize(&abs);

    match std::fs::canonicalize(&abs) {
        Ok(canonical) => canonical,
        Err(_) => {
            let mut suffix: Vec<OsString> = Vec::new();
            let mut ancestor = abs.clone();
            while !ancestor.exists() {
                if let Some(name) = ancestor.file_name() {
                    suffix.push(name.to_os_string());
                }
                if !ancestor.pop() {
                    break;
                }
            }
            let mut base = std::fs::canonicalize(&ancestor).unwrap_or_else(|_| ancestor.clone());
            for component in suffix.iter().rev() {
                base.push(component);
            }
            base
        }
    }
}

/// Collapse `.` and `..` lexically (no filesystem access).
fn lexical_normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::test_config;

    #[test]
    fn allows_path_inside_allowed_dir() {
        let (dir, cfg) = test_config("sandbox");
        let file = dir.join("a.txt");
        std::fs::write(&file, "x").unwrap();
        let resolved = SafePath::new(&file.to_string_lossy(), &cfg).unwrap();
        assert_eq!(resolved.path, std::fs::canonicalize(&file).unwrap());
    }

    #[test]
    fn rejects_parent_dir_component() {
        let (dir, cfg) = test_config("sandbox");
        let traversal = format!("{}/../escape", dir.display());
        let err = SafePath::new(&traversal, &cfg).unwrap_err();
        assert!(err.contains("Path traversal not allowed"));
    }

    #[test]
    fn rejects_outside_allowed_dir() {
        let (_dir, cfg) = test_config("sandbox");
        let err = SafePath::new("/etc/hostname", &cfg).unwrap_err();
        assert!(err.contains("Access to path not allowed"));
    }

    #[test]
    fn rejects_sibling_prefix_attack() {
        let (dir, cfg) = test_config("sandbox");
        let sibling = format!("{}-evil", dir.display());
        std::fs::create_dir_all(&sibling).unwrap();
        let err = SafePath::new(&sibling, &cfg).unwrap_err();
        assert!(err.contains("Access to path not allowed"));
        let _ = std::fs::remove_dir_all(&sibling);
    }

    #[test]
    fn rejects_symlink_escape() {
        let (dir, cfg) = test_config("sandbox");
        let link = dir.join("link");
        std::os::unix::fs::symlink("/etc", &link).unwrap();
        let err = SafePath::new(&link.to_string_lossy(), &cfg).unwrap_err();
        assert!(err.contains("Access to path not allowed"));
    }

    #[test]
    fn root_relative_resolution() {
        let (dir, cfg) = test_config("sandbox");
        let resolved = resolve_path(&cfg, "sub/file.txt", Some(&dir.to_string_lossy())).unwrap();
        assert_eq!(
            resolved,
            std::fs::canonicalize(&dir).unwrap().join("sub/file.txt")
        );
    }
}
