//! Local MCP client tokens, scoped authorization, and per-token rate limiting.
//! SecretVault is phone-only; there is no remote sync engine in the core.

use rusqlite::{params, OptionalExtension};

use crate::auth::{validate_scopes, AuthContext};
use crate::error::{Result, SvError};
use crate::models::*;
use crate::now_ms;
use crate::tokenize;
use crate::vault::Vault;

impl Vault {
    // ---------- MCP clients & auth ----------

    pub fn create_client(
        &self,
        name: &str,
        scopes: Vec<String>,
        expires_at: Option<i64>,
        actor: &str,
    ) -> Result<CreatedClient> {
        let name = {
            let clean = tokenize::sanitize_text(name.trim(), usize::MAX);
            if clean.is_empty() {
                "MCP client".to_string()
            } else {
                clean
            }
        };
        let scopes = validate_scopes(&scopes)?;
        let token = crate::crypto::random_token("sv_", 32)?;
        let token_hash = crate::crypto::sha256_hex(token.as_bytes());
        let token_prefix = format!("{}...", &token[..8.min(token.len())]);
        let id = crate::crypto::new_id();
        let now = now_ms();
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        conn.execute(
            "INSERT INTO mcp_clients(id,name_enc,token_hash,token_prefix,scopes,created_at,expires_at) VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![id, self.enc(&name)?, token_hash, token_prefix, scopes.join(","), now, expires_at],
        )?;
        self.audit_conn(
            &conn,
            actor,
            "client.create",
            "mcp_client",
            &id,
            &format!("scopes={}", scopes.join(",")),
        )?;
        let client = McpClientInfo {
            id,
            name,
            token_prefix,
            scopes,
            created_at: now,
            last_used_at: None,
            revoked_at: None,
            expires_at,
            active: expires_at.map(|e| e > now).unwrap_or(true),
        };
        Ok(CreatedClient { client, token })
    }

    fn client_from_row(&self, row: &rusqlite::Row<'_>) -> rusqlite::Result<McpClientInfo> {
        let name_enc: String = row.get(1)?;
        let scopes_str: String = row.get(4)?;
        let revoked_at: Option<i64> = row.get(6)?;
        let expires_at: Option<i64> = row.get(7)?;
        let now = now_ms();
        Ok(McpClientInfo {
            id: row.get(0)?,
            name: self.dec(&name_enc).unwrap_or_default(),
            token_prefix: row.get(2)?,
            scopes: scopes_str
                .split(',')
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect(),
            created_at: row.get(5)?,
            last_used_at: row.get(3)?,
            revoked_at,
            expires_at,
            active: revoked_at.is_none() && expires_at.map(|e| e > now).unwrap_or(true),
        })
    }

    pub fn list_clients(&self) -> Result<Vec<McpClientInfo>> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let mut stmt = conn.prepare(
            "SELECT id,name_enc,token_prefix,last_used_at,scopes,created_at,revoked_at,expires_at FROM mcp_clients ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map([], |r| self.client_from_row(r))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn revoke_client(&self, id: &str, actor: &str) -> Result<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let changed = conn.execute(
            "UPDATE mcp_clients SET revoked_at=?1 WHERE id=?2 AND revoked_at IS NULL",
            params![now_ms(), id],
        )?;
        if changed == 0 {
            let exists: bool = conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM mcp_clients WHERE id=?1)",
                [id],
                |r| r.get(0),
            )?;
            if !exists {
                return Err(SvError::not_found("MCP client"));
            }
        }
        self.audit_conn(&conn, actor, "client.revoke", "mcp_client", id, "")?;
        Ok(())
    }

    /// Permanently remove a client credential. The token hash is deleted so the
    /// credential can no longer authenticate; this cannot be undone. Callers
    /// should confirm destruction in the UI before invoking this.
    pub fn delete_client(&self, id: &str, actor: &str) -> Result<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let deleted = conn.execute("DELETE FROM mcp_clients WHERE id=?1", [id])?;
        if deleted == 0 {
            return Err(SvError::not_found("MCP client"));
        }
        // Remove per-client rate-limit buckets associated with this credential
        // so deleting a client really clears its local operational material.
        let _ = conn.execute(
            "DELETE FROM rate_limits WHERE bucket LIKE ?1",
            [format!("%{id}%")],
        );
        self.audit_conn(
            &conn,
            actor,
            "client.delete",
            "mcp_client",
            id,
            "credential_deleted",
        )?;
        Ok(())
    }

    /// Revoke every not-yet-revoked client token in one transaction. Returns
    /// the number of newly revoked credentials.
    pub fn revoke_all_clients(&self, actor: &str) -> Result<usize> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let now = now_ms();
        let changed = conn.execute(
            "UPDATE mcp_clients SET revoked_at=?1 WHERE revoked_at IS NULL",
            [now],
        )?;
        self.audit_conn(
            &conn,
            actor,
            "client.revoke_all",
            "vault",
            "",
            &format!("revoked={changed}"),
        )?;
        Ok(changed)
    }

    /// Rotate a client's bearer credential. The old hash is replaced atomically,
    /// so the previous secret stops working immediately and the new full secret
    /// is returned exactly once. The client row/id, name, scopes and creation
    /// time are preserved; a revoked credential becomes active again only when
    /// rotated explicitly with this call.
    pub fn rotate_client(
        &self,
        id: &str,
        expires_at: Option<i64>,
        actor: &str,
    ) -> Result<CreatedClient> {
        let token = crate::crypto::random_token("sv_", 32)?;
        let token_hash = crate::crypto::sha256_hex(token.as_bytes());
        let token_prefix = format!("{}...", &token[..8.min(token.len())]);
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let current: Option<Option<i64>> = conn
            .query_row(
                "SELECT expires_at FROM mcp_clients WHERE id=?1",
                [id],
                |r| r.get::<_, Option<i64>>(0),
            )
            .optional()?;
        let Some(existing_expiry) = current else {
            return Err(SvError::not_found("MCP client"));
        };
        // If the caller omits expires_at, preserve the previous expiry policy.
        let next_expiry = expires_at.or(existing_expiry);
        conn.execute(
            "UPDATE mcp_clients SET token_hash=?1,token_prefix=?2,revoked_at=NULL,expires_at=?3,last_used_at=NULL WHERE id=?4",
            params![token_hash, token_prefix, next_expiry, id],
        )?;
        self.audit_conn(
            &conn,
            actor,
            "client.rotate",
            "mcp_client",
            id,
            &format!(
                "expires_at={}",
                next_expiry
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "never".into())
            ),
        )?;
        let mut stmt = conn.prepare("SELECT id,name_enc,token_prefix,last_used_at,scopes,created_at,revoked_at,expires_at FROM mcp_clients WHERE id=?1")?;
        let client = stmt.query_row([id], |r| self.client_from_row(r))?;
        Ok(CreatedClient { client, token })
    }

    pub fn update_client_scopes(
        &self,
        id: &str,
        scopes: Vec<String>,
        actor: &str,
    ) -> Result<McpClientInfo> {
        let scopes = validate_scopes(&scopes)?;
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let changed = conn.execute(
            "UPDATE mcp_clients SET scopes=?1 WHERE id=?2",
            params![scopes.join(","), id],
        )?;
        if changed == 0 {
            return Err(SvError::not_found("MCP client"));
        }
        self.audit_conn(
            &conn,
            actor,
            "client.update_scopes",
            "mcp_client",
            id,
            &format!("scopes={}", scopes.join(",")),
        )?;
        let mut stmt = conn.prepare("SELECT id,name_enc,token_prefix,last_used_at,scopes,created_at,revoked_at,expires_at FROM mcp_clients WHERE id=?1")?;
        let info = stmt.query_row([id], |r| self.client_from_row(r))?;
        Ok(info)
    }

    pub fn authenticate_token(&self, token: &str) -> Result<AuthContext> {
        let token = token.trim();
        if token.len() < 12 || token.len() > 256 || !token.starts_with("sv_") {
            return Err(SvError::unauthorized("invalid bearer token"));
        }
        let hash = crate::crypto::sha256_hex(token.as_bytes());
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        type SyncStateRow = (String, String, String, Option<i64>, Option<i64>);
        let row: Option<SyncStateRow> = conn
            .query_row(
                "SELECT id,name_enc,scopes,revoked_at,expires_at FROM mcp_clients WHERE token_hash=?1",
                [&hash], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?;
        let Some((id, name_enc, scopes_str, revoked_at, expires_at)) = row else {
            return Err(SvError::unauthorized("invalid bearer token"));
        };
        if revoked_at.is_some() {
            return Err(SvError::unauthorized("token has been revoked"));
        }
        if let Some(exp) = expires_at {
            if exp <= now_ms() {
                return Err(SvError::unauthorized("token has expired"));
            }
        }
        let name = self.dec(&name_enc)?;
        let scopes: Vec<String> = scopes_str
            .split(',')
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect();
        conn.execute(
            "UPDATE mcp_clients SET last_used_at=?1 WHERE id=?2",
            params![now_ms(), id],
        )?;
        Ok(AuthContext::for_client(&id, &name, &scopes))
    }

    pub fn check_rate_limit(&self, bucket: &str, max_count: i64, window_ms: i64) -> Result<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let now = now_ms();
        let window_start = now - (now % window_ms.max(1000));
        let existing: Option<(i64, i64)> = conn
            .query_row(
                "SELECT window_start,count FROM rate_limits WHERE bucket=?1",
                [bucket],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        match existing {
            Some((ws, count)) if ws == window_start => {
                if count >= max_count {
                    return Err(SvError::rate_limited("rate limit exceeded; retry shortly"));
                }
                conn.execute(
                    "UPDATE rate_limits SET count=count+1 WHERE bucket=?1",
                    [bucket],
                )?;
            }
            _ => {
                conn.execute(
                    "INSERT INTO rate_limits(bucket,window_start,count) VALUES(?1,?2,1) ON CONFLICT(bucket) DO UPDATE SET window_start=excluded.window_start,count=1",
                    params![bucket, window_start],
                )?;
            }
        }
        Ok(())
    }
}
