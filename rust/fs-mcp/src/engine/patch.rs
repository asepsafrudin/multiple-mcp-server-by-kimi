//! `octofs_patch` — apply a unified diff to one file after validating context.

use std::sync::OnceLock;

use regex::Regex;
use serde_json::{json, Value};

use super::write::atomic_write;
use super::{decode, python_splitlines, resolve_path};
use crate::config::Config;

fn hunk_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@").expect("valid hunk regex")
    })
}

/// Parsed hunk: `(old_start, old_count, new_count, body_lines)`.
type Hunk = (i64, i64, i64, Vec<String>);

fn parse_hunks(patch_text: &str) -> Result<Vec<Hunk>, String> {
    let raw = python_splitlines(patch_text);
    let re = hunk_re();
    let mut hunks: Vec<Hunk> = Vec::new();
    let mut index = 0usize;
    while index < raw.len() {
        let Some(caps) = re.captures(&raw[index]) else {
            index += 1;
            continue;
        };
        let old_start: i64 = caps[1].parse::<i64>().map_err(|e| e.to_string())?;
        let old_count: i64 = caps
            .get(2)
            .map(|m| m.as_str().parse().unwrap_or(1))
            .unwrap_or(1);
        let new_count: i64 = caps
            .get(4)
            .map(|m| m.as_str().parse().unwrap_or(1))
            .unwrap_or(1);
        index += 1;
        let mut body: Vec<String> = Vec::new();
        let mut seen_old = 0i64;
        let mut seen_new = 0i64;
        while index < raw.len() && (seen_old < old_count || seen_new < new_count) {
            let mut line = raw[index].clone();
            if line.starts_with("\\ No newline at end of file") {
                index += 1;
                continue;
            }
            if line.starts_with("diff ") || line.starts_with("index ") || re.is_match(&line) {
                break;
            }
            if line.is_empty() {
                line = " ".to_string();
            }
            let tag = line.chars().next().unwrap_or('\0');
            match tag {
                ' ' => {
                    seen_old += 1;
                    seen_new += 1;
                }
                '-' => seen_old += 1,
                '+' => seen_new += 1,
                _ => break,
            }
            body.push(line);
            index += 1;
        }
        if seen_old != old_count || seen_new != new_count {
            return Err(format!(
                "Malformed hunk at line {old_start}: expected -{old_count}/+{new_count}, got -{seen_old}/+{seen_new}"
            ));
        }
        hunks.push((old_start, old_count, new_count, body));
    }
    if hunks.is_empty() {
        return Err("No unified diff hunks found in patch".to_string());
    }
    Ok(hunks)
}

pub fn patch(
    config: &Config,
    path: &str,
    patch_text: &str,
    root: Option<&str>,
) -> Result<Value, String> {
    if config.read_only {
        return Err("Server is in read-only mode".to_string());
    }
    let target = resolve_path(config, path, root)?;
    if !target.is_file() {
        return Err(format!("Not a file: {}", target.display()));
    }
    let data = std::fs::read(&target).map_err(|e| e.to_string())?;
    let original = decode(&data, false)?;
    let eol = if original.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let trailing_newline = original.ends_with('\n') || original.ends_with('\r');
    let lines = python_splitlines(&original);
    let hunks = parse_hunks(patch_text)?;

    let mut result: Vec<String> = Vec::new();
    let mut cursor: usize = 0;
    for (old_start, old_count, _new_count, body) in &hunks {
        let target_index: i64 = if *old_count > 0 {
            old_start - 1
        } else {
            *old_start
        };
        if target_index < cursor as i64 {
            return Err(format!(
                "Overlapping or out-of-order hunk at line {old_start}"
            ));
        }
        if target_index > lines.len() as i64 {
            return Err(format!(
                "Hunk line {old_start} is beyond end of file ({} lines)",
                lines.len()
            ));
        }
        let old_chunk: Vec<&str> = body
            .iter()
            .filter(|l| matches!(l.chars().next(), Some(' ') | Some('-')))
            .map(|l| &l[1..])
            .collect();
        let new_chunk: Vec<&str> = body
            .iter()
            .filter(|l| matches!(l.chars().next(), Some(' ') | Some('+')))
            .map(|l| &l[1..])
            .collect();
        let ti = target_index as usize;
        let end = (ti + old_chunk.len()).min(lines.len());
        let actual: Vec<&str> = lines[ti..end].iter().map(|s| s.as_str()).collect();
        if actual != old_chunk {
            return Err(format!("Context mismatch for hunk at line {old_start}"));
        }
        result.extend(lines[cursor..ti].iter().cloned());
        result.extend(new_chunk.into_iter().map(|s| s.to_string()));
        cursor = ti + old_chunk.len();
    }
    result.extend(lines[cursor..].iter().cloned());

    let mut updated = result.join(eol);
    if trailing_newline && !result.is_empty() {
        updated.push_str(eol);
    }
    atomic_write(&target, &updated)?;

    Ok(json!({
        "status": "ok",
        "path": target.to_string_lossy(),
        "hunks_applied": hunks.len(),
        "lines_before": lines.len(),
        "lines_after": result.len(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{path_str, test_config_with_file};

    const ORIGINAL: &str = "alpha\nbeta\ngamma\ndelta\n";

    #[test]
    fn applies_single_hunk() {
        let (_dir, cfg, file) = test_config_with_file("patch", "a.txt", ORIGINAL);
        let patch_text = "@@ -2,2 +2,2 @@\n-beta\n+BETA\n gamma\n";
        let value = patch(&cfg, &path_str(&file), patch_text, None).unwrap();
        assert_eq!(value["status"], "ok");
        assert_eq!(value["hunks_applied"], 1);
        assert_eq!(value["lines_before"], 4);
        assert_eq!(value["lines_after"], 4);
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "alpha\nBETA\ngamma\ndelta\n"
        );
    }

    #[test]
    fn applies_multiple_hunks_with_insert() {
        let (_dir, cfg, file) = test_config_with_file("patch-multi", "a.txt", ORIGINAL);
        let patch_text = concat!(
            "--- a/a.txt\n",
            "+++ b/a.txt\n",
            "@@ -1,2 +1,2 @@\n",
            " alpha\n",
            "-beta\n",
            "+BETA\n",
            "@@ -4,1 +4,2 @@\n",
            " delta\n",
            "+epsilon\n",
        );
        let value = patch(&cfg, &path_str(&file), patch_text, None).unwrap();
        assert_eq!(value["hunks_applied"], 2);
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "alpha\nBETA\ngamma\ndelta\nepsilon\n"
        );
    }

    #[test]
    fn preserves_crlf() {
        let (_dir, cfg, file) = test_config_with_file("patch-crlf", "a.txt", "one\r\ntwo\r\n");
        let patch_text = "@@ -2,1 +2,1 @@\n-two\n+TWO\n";
        patch(&cfg, &path_str(&file), patch_text, None).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "one\r\nTWO\r\n");
    }

    #[test]
    fn rejects_context_mismatch_and_malformed_and_empty() {
        let (_dir, cfg, file) = test_config_with_file("patch-err", "a.txt", ORIGINAL);

        let mismatch = "@@ -2,1 +2,1 @@\n-WRONG\n+RIGHT\n";
        let err = patch(&cfg, &path_str(&file), mismatch, None).unwrap_err();
        assert!(err.contains("Context mismatch"));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), ORIGINAL);

        let malformed = "@@ -2,2 +2,2 @@\n-beta\n+BETA\n";
        let err = patch(&cfg, &path_str(&file), malformed, None).unwrap_err();
        assert!(err.contains("Malformed hunk"));

        let err = patch(&cfg, &path_str(&file), "no hunks here", None).unwrap_err();
        assert_eq!(err, "No unified diff hunks found in patch");
    }

    #[test]
    fn rejects_overlapping_hunks() {
        let (_dir, cfg, file) = test_config_with_file("patch-overlap", "a.txt", ORIGINAL);
        let patch_text = "@@ -3,1 +3,1 @@\n-gamma\n+G\n@@ -2,1 +2,1 @@\n-beta\n+B\n";
        let err = patch(&cfg, &path_str(&file), patch_text, None).unwrap_err();
        assert!(err.contains("Overlapping or out-of-order hunk"));
    }
}
