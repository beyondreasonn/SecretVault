//! SecretVault core: local-first encrypted knowledge vault, retrieval engine,
//! and MCP server implementation.

pub mod api;
pub mod attachments;
pub mod auth;
pub mod backup;
pub mod crypto;
pub mod db;
pub mod error;
pub mod graph;
pub mod http;
pub mod mcp;
pub mod models;
pub mod packages;
pub mod processing;
pub mod progress;
pub mod tokenize;
pub mod util;
pub mod vault;
pub mod vault_clients;
pub mod vault_memories;
pub mod vault_search;

pub use auth::AuthContext;
pub use error::{ErrorBody, Result, SvError};
pub use vault::Vault;

use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max).collect();
        out.push('…');
        out
    }
}
