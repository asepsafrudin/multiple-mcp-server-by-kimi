//! `octofs_tree` — compact, sorted directory tree capped at `max_entries`.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::{is_ignored_dir, resolve_path};
use crate::config::Config;

pub fn tree(
    config: &Config,
    path: &str,
    root: Option<&str>,
    max_depth: i64,
    include_hidden: bool,
    max_entries: usize,
) -> Result<Value, String> {
    let base = resolve_path(config, path, root)?;
    let is_dir = std::fs::metadata(&base)
        .map(|m| m.is_dir())
        .unwrap_or(false);
    if !is_dir {
        return Err(format!("Not a directory: {}", base.display()));
    }

    let mut entries: Vec<Value> = Vec::new();
    let mut truncated = false;
    walk(
        &base,
        ".",
        1,
        max_depth,
        include_hidden,
        max_entries,
        &mut entries,
        &mut truncated,
    );
    let entry_count = entries.len();

    Ok(json!({
        "status": "ok",
        "root": base.to_string_lossy(),
        "entries": entries,
        "entry_count": entry_count,
        "truncated": truncated,
    }))
}

struct Child {
    name: String,
    path: PathBuf,
    is_dir_follow: bool,
    is_symlink: bool,
}

#[allow(clippy::too_many_arguments)]
fn walk(
    dir: &Path,
    rel: &str,
    depth: i64,
    max_depth: i64,
    include_hidden: bool,
    max_entries: usize,
    entries: &mut Vec<Value>,
    truncated: &mut bool,
) {
    if *truncated {
        return;
    }
    let Ok(read_dir) = std::fs::read_dir(dir) else {
        return;
    };
    let mut children: Vec<Child> = Vec::new();
    for entry in read_dir.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        let is_symlink = entry.file_type().map(|t| t.is_symlink()).unwrap_or(false);
        // Python `Path.is_dir()` follows symlinks (used only for sorting/typing).
        let is_dir_follow = std::fs::metadata(&path)
            .map(|m| m.is_dir())
            .unwrap_or(false);
        children.push(Child {
            name,
            path,
            is_dir_follow,
            is_symlink,
        });
    }
    children.sort_by(|a, b| {
        let ka = (!a.is_dir_follow, a.name.to_lowercase());
        let kb = (!b.is_dir_follow, b.name.to_lowercase());
        ka.cmp(&kb)
    });

    for child in children {
        if entries.len() >= max_entries {
            *truncated = true;
            return;
        }
        let is_dir = child.is_dir_follow && !child.is_symlink;
        if is_dir {
            if is_ignored_dir(&child.name, include_hidden) {
                continue;
            }
        } else if !include_hidden && child.name.starts_with('.') {
            continue;
        }
        let child_rel = if rel == "." {
            child.name.clone()
        } else {
            format!("{rel}/{}", child.name)
        };
        let size: Value = if child.is_symlink {
            std::fs::symlink_metadata(&child.path)
                .map(|m| json!(m.len()))
                .unwrap_or(Value::Null)
        } else if is_dir {
            Value::Null
        } else {
            std::fs::metadata(&child.path)
                .map(|m| json!(m.len()))
                .unwrap_or(Value::Null)
        };
        let entry_type = if child.is_symlink {
            "symlink"
        } else if is_dir {
            "dir"
        } else {
            "file"
        };
        entries.push(json!({
            "path": child_rel,
            "type": entry_type,
            "size": size,
        }));
        if is_dir && depth < max_depth {
            walk(
                &child.path,
                &child_rel,
                depth + 1,
                max_depth,
                include_hidden,
                max_entries,
                entries,
                truncated,
            );
            if *truncated {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{path_str, test_config};

    #[test]
    fn tree_sorts_dirs_first_and_ignores_noise() {
        let (dir, cfg) = test_config("tree");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::create_dir_all(dir.join("node_modules")).unwrap();
        std::fs::create_dir_all(dir.join(".hidden_dir")).unwrap();
        std::fs::write(dir.join("b.txt"), "bb").unwrap();
        std::fs::write(dir.join("a.txt"), "a").unwrap();
        std::fs::write(dir.join("sub/inner.txt"), "x").unwrap();
        std::fs::write(dir.join("node_modules/pkg.js"), "x").unwrap();
        std::fs::write(dir.join(".dotfile"), "x").unwrap();

        let value = tree(&cfg, &path_str(&dir), None, 3, false, 2000).unwrap();
        assert_eq!(value["status"], "ok");
        let paths: Vec<&str> = value["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["path"].as_str().unwrap())
            .collect();
        assert_eq!(paths, vec!["sub", "sub/inner.txt", "a.txt", "b.txt"]);
        assert_eq!(value["entries"][0]["type"], "dir");
        assert_eq!(value["entries"][2]["type"], "file");
        assert_eq!(value["entries"][2]["size"], 1);
        assert_eq!(value["truncated"], false);
    }

    #[test]
    fn tree_respects_max_depth_and_entry_cap() {
        let (dir, cfg) = test_config("tree-depth");
        std::fs::create_dir_all(dir.join("a/b/c")).unwrap();
        std::fs::write(dir.join("a/b/c/deep.txt"), "x").unwrap();
        std::fs::write(dir.join("f1"), "1").unwrap();
        std::fs::write(dir.join("f2"), "2").unwrap();

        let shallow = tree(&cfg, &path_str(&dir), None, 1, false, 2000).unwrap();
        let paths: Vec<&str> = shallow["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["path"].as_str().unwrap())
            .collect();
        // Depth 1 lists the top-level entries only ("a" is not descended into).
        assert_eq!(paths, vec!["a", "f1", "f2"]);

        let capped = tree(&cfg, &path_str(&dir), None, 5, false, 2).unwrap();
        assert_eq!(capped["entry_count"], 2);
        assert_eq!(capped["truncated"], true);
    }

    #[test]
    fn tree_marks_symlinks_and_does_not_descend() {
        let (dir, cfg) = test_config("tree-symlink");
        std::fs::create_dir_all(dir.join("real")).unwrap();
        std::fs::write(dir.join("real/x.txt"), "x").unwrap();
        std::os::unix::fs::symlink(dir.join("real"), dir.join("linkdir")).unwrap();
        std::os::unix::fs::symlink(dir.join("real/x.txt"), dir.join("linkfile")).unwrap();

        let value = tree(&cfg, &path_str(&dir), None, 5, false, 2000).unwrap();
        let types: Vec<(&str, &str)> = value["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| (e["path"].as_str().unwrap(), e["type"].as_str().unwrap()))
            .collect();
        assert!(types.contains(&("linkdir", "symlink")));
        assert!(types.contains(&("linkfile", "symlink")));
        // linkdir is not traversed, so linkdir/x.txt must not appear.
        assert!(!types.iter().any(|(p, _)| *p == "linkdir/x.txt"));
    }

    #[test]
    fn tree_errors_on_non_directory() {
        let (dir, cfg) = test_config("tree-err");
        let file = dir.join("a.txt");
        std::fs::write(&file, "x").unwrap();
        let err = tree(&cfg, &path_str(&file), None, 3, false, 10).unwrap_err();
        assert!(err.starts_with("Not a directory:"));
    }
}
