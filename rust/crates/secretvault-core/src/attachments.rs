//! Attachments, storage statistics, encrypted backup/export and account wipe.

use std::fs;
use std::io::{BufWriter, Cursor, Read, Write};
use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OptionalExtension};
use sha2::{Digest, Sha256};

use crate::error::{Result, SvError};
use crate::models::*;
use crate::now_ms;
use crate::progress::{check_cancel, OperationGuard};
use crate::tokenize;
use crate::vault::{restrict_dir, restrict_file, validate_enum, Vault};

/// Reads plaintext while computing its SHA-256 and byte length. Used to
/// integrity-check streamed attachment encryption without buffering the file.
struct HashingReader<R> {
    inner: R,
    hasher: Sha256,
    count: u64,
}

impl<R: Read> HashingReader<R> {
    fn new(inner: R) -> Self {
        Self {
            inner,
            hasher: Sha256::new(),
            count: 0,
        }
    }

    fn finish(self) -> (String, u64) {
        (hex::encode(self.hasher.finalize()), self.count)
    }
}

impl<R: Read> Read for HashingReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        if n > 0 {
            self.hasher.update(&buf[..n]);
            self.count += n as u64;
        }
        Ok(n)
    }
}

impl<W: Write> Write for HashingWriter<W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let n = self.inner.write(buf)?;
        if n > 0 {
            self.hasher.update(&buf[..n]);
            self.count += n as u64;
        }
        Ok(n)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

/// Plain-text preview extraction is streamed and bounded for memory safety.
/// The complete original file is always stored as a streamed encrypted
/// attachment regardless of size; this limit only bounds derived text placed
/// in the memory body for previewing and lexical indexing.
// Text previews are bounded for RAM safety; the full original is always
// stored encrypted in chunked form regardless of this preview bound.
const TEXT_PREVIEW_LIMIT_BYTES: u64 = 8 * 1024 * 1024;

struct HashingWriter<W> {
    inner: W,
    hasher: Sha256,
    count: u64,
}

impl<W: Write> HashingWriter<W> {
    fn new(inner: W) -> Self {
        Self {
            inner,
            hasher: Sha256::new(),
            count: 0,
        }
    }

    fn finish(self) -> (String, u64) {
        (hex::encode(self.hasher.finalize()), self.count)
    }
}

fn extract_text_preview(path: &Path) -> Option<(String, bool)> {
    let file = fs::File::open(path).ok()?;
    let mut limited = file.take(TEXT_PREVIEW_LIMIT_BYTES + 1);
    let mut bytes = Vec::new();
    limited.read_to_end(&mut bytes).ok()?;
    let truncated = bytes.len() as u64 > TEXT_PREVIEW_LIMIT_BYTES;
    if truncated {
        bytes.truncate(TEXT_PREVIEW_LIMIT_BYTES as usize);
    }
    let text = match std::str::from_utf8(&bytes) {
        Ok(t) => t,
        Err(e) if truncated && e.error_len().is_none() && e.valid_up_to() + 4 >= bytes.len() => {
            std::str::from_utf8(&bytes[..e.valid_up_to()]).ok()?
        }
        Err(_) => return None,
    };
    let control = text
        .chars()
        .filter(|c| c.is_control() && *c != '\n' && *c != '\r' && *c != '\t')
        .count();
    if control > text.len() / 50 {
        return None;
    }
    Some((tokenize::sanitize_text(text, usize::MAX), truncated))
}

struct StagedAttachment {
    storage_name: String,
    size: i64,
    sha256: String,
    path: PathBuf,
}

impl Drop for StagedAttachment {
    fn drop(&mut self) {
        if let Ok(mut active) = crate::vault::active_staged_files().lock() {
            active.remove(&self.path);
        }
    }
}

fn unbounded(text: &str) -> String {
    tokenize::sanitize_text(text, usize::MAX)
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
        let clean = tokenize::sanitize_text(base.trim(), usize::MAX);
        let clean: String = clean.chars().filter(|c| *c != '/' && *c != '\\').collect();
        if clean.is_empty() {
            "attachment".into()
        } else {
            clean
        }
    }

    /// Streams plaintext into a new `SVC1` encrypted attachment blob while
    /// hashing it. Memory use is bounded to one chunk for any file size.
    fn stage_attachment_reader<R: Read>(
        &self,
        mut reader: R,
        total_hint: Option<u64>,
        op: Option<&OperationGuard>,
    ) -> Result<StagedAttachment> {
        let storage_name = format!("{}.sv", crate::crypto::new_id());
        let dest = self.attachments_dir.join(&storage_name);
        if let Ok(mut active) = crate::vault::active_staged_files().lock() {
            active.insert(dest.clone());
        }
        if let Some(op) = op {
            op.set_stage("encrypting", "Encrypting file in chunks");
            if let Some(total) = total_hint {
                op.set_bytes(0, Some(total));
            }
        }
        let result = (|| -> Result<StagedAttachment> {
            fs::create_dir_all(&self.attachments_dir)?;
            let mut opts = fs::OpenOptions::new();
            opts.create_new(true).write(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.mode(0o600);
            }
            let file = opts.open(&dest)?;
            let mut hashing = HashingReader::new(&mut reader);
            let mut writer = BufWriter::with_capacity(256 * 1024, file);
            self.crypto
                .encrypt_stream(&mut hashing, &mut writer, |done| {
                    if let Some(op) = op {
                        check_cancel(Some(op), None)?;
                        op.set_bytes(done, total_hint);
                    }
                    Ok(())
                })?;
            writer.flush()?;
            writer.get_ref().sync_all().ok();
            drop(writer);
            let (sha256, size) = hashing.finish();
            let size_i64 = i64::try_from(size)
                .map_err(|_| SvError::storage("attachment is too large for this filesystem"))?;
            restrict_file(&dest);
            Ok(StagedAttachment {
                storage_name,
                size: size_i64,
                sha256,
                path: dest.clone(),
            })
        })();
        if result.is_err() {
            let _ = fs::remove_file(&dest);
            if let Ok(mut active) = crate::vault::active_staged_files().lock() {
                active.remove(&dest);
            }
        }
        result
    }

    #[allow(clippy::too_many_arguments)]
    fn insert_attachment_staged_conn(
        &self,
        conn: &Connection,
        id: &str,
        memory_id: &str,
        filename: &str,
        mime: &str,
        staged: StagedAttachment,
        created_at: i64,
        actor: &str,
    ) -> Result<Attachment> {
        let filename = Self::clean_filename(filename);
        let mime = Self::clean_mime(mime);
        let dest = self.attachments_dir.join(&staged.storage_name);
        if let Err(err) = conn.execute(
            "INSERT INTO attachments(id,memory_id,filename_enc,mime,size,sha256,storage_name,extracted,created_at) VALUES(?1,?2,?3,?4,?5,?6,?7,0,?8)",
            params![
                id,
                memory_id,
                self.enc(&filename)?,
                mime,
                staged.size,
                &staged.sha256,
                &staged.storage_name,
                created_at
            ],
        ) {
            let _ = fs::remove_file(&dest);
            return Err(err.into());
        }
        if let Err(err) = self.audit_conn(
            conn,
            actor,
            "attachment.add",
            "memory",
            memory_id,
            &format!("bytes={}", staged.size),
        ) {
            let _ = conn.execute("DELETE FROM attachments WHERE id=?1", [id]);
            let _ = fs::remove_file(&dest);
            return Err(err);
        }
        Ok(Attachment {
            id: id.to_string(),
            memory_id: memory_id.to_string(),
            filename,
            mime,
            size: staged.size,
            sha256: staged.sha256.clone(),
            created_at,
            local_path: None,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn add_attachment_reader_with_id_conn<R: Read>(
        &self,
        conn: &Connection,
        id: &str,
        memory_id: &str,
        filename: &str,
        mime: &str,
        reader: R,
        total_hint: Option<u64>,
        created_at: i64,
        actor: &str,
        written: &mut Vec<String>,
        op: Option<&OperationGuard>,
    ) -> Result<Attachment> {
        let _ = self.fetch_raw_memory(conn, memory_id, false)?;
        let staged = self.stage_attachment_reader(reader, total_hint, op)?;
        let storage_name = staged.storage_name.clone();
        let attachment = match self.insert_attachment_staged_conn(
            conn, id, memory_id, filename, mime, staged, created_at, actor,
        ) {
            Ok(att) => att,
            Err(e) => {
                let _ = fs::remove_file(self.attachments_dir.join(&storage_name));
                return Err(e);
            }
        };
        written.push(storage_name);
        Ok(attachment)
    }

    /// Streaming variant used by package import. Verifies the expected
    /// size/checksum after encrypting to a temp blob and removes the blob on
    /// mismatch, so arbitrary-size attachments never sit in RAM.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn add_attachment_reader_with_id_checked_conn<R: Read>(
        &self,
        conn: &Connection,
        id: &str,
        memory_id: &str,
        filename: &str,
        mime: &str,
        reader: R,
        total_hint: Option<u64>,
        expected_size: Option<u64>,
        expected_sha256: Option<&str>,
        created_at: i64,
        actor: &str,
        written: &mut Vec<String>,
        op: Option<&OperationGuard>,
    ) -> Result<Attachment> {
        let _ = self.fetch_raw_memory(conn, memory_id, false)?;
        let staged = self.stage_attachment_reader(reader, total_hint, op)?;
        let storage_name = staged.storage_name.clone();
        let size_ok = expected_size
            .map(|s| u64::try_from(staged.size).ok() == Some(s))
            .unwrap_or(true);
        let sha_ok = expected_sha256
            .map(|sha| staged.sha256.eq_ignore_ascii_case(sha))
            .unwrap_or(true);
        if !size_ok || !sha_ok {
            let _ = fs::remove_file(self.attachments_dir.join(&storage_name));
            return Err(SvError::invalid(format!(
                "attachment checksum or size mismatch for {id}"
            )));
        }
        let attachment = match self.insert_attachment_staged_conn(
            conn, id, memory_id, filename, mime, staged, created_at, actor,
        ) {
            Ok(att) => att,
            Err(e) => {
                let _ = fs::remove_file(self.attachments_dir.join(&storage_name));
                return Err(e);
            }
        };
        written.push(storage_name);
        Ok(attachment)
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
        self.add_attachment_reader_with_id_conn(
            conn,
            id,
            memory_id,
            filename,
            mime,
            Cursor::new(bytes),
            Some(bytes.len() as u64),
            created_at,
            actor,
            written,
            None,
        )
    }

    pub fn add_attachment(
        &self,
        memory_id: &str,
        source_path: &Path,
        filename: &str,
        mime: &str,
        actor: &str,
    ) -> Result<Attachment> {
        self.add_attachment_with_op(memory_id, source_path, filename, mime, actor, None)
    }

    pub fn add_attachment_with_op(
        &self,
        memory_id: &str,
        source_path: &Path,
        filename: &str,
        mime: &str,
        actor: &str,
        op: Option<&OperationGuard>,
    ) -> Result<Attachment> {
        let meta = fs::metadata(source_path)?;
        if !meta.is_file() {
            return Err(SvError::invalid("attachment source is not a regular file"));
        }
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let _ = self.fetch_raw_memory(&conn, memory_id, false)?;
        let source = fs::File::open(source_path)?;
        let staged = self
            .stage_attachment_reader(source, Some(meta.len()), op)
            .inspect_err(|e| {
                if let Some(op) = op {
                    op.fail(e);
                }
            })?;
        let id = crate::crypto::new_id();
        self.insert_attachment_staged_conn(
            &conn,
            &id,
            memory_id,
            filename,
            mime,
            staged,
            now_ms(),
            actor,
        )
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
        self.capture_file_with_op(
            source_path,
            filename,
            mime,
            title,
            description,
            project,
            tags,
            kind,
            actor,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn capture_file_with_op(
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
        op: Option<&OperationGuard>,
    ) -> Result<MemoryDetail> {
        let meta = fs::metadata(source_path)?;
        if !meta.is_file() {
            return Err(SvError::invalid("selected file is not a regular file"));
        }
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
        let preview = if extractable {
            extract_text_preview(source_path)
        } else {
            None
        };
        let desc = unbounded(description.trim());
        let content = match preview {
            Some((text, truncated)) if !text.trim().is_empty() => {
                let note = if truncated {
                    "\n\n[Text preview truncated for memory safety; the complete file is stored as an encrypted attachment.]"
                } else {
                    ""
                };
                if desc.is_empty() {
                    format!("{text}{note}")
                } else {
                    format!("{desc}\n\n{text}{note}")
                }
            }
            _ => {
                if desc.is_empty() {
                    format!(
                        "Imported file: {filename} ({mime}, {} bytes). No extracted text was available locally.",
                        meta.len()
                    )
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
        // Encrypt the complete attachment as a stream before opening the
        // SQLite transaction so large files never hold the database lock.
        let source = fs::File::open(source_path)?;
        let staged = self
            .stage_attachment_reader(source, Some(meta.len()), op)
            .inspect_err(|e| {
                if let Some(op) = op {
                    op.fail(e);
                }
            })?;
        let storage_name = staged.storage_name.clone();
        let dest = self.attachments_dir.join(&storage_name);
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let tx = conn.unchecked_transaction()?;
        let result = (|| -> Result<MemoryDetail> {
            let id = self.capture_memory_conn(&tx, &input, actor)?;
            self.insert_attachment_staged_conn(
                &tx,
                &crate::crypto::new_id(),
                &id,
                &filename,
                &mime,
                staged,
                now_ms(),
                actor,
            )?;
            let raw = self.fetch_raw_memory(&tx, &id, false)?;
            let detail = self.detail_conn(&tx, &raw)?;
            tx.commit()?;
            Ok(detail)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&dest);
        }
        result
    }

    pub fn export_attachment(&self, attachment_id: &str, dest_path: &Path) -> Result<Attachment> {
        self.export_attachment_with_options(attachment_id, dest_path, false, None)
    }

    pub fn export_attachment_with_op(
        &self,
        attachment_id: &str,
        dest_path: &Path,
        op: Option<&OperationGuard>,
    ) -> Result<Attachment> {
        self.export_attachment_with_options(attachment_id, dest_path, false, op)
    }

    /// Decrypts an attachment to a temporary sibling file, verifies its size and
    /// SHA-256, then atomically moves it into place. Existing files are never
    /// truncated or deleted unless the caller explicitly opts into overwrite.
    pub fn export_attachment_with_options(
        &self,
        attachment_id: &str,
        dest_path: &Path,
        overwrite: bool,
        op: Option<&OperationGuard>,
    ) -> Result<Attachment> {
        let row = {
            let conn = self
                .conn
                .lock()
                .map_err(|_| SvError::storage("database lock poisoned"))?;
            conn.query_row(
                "SELECT id,memory_id,filename_enc,mime,size,sha256,storage_name,created_at FROM attachments WHERE id=?1",
                [attachment_id],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, i64>(4)?, r.get::<_, String>(5)?, r.get::<_, String>(6)?, r.get::<_, i64>(7)?)),
            )
            .map_err(|_| SvError::not_found("attachment"))?
        };
        if dest_path.as_os_str().is_empty() {
            return Err(SvError::invalid("destination path is required"));
        }
        if dest_path.exists() && !overwrite {
            return Err(SvError::conflict(
                "a file already exists at that destination; choose another name or approve overwrite",
            ));
        }
        let filename = self.dec(&row.2)?;
        let source = self.safe_attachment_path(&row.6)?;
        if let Some(op) = op {
            op.set_stage("decrypting", "Decrypting attachment in chunks");
            if row.4 > 0 {
                op.set_bytes(0, Some(row.4 as u64));
            }
        }
        let parent = dest_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(parent)?;
        let base_name = dest_path
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("attachment");
        let temp_path = parent.join(format!(".{base_name}.{}.tmp", crate::crypto::new_id()));
        let result = (|| -> Result<()> {
            let mut opts = fs::OpenOptions::new();
            opts.create_new(true).write(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.mode(0o600);
            }
            let file = opts.open(&temp_path)?;
            let mut writer = BufWriter::with_capacity(256 * 1024, file);
            let mut hashing = HashingWriter::new(&mut writer);
            self.crypto
                .decrypt_file_to_writer(&source, &mut hashing, |done| {
                    if let Some(op) = op {
                        check_cancel(Some(op), None)?;
                        op.set_bytes(done, Some(row.4.max(0) as u64));
                    }
                    Ok(())
                })
                .map_err(|e| {
                    if e.code == "io_error" {
                        SvError::storage("attachment data is missing or unreadable")
                    } else {
                        e
                    }
                })?;
            hashing.flush()?;
            let (sha256, size) = hashing.finish();
            writer.flush()?;
            writer.get_ref().sync_all().ok();
            drop(writer);
            if !row.5.is_empty() && !sha256.eq_ignore_ascii_case(&row.5) {
                return Err(SvError::storage(
                    "attachment integrity check failed (checksum mismatch)",
                ));
            }
            if size != row.4.max(0) as u64 {
                return Err(SvError::storage(
                    "attachment integrity check failed (size mismatch)",
                ));
            }
            restrict_file(&temp_path);
            crate::util::finalize_export_file(&temp_path, dest_path, overwrite)?;
            restrict_file(dest_path);
            Ok(())
        })();
        if let Err(e) = result {
            let _ = fs::remove_file(&temp_path);
            if let Some(op) = op {
                op.fail(&e);
            }
            return Err(e);
        }
        Ok(Attachment {
            id: row.0,
            memory_id: row.1,
            filename,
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

    pub(crate) fn safe_attachment_path(&self, storage_name: &str) -> Result<PathBuf> {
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
        self.list_attachments_page(limit, 0)
    }

    pub fn list_attachments_page(
        &self,
        limit: Option<i64>,
        offset: i64,
    ) -> Result<Vec<StoredAttachmentInfo>> {
        let limit = limit.filter(|l| *l > 0).unwrap_or(-1);
        let offset = offset.max(0);
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let mut stmt = conn.prepare(
            "SELECT id,memory_id,filename_enc,mime,size,created_at FROM attachments \
             ORDER BY size DESC, created_at DESC LIMIT ?1 OFFSET ?2",
        )?;
        let rows = stmt.query_map([limit, offset], |r| {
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
        self.list_deleted_memories_page(limit, 0)
    }

    pub fn list_deleted_memories_page(
        &self,
        limit: Option<i64>,
        offset: i64,
    ) -> Result<Vec<DeletedMemoryInfo>> {
        let limit = limit.filter(|l| *l > 0).unwrap_or(-1);
        let offset = offset.max(0);
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let mut stmt = conn.prepare(
            "SELECT m.id,m.title_enc,m.kind,m.layer,m.deleted_at,COUNT(a.id),COALESCE(SUM(a.size),0) \
             FROM memories m LEFT JOIN attachments a ON a.memory_id=m.id \
             WHERE m.deleted_at IS NOT NULL \
             GROUP BY m.id ORDER BY m.deleted_at DESC LIMIT ?1 OFFSET ?2",
        )?;
        let rows = stmt.query_map([limit, offset], |r| {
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
        op: Option<&OperationGuard>,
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
        let planned_bytes: i64 = files.iter().map(|f| f.1).sum();
        if let Some(op) = op {
            op.set_stage("validating", "Checking attachment files");
            op.set_progress(0, files.len() as u64 + 1);
            op.set_bytes(0, Some(planned_bytes.max(0) as u64));
            check_cancel(Some(op), None)?;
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
            &format!("attachments={};bytes={planned_bytes}", files.len()),
        )?;
        if let Some(op) = op {
            check_cancel(Some(op), None)?;
            // Database rows are about to disappear; completing encrypted-file
            // cleanup must not be interrupted into a half-orphaned state.
            op.set_cancellable(false);
        }
        tx.commit()?;
        let mut freed_bytes = 0i64;
        if let Some(op) = op {
            op.set_stage("cleaning_files", "Removing encrypted attachment files");
        }
        let mut removed = 0usize;
        for ((_, size), path) in files.iter().zip(paths.iter()) {
            match fs::remove_file(path) {
                Ok(()) => {
                    freed_bytes += *size;
                    removed += 1;
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    removed += 1;
                }
                Err(e) => {
                    return Err(SvError::storage(format!(
                        "memory purged but attachment file cleanup failed: {e}"
                    )))
                }
            }
            if let Some(op) = op {
                let done = (removed + 1).min(files.len() + 1) as u64;
                op.set_progress(done, files.len() as u64 + 1);
                op.set_bytes(freed_bytes.max(0) as u64, Some(planned_bytes.max(0) as u64));
            }
        }
        if let Some(op) = op {
            op.set_progress(files.len() as u64 + 1, files.len() as u64 + 1);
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
        self.purge_memory_with_op(id, actor, None)
    }

    pub fn purge_memory_with_op(
        &self,
        id: &str,
        actor: &str,
        op: Option<&OperationGuard>,
    ) -> Result<PurgeSummary> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        self.purge_memory_locked(&conn, id, actor, op)
    }

    /// Permanently removes every soft-deleted memory and its encrypted files
    /// in one transaction (no per-memory transaction/VACUUM loop).
    pub fn purge_deleted_memories(&self, actor: &str) -> Result<PurgeSummary> {
        self.purge_deleted_memories_with_op(actor, None)
    }

    pub fn purge_deleted_memories_with_op(
        &self,
        actor: &str,
        op: Option<&OperationGuard>,
    ) -> Result<PurgeSummary> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        if let Some(op) = op {
            op.set_stage("planning", "Collecting trashed memories");
            check_cancel(Some(op), None)?;
        }
        let tx = conn.unchecked_transaction()?;
        let ids: Vec<String> = {
            let mut stmt = tx.prepare("SELECT id FROM memories WHERE deleted_at IS NOT NULL")?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            let mut v = Vec::new();
            for row in rows {
                v.push(row?);
            }
            v
        };
        if ids.is_empty() {
            tx.commit()?;
            if let Some(op) = op {
                op.set_progress(1, 1);
            }
            return Ok(PurgeSummary {
                deleted_memories: 0,
                deleted_attachments: 0,
                freed_bytes: 0,
            });
        }
        let mut files: Vec<(String, i64)> = Vec::new();
        {
            let mut stmt = tx.prepare(
                "SELECT a.storage_name,a.size FROM attachments a \
                 JOIN memories m ON m.id=a.memory_id WHERE m.deleted_at IS NOT NULL",
            )?;
            let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
            for row in rows {
                files.push(row?);
            }
        }
        let mut paths = Vec::with_capacity(files.len());
        for (storage_name, _) in &files {
            paths.push(self.safe_attachment_path(storage_name)?);
        }
        let freed_bytes_planned: i64 = files.iter().map(|f| f.1).sum();
        if let Some(op) = op {
            op.set_stage("purging", "Deleting trashed rows");
            op.set_progress(0, files.len() as u64 + ids.len() as u64 + 1);
            op.set_bytes(0, Some(freed_bytes_planned.max(0) as u64));
            check_cancel(Some(op), None)?;
        }
        tx.execute_batch("PRAGMA secure_delete=ON;")?;
        let deleted_memories =
            tx.execute("DELETE FROM memories WHERE deleted_at IS NOT NULL", [])?;
        tx.execute(
            "DELETE FROM attachments WHERE memory_id NOT IN (SELECT id FROM memories)",
            [],
        )?;
        self.audit_conn(
            &tx,
            actor,
            "memory.purge_deleted",
            "vault",
            "",
            &format!(
                "memories={deleted_memories};attachments={};bytes={freed_bytes_planned}",
                files.len()
            ),
        )?;
        if let Some(op) = op {
            check_cancel(Some(op), None)?;
            op.set_cancellable(false);
        }
        tx.commit()?;
        drop(conn);
        let total_units = files.len() as u64 + ids.len() as u64 + 1;
        if let Some(op) = op {
            op.set_stage("cleaning_files", "Removing encrypted attachment files");
            op.set_progress(ids.len() as u64, total_units);
        }
        let mut freed_bytes = 0i64;
        let mut removed_attachments = 0usize;
        for ((_, size), path) in files.iter().zip(paths.iter()) {
            match fs::remove_file(path) {
                Ok(()) => {
                    freed_bytes += *size;
                    removed_attachments += 1;
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    removed_attachments += 1;
                }
                Err(e) => {
                    return Err(SvError::storage(format!(
                        "deleted memories purged but attachment file cleanup failed: {e}"
                    )))
                }
            }
            if let Some(op) = op {
                op.set_progress(ids.len() as u64 + removed_attachments as u64, total_units);
                op.set_bytes(
                    freed_bytes.max(0) as u64,
                    Some(freed_bytes_planned.max(0) as u64),
                );
            }
        }
        if let Some(op) = op {
            op.set_progress(total_units, total_units);
        }
        Ok(PurgeSummary {
            deleted_memories,
            deleted_attachments: removed_attachments,
            freed_bytes,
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
