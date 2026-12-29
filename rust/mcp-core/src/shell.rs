//! Shell execution with strict command whitelisting and sandboxing.
//! Mirrors `servers/core/shell.py`.

use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use serde_json::json;

use crate::config::Config;
use crate::security::is_path_allowed;

/// Whitelisted bare command names (copied verbatim from `servers/core/shell.py`).
const ALLOWED_COMMANDS: &[&str] = &[
    "bash", "cat", "cd", "chmod", "chown", "cp", "curl", "cut", "date", "df", "diff", "du", "echo",
    "env", "find", "git", "grep", "head", "htop", "kill", "less", "ln", "ls", "make", "mkdir",
    "mv", "node", "npm", "npx", "pgrep", "pip", "ps", "pwd", "python3", "pytest", "rg", "rm",
    "rmdir", "rsync", "scp", "sed", "sh", "sort", "ssh", "tail", "tar", "tee", "top", "touch",
    "tr", "unzip", "wc", "wget", "which", "whoami", "xargs", "yarn", "zip",
];

/// Shell metacharacters rejected outside of quotes (mirrors `_DANGEROUS_CHARS`).
const DANGEROUS_CHARS: &[char] = &[';', '&', '|', '`', '$', '\n', '\r'];

/// Parse and validate a command string, returning its arguments.
fn validate_command(command: &str) -> Result<Vec<String>, String> {
    if command.chars().any(|c| DANGEROUS_CHARS.contains(&c)) {
        return Err("Shell metacharacters (; & | ` $ newline) are not allowed. \
             Run a single whitelisted command with arguments."
            .to_string());
    }

    let parts = shell_words::split(command).map_err(|e| format!("Invalid command string: {e}"))?;
    if parts.is_empty() {
        return Err("Empty command".to_string());
    }

    let executable = Path::new(&parts[0]);
    let cmd_name = executable
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();

    if executable.is_absolute() && !executable.exists() {
        return Err(format!("Command not found: {}", executable.display()));
    }

    if !executable.is_absolute() && !ALLOWED_COMMANDS.contains(&cmd_name.as_str()) {
        return Err(format!("Command '{cmd_name}' is not in the allowed list"));
    }

    Ok(parts)
}

pub async fn run_shell(
    command: &str,
    cwd: Option<&str>,
    timeout: u64,
    env_extras: Option<HashMap<String, String>>,
    config: &Config,
) -> Result<serde_json::Value, String> {
    let timeout = timeout.min(300);
    let parts = validate_command(command)?;

    let workdir = match cwd {
        Some(c) => {
            let resolved = crate::security::resolve_path(c);
            if !is_path_allowed(c, config) {
                return Err(format!("Working directory not allowed: {c}"));
            }
            resolved
        }
        None => std::env::current_dir().map_err(|e| e.to_string())?,
    };
    if !workdir.exists() {
        return Err(format!(
            "Working directory does not exist: {}",
            workdir.display()
        ));
    }

    let mut cmd = tokio::process::Command::new(&parts[0]);
    cmd.args(&parts[1..])
        .current_dir(&workdir)
        .kill_on_drop(true);
    if let Some(extras) = env_extras {
        for (k, v) in extras {
            cmd.env(k, v);
        }
    }

    let child = cmd.spawn().map_err(|e| e.to_string())?;
    let output = tokio::time::timeout(Duration::from_secs(timeout), child.wait_with_output())
        .await
        .map_err(|_| format!("Command timed out after {timeout}s"))?
        .map_err(|e| e.to_string())?;

    Ok(json!({
        "success": output.status.success(),
        "returncode": output.status.code(),
        "stdout": String::from_utf8_lossy(&output.stdout),
        "stderr": String::from_utf8_lossy(&output.stderr),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_metacharacters() {
        assert!(validate_command("ls; rm -rf /").is_err());
        assert!(validate_command("echo $HOME").is_err());
        assert!(validate_command("cat a.txt | wc -l").is_err());
    }

    #[test]
    fn allows_whitelisted_command() {
        let parts = validate_command("ls -la").unwrap();
        assert_eq!(parts, vec!["ls", "-la"]);
    }

    #[test]
    fn rejects_non_whitelisted_command() {
        assert!(validate_command("evil-binary --flag").is_err());
    }

    #[test]
    fn rejects_empty_command() {
        assert!(validate_command("").is_err());
    }
}
