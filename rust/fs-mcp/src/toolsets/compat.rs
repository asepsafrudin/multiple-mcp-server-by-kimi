//! MCP handlers for the `compat` toolset: 24 tools mirroring the upstream
//! `rust-mcp-filesystem` names/parameters on our sandboxed implementation.

use std::sync::Arc;

use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{tool, tool_handler, tool_router, ErrorData, ServerHandler};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;

use crate::fs_compat;
use crate::fs_core;
use crate::toolsets::{ok_json, ok_text, tool_err, AppState};

/// Dedicated server type for the compat toolset: several compat tool names
/// (e.g. `write_file`, `get_file_info`) collide with the core toolset, and the
/// `#[tool]` macro generates per-name helper methods on the server type.
#[derive(Clone)]
pub struct CompatTools {
    pub state: Arc<AppState>,
}

fn path_result(result: Result<Value, String>) -> CallToolResult {
    match result {
        Ok(value) => ok_json(value),
        Err(err) => tool_err(err),
    }
}

fn text_result(result: Result<String, String>) -> CallToolResult {
    match result {
        Ok(text) => ok_text(text),
        Err(err) => tool_err(err),
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
struct PathParams {
    path: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct DirectoryTreeParams {
    path: String,
    max_depth: Option<i64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct EditOperation {
    #[serde(rename = "oldText")]
    old_text: String,
    #[serde(rename = "newText")]
    new_text: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct EditFileParams {
    path: String,
    edits: Vec<EditOperation>,
    #[serde(rename = "dryRun")]
    dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct MoveFileParams {
    source: String,
    destination: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct PathsParams {
    paths: Vec<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct SearchFilesParams {
    path: String,
    pattern: String,
    #[serde(rename = "excludePatterns")]
    exclude_patterns: Option<Vec<String>>,
    min_bytes: Option<i64>,
    max_bytes: Option<i64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct WriteFileParams {
    path: String,
    content: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct ZipFilesParams {
    input_files: Vec<String>,
    target_zip_file: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct ZipDirectoryParams {
    input_directory: String,
    target_zip_file: String,
    pattern: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct UnzipFileParams {
    zip_file: String,
    target_path: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct SearchFilesContentParams {
    path: String,
    pattern: String,
    query: String,
    #[serde(rename = "excludePatterns")]
    exclude_patterns: Option<Vec<String>>,
    is_regex: Option<bool>,
    min_bytes: Option<i64>,
    max_bytes: Option<i64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct ReadMediaFileParams {
    path: String,
    max_bytes: Option<i64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct ReadMultipleMediaFilesParams {
    paths: Vec<String>,
    max_bytes: Option<i64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct LinesParams {
    path: String,
    lines: i64,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct ReadFileLinesParams {
    path: String,
    offset: i64,
    limit: Option<i64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct FindEmptyDirectoriesParams {
    path: String,
    exclude_patterns: Option<Vec<String>>,
    output_format: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct CalculateDirectorySizeParams {
    root_path: String,
    output_format: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct FindDuplicateFilesParams {
    root_path: String,
    pattern: Option<String>,
    min_bytes: Option<i64>,
    max_bytes: Option<i64>,
    exclude_patterns: Option<Vec<String>>,
    output_format: Option<String>,
}

#[tool_router(router = compat_router)]
impl CompatTools {
    #[tool(description = "Read the complete contents of a text file.")]
    async fn read_text_file(
        &self,
        Parameters(p): Parameters<PathParams>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(text_result(fs_compat::read_text_file(
            &self.state.config,
            &p.path,
        )))
    }

    #[tool(description = "Create a directory (recursively).")]
    async fn create_directory(
        &self,
        Parameters(p): Parameters<PathParams>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(text_result(fs_core::create_directory(
            &p.path,
            &self.state.config,
        )))
    }

    #[tool(description = "Return a recursive directory tree, optionally capped by max_depth.")]
    async fn directory_tree(
        &self,
        Parameters(p): Parameters<DirectoryTreeParams>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(path_result(fs_compat::directory_tree(
            &self.state.config,
            &p.path,
            p.max_depth,
        )))
    }

    #[tool(
        description = "Apply a list of exact text replacements to a file; dryRun previews without writing."
    )]
    async fn edit_file(
        &self,
        Parameters(p): Parameters<EditFileParams>,
    ) -> Result<CallToolResult, ErrorData> {
        let edits: Vec<(String, String)> = p
            .edits
            .iter()
            .map(|e| (e.old_text.clone(), e.new_text.clone()))
            .collect();
        Ok(path_result(fs_compat::edit_file(
            &self.state.config,
            &p.path,
            &edits,
            p.dry_run.unwrap_or(false),
        )))
    }

    #[tool(description = "Return metadata (type, size, modified) for a file or directory.")]
    async fn get_file_info(
        &self,
        Parameters(p): Parameters<PathParams>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(path_result(fs_core::get_file_info(
            &p.path,
            &self.state.config,
        )))
    }

    #[tool(description = "List the configured allowed directories.")]
    async fn list_allowed_directories(&self) -> Result<CallToolResult, ErrorData> {
        Ok(ok_json(fs_core::list_allowed_directories(
            &self.state.config,
        )))
    }

    #[tool(description = "List directory contents with basic metadata.")]
    async fn list_directory(
        &self,
        Parameters(p): Parameters<PathParams>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(path_result(fs_compat::list_directory(
            &self.state.config,
            &p.path,
        )))
    }

    #[tool(description = "Move or rename a file within allowed directories.")]
    async fn move_file(
        &self,
        Parameters(p): Parameters<MoveFileParams>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(text_result(fs_core::move_file(
            &p.source,
            &p.destination,
            &self.state.config,
        )))
    }

    #[tool(description = "Read multiple text files; per-file errors are reported inline.")]
    async fn read_multiple_text_files(
        &self,
        Parameters(p): Parameters<PathsParams>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(path_result(fs_compat::read_multiple_text_files(
            &self.state.config,
            &p.paths,
        )))
    }

    #[tool(
        description = "Search files by glob pattern with optional exclusions and byte-size bounds."
    )]
    async fn search_files(
        &self,
        Parameters(p): Parameters<SearchFilesParams>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(path_result(fs_compat::search_files(
            &self.state.config,
            &p.path,
            &p.pattern,
            p.exclude_patterns.as_deref(),
            p.min_bytes,
            p.max_bytes,
        )))
    }

    #[tool(description = "Write text content to a file inside an allowed directory.")]
    async fn write_file(
        &self,
        Parameters(p): Parameters<WriteFileParams>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(text_result(fs_core::write_file(
            &p.path,
            &p.content,
            "utf-8",
            &self.state.config,
        )))
    }

    #[tool(description = "Create a ZIP archive from the given input files.")]
    async fn zip_files(
        &self,
        Parameters(p): Parameters<ZipFilesParams>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(path_result(fs_compat::zip_files(
            &self.state.config,
            &p.input_files,
            &p.target_zip_file,
        )))
    }

    #[tool(description = "Extract a ZIP archive into a target directory.")]
    async fn unzip_file(
        &self,
        Parameters(p): Parameters<UnzipFileParams>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(path_result(fs_compat::unzip_file(
            &self.state.config,
            &p.zip_file,
            &p.target_path,
        )))
    }

    #[tool(
        description = "Create a ZIP archive from a directory, optionally filtered by glob pattern."
    )]
    async fn zip_directory(
        &self,
        Parameters(p): Parameters<ZipDirectoryParams>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(path_result(fs_compat::zip_directory(
            &self.state.config,
            &p.input_directory,
            &p.target_zip_file,
            p.pattern.as_deref(),
        )))
    }

    #[tool(
        description = "Search file contents with a plain-text or regex query, filtered by a glob pattern."
    )]
    async fn search_files_content(
        &self,
        Parameters(p): Parameters<SearchFilesContentParams>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(path_result(fs_compat::search_files_content(
            &self.state.config,
            &p.path,
            &p.pattern,
            &p.query,
            p.exclude_patterns.as_deref(),
            p.is_regex,
            p.min_bytes,
            p.max_bytes,
        )))
    }

    #[tool(description = "List directory contents including file sizes.")]
    async fn list_directory_with_sizes(
        &self,
        Parameters(p): Parameters<PathParams>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(path_result(fs_compat::list_directory(
            &self.state.config,
            &p.path,
        )))
    }

    #[tool(description = "Read a file as base64 with its MIME type.")]
    async fn read_media_file(
        &self,
        Parameters(p): Parameters<ReadMediaFileParams>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(path_result(fs_compat::read_media_file(
            &self.state.config,
            &p.path,
            p.max_bytes,
        )))
    }

    #[tool(description = "Read multiple files as base64 with their MIME types.")]
    async fn read_multiple_media_files(
        &self,
        Parameters(p): Parameters<ReadMultipleMediaFilesParams>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(path_result(fs_compat::read_multiple_media_files(
            &self.state.config,
            &p.paths,
            p.max_bytes,
        )))
    }

    #[tool(description = "Return the first N lines of a text file.")]
    async fn head_file(
        &self,
        Parameters(p): Parameters<LinesParams>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(text_result(fs_compat::head_file(
            &self.state.config,
            &p.path,
            p.lines,
        )))
    }

    #[tool(description = "Return the last N lines of a text file.")]
    async fn tail_file(
        &self,
        Parameters(p): Parameters<LinesParams>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(text_result(fs_compat::tail_file(
            &self.state.config,
            &p.path,
            p.lines,
        )))
    }

    #[tool(description = "Read a slice of a text file starting at a 0-based line offset.")]
    async fn read_file_lines(
        &self,
        Parameters(p): Parameters<ReadFileLinesParams>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(text_result(fs_compat::read_file_lines(
            &self.state.config,
            &p.path,
            p.offset,
            p.limit,
        )))
    }

    #[tool(description = "Find empty directories under a path (text or json output).")]
    async fn find_empty_directories(
        &self,
        Parameters(p): Parameters<FindEmptyDirectoriesParams>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(text_result(fs_compat::find_empty_directories(
            &self.state.config,
            &p.path,
            p.exclude_patterns.as_deref(),
            p.output_format.as_deref(),
        )))
    }

    #[tool(description = "Calculate the total size of a directory (human-readable or bytes).")]
    async fn calculate_directory_size(
        &self,
        Parameters(p): Parameters<CalculateDirectorySizeParams>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(text_result(fs_compat::calculate_directory_size(
            &self.state.config,
            &p.root_path,
            p.output_format.as_deref(),
        )))
    }

    #[tool(description = "Find duplicate files by content hash (text or json output).")]
    async fn find_duplicate_files(
        &self,
        Parameters(p): Parameters<FindDuplicateFilesParams>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(text_result(fs_compat::find_duplicate_files(
            &self.state.config,
            &p.root_path,
            p.pattern.as_deref(),
            p.min_bytes,
            p.max_bytes,
            p.exclude_patterns.as_deref(),
            p.output_format.as_deref(),
        )))
    }
}

impl CompatTools {
    pub fn build_router(&self) -> ToolRouter<Self> {
        let mut router = Self::compat_router();
        if let Some(enabled) = &self.state.enabled_tools {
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
    name = "rust-fs-mcp-compat",
    version = "0.1.0",
    instructions = "Compatibility toolset mirroring upstream rust-mcp-filesystem tool names (24 tools); same sandbox as rust-fs-mcp.",
    router = self.build_router()
)]
impl ServerHandler for CompatTools {}
