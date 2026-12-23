//! MCP client tokens, per-token rate limiting, and incremental sync engine.

use std::collections::{BTreeMap, HashSet};

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::json;

use crate::auth::{validate_scopes, AuthContext};
use crate::error::{Result, SvError};
use crate::models::*;
use crate::now_ms;
use crate::sync::*;
use crate::tokenize;
use crate::vault::{
    RawMemory, Vault, MAX_CONTENT_CHARS, MAX_SOURCE_REF_CHARS, MAX_SUMMARY_CHARS, MAX_TITLE_CHARS,
    MEMORY_STATUSES,
};

#[derive(serde::Deserialize)]
struct RemoteSyncResponse {
    #[serde(default)]
    server_seq: i64,
    #[serde(default)]
    records: Vec<SyncRecord>,
}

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
            let clean = tokenize::sanitize_text(name.trim(), 80);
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

    // ---------- sync ----------

    pub fn export_sync_payload(&self, since_seq: Option<i64>) -> Result<SyncPayload> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let device_id = self
            .meta_get(&conn, "device_id")?
            .unwrap_or_else(crate::crypto::new_id);
        let outbox_max: i64 =
            conn.query_row("SELECT COALESCE(MAX(seq),0) FROM sync_outbox", [], |r| {
                r.get(0)
            })?;
        let server_seq = self
            .meta_get(&conn, "sync_server_seq")?
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(0);
        let since = since_seq.unwrap_or(0).max(0);
        let mut records = Vec::new();

        // Projects are small; include them all each sync for self-healing snapshots.
        {
            let mut stmt = conn.prepare("SELECT id,name_enc,description_enc,color,created_at,updated_at,archived,revision FROM projects")?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, i64>(4)?,
                    r.get::<_, i64>(5)?,
                    r.get::<_, i64>(6)?,
                    r.get::<_, i64>(7)?,
                ))
            })?;
            for row in rows {
                let (id, name_enc, desc_enc, color, ca, ua, ar, rev) = row?;
                records.push(SyncRecord {
                    collection: "project".into(), id: id.clone(), updated_at: ua, revision: rev, deleted: false,
                    data: Some(json!({
                        "id": id, "name": self.dec(&name_enc)?, "description": self.dec(&desc_enc)?,
                        "color": color, "created_at": ca, "updated_at": ua, "archived": ar != 0, "revision": rev,
                    })),
                });
            }
        }

        // Memories: full initial snapshot when since == 0, otherwise changed since outbox cursor.
        let mut memory_ids: Vec<(String, Option<String>, i64)> = Vec::new();
        if since <= 0 {
            let mut stmt = conn.prepare("SELECT id,updated_at FROM memories WHERE deleted_at IS NULL ORDER BY updated_at DESC")?;
            let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
            for r in rows {
                let (id, ua) = r?;
                memory_ids.push((id, Some("upsert".into()), ua));
            }
        } else {
            let mut stmt = conn.prepare("SELECT entity_type,entity_id,op,updated_at FROM sync_outbox WHERE seq > ?1 ORDER BY seq ASC")?;
            let rows = stmt.query_map([since], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                ))
            })?;
            let mut latest: BTreeMap<String, (String, i64)> = BTreeMap::new();
            for r in rows {
                let (etype, eid, op, ua) = r?;
                if etype == "memory" {
                    latest.insert(eid, (op, ua));
                }
            }
            for (eid, (op, ua)) in latest {
                memory_ids.push((eid, Some(op), ua));
            }
        }
        for (mid, _op, _ua) in memory_ids {
            let raw = match self.fetch_raw_memory(&conn, &mid, true) {
                Ok(r) => r,
                Err(_) => continue,
            };
            if raw.locked {
                // Locked memories never leave the device. If one was previously synced,
                // emit a tombstone so the gateway removes its copy.
                if since > 0 {
                    records.push(SyncRecord {
                        collection: "memory".into(),
                        id: raw.id.clone(),
                        updated_at: now_ms(),
                        revision: raw.revision,
                        deleted: true,
                        data: None,
                    });
                }
                continue;
            }
            if raw.deleted_at.is_some() {
                records.push(SyncRecord {
                    collection: "memory".into(),
                    id: raw.id.clone(),
                    updated_at: raw.deleted_at.unwrap_or(raw.updated_at),
                    revision: raw.revision,
                    deleted: true,
                    data: None,
                });
                continue;
            }
            let title = self.dec(&raw.title_enc)?;
            let content = self.dec(&raw.content_enc)?;
            let summary = self.dec(&raw.summary_enc)?;
            let source_ref = self.dec(&raw.source_ref_enc)?;
            let tags = self.load_tags(&conn, &raw.id)?;
            let entities = self.load_entities(&conn, &raw.id)?;
            records.push(SyncRecord {
                collection: "memory".into(), id: raw.id.clone(), updated_at: raw.updated_at,
                revision: raw.revision, deleted: false,
                data: Some(json!({
                    "id": raw.id, "kind": raw.kind, "layer": raw.layer, "title": title, "content": content,
                    "summary": summary, "source_type": raw.source_type, "source_ref": source_ref,
                    "project_id": raw.project_id, "status": raw.status, "sensitivity": raw.sensitivity,
                    "locked": false, "pinned": raw.pinned, "importance": raw.importance,
                    "confidence": raw.confidence, "tags": tags, "entities": entities,
                    "created_at": raw.created_at, "updated_at": raw.updated_at, "revision": raw.revision,
                })),
            });
        }

        // Relationships are small and included as a snapshot.
        {
            let mut stmt = conn.prepare("SELECT id,from_id,to_id,relation,confidence,confirmed,origin,evidence_enc,created_at FROM relationships")?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, f64>(4)?,
                    r.get::<_, i64>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, String>(7)?,
                    r.get::<_, i64>(8)?,
                ))
            })?;
            for r in rows {
                let (id, from_id, to_id, relation, confidence, confirmed, origin, ev, ca) = r?;
                records.push(SyncRecord {
                    collection: "relationship".into(),
                    id: id.clone(),
                    updated_at: ca,
                    revision: 1,
                    deleted: false,
                    data: Some(json!({
                        "id": id, "from_id": from_id, "to_id": to_id, "relation": relation,
                        "confidence": confidence, "confirmed": confirmed != 0, "origin": origin,
                        "evidence": self.dec(&ev)?, "created_at": ca,
                    })),
                });
            }
        }
        Ok(SyncPayload {
            format: "secretvault-sync-v1".into(),
            device_id,
            generated_at: now_ms(),
            client_outbox_seq: outbox_max,
            server_seq,
            records,
        })
    }

    pub fn apply_sync_response(&self, remote_json: &str) -> Result<SyncApplyResult> {
        let remote: RemoteSyncResponse = serde_json::from_str(remote_json)?;
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let mut result = SyncApplyResult {
            server_seq: remote.server_seq,
            records_received: remote.records.len(),
            ..Default::default()
        };
        for rec in remote.records {
            match rec.collection.as_str() {
                "memory" => self.apply_remote_memory(&conn, &rec, &mut result)?,
                "project" => self.apply_remote_project(&conn, &rec, &mut result)?,
                "relationship" => self.apply_remote_relationship(&conn, &rec, &mut result)?,
                _ => result.skipped += 1,
            }
        }
        if remote.server_seq > 0 {
            self.meta_set(&conn, "sync_server_seq", &remote.server_seq.to_string())?;
        }
        self.meta_set(&conn, "sync_last_at", &now_ms().to_string())?;
        Ok(result)
    }

    fn apply_remote_memory(
        &self,
        conn: &Connection,
        rec: &SyncRecord,
        out: &mut SyncApplyResult,
    ) -> Result<()> {
        let local: Option<RawMemory> = conn
            .query_row(
                &format!("{} WHERE m.id=?1", crate::vault::MEMORY_SELECT),
                [&rec.id],
                RawMemory::from_row,
            )
            .optional()?;
        if rec.deleted {
            let Some(local) = local else {
                out.skipped += 1;
                return Ok(());
            };
            if local.locked {
                out.conflicts += 1;
                out.skipped += 1;
                return Ok(());
            }
            if rec.updated_at >= local.updated_at {
                if local.deleted_at.is_none() {
                    conn.execute("UPDATE memories SET deleted_at=?1,status='archived',updated_at=?1,revision=revision+1 WHERE id=?2", params![rec.updated_at, rec.id])?;
                    out.applied += 1;
                } else {
                    out.skipped += 1;
                }
            } else {
                out.conflicts += 1;
                out.skipped += 1;
            }
            return Ok(());
        }
        let Some(data) = &rec.data else {
            out.skipped += 1;
            return Ok(());
        };
        let s = |key: &str, default: &str| -> String {
            data.get(key)
                .and_then(|v| v.as_str())
                .unwrap_or(default)
                .to_string()
        };
        let kind = {
            let v = s("kind", "note");
            if MEMORY_KINDS.contains(&v.as_str()) {
                v
            } else {
                "note".into()
            }
        };
        let layer = {
            let v = s("layer", "raw");
            if MEMORY_LAYERS.contains(&v.as_str()) {
                v
            } else {
                "raw".into()
            }
        };
        let sensitivity = {
            let v = s("sensitivity", "normal");
            if SENSITIVITIES.contains(&v.as_str()) {
                v
            } else {
                "normal".into()
            }
        };
        let status = {
            let v = s("status", "active");
            if MEMORY_STATUSES.contains(&v.as_str()) {
                v
            } else {
                "active".into()
            }
        };
        let title = tokenize::sanitize_text(&s("title", "Untitled"), MAX_TITLE_CHARS);
        if title.is_empty() {
            out.skipped += 1;
            return Ok(());
        }
        let content = tokenize::sanitize_text(&s("content", ""), MAX_CONTENT_CHARS);
        let summary = tokenize::sanitize_text(&s("summary", ""), MAX_SUMMARY_CHARS);
        let source_type = tokenize::sanitize_text(&s("source_type", "sync"), 40);
        let source_ref = tokenize::sanitize_text(&s("source_ref", ""), MAX_SOURCE_REF_CHARS);
        let project_id = data
            .get("project_id")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let importance = data
            .get("importance")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.5)
            .clamp(0.0, 1.0);
        let confidence = data
            .get("confidence")
            .and_then(|v| v.as_f64())
            .unwrap_or(1.0)
            .clamp(0.0, 1.0);
        let pinned = data
            .get("pinned")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let tags: Vec<String> = data
            .get("tags")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let entities: Vec<String> = data
            .get("entities")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let remote_updated = data
            .get("updated_at")
            .and_then(|v| v.as_i64())
            .unwrap_or(rec.updated_at);
        let remote_rev = data
            .get("revision")
            .and_then(|v| v.as_i64())
            .unwrap_or(rec.revision)
            .max(1);
        let created_at = data
            .get("created_at")
            .and_then(|v| v.as_i64())
            .unwrap_or(remote_updated);
        if let Some(local) = local {
            if local.locked {
                out.conflicts += 1;
                out.skipped += 1;
                return Ok(());
            }
            let remote_newer = remote_updated > local.updated_at
                || (remote_updated == local.updated_at && remote_rev > local.revision);
            if !remote_newer {
                out.skipped += 1;
                if remote_updated < local.updated_at || remote_rev < local.revision {
                    out.conflicts += 1;
                }
                return Ok(());
            }
            self.insert_version_conn(
                conn,
                &local.id,
                local.revision,
                &local.title_enc,
                &local.content_enc,
                &local.summary_enc,
                "sync",
                "remote_update",
                now_ms(),
            )?;
            let hash = self.crypto.content_hash(&title, &content);
            let project_id = project_id.filter(|pid| {
                conn.query_row(
                    "SELECT EXISTS(SELECT 1 FROM projects WHERE id=?1)",
                    [pid],
                    |r| r.get::<_, bool>(0),
                )
                .unwrap_or(false)
            });
            conn.execute(
                "UPDATE memories SET kind=?1,layer=?2,title_enc=?3,content_enc=?4,summary_enc=?5,source_type=?6,source_ref_enc=?7,project_id=?8,status=?9,sensitivity=?10,locked=0,pinned=?11,importance=?12,confidence=?13,deleted_at=NULL,updated_at=?14,revision=?15,content_hash=?16 WHERE id=?17",
                params![kind, layer, self.enc(&title)?, self.enc(&content)?, self.enc(&summary)?, source_type, self.enc(&source_ref)?, project_id, status, sensitivity, pinned as i64, importance, confidence, remote_updated, remote_rev, hash, local.id],
            )?;
            let normalized = self.set_memory_tags(conn, &local.id, &tags)?;
            self.set_memory_entities(conn, &local.id, &entities)?;
            self.rebuild_tokens(
                conn,
                &local.id,
                &title,
                &content,
                &summary,
                &source_ref,
                &normalized,
            )?;
            out.applied += 1;
        } else {
            let valid_project = project_id.filter(|pid| {
                conn.query_row(
                    "SELECT EXISTS(SELECT 1 FROM projects WHERE id=?1)",
                    [pid],
                    |r| r.get::<_, bool>(0),
                )
                .unwrap_or(false)
            });
            self.insert_memory_record_conn(
                conn,
                &rec.id,
                &kind,
                &layer,
                &title,
                &content,
                &summary,
                &source_type,
                &source_ref,
                valid_project.as_deref(),
                &status,
                &sensitivity,
                false,
                pinned,
                importance,
                confidence,
                &tags,
                &entities,
                created_at,
                remote_updated,
                remote_rev,
            )?;
            conn.execute(
                "DELETE FROM sync_outbox WHERE entity_type='memory' AND entity_id=?1",
                [&rec.id],
            )?;
            out.applied += 1;
        }
        Ok(())
    }

    fn apply_remote_project(
        &self,
        conn: &Connection,
        rec: &SyncRecord,
        out: &mut SyncApplyResult,
    ) -> Result<()> {
        let Some(data) = &rec.data else {
            out.skipped += 1;
            return Ok(());
        };
        let s = |key: &str, default: &str| {
            data.get(key)
                .and_then(|v| v.as_str())
                .unwrap_or(default)
                .to_string()
        };
        let name = tokenize::sanitize_text(s("name", "").trim(), 120);
        if name.is_empty() {
            out.skipped += 1;
            return Ok(());
        }
        let desc = tokenize::sanitize_text(&s("description", ""), 2000);
        let color = crate::vault::validate_color(&s("color", "#8B5CF6"))
            .unwrap_or_else(|_| "#8B5CF6".into());
        let remote_updated = data
            .get("updated_at")
            .and_then(|v| v.as_i64())
            .unwrap_or(rec.updated_at);
        let created_at = data
            .get("created_at")
            .and_then(|v| v.as_i64())
            .unwrap_or(remote_updated);
        let archived = data
            .get("archived")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let local_updated: Option<i64> = conn
            .query_row(
                "SELECT updated_at FROM projects WHERE id=?1",
                [&rec.id],
                |r| r.get(0),
            )
            .optional()?;
        match local_updated {
            Some(lu) if remote_updated > lu => {
                conn.execute(
                    "UPDATE projects SET name_enc=?1,description_enc=?2,color=?3,archived=?4,updated_at=?5,revision=revision+1 WHERE id=?6",
                    params![self.enc(&name)?, self.enc(&desc)?, color, archived as i64, remote_updated, rec.id],
                )?;
                out.applied += 1;
            }
            Some(lu) => {
                out.skipped += 1;
                if remote_updated < lu {
                    out.conflicts += 1;
                }
            }
            None => {
                conn.execute(
                    "INSERT INTO projects(id,name_enc,description_enc,color,created_at,updated_at,archived,revision) VALUES(?1,?2,?3,?4,?5,?6,?7,1)",
                    params![rec.id, self.enc(&name)?, self.enc(&desc)?, color, created_at, remote_updated, archived as i64],
                )?;
                conn.execute(
                    "DELETE FROM sync_outbox WHERE entity_type='project' AND entity_id=?1",
                    [&rec.id],
                )?;
                out.applied += 1;
            }
        }
        Ok(())
    }

    fn apply_remote_relationship(
        &self,
        conn: &Connection,
        rec: &SyncRecord,
        out: &mut SyncApplyResult,
    ) -> Result<()> {
        let Some(data) = &rec.data else {
            out.skipped += 1;
            return Ok(());
        };
        let from_id = data.get("from_id").and_then(|v| v.as_str()).unwrap_or("");
        let to_id = data.get("to_id").and_then(|v| v.as_str()).unwrap_or("");
        let relation = data.get("relation").and_then(|v| v.as_str()).unwrap_or("");
        if from_id.is_empty() || to_id.is_empty() || relation.is_empty() || from_id == to_id {
            out.skipped += 1;
            return Ok(());
        }
        let a: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM memories WHERE id=?1)",
                [from_id],
                |r| r.get(0),
            )
            .unwrap_or(false);
        let b: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM memories WHERE id=?1)",
                [to_id],
                |r| r.get(0),
            )
            .unwrap_or(false);
        if !a || !b {
            out.skipped += 1;
            return Ok(());
        }
        let confidence = data
            .get("confidence")
            .and_then(|v| v.as_f64())
            .unwrap_or(1.0)
            .clamp(0.0, 1.0);
        let confirmed = data
            .get("confirmed")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let origin = data
            .get("origin")
            .and_then(|v| v.as_str())
            .unwrap_or("sync");
        let evidence = tokenize::sanitize_text(
            data.get("evidence").and_then(|v| v.as_str()).unwrap_or(""),
            500,
        );
        let created_at = data
            .get("created_at")
            .and_then(|v| v.as_i64())
            .unwrap_or(rec.updated_at);
        let changed = conn.execute(
            "INSERT OR IGNORE INTO relationships(id,from_id,to_id,relation,confidence,confirmed,origin,evidence_enc,created_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params![rec.id, from_id, to_id, relation, confidence, confirmed as i64, origin, self.enc(&evidence)?, created_at],
        )?;
        if changed > 0 {
            out.applied += 1;
        } else {
            out.skipped += 1;
        }
        Ok(())
    }

    pub fn ack_sync(&self, outbox_seq: i64, server_seq: Option<i64>) -> Result<SyncState> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        conn.execute(
            "DELETE FROM sync_outbox WHERE seq <= ?1",
            [outbox_seq.max(0)],
        )?;
        if let Some(s) = server_seq {
            self.meta_set(&conn, "sync_server_seq", &s.max(0).to_string())?;
        }
        self.meta_set(&conn, "sync_acked_outbox", &outbox_seq.to_string())?;
        self.sync_state_conn(&conn)
    }

    fn sync_state_conn(&self, conn: &Connection) -> Result<SyncState> {
        let device_id = self.meta_get(conn, "device_id")?.unwrap_or_default();
        let outbox_seq: i64 =
            conn.query_row("SELECT COALESCE(MAX(seq),0) FROM sync_outbox", [], |r| {
                r.get(0)
            })?;
        let server_seq = self
            .meta_get(conn, "sync_server_seq")?
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(0);
        let last_sync_at = self
            .meta_get(conn, "sync_last_at")?
            .and_then(|s| s.parse::<i64>().ok());
        let pending: i64 = conn.query_row("SELECT COUNT(*) FROM sync_outbox", [], |r| r.get(0))?;
        Ok(SyncState {
            device_id,
            outbox_seq,
            server_seq,
            last_sync_at,
            pending_changes: pending,
        })
    }

    pub fn sync_state(&self) -> Result<SyncState> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        self.sync_state_conn(&conn)
    }
}

#[allow(dead_code)]
fn _keep_imports(_a: AuthContext, _ids: HashSet<String>) {}
