//! `octofs_git` — whitelisted, read-only git subcommands inside a sandboxed root.

use std::path::Path;
use std::process::Stdio;
use std::sync::OnceLock;
use std::time::Duration;

use regex::Regex;
use serde_json::{json, Value};
use tokio::process::Command;

use crate::config::Config;
use crate::sandbox::SafePath;

const GIT_SUBCOMMANDS: &[&str] = &["status", "diff", "log", "show", "branch"];
const GIT_OUTPUT_LIMIT: usize = 50_000;

fn git_ref_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[A-Za-z0-9._/~^@{}+-]+$").expect("valid git ref regex"))
}

pub fn validate_ref(reference: Option<&str>) -> Result<Option<String>, String> {
    match reference {
        None => Ok(None),
        Some(r) => {
            if r.starts_with('-') || !git_ref_re().is_match(r) {
                return Err(format!("Unsafe git ref: {r:?}"));
            }
            Ok(Some(r.to_string()))
        }
    }
}

/// Build the argument vector for a whitelisted subcommand (pure, testable).
pub fn build_args(
    subcommand: &str,
    safe_ref: Option<&str>,
    path: Option<&str>,
    limit: i64,
    staged: bool,
) -> Result<Vec<String>, String> {
    if !GIT_SUBCOMMANDS.contains(&subcommand) {
        return Err(format!("Unsupported git subcommand: {subcommand}"));
    }
    let mut args: Vec<String> = Vec::new();
    let filter = |args: &mut Vec<String>| {
        if let Some(p) = path {
            args.push("--".to_string());
            args.push(p.to_string());
        }
    };
    match subcommand {
        "status" => args.extend(["status", "--short", "--branch"].map(String::from)),
        "diff" => {
            args.extend(["diff", "--no-color"].map(String::from));
            if staged {
                args.push("--staged".to_string());
            }
            if let Some(r) = safe_ref {
                args.push(r.to_string());
            }
            filter(&mut args);
        }
        "log" => {
            let bounded = limit.clamp(1, 500);
            args.extend(["log", "--oneline", "--decorate", "-n"].map(String::from));
            args.push(bounded.to_string());
            if let Some(r) = safe_ref {
                args.push(r.to_string());
            }
            filter(&mut args);
        }
        "show" => {
            args.extend(["show", "--no-color"].map(String::from));
            args.push(safe_ref.unwrap_or("HEAD").to_string());
            filter(&mut args);
        }
        _ => args.extend(["branch", "--list", "-vv"].map(String::from)),
    }
    Ok(args)
}

pub async fn git(
    config: &Config,
    root: &str,
    subcommand: &str,
    reference: Option<&str>,
    path: Option<&str>,
    limit: i64,
    staged: bool,
) -> Result<Value, String> {
    let repo = SafePath::new(root, config)?.path;
    let safe_ref = validate_ref(reference)?;
    let args = build_args(subcommand, safe_ref.as_deref(), path, limit, staged)?;
    run_git(&repo, &args, config.git_timeout_seconds).await
}

async fn run_git(root_path: &Path, args: &[String], timeout_secs: u64) -> Result<Value, String> {
    if !root_path.is_dir() {
        return Err(format!("Not a directory: {}", root_path.display()));
    }
    let mut cmd = Command::new("git");
    cmd.arg("-C")
        .arg(root_path)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let output = match tokio::time::timeout(Duration::from_secs(timeout_secs), cmd.output()).await {
        Ok(Ok(output)) => output,
        Ok(Err(err)) => {
            if err.kind() == std::io::ErrorKind::NotFound {
                return Err("git executable not found".to_string());
            }
            return Err(err.to_string());
        }
        Err(_) => return Err(format!("git timed out after {timeout_secs}s")),
    };

    if !output.status.success() {
        let code = output.status.code().unwrap_or(-1);
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let message = if !stderr.is_empty() { stderr } else { stdout };
        return Err(format!("git failed ({code}): {message}"));
    }

    let full = String::from_utf8_lossy(&output.stdout).into_owned();
    let truncated = full.chars().count() > GIT_OUTPUT_LIMIT;
    let output_str: String = if truncated {
        full.chars().take(GIT_OUTPUT_LIMIT).collect()
    } else {
        full
    };

    Ok(json!({
        "status": "ok",
        "command": format!("git {}", args.join(" ")),
        "output": output_str,
        "truncated": truncated,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{path_str, test_config};

    fn init_repo(dir: &Path) {
        let status = std::process::Command::new("git")
            .arg("init")
            .arg("-q")
            .arg(dir)
            .status();
        assert!(
            status.map(|s| s.success()).unwrap_or(false),
            "git init failed"
        );
    }

    #[test]
    fn validates_refs() {
        assert_eq!(validate_ref(None).unwrap(), None);
        assert_eq!(validate_ref(Some("main")).unwrap().as_deref(), Some("main"));
        assert_eq!(
            validate_ref(Some("HEAD~1")).unwrap().as_deref(),
            Some("HEAD~1")
        );
        assert!(validate_ref(Some("-x"))
            .unwrap_err()
            .contains("Unsafe git ref"));
        assert!(validate_ref(Some("main;rm -rf /"))
            .unwrap_err()
            .contains("Unsafe git ref"));
    }

    #[test]
    fn builds_expected_args() {
        assert_eq!(
            build_args("status", None, None, 20, false).unwrap(),
            vec!["status", "--short", "--branch"]
        );
        assert_eq!(
            build_args("log", Some("main"), Some("a.txt"), 9999, false).unwrap(),
            vec![
                "log",
                "--oneline",
                "--decorate",
                "-n",
                "500",
                "main",
                "--",
                "a.txt"
            ]
        );
        assert_eq!(
            build_args("log", None, None, 0, false).unwrap(),
            vec!["log", "--oneline", "--decorate", "-n", "1"]
        );
        assert_eq!(
            build_args("diff", None, None, 20, true).unwrap(),
            vec!["diff", "--no-color", "--staged"]
        );
        assert_eq!(
            build_args("show", None, None, 20, false).unwrap(),
            vec!["show", "--no-color", "HEAD"]
        );
        assert_eq!(
            build_args("branch", None, None, 20, false).unwrap(),
            vec!["branch", "--list", "-vv"]
        );
        assert!(build_args("push", None, None, 20, false)
            .unwrap_err()
            .contains("Unsupported git subcommand"));
    }

    #[tokio::test]
    async fn status_on_temp_repo() {
        let (dir, cfg) = test_config("git");
        init_repo(&dir);
        let value = git(&cfg, &path_str(&dir), "status", None, None, 20, false)
            .await
            .unwrap();
        assert_eq!(value["status"], "ok");
        assert_eq!(value["command"], "git status --short --branch");
        assert!(value["output"].as_str().unwrap().contains("##"));
        assert_eq!(value["truncated"], false);
    }

    #[tokio::test]
    async fn errors_for_bad_subcommand_bad_ref_and_non_repo() {
        let (dir, cfg) = test_config("git-err");
        let err = git(&cfg, &path_str(&dir), "push", None, None, 20, false)
            .await
            .unwrap_err();
        assert!(err.contains("Unsupported git subcommand"));

        let err = git(&cfg, &path_str(&dir), "log", Some("-c"), None, 20, false)
            .await
            .unwrap_err();
        assert!(err.contains("Unsafe git ref"));

        // Not a git repository → non-zero exit surfaces as "git failed".
        let err = git(&cfg, &path_str(&dir), "status", None, None, 20, false)
            .await
            .unwrap_err();
        assert!(err.starts_with("git failed ("), "unexpected error: {err}");
    }
}
