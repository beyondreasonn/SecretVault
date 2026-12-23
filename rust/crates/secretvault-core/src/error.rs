//! Error types shared by the SecretVault core, CLI, JNI facade, and MCP server.

use serde::Serialize;
use std::fmt;

#[derive(Debug, Clone, Serialize)]
pub struct ErrorBody {
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<serde_json::Value>,
}

#[derive(Debug, Clone)]
pub struct SvError {
    pub code: &'static str,
    pub message: String,
    pub details: Option<serde_json::Value>,
}

impl SvError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            details: None,
        }
    }
    pub fn with_details(mut self, details: serde_json::Value) -> Self {
        self.details = Some(details);
        self
    }
    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new("invalid_input", message)
    }
    pub fn not_found(what: &str) -> Self {
        Self::new("not_found", format!("{what} not found"))
    }
    pub fn forbidden(message: impl Into<String>) -> Self {
        Self::new("forbidden", message)
    }
    pub fn unauthorized(message: impl Into<String>) -> Self {
        Self::new("unauthorized", message)
    }
    pub fn conflict(message: impl Into<String>) -> Self {
        Self::new("conflict", message)
    }
    pub fn locked(message: impl Into<String>) -> Self {
        Self::new("locked", message)
    }
    pub fn rate_limited(message: impl Into<String>) -> Self {
        Self::new("rate_limited", message)
    }
    pub fn unsupported(message: impl Into<String>) -> Self {
        Self::new("unsupported", message)
    }
    pub fn crypto(message: impl Into<String>) -> Self {
        Self::new("crypto_error", message)
    }
    pub fn storage(message: impl Into<String>) -> Self {
        Self::new("storage_error", message)
    }
    pub fn io(err: std::io::Error) -> Self {
        Self::new("io_error", format!("I/O error: {err}"))
    }

    pub fn body(&self) -> ErrorBody {
        ErrorBody {
            code: self.code.to_string(),
            message: self.message.clone(),
            details: self.details.clone(),
        }
    }
}

impl fmt::Display for SvError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for SvError {}

impl From<rusqlite::Error> for SvError {
    fn from(err: rusqlite::Error) -> Self {
        // Never include SQL bind values or field contents in errors.
        SvError::new("storage_error", format!("database error: {err}"))
    }
}

impl From<serde_json::Error> for SvError {
    fn from(err: serde_json::Error) -> Self {
        SvError::new("invalid_json", format!("JSON error: {err}"))
    }
}

impl From<std::io::Error> for SvError {
    fn from(err: std::io::Error) -> Self {
        SvError::io(err)
    }
}

pub type Result<T> = std::result::Result<T, SvError>;
