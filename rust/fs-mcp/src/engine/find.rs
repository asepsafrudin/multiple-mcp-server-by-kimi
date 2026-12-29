//! `octofs_find` — find files by glob on relative path or file name.

use serde_json::{json, Value};

use super::{compile_glob, display_rel, iter_files, matches_glob, resolve_path};
use crate::config::Config;

pub fn find(
    config: &Config,
    pattern: &str,
    path: &str,
    root: Option<&str>,
    max_results: usize,
    include_hidden: bool,
) -> Result<Value, String> {
    let base = resolve_path(config, path, root)?;
    if !base.exists() {
        return Err(format!("Path not found: {}", base.display()));
    }
    let glob = compile_glob(pattern);
    let mut matches: Vec<Value> = Vec::new();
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
        if matches.len() >= max_results {
            truncated = true;
            break;
        }
        let size = std::fs::metadata(&candidate)
            .map(|m| json!(m.len()))
            .unwrap_or(Value::Null);
        matches.push(json!({ "path": rel, "size": size }));
    }

    Ok(json!({
        "status": "ok",
        "matches": matches,
        "match_count": matches.len(),
        "truncated": truncated,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{path_str, test_config};

    #[test]
    fn matches_by_name_and_relative_path() {
        let (dir, cfg) = test_config("find");
        std::fs::create_dir_all(dir.join("pkg/sub")).unwrap();
        std::fs::write(dir.join("pkg/a.py"), "x").unwrap();
        std::fs::write(dir.join("pkg/sub/b.py"), "yy").unwrap();
        std::fs::write(dir.join("pkg/c.txt"), "z").unwrap();
        std::fs::write(dir.join(".hidden.py"), "h").unwrap();

        let by_name = find(&cfg, "*.py", &path_str(&dir), None, 500, false).unwrap();
        let paths: Vec<&str> = by_name["matches"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["path"].as_str().unwrap())
            .collect();
        assert_eq!(paths, vec!["pkg/a.py", "pkg/sub/b.py"]);
        assert_eq!(by_name["matches"][1]["size"], 2);

        let by_rel = find(&cfg, "pkg/sub/*", &path_str(&dir), None, 500, false).unwrap();
        let paths: Vec<&str> = by_rel["matches"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["path"].as_str().unwrap())
            .collect();
        assert_eq!(paths, vec!["pkg/sub/b.py"]);

        let hidden = find(&cfg, "*.py", &path_str(&dir), None, 500, true).unwrap();
        assert!(hidden["matches"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["path"] == ".hidden.py"));
    }

    #[test]
    fn truncates_and_errors_on_missing_path() {
        let (dir, cfg) = test_config("find-cap");
        for i in 0..5 {
            std::fs::write(dir.join(format!("f{i}.txt")), "x").unwrap();
        }
        let value = find(&cfg, "*.txt", &path_str(&dir), None, 2, false).unwrap();
        assert_eq!(value["match_count"], 2);
        assert_eq!(value["truncated"], true);

        let missing = dir.join("nope");
        let err = find(&cfg, "*", &path_str(&missing), None, 10, false).unwrap_err();
        assert!(err.starts_with("Path not found:"));
    }
}
