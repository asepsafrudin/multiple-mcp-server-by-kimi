//! Library facade for `mcp-core-rs` so other crates (e.g. `cli-anything`) can
//! reuse the core system/web/security helpers without spawning the MCP server.

pub mod audit;
pub mod config;
pub mod filesystem;
pub mod security;
pub mod shell;
pub mod system;
pub mod web;
