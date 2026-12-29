//! `octofs_search` — regex search across text files with glob filters.

use regex::RegexBuilder;
use serde_json::{json, Value};

use super::{
    compile_glob, display_rel, iter_files, looks_binary, matches_glob, python_splitlines,
    resolve_path,
};
use crate::config::Config;

#[allow(clippy::too_many_arguments)]
pub fn search(
    config: &Config,
    pattern: &str,
    path: &str,
    root: Option<&str>,
    glob_filter: &str,
    case_sensitive: bool,
    max_results: usize,
    include_hidden: bool,
) -> Result<Value, String> {
    let base = resolve_path(config, path, root)?;
    if !base.exists() {
        return Err(format!("Path not found: {}", base.display()));
    }
    let regex = RegexBuilder::new(pattern)
        .case_insensitive(!case_sensitive)
        .build()
        .map_err(|e| format!("Invalid regex: {e}"))?;
    let glob = compile_glob(glob_filter);

    let mut matches: Vec<Value> = Vec::new();
    let mut files_scanned = 0usize;
    let mut truncated = false;

    for candidate in iter_files(&base, include_hidden) {
        let name = candidate
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let rel = display_rel(&base, &candidate, &name);
        if !matches_glob(&glob, &rel, &name) {
            continue;
        }
        let Ok(meta) = std::fs::metadata(&candidate) else {
            continue;
        };
        if meta.len() > config.max_file_size_bytes {
            continue;
        }
        let Ok(data) = std::fs::read(&candidate) else {
            continue;
        };
        if looks_binary(&data) {
            continue;
        }
        files_scanned += 1;
        let text = String::from_utf8_lossy(&data);
        for (idx, line) in python_splitlines(&text).iter().enumerate() {
            if regex.is_match(line) {
                if matches.len() >= max_results {
                    truncated = true;
                    break;
                }
                let snippet: String = line.chars().take(300).collect();
                matches.push(json!({
                    "file": rel,
                    "line": idx + 1,
                    "text": snippet,
                }));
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
        "files_scanned": files_scanned,
        "truncated": truncated,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{path_str, test_config};

    fn fixture() -> (std::path::PathBuf, Config) {
        let (dir, cfg) = test_config("search");
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::create_dir_all(dir.join("node_modules")).unwrap();
        std::fs::write(dir.join("src/a.py"), "def foo():\n    return 1\n").unwrap();
        std::fs::write(dir.join("src/b.txt"), "FOO bar\nnothing\n").unwrap();
        std::fs::write(dir.join("node_modules/x.py"), "foo\n").unwrap();
        std::fs::write(dir.join("bin.dat"), [b'f', b'o', b'o', 0u8]).unwrap();
        (dir, cfg)
    }

    #[test]
    fn case_insensitive_by_default_and_skips_ignored_dirs_and_binary() {
        let (dir, cfg) = fixture();
        let value = search(&cfg, "foo", &path_str(&dir), None, "*", false, 200, false).unwrap();
        assert_eq!(value["status"], "ok");
        assert_eq!(value["files_scanned"], 2); // binary skipped, node_modules skipped
        let hits: Vec<(String, u64)> = value["matches"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| {
                (
                    m["file"].as_str().unwrap().to_string(),
                    m["line"].as_u64().unwrap(),
                )
            })
            .collect();
        assert_eq!(
            hits,
            vec![("src/a.py".to_string(), 1), ("src/b.txt".to_string(), 1)]
        );
        assert_eq!(value["match_count"], 2);
    }

    #[test]
    fn case_sensitive_and_glob_filter() {
        let (dir, cfg) = fixture();
        let value = search(
            &cfg,
            "FOO",
            &path_str(&dir),
            None,
            "*.txt",
            true,
            200,
            false,
        )
        .unwrap();
        assert_eq!(value["match_count"], 1);
        assert_eq!(value["matches"][0]["file"], "src/b.txt");
    }

    #[test]
    fn truncates_at_max_results_and_reports_invalid_regex_or_missing_path() {
        let (dir, cfg) = fixture();
        let value = search(&cfg, "foo", &path_str(&dir), None, "*", false, 1, false).unwrap();
        assert_eq!(value["match_count"], 1);
        assert_eq!(value["truncated"], true);

        let err = search(
            &cfg,
            "(unclosed",
            &path_str(&dir),
            None,
            "*",
            false,
            10,
            false,
        )
        .unwrap_err();
        assert!(err.starts_with("Invalid regex:"));

        let missing = dir.join("does-not-exist");
        let err = search(&cfg, "x", &path_str(&missing), None, "*", false, 10, false).unwrap_err();
        assert!(err.starts_with("Path not found:"));
    }
}
