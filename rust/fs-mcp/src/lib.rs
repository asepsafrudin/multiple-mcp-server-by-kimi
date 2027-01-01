//! Library facade for `rust-fs-mcp` so other crates (e.g. `cli-anything`) can
//! reuse the sandboxed filesystem engine without spawning the MCP server.

pub use rust_common::audit;
pub use rust_common::config;
pub mod engine;
pub mod fs_compat;
pub mod fs_core;
pub mod sandbox;
pub mod toolsets;
pub mod zip_min;

#[cfg(test)]
mod testutil;
