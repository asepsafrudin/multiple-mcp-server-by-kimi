//! Structured audit logging — re-exported from `rust-common`.
//!
//! The implementation now lives in `rust/common/src/audit.rs` so Python and
//! Rust servers share one audit trail without duplication.

pub use rust_common::audit::append;
