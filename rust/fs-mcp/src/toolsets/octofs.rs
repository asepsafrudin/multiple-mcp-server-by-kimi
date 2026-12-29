//! MCP handlers for the `octofs` toolset (8 tools, parity with
//! `servers/octofs/server.py`).
//!
//! Tool results mirror the Python server: success and failure both come back
//! as a JSON text block, with engine failures shaped as
//! `{"status":"error","error":"..."}`.

use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{tool, tool_handler, tool_router, ErrorData, ServerHandler};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::audit;
use crate::engine;
use crate::toolsets::{ok_json, FsTools};

// ---------------------------------------------------------------------------
// Default value helpers (shared by serde and schemars).
// ---------------------------------------------------------------------------

fn d_one() -> i64 {
    1
}
fn d_three() -> i64 {
    3
}
fn d_2000() -> usize {
    2000
}
fn d_50000() -> usize {
    50_000
}
fn d_200() -> usize {
    200
}
fn d_500() -> usize {
    500
}
fn d_twenty() -> i64 {
    20
}
fn d_status() -> String {
    "status".to_string()
}
fn d_star() -> String {
    "*".to_string()
}
fn d_false() -> bool {
    false
}

// ---------------------------------------------------------------------------
// Tool parameter schemas (mirror the Python `@mcp.tool()` signatures).
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize, JsonSchema)]
struct OctofsTreeParams {
    path: String,
    root: Option<String>,
    #[serde(default = "d_three")]
    #[schemars(default = "d_three")]
    max_depth: i64,
    #[serde(default = "d_false")]
    #[schemars(default = "d_false")]
    include_hidden: bool,
    #[serde(default = "d_2000")]
    #[schemars(default = "d_2000")]
    max_entries: usize,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct OctofsReadParams {
    path: String,
    root: Option<String>,
    #[serde(default = "d_one")]
    #[schemars(default = "d_one")]
    start_line: i64,
    end_line: Option<i64>,
    #[serde(default = "d_50000")]
    #[schemars(default = "d_50000")]
    max_chars: usize,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct OctofsWriteParams {
    path: String,
    content: String,
    root: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct OctofsEditParams {
    path: String,
    old_text: String,
    new_text: String,
    root: Option<String>,
    #[serde(default = "d_false")]
    #[schemars(default = "d_false")]
    replace_all: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct OctofsPatchParams {
    path: String,
    patch: String,
    root: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct OctofsSearchParams {
    pattern: String,
    path: String,
    root: Option<String>,
    #[serde(default = "d_star")]
    #[schemars(default = "d_star")]
    glob: String,
    #[serde(default = "d_false")]
    #[schemars(default = "d_false")]
    case_sensitive: bool,
    #[serde(default = "d_200")]
    #[schemars(default = "d_200")]
    max_results: usize,
    #[serde(default = "d_false")]
    #[schemars(default = "d_false")]
    include_hidden: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct OctofsFindParams {
    pattern: String,
    path: String,
    root: Option<String>,
    #[serde(default = "d_500")]
    #[schemars(default = "d_500")]
    max_results: usize,
    #[serde(default = "d_false")]
    #[schemars(default = "d_false")]
    include_hidden: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct OctofsGitParams {
    root: String,
    #[serde(default = "d_status")]
    #[schemars(default = "d_status")]
    subcommand: String,
    r#ref: Option<String>,
    path: Option<String>,
    #[serde(default = "d_twenty")]
    #[schemars(default = "d_twenty")]
    limit: i64,
    #[serde(default = "d_false")]
    #[schemars(default = "d_false")]
    staged: bool,
}

// ---------------------------------------------------------------------------
// Tool result helpers
// ---------------------------------------------------------------------------

fn engine_json(result: Result<Value, String>) -> Value {
    match result {
        Ok(value) => value,
        Err(error) => json!({ "status": "error", "error": error }),
    }
}

const AUDIT_DETAIL_KEYS: &[&str] = &[
    "bytes",
    "created",
    "replacements",
    "hunks_applied",
    "lines_before",
    "lines_after",
];

#[tool_router(router = octofs_router)]
impl FsTools {
    #[tool(
        description = "List a directory tree (sorted, compact), ignoring .git/node_modules/caches."
    )]
    async fn octofs_tree(
        &self,
        Parameters(p): Parameters<OctofsTreeParams>,
    ) -> Result<CallToolResult, ErrorData> {
        let value = engine_json(engine::tree::tree(
            &self.state.config,
            &p.path,
            p.root.as_deref(),
            p.max_depth,
            p.include_hidden,
            p.max_entries,
        ));
        Ok(ok_json(value))
    }

    #[tool(
        description = "Read a UTF-8 text file with line numbers; supports line ranges and char cap."
    )]
    async fn octofs_read(
        &self,
        Parameters(p): Parameters<OctofsReadParams>,
    ) -> Result<CallToolResult, ErrorData> {
        let value = engine_json(engine::read::read(
            &self.state.config,
            &p.path,
            p.root.as_deref(),
            p.start_line,
            p.end_line,
            p.max_chars,
        ));
        Ok(ok_json(value))
    }

    #[tool(description = "Create or overwrite a file atomically (parent directories are created).")]
    async fn octofs_write(
        &self,
        Parameters(p): Parameters<OctofsWriteParams>,
    ) -> Result<CallToolResult, ErrorData> {
        let value = engine_json(engine::write::write(
            &self.state.config,
            &p.path,
            &p.content,
            p.root.as_deref(),
        ));
        self.audit_mutation("octofs_write", &p.path, p.root.as_deref(), &value);
        Ok(ok_json(value))
    }

    #[tool(
        description = "Replace an exact substring; fails when old_text is ambiguous or missing. Edit outcomes are audited and retained to Hindsight when FS_MCP_HINDSIGHT_URL is configured."
    )]
    async fn octofs_edit(
        &self,
        Parameters(p): Parameters<OctofsEditParams>,
    ) -> Result<CallToolResult, ErrorData> {
        let mut value = engine_json(engine::edit::edit(
            &self.state.config,
            &p.path,
            &p.old_text,
            &p.new_text,
            p.root.as_deref(),
            p.replace_all,
        ));
        self.audit_mutation("octofs_edit", &p.path, p.root.as_deref(), &value);
        let replace_all_py = if p.replace_all { "True" } else { "False" };
        let action = format!(
            "edit {}: replace {} chars with {} chars (replace_all={})",
            p.path,
            p.old_text.chars().count(),
            p.new_text.chars().count(),
            replace_all_py
        );
        let snapshot = value.clone();
        value["hindsight"] = self
            .hindsight_status("octofs_edit", &p.path, p.root.as_deref(), &snapshot, action)
            .await;
        Ok(ok_json(value))
    }

    #[tool(
        description = "Apply a unified diff to a single file; validates context before writing. Patch outcomes are audited and retained to Hindsight when FS_MCP_HINDSIGHT_URL is configured."
    )]
    async fn octofs_patch(
        &self,
        Parameters(p): Parameters<OctofsPatchParams>,
    ) -> Result<CallToolResult, ErrorData> {
        let mut value = engine_json(engine::patch::patch(
            &self.state.config,
            &p.path,
            &p.patch,
            p.root.as_deref(),
        ));
        self.audit_mutation("octofs_patch", &p.path, p.root.as_deref(), &value);
        let action = format!(
            "patch {}: apply unified diff ({} chars)",
            p.path,
            p.patch.chars().count()
        );
        let snapshot = value.clone();
        value["hindsight"] = self
            .hindsight_status(
                "octofs_patch",
                &p.path,
                p.root.as_deref(),
                &snapshot,
                action,
            )
            .await;
        Ok(ok_json(value))
    }

    #[tool(description = "Regex search over text files with glob filter and line numbers.")]
    async fn octofs_search(
        &self,
        Parameters(p): Parameters<OctofsSearchParams>,
    ) -> Result<CallToolResult, ErrorData> {
        let value = engine_json(engine::search::search(
            &self.state.config,
            &p.pattern,
            &p.path,
            p.root.as_deref(),
            &p.glob,
            p.case_sensitive,
            p.max_results,
            p.include_hidden,
        ));
        Ok(ok_json(value))
    }

    #[tool(description = "Find files whose relative path or filename matches a glob pattern.")]
    async fn octofs_find(
        &self,
        Parameters(p): Parameters<OctofsFindParams>,
    ) -> Result<CallToolResult, ErrorData> {
        let value = engine_json(engine::find::find(
            &self.state.config,
            &p.pattern,
            &p.path,
            p.root.as_deref(),
            p.max_results,
            p.include_hidden,
        ));
        Ok(ok_json(value))
    }

    #[tool(description = "Run a read-only git subcommand: status, diff, log, show, or branch.")]
    async fn octofs_git(
        &self,
        Parameters(p): Parameters<OctofsGitParams>,
    ) -> Result<CallToolResult, ErrorData> {
        let value = engine_json(
            engine::git::git(
                &self.state.config,
                &p.root,
                &p.subcommand,
                p.r#ref.as_deref(),
                p.path.as_deref(),
                p.limit,
                p.staged,
            )
            .await,
        );
        Ok(ok_json(value))
    }
}

impl FsTools {
    /// Best-effort Hindsight retention for edit/patch outcomes.
    ///
    /// - `FS_MCP_HINDSIGHT_ENABLED=false` → `{"status":"disabled"}`
    /// - no `FS_MCP_HINDSIGHT_URL` → `{"status":"skipped",...}` (audit log only)
    /// - URL set → POST the outcome to the memory server hook; failures are
    ///   reported inside the `hindsight` field and never fail the tool call.
    async fn hindsight_status(
        &self,
        tool: &str,
        path: &str,
        root: Option<&str>,
        result: &Value,
        action_taken: String,
    ) -> Value {
        let cfg = &self.state.config;
        if !cfg.hindsight_enabled {
            return json!({ "status": "disabled" });
        }
        let Some(url) = &cfg.hindsight_url else {
            return json!({ "status": "skipped", "reason": "rust server: audit-log only" });
        };
        let payload = json!({
            "tool": tool,
            "path": path,
            "root": root,
            "result": result,
            "action_taken": action_taken,
        });
        let client = match reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs_f64(
                cfg.hindsight_timeout_seconds.max(0.1),
            ))
            .build()
        {
            Ok(client) => client,
            Err(err) => return json!({ "status": "error", "error": err.to_string() }),
        };
        match client.post(url).json(&payload).send().await {
            Ok(resp) => {
                let status = resp.status();
                match resp.json::<Value>().await {
                    Ok(value) => value,
                    Err(err) => json!({
                        "status": "error",
                        "error": format!(
                            "invalid hindsight response (HTTP {}): {err}",
                            status.as_u16()
                        ),
                    }),
                }
            }
            Err(err) => json!({ "status": "error", "error": err.to_string() }),
        }
    }

    /// Record a mutating Octofs operation in `<MCP_ROOT>/logs/audit.log`.
    /// Audit failures never break the tool call.
    fn audit_mutation(&self, tool: &str, path: &str, root: Option<&str>, result: &Value) {
        let success = result.get("status").and_then(|v| v.as_str()) == Some("ok");
        let mut metadata = serde_json::Map::new();
        metadata.insert("root".to_string(), json!(root));
        if success {
            for key in AUDIT_DETAIL_KEYS {
                if let Some(value) = result.get(*key) {
                    metadata.insert((*key).to_string(), value.clone());
                }
            }
        } else {
            metadata.insert(
                "error".to_string(),
                json!(result.get("error").and_then(|v| v.as_str())),
            );
        }
        let outcome = if success { "success" } else { "error" };
        let _ = audit::append(
            &self.state.config.mcp_root,
            tool,
            path,
            outcome,
            Some(Value::Object(metadata)),
        );
    }
}

/// Crate-internal accessor for the octofs router (generated fn is module-private).
pub(crate) fn router() -> ToolRouter<FsTools> {
    FsTools::octofs_router()
}

#[tool_handler(
    name = "rust-fs-mcp",
    version = "0.1.0",
    instructions = "Sandboxed filesystem tools. Toolsets: octofs (octofs_tree/read/write/edit/patch/search/find/git for coding agents) and core (read_file/write_file/list_directory/search_files/delete_file/move_file/create_directory/get_file_info/list_allowed_directories). Every path is validated against ALLOWED_DIRECTORIES.",
    router = self.build_router()
)]
impl ServerHandler for FsTools {}
