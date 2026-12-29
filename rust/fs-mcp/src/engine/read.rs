//! `octofs_read` — read a UTF-8 text file with line numbers and caps.

use serde_json::{json, Value};

use super::{decode, python_splitlines, resolve_path};
use crate::config::Config;

pub fn read(
    config: &Config,
    path: &str,
    root: Option<&str>,
    start_line: i64,
    end_line: Option<i64>,
    max_chars: usize,
) -> Result<Value, String> {
    let target = resolve_path(config, path, root)?;
    if !target.is_file() {
        return Err(format!("Not a file: {}", target.display()));
    }
    let size = std::fs::metadata(&target).map_err(|e| e.to_string())?.len();
    let max_bytes = config.max_file_size_bytes;
    if size > max_bytes {
        return Err(format!(
            "File too large ({size} bytes > limit {max_bytes} bytes)"
        ));
    }
    let data = std::fs::read(&target).map_err(|e| e.to_string())?;
    let text = decode(&data, true)?;
    let lines = python_splitlines(&text);
    let total = lines.len() as i64;

    let start = start_line.max(1);
    let end = match end_line {
        None => total,
        Some(e) if e < 0 => total,
        Some(e) => e.min(total),
    };

    let mut numbered: Vec<String> = Vec::new();
    let mut used: usize = 0;
    let mut limited = false;
    if start <= total {
        for lineno in start..=end {
            let rendered = format!("{:>6}\t{}", lineno, lines[(lineno - 1) as usize]);
            let rendered_chars = rendered.chars().count();
            if used + rendered_chars + 1 > max_chars {
                limited = true;
                break;
            }
            used += rendered_chars + 1;
            numbered.push(rendered);
        }
    }
    let end_actual = if numbered.is_empty() {
        start - 1
    } else {
        start + numbered.len() as i64 - 1
    };

    Ok(json!({
        "status": "ok",
        "path": target.to_string_lossy(),
        "content": numbered.join("\n"),
        "start_line": start,
        "end_line": end_actual,
        "total_lines": total,
        "truncated": limited,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{path_str, test_config_with_file};

    #[test]
    fn numbers_lines_and_respects_range() {
        let (dir, cfg, file) = test_config_with_file("read", "a.txt", "one\ntwo\nthree\n");
        let value = read(&cfg, &path_str(&file), None, 2, Some(3), 50_000).unwrap();
        assert_eq!(value["status"], "ok");
        assert_eq!(value["content"], "     2\ttwo\n     3\tthree");
        assert_eq!(value["start_line"], 2);
        assert_eq!(value["end_line"], 3);
        assert_eq!(value["total_lines"], 3);
        assert_eq!(value["truncated"], false);
        assert_eq!(value["path"], path_str(&dir.join("a.txt")));
    }

    #[test]
    fn negative_end_line_means_to_eof() {
        let (_dir, cfg, file) = test_config_with_file("read-neg", "a.txt", "a\nb\n");
        let value = read(&cfg, &path_str(&file), None, 1, Some(-1), 50_000).unwrap();
        assert_eq!(value["content"], "     1\ta\n     2\tb");
        assert_eq!(value["end_line"], 2);
    }

    #[test]
    fn truncates_by_max_chars() {
        let (_dir, cfg, file) = test_config_with_file("read-cap", "a.txt", "aaaa\nbbbb\ncccc\n");
        // Each rendered line is 6+1+4 = 11 chars, +1 separator = 12.
        let value = read(&cfg, &path_str(&file), None, 1, None, 25).unwrap();
        assert_eq!(value["end_line"], 2);
        assert_eq!(value["truncated"], true);
        let content = value["content"].as_str().unwrap();
        assert!(content.contains("     1\taaaa"));
        assert!(content.contains("     2\tbbbb"));
        assert!(!content.contains("cccc"));
    }

    #[test]
    fn rejects_binary_and_non_file() {
        let (dir, cfg, _) = test_config_with_file("read-bin", "b.bin", "");
        std::fs::write(dir.join("b.bin"), [0u8, 1, 2]).unwrap();
        let err = read(&cfg, &path_str(&dir.join("b.bin")), None, 1, None, 100).unwrap_err();
        assert_eq!(err, "Binary file is not supported");

        let err2 = read(&cfg, &path_str(&dir), None, 1, None, 100).unwrap_err();
        assert!(err2.starts_with("Not a file:"));
    }

    #[test]
    fn enforces_max_file_size() {
        let (_dir, mut cfg, file) = test_config_with_file("read-size", "a.txt", "1234567890");
        cfg.max_file_size_bytes = 4;
        let err = read(&cfg, &path_str(&file), None, 1, None, 100).unwrap_err();
        assert!(err.contains("File too large"));
    }

    #[test]
    fn start_beyond_eof_returns_empty_content() {
        let (_dir, cfg, file) = test_config_with_file("read-eof", "a.txt", "one\n");
        let value = read(&cfg, &path_str(&file), None, 5, None, 100).unwrap();
        assert_eq!(value["content"], "");
        assert_eq!(value["end_line"], 4);
        assert_eq!(value["total_lines"], 1);
    }
}
