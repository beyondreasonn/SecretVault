//! Memory CRUD, version history, local memory processing, and merge/restore.

use std::collections::HashSet;

use rusqlite::{params, Connection, OptionalExtension};

use crate::error::{Result, SvError};
use crate::models::*;
use crate::now_ms;
use crate::processing;
use crate::tokenize;
use crate::vault::{
    clean_title, contains_ci, normalize_folder, validate_enum, validate_unit, RawMemory, Vault,
    MAX_CONTENT_CHARS, MAX_SOURCE_REF_CHARS, MAX_SUMMARY_CHARS, MAX_TITLE_CHARS, MEMORY_STATUSES,
};

impl Vault {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn insert_memory_record_conn(
        &self,
        conn: &Connection,
        id: &str,
        kind: &str,
        layer: &str,
        title: &str,
        content: &str,
        summary: &str,
        source_type: &str,
        source_ref: &str,
        folder: &str,
        project_id: Option<&str>,
        status: &str,
        sensitivity: &str,
        locked: bool,
        pinned: bool,
        importance: f64,
        confidence: f64,
        tags: &[String],
        entities: &[String],
        created_at: i64,
        updated_at: i64,
        revision: i64,
    ) -> Result<()> {
        let content_hash = self.crypto.content_hash(title, content);
        conn.execute(
            "INSERT INTO memories(id,kind,layer,title_enc,content_enc,summary_enc,source_type,source_ref_enc,folder_enc,project_id,status,sensitivity,locked,pinned,importance,confidence,deleted_at,created_at,updated_at,revision,content_hash)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,NULL,?17,?18,?19,?20)",
            params![
                id, kind, layer, self.enc(title)?, self.enc(content)?, self.enc(summary)?,
                source_type, self.enc(source_ref)?, self.enc(folder)?, project_id, status, sensitivity,
                locked as i64, pinned as i64, importance, confidence, created_at, updated_at, revision, content_hash
            ],
        )?;
        let tags = self.set_memory_tags(conn, id, tags)?;
        self.set_memory_entities(conn, id, entities)?;
        self.rebuild_tokens(conn, id, title, content, summary, source_ref, &tags)?;
        Ok(())
    }

    pub(crate) fn detail_conn(&self, conn: &Connection, raw: &RawMemory) -> Result<MemoryDetail> {
        let summary = self.summary_from_raw(conn, raw)?;
        let content = self.dec(&raw.content_enc)?;
        let entities = self.load_entities(conn, &raw.id)?;
        let attachments = self.attachments_for_memory_conn(conn, &raw.id)?;
        let relationships = self.relationships_for(conn, &raw.id)?;
        let versions = self.versions_for_conn(conn, &raw.id)?;
        let mut dup_stmt = conn.prepare(
            "SELECT id FROM memories WHERE content_hash=?1 AND id<>?2 AND deleted_at IS NULL LIMIT 10",
        )?;
        let dup_rows =
            dup_stmt.query_map(params![raw.content_hash, raw.id], |r| r.get::<_, String>(0))?;
        let mut duplicate_ids = Vec::new();
        for r in dup_rows {
            duplicate_ids.push(r?);
        }
        Ok(MemoryDetail {
            summary,
            content,
            entities,
            attachments,
            relationships,
            versions,
            duplicate_ids,
        })
    }

    pub(crate) fn versions_for_conn(
        &self,
        conn: &Connection,
        memory_id: &str,
    ) -> Result<Vec<MemoryVersion>> {
        let mut stmt = conn.prepare(
            "SELECT id,revision,title_enc,summary_enc,changed_by,change_reason,created_at FROM memory_versions WHERE memory_id=?1 ORDER BY created_at DESC, id DESC LIMIT 50",
        )?;
        let rows = stmt.query_map([memory_id], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, i64>(6)?,
            ))
        })?;
        let mut out = Vec::new();
        for r in rows {
            let (id, revision, title_enc, summary_enc, changed_by, change_reason, created_at) = r?;
            out.push(MemoryVersion {
                id,
                memory_id: memory_id.to_string(),
                revision,
                title: self.dec(&title_enc)?,
                content: None,
                summary: self.dec(&summary_enc)?,
                changed_by,
                change_reason,
                created_at,
            });
        }
        Ok(out)
    }

    pub fn capture_memory(&self, input: &CaptureInput, actor: &str) -> Result<MemoryDetail> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let tx = conn.unchecked_transaction()?;
        let id = self.capture_memory_conn(&tx, input, actor)?;
        let raw = self.fetch_raw_memory(&tx, &id, false)?;
        let detail = self.detail_conn(&tx, &raw)?;
        tx.commit()?;
        Ok(detail)
    }

    pub(crate) fn capture_memory_conn(
        &self,
        conn: &Connection,
        input: &CaptureInput,
        actor: &str,
    ) -> Result<String> {
        let content = tokenize::sanitize_text(input.content.trim(), MAX_CONTENT_CHARS);
        let title_raw = tokenize::sanitize_text(input.title.trim(), MAX_TITLE_CHARS);
        let source_ref = tokenize::sanitize_text(input.source_ref.trim(), MAX_SOURCE_REF_CHARS);
        let folder = normalize_folder(input.folder.as_deref().unwrap_or(""))?;
        if content.is_empty() && source_ref.is_empty() {
            return Err(SvError::invalid("content or source_ref is required"));
        }
        let title = clean_title(&title_raw, &content);
        let kind = if input.kind.is_empty() {
            "note".to_string()
        } else {
            input.kind.clone()
        };
        validate_enum("kind", &kind, MEMORY_KINDS)?;
        let layer = if input.layer.is_empty() {
            "raw".to_string()
        } else {
            input.layer.clone()
        };
        validate_enum("layer", &layer, MEMORY_LAYERS)?;
        let sensitivity = input.sensitivity.clone().unwrap_or_else(|| "normal".into());
        validate_enum("sensitivity", &sensitivity, SENSITIVITIES)?;
        let importance = validate_unit("importance", input.importance.unwrap_or(0.5))?;
        let ai = actor.starts_with("mcp:");
        let confidence = validate_unit(
            "confidence",
            input.confidence.unwrap_or(if ai { 0.8 } else { 1.0 }),
        )?;
        let status = input.status.clone().unwrap_or_else(|| {
            if ai {
                "needs_review".into()
            } else {
                "active".into()
            }
        });
        validate_enum("status", &status, MEMORY_STATUSES)?;
        let source_type = if input.source_type.trim().is_empty() {
            match kind.as_str() {
                "url" => "url",
                "document" | "pdf" | "image" | "audio" => "import",
                _ => "manual",
            }
            .to_string()
        } else {
            tokenize::sanitize_text(input.source_type.trim(), 40)
        };
        let project_id = self.resolve_project_conn(
            conn,
            input.project_id.as_deref(),
            input.project.as_deref(),
            true,
        )?;
        let tags = processing::extract_tags(&content, &input.tags);
        let summary = processing::extract_summary(&content, 260);
        let entities = processing::extract_entities(&content);
        let now = now_ms();
        let id = crate::crypto::new_id();
        self.insert_memory_record_conn(
            conn,
            &id,
            &kind,
            &layer,
            &title,
            &content,
            &summary,
            &source_type,
            &source_ref,
            &folder,
            project_id.as_deref(),
            &status,
            &sensitivity,
            input.locked,
            input.pinned,
            importance,
            confidence,
            &tags,
            &entities,
            now,
            now,
            1,
        )?;
        self.audit_conn(
            conn,
            actor,
            "memory.create",
            "memory",
            &id,
            &format!("kind={kind};layer={layer}"),
        )?;
        if input.run_processing.unwrap_or(true) {
            self.process_memory_conn(conn, &id, actor)?;
        }
        Ok(id)
    }

    pub fn get_memory(&self, id: &str, include_deleted: bool) -> Result<MemoryDetail> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let raw = self.fetch_raw_memory(&conn, id, include_deleted)?;
        self.detail_conn(&conn, &raw)
    }

    pub(crate) fn update_memory_conn(
        &self,
        conn: &Connection,
        id: &str,
        patch: &MemoryPatch,
        actor: &str,
    ) -> Result<MemoryDetail> {
        let raw = self.fetch_raw_memory(conn, id, false)?;
        if raw.locked && actor.starts_with("mcp:") {
            return Err(SvError::locked("memory is locked from AI access"));
        }
        let mut title = self.dec(&raw.title_enc)?;
        let mut content = self.dec(&raw.content_enc)?;
        let mut summary = self.dec(&raw.summary_enc)?;
        let mut kind = raw.kind.clone();
        let mut layer = raw.layer.clone();
        let mut source_type = raw.source_type.clone();
        let mut source_ref = self.dec(&raw.source_ref_enc)?;
        let mut folder = self.dec(&raw.folder_enc)?;
        let mut project_id = raw.project_id.clone();
        let mut sensitivity = raw.sensitivity.clone();
        let mut locked = raw.locked;
        let mut pinned = raw.pinned;
        let mut importance = raw.importance;
        let mut confidence = raw.confidence;
        let mut status = raw.status.clone();
        let mut tags: Option<Vec<String>> = None;
        let mut text_changed = false;

        if let Some(t) = &patch.title {
            let clean = tokenize::sanitize_text(t.trim(), MAX_TITLE_CHARS);
            if clean.is_empty() {
                return Err(SvError::invalid("title cannot be empty"));
            }
            if clean != title {
                title = clean;
                text_changed = true;
            }
        }
        if let Some(c) = &patch.content {
            let clean = tokenize::sanitize_text(c.trim(), MAX_CONTENT_CHARS);
            if clean != content {
                content = clean;
                text_changed = true;
            }
        }
        if let Some(s) = &patch.summary {
            let clean = tokenize::sanitize_text(s.trim(), MAX_SUMMARY_CHARS);
            if clean != summary {
                summary = clean;
                text_changed = true;
            }
        }
        if let Some(k) = &patch.kind {
            validate_enum("kind", k, MEMORY_KINDS)?;
            kind = k.clone();
        }
        if let Some(l) = &patch.layer {
            validate_enum("layer", l, MEMORY_LAYERS)?;
            layer = l.clone();
        }
        if let Some(s) = &patch.source_type {
            source_type = tokenize::sanitize_text(s.trim(), 40);
            if source_type.is_empty() {
                source_type = "manual".into();
            }
        }
        if let Some(s) = &patch.source_ref {
            source_ref = tokenize::sanitize_text(s.trim(), MAX_SOURCE_REF_CHARS);
        }
        if let Some(f) = &patch.folder {
            let clean = normalize_folder(f)?;
            if clean != folder {
                folder = clean;
            }
        }
        if patch.clear_project {
            project_id = None;
        } else if let Some(pid) = &patch.project_id {
            if pid.trim().is_empty() {
                project_id = None;
            } else {
                let exists: bool = conn.query_row(
                    "SELECT EXISTS(SELECT 1 FROM projects WHERE id=?1)",
                    [pid.trim()],
                    |r| r.get(0),
                )?;
                if !exists {
                    return Err(SvError::not_found("project"));
                }
                project_id = Some(pid.trim().to_string());
            }
        }
        if let Some(t) = &patch.tags {
            tags = Some(t.clone());
        }
        if let Some(s) = &patch.sensitivity {
            validate_enum("sensitivity", s, SENSITIVITIES)?;
            sensitivity = s.clone();
        }
        if let Some(l) = patch.locked {
            locked = l;
        }
        if let Some(p) = patch.pinned {
            pinned = p;
        }
        if let Some(i) = patch.importance {
            importance = validate_unit("importance", i)?;
        }
        if let Some(c) = patch.confidence {
            confidence = validate_unit("confidence", c)?;
        }
        if let Some(s) = &patch.status {
            validate_enum("status", s, MEMORY_STATUSES)?;
            status = s.clone();
        }
        if text_changed && patch.summary.is_none() {
            summary = processing::extract_summary(&content, 260);
        }
        if let Some(provided) = tags {
            tags = Some(processing::extract_tags(&content, &provided));
        } else if text_changed {
            let existing = self.load_tags(conn, id)?;
            tags = Some(processing::extract_tags(&content, &existing));
        }
        let explicit_meta_change = patch.kind.is_some()
            || patch.layer.is_some()
            || patch.status.is_some()
            || patch.locked.is_some()
            || patch.pinned.is_some()
            || patch.importance.is_some()
            || patch.confidence.is_some()
            || patch.sensitivity.is_some()
            || patch.project_id.is_some()
            || patch.clear_project
            || patch.source_ref.is_some()
            || patch.source_type.is_some()
            || patch.folder.is_some();
        if !text_changed && !explicit_meta_change && tags.is_none() {
            return self.detail_conn(conn, &raw);
        }
        let now = now_ms();
        if text_changed {
            self.insert_version_conn(
                conn,
                id,
                raw.revision,
                &raw.title_enc,
                &raw.content_enc,
                &raw.summary_enc,
                actor,
                patch.change_reason.as_deref().unwrap_or("update"),
                now,
            )?;
        }
        let final_tags = tags.unwrap_or_else(|| self.load_tags(conn, id).unwrap_or_default());
        let new_hash = self.crypto.content_hash(&title, &content);
        let new_revision = raw.revision + 1;
        conn.execute(
            "UPDATE memories SET kind=?1,layer=?2,title_enc=?3,content_enc=?4,summary_enc=?5,source_type=?6,source_ref_enc=?7,folder_enc=?8,project_id=?9,status=?10,sensitivity=?11,locked=?12,pinned=?13,importance=?14,confidence=?15,updated_at=?16,revision=?17,content_hash=?18 WHERE id=?19",
            params![
                kind, layer, self.enc(&title)?, self.enc(&content)?, self.enc(&summary)?, source_type,
                self.enc(&source_ref)?, self.enc(&folder)?, project_id, status, sensitivity,
                locked as i64, pinned as i64, importance, confidence, now, new_revision, new_hash, id
            ],
        )?;
        if project_id != raw.project_id {
            self.cleanup_cross_project_relationships_conn(conn, id)?;
        }
        let normalized_tags = self.set_memory_tags(conn, id, &final_tags)?;
        let entities = if text_changed {
            processing::extract_entities(&content)
        } else {
            self.load_entities(conn, id)?
        };
        self.set_memory_entities(conn, id, &entities)?;
        self.rebuild_tokens(
            conn,
            id,
            &title,
            &content,
            &summary,
            &source_ref,
            &normalized_tags,
        )?;
        self.audit_conn(
            conn,
            actor,
            "memory.update",
            "memory",
            id,
            &format!("revision={new_revision}"),
        )?;
        let updated = self.fetch_raw_memory(conn, id, false)?;
        self.detail_conn(conn, &updated)
    }

    pub fn update_memory(
        &self,
        id: &str,
        patch: &MemoryPatch,
        actor: &str,
    ) -> Result<MemoryDetail> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let tx = conn.unchecked_transaction()?;
        let detail = self.update_memory_conn(&tx, id, patch, actor)?;
        tx.commit()?;
        Ok(detail)
    }

    /// AI/MCP update path: checks the existing memory's lock and sensitivity
    /// (not only the requested patch) before applying changes.
    pub fn update_memory_for_ai(
        &self,
        id: &str,
        patch: &MemoryPatch,
        actor: &str,
        allow_sensitive: bool,
    ) -> Result<MemoryDetail> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let tx = conn.unchecked_transaction()?;
        let existing = self.fetch_raw_memory(&tx, id, false)?;
        if existing.locked {
            return Err(SvError::locked("memory is locked from AI access"));
        }
        if existing.sensitivity != "normal" && !allow_sensitive {
            return Err(SvError::forbidden(
                "memory is sensitive and requires memory:read:sensitive",
            ));
        }
        let detail = self.update_memory_conn(&tx, id, patch, actor)?;
        tx.commit()?;
        Ok(detail)
    }

    pub fn set_locked(&self, id: &str, locked: bool, actor: &str) -> Result<MemoryDetail> {
        let patch = MemoryPatch {
            locked: Some(locked),
            ..Default::default()
        };
        self.update_memory(id, &patch, actor)
    }

    pub fn delete_memory(&self, id: &str, actor: &str) -> Result<()> {
        self.delete_memory_inner(id, actor, true)
    }

    /// AI/MCP delete path: locked memories are always refused and sensitive
    /// memories require the `memory:read:sensitive` scope even for deletion.
    pub fn delete_memory_for_ai(&self, id: &str, actor: &str, allow_sensitive: bool) -> Result<()> {
        self.delete_memory_inner(id, actor, allow_sensitive)
    }

    fn delete_memory_inner(&self, id: &str, actor: &str, allow_sensitive: bool) -> Result<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let raw = self.fetch_raw_memory(&conn, id, false)?;
        if actor.starts_with("mcp:") {
            if raw.locked {
                return Err(SvError::locked("memory is locked from AI access"));
            }
            if raw.sensitivity != "normal" && !allow_sensitive {
                return Err(SvError::forbidden(
                    "memory is sensitive and requires memory:read:sensitive",
                ));
            }
        }
        let now = now_ms();
        conn.execute(
            "UPDATE memories SET deleted_at=?1,status='archived' WHERE id=?2",
            params![now, id],
        )?;
        self.audit_conn(&conn, actor, "memory.delete", "memory", id, "soft_delete")?;
        Ok(())
    }

    /// AI/MCP single-memory read path. Enforces lock/sensitivity checks and
    /// strips relationships that point at inaccessible memories.
    pub fn get_memory_for_ai(&self, id: &str, allow_sensitive: bool) -> Result<MemoryDetail> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let raw = self.fetch_raw_memory(&conn, id, false)?;
        if raw.locked {
            return Err(SvError::locked("memory is locked from AI access"));
        }
        if raw.sensitivity != "normal" && !allow_sensitive {
            return Err(SvError::forbidden(
                "memory is sensitive and requires memory:read:sensitive",
            ));
        }
        let mut detail = self.detail_conn(&conn, &raw)?;
        detail.relationships =
            self.relationships_for_filtered(&conn, id, allow_sensitive, false)?;
        detail
            .duplicate_ids
            .retain(|dup_id| match self.fetch_raw_memory(&conn, dup_id, false) {
                Ok(r) => !r.locked && (allow_sensitive || r.sensitivity == "normal"),
                Err(_) => false,
            });
        Ok(detail)
    }

    pub fn restore_deleted_memory(&self, id: &str, actor: &str) -> Result<MemoryDetail> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let tx = conn.unchecked_transaction()?;
        let raw = self.fetch_raw_memory(&tx, id, true)?;
        if raw.deleted_at.is_none() {
            return Err(SvError::conflict("memory is not deleted"));
        }
        if raw.locked && actor.starts_with("mcp:") {
            return Err(SvError::locked("memory is locked from AI access"));
        }
        let now = now_ms();
        tx.execute(
            "UPDATE memories SET deleted_at=NULL,status='active',updated_at=?1,revision=revision+1 WHERE id=?2",
            params![now, id],
        )?;
        self.audit_conn(&tx, actor, "memory.restore", "memory", id, "")?;
        let updated = self.fetch_raw_memory(&tx, id, false)?;
        let detail = self.detail_conn(&tx, &updated)?;
        tx.commit()?;
        Ok(detail)
    }

    pub fn restore_version(
        &self,
        memory_id: &str,
        version_id: i64,
        actor: &str,
    ) -> Result<MemoryDetail> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let tx = conn.unchecked_transaction()?;
        let raw = self.fetch_raw_memory(&tx, memory_id, false)?;
        if raw.locked && actor.starts_with("mcp:") {
            return Err(SvError::locked("memory is locked from AI access"));
        }
        let version = tx
            .query_row(
                "SELECT revision,title_enc,content_enc,summary_enc,changed_by,created_at FROM memory_versions WHERE id=?1 AND memory_id=?2",
                params![version_id, memory_id],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get::<_, i64>(5)?)),
            )
            .optional()?
            .ok_or_else(|| SvError::not_found("memory version"))?;
        let title = self.dec(&version.1)?;
        let content = self.dec(&version.2)?;
        let summary = self.dec(&version.3)?;
        let now = now_ms();
        self.insert_version_conn(
            &tx,
            memory_id,
            raw.revision,
            &raw.title_enc,
            &raw.content_enc,
            &raw.summary_enc,
            actor,
            "before_restore",
            now,
        )?;
        let new_revision = raw.revision + 1;
        let new_hash = self.crypto.content_hash(&title, &content);
        tx.execute(
            "UPDATE memories SET title_enc=?1,content_enc=?2,summary_enc=?3,updated_at=?4,revision=?5,content_hash=?6 WHERE id=?7",
            params![self.enc(&title)?, self.enc(&content)?, self.enc(&summary)?, now, new_revision, new_hash, memory_id],
        )?;
        let tags = self.load_tags(&tx, memory_id)?;
        let source_ref = self.dec(&raw.source_ref_enc)?;
        let entities = processing::extract_entities(&content);
        self.set_memory_entities(&tx, memory_id, &entities)?;
        self.rebuild_tokens(
            &tx,
            memory_id,
            &title,
            &content,
            &summary,
            &source_ref,
            &tags,
        )?;
        self.audit_conn(
            &tx,
            actor,
            "memory.restore_version",
            "memory",
            memory_id,
            &format!("from_revision={}", version.0),
        )?;
        let updated = self.fetch_raw_memory(&tx, memory_id, false)?;
        let detail = self.detail_conn(&tx, &updated)?;
        tx.commit()?;
        Ok(detail)
    }

    // ---------- local processing ----------

    pub fn process_memory(&self, memory_id: &str, actor: &str) -> Result<ProcessResult> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let tx = conn.unchecked_transaction()?;
        let result = self.process_memory_conn(&tx, memory_id, actor)?;
        self.audit_conn(&tx, actor, "memory.process", "memory", memory_id, "")?;
        tx.commit()?;
        Ok(result)
    }

    pub(crate) fn process_memory_conn(
        &self,
        conn: &Connection,
        memory_id: &str,
        _actor: &str,
    ) -> Result<ProcessResult> {
        let raw = self.fetch_raw_memory(conn, memory_id, false)?;
        self.invalidate_search_doc(memory_id);
        let title = self.dec(&raw.title_enc)?;
        let content = self.dec(&raw.content_enc)?;
        let old_summary = self.dec(&raw.summary_enc)?;
        let summary = if old_summary.trim().is_empty() {
            processing::extract_summary(&content, 260)
        } else {
            old_summary.clone()
        };
        let existing_tags = self.load_tags(conn, memory_id)?;
        let tags = processing::extract_tags(&content, &existing_tags);
        let entities = processing::extract_entities(&content);
        if summary != old_summary {
            conn.execute(
                "UPDATE memories SET summary_enc=?1 WHERE id=?2",
                params![self.enc(&summary)?, memory_id],
            )?;
        }
        let normalized_tags = self.set_memory_tags(conn, memory_id, &tags)?;
        self.set_memory_entities(conn, memory_id, &entities)?;
        let source_ref = self.dec(&raw.source_ref_enc)?;
        self.rebuild_tokens(
            conn,
            memory_id,
            &title,
            &content,
            &summary,
            &source_ref,
            &normalized_tags,
        )?;

        // Exact duplicate detection via keyed content hash.
        let mut duplicate_ids = Vec::new();
        {
            let mut stmt = conn.prepare("SELECT id FROM memories WHERE content_hash=?1 AND id<>?2 AND deleted_at IS NULL LIMIT 10")?;
            let rows = stmt.query_map(params![raw.content_hash, memory_id], |r| {
                r.get::<_, String>(0)
            })?;
            for r in rows {
                let other = r?;
                self.ensure_relationship_conn(
                    conn,
                    memory_id,
                    &other,
                    "duplicate_of",
                    1.0,
                    true,
                    "detection",
                    "Identical content hash",
                )?;
                duplicate_ids.push(other);
            }
        }

        // Explicit decisions become reviewable decision memories, keeping source links.
        let mut created_decision_ids = Vec::new();
        for decision in processing::extract_decisions(&content) {
            let dhash = self.crypto.content_hash(&decision.title, &decision.content);
            let exists: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM memories WHERE content_hash=?1 AND deleted_at IS NULL)", [&dhash], |r| r.get(0))?;
            if exists {
                continue;
            }
            let did = crate::crypto::new_id();
            let now = now_ms();
            let dsummary = processing::extract_summary(&decision.content, 260);
            let dentities = processing::extract_entities(&decision.content);
            let dsource = format!("secretvault://memories/{memory_id}");
            self.insert_memory_record_conn(
                conn,
                &did,
                "decision",
                "decision",
                &decision.title,
                &decision.content,
                &dsummary,
                "derived",
                &dsource,
                "",
                raw.project_id.as_deref(),
                "needs_review",
                &raw.sensitivity,
                false,
                false,
                0.8,
                0.9,
                &normalized_tags,
                &dentities,
                now,
                now,
                1,
            )?;
            self.ensure_relationship_conn(
                conn,
                &did,
                memory_id,
                "derived_from",
                1.0,
                true,
                "extraction",
                "Explicit decision marker detected in source",
            )?;
            self.audit_conn(
                conn,
                "system",
                "memory.derive_decision",
                "memory",
                &did,
                &format!("source={memory_id}"),
            )?;
            created_decision_ids.push(did);
        }

        // Lightweight similarity/contradiction suggestions over recent memories.
        let mut inferred_relationship_ids = Vec::new();
        let my_entities: HashSet<String> = entities.iter().map(|e| e.to_lowercase()).collect();
        let my_vec = tokenize::vectorize(&format!(
            "{title} {summary} {}",
            content.chars().take(6000).collect::<String>()
        ));
        let my_neg = processing::has_negation(&content);
        let mut others: Vec<RawMemory> = {
            let mut stmt = conn.prepare(&format!("{SELECT} WHERE m.deleted_at IS NULL AND m.id<>?1 ORDER BY m.updated_at DESC LIMIT 60", SELECT = crate::vault::MEMORY_SELECT))?;
            let rows = stmt.query_map([memory_id], RawMemory::from_row)?;
            let mut v = Vec::new();
            for r in rows {
                v.push(r?);
            }
            v
        };
        let mut candidates: Vec<(f32, RawMemory, bool)> = Vec::new();
        for other in others.drain(..) {
            if other.locked {
                continue;
            }
            let odoc = self.doc_features(conn, &other)?;
            let cos = tokenize::cosine(&my_vec, &odoc.vector);
            if cos >= 0.55 {
                candidates.push((
                    cos,
                    other,
                    my_neg != processing::has_negation(&odoc.content),
                ));
            }
        }
        candidates.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        let mut related = 0usize;
        let mut contradicted = 0usize;
        for (cos, other, neg_diff) in candidates {
            if related < 3 {
                if let Some(rid) = self.ensure_relationship_conn(
                    conn,
                    memory_id,
                    &other.id,
                    "related_to",
                    cos as f64,
                    false,
                    "inference",
                    &processing::evidence_line(&self.dec(&other.title_enc)?),
                )? {
                    inferred_relationship_ids.push(rid);
                    related += 1;
                }
            }
            let shared = {
                let oe = self.load_entities(conn, &other.id)?;
                oe.iter()
                    .filter(|e| my_entities.contains(&e.to_lowercase()))
                    .count()
            };
            if neg_diff && contradicted < 2 && (cos >= 0.5 || shared >= 1) {
                if let Some(rid) = self.ensure_relationship_conn(
                    conn,
                    memory_id,
                    &other.id,
                    "possibly_contradicts",
                    (cos as f64).max(0.5),
                    false,
                    "inference",
                    &processing::evidence_line(&self.dec(&other.title_enc)?),
                )? {
                    inferred_relationship_ids.push(rid);
                    contradicted += 1;
                }
            }
        }
        Ok(ProcessResult {
            memory_id: memory_id.to_string(),
            summary,
            entities,
            tags: normalized_tags,
            duplicate_ids,
            created_decision_ids,
            inferred_relationship_ids,
        })
    }

    pub fn merge_memories(
        &self,
        primary_id: &str,
        duplicate_id: &str,
        actor: &str,
    ) -> Result<MemoryDetail> {
        if primary_id == duplicate_id {
            return Err(SvError::invalid("cannot merge a memory into itself"));
        }
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let primary = self.fetch_raw_memory(&conn, primary_id, false)?;
        let duplicate = self.fetch_raw_memory(&conn, duplicate_id, false)?;
        if (primary.locked || duplicate.locked) && actor.starts_with("mcp:") {
            return Err(SvError::locked(
                "locked memories cannot be merged by AI clients",
            ));
        }
        let pcontent = self.dec(&primary.content_enc)?;
        let dtitle = self.dec(&duplicate.title_enc)?;
        let dcontent = self.dec(&duplicate.content_enc)?;
        let mut merged = pcontent.clone();
        if !dcontent.trim().is_empty() && !merged.contains(dcontent.trim()) {
            merged.push_str("\n\n---\nMerged from: ");
            merged.push_str(&dtitle);
            merged.push('\n');
            merged.push_str(&dcontent);
        }
        let mut tags = self.load_tags(&conn, primary_id)?;
        let dtags = self.load_tags(&conn, duplicate_id)?;
        for t in dtags {
            if !tags.contains(&t) {
                tags.push(t);
            }
        }
        let patch = MemoryPatch {
            content: Some(merged),
            tags: Some(tags),
            change_reason: Some(format!("merge:{duplicate_id}")),
            ..Default::default()
        };
        let detail = self.update_memory_conn(&conn, primary_id, &patch, actor)?;
        conn.execute(
            "UPDATE attachments SET memory_id=?1 WHERE memory_id=?2",
            params![primary_id, duplicate_id],
        )?;
        let now = now_ms();
        conn.execute("UPDATE memories SET deleted_at=?1,status='archived',updated_at=?1,revision=revision+1 WHERE id=?2", params![now, duplicate_id])?;
        self.ensure_relationship_conn(
            &conn,
            duplicate_id,
            primary_id,
            "merged_into",
            1.0,
            true,
            "user",
            "",
        )?;
        self.audit_conn(
            &conn,
            actor,
            "memory.merge",
            "memory",
            primary_id,
            &format!("merged={duplicate_id}"),
        )?;
        Ok(detail)
    }

    fn _unused_contains() -> bool {
        contains_ci("", "")
    }
}
