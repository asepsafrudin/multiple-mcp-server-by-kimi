//! Structured audit logging. Mirrors `shared/security.py::audit_log` and
//! `rust/mcp-core/src/audit.rs` so Python and Rust servers share one trail.

use std::path::Path;

use chrono::{SecondsFormat, Utc};
use sha2::{Digest, Sha256};

/// Append a JSON line to `<MCP_ROOT>/logs/audit.log` and return the 8-hex id.
pub fn append(
    mcp_root: &Path,
    action: &str,
    resource: &str,
    result: &str,
    metadata: Option<serde_json::Value>,
) -> Result<String, String> {
    let timestamp = Utc::now().to_rfc3339_opts(SecondsFormat::Micros, true);

    let full_hash = format!(
        "{:x}",
        Sha256::digest(format!("{action}:{resource}:{timestamp}").as_bytes())
    );
    let id = full_hash[..8].to_string();

    let entry = serde_json::json!({
        "id": id,
        "timestamp": timestamp,
        "action": action,
        "resource": resource,
        "result": result,
        "metadata": metadata.unwrap_or_else(|| serde_json::Value::Object(Default::default())),
    });

    let log_dir = mcp_root.join("logs");
    std::fs::create_dir_all(&log_dir).map_err(|e| e.to_string())?;

    let log_path = log_dir.join("audit.log");
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .map_err(|e| e.to_string())?;
    writeln!(file, "{entry}").map_err(|e| e.to_string())?;

    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::test_config;
    use serde_json::json;

    #[test]
    fn appends_expected_json_line() {
        let (dir, cfg) = test_config("audit");
        let id = append(
            &cfg.mcp_root,
            "octofs_write",
            "a.txt",
            "success",
            Some(json!({"root": dir.to_string_lossy(), "bytes": 3, "created": true})),
        )
        .unwrap();
        assert_eq!(id.len(), 8);
        assert!(id.chars().all(|c| c.is_ascii_hexdigit()));

        let text = std::fs::read_to_string(cfg.mcp_root.join("logs").join("audit.log")).unwrap();
        let entry: serde_json::Value = serde_json::from_str(text.trim()).unwrap();
        assert_eq!(entry["id"], id);
        assert_eq!(entry["action"], "octofs_write");
        assert_eq!(entry["resource"], "a.txt");
        assert_eq!(entry["result"], "success");
        assert_eq!(entry["metadata"]["bytes"], 3);
        assert!(entry["timestamp"].as_str().unwrap().ends_with('Z'));
    }
}
