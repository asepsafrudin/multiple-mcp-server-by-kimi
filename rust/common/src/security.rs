//! Security primitives: safe path resolution, input sanitisation, validation,
//! and hashing. Behaviour mirrors `shared/security.py`.

use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

use crate::config::Config;
use md5::Md5;
use regex::Regex;
use sha2::{Digest, Sha256, Sha512};

/// A path validated against the configured allowed directories.
#[derive(Debug, Clone)]
pub struct SafePath {
    pub path: PathBuf,
}

/// Characters stripped by `sanitize_string` (mirrors `_UNSAFE_CHARS_RE`).
const UNSAFE_CHARS: &[char] = &['<', '>', '"', '\'', ';', '&', '|', '`', '$', '\\'];

pub fn sanitize_string(text: &str, max_length: usize) -> String {
    let truncated: String = text.chars().take(max_length).collect();
    let filtered: String = truncated
        .chars()
        .filter(|c| !UNSAFE_CHARS.contains(c))
        .collect();
    filtered.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Validate `value` against a known schema, returning a JSON object with
/// `valid` and `error` keys (error is `null` when valid).
pub fn validate_input(value: &str, schema_type: &str, max_length: usize) -> serde_json::Value {
    use serde_json::json;

    if value.chars().count() > max_length {
        return json!({ "valid": false, "error": format!("Length exceeds {max_length}") });
    }

    match schema_type {
        "email" | "uuid" | "url" => {
            let re = match schema_type {
                "email" => email_regex(),
                "uuid" => uuid_regex(),
                _ => url_regex(),
            };
            if re.is_match(value) {
                json!({ "valid": true, "error": null })
            } else {
                json!({ "valid": false, "error": format!("Does not match {schema_type}") })
            }
        }
        "alphanumeric" => {
            let ok = value
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
            let error: Option<String> = if ok {
                None
            } else {
                Some(format!("Does not match {schema_type}"))
            };
            json!({ "valid": ok, "error": error })
        }
        "safe_string" => {
            let ok = !value.chars().any(|c| UNSAFE_CHARS.contains(&c));
            let error: Option<String> = if ok {
                None
            } else {
                Some(format!("Does not match {schema_type}"))
            };
            json!({ "valid": ok, "error": error })
        }
        other => json!({ "valid": false, "error": format!("Unknown schema_type: {other}") }),
    }
}

pub fn hash_string(text: &str, algorithm: &str) -> Result<String, String> {
    match algorithm {
        "sha256" => Ok(format!("{:x}", Sha256::digest(text.as_bytes()))),
        "sha512" => Ok(format!("{:x}", Sha512::digest(text.as_bytes()))),
        "md5" => Ok(format!("{:x}", Md5::digest(text.as_bytes()))),
        other => Err(format!(
            "Unsupported algorithm. Choose one of ['sha256', 'sha512', 'md5'] (got: {other})"
        )),
    }
}

// ---------------------------------------------------------------------------
// Path sandboxing
// ---------------------------------------------------------------------------

pub fn resolve_allowed(config: &Config) -> Vec<PathBuf> {
    config
        .allowed_directories
        .iter()
        .map(|d| resolve_safe(&expand_tilde(d)))
        .collect()
}

/// Resolve a raw path to an absolute, symlink-safe path (no containment check).
pub fn resolve_path(raw: &str) -> PathBuf {
    resolve_safe(&expand_tilde(Path::new(raw)))
}

/// Resolve and check against allowed directories WITHOUT rejecting `..`.
/// Mirrors `shared/security.py::is_path_allowed`.
pub fn is_path_allowed(raw: &str, config: &Config) -> bool {
    let resolved = resolve_safe(&expand_tilde(Path::new(raw)));
    let roots = resolve_allowed(config);
    roots.iter().any(|root| is_within(&resolved, root))
}

impl SafePath {
    /// Resolve and validate a path against the allowed directories, rejecting
    /// `..` components exactly like `shared/security.py::SafePath`.
    pub fn new(raw: &str, config: &Config) -> Result<SafePath, String> {
        let raw_path = Path::new(raw);
        if raw_path
            .components()
            .any(|c| matches!(c, Component::ParentDir))
        {
            return Err(format!("Path traversal not allowed: {raw}"));
        }

        let resolved = resolve_safe(&expand_tilde(raw_path));
        let roots = resolve_allowed(config);
        if !roots.iter().any(|root| is_within(&resolved, root)) {
            return Err(format!("Access to path not allowed: {raw}"));
        }

        Ok(SafePath { path: resolved })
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

// ---------------------------------------------------------------------------
// Compiled regexes (lazily initialised)
// ---------------------------------------------------------------------------

fn email_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[a-zA-Z0-9._%+\-]+@[a-zA-Z0-9.\-]+\.[a-zA-Z]{2,}$").unwrap())
}

fn uuid_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$").unwrap()
    })
}

fn url_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^https?://[^\s/$.?#].[^\s]*$").unwrap())
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_removes_unsafe_chars_and_collapses_whitespace() {
        assert_eq!(sanitize_string("hello   world", 100), "hello world");
        assert_eq!(sanitize_string("a<script>b", 100), "ascriptb");
        assert_eq!(sanitize_string("x;y&z|`$w\\v", 100), "xyzwv");
    }

    #[test]
    fn sanitize_respects_max_length() {
        assert_eq!(sanitize_string("abcdef", 3), "abc");
    }

    #[test]
    fn validate_email() {
        assert_eq!(validate_input("a@b.com", "email", 100)["valid"], true);
        assert_eq!(validate_input("not-an-email", "email", 100)["valid"], false);
    }

    #[test]
    fn validate_uuid() {
        assert_eq!(
            validate_input("123e4567-e89b-12d3-a456-426614174000", "uuid", 100)["valid"],
            true
        );
        assert_eq!(validate_input("nope", "uuid", 100)["valid"], false);
    }

    #[test]
    fn validate_unknown_schema() {
        let v = validate_input("x", "bogus", 100);
        assert_eq!(v["valid"], false);
        assert!(v["error"].as_str().unwrap().contains("Unknown schema_type"));
    }

    #[test]
    fn hash_known_vectors() {
        assert_eq!(
            hash_string("abc", "sha256").unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            hash_string("abc", "md5").unwrap(),
            "900150983cd24fb0d6963f7d28e17f72"
        );
        assert!(hash_string("abc", "sha1").is_err());
    }
}
