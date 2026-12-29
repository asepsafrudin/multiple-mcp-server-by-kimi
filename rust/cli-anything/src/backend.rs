//! HTTP client for stateful Python MCP servers via the `/cli/call` bridge.
//!
//! Each Python server (memory, knowledge, skills) registers `POST /cli/call`
//! and `GET /cli/health` through `shared/cli_bridge.py`. The CLI sends
//! `{"tool": "...", "arguments": {...}}` and unwraps `result` on success.

use std::time::Duration;

use serde_json::{json, Value};

pub const DEFAULT_MEMORY_URL: &str = "http://127.0.0.1:8001";
pub const DEFAULT_KNOWLEDGE_URL: &str = "http://127.0.0.1:8002";
pub const DEFAULT_SKILLS_URL: &str = "http://127.0.0.1:8003";
pub const DEFAULT_CORE_URL: &str = "http://127.0.0.1:8000";
pub const DEFAULT_OCTOFS_URL: &str = "http://127.0.0.1:8010";
pub const DEFAULT_GMAIL_URL: &str = "http://127.0.0.1:8004";
pub const DEFAULT_TELEGRAM_URL: &str = "http://127.0.0.1:8005";
pub const DEFAULT_MIKROTIK_URL: &str = "http://127.0.0.1:8008";
pub const DEFAULT_DOCUMENT_URL: &str = "http://127.0.0.1:8009";

pub struct BackendConfig {
    pub memory_url: String,
    pub knowledge_url: String,
    pub skills_url: String,
    pub core_url: String,
    pub octofs_url: String,
    pub gmail_url: String,
    pub telegram_url: String,
    pub mikrotik_url: String,
    pub document_url: String,
    pub timeout_seconds: f64,
}

impl BackendConfig {
    pub fn from_env() -> Self {
        Self {
            memory_url: env_or("CLI_ANYTHING_MEMORY_URL", DEFAULT_MEMORY_URL),
            knowledge_url: env_or("CLI_ANYTHING_KNOWLEDGE_URL", DEFAULT_KNOWLEDGE_URL),
            skills_url: env_or("CLI_ANYTHING_SKILLS_URL", DEFAULT_SKILLS_URL),
            core_url: env_or("CLI_ANYTHING_CORE_URL", DEFAULT_CORE_URL),
            octofs_url: env_or("CLI_ANYTHING_OCTOFS_URL", DEFAULT_OCTOFS_URL),
            gmail_url: env_or("CLI_ANYTHING_GMAIL_URL", DEFAULT_GMAIL_URL),
            telegram_url: env_or("CLI_ANYTHING_TELEGRAM_URL", DEFAULT_TELEGRAM_URL),
            mikrotik_url: env_or("CLI_ANYTHING_MIKROTIK_URL", DEFAULT_MIKROTIK_URL),
            document_url: env_or("CLI_ANYTHING_DOCUMENT_URL", DEFAULT_DOCUMENT_URL),
            timeout_seconds: std::env::var("CLI_ANYTHING_HTTP_TIMEOUT_SECONDS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(10.0),
        }
    }
}

fn env_or(key: &str, default: &str) -> String {
    std::env::var(key)
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| default.to_string())
}

pub fn client(timeout_seconds: f64) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs_f64(timeout_seconds.max(0.1)))
        .build()
        .map_err(|e| format!("failed to build HTTP client: {e}"))
}

/// Call a tool on a Python server via `POST {base}/cli/call`.
pub async fn call(
    client: &reqwest::Client,
    backend: &str,
    base_url: &str,
    tool: &str,
    arguments: Value,
) -> Result<Value, String> {
    let url = format!("{}/cli/call", base_url.trim_end_matches('/'));
    let payload = json!({ "tool": tool, "arguments": arguments });
    let response = client
        .post(&url)
        .json(&payload)
        .send()
        .await
        .map_err(|e| format!("backend unreachable: {backend} ({base_url}): {e}"))?;
    let status = response.status();
    let body: Value = response.json().await.map_err(|e| {
        format!(
            "invalid response from {backend} ({base_url}) [HTTP {}]: {e}",
            status.as_u16()
        )
    })?;
    if body.get("status").and_then(|v| v.as_str()) == Some("ok") {
        Ok(body.get("result").cloned().unwrap_or(Value::Null))
    } else {
        let error = body
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown backend error");
        Err(format!("{backend}: {error}"))
    }
}

/// Check `GET {base}/cli/health`.
pub async fn health(
    client: &reqwest::Client,
    backend: &str,
    base_url: &str,
) -> Result<Value, String> {
    let url = format!("{}/cli/health", base_url.trim_end_matches('/'));
    let response = client
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("backend unreachable: {backend} ({base_url}): {e}"))?;
    let status = response.status();
    let body: Value = response.json().await.map_err(|e| {
        format!(
            "invalid response from {backend} ({base_url}) [HTTP {}]: {e}",
            status.as_u16()
        )
    })?;
    if body.get("status").and_then(|v| v.as_str()) == Some("ok") {
        Ok(body)
    } else {
        Err(format!("{backend}: unhealthy (HTTP {})", status.as_u16()))
    }
}

/// TCP reachability check for MCP-only servers (core/octofs) that do not expose
/// the `/cli/health` bridge.
pub async fn tcp_health(backend: &str, base_url: &str, timeout: Duration) -> Result<Value, String> {
    let host_port = base_url
        .trim_start_matches("http://")
        .trim_start_matches("https://")
        .trim_end_matches('/');
    let addr = host_port.split('/').next().unwrap_or(host_port);
    match tokio::time::timeout(timeout, tokio::net::TcpStream::connect(addr)).await {
        Ok(Ok(_)) => Ok(json!({ "status": "ok", "backend": backend, "url": base_url })),
        Ok(Err(e)) => Err(format!("backend unreachable: {backend} ({base_url}): {e}")),
        Err(_) => Err(format!("backend timeout: {backend} ({base_url})")),
    }
}
