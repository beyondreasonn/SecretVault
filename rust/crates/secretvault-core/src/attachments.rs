//! Attachments, storage statistics, encrypted backup/export and account wipe.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::crypto::{decrypt_backup_with_passphrase, encrypt_backup_with_passphrase, sha256_hex};
use crate::error::{Result, SvError};
use crate::models::*;
use crate::now_ms;
use crate::processing;
use crate::tokenize;
use crate::vault::{
    normalize_folder, restrict_dir, restrict_file, validate_color, validate_enum, Vault,
    MAX_ATTACHMENT_BYTES, MAX_CONTENT_CHARS, MAX_SOURCE_REF_CHARS, MAX_SUMMARY_CHARS,
    MAX_TITLE_CHARS, MEMORY_STATUSES,
};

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

impl Vault {
    pub(crate) fn attachments_for_memory_conn(
        &self,
        conn: &Connection,
        memory_id: &str,
    ) -> Result<Vec<Attachment>> {
        let mut stmt = conn.prepare(
            "SELECT id,memory_id,filename_enc,mime,size,sha256,created_at FROM attachments WHERE memory_id=?1 ORDER BY created_at",
        )?;
        let rows = stmt.query_map([memory_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, i64>(6)?,
            ))
        })?;
        let mut out = Vec::new();
        for r in rows {
            let (id, mid, filename_enc, mime, size, sha256, created_at) = r?;
            out.push(Attachment {
                id,
                memory_id: mid,
                filename: self.dec(&filename_enc)?,
                mime,
                size,
                sha256,
                created_at,
                local_path: None,
            });
        }
        Ok(out)
    }

    pub(crate) fn clean_mime(mime: &str) -> String {
        // Drop parameters such as "; charset=utf-8" and keep only a strict type/subtype token.
        let m = mime.split(';').next().unwrap_or("").trim().to_lowercase();
        if m.len() > 100
            || m.is_empty()
            || !m.contains('/')
            || !m
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '.' | '+'))
        {
            "application/octet-stream".into()
        } else {
            m
        }
    }

    pub(crate) fn clean_filename(filename: &str) -> String {
        let base = filename.rsplit(['/', '\\']).next().unwrap_or(filename);
        let clean = tokenize::sanitize_text(base.trim(), 200);
        let clean: String = clean.chars().filter(|c| *c != '/' && *c != '\\').collect();
        if clean.is_empty() {
            "attachment".into()
        } else {
            clean
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn add_attachment_bytes_conn(
        &self,
        conn: &Connection,
        memory_id: &str,
        filename: &str,
        mime: &str,
        bytes: &[u8],
        actor: &str,
    ) -> Result<Attachment> {
        let now = now_ms();
        let id = crate::crypto::new_id();
        let mut written = Vec::new();
        self.add_attachment_bytes_with_id_conn(
            conn,
            &id,
            memory_id,
            filename,
            mime,
            bytes,
            now,
            actor,
            &mut written,
        )
    }

    /// Insert an attachment with a preserved ID and creation timestamp. Used by
    /// project package import so graph/attachment identity survives transfer.
    /// `written` collects created storage file names so a failed transaction can
    /// remove orphaned encrypted blobs.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn add_attachment_bytes_with_id_conn(
        &self,
        conn: &Connection,
        id: &str,
        memory_id: &str,
        filename: &str,
        mime: &str,
        bytes: &[u8],
        created_at: i64,
        actor: &str,
        written: &mut Vec<String>,
    ) -> Result<Attachment> {
        let _ = self.fetch_raw_memory(conn, memory_id, false)?;
        if bytes.len() > MAX_ATTACHMENT_BYTES {
            return Err(SvError::invalid("attachment exceeds the 25 MB local limit"));
        }
        let filename = Self::clean_filename(filename);
        let mime = Self::clean_mime(mime);
        let sha256 = sha256_hex(bytes);
        let storage_name = format!("{}.sv", crate::crypto::new_id());
        let encrypted = self.crypto.encrypt_bytes(bytes)?;
        let dest = self.attachments_dir.join(&storage_name);
        write_private_file(&dest, &encrypted)?;
        written.push(storage_name.clone());
        if let Err(err) = conn.execute(
            "INSERT INTO attachments(id,memory_id,filename_enc,mime,size,sha256,storage_name,extracted,created_at) VALUES(?1,?2,?3,?4,?5,?6,?7,0,?8)",
            params![id, memory_id, self.enc(&filename)?, mime, bytes.len() as i64, sha256, storage_name, created_at],
        ) {
            let _ = fs::remove_file(&dest);
            written.pop();
            return Err(err.into());
        }
        self.audit_conn(
            conn,
            actor,
            "attachment.add",
            "memory",
            memory_id,
            &format!("bytes={}", bytes.len()),
        )?;
        Ok(Attachment {
            id: id.to_string(),
            memory_id: memory_id.to_string(),
            filename,
            mime,
            size: bytes.len() as i64,
            sha256,
            created_at,
            local_path: None,
        })
    }

    pub fn add_attachment(
        &self,
        memory_id: &str,
        source_path: &Path,
        filename: &str,
        mime: &str,
        actor: &str,
    ) -> Result<Attachment> {
        let meta = fs::metadata(source_path)?;
        if meta.len() as usize > MAX_ATTACHMENT_BYTES {
            return Err(SvError::invalid("attachment exceeds the 25 MB local limit"));
        }
        let bytes = fs::read(source_path)?;
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        self.add_attachment_bytes_conn(&conn, memory_id, filename, mime, &bytes, actor)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn capture_file(
        &self,
        source_path: &Path,
        filename: &str,
        mime: &str,
        title: Option<&str>,
        description: &str,
        project: Option<&str>,
        tags: &[String],
        kind: Option<&str>,
        actor: &str,
    ) -> Result<MemoryDetail> {
        let meta = fs::metadata(source_path)?;
        if meta.len() as usize > MAX_ATTACHMENT_BYTES {
            return Err(SvError::invalid("file exceeds the 25 MB local limit"));
        }
        let bytes = fs::read(source_path)?;
        let filename = Self::clean_filename(filename);
        let mime = Self::clean_mime(mime);
        let ext = filename.rsplit('.').next().unwrap_or("").to_lowercase();
        let kind = match kind {
            Some(k) => {
                validate_enum("kind", k, MEMORY_KINDS)?;
                k.to_string()
            }
            None => {
                if mime.starts_with("image/") {
                    "image"
                } else if mime.starts_with("audio/") {
                    "audio"
                } else if mime == "application/pdf" || ext == "pdf" {
                    "pdf"
                } else {
                    "document"
                }
            }
            .to_string(),
        };
        let extractable = mime.starts_with("text/")
            || matches!(
                ext.as_str(),
                "txt"
                    | "md"
                    | "markdown"
                    | "csv"
                    | "json"
                    | "xml"
                    | "html"
                    | "htm"
                    | "log"
                    | "rs"
                    | "kt"
                    | "py"
                    | "js"
                    | "ts"
            );
        let extracted = if extractable {
            tokenize::extract_text_from_plain_file(&bytes)
        } else {
            None
        };
        let desc = tokenize::sanitize_text(description.trim(), MAX_CONTENT_CHARS);
        let content = match extracted {
            Some(text) if !text.trim().is_empty() => {
                if desc.is_empty() {
                    text
                } else {
                    format!("{desc}\n\n{text}")
                }
            }
            _ => {
                if desc.is_empty() {
                    format!("Imported file: {filename} ({mime}, {} bytes). No extracted text was available locally.", bytes.len())
                } else {
                    desc
                }
            }
        };
        let input = CaptureInput {
            title: title.unwrap_or(&filename).to_string(),
            content,
            kind,
            layer: "raw".into(),
            source_type: "import".into(),
            source_ref: filename.clone(),
            project: project.map(str::to_string),
            tags: tags.to_vec(),
            ..Default::default()
        };
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let id = self.capture_memory_conn(&conn, &input, actor)?;
        self.add_attachment_bytes_conn(&conn, &id, &filename, &mime, &bytes, actor)?;
        let raw = self.fetch_raw_memory(&conn, &id, false)?;
        self.detail_conn(&conn, &raw)
    }

    pub fn export_attachment(&self, attachment_id: &str, dest_path: &Path) -> Result<Attachment> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let row = conn
            .query_row(
                "SELECT id,memory_id,filename_enc,mime,size,sha256,storage_name,created_at FROM attachments WHERE id=?1",
                [attachment_id],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, i64>(4)?, r.get::<_, String>(5)?, r.get::<_, String>(6)?, r.get::<_, i64>(7)?)),
            )
            .map_err(|_| SvError::not_found("attachment"))?;
        drop(conn);
        if row.6.contains('/') || row.6.contains('\\') || row.6.contains("..") {
            return Err(SvError::storage("invalid attachment storage name"));
        }
        let encrypted = fs::read(self.attachments_dir.join(&row.6))
            .map_err(|_| SvError::storage("attachment data is missing"))?;
        let plaintext = self.crypto.decrypt_bytes(&encrypted)?;
        if let Some(parent) = dest_path.parent() {
            fs::create_dir_all(parent)?;
        }
        write_private_file(dest_path, &plaintext)?;
        Ok(Attachment {
            id: row.0,
            memory_id: row.1,
            filename: self.dec(&row.2)?,
            mime: row.3,
            size: row.4,
            sha256: row.5,
            created_at: row.7,
            local_path: Some(dest_path.display().to_string()),
        })
    }

    pub fn storage_stats(&self) -> Result<StorageStats> {
        let (
            by_kind,
            by_layer,
            attachment_count,
            memory_count,
            project_count,
            deleted_memory_count,
            db_bytes,
        ) = {
            let conn = self
                .conn
                .lock()
                .map_err(|_| SvError::storage("database lock poisoned"))?;
            let mut by_kind = Vec::new();
            {
                let mut stmt = conn.prepare("SELECT kind,COUNT(*) FROM memories WHERE deleted_at IS NULL GROUP BY kind ORDER BY COUNT(*) DESC")?;
                let rows = stmt.query_map([], |r| {
                    Ok(CountItem {
                        name: r.get(0)?,
                        count: r.get(1)?,
                    })
                })?;
                for r in rows {
                    by_kind.push(r?);
                }
            }
            let mut by_layer = Vec::new();
            {
                let mut stmt = conn.prepare("SELECT layer,COUNT(*) FROM memories WHERE deleted_at IS NULL GROUP BY layer ORDER BY COUNT(*) DESC")?;
                let rows = stmt.query_map([], |r| {
                    Ok(CountItem {
                        name: r.get(0)?,
                        count: r.get(1)?,
                    })
                })?;
                for r in rows {
                    by_layer.push(r?);
                }
            }
            let attachment_count: i64 =
                conn.query_row("SELECT COUNT(*) FROM attachments", [], |r| r.get(0))?;
            let memory_count: i64 = conn.query_row(
                "SELECT COUNT(*) FROM memories WHERE deleted_at IS NULL",
                [],
                |r| r.get(0),
            )?;
            let project_count: i64 =
                conn.query_row("SELECT COUNT(*) FROM projects", [], |r| r.get(0))?;
            let deleted_memory_count: i64 = conn.query_row(
                "SELECT COUNT(*) FROM memories WHERE deleted_at IS NOT NULL",
                [],
                |r| r.get(0),
            )?;
            let mut db_bytes = file_size(&self.db_path);
            for suffix in ["-wal", "-shm"] {
                let mut p = self.db_path.clone().into_os_string();
                p.push(suffix);
                db_bytes += file_size(Path::new(&p));
            }
            (
                by_kind,
                by_layer,
                attachment_count,
                memory_count,
                project_count,
                deleted_memory_count,
                db_bytes,
            )
        };
        let mut attachments_bytes = 0i64;
        if let Ok(entries) = fs::read_dir(&self.attachments_dir) {
            for entry in entries.flatten() {
                if let Ok(meta) = entry.metadata() {
                    if meta.is_file() {
                        attachments_bytes += meta.len() as i64;
                    }
                }
            }
        }
        Ok(StorageStats {
            db_bytes,
            attachments_bytes,
            total_bytes: db_bytes + attachments_bytes,
            attachment_count,
            memory_count,
            project_count,
            deleted_memory_count,
            by_kind,
            by_layer,
        })
    }

    fn safe_attachment_path(&self, storage_name: &str) -> Result<PathBuf> {
        if storage_name.is_empty()
            || storage_name.contains('/')
            || storage_name.contains('\\')
            || storage_name.contains("..")
        {
            return Err(SvError::storage("invalid attachment storage name"));
        }
        Ok(self.attachments_dir.join(storage_name))
    }

    /// Lists stored attachments (metadata only, filenames decrypted in Rust) so
    /// Storage management can show and remove individual stored files.
    pub fn list_attachments(&self, limit: Option<i64>) -> Result<Vec<StoredAttachmentInfo>> {
        let limit = limit.unwrap_or(100).clamp(1, 500);
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let mut stmt = conn.prepare(
            "SELECT id,memory_id,filename_enc,mime,size,created_at FROM attachments \
             ORDER BY size DESC, created_at DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map([limit], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (id, memory_id, filename_enc, mime, size, created_at) = row?;
            out.push(StoredAttachmentInfo {
                id,
                memory_id,
                filename: self.dec(&filename_enc)?,
                mime,
                size,
                created_at,
            });
        }
        Ok(out)
    }

    /// Permanently removes one stored attachment record and its encrypted file.
    pub fn delete_attachment(
        &self,
        attachment_id: &str,
        actor: &str,
    ) -> Result<AttachmentDeleteSummary> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let (storage_name, size): (String, i64) = conn
            .query_row(
                "SELECT storage_name,size FROM attachments WHERE id=?1",
                [attachment_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(|_| SvError::not_found("attachment"))?;
        let path = self.safe_attachment_path(&storage_name)?;
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch("PRAGMA secure_delete=ON;")?;
        tx.execute("DELETE FROM attachments WHERE id=?1", [attachment_id])?;
        self.audit_conn(
            &tx,
            actor,
            "attachment.delete",
            "attachment",
            attachment_id,
            &format!("bytes={size}"),
        )?;
        tx.commit()?;
        // Remove the encrypted blob after the metadata transaction commits so a
        // database failure never leaves an orphaned file reference.
        match fs::remove_file(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                return Err(SvError::storage(format!(
                    "attachment removed from vault but encrypted file could not be deleted: {e}"
                )))
            }
            Err(e) => {
                return Err(SvError::storage(format!(
                    "attachment removed from vault but encrypted file cleanup failed: {e}"
                )))
            }
        }
        Ok(AttachmentDeleteSummary {
            deleted: true,
            id: attachment_id.to_string(),
            freed_bytes: size,
        })
    }

    /// Lists soft-deleted memories so they can be restored or permanently purged.
    pub fn list_deleted_memories(&self, limit: Option<i64>) -> Result<Vec<DeletedMemoryInfo>> {
        let limit = limit.unwrap_or(100).clamp(1, 500);
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let mut stmt = conn.prepare(
            "SELECT m.id,m.title_enc,m.kind,m.layer,m.deleted_at,COUNT(a.id),COALESCE(SUM(a.size),0) \
             FROM memories m LEFT JOIN attachments a ON a.memory_id=m.id \
             WHERE m.deleted_at IS NOT NULL \
             GROUP BY m.id ORDER BY m.deleted_at DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map([limit], |r| {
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
        let mut out = Vec::new();
        for row in rows {
            let (id, title_enc, kind, layer, deleted_at, attachment_count, attachment_bytes) = row?;
            out.push(DeletedMemoryInfo {
                id,
                title: self.dec(&title_enc)?,
                kind,
                layer,
                deleted_at,
                attachment_count,
                attachment_bytes,
            });
        }
        Ok(out)
    }

    fn purge_memory_locked(
        &self,
        conn: &Connection,
        id: &str,
        actor: &str,
    ) -> Result<PurgeSummary> {
        let deleted_at: Option<Option<i64>> = conn
            .query_row("SELECT deleted_at FROM memories WHERE id=?1", [id], |r| {
                r.get(0)
            })
            .optional()?;
        match deleted_at {
            None => return Err(SvError::not_found("memory")),
            Some(None) => {
                return Err(SvError::invalid(
                    "move the memory to trash before deleting it permanently",
                ))
            }
            Some(Some(_)) => {}
        }
        let files: Vec<(String, i64)> = {
            let mut stmt =
                conn.prepare("SELECT storage_name,size FROM attachments WHERE memory_id=?1")?;
            let rows =
                stmt.query_map([id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
            let mut v = Vec::new();
            for row in rows {
                v.push(row?);
            }
            v
        };
        // Validate every path before touching the database or filesystem.
        let mut paths = Vec::new();
        for (storage_name, _) in &files {
            paths.push(self.safe_attachment_path(storage_name)?);
        }
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch("PRAGMA secure_delete=ON;")?;
        tx.execute("DELETE FROM memories WHERE id=?1", [id])?;
        self.audit_conn(
            &tx,
            actor,
            "memory.purge",
            "memory",
            id,
            &format!(
                "attachments={};bytes={}",
                files.len(),
                files.iter().map(|f| f.1).sum::<i64>()
            ),
        )?;
        tx.commit()?;
        let mut freed_bytes = 0i64;
        for ((_, size), path) in files.iter().zip(paths.iter()) {
            match fs::remove_file(path) {
                Ok(()) => freed_bytes += *size,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => {
                    return Err(SvError::storage(format!(
                        "memory purged but attachment file cleanup failed: {e}"
                    )))
                }
            }
        }
        Ok(PurgeSummary {
            deleted_memories: 1,
            deleted_attachments: files.len(),
            freed_bytes,
        })
    }

    /// Permanently deletes one memory, its versions/links and all attachment
    /// files. Callers must present an explicit destructive confirmation first.
    pub fn purge_memory(&self, id: &str, actor: &str) -> Result<PurgeSummary> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        self.purge_memory_locked(&conn, id, actor)
    }

    /// Permanently removes every soft-deleted memory and its encrypted files.
    pub fn purge_deleted_memories(&self, actor: &str) -> Result<PurgeSummary> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let ids: Vec<String> = {
            let mut stmt = conn.prepare("SELECT id FROM memories WHERE deleted_at IS NOT NULL")?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            let mut v = Vec::new();
            for row in rows {
                v.push(row?);
            }
            v
        };
        let mut total = PurgeSummary {
            deleted_memories: 0,
            deleted_attachments: 0,
            freed_bytes: 0,
        };
        for id in ids {
            let one = self.purge_memory_locked(&conn, &id, actor)?;
            total.deleted_memories += one.deleted_memories;
            total.deleted_attachments += one.deleted_attachments;
            total.freed_bytes += one.freed_bytes;
        }
        if total.deleted_memories > 0 {
            let _ = conn.execute_batch("VACUUM;");
        }
        Ok(total)
    }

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
                let mut stmt = conn.prepare("SELECT id,name_enc,description_enc,color,created_at,updated_at,archived FROM projects ORDER BY created_at")?;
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
                    let mut attachments = Vec::new();
                    {
                        let mut astmt = conn.prepare("SELECT id,filename_enc,mime,size,sha256,created_at FROM attachments WHERE memory_id=?1")?;
                        let arows = astmt.query_map([&id], |ar| {
                            Ok((
                                ar.get::<_, String>(0)?,
                                ar.get::<_, String>(1)?,
                                ar.get::<_, String>(2)?,
                                ar.get::<_, i64>(3)?,
                                ar.get::<_, String>(4)?,
                                ar.get::<_, i64>(5)?,
                            ))
                        })?;
                        for ar in arows {
                            let (aid, fn_enc, mime, size, sha, ca2) = ar?;
                            attachments.push(ExportAttachment {
                                id: aid,
                                filename: self.dec(&fn_enc)?,
                                mime,
                                size,
                                sha256: sha,
                                created_at: ca2,
                                data_base64: None,
                            });
                        }
                    }
                    if include_attachments {
                        for att in &mut attachments {
                            // Export directly from encrypted storage without leaving plaintext temp files.
                            let storage: Option<String> = conn
                                .query_row(
                                    "SELECT storage_name FROM attachments WHERE id=?1",
                                    [&att.id],
                                    |r| r.get(0),
                                )
                                .ok();
                            if let Some(name) = storage {
                                if let Ok(enc) = fs::read(self.attachments_dir.join(name)) {
                                    if let Ok(bytes) = self.crypto.decrypt_bytes(&enc) {
                                        att.data_base64 = Some(B64.encode(bytes));
                                    }
                                }
                            }
                        }
                    }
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
                let mut stmt = conn.prepare("SELECT from_id,to_id,relation,confidence,confirmed,origin,evidence_enc,created_at,project_id FROM relationships ORDER BY created_at")?;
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

    pub fn import_backup(&self, data: &str, passphrase: Option<&str>) -> Result<BackupSummary> {
        if data.len() > 120 * 1024 * 1024 {
            return Err(SvError::invalid("backup is too large"));
        }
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
        if bundle.projects.len() > 10_000
            || bundle.memories.len() > 50_000
            || bundle.relationships.len() > 100_000
        {
            return Err(SvError::invalid("backup contains too many records"));
        }
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let mut imported = 0usize;
        let mut skipped = 0usize;
        let mut conflicts = 0usize;

        // Projects: preserve IDs, skip existing IDs. IDs must be safe and bounded.
        for p in &bundle.projects {
            if p.id.trim().is_empty()
                || p.id.len() > 64
                || !p
                    .id
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
            {
                skipped += 1;
                continue;
            }
            let name = tokenize::sanitize_text(p.name.trim(), 120);
            if name.is_empty() {
                skipped += 1;
                continue;
            }
            let created_at = p.created_at.clamp(0, 4_102_444_800_000);
            let updated_at = p.updated_at.clamp(created_at, 4_102_444_800_000);
            let exists: bool = conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM projects WHERE id=?1)",
                [&p.id],
                |r| r.get(0),
            )?;
            if exists {
                continue;
            }
            let color = validate_color(&p.color).unwrap_or_else(|_| "#8B5CF6".into());
            let desc = tokenize::sanitize_text(&p.description, 2000);
            conn.execute(
                "INSERT INTO projects(id,name_enc,description_enc,color,created_at,updated_at,archived,revision) VALUES(?1,?2,?3,?4,?5,?6,?7,1)",
                params![p.id, self.enc(&name)?, self.enc(&desc)?, color, created_at, updated_at, p.archived as i64],
            )?;
        }
        let mut valid_memories: std::collections::HashSet<String> = {
            let mut stmt = conn.prepare("SELECT id FROM memories")?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            let mut set = std::collections::HashSet::new();
            for r in rows {
                set.insert(r?);
            }
            set
        };
        let valid_projects: std::collections::HashSet<String> = {
            let mut stmt = conn.prepare("SELECT id FROM projects")?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            let mut set = std::collections::HashSet::new();
            for r in rows {
                set.insert(r?);
            }
            set
        };
        for m in &bundle.memories {
            if m.id.trim().is_empty()
                || m.id.len() > 64
                || !m
                    .id
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
            {
                skipped += 1;
                continue;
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
            let title = tokenize::sanitize_text(m.title.trim(), MAX_TITLE_CHARS);
            if title.is_empty() {
                skipped += 1;
                continue;
            }
            let content = tokenize::sanitize_text(&m.content, MAX_CONTENT_CHARS);
            let summary_source = if m.summary.trim().is_empty() {
                processing::extract_summary(&content, 260)
            } else {
                m.summary.clone()
            };
            let summary = tokenize::sanitize_text(&summary_source, MAX_SUMMARY_CHARS);
            let source_ref = tokenize::sanitize_text(&m.source_ref, MAX_SOURCE_REF_CHARS);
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
                    |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? != 0, r.get(3)?, r.get(4)?, r.get(5)?)),
                )
                .ok();
            if let Some((local_updated, local_rev, local_locked, old_t, old_c, old_s)) = existing {
                if m.updated_at > local_updated && !local_locked {
                    let reason = "backup_import";
                    self.insert_version_conn(
                        &conn,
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
                    conn.execute(
                        "UPDATE memories SET kind=?1,layer=?2,title_enc=?3,content_enc=?4,summary_enc=?5,source_type=?6,source_ref_enc=?7,folder_enc=?8,project_id=?9,status=?10,sensitivity=?11,locked=?12,pinned=?13,importance=?14,confidence=?15,deleted_at=NULL,updated_at=?16,revision=?17,content_hash=?18 WHERE id=?19",
                        params![kind, layer, self.enc(&title)?, self.enc(&content)?, self.enc(&summary)?, tokenize::sanitize_text(&m.source_type, 40), self.enc(&source_ref)?, self.enc(&folder)?, project_id, status, sensitivity, m.locked as i64, m.pinned as i64, importance, confidence, m.updated_at, new_rev, hash, m.id],
                    )?;
                    let normalized = self.set_memory_tags(&conn, &m.id, &tags)?;
                    self.set_memory_entities(&conn, &m.id, &entities)?;
                    self.rebuild_tokens(
                        &conn,
                        &m.id,
                        &title,
                        &content,
                        &summary,
                        &source_ref,
                        &normalized,
                    )?;
                    imported += 1;
                } else {
                    skipped += 1;
                    if local_locked && m.updated_at > local_updated {
                        conflicts += 1;
                    }
                }
            } else {
                let rev = m.revision.max(1);
                let st = if m.source_type.trim().is_empty() {
                    "import".to_string()
                } else {
                    tokenize::sanitize_text(&m.source_type, 40)
                };
                self.insert_memory_record_conn(
                    &conn,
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
                    m.created_at,
                    m.updated_at,
                    rev,
                )?;
                valid_memories.insert(m.id.clone());
                imported += 1;
            }
            for att in &m.attachments {
                if let Some(b64) = &att.data_base64 {
                    if let Ok(bytes) = B64.decode(b64) {
                        if bytes.len() <= MAX_ATTACHMENT_BYTES {
                            let sha = sha256_hex(&bytes);
                            let dup: bool = conn.query_row(
                                "SELECT EXISTS(SELECT 1 FROM attachments WHERE memory_id=?1 AND sha256=?2)",
                                params![m.id, sha], |r| r.get(0),
                            )?;
                            if !dup
                                && self
                                    .add_attachment_bytes_conn(
                                        &conn,
                                        &m.id,
                                        &att.filename,
                                        &att.mime,
                                        &bytes,
                                        "import",
                                    )
                                    .is_err()
                            {
                                skipped += 1;
                            }
                        }
                    }
                }
            }
        }
        for r in &bundle.relationships {
            if !valid_memories.contains(&r.from_id) || !valid_memories.contains(&r.to_id) {
                continue;
            }
            if r.from_id == r.to_id {
                continue;
            }
            let relation: String = r
                .relation
                .trim()
                .to_lowercase()
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
                .take(40)
                .collect();
            if relation.len() < 2 {
                skipped += 1;
                continue;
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
            // Restore the relationship's project scope only when both endpoint
            // memories still belong to the same project. Legacy cross-project
            // links are skipped rather than reintroducing boundary leaks.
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
                skipped += 1;
                continue;
            }
            let id = crate::crypto::new_id();
            conn.execute(
                "INSERT OR IGNORE INTO relationships(id,from_id,to_id,relation,confidence,confirmed,origin,evidence_enc,created_at,project_id) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
                params![id, r.from_id, r.to_id, relation, confidence, r.confirmed as i64, origin, self.enc(&tokenize::sanitize_text(&r.evidence, 500))?, r.created_at, from_project],
            )?;
        }
        self.audit_conn(
            &conn,
            "import",
            "backup.import",
            "vault",
            "",
            &format!("imported={imported};skipped={skipped};conflicts={conflicts}"),
        )?;
        Ok(BackupSummary {
            memories: bundle.memories.len(),
            projects: bundle.projects.len(),
            relationships: bundle.relationships.len(),
            imported,
            skipped,
            conflicts,
        })
    }

    pub fn delete_all_data(&self) -> Result<DeleteSummary> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let deleted_memories: usize =
            conn.query_row("SELECT COUNT(*) FROM memories", [], |r| r.get::<_, i64>(0))? as usize;
        let deleted_projects: usize =
            conn.query_row("SELECT COUNT(*) FROM projects", [], |r| r.get::<_, i64>(0))? as usize;
        let deleted_attachments: usize =
            conn.query_row("SELECT COUNT(*) FROM attachments", [], |r| {
                r.get::<_, i64>(0)
            })? as usize;
        conn.execute_batch(
            "PRAGMA secure_delete=ON;
             DELETE FROM memory_tags; DELETE FROM memory_entities; DELETE FROM memory_tokens;
             DELETE FROM memory_versions; DELETE FROM attachments; DELETE FROM relationships;
             DELETE FROM graph_preferences;
             DELETE FROM memories; DELETE FROM tags; DELETE FROM entities; DELETE FROM projects;
             DELETE FROM mcp_clients; DELETE FROM audit_log; DELETE FROM rate_limits;",
        )?;
        // Clear operational meta except schema identity.
        conn.execute(
            "DELETE FROM meta WHERE key NOT IN ('schema_version','created_at')",
            [],
        )?;
        let _ = conn.execute_batch("VACUUM;");
        let _ = self.audit_conn(
            &conn,
            "user",
            "account.wipe",
            "vault",
            "",
            "all_local_data_deleted",
        );
        drop(conn);
        if let Ok(entries) = fs::read_dir(&self.attachments_dir) {
            for entry in entries.flatten() {
                if entry.path().is_file() {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
        restrict_dir(&self.attachments_dir);
        Ok(DeleteSummary {
            deleted_memories,
            deleted_projects,
            deleted_attachments,
            wiped: true,
        })
    }
}

fn file_size(path: &Path) -> i64 {
    fs::metadata(path).map(|m| m.len() as i64).unwrap_or(0)
}

fn write_private_file(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut opts = fs::OpenOptions::new();
    opts.create(true).truncate(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.open(path)?;
    f.write_all(bytes)?;
    f.sync_all().ok();
    restrict_file(path);
    Ok(())
}

#[allow(dead_code)]
fn _unused(p: PathBuf) -> PathBuf {
    p
}
