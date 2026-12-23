//! Authentication and permission context for MCP clients.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::models::SCOPES;

pub const ALL_SCOPES: &[&str] = SCOPES;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthContext {
    pub client_id: String,
    pub client_name: String,
    pub actor: String,
    pub scopes: BTreeSet<String>,
}

impl AuthContext {
    pub fn full_local_user() -> Self {
        let scopes = SCOPES.iter().map(|s| s.to_string()).collect();
        Self {
            client_id: "local-user".into(),
            client_name: "Local user".into(),
            actor: "user".into(),
            scopes,
        }
    }

    pub fn for_client(client_id: &str, client_name: &str, scopes: &[String]) -> Self {
        Self {
            client_id: client_id.to_string(),
            client_name: client_name.to_string(),
            actor: format!("mcp:{client_id}"),
            scopes: scopes.iter().cloned().collect(),
        }
    }

    pub fn has(&self, scope: &str) -> bool {
        self.scopes.contains(scope)
    }

    pub fn can_read_sensitive(&self) -> bool {
        self.has("memory:read:sensitive")
    }

    pub fn is_ai(&self) -> bool {
        self.actor.starts_with("mcp:")
    }
}

pub fn validate_scopes(scopes: &[String]) -> Result<Vec<String>, crate::error::SvError> {
    if scopes.is_empty() {
        return Err(crate::error::SvError::invalid(
            "at least one scope is required",
        ));
    }
    let mut set = BTreeSet::new();
    for scope in scopes {
        if !SCOPES.contains(&scope.as_str()) {
            return Err(crate::error::SvError::invalid(format!(
                "unknown scope: {scope}"
            )));
        }
        set.insert(scope.clone());
    }
    Ok(set.into_iter().collect())
}
