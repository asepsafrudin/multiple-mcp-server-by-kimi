//! Structured audit logging. Mirrors `servers/core/security.py::audit_log`.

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
    let timestamp = Utc::now().to_rfc3339_opts(SecondsFormat::Micros, false);

    let id = format!(
        "{:x}",
        Sha256::digest(format!("{action}:{resource}:{timestamp}").as_bytes())
    );
    let id = id[..8].to_string();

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
