//! Shared primitives for Rust MCP servers.
//!
//! This crate consolidates the duplicated `config`, `audit`, `sandbox`, and
//! `security` modules previously copied between `rust/mcp-core` and
//! `rust/fs-mcp`. Single source of truth so the two servers cannot drift.

pub mod audit;
pub mod config;
pub mod security;

#[cfg(test)]
mod testutil;

pub use audit::append as audit_append;
pub use config::Config;
pub use security::{is_path_allowed, resolve_allowed, SafePath};
