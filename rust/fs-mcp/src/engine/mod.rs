//! Filesystem engine ported from `servers/octofs/engine.py` (parity-first).
//!
//! Each submodule mirrors one function of the Python engine and returns
//! `Result<serde_json::Value, String>` shaped like the Python dict (so the MCP
//! tool layer can return `{"status":"error","error":...}` on failure).

pub mod edit;
pub mod find;
pub mod git;
pub mod patch;
pub mod read;
pub mod search;
pub mod tree;
pub mod write;

use std::path::{Path, PathBuf};

use regex::Regex;

use crate::config::Config;

/// Bytes inspected for a NUL marker when deciding whether a file is binary.
pub const BINARY_SNIFF_BYTES: usize = 8192;

/// Directories skipped while walking, mirroring `DEFAULT_IGNORE_DIRS`.
pub const DEFAULT_IGNORE_DIRS: &[&str] = &[
    ".git",
    ".hg",
    ".svn",
    "node_modules",
    "__pycache__",
    ".venv",
    "venv",
    ".mypy_cache",
    ".ruff_cache",
    ".pytest_cache",
    ".tox",
    ".eggs",
    "dist",
    "build",
    ".next",
    ".nuxt",
    ".cache",
    "target",
];

pub fn resolve_path(config: &Config, path: &str, root: Option<&str>) -> Result<PathBuf, String> {
    crate::sandbox::resolve_path(config, path, root)
}

pub fn is_ignored_dir(name: &str, include_hidden: bool) -> bool {
    DEFAULT_IGNORE_DIRS.contains(&name) || (!include_hidden && name.starts_with('.'))
}

pub fn looks_binary(data: &[u8]) -> bool {
    data.iter().take(BINARY_SNIFF_BYTES).any(|b| *b == 0)
}

pub fn decode(data: &[u8], lossy: bool) -> Result<String, String> {
    if looks_binary(data) {
        return Err("Binary file is not supported".to_string());
    }
    if lossy {
        Ok(String::from_utf8_lossy(data).into_owned())
    } else {
        String::from_utf8(data.to_vec()).map_err(|e| format!("File is not valid UTF-8: {e}"))
    }
}

/// Split text the way Python's `str.splitlines()` does.
pub fn python_splitlines(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\n' | '\x0b' | '\x0c' | '\x1c' | '\x1d' | '\x1e' | '\u{85}' | '\u{2028}'
            | '\u{2029}' => {
                lines.push(std::mem::take(&mut current));
            }
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                lines.push(std::mem::take(&mut current));
            }
            other => current.push(other),
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

/// Walk files under `base`, skipping ignored/hidden dirs and all symlinks.
/// Order mirrors `os.walk`: current dir's files first, then subdirs (sorted).
pub fn iter_files(base: &Path, include_hidden: bool) -> Vec<PathBuf> {
    if base.is_file() {
        return vec![base.to_path_buf()];
    }
    let mut out = Vec::new();
    walk_files(base, include_hidden, &mut out);
    out
}

fn walk_files(dir: &Path, include_hidden: bool, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut dirs: Vec<(String, PathBuf)> = Vec::new();
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_symlink() {
            // Never traverse or read symlinks (they may point outside allowed dirs).
            continue;
        }
        if file_type.is_dir() {
            if is_ignored_dir(&name, include_hidden) {
                continue;
            }
            dirs.push((name, path));
        } else {
            if !include_hidden && name.starts_with('.') {
                continue;
            }
            files.push((name, path));
        }
    }
    dirs.sort_by(|a, b| a.0.cmp(&b.0));
    files.sort_by(|a, b| a.0.cmp(&b.0));
    for (_, p) in files {
        out.push(p);
    }
    for (_, d) in dirs {
        walk_files(&d, include_hidden, out);
    }
}

/// Relative POSIX-style path used in `search`/`find` results.
pub fn display_rel(base: &Path, candidate: &Path, name: &str) -> String {
    if base.is_file() {
        return name.to_string();
    }
    match candidate.strip_prefix(base) {
        Ok(rel) => rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/"),
        Err(_) => name.to_string(),
    }
}

/// Python-`fnmatch`-compatible glob matcher (`*` also crosses `/`).
pub struct Fnmatch {
    re: Regex,
}

impl Fnmatch {
    pub fn new(pattern: &str) -> Fnmatch {
        let source = fnmatch_regex_source(pattern);
        let re = Regex::new(&source).unwrap_or_else(|_| {
            Regex::new(&format!("^{}$", regex::escape(pattern))).expect("fallback regex is valid")
        });
        Fnmatch { re }
    }

    pub fn matches(&self, text: &str) -> bool {
        self.re.is_match(text)
    }
}

/// `None` means "match everything" (empty pattern or `*`), matching Python's
/// short-circuit in `_matches_glob`.
pub fn compile_glob(pattern: &str) -> Option<Fnmatch> {
    if pattern.is_empty() || pattern == "*" {
        None
    } else {
        Some(Fnmatch::new(pattern))
    }
}

pub fn matches_glob(glob: &Option<Fnmatch>, rel: &str, name: &str) -> bool {
    match glob {
        None => true,
        Some(g) => g.matches(rel) || g.matches(name),
    }
}

fn fnmatch_regex_source(pattern: &str) -> String {
    let mut out = String::from("(?s)^");
    let chars: Vec<char> = pattern.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '*' => out.push_str(".*"),
            '?' => out.push('.'),
            '[' => {
                let mut j = i + 1;
                if j < chars.len() && (chars[j] == '!' || chars[j] == ']') {
                    j += 1;
                }
                while j < chars.len() && chars[j] != ']' {
                    j += 1;
                }
                if j >= chars.len() {
                    out.push_str("\\[");
                } else {
                    let mut inner = String::new();
                    let mut k = i + 1;
                    if chars[k] == '!' {
                        inner.push('^');
                        k += 1;
                    }
                    while k < j {
                        let c = chars[k];
                        match c {
                            '\\' => inner.push_str("\\\\"),
                            ']' => inner.push_str("\\]"),
                            '^' => {
                                if inner.is_empty() {
                                    inner.push_str("\\^");
                                } else {
                                    inner.push('^');
                                }
                            }
                            '[' => inner.push_str("\\["),
                            _ => inner.push(c),
                        }
                        k += 1;
                    }
                    out.push('[');
                    out.push_str(&inner);
                    out.push(']');
                    i = j;
                }
            }
            c => out.push_str(&regex::escape(&c.to_string())),
        }
        i += 1;
    }
    out.push('$');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splitlines_matches_python() {
        assert_eq!(python_splitlines(""), Vec::<String>::new());
        assert_eq!(python_splitlines("a"), vec!["a"]);
        assert_eq!(python_splitlines("a\n"), vec!["a"]);
        assert_eq!(python_splitlines("a\n\n"), vec!["a", ""]);
        assert_eq!(python_splitlines("a\r\nb\rc"), vec!["a", "b", "c"]);
        assert_eq!(python_splitlines("\n"), vec![""]);
    }

    #[test]
    fn fnmatch_semantics() {
        let g = Fnmatch::new("*.rs");
        assert!(g.matches("a.rs"));
        assert!(g.matches("src/deep/a.rs")); // Python fnmatch: * crosses '/'
        assert!(!g.matches("a.py"));

        let q = Fnmatch::new("file?.txt");
        assert!(q.matches("file1.txt"));
        assert!(!q.matches("file10.txt"));

        let cls = Fnmatch::new("[ab]*.py");
        assert!(cls.matches("a1.py"));
        assert!(!cls.matches("c1.py"));

        let neg = Fnmatch::new("[!ab]*.py");
        assert!(neg.matches("c1.py"));
        assert!(!neg.matches("a1.py"));
    }

    #[test]
    fn empty_or_star_glob_matches_all() {
        assert!(compile_glob("").is_none());
        assert!(compile_glob("*").is_none());
        assert!(compile_glob("*.py").is_some());
    }

    #[test]
    fn binary_sniff_only_first_8192_bytes() {
        let mut data = vec![b'a'; 9000];
        data[8500] = 0;
        assert!(!looks_binary(&data));
        data[0] = 0;
        assert!(looks_binary(&data));
    }
}
