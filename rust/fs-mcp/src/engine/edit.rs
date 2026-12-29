//! `octofs_edit` — exact substring replacement with uniqueness check.

use serde_json::{json, Value};

use super::write::atomic_write;
use super::{decode, python_splitlines, resolve_path};
use crate::config::Config;

pub fn edit(
    config: &Config,
    path: &str,
    old_text: &str,
    new_text: &str,
    root: Option<&str>,
    replace_all: bool,
) -> Result<Value, String> {
    if config.read_only {
        return Err("Server is in read-only mode".to_string());
    }
    let target = resolve_path(config, path, root)?;
    if !target.is_file() {
        return Err(format!("Not a file: {}", target.display()));
    }
    if old_text.is_empty() {
        return Err("old_text must not be empty".to_string());
    }
    let data = std::fs::read(&target).map_err(|e| e.to_string())?;
    let original = decode(&data, false)?;
    let occurrences = original.matches(old_text).count();
    if occurrences == 0 {
        return Err("old_text not found in file".to_string());
    }
    if occurrences > 1 && !replace_all {
        return Err(format!(
            "old_text matched {occurrences} times; add more context or set replace_all=True"
        ));
    }
    let updated = if replace_all {
        original.replace(old_text, new_text)
    } else {
        original.replacen(old_text, new_text, 1)
    };
    atomic_write(&target, &updated)?;
    Ok(json!({
        "status": "ok",
        "path": target.to_string_lossy(),
        "replacements": if replace_all { occurrences } else { 1 },
        "lines_before": python_splitlines(&original).len(),
        "lines_after": python_splitlines(&updated).len(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{path_str, test_config_with_file};

    #[test]
    fn replaces_unique_substring() {
        let (_dir, cfg, file) = test_config_with_file("edit", "a.txt", "alpha\nbeta\ngamma\n");
        let value = edit(&cfg, &path_str(&file), "beta", "BETA!", None, false).unwrap();
        assert_eq!(value["status"], "ok");
        assert_eq!(value["replacements"], 1);
        assert_eq!(value["lines_before"], 3);
        assert_eq!(value["lines_after"], 3);
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "alpha\nBETA!\ngamma\n"
        );
    }

    #[test]
    fn errors_when_missing_or_ambiguous() {
        let (_dir, cfg, file) = test_config_with_file("edit-err", "a.txt", "x x\n");
        let missing = edit(&cfg, &path_str(&file), "nope", "y", None, false).unwrap_err();
        assert_eq!(missing, "old_text not found in file");

        let ambiguous = edit(&cfg, &path_str(&file), "x", "y", None, false).unwrap_err();
        assert!(ambiguous.contains("matched 2 times"));
        // Unchanged on failure.
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "x x\n");
    }

    #[test]
    fn replace_all_and_empty_old_text() {
        let (_dir, cfg, file) = test_config_with_file("edit-all", "a.txt", "x x\n");
        let value = edit(&cfg, &path_str(&file), "x", "y", None, true).unwrap();
        assert_eq!(value["replacements"], 2);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "y y\n");

        let err = edit(&cfg, &path_str(&file), "", "y", None, false).unwrap_err();
        assert_eq!(err, "old_text must not be empty");
    }

    #[test]
    fn rejects_non_utf8_and_read_only() {
        let (dir, cfg, _) = test_config_with_file("edit-bin", "b.bin", "");
        std::fs::write(dir.join("b.bin"), [0xffu8, 0xfe, 0x41]).unwrap();
        let err = edit(&cfg, &path_str(&dir.join("b.bin")), "A", "B", None, false).unwrap_err();
        assert!(err.contains("not valid UTF-8"));

        let (_d, mut ro, file) = test_config_with_file("edit-ro", "a.txt", "abc");
        ro.read_only = true;
        let err = edit(&ro, &path_str(&file), "abc", "x", None, false).unwrap_err();
        assert_eq!(err, "Server is in read-only mode");
    }
}
