//! MCP core tools server — Rust drop-in replacement for `servers/core`.
//!
//! Exposes the same 15 tools as `servers/core/server.py`, using RMCP's
//! `#[tool_router]` + `#[tool_handler]` macros and the stdio transport.

use std::collections::HashMap;
use std::sync::Arc;

use mcp_core_rs::{audit, config, filesystem, security, shell, system, web};
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, ContentBlock};
use rmcp::transport::stdio;
use rmcp::transport::streamable_http_server::{
    session::local::LocalSessionManager, StreamableHttpServerConfig, StreamableHttpService,
};
use rmcp::{tool, tool_handler, tool_router, ErrorData, ServerHandler, ServiceExt};
use schemars::JsonSchema;
use serde::Deserialize;

// ---------------------------------------------------------------------------
// Default values (shared by `serde(default = ...)` and `schemars(default = ...)`).
// ---------------------------------------------------------------------------

fn d_encoding() -> String {
    "utf-8".to_string()
}
fn d_dot() -> String {
    ".".to_string()
}
fn d_false() -> bool {
    false
}
fn d_true() -> bool {
    true
}
fn d_50() -> usize {
    50
}
fn d_60() -> u64 {
    60
}
fn d_30() -> u64 {
    30
}
fn d_10() -> u64 {
    10
}
fn d_10000() -> usize {
    10_000
}
fn d_1000() -> usize {
    1_000
}
fn d_sha256() -> String {
    "sha256".to_string()
}

// ---------------------------------------------------------------------------
// Tool parameter schemas (mirror the Python `@mcp.tool()` signatures).
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize, JsonSchema)]
struct ReadFileParams {
    path: String,
    #[serde(default = "d_encoding")]
    #[schemars(default = "d_encoding")]
    encoding: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct WriteFileParams {
    path: String,
    content: String,
    #[serde(default = "d_encoding")]
    #[schemars(default = "d_encoding")]
    encoding: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct ListDirectoryParams {
    #[serde(default = "d_dot")]
    #[schemars(default = "d_dot")]
    path: String,
    #[serde(default = "d_false")]
    #[schemars(default = "d_false")]
    show_hidden: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct SearchFilesParams {
    directory: String,
    pattern: String,
    #[serde(default = "d_true")]
    #[schemars(default = "d_true")]
    recursive: bool,
    #[serde(default = "d_50")]
    #[schemars(default = "d_50")]
    max_results: usize,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct DeleteFileParams {
    path: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct MoveFileParams {
    source: String,
    destination: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct RunShellParams {
    command: String,
    cwd: Option<String>,
    #[serde(default = "d_60")]
    #[schemars(default = "d_60")]
    timeout: u64,
    env_extras: Option<HashMap<String, String>>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct GetEnvVariableParams {
    name: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct FetchUrlParams {
    url: String,
    #[serde(default = "d_true")]
    #[schemars(default = "d_true")]
    extract_text: bool,
    #[serde(default = "d_30")]
    #[schemars(default = "d_30")]
    timeout: u64,
    #[serde(default = "d_10000")]
    #[schemars(default = "d_10000")]
    max_chars: usize,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct CheckUrlStatusParams {
    url: String,
    #[serde(default = "d_10")]
    #[schemars(default = "d_10")]
    timeout: u64,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct ValidateInputParams {
    value: String,
    schema_type: String,
    #[serde(default = "d_1000")]
    #[schemars(default = "d_1000")]
    max_length: usize,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct SanitizeStringParams {
    text: String,
    #[serde(default = "d_10000")]
    #[schemars(default = "d_10000")]
    max_length: usize,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct AuditLogParams {
    action: String,
    resource: String,
    result: String,
    metadata: Option<serde_json::Map<String, serde_json::Value>>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct HashStringParams {
    text: String,
    #[serde(default = "d_sha256")]
    #[schemars(default = "d_sha256")]
    algorithm: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct CliAnythingParams {
    /// Command group: fs, memory, hindsight, knowledge, skill, sys, net, doc, bridge
    namespace: String,
    /// Command name inside the group (e.g. "tree", "store", "mikrotik identity")
    operation: String,
    /// Structured arguments matching `cli-anything describe <namespace> <operation> --json`
    #[serde(default)]
    #[schemars(default)]
    arguments: Option<serde_json::Map<String, serde_json::Value>>,
    /// Optional agent name for permission policy
    #[serde(default)]
    #[schemars(default)]
    agent: Option<String>,
    /// Confirm sensitive operations required by policy
    #[serde(default)]
    #[schemars(default)]
    force: Option<bool>,
}

// ---------------------------------------------------------------------------
// Server service
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct CoreTools {
    config: Arc<config::Config>,
    enabled_tools: Option<Vec<String>>,
}

fn ok_text(s: impl Into<String>) -> CallToolResult {
    CallToolResult::success(vec![ContentBlock::text(s)])
}

fn ok_json(v: serde_json::Value) -> CallToolResult {
    CallToolResult::success(vec![ContentBlock::text(v.to_string())])
}

fn tool_err(e: impl Into<String>) -> CallToolResult {
    CallToolResult::error(vec![ContentBlock::text(e)])
}

#[tool_router(router = core_router)]
impl CoreTools {
    #[tool(description = "Read a text file from an allowed directory.")]
    async fn read_file(
        &self,
        Parameters(p): Parameters<ReadFileParams>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(
            match filesystem::read_file(&p.path, &p.encoding, &self.config) {
                Ok(text) => ok_text(text),
                Err(e) => tool_err(e),
            },
        )
    }

    #[tool(description = "Write text content to a file inside an allowed directory.")]
    async fn write_file(
        &self,
        Parameters(p): Parameters<WriteFileParams>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(
            match filesystem::write_file(&p.path, &p.content, &p.encoding, &self.config) {
                Ok(msg) => ok_text(msg),
                Err(e) => tool_err(e),
            },
        )
    }

    #[tool(description = "List directory contents with basic metadata.")]
    async fn list_directory(
        &self,
        Parameters(p): Parameters<ListDirectoryParams>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(
            match filesystem::list_directory(&p.path, p.show_hidden, &self.config) {
                Ok(value) => ok_json(value),
                Err(e) => tool_err(e),
            },
        )
    }

    #[tool(description = "Search files by glob pattern inside an allowed directory.")]
    async fn search_files(
        &self,
        Parameters(p): Parameters<SearchFilesParams>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(
            match filesystem::search_files(
                &p.directory,
                &p.pattern,
                p.recursive,
                p.max_results,
                &self.config,
            ) {
                Ok(value) => ok_json(value),
                Err(e) => tool_err(e),
            },
        )
    }

    #[tool(description = "Delete a file. This operation cannot be undone.")]
    async fn delete_file(
        &self,
        Parameters(p): Parameters<DeleteFileParams>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(match filesystem::delete_file(&p.path, &self.config) {
            Ok(msg) => ok_text(msg),
            Err(e) => tool_err(e),
        })
    }

    #[tool(description = "Move or rename a file within allowed directories.")]
    async fn move_file(
        &self,
        Parameters(p): Parameters<MoveFileParams>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(
            match filesystem::move_file(&p.source, &p.destination, &self.config) {
                Ok(msg) => ok_text(msg),
                Err(e) => tool_err(e),
            },
        )
    }

    #[tool(
        description = "Run a single whitelisted shell command inside an allowed working directory."
    )]
    async fn run_shell(
        &self,
        Parameters(p): Parameters<RunShellParams>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(
            match shell::run_shell(
                &p.command,
                p.cwd.as_deref(),
                p.timeout,
                p.env_extras,
                &self.config,
            )
            .await
            {
                Ok(value) => ok_json(value),
                Err(e) => tool_err(e),
            },
        )
    }

    #[tool(description = "Return host system statistics (CPU, memory, OS, Python version).")]
    async fn get_system_info(&self) -> Result<CallToolResult, ErrorData> {
        Ok(ok_json(system::get_system_info()))
    }

    #[tool(description = "Read a non-sensitive environment variable.")]
    async fn get_env_variable(
        &self,
        Parameters(p): Parameters<GetEnvVariableParams>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(ok_json(system::get_env_variable(&p.name)))
    }

    #[tool(description = "Fetch content from a URL; optionally strip HTML tags.")]
    async fn fetch_url(
        &self,
        Parameters(p): Parameters<FetchUrlParams>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(
            match web::fetch_url(&p.url, p.extract_text, p.timeout, p.max_chars).await {
                Ok(value) => ok_json(value),
                Err(e) => tool_err(e),
            },
        )
    }

    #[tool(description = "Check whether a URL is reachable via HEAD request.")]
    async fn check_url_status(
        &self,
        Parameters(p): Parameters<CheckUrlStatusParams>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(match web::check_url_status(&p.url, p.timeout).await {
            Ok(value) => ok_json(value),
            Err(e) => tool_err(e),
        })
    }

    #[tool(
        description = "Validate an input string against a schema (email, url, uuid, alphanumeric, safe_string)."
    )]
    async fn validate_input(
        &self,
        Parameters(p): Parameters<ValidateInputParams>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(ok_json(security::validate_input(
            &p.value,
            &p.schema_type,
            p.max_length,
        )))
    }

    #[tool(description = "Sanitize a string by removing dangerous characters.")]
    async fn sanitize_string(
        &self,
        Parameters(p): Parameters<SanitizeStringParams>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(ok_text(security::sanitize_string(&p.text, p.max_length)))
    }

    #[tool(description = "Append a structured audit log entry.")]
    async fn audit_log(
        &self,
        Parameters(p): Parameters<AuditLogParams>,
    ) -> Result<CallToolResult, ErrorData> {
        let metadata = p.metadata.map(serde_json::Value::Object);
        Ok(
            match audit::append(
                &self.config.mcp_root,
                &p.action,
                &p.resource,
                &p.result,
                metadata,
            ) {
                Ok(id) => ok_text(id),
                Err(e) => tool_err(e),
            },
        )
    }

    #[tool(description = "Hash a string using sha256, sha512, or md5 (md5 for checksums only).")]
    async fn hash_string(
        &self,
        Parameters(p): Parameters<HashStringParams>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(match security::hash_string(&p.text, &p.algorithm) {
            Ok(hash) => ok_text(hash),
            Err(e) => tool_err(e),
        })
    }

    #[tool(
        description = "Invoke cli-anything with structured arguments (namespace, operation, arguments). Whitelisted namespaces; no shell interpolation. Use cli-anything describe <namespace> <operation> --json for the argument schema."
    )]
    async fn cli_anything(
        &self,
        Parameters(p): Parameters<CliAnythingParams>,
    ) -> Result<CallToolResult, ErrorData> {
        const ALLOWED: &[&str] = &[
            "fs",
            "memory",
            "hindsight",
            "knowledge",
            "skill",
            "sys",
            "net",
            "doc",
            "bridge",
        ];
        if !ALLOWED.contains(&p.namespace.as_str()) {
            return Ok(tool_err(format!(
                "namespace not allowed: {} (allowed: {})",
                p.namespace,
                ALLOWED.join(", ")
            )));
        }
        let allow_bridge = std::env::var("CLI_ANYTHING_FACADE_ALLOW_BRIDGE")
            .map(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"))
            .unwrap_or(false);
        if p.namespace == "bridge" && !allow_bridge {
            return Ok(tool_err(
                "namespace 'bridge' is disabled in the facade (set CLI_ANYTHING_FACADE_ALLOW_BRIDGE=true to enable)"
                    .to_string(),
            ));
        }
        let binary = std::env::var("CLI_ANYTHING_BIN")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| "/home/aseps/MCP/bin/cli-anything".to_string());
        let mut cmd = tokio::process::Command::new(&binary);
        cmd.arg("call").arg(&p.namespace).arg(&p.operation);
        if let Some(args) = p.arguments {
            cmd.arg("--arguments")
                .arg(serde_json::Value::Object(args).to_string());
        }
        if let Some(agent) = &p.agent {
            cmd.arg("--agent").arg(agent);
        }
        if p.force.unwrap_or(false) {
            cmd.arg("--force");
        }
        cmd.arg("--json");
        let output = match cmd.output().await {
            Ok(output) => output,
            Err(err) => {
                return Ok(tool_err(format!(
                    "failed to run cli-anything ({binary}): {err}"
                )))
            }
        };
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        if output.status.success() {
            match serde_json::from_str::<serde_json::Value>(&stdout) {
                Ok(value) => Ok(ok_json(value)),
                Err(_) => Ok(ok_text(stdout)),
            }
        } else {
            let message = if !stdout.is_empty() { stdout } else { stderr };
            Ok(tool_err(message))
        }
    }
}

impl CoreTools {
    /// Build the router for this instance, applying `--enabled-tools` / `--facade-only`.
    fn build_router(&self) -> ToolRouter<Self> {
        let mut router = Self::core_router();
        if let Some(enabled) = &self.enabled_tools {
            let to_disable: Vec<_> = router
                .list_all()
                .into_iter()
                .map(|t| t.name)
                .filter(|name| !enabled.iter().any(|e| e == name.as_ref()))
                .collect();
            for name in to_disable {
                router.disable_route(name);
            }
        }
        router
    }
}

#[tool_handler(
    name = "mcp-core-tools",
    version = "0.1.0",
    instructions = "Core system tools: filesystem, shell, system info, web, and security. All filesystem operations are sandboxed to allowed directories.",
    router = self.build_router()
)]
impl ServerHandler for CoreTools {}

struct Args {
    transport: String,
    host: String,
    port: u16,
    enabled_tools: Option<Vec<String>>,
}

fn parse_args() -> Args {
    let mut transport = "stdio".to_string();
    let mut host = "127.0.0.1".to_string();
    let mut port: u16 = 8000;
    let mut enabled_tools: Option<Vec<String>> = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--transport" => {
                if let Some(v) = args.next() {
                    transport = v;
                }
            }
            "--host" => {
                if let Some(v) = args.next() {
                    host = v;
                }
            }
            "--port" => {
                if let Some(v) = args.next() {
                    if let Ok(p) = v.parse() {
                        port = p;
                    }
                }
            }
            "--enabled-tools" => {
                if let Some(v) = args.next() {
                    let list: Vec<String> = v
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect();
                    enabled_tools = if list.is_empty() { None } else { Some(list) };
                }
            }
            "--facade-only" => {
                enabled_tools = Some(vec!["cli_anything".to_string()]);
            }
            _ => {}
        }
    }
    Args {
        transport,
        host,
        port,
        enabled_tools,
    }
}

async fn serve_stdio(
    cfg: Arc<config::Config>,
    enabled_tools: Option<Vec<String>>,
) -> anyhow::Result<()> {
    let service = CoreTools {
        config: cfg,
        enabled_tools,
    }
    .serve(stdio())
    .await?;
    service.waiting().await?;
    Ok(())
}

async fn serve_http(
    cfg: Arc<config::Config>,
    host: &str,
    port: u16,
    enabled_tools: Option<Vec<String>>,
) -> anyhow::Result<()> {
    let addr = format!("{host}:{port}");
    let http_config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true);
    let service = StreamableHttpService::new(
        {
            let cfg = cfg.clone();
            let enabled = enabled_tools.clone();
            move || {
                Ok::<CoreTools, std::io::Error>(CoreTools {
                    config: cfg.clone(),
                    enabled_tools: enabled.clone(),
                })
            }
        },
        Arc::new(LocalSessionManager::default()),
        http_config,
    );
    let router = axum::Router::new().route_service("/mcp", service);
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    eprintln!("mcp-core-rs: streamable http on http://{addr}/mcp");
    axum::serve(listener, router).await?;
    Ok(())
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cfg = Arc::new(config::load());
    let args = parse_args();
    match args.transport.as_str() {
        "http" => serve_http(cfg, &args.host, args.port, args.enabled_tools).await,
        _ => serve_stdio(cfg, args.enabled_tools).await,
    }
}
