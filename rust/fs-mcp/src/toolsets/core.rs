//! MCP handlers for the `core` toolset: 6 tools ported from
//! `rust/mcp-core/src/filesystem.rs` + `create_directory`, `get_file_info`,
//! `list_allowed_directories`.

use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{tool, tool_router, ErrorData};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;

use crate::fs_core;
use crate::toolsets::{ok_json, ok_text, tool_err, FsTools};

fn d_utf8() -> String {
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

#[derive(Debug, Deserialize, JsonSchema)]
struct ReadFileParams {
    path: String,
    #[serde(default = "d_utf8")]
    #[schemars(default = "d_utf8")]
    encoding: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct WriteFileParams {
    path: String,
    content: String,
    #[serde(default = "d_utf8")]
    #[schemars(default = "d_utf8")]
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
struct CreateDirectoryParams {
    path: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct GetFileInfoParams {
    path: String,
}

#[tool_router(router = core_router)]
impl FsTools {
    #[tool(description = "Read a text file from an allowed directory.")]
    async fn read_file(
        &self,
        Parameters(p): Parameters<ReadFileParams>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(
            match fs_core::read_file(&p.path, &p.encoding, &self.state.config) {
                Ok(text) => ok_text(text),
                Err(err) => tool_err(err),
            },
        )
    }

    #[tool(description = "Write text content to a file inside an allowed directory.")]
    async fn write_file(
        &self,
        Parameters(p): Parameters<WriteFileParams>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(
            match fs_core::write_file(&p.path, &p.content, &p.encoding, &self.state.config) {
                Ok(msg) => ok_text(msg),
                Err(err) => tool_err(err),
            },
        )
    }

    #[tool(description = "List directory contents with basic metadata.")]
    async fn list_directory(
        &self,
        Parameters(p): Parameters<ListDirectoryParams>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(
            match fs_core::list_directory(&p.path, p.show_hidden, &self.state.config) {
                Ok(value) => ok_json(value),
                Err(err) => tool_err(err),
            },
        )
    }

    #[tool(description = "Search files by glob pattern inside an allowed directory.")]
    async fn search_files(
        &self,
        Parameters(p): Parameters<SearchFilesParams>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(
            match fs_core::search_files(
                &p.directory,
                &p.pattern,
                p.recursive,
                p.max_results,
                &self.state.config,
            ) {
                Ok(value) => ok_json(value),
                Err(err) => tool_err(err),
            },
        )
    }

    #[tool(description = "Delete a file. This operation cannot be undone.")]
    async fn delete_file(
        &self,
        Parameters(p): Parameters<DeleteFileParams>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(match fs_core::delete_file(&p.path, &self.state.config) {
            Ok(msg) => ok_text(msg),
            Err(err) => tool_err(err),
        })
    }

    #[tool(description = "Move or rename a file within allowed directories.")]
    async fn move_file(
        &self,
        Parameters(p): Parameters<MoveFileParams>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(
            match fs_core::move_file(&p.source, &p.destination, &self.state.config) {
                Ok(msg) => ok_text(msg),
                Err(err) => tool_err(err),
            },
        )
    }

    #[tool(description = "Create a directory (recursively) inside an allowed directory.")]
    async fn create_directory(
        &self,
        Parameters(p): Parameters<CreateDirectoryParams>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(
            match fs_core::create_directory(&p.path, &self.state.config) {
                Ok(msg) => ok_text(msg),
                Err(err) => tool_err(err),
            },
        )
    }

    #[tool(description = "Return metadata (type, size, modified) for a file or directory.")]
    async fn get_file_info(
        &self,
        Parameters(p): Parameters<GetFileInfoParams>,
    ) -> Result<CallToolResult, ErrorData> {
        let result: Result<Value, String> = fs_core::get_file_info(&p.path, &self.state.config);
        Ok(match result {
            Ok(value) => ok_json(value),
            Err(err) => tool_err(err),
        })
    }

    #[tool(description = "List the configured allowed directories.")]
    async fn list_allowed_directories(&self) -> Result<CallToolResult, ErrorData> {
        Ok(ok_json(fs_core::list_allowed_directories(
            &self.state.config,
        )))
    }
}

/// Crate-internal accessor for the core router (generated fn is module-private).
pub(crate) fn router() -> ToolRouter<FsTools> {
    FsTools::core_router()
}
