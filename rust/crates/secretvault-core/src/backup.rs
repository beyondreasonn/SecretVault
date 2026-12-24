//! Portable backups: legacy JSON-string compatibility plus unlimited streaming
//! file backups.
//!
//! The streaming file format (`SVK2`, optionally wrapped in `SVB2` encrypted
//! chunked stream) is sequential and length-prefixed so attachments and memory
//! records never need to be buffered in memory. Encryption uses Argon2id key
//! derivation followed by the same authenticated `SVC1` chunk framing as
//! encrypted attachments.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Cursor, Read, Write};
use std::path::{Path, PathBuf};

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use rusqlite::{params, Connection, OptionalExtension};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::crypto::{
    decrypt_backup_with_passphrase, derive_backup_key, encrypt_backup_with_passphrase,
    new_backup_kdf_header, ChunkCipher,
};
use crate::error::{Result, SvError};
use crate::models::*;
use crate::now_ms;
use crate::processing;
use crate::progress::{check_cancel, OperationGuard};
use crate::tokenize;
use crate::vault::{normalize_folder, restrict_file, validate_color, Vault, MEMORY_STATUSES};

const PAYLOAD_MAGIC: &[u8; 4] = b"SVK2";
const ENVELOPE_MAGIC: &[u8; 4] = b"SVB2";
const STREAM_BACKUP_FORMAT: &str = "secretvault-stream-backup-v1";
const ENVELOPE_FORMAT: &str = "secretvault-backup-stream-v1";

const FRAME_HEADER: u8 = 1;
const FRAME_PROJECT: u8 = 2;
const FRAME_MEMORY: u8 = 3;
const FRAME_RELATIONSHIP: u8 = 4;
const FRAME_ATTACHMENT_META: u8 = 5;
const FRAME_ATTACHMENT_DATA: u8 = 6;
const FRAME_END: u8 = 7;

const MAX_ENVELOPE_HEADER_BYTES: u64 = 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct ExportProject {
    id: String,
    name: String,
    description: String,
    color: String,
    created_at: i64,
    updated_at: i64,
    archived: bool,
}

#[derive(Serialize, Deserialize)]
struct ExportAttachment {
    id: String,
    filename: String,
    mime: String,
    size: i64,
    sha256: String,
    created_at: i64,
    #[serde(default)]
    data_base64: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct ExportMemory {
    id: String,
    kind: String,
    layer: String,
    title: String,
    content: String,
    summary: String,
    source_type: String,
    source_ref: String,
    #[serde(default)]
    folder: String,
    project_id: Option<String>,
    status: String,
    sensitivity: String,
    locked: bool,
    pinned: bool,
    importance: f64,
    confidence: f64,
    created_at: i64,
    updated_at: i64,
    revision: i64,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    entities: Vec<String>,
    #[serde(default)]
    attachments: Vec<ExportAttachment>,
}

#[derive(Serialize, Deserialize)]
struct ExportRelationship {
    from_id: String,
    to_id: String,
    relation: String,
    confidence: f64,
    confirmed: bool,
    origin: String,
    #[serde(default)]
    evidence: String,
    created_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    project_id: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct ExportBundle {
    format: String,
    exported_at: i64,
    #[serde(default)]
    includes_attachments: bool,
    #[serde(default)]
    projects: Vec<ExportProject>,
    #[serde(default)]
    memories: Vec<ExportMemory>,
    #[serde(default)]
    relationships: Vec<ExportRelationship>,
}

#[derive(Serialize, Deserialize)]
struct BackupEnvelopeV2 {
    format: String,
    kdf: String,
    kdf_params: Value,
    salt: String,
}

#[derive(Serialize, Deserialize)]
struct BackupPayloadHeader {
    format: String,
    version: i64,
    exported_at: i64,
    includes_attachments: bool,
    projects: usize,
    memories: usize,
    relationships: usize,
    attachments: usize,
    attachment_bytes: u64,
}

#[derive(Serialize, Deserialize)]
struct BackupPayloadEnd {
    format: String,
    exported_at: i64,
    projects: usize,
    memories: usize,
    relationships: usize,
    attachments: usize,
    attachment_bytes: u64,
}

#[derive(Serialize, Deserialize)]
struct StreamAttachmentMeta {
    id: String,
    memory_id: String,
    filename: String,
    mime: String,
    size: i64,
    sha256: String,
    created_at: i64,
}

#[derive(Clone, Copy)]
struct ExportCounts {
    projects: usize,
    memories: usize,
    relationships: usize,
    attachments: usize,
    attachment_bytes: u64,
}

#[derive(Default)]
struct ImportStats {
    imported: usize,
    skipped: usize,
    conflicts: usize,
    attachments_imported: usize,
    attachments_skipped: usize,
}

enum MemoryImportOutcome {
    Imported,
    Skipped { conflict: bool },
}

fn unbounded(text: &str) -> String {
    tokenize::sanitize_text(text, usize::MAX)
}

fn safe_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
}

fn write_frame<W: Write>(w: &mut W, kind: u8, len: u64) -> Result<()> {
    w.write_all(&[kind]).map_err(SvError::io)?;
    w.write_all(&len.to_le_bytes()).map_err(SvError::io)?;
    Ok(())
}

fn write_json_frame<W: Write, T: Serialize>(w: &mut W, kind: u8, value: &T) -> Result<()> {
    let bytes = serde_json::to_vec(value)?;
    write_frame(w, kind, bytes.len() as u64)?;
    w.write_all(&bytes).map_err(SvError::io)?;
    Ok(())
}

fn read_frame_header<R: Read>(r: &mut R) -> Result<Option<(u8, u64)>> {
    let mut kind = [0u8; 1];
    loop {
        match r.read(&mut kind).map_err(crate::crypto::map_stream_io)? {
            0 => return Ok(None),
            1 => break,
            _ => continue,
        }
    }
    let mut len = [0u8; 8];
    r.read_exact(&mut len).map_err(|e| {
        if e.kind() == std::io::ErrorKind::UnexpectedEof {
            SvError::invalid("backup is truncated inside a frame header")
        } else {
            crate::crypto::map_stream_io(e)
        }
    })?;
    if !(FRAME_HEADER..=FRAME_END).contains(&kind[0]) {
        return Err(SvError::invalid("backup contains an unknown frame type"));
    }
    Ok(Some((kind[0], u64::from_le_bytes(len))))
}

fn read_json_frame<R: Read, T: DeserializeOwned>(r: &mut R, len: u64) -> Result<T> {
    let mut take = r.take(len);
    let value: T = serde_json::from_reader(&mut take)
        .map_err(|e| SvError::invalid(format!("malformed backup record: {e}")))?;
    let mut leftover = Vec::new();
    take.read_to_end(&mut leftover).map_err(SvError::io)?;
    if leftover.iter().any(|b| !b.is_ascii_whitespace()) {
        return Err(SvError::invalid("backup record has trailing data"));
    }
    Ok(value)
}

fn check_cancel_op(op: Option<&OperationGuard>) -> Result<()> {
    if let Some(op) = op {
        check_cancel(Some(op), None)?;
    }
    Ok(())
}

fn set_op_progress(
    op: Option<&OperationGuard>,
    records_done: u64,
    total_records: u64,
    bytes_done: u64,
    total_bytes: u64,
) {
    if let Some(op) = op {
        op.set_progress(records_done, total_records);
        op.set_bytes(bytes_done, Some(total_bytes));
    }
}

impl Vault {
    fn backup_counts_conn(&self, conn: &Connection) -> Result<ExportCounts> {
        let projects: i64 = conn.query_row("SELECT COUNT(*) FROM projects", [], |r| r.get(0))?;
        let memories: i64 = conn.query_row(
            "SELECT COUNT(*) FROM memories WHERE deleted_at IS NULL",
            [],
            |r| r.get(0),
        )?;
        let relationships: i64 =
            conn.query_row("SELECT COUNT(*) FROM relationships", [], |r| r.get(0))?;
        let (attachments, attachment_bytes): (i64, i64) = conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(a.size),0) FROM attachments a \
             JOIN memories m ON m.id=a.memory_id WHERE m.deleted_at IS NULL",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok(ExportCounts {
            projects: projects.max(0) as usize,
            memories: memories.max(0) as usize,
            relationships: relationships.max(0) as usize,
            attachments: attachments.max(0) as usize,
            attachment_bytes: attachment_bytes.max(0) as u64,
        })
    }

    fn load_export_attachments_conn(
        &self,
        conn: &Connection,
        memory_id: &str,
        include_data: bool,
    ) -> Result<Vec<(ExportAttachment, Option<String>)>> {
        let mut out = Vec::new();
        let mut stmt = conn.prepare(
            "SELECT id,filename_enc,mime,size,sha256,storage_name,created_at \
             FROM attachments WHERE memory_id=?1 ORDER BY created_at, id",
        )?;
        let rows = stmt.query_map([memory_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, i64>(6)?,
            ))
        })?;
        for row in rows {
            let (id, filename_enc, mime, size, sha256, storage_name, created_at) = row?;
            let mut data_base64 = None;
            if include_data {
                let path = self.safe_attachment_path(&storage_name)?;
                let mut plaintext = Vec::new();
                if self
                    .crypto
                    .decrypt_file_to_writer(&path, &mut plaintext, |_| Ok(()))
                    .is_ok()
                {
                    data_base64 = Some(B64.encode(plaintext));
                }
            }
            out.push((
                ExportAttachment {
                    id,
                    filename: self.dec(&filename_enc)?,
                    mime,
                    size,
                    sha256,
                    created_at,
                    data_base64,
                },
                Some(storage_name),
            ));
        }
        Ok(out)
    }

    /// Legacy in-memory JSON backup string API (CLI/tests/old clients).
    /// The Android app uses `export_backup_file` for streaming backups.
    pub fn export_backup(
        &self,
        passphrase: Option<&str>,
        include_attachments: bool,
    ) -> Result<String> {
        let bundle = {
            let conn = self
                .conn
                .lock()
                .map_err(|_| SvError::storage("database lock poisoned"))?;
            let mut projects = Vec::new();
            {
                let mut stmt = conn.prepare(
                    "SELECT id,name_enc,description_enc,color,created_at,updated_at,archived \
                     FROM projects ORDER BY created_at",
                )?;
                let rows = stmt.query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, i64>(4)?,
                        r.get::<_, i64>(5)?,
                        r.get::<_, i64>(6)?,
                    ))
                })?;
                for r in rows {
                    let (id, n, d, color, ca, ua, ar) = r?;
                    projects.push(ExportProject {
                        id,
                        name: self.dec(&n)?,
                        description: self.dec(&d)?,
                        color,
                        created_at: ca,
                        updated_at: ua,
                        archived: ar != 0,
                    });
                }
            }
            let mut memories = Vec::new();
            {
                let mut stmt = conn.prepare(
                    "SELECT id,kind,layer,title_enc,content_enc,summary_enc,source_type,source_ref_enc,folder_enc,project_id,status,sensitivity,locked,pinned,importance,confidence,created_at,updated_at,revision FROM memories WHERE deleted_at IS NULL ORDER BY created_at",
                )?;
                let rows = stmt.query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, String>(6)?,
                        r.get::<_, String>(7)?,
                        r.get::<_, String>(8)?,
                        r.get::<_, Option<String>>(9)?,
                        r.get::<_, String>(10)?,
                        r.get::<_, String>(11)?,
                        r.get::<_, i64>(12)?,
                        r.get::<_, i64>(13)?,
                        r.get::<_, f64>(14)?,
                        r.get::<_, f64>(15)?,
                        r.get::<_, i64>(16)?,
                        r.get::<_, i64>(17)?,
                        r.get::<_, i64>(18)?,
                    ))
                })?;
                let raw_rows: Vec<_> = rows.collect::<std::result::Result<Vec<_>, _>>()?;
                for r in raw_rows {
                    let (
                        id,
                        kind,
                        layer,
                        t,
                        c,
                        s,
                        st,
                        sr,
                        folder_enc,
                        pid,
                        status,
                        sens,
                        locked,
                        pinned,
                        imp,
                        conf,
                        ca,
                        ua,
                        rev,
                    ) = r;
                    let tags = self.load_tags(&conn, &id)?;
                    let entities = self.load_entities(&conn, &id)?;
                    let attachments = self
                        .load_export_attachments_conn(&conn, &id, include_attachments)?
                        .into_iter()
                        .map(|(att, _)| att)
                        .collect();
                    memories.push(ExportMemory {
                        id,
                        kind,
                        layer,
                        title: self.dec(&t)?,
                        content: self.dec(&c)?,
                        summary: self.dec(&s)?,
                        source_type: st,
                        source_ref: self.dec(&sr)?,
                        folder: self.dec(&folder_enc)?,
                        project_id: pid,
                        status,
                        sensitivity: sens,
                        locked: locked != 0,
                        pinned: pinned != 0,
                        importance: imp,
                        confidence: conf,
                        created_at: ca,
                        updated_at: ua,
                        revision: rev,
                        tags,
                        entities,
                        attachments,
                    });
                }
            }
            let mut relationships = Vec::new();
            {
                let mut stmt = conn.prepare(
                    "SELECT from_id,to_id,relation,confidence,confirmed,origin,evidence_enc,created_at,project_id FROM relationships ORDER BY created_at",
                )?;
                let rows = stmt.query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, f64>(3)?,
                        r.get::<_, i64>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, String>(6)?,
                        r.get::<_, i64>(7)?,
                        r.get::<_, Option<String>>(8)?,
                    ))
                })?;
                for r in rows {
                    let (
                        from_id,
                        to_id,
                        relation,
                        confidence,
                        confirmed,
                        origin,
                        ev,
                        ca,
                        project_id,
                    ) = r?;
                    relationships.push(ExportRelationship {
                        from_id,
                        to_id,
                        relation,
                        confidence,
                        confirmed: confirmed != 0,
                        origin,
                        evidence: self.dec(&ev)?,
                        created_at: ca,
                        project_id,
                    });
                }
            }
            ExportBundle {
                format: "secretvault-export-v1".into(),
                exported_at: now_ms(),
                includes_attachments: include_attachments,
                projects,
                memories,
                relationships,
            }
        };
        let json = serde_json::to_string(&bundle)?;
        match passphrase {
            Some(p) if !p.is_empty() => encrypt_backup_with_passphrase(json.as_bytes(), p),
            _ => Ok(json),
        }
    }

    fn import_project_record_conn(&self, conn: &Connection, p: &ExportProject) -> Result<bool> {
        if !safe_id(&p.id) {
            return Ok(false);
        }
        let name = unbounded(p.name.trim());
        if name.is_empty() {
            return Ok(false);
        }
        let created_at = p.created_at.clamp(0, 4_102_444_800_000);
        let updated_at = p.updated_at.clamp(created_at, 4_102_444_800_000);
        let exists: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM projects WHERE id=?1)",
            [&p.id],
            |r| r.get(0),
        )?;
        if exists {
            return Ok(true);
        }
        let color = validate_color(&p.color).unwrap_or_else(|_| "#8B5CF6".into());
        let desc = unbounded(&p.description);
        conn.execute(
            "INSERT INTO projects(id,name_enc,description_enc,color,created_at,updated_at,archived,revision) VALUES(?1,?2,?3,?4,?5,?6,?7,1)",
            params![p.id, self.enc(&name)?, self.enc(&desc)?, color, created_at, updated_at, p.archived as i64],
        )?;
        Ok(true)
    }

    fn import_memory_record_conn(
        &self,
        conn: &Connection,
        m: &ExportMemory,
        valid_projects: &HashSet<String>,
        valid_memories: &mut HashSet<String>,
    ) -> Result<(MemoryImportOutcome, usize)> {
        if !safe_id(&m.id) {
            return Ok((MemoryImportOutcome::Skipped { conflict: false }, 0));
        }
        let kind = if MEMORY_KINDS.contains(&m.kind.as_str()) {
            m.kind.clone()
        } else {
            "note".into()
        };
        let layer = if MEMORY_LAYERS.contains(&m.layer.as_str()) {
            m.layer.clone()
        } else {
            "raw".into()
        };
        let sensitivity = if SENSITIVITIES.contains(&m.sensitivity.as_str()) {
            m.sensitivity.clone()
        } else {
            "normal".into()
        };
        let status = if MEMORY_STATUSES.contains(&m.status.as_str()) {
            m.status.clone()
        } else {
            "active".into()
        };
        let title = unbounded(m.title.trim());
        if title.is_empty() {
            return Ok((MemoryImportOutcome::Skipped { conflict: false }, 0));
        }
        let content = unbounded(&m.content);
        let summary_source = if m.summary.trim().is_empty() {
            processing::extract_summary(&content, 260)
        } else {
            m.summary.clone()
        };
        let summary = unbounded(&summary_source);
        let source_ref = unbounded(&m.source_ref);
        let folder = normalize_folder(&m.folder).unwrap_or_default();
        let project_id = m
            .project_id
            .clone()
            .filter(|pid| valid_projects.contains(pid));
        let importance = if m.importance.is_finite() {
            m.importance.clamp(0.0, 1.0)
        } else {
            0.5
        };
        let confidence = if m.confidence.is_finite() {
            m.confidence.clamp(0.0, 1.0)
        } else {
            1.0
        };
        let tags = processing::extract_tags(&content, &m.tags);
        let entities = processing::extract_entities(&content);
        let existing: Option<(i64, i64, bool, String, String, String)> = conn
            .query_row(
                "SELECT updated_at,revision,locked,title_enc,content_enc,summary_enc FROM memories WHERE id=?1",
                [&m.id],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get::<_, i64>(2)? != 0,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                    ))
                },
            )
            .optional()?;
        if let Some((local_updated, local_rev, local_locked, old_t, old_c, old_s)) = existing {
            if m.updated_at > local_updated && !local_locked {
                let reason = "backup_import";
                self.insert_version_conn(
                    conn,
                    &m.id,
                    local_rev,
                    &old_t,
                    &old_c,
                    &old_s,
                    "import",
                    reason,
                    now_ms(),
                )?;
                let new_rev = local_rev.max(m.revision) + 1;
                let hash = self.crypto.content_hash(&title, &content);
                let source_type = if m.source_type.trim().is_empty() {
                    "import".to_string()
                } else {
                    unbounded(&m.source_type)
                };
                conn.execute(
                    "UPDATE memories SET kind=?1,layer=?2,title_enc=?3,content_enc=?4,summary_enc=?5,source_type=?6,source_ref_enc=?7,folder_enc=?8,project_id=?9,status=?10,sensitivity=?11,locked=?12,pinned=?13,importance=?14,confidence=?15,deleted_at=NULL,updated_at=?16,revision=?17,content_hash=?18 WHERE id=?19",
                    params![kind, layer, self.enc(&title)?, self.enc(&content)?, self.enc(&summary)?, source_type, self.enc(&source_ref)?, self.enc(&folder)?, project_id, status, sensitivity, m.locked as i64, m.pinned as i64, importance, confidence, m.updated_at, new_rev, hash, m.id],
                )?;
                let normalized = self.set_memory_tags(conn, &m.id, &tags)?;
                self.set_memory_entities(conn, &m.id, &entities)?;
                self.rebuild_tokens(
                    conn,
                    &m.id,
                    &title,
                    &content,
                    &summary,
                    &source_ref,
                    &normalized,
                )?;
                valid_memories.insert(m.id.clone());
                Ok((MemoryImportOutcome::Imported, 1))
            } else {
                valid_memories.insert(m.id.clone());
                Ok((
                    MemoryImportOutcome::Skipped {
                        conflict: local_locked && m.updated_at > local_updated,
                    },
                    0,
                ))
            }
        } else {
            let rev = m.revision.max(1);
            let st = if m.source_type.trim().is_empty() {
                "import".to_string()
            } else {
                unbounded(&m.source_type)
            };
            let created_at = m.created_at.clamp(0, 4_102_444_800_000);
            let updated_at = m.updated_at.clamp(created_at, 4_102_444_800_000);
            self.insert_memory_record_conn(
                conn,
                &m.id,
                &kind,
                &layer,
                &title,
                &content,
                &summary,
                &st,
                &source_ref,
                &folder,
                project_id.as_deref(),
                &status,
                &sensitivity,
                m.locked,
                m.pinned,
                importance,
                confidence,
                &tags,
                &entities,
                created_at,
                updated_at,
                rev,
            )?;
            valid_memories.insert(m.id.clone());
            Ok((MemoryImportOutcome::Imported, 1))
        }
    }

    fn import_relationship_record_conn(
        &self,
        conn: &Connection,
        r: &ExportRelationship,
        valid_memories: &HashSet<String>,
    ) -> Result<bool> {
        if !valid_memories.contains(&r.from_id) || !valid_memories.contains(&r.to_id) {
            return Ok(false);
        }
        if r.from_id == r.to_id {
            return Ok(false);
        }
        let relation: String = r
            .relation
            .trim()
            .to_lowercase()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        if relation.len() < 2 {
            return Ok(false);
        }
        let origin = match r.origin.as_str() {
            "user" | "ai" | "inference" | "extraction" | "import" => r.origin.clone(),
            _ => "import".to_string(),
        };
        let confidence = if r.confidence.is_finite() {
            r.confidence.clamp(0.0, 1.0)
        } else {
            0.5
        };
        let from_project: Option<String> = conn
            .query_row(
                "SELECT project_id FROM memories WHERE id=?1",
                [&r.from_id],
                |row| row.get(0),
            )
            .optional()?;
        let to_project: Option<String> = conn
            .query_row(
                "SELECT project_id FROM memories WHERE id=?1",
                [&r.to_id],
                |row| row.get(0),
            )
            .optional()?;
        if from_project != to_project {
            return Ok(false);
        }
        let id = crate::crypto::new_id();
        let evidence = unbounded(&r.evidence);
        let created_at = r.created_at.clamp(0, 4_102_444_800_000);
        conn.execute(
            "INSERT OR IGNORE INTO relationships(id,from_id,to_id,relation,confidence,confirmed,origin,evidence_enc,created_at,project_id) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![id, r.from_id, r.to_id, relation, confidence, r.confirmed as i64, origin, self.enc(&evidence)?, created_at, from_project],
        )?;
        Ok(true)
    }

    fn import_attachment_legacy_conn(
        &self,
        conn: &Connection,
        memory_id: &str,
        att: &ExportAttachment,
        written: &mut Vec<String>,
    ) -> Result<bool> {
        let Some(b64) = &att.data_base64 else {
            return Ok(false);
        };
        let bytes = B64
            .decode(b64)
            .map_err(|_| SvError::invalid("attachment base64 is malformed"))?;
        let sha = crate::crypto::sha256_hex(&bytes);
        let dup: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM attachments WHERE memory_id=?1 AND sha256=?2)",
            params![memory_id, sha],
            |r| r.get(0),
        )?;
        if dup {
            return Ok(false);
        }
        let id = crate::crypto::new_id();
        self.add_attachment_bytes_with_id_conn(
            conn,
            &id,
            memory_id,
            &att.filename,
            &att.mime,
            &bytes,
            att.created_at,
            "import",
            written,
        )?;
        Ok(true)
    }

    /// Legacy in-memory JSON backup import. Bounded by available memory but no
    /// arbitrary app-level record/size caps are applied.
    pub fn import_backup(&self, data: &str, passphrase: Option<&str>) -> Result<BackupSummary> {
        let probe: Value = serde_json::from_str(data)?;
        let format = probe.get("format").and_then(|v| v.as_str()).unwrap_or("");
        let plain = if format == "secretvault-backup-v1" {
            let p = passphrase.filter(|p| !p.is_empty()).ok_or_else(|| {
                SvError::invalid("this backup is encrypted; a passphrase is required")
            })?;
            let bytes = decrypt_backup_with_passphrase(data, p)?;
            String::from_utf8(bytes)
                .map_err(|_| SvError::invalid("decrypted backup is not valid UTF-8"))?
        } else if format == "secretvault-export-v1" {
            data.to_string()
        } else {
            return Err(SvError::invalid("unrecognized backup format"));
        };
        let bundle: ExportBundle = serde_json::from_str(&plain)?;
        if bundle.format != "secretvault-export-v1" {
            return Err(SvError::invalid("unrecognized backup format"));
        }
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let tx = conn.unchecked_transaction()?;
        let mut written = Vec::new();
        let mut stats = ImportStats::default();
        let result: Result<()> = (|| {
            for p in &bundle.projects {
                if !self.import_project_record_conn(&tx, p)? {
                    stats.skipped += 1;
                }
            }
            let valid_projects: HashSet<String> = {
                let mut stmt = tx.prepare("SELECT id FROM projects")?;
                let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
                let mut set = HashSet::new();
                for r in rows {
                    set.insert(r?);
                }
                set
            };
            let mut valid_memories: HashSet<String> = {
                let mut stmt = tx.prepare("SELECT id FROM memories")?;
                let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
                let mut set = HashSet::new();
                for r in rows {
                    set.insert(r?);
                }
                set
            };
            for m in &bundle.memories {
                let (outcome, imported) =
                    self.import_memory_record_conn(&tx, m, &valid_projects, &mut valid_memories)?;
                match outcome {
                    MemoryImportOutcome::Imported => stats.imported += imported,
                    MemoryImportOutcome::Skipped { conflict } => {
                        stats.skipped += 1;
                        if conflict {
                            stats.conflicts += 1;
                        }
                    }
                }
                for att in &m.attachments {
                    match self.import_attachment_legacy_conn(&tx, &m.id, att, &mut written) {
                        Ok(true) => stats.attachments_imported += 1,
                        Ok(false) => {}
                        Err(e) => {
                            stats.attachments_skipped += 1;
                            if e.code == "cancelled" {
                                return Err(e);
                            }
                        }
                    }
                }
            }
            for r in &bundle.relationships {
                self.import_relationship_record_conn(&tx, r, &valid_memories)?;
            }
            self.audit_conn(
                &tx,
                "import",
                "backup.import",
                "vault",
                "",
                &format!(
                    "imported={};skipped={};conflicts={}",
                    stats.imported, stats.skipped, stats.conflicts
                ),
            )?;
            Ok(())
        })();
        match result {
            Ok(()) => {
                tx.commit()?;
                Ok(BackupSummary {
                    memories: bundle.memories.len(),
                    projects: bundle.projects.len(),
                    relationships: bundle.relationships.len(),
                    imported: stats.imported,
                    skipped: stats.skipped,
                    conflicts: stats.conflicts,
                })
            }
            Err(e) => {
                drop(tx);
                for name in written {
                    let _ = fs::remove_file(self.attachments_dir.join(name));
                }
                Err(e)
            }
        }
    }

    fn count_remaining_attachment_bytes(&self, header: &BackupPayloadHeader) -> u64 {
        if header.includes_attachments {
            header.attachment_bytes
        } else {
            0
        }
    }

    /// Imports a backup file stream (`SVB2` encrypted or `SVK2` plain), or a
    /// legacy JSON backup file. Memory use is bounded per record/attachment
    /// chunk; attachments are streamed directly into encrypted storage and
    /// rolled back on any error, cancellation or checksum mismatch.
    pub fn import_backup_file(
        &self,
        source: &Path,
        passphrase: Option<&str>,
        op: Option<&OperationGuard>,
    ) -> Result<BackupSummary> {
        check_cancel_op(op)?;
        let file = File::open(source).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                SvError::invalid("selected backup file does not exist")
            } else {
                SvError::io(e)
            }
        })?;
        let total_file_bytes = file.metadata().map(|m| m.len()).unwrap_or(0);
        if let Some(op) = op {
            op.set_bytes(0, Some(total_file_bytes));
        }
        let mut reader = BufReader::with_capacity(256 * 1024, file);
        let mut prefix = [0u8; 4];
        reader
            .read_exact(&mut prefix)
            .map_err(|_| SvError::invalid("backup file is empty or truncated"))?;

        let result: Result<BackupSummary> = (|| {
            if &prefix == ENVELOPE_MAGIC {
                let phrase = passphrase.filter(|p| !p.is_empty()).ok_or_else(|| {
                    SvError::invalid("this backup is encrypted; a passphrase is required")
                })?;
                let mut len_buf = [0u8; 4];
                reader
                    .read_exact(&mut len_buf)
                    .map_err(|_| SvError::invalid("encrypted backup header is truncated"))?;
                let env_len = u32::from_le_bytes(len_buf) as u64;
                if env_len == 0 || env_len > MAX_ENVELOPE_HEADER_BYTES {
                    return Err(SvError::invalid("encrypted backup header is invalid"));
                }
                let mut env_bytes = vec![0u8; env_len as usize];
                reader
                    .read_exact(&mut env_bytes)
                    .map_err(|_| SvError::invalid("encrypted backup header is truncated"))?;
                let envelope: BackupEnvelopeV2 = serde_json::from_slice(&env_bytes)
                    .map_err(|_| SvError::invalid("encrypted backup header is malformed"))?;
                if envelope.format != ENVELOPE_FORMAT || envelope.kdf != "argon2id" {
                    return Err(SvError::invalid(
                        "unsupported encrypted backup format or key derivation",
                    ));
                }
                let salt = hex::decode(envelope.salt.trim())
                    .map_err(|_| SvError::invalid("encrypted backup salt is malformed"))?;
                if let Some(op) = op {
                    op.set_stage("deriving_key", "Deriving backup decryption key");
                }
                check_cancel_op(op)?;
                let key = derive_backup_key(phrase, &salt, &envelope.kdf_params)?;
                check_cancel_op(op)?;
                let cipher = ChunkCipher::new(key);
                let decrypt_reader = cipher.decrypt_reader(reader)?;
                self.import_stream_payload(decrypt_reader, op)
            } else if &prefix == PAYLOAD_MAGIC {
                let replay = Cursor::new(prefix.to_vec()).chain(reader);
                self.import_stream_payload(replay, op)
            } else if prefix[0] == b'{' || prefix.iter().any(|b| !b.is_ascii_whitespace()) {
                // Legacy JSON backup saved as a file. Read it back as a string
                // for compatibility with the original export format.
                let mut all = prefix.to_vec();
                reader.read_to_end(&mut all).map_err(SvError::io)?;
                let text = String::from_utf8(all)
                    .map_err(|_| SvError::invalid("backup file is not valid UTF-8 JSON"))?;
                self.import_backup(&text, passphrase)
            } else {
                Err(SvError::invalid("unrecognized backup file format"))
            }
        })();
        result
    }

    fn import_stream_payload<R: Read>(
        &self,
        mut r: R,
        op: Option<&OperationGuard>,
    ) -> Result<BackupSummary> {
        let mut magic = [0u8; 4];
        r.read_exact(&mut magic)
            .map_err(|_| SvError::invalid("backup stream is truncated"))?;
        if &magic != PAYLOAD_MAGIC {
            return Err(SvError::invalid("unrecognized streaming backup format"));
        }
        let (kind, len) = read_frame_header(&mut r)?
            .ok_or_else(|| SvError::invalid("backup stream is missing its header"))?;
        if kind != FRAME_HEADER {
            return Err(SvError::invalid("backup stream must start with a header"));
        }
        let header: BackupPayloadHeader = read_json_frame(&mut r, len)?;
        if header.format != STREAM_BACKUP_FORMAT || header.version != 1 {
            return Err(SvError::invalid("unsupported streaming backup version"));
        }
        let total_records = (header.projects as u64)
            .saturating_add(header.memories as u64)
            .saturating_add(header.relationships as u64)
            .saturating_add(if header.includes_attachments {
                header.attachments as u64
            } else {
                0
            });
        let total_bytes = self.count_remaining_attachment_bytes(&header);
        if let Some(op) = op {
            op.set_stage("restoring", "Reading backup records");
            op.set_progress(0, total_records);
            op.set_bytes(0, Some(total_bytes));
        }
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let tx = conn.unchecked_transaction()?;
        let mut written: Vec<String> = Vec::new();
        let mut stats = ImportStats::default();
        let mut records_done: u64 = 0;
        let mut bytes_done: u64 = 0;
        let mut valid_projects: HashSet<String> = {
            let mut stmt = tx.prepare("SELECT id FROM projects")?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            let mut set = HashSet::new();
            for r in rows {
                set.insert(r?);
            }
            set
        };
        let mut valid_memories: HashSet<String> = {
            let mut stmt = tx.prepare("SELECT id FROM memories")?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            let mut set = HashSet::new();
            for r in rows {
                set.insert(r?);
            }
            set
        };

        let result: Result<()> = (|| {
            let mut saw_end = false;
            loop {
                check_cancel_op(op)?;
                let Some((kind, len)) = read_frame_header(&mut r)? else {
                    return Err(SvError::invalid(
                        "backup stream ended before its end marker",
                    ));
                };
                if saw_end {
                    return Err(SvError::invalid(
                        "backup contains records after the end frame",
                    ));
                }
                match kind {
                    FRAME_HEADER => {
                        return Err(SvError::invalid(
                            "backup contains an unexpected second header",
                        ))
                    }
                    FRAME_PROJECT => {
                        let p: ExportProject = read_json_frame(&mut r, len)?;
                        if self.import_project_record_conn(&tx, &p)? {
                            valid_projects.insert(p.id);
                        } else {
                            stats.skipped += 1;
                        }
                        records_done += 1;
                    }
                    FRAME_MEMORY => {
                        let m: ExportMemory = read_json_frame(&mut r, len)?;
                        let (outcome, imported) = self.import_memory_record_conn(
                            &tx,
                            &m,
                            &valid_projects,
                            &mut valid_memories,
                        )?;
                        match outcome {
                            MemoryImportOutcome::Imported => stats.imported += imported,
                            MemoryImportOutcome::Skipped { conflict } => {
                                stats.skipped += 1;
                                if conflict {
                                    stats.conflicts += 1;
                                }
                            }
                        }
                        records_done += 1;
                    }
                    FRAME_ATTACHMENT_META => {
                        let meta: StreamAttachmentMeta = read_json_frame(&mut r, len)?;
                        let (data_kind, data_len) =
                            read_frame_header(&mut r)?.ok_or_else(|| {
                                SvError::invalid(
                                    "backup ended after attachment metadata without data",
                                )
                            })?;
                        if data_kind != FRAME_ATTACHMENT_DATA {
                            return Err(SvError::invalid(
                                "attachment metadata is not followed by attachment data",
                            ));
                        }
                        if meta.size < 0 || data_len != meta.size as u64 {
                            return Err(SvError::invalid(
                                "attachment data length does not match metadata",
                            ));
                        }
                        let memory_exists = valid_memories.contains(&meta.memory_id);
                        let duplicate: bool = if memory_exists {
                            tx.query_row(
                                "SELECT EXISTS(SELECT 1 FROM attachments WHERE memory_id=?1 AND sha256=?2)",
                                params![meta.memory_id, meta.sha256],
                                |row| row.get(0),
                            )?
                        } else {
                            false
                        };
                        let should_import = memory_exists && !duplicate;
                        if should_import {
                            // Preserve a safe attachment ID unless it already
                            // exists locally.
                            let id_exists: bool = safe_id(&meta.id)
                                && tx.query_row(
                                    "SELECT EXISTS(SELECT 1 FROM attachments WHERE id=?1)",
                                    [&meta.id],
                                    |row| row.get(0),
                                )?;
                            let att_id = if safe_id(&meta.id) && !id_exists {
                                meta.id.clone()
                            } else {
                                crate::crypto::new_id()
                            };
                            let limited = (&mut r).take(data_len);
                            let attachment = self.add_attachment_reader_with_id_conn(
                                &tx,
                                &att_id,
                                &meta.memory_id,
                                &meta.filename,
                                &meta.mime,
                                limited,
                                Some(data_len),
                                meta.created_at.clamp(0, 4_102_444_800_000),
                                "import",
                                &mut written,
                                op,
                            )?;
                            if attachment.size != meta.size
                                || !attachment.sha256.eq_ignore_ascii_case(&meta.sha256)
                            {
                                // Roll back the just-inserted row; the staged
                                // file is removed by the outer rollback cleanup.
                                return Err(SvError::invalid(format!(
                                    "attachment '{}' failed its size or SHA-256 check",
                                    meta.filename
                                )));
                            }
                            stats.attachments_imported += 1;
                        } else {
                            Self::drain_exact(&mut r, data_len, bytes_done, total_bytes, op)?;
                            stats.attachments_skipped += 1;
                        }
                        bytes_done = bytes_done.saturating_add(data_len);
                        records_done += 1;
                        if let Some(op) = op {
                            op.set_progress(records_done, total_records);
                            op.set_bytes(bytes_done, Some(total_bytes));
                        }
                    }
                    FRAME_ATTACHMENT_DATA => {
                        return Err(SvError::invalid(
                            "attachment data frame has no preceding metadata",
                        ))
                    }
                    FRAME_RELATIONSHIP => {
                        let rel: ExportRelationship = read_json_frame(&mut r, len)?;
                        let _ = self.import_relationship_record_conn(&tx, &rel, &valid_memories)?;
                        records_done += 1;
                    }
                    FRAME_END => {
                        let end: BackupPayloadEnd = read_json_frame(&mut r, len)?;
                        if end.format != STREAM_BACKUP_FORMAT
                            || end.projects != header.projects
                            || end.memories != header.memories
                            || end.relationships != header.relationships
                            || end.attachments
                                != if header.includes_attachments {
                                    header.attachments
                                } else {
                                    0
                                }
                            || end.attachment_bytes != total_bytes
                        {
                            return Err(SvError::invalid(
                                "backup end marker does not match its header",
                            ));
                        }
                        let mut trailing = [0u8; 1];
                        let n = r
                            .read(&mut trailing)
                            .map_err(crate::crypto::map_stream_io)?;
                        if n != 0 {
                            return Err(SvError::invalid(
                                "backup has trailing data after its end marker",
                            ));
                        }
                        saw_end = true;
                        break;
                    }
                    _ => unreachable!(),
                }
                if let Some(op) = op {
                    op.set_progress(records_done, total_records);
                    op.set_bytes(bytes_done, Some(total_bytes));
                }
            }
            if !saw_end {
                return Err(SvError::invalid(
                    "backup stream ended before its end marker",
                ));
            }
            self.audit_conn(
                &tx,
                "import",
                "backup.import",
                "vault",
                "",
                &format!(
                    "imported={};skipped={};conflicts={}",
                    stats.imported, stats.skipped, stats.conflicts
                ),
            )?;
            Ok(())
        })();
        match result {
            Ok(()) => {
                tx.commit()?;
                Ok(BackupSummary {
                    memories: header.memories,
                    projects: header.projects,
                    relationships: header.relationships,
                    imported: stats.imported,
                    skipped: stats.skipped,
                    conflicts: stats.conflicts,
                })
            }
            Err(e) => {
                drop(tx);
                for name in written {
                    let _ = fs::remove_file(self.attachments_dir.join(name));
                }
                Err(e)
            }
        }
    }

    fn drain_exact<R: Read>(
        r: &mut R,
        len: u64,
        base_bytes: u64,
        total_bytes: u64,
        op: Option<&OperationGuard>,
    ) -> Result<()> {
        let mut remaining = len;
        let mut buf = vec![0u8; 64 * 1024];
        let mut consumed: u64 = 0;
        while remaining > 0 {
            check_cancel_op(op)?;
            let want = remaining.min(buf.len() as u64) as usize;
            let n = r
                .read(&mut buf[..want])
                .map_err(crate::crypto::map_stream_io)?;
            if n == 0 {
                return Err(SvError::invalid(
                    "backup is truncated inside attachment data",
                ));
            }
            remaining -= n as u64;
            consumed += n as u64;
            if let Some(op) = op {
                let done = base_bytes.saturating_add(consumed);
                op.set_bytes(done, Some(total_bytes.max(done)));
            }
        }
        Ok(())
    }

    fn write_backup_payload<W: Write>(
        &self,
        w: &mut W,
        include_attachments: bool,
        op: Option<&OperationGuard>,
    ) -> Result<ExportCounts> {
        check_cancel_op(op)?;
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let counts = self.backup_counts_conn(&conn)?;
        let total_records = (counts.projects as u64)
            .saturating_add(counts.memories as u64)
            .saturating_add(counts.relationships as u64)
            .saturating_add(if include_attachments {
                counts.attachments as u64
            } else {
                0
            });
        let total_bytes = if include_attachments {
            counts.attachment_bytes
        } else {
            0
        };
        if let Some(op) = op {
            op.set_stage("exporting", "Streaming backup records");
            op.set_progress(0, total_records);
            op.set_bytes(0, Some(total_bytes));
        }
        let mut records_done: u64 = 0;
        let mut bytes_done: u64 = 0;

        w.write_all(PAYLOAD_MAGIC).map_err(SvError::io)?;
        let header = BackupPayloadHeader {
            format: STREAM_BACKUP_FORMAT.into(),
            version: 1,
            exported_at: now_ms(),
            includes_attachments: include_attachments,
            projects: counts.projects,
            memories: counts.memories,
            relationships: counts.relationships,
            attachments: if include_attachments {
                counts.attachments
            } else {
                0
            },
            attachment_bytes: total_bytes,
        };
        write_json_frame(w, FRAME_HEADER, &header)?;

        {
            let mut stmt = conn.prepare(
                "SELECT id,name_enc,description_enc,color,created_at,updated_at,archived \
                 FROM projects ORDER BY created_at, id",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, i64>(4)?,
                    r.get::<_, i64>(5)?,
                    r.get::<_, i64>(6)?,
                ))
            })?;
            for r in rows {
                check_cancel_op(op)?;
                let (id, n, d, color, ca, ua, ar) = r?;
                let project = ExportProject {
                    id,
                    name: self.dec(&n)?,
                    description: self.dec(&d)?,
                    color,
                    created_at: ca,
                    updated_at: ua,
                    archived: ar != 0,
                };
                write_json_frame(w, FRAME_PROJECT, &project)?;
                records_done += 1;
                set_op_progress(op, records_done, total_records, bytes_done, total_bytes);
            }
        }

        {
            let mut stmt = conn.prepare(
                "SELECT id,kind,layer,title_enc,content_enc,summary_enc,source_type,source_ref_enc,folder_enc,project_id,status,sensitivity,locked,pinned,importance,confidence,created_at,updated_at,revision FROM memories WHERE deleted_at IS NULL ORDER BY created_at, id",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, String>(7)?,
                    r.get::<_, String>(8)?,
                    r.get::<_, Option<String>>(9)?,
                    r.get::<_, String>(10)?,
                    r.get::<_, String>(11)?,
                    r.get::<_, i64>(12)?,
                    r.get::<_, i64>(13)?,
                    r.get::<_, f64>(14)?,
                    r.get::<_, f64>(15)?,
                    r.get::<_, i64>(16)?,
                    r.get::<_, i64>(17)?,
                    r.get::<_, i64>(18)?,
                ))
            })?;
            for r in rows {
                check_cancel_op(op)?;
                let (
                    id,
                    kind,
                    layer,
                    t,
                    c,
                    s,
                    st,
                    sr,
                    folder_enc,
                    pid,
                    status,
                    sens,
                    locked,
                    pinned,
                    imp,
                    conf,
                    ca,
                    ua,
                    rev,
                ) = r?;
                let tags = self.load_tags(&conn, &id)?;
                let entities = self.load_entities(&conn, &id)?;
                let memory = ExportMemory {
                    id: id.clone(),
                    kind,
                    layer,
                    title: self.dec(&t)?,
                    content: self.dec(&c)?,
                    summary: self.dec(&s)?,
                    source_type: st,
                    source_ref: self.dec(&sr)?,
                    folder: self.dec(&folder_enc)?,
                    project_id: pid,
                    status,
                    sensitivity: sens,
                    locked: locked != 0,
                    pinned: pinned != 0,
                    importance: imp,
                    confidence: conf,
                    created_at: ca,
                    updated_at: ua,
                    revision: rev,
                    tags,
                    entities,
                    attachments: Vec::new(),
                };
                write_json_frame(w, FRAME_MEMORY, &memory)?;
                records_done += 1;
                set_op_progress(op, records_done, total_records, bytes_done, total_bytes);

                if include_attachments {
                    let attachments = self.load_export_attachments_conn(&conn, &id, false)?;
                    for (att, storage_name) in attachments {
                        check_cancel_op(op)?;
                        let Some(storage_name) = storage_name else {
                            continue;
                        };
                        if att.size < 0 {
                            return Err(SvError::storage(
                                "attachment metadata contains a negative size",
                            ));
                        }
                        let meta = StreamAttachmentMeta {
                            id: att.id,
                            memory_id: id.clone(),
                            filename: att.filename,
                            mime: att.mime,
                            size: att.size,
                            sha256: att.sha256,
                            created_at: att.created_at,
                        };
                        write_json_frame(w, FRAME_ATTACHMENT_META, &meta)?;
                        write_frame(w, FRAME_ATTACHMENT_DATA, att.size as u64)?;
                        let path = self.safe_attachment_path(&storage_name)?;
                        let base = bytes_done;
                        let mut hw = HashingWriter {
                            inner: w,
                            hasher: Sha256::new(),
                            count: 0,
                        };
                        let written = self
                            .crypto
                            .decrypt_file_to_writer(&path, &mut hw, |done| {
                                if let Some(op) = op {
                                    check_cancel(Some(op), None)?;
                                    let total = base.saturating_add(done);
                                    op.set_bytes(total, Some(total_bytes.max(total)));
                                }
                                Ok(())
                            })
                            .map_err(|e| {
                                if e.code == "io_error" {
                                    SvError::storage(
                                        "attachment data is missing or unreadable during backup",
                                    )
                                } else {
                                    e
                                }
                            })?;
                        let actual_count = hw.count;
                        let actual_sha = hex::encode(hw.hasher.finalize());
                        if written != att.size as u64
                            || actual_count != att.size as u64
                            || !actual_sha.eq_ignore_ascii_case(&meta.sha256)
                        {
                            return Err(SvError::storage(format!(
                                "attachment '{}' failed its integrity check during backup",
                                meta.filename
                            )));
                        }
                        bytes_done = bytes_done.saturating_add(written);
                        records_done += 1;
                        set_op_progress(op, records_done, total_records, bytes_done, total_bytes);
                    }
                }
            }
        }

        {
            let mut stmt = conn.prepare(
                "SELECT from_id,to_id,relation,confidence,confirmed,origin,evidence_enc,created_at,project_id FROM relationships ORDER BY created_at, id",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, f64>(3)?,
                    r.get::<_, i64>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, i64>(7)?,
                    r.get::<_, Option<String>>(8)?,
                ))
            })?;
            for r in rows {
                check_cancel_op(op)?;
                let (from_id, to_id, relation, confidence, confirmed, origin, ev, ca, project_id) =
                    r?;
                let rel = ExportRelationship {
                    from_id,
                    to_id,
                    relation,
                    confidence,
                    confirmed: confirmed != 0,
                    origin,
                    evidence: self.dec(&ev)?,
                    created_at: ca,
                    project_id,
                };
                write_json_frame(w, FRAME_RELATIONSHIP, &rel)?;
                records_done += 1;
                set_op_progress(op, records_done, total_records, bytes_done, total_bytes);
            }
        }

        let end = BackupPayloadEnd {
            format: STREAM_BACKUP_FORMAT.into(),
            exported_at: now_ms(),
            projects: counts.projects,
            memories: counts.memories,
            relationships: counts.relationships,
            attachments: if include_attachments {
                counts.attachments
            } else {
                0
            },
            attachment_bytes: total_bytes,
        };
        write_json_frame(w, FRAME_END, &end)?;
        w.flush().map_err(SvError::io)?;
        if let Some(op) = op {
            op.set_stage("finalizing", "Finishing backup file");
            op.set_progress(records_done, total_records.max(records_done));
            op.set_bytes(bytes_done, Some(total_bytes.max(bytes_done)));
        }
        Ok(counts)
    }

    fn new_temp_destination(dest: &Path) -> Result<PathBuf> {
        let parent = dest.parent().filter(|p| !p.as_os_str().is_empty());
        let dir = parent.unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(dir)?;
        let name = dest
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("backup");
        Ok(dir.join(format!(".{name}.{}.tmp", crate::crypto::new_id())))
    }

    fn create_private_temp(path: &Path) -> Result<File> {
        let mut opts = fs::OpenOptions::new();
        opts.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        Ok(opts.open(path)?)
    }

    /// Exports a complete vault backup to a file using bounded memory. The
    /// destination is written via an atomic temp file and removed on error or
    /// cancellation.
    pub fn export_backup_file(
        &self,
        dest: &Path,
        overwrite: bool,
        passphrase: Option<&str>,
        include_attachments: bool,
        op: Option<&OperationGuard>,
    ) -> Result<BackupExportSummary> {
        if dest.as_os_str().is_empty() {
            return Err(SvError::invalid("destination path is required"));
        }
        if dest.exists() && !overwrite {
            return Err(SvError::conflict(
                "a file already exists at that destination; choose another name or approve overwrite",
            ));
        }
        check_cancel_op(op)?;
        let encrypted = passphrase.map(|p| !p.is_empty()).unwrap_or(false);
        let temp_path = Self::new_temp_destination(dest)?;
        let file = Self::create_private_temp(&temp_path)?;
        let write_result: Result<ExportCounts> = (|| {
            let mut buffered = BufWriter::with_capacity(256 * 1024, file);
            if encrypted {
                let phrase = passphrase.unwrap_or_default();
                if let Some(op) = op {
                    op.set_stage("deriving_key", "Deriving backup encryption key");
                }
                check_cancel_op(op)?;
                let (salt, kdf_params, key) = new_backup_kdf_header(phrase)?;
                check_cancel_op(op)?;
                let envelope = BackupEnvelopeV2 {
                    format: ENVELOPE_FORMAT.into(),
                    kdf: "argon2id".into(),
                    kdf_params,
                    salt: hex::encode(salt),
                };
                let env_bytes = serde_json::to_vec(&envelope)?;
                buffered.write_all(ENVELOPE_MAGIC).map_err(SvError::io)?;
                buffered
                    .write_all(&(env_bytes.len() as u32).to_le_bytes())
                    .map_err(SvError::io)?;
                buffered.write_all(&env_bytes).map_err(SvError::io)?;
                let cipher = ChunkCipher::new(key);
                let mut enc = cipher.encrypt_writer(buffered)?;
                let counts = self.write_backup_payload(&mut enc, include_attachments, op)?;
                check_cancel_op(op)?;
                let (mut buffered, _plain_bytes) = enc.finish()?;
                buffered.flush().map_err(SvError::io)?;
                let file = buffered
                    .into_inner()
                    .map_err(|e| SvError::io(e.into_error()))?;
                file.sync_all().ok();
                Ok(counts)
            } else {
                let counts = self.write_backup_payload(&mut buffered, include_attachments, op)?;
                check_cancel_op(op)?;
                buffered.flush().map_err(SvError::io)?;
                let file = buffered
                    .into_inner()
                    .map_err(|e| SvError::io(e.into_error()))?;
                file.sync_all().ok();
                Ok(counts)
            }
        })();
        let counts = match write_result {
            Ok(c) => c,
            Err(e) => {
                let _ = fs::remove_file(&temp_path);
                if let Some(op) = op {
                    op.fail(&e);
                }
                return Err(e);
            }
        };
        if dest.exists() && !overwrite {
            let _ = fs::remove_file(&temp_path);
            return Err(SvError::conflict(
                "a file already exists at that destination; choose another name or approve overwrite",
            ));
        }
        fs::rename(&temp_path, dest).map_err(|e| {
            let _ = fs::remove_file(&temp_path);
            SvError::io(e)
        })?;
        restrict_file(dest);
        let bytes = fs::metadata(dest).map(|m| m.len()).unwrap_or(0);
        Ok(BackupExportSummary {
            path: dest.display().to_string(),
            bytes,
            encrypted,
            projects: counts.projects,
            memories: counts.memories,
            relationships: counts.relationships,
            attachments: if include_attachments {
                counts.attachments
            } else {
                0
            },
            attachment_bytes: if include_attachments {
                counts.attachment_bytes
            } else {
                0
            },
        })
    }
}

struct HashingWriter<'a, W: Write> {
    inner: &'a mut W,
    hasher: Sha256,
    count: u64,
}

impl<W: Write> Write for HashingWriter<'_, W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.hasher.update(&buf[..n]);
        self.count += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}
