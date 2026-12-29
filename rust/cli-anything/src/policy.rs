//! Per-agent permission policy for `cli-anything`.
//!
//! Policy file (JSON) path: `--policy` > `CLI_ANYTHING_POLICY` >
//! `<MCP_ROOT>/config/cli_anything_policy.json` (if present).
//! Agent name: `--agent` > `CLI_ANYTHING_AGENT` > `default_agent` > `default`.
//!
//! Patterns are matched against `"<group> <command>"` (e.g. `fs write`,
//! `bridge mikrotik identity`) with `*` as a wildcard.

use std::collections::HashMap;
use std::path::Path;

use serde::Deserialize;
use serde_json::Value;

#[derive(Debug, Deserialize, Default)]
pub struct PolicyFile {
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub default_agent: Option<String>,
    #[serde(default)]
    pub agents: HashMap<String, AgentPolicy>,
}

#[derive(Debug, Deserialize, Default, Clone)]
pub struct AgentPolicy {
    #[serde(default)]
    pub read_only: bool,
    #[serde(default)]
    pub allow: Vec<String>,
    #[serde(default)]
    pub deny: Vec<String>,
    #[serde(default)]
    pub allowed_directories: Option<Vec<String>>,
    #[serde(default)]
    pub require_force: Vec<String>,
    #[serde(default)]
    pub redact_audit_fields: Vec<String>,
}

pub struct Policy {
    pub agent: String,
    pub agent_policy: AgentPolicy,
}

impl Policy {
    pub fn load(path: Option<&Path>, agent: Option<&str>) -> Result<Policy, String> {
        let Some(path) = path else {
            return Ok(Policy {
                agent: agent.unwrap_or("default").to_string(),
                agent_policy: AgentPolicy::default(),
            });
        };
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("failed to read policy {}: {e}", path.display()))?;
        let file: PolicyFile = serde_json::from_str(&text)
            .map_err(|e| format!("invalid policy {}: {e}", path.display()))?;
        if file.version != 0 && file.version != 1 {
            return Err(format!("unsupported policy version: {}", file.version));
        }
        let requested = agent
            .map(String::from)
            .or(file.default_agent.clone())
            .unwrap_or_else(|| "default".to_string());
        let agent_policy = file
            .agents
            .get(&requested)
            .cloned()
            .ok_or_else(|| format!("agent not found in policy: {requested}"))?;
        Ok(Policy {
            agent: requested,
            agent_policy,
        })
    }

    pub fn check_command(&self, command: &str, force: bool) -> Result<(), String> {
        if self
            .agent_policy
            .deny
            .iter()
            .any(|p| pattern_matches(p, command))
        {
            return Err(format!(
                "command denied by policy for agent '{}': {command}",
                self.agent
            ));
        }
        if !self.agent_policy.allow.is_empty()
            && !self
                .agent_policy
                .allow
                .iter()
                .any(|p| pattern_matches(p, command))
        {
            return Err(format!(
                "command not allowed by policy for agent '{}': {command}",
                self.agent
            ));
        }
        if self
            .agent_policy
            .require_force
            .iter()
            .any(|p| pattern_matches(p, command))
            && !force
        {
            return Err(format!(
                "command requires --force for agent '{}': {command}",
                self.agent
            ));
        }
        Ok(())
    }

    /// Redact sensitive keys in an audit metadata object in place.
    pub fn redact(&self, value: &mut Value) {
        if self.agent_policy.redact_audit_fields.is_empty() {
            return;
        }
        if let Value::Object(map) = value {
            for (key, val) in map.iter_mut() {
                if self
                    .agent_policy
                    .redact_audit_fields
                    .iter()
                    .any(|p| pattern_matches(p, key))
                {
                    *val = Value::String("<redacted>".to_string());
                }
            }
        }
    }
}

/// Simple glob matcher supporting `*` (matches any sequence, including empty).
pub fn pattern_matches(pattern: &str, target: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    if parts.len() == 1 {
        return pattern == target;
    }
    let mut rest = target;
    if let Some(first) = parts.first() {
        if !first.is_empty() {
            if !rest.starts_with(first) {
                return false;
            }
            rest = &rest[first.len()..];
        }
    }
    for (i, part) in parts.iter().enumerate().skip(1) {
        if part.is_empty() {
            continue;
        }
        if i == parts.len() - 1 {
            return rest.ends_with(part);
        }
        match rest.find(part) {
            Some(idx) => rest = &rest[idx + part.len()..],
            None => return false,
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wildcard_patterns() {
        assert!(pattern_matches("*", "fs write"));
        assert!(pattern_matches("fs *", "fs write"));
        assert!(pattern_matches("bridge *", "bridge mikrotik identity"));
        assert!(pattern_matches("fs write", "fs write"));
        assert!(!pattern_matches("fs read", "fs write"));
        assert!(!pattern_matches("bridge *", "fs write"));
        assert!(pattern_matches("*.write", "fs.write"));
    }

    #[test]
    fn policy_checks_allow_deny_force() {
        let policy = Policy {
            agent: "safe".to_string(),
            agent_policy: AgentPolicy {
                read_only: false,
                allow: vec!["*".to_string()],
                deny: vec!["bridge *".to_string()],
                allowed_directories: None,
                require_force: vec!["fs write".to_string()],
                redact_audit_fields: vec!["password".to_string()],
            },
        };
        assert!(policy.check_command("fs read", false).is_ok());
        assert!(policy
            .check_command("bridge mikrotik identity", false)
            .is_err());
        assert!(policy.check_command("fs write", false).is_err());
        assert!(policy.check_command("fs write", true).is_ok());
    }

    #[test]
    fn redacts_sensitive_fields() {
        let policy = Policy {
            agent: "safe".to_string(),
            agent_policy: AgentPolicy {
                redact_audit_fields: vec!["password".to_string(), "token".to_string()],
                ..Default::default()
            },
        };
        let mut value = serde_json::json!({"password": "x", "token": "y", "ok": 1});
        policy.redact(&mut value);
        assert_eq!(value["password"], "<redacted>");
        assert_eq!(value["token"], "<redacted>");
        assert_eq!(value["ok"], 1);
    }
}
