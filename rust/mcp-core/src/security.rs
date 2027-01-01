//! Security primitives — re-exported from `rust-common`.
//!
//! The implementation now lives in `rust/common/src/security.rs`.

pub use rust_common::security::{
    hash_string, is_path_allowed, resolve_path, sanitize_string, validate_input, SafePath,
};
