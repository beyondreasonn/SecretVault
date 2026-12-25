//! Portable project packages: secure ZIP export/import, generic archive
//! ingestion, manifest verification, and graph restoration.
//!
//! Package format version 1 is documented in docs/PACKAGE_FORMAT.md. It is a
//! logical JSON format independent of live SQLite internals. ZIP handling is
//! intentionally conservative: entries are validated before reading, never
//! extracted to disk, and stream-processed so owner files, memory records and
//! attachments are not bounded by arbitrary count/size limits or loaded whole
//! into memory.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::fs::{self, File};
use std::io::{BufReader, Cursor, Read, Write};
use std::marker::PhantomData;
use std::path::{Path, PathBuf};

use flate2::read::ZlibDecoder;
use rusqlite::{params, OptionalExtension};
use serde::de::{DeserializeOwned, DeserializeSeed, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use sha2::{Digest, Sha256};
use zip::read::ZipArchive;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::crypto::new_id;
use crate::error::{Result, SvError};
use crate::models::*;
use crate::now_ms;
use crate::processing;
use crate::progress::OperationGuard;
use crate::tokenize;
use crate::vault::{
    normalize_folder, validate_color, Vault, MAX_CONTENT_CHARS, MAX_SOURCE_REF_CHARS,
    MAX_SUMMARY_CHARS, MAX_TITLE_CHARS, MEMORY_STATUSES,
};

pub const PACKAGE_FORMAT: &str = "secretvault-project-package";
pub const PACKAGE_FORMAT_VERSION: i64 = 1;

/// Text/PDF/DOCX preview extraction cap for generic archive imports. Complete
/// originals are still encrypted and stored as streamed attachments; this is a
/// memory-safety bound on preview extraction, not an upload limit.
// In-memory preview budget for extracted text only. Original archive entries
// are always streamed in full into encrypted attachments, regardless of size.
// Preview extraction is bounded for RAM safety; imported originals are always
// stored in full as encrypted attachments regardless of this preview bound.
const GENERIC_PREVIEW_LIMIT_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct ProjectImportOptions {
    pub name: Option<String>,
    pub description: Option<String>,
    pub color: Option<String>,
    /// "copy" (default) creates an independent copy/renames and remaps IDs on
    /// conflicts; "cancel" refuses conflicts instead of creating a copy.
    pub conflict_mode: String,
    pub cancel_file: Option<PathBuf>,
    pub source_filename: Option<String>,
}

impl Default for ProjectImportOptions {
    fn default() -> Self {
        Self {
            name: None,
            description: None,
            color: None,
            conflict_mode: "copy".into(),
            cancel_file: None,
            source_filename: None,
        }
    }
}

struct GenericImportOutcome {
    project: Project,
    memory_count: usize,
    attachment_count: usize,
    relationships: usize,
    folder_list: Vec<String>,
    unsupported_files: Vec<String>,
    warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PackageFileRef {
    path: String,
    size: u64,
    sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PackageManifest {
    format: String,
    format_version: i64,
    #[serde(default)]
    package_id: String,
    #[serde(default)]
    project_id: String,
    #[serde(default)]
    app_version: String,
    #[serde(default)]
    exported_at: i64,
    #[serde(default)]
    counts: ProjectPackageCounts,
    #[serde(default)]
    files: Vec<PackageFileRef>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PackageProject {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default = "default_color")]
    color: String,
    #[serde(default)]
    created_at: i64,
    #[serde(default)]
    updated_at: i64,
    #[serde(default)]
    archived: bool,
    #[serde(default)]
    revision: i64,
}

fn default_color() -> String {
    "#8B5CF6".into()
}
fn default_kind() -> String {
    "note".into()
}
fn default_layer() -> String {
    "raw".into()
}
fn default_status() -> String {
    "active".into()
}
fn default_sensitivity() -> String {
    "normal".into()
}
fn default_importance() -> f64 {
    0.5
}
fn default_confidence() -> f64 {
    1.0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PackageVersion {
    #[serde(default)]
    revision: i64,
    #[serde(default)]
    title: String,
    #[serde(default)]
    content: String,
    #[serde(default)]
    summary: String,
    #[serde(default)]
    changed_by: String,
    #[serde(default)]
    change_reason: String,
    #[serde(default)]
    created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PackageAttachment {
    id: String,
    #[serde(default)]
    filename: String,
    #[serde(default)]
    mime: String,
    #[serde(default)]
    size: i64,
    #[serde(default)]
    sha256: String,
    #[serde(default)]
    created_at: i64,
    #[serde(default)]
    path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PackageMemory {
    id: String,
    #[serde(default = "default_kind")]
    kind: String,
    #[serde(default = "default_layer")]
    layer: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    content: String,
    #[serde(default)]
    summary: String,
    #[serde(default)]
    source_type: String,
    #[serde(default)]
    source_ref: String,
    #[serde(default)]
    folder: String,
    #[serde(default)]
    project_id: Option<String>,
    #[serde(default = "default_status")]
    status: String,
    #[serde(default = "default_sensitivity")]
    sensitivity: String,
    #[serde(default)]
    locked: bool,
    #[serde(default)]
    pinned: bool,
    #[serde(default = "default_importance")]
    importance: f64,
    #[serde(default = "default_confidence")]
    confidence: f64,
    #[serde(default)]
    created_at: i64,
    #[serde(default)]
    updated_at: i64,
    #[serde(default)]
    revision: i64,
    #[serde(default)]
    deleted_at: Option<i64>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    entities: Vec<String>,
    #[serde(default)]
    versions: Vec<PackageVersion>,
    #[serde(default)]
    attachments: Vec<PackageAttachment>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PackageRelationship {
    #[serde(default)]
    id: String,
    #[serde(default)]
    from_id: String,
    #[serde(default)]
    to_id: String,
    #[serde(default)]
    relation: String,
    #[serde(default = "default_confidence")]
    confidence: f64,
    #[serde(default)]
    confirmed: bool,
    #[serde(default)]
    origin: String,
    #[serde(default)]
    evidence: String,
    #[serde(default)]
    created_at: i64,
}

#[derive(Debug)]
struct ZipEntryMeta {
    name: String,
    index: usize,
    is_dir: bool,
    size: u64,
}

fn zip_err(err: impl std::fmt::Display) -> SvError {
    SvError::invalid(format!("invalid ZIP archive: {err}"))
}

fn check_cancel(op: Option<&OperationGuard>, cancel_file: Option<&Path>) -> Result<()> {
    crate::progress::check_cancel(op, cancel_file)
}

fn validate_zip_path(raw: &str) -> Result<(String, bool)> {
    if raw.is_empty() {
        return Err(SvError::invalid("ZIP contains an empty entry name"));
    }
    if raw.contains('\0') || raw.contains('\\') || raw.starts_with('/') {
        return Err(SvError::invalid(
            "ZIP contains an unsafe absolute or malformed path",
        ));
    }
    if raw.as_bytes().get(1) == Some(&b':') {
        return Err(SvError::invalid("ZIP contains an absolute drive path"));
    }
    let is_dir = raw.ends_with('/');
    let trimmed = if is_dir {
        raw.trim_end_matches('/')
    } else {
        raw
    };
    if trimmed.is_empty() {
        return Err(SvError::invalid("ZIP contains a malformed directory entry"));
    }
    for seg in trimmed.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." {
            return Err(SvError::invalid(
                "ZIP contains a path traversal or empty path segment",
            ));
        }
        if seg.chars().any(|c| c.is_control()) {
            return Err(SvError::invalid(
                "ZIP entry name contains control characters",
            ));
        }
    }
    Ok((trimmed.to_string(), is_dir))
}

/// Validate the complete ZIP directory without extracting anything. Streams
/// every entry to confirm actual decompressed size and CRC. There are no
/// arbitrary archive/entry-count/size limits: disk capacity and ZIP format
/// constraints are the only bounds.
fn scan_zip(path: &Path, verify_contents: bool) -> Result<Vec<ZipEntryMeta>> {
    let meta = fs::metadata(path).map_err(SvError::io)?;
    if !meta.is_file() {
        return Err(SvError::invalid("selected archive is not a file"));
    }
    let file = File::open(path).map_err(SvError::io)?;
    let mut archive = ZipArchive::new(file).map_err(zip_err)?;
    // The zip crate indexes entries by name and collapses duplicates; detect
    // them from the raw central directory before reading any contents.
    if archive.has_duplicate_names() {
        return Err(SvError::invalid("ZIP contains duplicate entry names"));
    }
    let mut entries = Vec::with_capacity(archive.len());
    let mut seen: HashSet<String> = HashSet::new();

    for i in 0..archive.len() {
        let entry = archive.by_index(i).map_err(zip_err)?;
        let raw_name = entry.name().map_err(zip_err)?.into_owned();
        let (name, is_dir) = validate_zip_path(&raw_name)?;
        if entry.encrypted() {
            return Err(SvError::invalid(
                "encrypted ZIP entries are not supported for import",
            ));
        }
        if entry.is_symlink() {
            return Err(SvError::invalid(
                "ZIP contains a symbolic link; links are not allowed",
            ));
        }
        if let Some(mode) = entry.unix_mode() {
            let kind = mode & 0o170000;
            let dir_kind = 0o040000;
            let reg_kind = 0o100000;
            if kind == 0o120000 {
                return Err(SvError::invalid("ZIP contains a symbolic link"));
            }
            if kind != 0 && kind != reg_kind && kind != dir_kind {
                return Err(SvError::invalid(
                    "ZIP contains a special file type that is not allowed",
                ));
            }
            if is_dir && kind == reg_kind {
                return Err(SvError::invalid("ZIP directory entry has file mode"));
            }
        }
        if is_dir && entry.size() != 0 {
            return Err(SvError::invalid("ZIP directory entry has non-zero size"));
        }
        let dedupe = name.to_lowercase();
        if !seen.insert(dedupe) {
            return Err(SvError::invalid(format!(
                "ZIP contains a duplicate entry: {name}"
            )));
        }
        entries.push(ZipEntryMeta {
            name,
            index: i,
            is_dir,
            size: entry.size(),
        });
    }
    if verify_contents {
        for meta in &entries {
            if meta.is_dir {
                continue;
            }
            let mut entry = archive.by_index(meta.index).map_err(zip_err)?;
            let mut buf = [0u8; 64 * 1024];
            let mut count: u64 = 0;
            loop {
                let n = entry.read(&mut buf).map_err(zip_err)?;
                if n == 0 {
                    break;
                }
                count += n as u64;
                if count > meta.size {
                    return Err(SvError::invalid(format!(
                        "ZIP entry size mismatch for {}",
                        meta.name
                    )));
                }
            }
            if count != meta.size {
                return Err(SvError::invalid(format!(
                    "ZIP entry size mismatch for {}",
                    meta.name
                )));
            }
        }
    }
    Ok(entries)
}

fn read_entry(archive: &mut ZipArchive<File>, name: &str) -> Result<Vec<u8>> {
    let mut entry = archive.by_name(name).map_err(zip_err)?;
    let mut out = Vec::with_capacity(entry.size().min(8 * 1024 * 1024) as usize);
    entry.read_to_end(&mut out).map_err(zip_err)?;
    Ok(out)
}

fn read_zip_file(path: &Path, name: &str) -> Result<Vec<u8>> {
    let file = File::open(path).map_err(SvError::io)?;
    let mut archive = ZipArchive::new(file).map_err(zip_err)?;
    read_entry(&mut archive, name)
}

fn sha256_file(path: &Path) -> Result<String> {
    let mut f = File::open(path).map_err(SvError::io)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf).map_err(SvError::io)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

fn zip_options() -> SimpleFileOptions {
    SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .unix_permissions(0o600)
}

struct DynWriter<'a>(&'a mut dyn Write);

impl Write for DynWriter<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.write(buf)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.0.flush()
    }
}

struct CountingWriter<W: Write> {
    inner: W,
    hasher: Sha256,
    count: u64,
}

impl<W: Write> CountingWriter<W> {
    fn new(inner: W) -> Self {
        Self {
            inner,
            hasher: Sha256::new(),
            count: 0,
        }
    }
    fn finish(self) -> (W, String, u64) {
        (self.inner, hex::encode(self.hasher.finalize()), self.count)
    }
}

impl<W: Write> Write for CountingWriter<W> {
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

/// Stream a JSON array from a ZIP entry one element at a time so large
/// packages never materialize every memory/relationship in memory.
struct JsonArraySeed<'a, T, F> {
    f: &'a mut F,
    err: &'a mut Option<SvError>,
    _marker: PhantomData<T>,
}

struct JsonArrayVisitor<'a, T, F> {
    f: &'a mut F,
    err: &'a mut Option<SvError>,
    _marker: PhantomData<T>,
}

impl<'de, T, F> Visitor<'de> for JsonArrayVisitor<'_, T, F>
where
    T: DeserializeOwned,
    F: FnMut(T) -> Result<()>,
{
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON array")
    }

    fn visit_seq<A>(self, mut seq: A) -> std::result::Result<(), A::Error>
    where
        A: SeqAccess<'de>,
    {
        while let Some(item) = seq.next_element::<T>()? {
            if let Err(e) = (self.f)(item) {
                *self.err = Some(e);
                return Err(serde::de::Error::custom("stream callback stopped"));
            }
        }
        Ok(())
    }
}

impl<'de, T, F> DeserializeSeed<'de> for JsonArraySeed<'_, T, F>
where
    T: DeserializeOwned,
    F: FnMut(T) -> Result<()>,
{
    type Value = ();

    fn deserialize<D>(self, deserializer: D) -> std::result::Result<(), D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_seq(JsonArrayVisitor {
            f: self.f,
            err: self.err,
            _marker: PhantomData,
        })
    }
}

fn stream_zip_json_array<T: DeserializeOwned>(
    archive: &mut ZipArchive<File>,
    name: &str,
    mut f: impl FnMut(T) -> Result<()>,
) -> Result<()> {
    let entry = archive.by_name(name).map_err(zip_err)?;
    let mut de = serde_json::Deserializer::from_reader(BufReader::new(entry));
    let mut err: Option<SvError> = None;
    {
        let seed = JsonArraySeed {
            f: &mut f,
            err: &mut err,
            _marker: PhantomData,
        };
        if let Err(e) = seed.deserialize(&mut de) {
            if let Some(err) = err {
                return Err(err);
            }
            return Err(SvError::invalid(format!("invalid {name}: {e}")));
        }
    }
    de.end()
        .map_err(|e| SvError::invalid(format!("invalid {name}: {e}")))?;
    Ok(())
}

/// Streaming ZIP writer that hashes each entry as it is produced, avoiding
/// whole-entry in-memory buffers for large packages and attachments.
struct PackageZip {
    zip: Option<ZipWriter<File>>,
    files: Vec<PackageFileRef>,
}

impl PackageZip {
    fn new(file: File) -> Self {
        Self {
            zip: Some(ZipWriter::new(file)),
            files: Vec::new(),
        }
    }

    fn entry<F>(&mut self, name: &str, record: bool, f: F) -> Result<()>
    where
        F: FnOnce(&mut dyn Write) -> Result<()>,
    {
        let mut zip = self
            .zip
            .take()
            .ok_or_else(|| SvError::storage("package writer closed"))?;
        zip.start_file(name, zip_options()).map_err(zip_err)?;
        let mut cw = CountingWriter::new(&mut zip);
        let result = f(&mut cw);
        let (_, sha256, size) = cw.finish();
        self.zip = Some(zip);
        result?;
        if record {
            self.files.push(PackageFileRef {
                path: name.to_string(),
                size,
                sha256,
            });
        }
        Ok(())
    }

    fn write_json<T: Serialize>(&mut self, name: &str, value: &T) -> Result<()> {
        self.entry(name, true, |w| {
            serde_json::to_writer_pretty(w, value)?;
            Ok(())
        })
    }

    fn finish(mut self) -> Result<File> {
        let zip = self
            .zip
            .take()
            .ok_or_else(|| SvError::storage("package writer closed"))?;
        zip.finish().map_err(zip_err)
    }
}

fn valid_logical_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
}

fn clamp_ts(v: i64, min: i64, max: i64) -> i64 {
    v.clamp(min, max)
}

fn sanitize_project_name(raw: &str) -> String {
    let clean = tokenize::sanitize_text(raw.trim(), usize::MAX);
    if clean.trim().is_empty() {
        "Imported project".into()
    } else {
        clean.trim().to_string()
    }
}

fn unique_project_name(
    vault: &Vault,
    conn: &rusqlite::Connection,
    desired: &str,
) -> Result<String> {
    let base = sanitize_project_name(desired);
    if vault.find_project_id_by_name_conn(conn, &base)?.is_none() {
        return Ok(base);
    }
    let mut n: usize = 1;
    loop {
        let suffix = if n == 1 {
            " (imported)".to_string()
        } else {
            format!(" (imported {n})")
        };
        let candidate = format!("{base}{suffix}");
        if vault
            .find_project_id_by_name_conn(conn, &candidate)?
            .is_none()
        {
            return Ok(candidate);
        }
        n += 1;
    }
}

fn conflict_mode(opts: &ProjectImportOptions) -> Result<String> {
    match opts.conflict_mode.trim().to_lowercase().as_str() {
        "" | "copy" | "separate" => Ok("copy".into()),
        "cancel" | "reject" => Ok("cancel".into()),
        other => Err(SvError::invalid(format!(
            "unknown conflict_mode: {other} (use copy or cancel)"
        ))),
    }
}

// ---------------- Export ----------------

struct ExportAttachmentRef {
    id: String,
    storage_name: String,
    sha256: String,
    size: i64,
}

struct PackageMemoryRow {
    id: String,
    kind: String,
    layer: String,
    title_enc: String,
    content_enc: String,
    summary_enc: String,
    source_type: String,
    source_ref_enc: String,
    folder_enc: String,
    status: String,
    sensitivity: String,
    locked: i64,
    pinned: i64,
    importance: f64,
    confidence: f64,
    deleted_at: Option<i64>,
    created_at: i64,
    updated_at: i64,
    revision: i64,
}

impl PackageMemoryRow {
    fn from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            kind: row.get(1)?,
            layer: row.get(2)?,
            title_enc: row.get(3)?,
            content_enc: row.get(4)?,
            summary_enc: row.get(5)?,
            source_type: row.get(6)?,
            source_ref_enc: row.get(7)?,
            folder_enc: row.get(8)?,
            status: row.get(9)?,
            sensitivity: row.get(10)?,
            locked: row.get(11)?,
            pinned: row.get(12)?,
            importance: row.get(13)?,
            confidence: row.get(14)?,
            deleted_at: row.get(15)?,
            created_at: row.get(16)?,
            updated_at: row.get(17)?,
            revision: row.get(18)?,
        })
    }
}

impl Vault {
    pub fn export_project_package(
        &self,
        project_id: &str,
        dest: &Path,
        overwrite: bool,
        cancel_file: Option<&Path>,
    ) -> Result<ProjectExportResult> {
        self.export_project_package_with_op(project_id, dest, overwrite, cancel_file, None)
    }

    pub fn export_project_package_with_op(
        &self,
        project_id: &str,
        dest: &Path,
        overwrite: bool,
        cancel_file: Option<&Path>,
        op: Option<&OperationGuard>,
    ) -> Result<ProjectExportResult> {
        if project_id.trim().is_empty() {
            return Err(SvError::invalid("project_id is required"));
        }
        if dest.as_os_str().is_empty() {
            return Err(SvError::invalid("destination path is required"));
        }
        if dest.exists() && !overwrite {
            return Err(SvError::conflict(
                "a file already exists at that destination; choose another name or approve overwrite",
            ));
        }
        if let Some(op) = op {
            op.set_stage("preparing", "Preparing encrypted project data");
            check_cancel(Some(op), cancel_file)?;
        }
        let (project, attachment_refs) = {
            let conn = self
                .conn
                .lock()
                .map_err(|_| SvError::storage("database lock poisoned"))?;
            let project_row = conn
                .query_row(
                    "SELECT id,name_enc,description_enc,color,created_at,updated_at,archived,revision
                     FROM projects WHERE id=?1",
                    [project_id],
                    |r| {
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
                    },
                )
                .optional()?
                .ok_or_else(|| SvError::not_found("project"))?;
            let project = PackageProject {
                id: project_row.0,
                name: self.dec(&project_row.1)?,
                description: self.dec(&project_row.2)?,
                color: project_row.3,
                created_at: project_row.4,
                updated_at: project_row.5,
                archived: project_row.6 != 0,
                revision: project_row.7,
            };
            let mut refs = Vec::new();
            {
                let mut stmt = conn.prepare(
                    "SELECT a.id,a.storage_name,a.sha256,a.size
                     FROM attachments a
                     JOIN memories m ON m.id=a.memory_id
                     WHERE m.project_id=?1
                     ORDER BY m.created_at,m.id,a.created_at,a.id",
                )?;
                let rows = stmt.query_map([project_id], |r| {
                    Ok(ExportAttachmentRef {
                        id: r.get(0)?,
                        storage_name: r.get(1)?,
                        sha256: r.get(2)?,
                        size: r.get(3)?,
                    })
                })?;
                for row in rows {
                    refs.push(row?);
                }
            }
            (project, refs)
        };
        check_cancel(op, cancel_file)?;
        let preferences = self.get_graph_preferences_for(Some(project_id), None)?;
        let graph_snapshot = self
            .get_knowledge_graph(Some(project_id), None, None, true, true)
            .ok();
        let package_id = new_id();
        let exported_at = now_ms();
        let total_attachments = attachment_refs.len() as u64;
        let total_attachment_bytes: u64 =
            attachment_refs.iter().map(|a| a.size.max(0) as u64).sum();
        let total_steps = 5 + total_attachments;
        if let Some(op) = op {
            op.set_stage("exporting", "Streaming project package");
            op.set_total(total_steps);
            op.set_progress(0, total_steps);
            op.set_bytes(0, Some(total_attachment_bytes));
        }
        let mut done_steps: u64 = 0;
        let mut done_bytes: u64 = 0;

        let parent_dir = dest
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(parent_dir).map_err(SvError::io)?;
        let base_name = dest
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("package");
        let temp_path = parent_dir.join(format!(".{base_name}.{}.tmp", new_id()));
        let mut names: Vec<String> = vec!["manifest.json".into()];
        let mut memory_count = 0usize;
        let mut version_count = 0usize;
        let mut relationship_count = 0usize;
        let mut folders: HashSet<String> = HashSet::new();
        let result = (|| -> Result<()> {
            let mut opts = fs::OpenOptions::new();
            opts.create_new(true).write(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.mode(0o600);
            }
            let file = opts.open(&temp_path).map_err(SvError::io)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(&temp_path, fs::Permissions::from_mode(0o600));
            }
            let mut pz = PackageZip::new(file);
            check_cancel(op, cancel_file)?;
            pz.write_json("data/project.json", &project)?;
            names.push("data/project.json".into());
            done_steps += 1;
            if let Some(op) = op {
                op.set_progress(done_steps, total_steps);
            }

            // Stream memories and relationships straight from SQLite into the
            // ZIP entry one record at a time; only per-memory tags/versions/
            // attachment metadata are assembled transiently.
            {
                let conn = self
                    .conn
                    .lock()
                    .map_err(|_| SvError::storage("database lock poisoned"))?;
                check_cancel(op, cancel_file)?;
                let mut mstmt = conn.prepare(
                    "SELECT id,kind,layer,title_enc,content_enc,summary_enc,source_type,source_ref_enc,
                            folder_enc,status,sensitivity,locked,pinned,importance,confidence,
                            deleted_at,created_at,updated_at,revision
                     FROM memories WHERE project_id=?1 ORDER BY created_at, id",
                )?;
                let mut mrows = mstmt.query([project_id])?;
                pz.entry("data/memories.json", true, |w| {
                    w.write_all(b"[").map_err(SvError::io)?;
                    let mut first = true;
                    while let Some(row) = mrows.next()? {
                        check_cancel(op, cancel_file)?;
                        let raw = PackageMemoryRow::from_row(row)?;
                        let memory = self.package_memory_conn(&conn, raw, project_id)?;
                        if !first {
                            w.write_all(b",").map_err(SvError::io)?;
                        }
                        first = false;
                        serde_json::to_writer(&mut *w, &memory)?;
                        memory_count += 1;
                        version_count += memory.versions.len();
                        if !memory.folder.is_empty() {
                            folders.insert(memory.folder);
                        }
                    }
                    w.write_all(b"]").map_err(SvError::io)?;
                    Ok(())
                })?;
                names.push("data/memories.json".into());
                done_steps += 1;
                if let Some(op) = op {
                    op.set_progress(done_steps, total_steps);
                }
                check_cancel(op, cancel_file)?;
                let mut rstmt = conn.prepare(
                    "SELECT r.id,r.from_id,r.to_id,r.relation,r.confidence,r.confirmed,r.origin,
                            r.evidence_enc,r.created_at
                     FROM relationships r
                     JOIN memories mf ON mf.id=r.from_id
                     JOIN memories mt ON mt.id=r.to_id
                     WHERE mf.project_id=?1 AND mt.project_id=?1
                     ORDER BY r.created_at, r.id",
                )?;
                let mut rrows = rstmt.query([project_id])?;
                pz.entry("data/relationships.json", true, |w| {
                    w.write_all(b"[").map_err(SvError::io)?;
                    let mut first = true;
                    while let Some(row) = rrows.next()? {
                        check_cancel(op, cancel_file)?;
                        let evidence_enc: String = row.get(7)?;
                        let rel = PackageRelationship {
                            id: row.get(0)?,
                            from_id: row.get(1)?,
                            to_id: row.get(2)?,
                            relation: row.get(3)?,
                            confidence: row.get(4)?,
                            confirmed: row.get::<_, i64>(5)? != 0,
                            origin: row.get(6)?,
                            evidence: self.dec(&evidence_enc)?,
                            created_at: row.get(8)?,
                        };
                        if !first {
                            w.write_all(b",").map_err(SvError::io)?;
                        }
                        first = false;
                        serde_json::to_writer(&mut *w, &rel)?;
                        relationship_count += 1;
                    }
                    w.write_all(b"]").map_err(SvError::io)?;
                    Ok(())
                })?;
                names.push("data/relationships.json".into());
                done_steps += 1;
                if let Some(op) = op {
                    op.set_progress(done_steps, total_steps);
                }
            }

            check_cancel(op, cancel_file)?;
            pz.write_json("data/graph-preferences.json", &preferences)?;
            names.push("data/graph-preferences.json".into());
            done_steps += 1;
            if let Some(op) = op {
                op.set_progress(done_steps, total_steps);
            }
            check_cancel(op, cancel_file)?;
            pz.write_json("data/graph.json", &graph_snapshot)?;
            names.push("data/graph.json".into());
            done_steps += 1;
            if let Some(op) = op {
                op.set_progress(done_steps, total_steps);
            }

            for att in &attachment_refs {
                check_cancel(op, cancel_file)?;
                let path = format!("attachments/{}", att.id);
                let base_bytes = done_bytes;
                let blob_path = self.safe_attachment_path(&att.storage_name).map_err(|_| {
                    SvError::storage(format!(
                        "attachment blob is missing for attachment {}",
                        att.id
                    ))
                })?;
                pz.entry(&path, true, |w| {
                    let mut writer = DynWriter(w);
                    self.crypto
                        .decrypt_file_to_writer(&blob_path, &mut writer, |done| {
                            if let Some(op) = op {
                                check_cancel(Some(op), cancel_file)?;
                                let total = base_bytes.saturating_add(done);
                                op.set_bytes(total, Some(total_attachment_bytes.max(total)));
                            }
                            Ok(())
                        })
                        .map_err(|e| {
                            if e.code == "io_error" {
                                SvError::storage(format!(
                                    "attachment blob is missing for attachment {}",
                                    att.id
                                ))
                            } else {
                                e
                            }
                        })?;
                    Ok(())
                })?;
                let written = pz
                    .files
                    .last()
                    .ok_or_else(|| SvError::storage("package entry was not recorded"))?;
                if written.size != att.size.max(0) as u64
                    || !written.sha256.eq_ignore_ascii_case(&att.sha256)
                {
                    return Err(SvError::storage(format!(
                        "attachment integrity check failed for {}",
                        att.id
                    )));
                }
                done_bytes = done_bytes.saturating_add(written.size);
                names.push(path);
                done_steps += 1;
                if let Some(op) = op {
                    op.set_progress(done_steps, total_steps);
                    op.set_bytes(done_bytes, Some(total_attachment_bytes.max(done_bytes)));
                }
            }

            check_cancel(op, cancel_file)?;
            if let Some(op) = op {
                op.set_stage("manifest", "Writing package manifest");
            }
            let manifest = PackageManifest {
                format: PACKAGE_FORMAT.into(),
                format_version: PACKAGE_FORMAT_VERSION,
                package_id: package_id.clone(),
                project_id: project_id.to_string(),
                app_version: env!("CARGO_PKG_VERSION").into(),
                exported_at,
                counts: ProjectPackageCounts {
                    memories: memory_count,
                    attachments: attachment_refs.len(),
                    relationships: relationship_count,
                    folders: folders.len(),
                    versions: version_count,
                },
                files: pz.files.clone(),
            };
            pz.entry("manifest.json", false, |w| {
                serde_json::to_writer_pretty(w, &manifest)?;
                Ok(())
            })?;
            let file = pz.finish()?;
            file.sync_all().ok();
            Ok(())
        })();

        if let Err(e) = result {
            let _ = fs::remove_file(&temp_path);
            return Err(e);
        }
        // Verify the archive we just wrote (checksums + ZIP safety) before it
        // can replace a destination file.
        let verify = (|| -> Result<()> {
            if let Some(op) = op {
                op.set_stage("verifying", "Verifying package checksums");
                check_cancel(Some(op), cancel_file)?;
            }
            let entries = scan_zip(&temp_path, true)?;
            let manifest_bytes = read_zip_file(&temp_path, "manifest.json")?;
            let manifest: PackageManifest = serde_json::from_slice(&manifest_bytes)?;
            verify_manifest_files(&temp_path, &manifest, &entries)?;
            Ok(())
        })();
        if let Err(e) = verify {
            let _ = fs::remove_file(&temp_path);
            return Err(e);
        }
        check_cancel(op, cancel_file)?;
        if let Err(e) = crate::util::finalize_export_file(&temp_path, dest, overwrite) {
            let _ = fs::remove_file(&temp_path);
            return Err(e);
        }
        let bytes = fs::metadata(dest).map(|m| m.len() as i64).unwrap_or(0);
        let sha256 = sha256_file(dest)?;
        {
            let conn = self
                .conn
                .lock()
                .map_err(|_| SvError::storage("database lock poisoned"))?;
            self.audit_conn(
                &conn,
                "user",
                "project.export",
                "project",
                project_id,
                &format!(
                    "memories={};attachments={};relationships={}",
                    memory_count,
                    attachment_refs.len(),
                    relationship_count
                ),
            )?;
        }
        Ok(ProjectExportResult {
            path: dest.display().to_string(),
            bytes: bytes.max(0),
            sha256,
            package_id,
            project_id: project_id.to_string(),
            memories: memory_count,
            attachments: attachment_refs.len(),
            relationships: relationship_count,
            files: names,
        })
    }

    fn package_memory_conn(
        &self,
        conn: &rusqlite::Connection,
        raw: PackageMemoryRow,
        project_id: &str,
    ) -> Result<PackageMemory> {
        let tags = self.load_tags(conn, &raw.id)?;
        let entities = self.load_entities(conn, &raw.id)?;
        let mut versions = Vec::new();
        {
            let mut vstmt = conn.prepare(
                "SELECT revision,title_enc,content_enc,summary_enc,changed_by,change_reason,created_at
                 FROM memory_versions WHERE memory_id=?1 ORDER BY created_at, id",
            )?;
            let vrows = vstmt.query_map([&raw.id], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, i64>(6)?,
                ))
            })?;
            for v in vrows {
                let (rev, t, c, s, by, reason, ca) = v?;
                versions.push(PackageVersion {
                    revision: rev,
                    title: self.dec(&t)?,
                    content: self.dec(&c)?,
                    summary: self.dec(&s)?,
                    changed_by: by,
                    change_reason: reason,
                    created_at: ca,
                });
            }
        }
        let mut attachments = Vec::new();
        {
            let mut astmt = conn.prepare(
                "SELECT id,filename_enc,mime,size,sha256,storage_name,created_at
                 FROM attachments WHERE memory_id=?1 ORDER BY created_at, id",
            )?;
            let arows = astmt.query_map([&raw.id], |r| {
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
            for a in arows {
                let (aid, fn_enc, mime, size, sha, _storage_name, ca) = a?;
                attachments.push(PackageAttachment {
                    id: aid.clone(),
                    filename: self.dec(&fn_enc)?,
                    mime,
                    size,
                    sha256: sha,
                    created_at: ca,
                    path: format!("attachments/{aid}"),
                });
            }
        }
        Ok(PackageMemory {
            id: raw.id,
            kind: raw.kind,
            layer: raw.layer,
            title: self.dec(&raw.title_enc)?,
            content: self.dec(&raw.content_enc)?,
            summary: self.dec(&raw.summary_enc)?,
            source_type: raw.source_type,
            source_ref: self.dec(&raw.source_ref_enc)?,
            folder: self.dec(&raw.folder_enc)?,
            project_id: Some(project_id.to_string()),
            status: raw.status,
            sensitivity: raw.sensitivity,
            locked: raw.locked != 0,
            pinned: raw.pinned != 0,
            importance: raw.importance,
            confidence: raw.confidence,
            created_at: raw.created_at,
            updated_at: raw.updated_at,
            revision: raw.revision,
            deleted_at: raw.deleted_at,
            tags,
            entities,
            versions,
            attachments,
        })
    }
}

// ---------------- Package verification / detection ----------------

fn verify_manifest_files(
    path: &Path,
    manifest: &PackageManifest,
    entries: &[ZipEntryMeta],
) -> Result<()> {
    let entry_map: HashMap<&str, &ZipEntryMeta> = entries
        .iter()
        .filter(|e| !e.is_dir)
        .map(|e| (e.name.as_str(), e))
        .collect();
    let mut listed: HashSet<String> = HashSet::new();
    for f in &manifest.files {
        if f.path == "manifest.json" || listed.contains(&f.path) {
            return Err(SvError::invalid(
                "package manifest has a duplicate or invalid file entry",
            ));
        }
        if !(f.path.starts_with("data/") || f.path.starts_with("attachments/")) {
            return Err(SvError::invalid(
                "package contains an unexpected file outside data/ or attachments/",
            ));
        }
        if f.sha256.len() != 64 || !f.sha256.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(SvError::invalid("package checksum is malformed"));
        }
        listed.insert(f.path.clone());
    }
    // Every non-directory entry except manifest must be declared in the
    // manifest, and every declared file must exist.
    for e in entries {
        if e.is_dir {
            continue;
        }
        if e.name == "manifest.json" {
            continue;
        }
        if !listed.contains(&e.name) {
            return Err(SvError::invalid(format!(
                "package contains an unlisted file: {}",
                e.name
            )));
        }
    }
    let file = File::open(path).map_err(SvError::io)?;
    let mut archive = ZipArchive::new(file).map_err(zip_err)?;
    for f in &manifest.files {
        let meta = entry_map
            .get(f.path.as_str())
            .ok_or_else(|| SvError::invalid(format!("package is missing {}", f.path)))?;
        if meta.size != f.size {
            return Err(SvError::invalid(format!(
                "package size mismatch for {}",
                f.path
            )));
        }
        let mut entry = archive.by_name(&f.path).map_err(zip_err)?;
        let mut hasher = Sha256::new();
        let mut buf = [0u8; 32 * 1024];
        let mut total: u64 = 0;
        loop {
            let n = entry.read(&mut buf).map_err(zip_err)?;
            if n == 0 {
                break;
            }
            total += n as u64;
            if total > meta.size {
                return Err(SvError::invalid(format!(
                    "package file size mismatch for {}",
                    f.path
                )));
            }
            hasher.update(&buf[..n]);
        }
        if total != f.size {
            return Err(SvError::invalid(format!(
                "package size mismatch for {}",
                f.path
            )));
        }
        let actual = hex::encode(hasher.finalize());
        if actual != f.sha256.to_lowercase() {
            return Err(SvError::invalid(format!(
                "package checksum mismatch for {}",
                f.path
            )));
        }
    }
    Ok(())
}

fn open_package_manifest(path: &Path) -> Result<Option<PackageManifest>> {
    let file = File::open(path).map_err(SvError::io)?;
    let mut archive = ZipArchive::new(file).map_err(zip_err)?;
    let has_manifest = archive.by_name("manifest.json").is_ok();
    if !has_manifest {
        return Ok(None);
    }
    drop(archive);
    let bytes = read_zip_file(path, "manifest.json")?;
    let raw = String::from_utf8_lossy(&bytes);
    let parsed: std::result::Result<serde_json::Value, _> = serde_json::from_slice(&bytes);
    match parsed {
        Ok(v) => {
            let format = v.get("format").and_then(|f| f.as_str()).unwrap_or("");
            if format == PACKAGE_FORMAT {
                let manifest: PackageManifest = serde_json::from_slice(&bytes)
                    .map_err(|e| SvError::invalid(format!("malformed package manifest: {e}")))?;
                return Ok(Some(manifest));
            }
            if format.starts_with("secretvault-project-package") {
                return Err(SvError::new(
                    "unsupported_version",
                    format!("unsupported package format: {format}"),
                ));
            }
            // Unrelated manifest.json inside a generic ZIP is treated as user data.
            Ok(None)
        }
        Err(_) => {
            if raw.contains(PACKAGE_FORMAT) {
                return Err(SvError::invalid("malformed package manifest"));
            }
            Ok(None)
        }
    }
}

struct ParsedSecretVaultPackage {
    manifest: PackageManifest,
    project: PackageProject,
    memory_ids: HashSet<String>,
    attachment_ids: HashSet<String>,
    relationship_ids: HashSet<String>,
    counts: ProjectPackageCounts,
    preferences: GraphPreferences,
    unsupported_files: Vec<String>,
}

fn parse_secretvault_package(
    path: &Path,
    manifest: &PackageManifest,
    entries: &[ZipEntryMeta],
) -> Result<ParsedSecretVaultPackage> {
    if manifest.format != PACKAGE_FORMAT {
        return Err(SvError::new(
            "unsupported_format",
            "unrecognized project package format",
        ));
    }
    if manifest.format_version <= 0 {
        return Err(SvError::invalid(
            "package manifest has an invalid format version",
        ));
    }
    if manifest.format_version > PACKAGE_FORMAT_VERSION {
        return Err(SvError::new(
            "unsupported_version",
            format!(
                "package format v{} is newer than supported v{}; update SecretVault to import it",
                manifest.format_version, PACKAGE_FORMAT_VERSION
            ),
        ));
    }
    if manifest.package_id.trim().is_empty() {
        return Err(SvError::invalid("package_id is missing or invalid"));
    }
    if !valid_logical_id(&manifest.project_id) {
        return Err(SvError::invalid("package project_id is invalid"));
    }
    verify_manifest_files(path, manifest, entries)?;
    let file_map: HashMap<&str, &PackageFileRef> = manifest
        .files
        .iter()
        .map(|f| (f.path.as_str(), f))
        .collect();
    let has_entry = |name: &str| entries.iter().any(|e| !e.is_dir && e.name == name);
    if !has_entry("data/project.json") || !has_entry("data/memories.json") {
        return Err(SvError::invalid(
            "package is missing required project or memory data",
        ));
    }
    let file = File::open(path).map_err(SvError::io)?;
    let mut archive = ZipArchive::new(file).map_err(zip_err)?;
    let project_bytes = read_entry(&mut archive, "data/project.json")?;
    let project: PackageProject = serde_json::from_slice(&project_bytes)
        .map_err(|e| SvError::invalid(format!("invalid package project metadata: {e}")))?;
    if project.id != manifest.project_id || !valid_logical_id(&project.id) {
        return Err(SvError::invalid(
            "package project metadata does not match manifest project_id",
        ));
    }
    let preferences: GraphPreferences = if has_entry("data/graph-preferences.json") {
        let mut entry = archive
            .by_name("data/graph-preferences.json")
            .map_err(zip_err)?;
        serde_json::from_reader(&mut entry)
            .map_err(|e| SvError::invalid(format!("invalid package graph preferences: {e}")))?
    } else {
        GraphPreferences::default()
    };
    let mut memory_ids = HashSet::new();
    let mut attachment_ids = HashSet::new();
    let mut folders = HashSet::new();
    let mut counts = ProjectPackageCounts::default();
    stream_zip_json_array::<PackageMemory>(&mut archive, "data/memories.json", |m| {
        if !valid_logical_id(&m.id) || !memory_ids.insert(m.id.clone()) {
            return Err(SvError::invalid(
                "package contains an invalid or duplicate memory id",
            ));
        }
        if let Some(pid) = &m.project_id {
            if !pid.is_empty() && pid != &project.id {
                return Err(SvError::invalid(
                    "package memory is assigned to a different project",
                ));
            }
        }
        if !m.folder.is_empty() {
            folders.insert(m.folder.clone());
        }
        counts.memories += 1;
        counts.versions += m.versions.len();
        for a in &m.attachments {
            if !valid_logical_id(&a.id) || !attachment_ids.insert(a.id.clone()) {
                return Err(SvError::invalid(
                    "package contains an invalid or duplicate attachment id",
                ));
            }
            let expected_path = format!("attachments/{}", a.id);
            if a.path != expected_path {
                return Err(SvError::invalid(format!(
                    "attachment path does not match its id: {}",
                    a.id
                )));
            }
            let Some(fref) = file_map.get(a.path.as_str()).copied() else {
                return Err(SvError::invalid(format!(
                    "attachment data is missing from package: {}",
                    a.id
                )));
            };
            if a.size < 0
                || a.size as u64 != fref.size
                || a.sha256.to_lowercase() != fref.sha256.to_lowercase()
            {
                return Err(SvError::invalid(format!(
                    "attachment metadata does not match package payload: {}",
                    a.id
                )));
            }
        }
        Ok(())
    })?;
    counts.attachments = attachment_ids.len();
    counts.folders = folders.len();
    let mut relationship_ids = HashSet::new();
    if has_entry("data/relationships.json") {
        stream_zip_json_array::<PackageRelationship>(
            &mut archive,
            "data/relationships.json",
            |r| {
                if r.from_id == r.to_id
                    || !memory_ids.contains(&r.from_id)
                    || !memory_ids.contains(&r.to_id)
                {
                    return Err(SvError::invalid(
                        "package relationship references missing or invalid memory ids",
                    ));
                }
                if !r.id.is_empty() && !relationship_ids.insert(r.id.clone()) {
                    return Err(SvError::invalid(
                        "package contains a duplicate relationship id",
                    ));
                }
                counts.relationships += 1;
                Ok(())
            },
        )?;
    }
    // Validate optional data/graph.json if present (snapshot format sanity)
    // without materializing a potentially large snapshot.
    if has_entry("data/graph.json") {
        let entry = archive.by_name("data/graph.json").map_err(zip_err)?;
        let _: serde::de::IgnoredAny = serde_json::from_reader(BufReader::new(entry))
            .map_err(|e| SvError::invalid(format!("invalid package graph snapshot: {e}")))?;
    }
    Ok(ParsedSecretVaultPackage {
        manifest: manifest.clone(),
        project,
        memory_ids,
        attachment_ids,
        relationship_ids,
        counts,
        preferences,
        unsupported_files: Vec::new(),
    })
}

fn classify_extension(ext: &str) -> &'static str {
    match ext {
        "md" | "markdown" | "mdown" | "mkd" | "txt" | "text" | "rst" | "csv" | "tsv" | "json"
        | "jsonl" | "yaml" | "yml" | "xml" | "html" | "htm" | "log" | "ini" | "toml" | "org" => {
            "text"
        }
        "pdf" => "pdf",
        "docx" => "docx",
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "heic" | "heif" | "svg" | "avif" => {
            "image"
        }
        _ => "unsupported",
    }
}

fn extension_of(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.rsplit_once('.')
        .map(|(_, e)| e.to_lowercase())
        .unwrap_or_default()
}

fn mime_for_extension(ext: &str) -> &'static str {
    match ext {
        "md" | "markdown" | "mdown" | "mkd" => "text/markdown",
        "txt" | "text" => "text/plain",
        "pdf" => "application/pdf",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "heic" | "heif" => "image/heic",
        "svg" => "image/svg+xml",
        "avif" => "image/avif",
        "json" => "application/json",
        "html" | "htm" => "text/html",
        _ => "application/octet-stream",
    }
}

fn file_stem(name: &str) -> String {
    let base = name.rsplit('/').next().unwrap_or(name);
    base.rsplit_once('.')
        .map(|(s, _)| s)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(base)
        .to_string()
}

fn inspect_generic_entries(
    entries: &[ZipEntryMeta],
    source_filename: &str,
) -> (String, ProjectPackageCounts, Vec<String>, Vec<String>) {
    let mut memory_count = 0usize;
    let mut attachment_count = 0usize;
    let mut folders: HashSet<String> = HashSet::new();
    let mut unsupported = Vec::new();
    let mut warnings = Vec::new();
    let mut skipped_dirs = 0usize;
    for e in entries {
        if e.is_dir {
            continue;
        }
        if e.name == "__MACOSX/" || e.name.starts_with("__MACOSX/") {
            skipped_dirs += 1;
            continue;
        }
        if e.name.rsplit('/').next() == Some(".DS_Store") {
            skipped_dirs += 1;
            continue;
        }
        memory_count += 1;
        let ext = extension_of(&e.name);
        let kind = classify_extension(&ext);
        if kind != "text" {
            attachment_count += 1;
        }
        if kind == "unsupported" {
            unsupported.push(e.name.clone());
        }
        if let Some((folder, _)) = e.name.rsplit_once('/') {
            if !folder.is_empty() {
                let mut parts: Vec<String> = Vec::new();
                for seg in folder.split('/') {
                    let clean = tokenize::sanitize_text(seg, usize::MAX);
                    let clean = clean.trim();
                    if !clean.is_empty() {
                        parts.push(clean.to_string());
                    }
                }
                if !parts.is_empty() {
                    folders.insert(parts.join("/"));
                }
            }
        }
    }
    if skipped_dirs > 0 {
        warnings.push(format!(
            "{skipped_dirs} operating-system metadata item(s) will be ignored"
        ));
    }
    if memory_count == 0 {
        warnings.push("archive contains no importable files".into());
    }
    let name = sanitize_project_name(&file_stem(source_filename));
    (
        name,
        ProjectPackageCounts {
            memories: memory_count,
            attachments: attachment_count,
            relationships: 0,
            folders: folders.len(),
            versions: 0,
        },
        unsupported,
        warnings,
    )
}

impl Vault {
    fn package_conflicts(
        &self,
        conn: &rusqlite::Connection,
        project_id: &str,
        project_name: &str,
    ) -> Result<(bool, bool)> {
        let id_conflict: bool = if project_id.is_empty() {
            false
        } else {
            conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM projects WHERE id=?1)",
                [project_id],
                |r| r.get(0),
            )?
        };
        let name_conflict = self
            .find_project_id_by_name_conn(conn, project_name)?
            .is_some();
        Ok((id_conflict, name_conflict))
    }

    pub fn inspect_project_package(
        &self,
        path: &Path,
        source_filename: Option<&str>,
    ) -> Result<ProjectPackagePreview> {
        let filename = source_filename
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| {
                path.file_name()
                    .and_then(|s| s.to_str())
                    .map(str::to_string)
            })
            .unwrap_or_else(|| "archive.zip".into());
        let entries = scan_zip(path, true)?;
        let manifest = open_package_manifest(path)?;
        if let Some(manifest) = manifest {
            if manifest.format_version > PACKAGE_FORMAT_VERSION {
                let conn = self
                    .conn
                    .lock()
                    .map_err(|_| SvError::storage("database lock poisoned"))?;
                let (id_conflict, name_conflict) =
                    self.package_conflicts(&conn, &manifest.project_id, "")?;
                return Ok(ProjectPackagePreview {
                    is_secretvault_package: true,
                    supported: false,
                    package_id: manifest.package_id,
                    format_version: manifest.format_version,
                    app_version: manifest.app_version,
                    exported_at: manifest.exported_at,
                    project_id: manifest.project_id,
                    name: String::new(),
                    description: String::new(),
                    color: default_color(),
                    counts: manifest.counts,
                    id_conflict,
                    name_conflict,
                    unsupported_files: Vec::new(),
                    warnings: vec![format!(
                        "Package format v{} is newer than supported v{}",
                        manifest.format_version, PACKAGE_FORMAT_VERSION
                    )],
                    source_filename: filename,
                });
            }
            let parsed = parse_secretvault_package(path, &manifest, &entries)?;
            let conn = self
                .conn
                .lock()
                .map_err(|_| SvError::storage("database lock poisoned"))?;
            let (id_conflict, name_conflict) = self.package_conflicts(
                &conn,
                &parsed.project.id,
                &sanitize_project_name(&parsed.project.name),
            )?;
            return Ok(ProjectPackagePreview {
                is_secretvault_package: true,
                supported: true,
                package_id: parsed.manifest.package_id,
                format_version: parsed.manifest.format_version,
                app_version: parsed.manifest.app_version,
                exported_at: parsed.manifest.exported_at,
                project_id: parsed.project.id,
                name: parsed.project.name,
                description: parsed.project.description,
                color: parsed.project.color,
                counts: parsed.counts.clone(),
                id_conflict,
                name_conflict,
                unsupported_files: parsed.unsupported_files,
                warnings: Vec::new(),
                source_filename: filename,
            });
        }
        let (name, counts, unsupported, warnings) = inspect_generic_entries(&entries, &filename);
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let name_conflict = self.find_project_id_by_name_conn(&conn, &name)?.is_some();
        Ok(ProjectPackagePreview {
            is_secretvault_package: false,
            supported: true,
            package_id: String::new(),
            format_version: 0,
            app_version: String::new(),
            exported_at: 0,
            project_id: String::new(),
            name,
            description: String::new(),
            color: default_color(),
            counts,
            id_conflict: false,
            name_conflict,
            unsupported_files: unsupported,
            warnings,
            source_filename: filename,
        })
    }

    pub fn import_project_package(
        &self,
        path: &Path,
        opts: &ProjectImportOptions,
    ) -> Result<ProjectImportResult> {
        self.import_project_package_with_op(path, opts, None)
    }

    pub fn import_project_package_with_op(
        &self,
        path: &Path,
        opts: &ProjectImportOptions,
        op: Option<&OperationGuard>,
    ) -> Result<ProjectImportResult> {
        let mode = conflict_mode(opts)?;
        if let Some(op) = op {
            op.set_stage("scanning", "Validating archive safety and checksums");
        }
        check_cancel(op, opts.cancel_file.as_deref())?;
        let filename = opts
            .source_filename
            .clone()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                path.file_name()
                    .and_then(|s| s.to_str())
                    .map(str::to_string)
            })
            .unwrap_or_else(|| "archive.zip".into());
        let entries = scan_zip(path, true)?;
        let manifest = open_package_manifest(path)?;
        if let Some(manifest) = manifest {
            self.import_secretvault_package(path, &manifest, &entries, opts, &mode, &filename, op)
        } else {
            self.import_generic_archive(path, &entries, opts, &mode, &filename, op)
        }
    }
}

// ---------------- SecretVault package import ----------------

impl Vault {
    #[allow(clippy::too_many_arguments)]
    fn import_secretvault_package(
        &self,
        path: &Path,
        manifest: &PackageManifest,
        entries: &[ZipEntryMeta],
        opts: &ProjectImportOptions,
        mode: &str,
        filename: &str,
        op: Option<&OperationGuard>,
    ) -> Result<ProjectImportResult> {
        if let Some(op) = op {
            op.set_stage("validating", "Validating package manifest and records");
        }
        check_cancel(op, opts.cancel_file.as_deref())?;
        let parsed = parse_secretvault_package(path, manifest, entries)?;
        check_cancel(op, opts.cancel_file.as_deref())?;
        let desired_name_raw = opts
            .name
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&parsed.project.name);
        let desired_name = sanitize_project_name(desired_name_raw);
        let desired_desc = opts
            .description
            .as_deref()
            .map(|s| tokenize::sanitize_text(s.trim(), usize::MAX))
            .unwrap_or_else(|| {
                tokenize::sanitize_text(parsed.project.description.trim(), usize::MAX)
            });
        let desired_color = opts
            .color
            .as_deref()
            .map(validate_color)
            .transpose()?
            .unwrap_or_else(|| {
                validate_color(&parsed.project.color).unwrap_or_else(|_| default_color())
            });

        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let project_exists: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM projects WHERE id=?1)",
            [&parsed.project.id],
            |r| r.get(0),
        )?;
        let name_conflict = self
            .find_project_id_by_name_conn(&conn, &desired_name)?
            .is_some();
        // Detect lower-level ID collisions even if the project id itself is free.
        let mut id_collision = false;
        {
            let mut mstmt = conn.prepare("SELECT EXISTS(SELECT 1 FROM memories WHERE id=?1)")?;
            for id in &parsed.memory_ids {
                if mstmt.query_row([id], |r| r.get::<_, bool>(0))? {
                    id_collision = true;
                    break;
                }
            }
            if !id_collision {
                let mut astmt =
                    conn.prepare("SELECT EXISTS(SELECT 1 FROM attachments WHERE id=?1)")?;
                for id in &parsed.attachment_ids {
                    if astmt.query_row([id], |r| r.get::<_, bool>(0))? {
                        id_collision = true;
                        break;
                    }
                }
            }
            if !id_collision {
                let mut rstmt =
                    conn.prepare("SELECT EXISTS(SELECT 1 FROM relationships WHERE id=?1)")?;
                for id in &parsed.relationship_ids {
                    if rstmt.query_row([id], |r| r.get::<_, bool>(0))? {
                        id_collision = true;
                        break;
                    }
                }
            }
        }
        let conflicts = project_exists || name_conflict || id_collision;
        if conflicts && mode == "cancel" {
            return Err(SvError::conflict(
                "a project with the same id or name already exists; choose separate copy or cancel",
            )
            .with_details(serde_json::json!({
                "id_conflict": project_exists || id_collision,
                "name_conflict": name_conflict,
                "project_id": parsed.project.id,
                "name": desired_name,
            })));
        }
        let remap = conflicts;
        let target_project_id = if remap {
            new_id()
        } else {
            parsed.project.id.clone()
        };
        let target_name = if name_conflict || remap {
            unique_project_name(self, &conn, &desired_name)?
        } else {
            desired_name.clone()
        };
        let memory_id_map: HashMap<String, String> = parsed
            .memory_ids
            .iter()
            .map(|id| (id.clone(), if remap { new_id() } else { id.clone() }))
            .collect();
        let attachment_id_map: HashMap<String, String> = parsed
            .attachment_ids
            .iter()
            .map(|id| (id.clone(), if remap { new_id() } else { id.clone() }))
            .collect();
        check_cancel(op, opts.cancel_file.as_deref())?;
        let tx = conn.unchecked_transaction()?;
        let mut written_storage: Vec<String> = Vec::new();
        let state: Result<(usize, usize, usize, Vec<String>)> = (|| {
            let now = now_ms();
            let created_at = clamp_ts(parsed.project.created_at, 0, 4_102_444_800_000);
            let updated_at = clamp_ts(
                parsed.project.updated_at.max(created_at),
                created_at,
                4_102_444_800_000,
            );
            tx.execute(
                "INSERT INTO projects(id,name_enc,description_enc,color,created_at,updated_at,archived,revision)
                 VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
                params![
                    target_project_id,
                    self.enc(&target_name)?,
                    self.enc(&desired_desc)?,
                    desired_color,
                    created_at,
                    updated_at,
                    parsed.project.archived as i64,
                    parsed.project.revision.max(1)
                ],
            )?;
            let mut attachments_imported = 0usize;
            let mut imported_bytes: u64 = 0;
            let total_memories = parsed.counts.memories as u64;
            let mut folders: HashSet<String> = HashSet::new();
            if let Some(op) = op {
                op.set_stage("restoring", "Restoring encrypted memories and files");
                op.set_progress(0, total_memories);
                op.set_bytes(0, None);
            }
            let mem_file = File::open(path).map_err(SvError::io)?;
            let mut mem_archive = ZipArchive::new(mem_file).map_err(zip_err)?;
            // A second ZIP reader lets the memory stream stay open while
            // attachment blobs are read record by record from the same file.
            let att_file = File::open(path).map_err(SvError::io)?;
            let mut attachment_archive = ZipArchive::new(att_file).map_err(zip_err)?;
            let mut idx = 0usize;
            stream_zip_json_array::<PackageMemory>(&mut mem_archive, "data/memories.json", |m| {
                check_cancel(op, opts.cancel_file.as_deref())?;
                if let Some(op) = op {
                    op.set_progress(idx as u64, total_memories);
                }
                let old_mid = &m.id;
                let new_mid = memory_id_map
                    .get(old_mid)
                    .cloned()
                    .unwrap_or_else(|| old_mid.clone());
                let title_raw = tokenize::sanitize_text(m.title.trim(), MAX_TITLE_CHARS);
                if title_raw.is_empty() {
                    return Err(SvError::invalid(format!(
                        "package memory {idx} has an empty title"
                    )));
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
                let status = if MEMORY_STATUSES.contains(&m.status.as_str()) {
                    m.status.clone()
                } else {
                    "active".into()
                };
                let sensitivity = if SENSITIVITIES.contains(&m.sensitivity.as_str()) {
                    m.sensitivity.clone()
                } else {
                    "normal".into()
                };
                let content = tokenize::sanitize_text(&m.content, MAX_CONTENT_CHARS);
                let summary = if m.summary.trim().is_empty() {
                    processing::extract_summary(&content, 260)
                } else {
                    tokenize::sanitize_text(&m.summary, MAX_SUMMARY_CHARS)
                };
                let source_type = if m.source_type.trim().is_empty() {
                    "import".into()
                } else {
                    tokenize::sanitize_text(&m.source_type, usize::MAX)
                };
                let source_ref = tokenize::sanitize_text(&m.source_ref, MAX_SOURCE_REF_CHARS);
                let folder = normalize_folder(&m.folder).unwrap_or_default();
                if !folder.is_empty() {
                    folders.insert(folder.clone());
                }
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
                let ca = clamp_ts(m.created_at, 0, 4_102_444_800_000);
                let ua = clamp_ts(m.updated_at.max(ca), ca, 4_102_444_800_000);
                self.insert_memory_record_conn(
                    &tx,
                    &new_mid,
                    &kind,
                    &layer,
                    &title_raw,
                    &content,
                    &summary,
                    &source_type,
                    &source_ref,
                    &folder,
                    Some(&target_project_id),
                    &status,
                    &sensitivity,
                    m.locked,
                    m.pinned,
                    importance,
                    confidence,
                    &tags,
                    &entities,
                    ca,
                    ua,
                    m.revision.max(1),
                )?;
                if let Some(deleted_at) = m.deleted_at {
                    tx.execute(
                        "UPDATE memories SET deleted_at=?1 WHERE id=?2",
                        params![clamp_ts(deleted_at, 0, 4_102_444_800_000), new_mid],
                    )?;
                }
                for v in &m.versions {
                    let vt = tokenize::sanitize_text(&v.title, MAX_TITLE_CHARS);
                    let vc = tokenize::sanitize_text(&v.content, MAX_CONTENT_CHARS);
                    let vs = tokenize::sanitize_text(&v.summary, MAX_SUMMARY_CHARS);
                    let by = tokenize::sanitize_text(&v.changed_by, usize::MAX);
                    let reason = tokenize::sanitize_text(&v.change_reason, usize::MAX);
                    tx.execute(
                        "INSERT INTO memory_versions(memory_id,revision,title_enc,content_enc,summary_enc,changed_by,change_reason,created_at)
                         VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
                        params![
                            new_mid,
                            v.revision.max(1),
                            self.enc(&vt)?,
                            self.enc(&vc)?,
                            self.enc(&vs)?,
                            if by.is_empty() { "import" } else { &by },
                            if reason.is_empty() { "import" } else { &reason },
                            clamp_ts(v.created_at, 0, 4_102_444_800_000)
                        ],
                    )?;
                }
                for a in &m.attachments {
                    check_cancel(op, opts.cancel_file.as_deref())?;
                    let new_aid = attachment_id_map
                        .get(&a.id)
                        .cloned()
                        .unwrap_or_else(|| a.id.clone());
                    let mut entry = attachment_archive.by_name(&a.path).map_err(zip_err)?;
                    let expected_size = u64::try_from(a.size)
                        .map_err(|_| SvError::invalid("attachment size is invalid"))?;
                    self.add_attachment_reader_with_id_checked_conn(
                        &tx,
                        &new_aid,
                        &new_mid,
                        &a.filename,
                        &a.mime,
                        &mut entry,
                        Some(expected_size),
                        Some(expected_size),
                        Some(&a.sha256),
                        clamp_ts(a.created_at, 0, 4_102_444_800_000),
                        "import",
                        &mut written_storage,
                        op,
                    )?;
                    drop(entry);
                    attachments_imported += 1;
                    imported_bytes = imported_bytes.saturating_add(expected_size);
                    if let Some(op) = op {
                        op.set_bytes(imported_bytes, None);
                    }
                }
                idx += 1;
                Ok(())
            })?;
            if let Some(op) = op {
                op.set_progress(total_memories, total_memories);
                op.set_stage("relationships", "Restoring relationships");
            }
            let mut relationships_imported = 0usize;
            let rel_file = File::open(path).map_err(SvError::io)?;
            let mut rel_archive = ZipArchive::new(rel_file).map_err(zip_err)?;
            if rel_archive.by_name("data/relationships.json").is_ok() {
                stream_zip_json_array::<PackageRelationship>(
                    &mut rel_archive,
                    "data/relationships.json",
                    |r| {
                        check_cancel(op, opts.cancel_file.as_deref())?;
                        let from = memory_id_map
                            .get(&r.from_id)
                            .cloned()
                            .ok_or_else(|| SvError::invalid("invalid relationship source"))?;
                        let to = memory_id_map
                            .get(&r.to_id)
                            .cloned()
                            .ok_or_else(|| SvError::invalid("invalid relationship target"))?;
                        if from == to {
                            return Ok(());
                        }
                        let relation: String = r
                            .relation
                            .trim()
                            .to_lowercase()
                            .chars()
                            .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
                            .collect();
                        if relation.len() < 2 {
                            return Err(SvError::invalid(
                                "package contains an invalid relationship name",
                            ));
                        }
                        let origin = match r.origin.as_str() {
                            "user" | "ai" | "inference" | "extraction" | "import" => {
                                r.origin.clone()
                            }
                            _ => "import".to_string(),
                        };
                        let confidence = if r.confidence.is_finite() {
                            r.confidence.clamp(0.0, 1.0)
                        } else {
                            0.5
                        };
                        let new_rid = if remap || !valid_logical_id(&r.id) {
                            new_id()
                        } else {
                            r.id.clone()
                        };
                        tx.execute(
                            "INSERT INTO relationships(id,from_id,to_id,relation,confidence,confirmed,origin,evidence_enc,created_at,project_id)
                             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
                            params![
                                new_rid,
                                from,
                                to,
                                relation,
                                confidence,
                                r.confirmed as i64,
                                origin,
                                self.enc(&tokenize::sanitize_text(&r.evidence, usize::MAX))?,
                                clamp_ts(r.created_at, 0, 4_102_444_800_000),
                                target_project_id
                            ],
                        )?;
                        relationships_imported += 1;
                        Ok(())
                    },
                )?;
            }
            // Restore project graph preferences (validated through the same
            // normalizer used by the live API).
            let prefs_clean = crate::graph::normalize_preferences_for_store(&parsed.preferences)
                .unwrap_or_default();
            tx.execute(
                "INSERT INTO graph_preferences(project_id,prefs_enc,updated_at) VALUES(?1,?2,?3)
                 ON CONFLICT(project_id) DO UPDATE SET prefs_enc=excluded.prefs_enc,updated_at=excluded.updated_at",
                params![target_project_id, self.enc(&serde_json::to_string(&prefs_clean)?)?, now],
            )?;
            self.audit_conn(
                &tx,
                "import",
                "project.import",
                "project",
                &target_project_id,
                &format!(
                    "package={};memories={};attachments={};relationships={};remapped={}",
                    manifest.package_id, idx, attachments_imported, relationships_imported, remap
                ),
            )?;
            let memory_count = idx;
            let mut folder_list: Vec<String> = folders.into_iter().collect();
            folder_list.sort();
            Ok((
                memory_count,
                attachments_imported,
                relationships_imported,
                folder_list,
            ))
        })();
        let outcome = match state {
            Ok(v) => {
                if let Err(e) = tx.commit() {
                    for storage in &written_storage {
                        let _ = fs::remove_file(self.attachments_dir.join(storage));
                    }
                    return Err(e.into());
                }
                v
            }
            Err(e) => {
                drop(tx);
                for storage in &written_storage {
                    let _ = fs::remove_file(self.attachments_dir.join(storage));
                }
                return Err(e);
            }
        };
        drop(conn);
        let project = self
            .list_projects()?
            .into_iter()
            .find(|p| p.id == target_project_id)
            .ok_or_else(|| SvError::not_found("project"))?;
        Ok(ProjectImportResult {
            project,
            package_id: manifest.package_id.clone(),
            memories_imported: outcome.0,
            attachments_imported: outcome.1,
            relationships_imported: outcome.2,
            folders: outcome.3,
            unsupported_files: parsed.unsupported_files,
            warnings: Vec::new(),
            remapped_ids: remap,
            source_filename: filename.to_string(),
        })
    }
}

// ---------------- Generic ZIP import ----------------

fn extract_pdf_text(bytes: &[u8]) -> String {
    if bytes.len() < 5 || !bytes.starts_with(b"%PDF-") {
        return String::new();
    }
    let mut out = String::new();
    let mut pos = 0usize;
    while out.chars().count() < 1_000_000 {
        let Some(rel) = find_subslice(&bytes[pos..], b"stream") else {
            break;
        };
        let stream_kw = pos + rel;
        let dict_start = bytes[..stream_kw]
            .iter()
            .rposition(|b| *b == b'<')
            .unwrap_or(stream_kw.saturating_sub(512));
        let dict = &bytes[dict_start..stream_kw];
        let mut start = stream_kw + 6;
        if start < bytes.len() && bytes[start] == b'\r' {
            start += 1;
        }
        if start < bytes.len() && bytes[start] == b'\n' {
            start += 1;
        }
        let Some(end_rel) = find_subslice(&bytes[start..], b"endstream") else {
            break;
        };
        let end = start + end_rel;
        let raw = &bytes[start..end];
        let data: Vec<u8> = if dict.windows(11).any(|w| w == b"FlateDecode") {
            let mut decoder = ZlibDecoder::new(Cursor::new(raw));
            let mut decoded = Vec::new();
            if decoder
                .by_ref()
                .take(4 * 1024 * 1024)
                .read_to_end(&mut decoded)
                .is_err()
            {
                raw.to_vec()
            } else {
                decoded
            }
        } else {
            raw.to_vec()
        };
        if data.windows(2).any(|w| w == b"BT") || data.windows(2).any(|w| w == b"Tj") {
            extract_pdf_literal_strings(&data, &mut out);
        }
        pos = (end + 9).min(bytes.len());
        if pos >= bytes.len() {
            break;
        }
    }
    while out.contains("  ") {
        out = out.replace("  ", " ");
    }
    out.trim().chars().take(MAX_CONTENT_CHARS).collect()
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn extract_pdf_literal_strings(data: &[u8], out: &mut String) {
    let mut i = 0usize;
    while i < data.len() {
        if data[i] == b'(' {
            i += 1;
            let mut depth = 1i32;
            let mut text = String::new();
            while i < data.len() && depth > 0 {
                match data[i] {
                    b'\\' => {
                        i += 1;
                        if i >= data.len() {
                            break;
                        }
                        let c = data[i];
                        match c {
                            b'n' => text.push('\n'),
                            b'r' => text.push('\r'),
                            b't' => text.push('\t'),
                            b'(' | b')' | b'\\' => text.push(c as char),
                            b'0'..=b'7' => {
                                let mut val = 0u32;
                                let mut n = 0;
                                while i < data.len() && n < 3 && (b'0'..=b'7').contains(&data[i]) {
                                    val = val * 8 + (data[i] - b'0') as u32;
                                    i += 1;
                                    n += 1;
                                }
                                i = i.saturating_sub(1);
                                if let Some(ch) = char::from_u32(val) {
                                    text.push(ch);
                                }
                            }
                            _ => {}
                        }
                        i += 1;
                    }
                    b'(' => {
                        depth += 1;
                        text.push('(');
                        i += 1;
                    }
                    b')' => {
                        depth -= 1;
                        if depth > 0 {
                            text.push(')');
                        }
                        i += 1;
                    }
                    b'\r' | b'\n' => {
                        text.push(' ');
                        i += 1;
                    }
                    c => {
                        if c >= 0x20 || c == b'\t' {
                            text.push(c as char);
                        }
                        i += 1;
                    }
                }
            }
            if !text.trim().is_empty() && text.chars().filter(|c| c.is_alphanumeric()).count() >= 1
            {
                out.push_str(&text);
                out.push(' ');
            }
            if out.chars().count() > 1_000_000 {
                return;
            }
        } else {
            i += 1;
        }
    }
}

fn extract_docx_text(bytes: &[u8]) -> String {
    let mut archive = match ZipArchive::new(Cursor::new(bytes)) {
        Ok(a) => a,
        Err(_) => return String::new(),
    };
    let mut names: Vec<String> = Vec::new();
    for i in 0..archive.len() {
        if let Ok(entry) = archive.by_index(i) {
            if let Ok(name) = entry.name() {
                if name == "word/document.xml" {
                    names.insert(0, name.into_owned());
                } else if name.starts_with("word/header") || name.starts_with("word/footer") {
                    names.push(name.into_owned());
                }
            }
        }
    }
    let mut out = String::new();
    for name in names {
        let Ok(mut entry) = archive.by_name(&name) else {
            continue;
        };
        let mut xml = String::new();
        if entry
            .by_ref()
            .take(8 * 1024 * 1024)
            .read_to_string(&mut xml)
            .is_err()
        {
            continue;
        }
        let mut rest = xml.as_str();
        while let Some(t_start) = rest.find("<w:t") {
            let after = &rest[t_start..];
            let Some(open_end) = after.find('>') else {
                break;
            };
            let content_start = t_start + open_end + 1;
            let after_content = &rest[content_start..];
            let Some(close) = after_content.find("</w:t>") else {
                break;
            };
            let raw = &after_content[..close];
            out.push_str(&decode_xml_entities(raw));
            rest = &after_content[close + 6..];
        }
        out.push('\n');
        if out.chars().count() > 1_000_000 {
            break;
        }
    }
    let mut cleaned = String::new();
    for ch in out.chars() {
        if ch == '\n' || ch == '\t' || !ch.is_control() {
            cleaned.push(ch);
        }
    }
    cleaned.trim().chars().take(MAX_CONTENT_CHARS).collect()
}

fn decode_xml_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#x9;", "\t")
        .replace("&#xA;", "\n")
}

fn decode_text_bytes(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    let text = String::from_utf8_lossy(bytes);
    tokenize::sanitize_text(&text, MAX_CONTENT_CHARS)
}

fn sanitize_archive_folder(path: &str) -> String {
    match path.rsplit_once('/') {
        Some((parent, _)) if !parent.is_empty() => normalize_folder(parent).unwrap_or_default(),
        _ => String::new(),
    }
}

fn resolve_relative_archive_path(source_path: &str, target: &str) -> Option<String> {
    let mut target = target.trim();
    if let Some(rest) = target.strip_prefix('<') {
        target = rest.split('>').next()?;
    }
    target = target.split('#').next().unwrap_or(target);
    target = target.split('?').next().unwrap_or(target);
    let target = target.trim();
    if target.is_empty() {
        return None;
    }
    let lower = target.to_lowercase();
    if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("mailto:")
        || lower.starts_with("data:")
        || lower.starts_with("javascript:")
    {
        return None;
    }
    let decoded = target.replace("%20", " ");
    let mut parts: Vec<String> = source_path
        .rsplit_once('/')
        .map(|(parent, _)| parent.split('/').map(str::to_string).collect())
        .unwrap_or_default();
    for seg in decoded.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            other => parts.push(other.to_string()),
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}

fn extract_note_links(content: &str, path: &str) -> Vec<String> {
    let mut targets = Vec::new();
    let mut rest = content;
    while let Some(start) = rest.find("[[") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("]]") else {
            break;
        };
        let raw = &after[..end];
        let target = raw
            .split('|')
            .next()
            .unwrap_or(raw)
            .split('#')
            .next()
            .unwrap_or(raw);
        let target = target.trim();
        if !target.is_empty() {
            targets.push(format!("wiki:{target}"));
        }
        rest = &after[end + 2..];
    }
    // Markdown inline links [label](target)
    let mut rest = content;
    while let Some(open) = rest.find("](") {
        let after = &rest[open + 2..];
        let Some(close) = after.find(')') else {
            break;
        };
        let raw = after[..close].trim();
        if let Some(resolved) = resolve_relative_archive_path(path, raw) {
            targets.push(format!("path:{resolved}"));
        }
        rest = &after[close + 1..];
    }
    targets
}

fn read_entry_prefix(
    archive: &mut ZipArchive<File>,
    index: usize,
    limit: u64,
) -> Result<(Vec<u8>, bool)> {
    let entry = archive.by_index(index).map_err(zip_err)?;
    let mut buf = Vec::new();
    let mut take = entry.take(limit.saturating_add(1));
    take.read_to_end(&mut buf).map_err(zip_err)?;
    let truncated = buf.len() as u64 > limit;
    if truncated {
        buf.truncate(limit as usize);
    }
    Ok((buf, truncated))
}

impl Vault {
    fn import_generic_archive(
        &self,
        path: &Path,
        entries: &[ZipEntryMeta],
        opts: &ProjectImportOptions,
        mode: &str,
        filename: &str,
        op: Option<&OperationGuard>,
    ) -> Result<ProjectImportResult> {
        let (default_name, counts, unsupported, warnings) =
            inspect_generic_entries(entries, filename);
        let desired_name = opts
            .name
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(sanitize_project_name)
            .unwrap_or(default_name);
        if counts.memories == 0 {
            return Err(SvError::invalid("archive contains no importable files"));
        }
        let desired_desc = opts
            .description
            .as_deref()
            .map(|s| tokenize::sanitize_text(s.trim(), usize::MAX))
            .unwrap_or_else(|| format!("Imported from {}", sanitize_project_name(filename)));
        let color = opts
            .color
            .as_deref()
            .map(validate_color)
            .transpose()?
            .unwrap_or_else(default_color);
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let name_conflict = self
            .find_project_id_by_name_conn(&conn, &desired_name)?
            .is_some();
        if name_conflict && mode == "cancel" {
            return Err(SvError::conflict(
                "a project with that name already exists; choose separate copy or cancel",
            )
            .with_details(serde_json::json!({"name": desired_name})));
        }
        let target_name = if name_conflict {
            unique_project_name(self, &conn, &desired_name)?
        } else {
            desired_name.clone()
        };
        let file = File::open(path).map_err(SvError::io)?;
        let mut archive = ZipArchive::new(file).map_err(zip_err)?;
        let tx = conn.unchecked_transaction()?;
        let mut written_storage: Vec<String> = Vec::new();
        let result: Result<GenericImportOutcome> = (|| {
            let project = self.insert_project_conn(&tx, &target_name, &desired_desc, &color)?;
            let now = now_ms();
            let mut memory_ids: HashSet<String> = HashSet::new();
            let mut memory_count = 0usize;
            let mut attachment_count = 0usize;
            let mut folders: HashSet<String> = HashSet::new();
            let mut unsupported_files = unsupported;
            let mut path_to_memory: HashMap<String, String> = HashMap::new();
            let mut title_to_memory: HashMap<String, String> = HashMap::new();
            let mut stem_to_memory: HashMap<String, String> = HashMap::new();
            let mut pending_links: Vec<(String, String, String)> = Vec::new();
            let mut memory_folders: HashMap<String, String> = HashMap::new();
            let mut merged_warnings = warnings;
            let importable_total = entries
                .iter()
                .filter(|e| {
                    !e.is_dir
                        && !(e.name.starts_with("__MACOSX/")
                            || e.name.rsplit('/').next() == Some(".DS_Store"))
                })
                .count() as u64;
            let mut processed_entries: u64 = 0;
            let mut processed_bytes: u64 = 0;
            if let Some(op) = op {
                op.set_stage("importing", "Encrypting archive files");
                op.set_progress(0, importable_total);
                op.set_bytes(0, None);
            }

            for meta in entries {
                if meta.is_dir {
                    continue;
                }
                if meta.name.starts_with("__MACOSX/")
                    || meta.name.rsplit('/').next() == Some(".DS_Store")
                {
                    continue;
                }
                check_cancel(op, opts.cancel_file.as_deref())?;
                let ext = extension_of(&meta.name);
                let kind_class = classify_extension(&ext);
                let filename_only = meta
                    .name
                    .rsplit('/')
                    .next()
                    .unwrap_or(&meta.name)
                    .to_string();
                let clean_filename = Self::clean_filename(&filename_only);
                let folder = sanitize_archive_folder(&meta.name);
                if !folder.is_empty() {
                    folders.insert(folder.clone());
                }
                let title = tokenize::sanitize_text(&file_stem(&clean_filename), MAX_TITLE_CHARS);
                let title = if title.is_empty() {
                    clean_filename.clone()
                } else {
                    title
                };
                let mime = mime_for_extension(&ext);
                let needs_preview = matches!(kind_class, "text" | "pdf" | "docx");
                let (bytes, truncated) = if needs_preview {
                    read_entry_prefix(&mut archive, meta.index, GENERIC_PREVIEW_LIMIT_BYTES)?
                } else {
                    (Vec::new(), false)
                };
                let mut content: String;
                let memory_kind: String;
                let mut attach_original = false;
                let mut is_unsupported = false;
                match kind_class {
                    "text" => {
                        content = decode_text_bytes(&bytes);
                        if truncated {
                            content.push_str(
                                "\n\n[Text preview truncated for memory safety; the complete file is stored as an encrypted attachment.]",
                            );
                            attach_original = true;
                        }
                        memory_kind = if ext == "md" || ext == "markdown" || ext == "mdown" {
                            "document".into()
                        } else {
                            "note".into()
                        };
                    }
                    "pdf" => {
                        content = extract_pdf_text(&bytes);
                        if truncated {
                            content.push_str(
                                "\n\n[PDF preview truncated; the complete PDF is stored as an encrypted attachment.]",
                            );
                        }
                        if content.trim().is_empty() {
                            content = format!("PDF document attached: {clean_filename}");
                            if !truncated {
                                merged_warnings.push(format!(
                                    "No embedded text could be extracted from {}; the PDF is preserved as an attachment",
                                    meta.name
                                ));
                            }
                        }
                        memory_kind = "pdf".into();
                        attach_original = true;
                    }
                    "docx" => {
                        content = if truncated {
                            String::new()
                        } else {
                            extract_docx_text(&bytes)
                        };
                        if truncated {
                            content = format!(
                                "DOCX document attached (preview skipped for large file): {clean_filename}"
                            );
                        }
                        if content.trim().is_empty() {
                            content = format!("DOCX document attached: {clean_filename}");
                            if !truncated {
                                merged_warnings.push(format!(
                                    "No text could be extracted from {}; the DOCX file is preserved as an attachment",
                                    meta.name
                                ));
                            }
                        }
                        memory_kind = "document".into();
                        attach_original = true;
                    }
                    "image" => {
                        content = format!("Image: {clean_filename}");
                        memory_kind = "image".into();
                        attach_original = true;
                    }
                    _ => {
                        content = format!("Attached file: {clean_filename}");
                        memory_kind = "other".into();
                        attach_original = true;
                        is_unsupported = true;
                    }
                }
                if is_unsupported {
                    unsupported_files.push(meta.name.clone());
                }
                let content_for_processing = content.clone();
                let mid = new_id();
                let entities = processing::extract_entities(&content_for_processing);
                let tags = processing::extract_tags(&content_for_processing, &[]);
                let summary = processing::extract_summary(&content_for_processing, 260);
                let source_ref = tokenize::sanitize_text(&meta.name, MAX_SOURCE_REF_CHARS);
                self.insert_memory_record_conn(
                    &tx,
                    &mid,
                    &memory_kind,
                    "raw",
                    &title,
                    &content,
                    &summary,
                    "import",
                    &source_ref,
                    &folder,
                    Some(&project.id),
                    "active",
                    "normal",
                    false,
                    false,
                    0.5,
                    1.0,
                    &tags,
                    &entities,
                    now,
                    now,
                    1,
                )?;
                memory_ids.insert(mid.clone());
                memory_count += 1;
                path_to_memory.insert(meta.name.to_lowercase(), mid.clone());
                title_to_memory
                    .entry(title.to_lowercase())
                    .or_insert_with(|| mid.clone());
                stem_to_memory
                    .entry(file_stem(&clean_filename).to_lowercase())
                    .or_insert_with(|| mid.clone());
                if !folder.is_empty() {
                    memory_folders.insert(mid.clone(), folder.clone());
                }
                if kind_class == "text" {
                    for target in extract_note_links(&content_for_processing, &meta.name) {
                        pending_links.push((mid.clone(), meta.name.clone(), target));
                    }
                }
                if attach_original {
                    let aid = new_id();
                    let mut entry = archive.by_index(meta.index).map_err(zip_err)?;
                    self.add_attachment_reader_with_id_checked_conn(
                        &tx,
                        &aid,
                        &mid,
                        &clean_filename,
                        mime,
                        &mut entry,
                        Some(meta.size),
                        None,
                        None,
                        now,
                        "import",
                        &mut written_storage,
                        op,
                    )?;
                    drop(entry);
                    attachment_count += 1;
                }
                processed_entries += 1;
                processed_bytes = processed_bytes.saturating_add(meta.size);
                if let Some(op) = op {
                    op.set_progress(processed_entries, importable_total);
                    op.set_bytes(processed_bytes, None);
                }
            }
            // Resolve links between imported files.
            let mut relationships = 0usize;
            let mut seen_links: HashSet<(String, String)> = HashSet::new();
            for (from, source_path, target) in &pending_links {
                let resolved = if let Some(wiki) = target.strip_prefix("wiki:") {
                    let key = wiki.trim().to_lowercase();
                    path_to_memory
                        .get(&key)
                        .or_else(|| title_to_memory.get(&key))
                        .or_else(|| stem_to_memory.get(&key))
                        .cloned()
                } else if let Some(path_target) = target.strip_prefix("path:") {
                    let key = path_target.to_lowercase();
                    path_to_memory.get(&key).cloned().or_else(|| {
                        resolve_relative_archive_path(source_path, &key)
                            .and_then(|r| path_to_memory.get(&r.to_lowercase()).cloned())
                    })
                } else {
                    None
                };
                let Some(to) = resolved else { continue };
                if &to == from || !memory_ids.contains(&to) {
                    continue;
                }
                if !seen_links.insert((from.clone(), to.clone())) {
                    continue;
                }
                if self
                    .ensure_relationship_conn(
                        &tx,
                        from,
                        &to,
                        "links_to",
                        0.95,
                        true,
                        "import",
                        "Imported note link",
                    )?
                    .is_some()
                {
                    relationships += 1;
                }
            }
            // Connect files that live in the same folder so the imported
            // project has a navigable graph even without explicit links.
            let mut by_folder: BTreeMap<String, Vec<String>> = BTreeMap::new();
            for (mid, folder) in &memory_folders {
                by_folder
                    .entry(folder.clone())
                    .or_default()
                    .push(mid.clone());
            }
            for (_, ids) in by_folder {
                if ids.len() < 2 {
                    continue;
                }
                for pair in ids.windows(2) {
                    if seen_links.insert((pair[0].clone(), pair[1].clone()))
                        && self
                            .ensure_relationship_conn(
                                &tx,
                                &pair[0],
                                &pair[1],
                                "same_folder",
                                0.6,
                                false,
                                "inference",
                                "Files imported from the same archive folder",
                            )?
                            .is_some()
                    {
                        relationships += 1;
                    }
                }
            }
            if let Some(op) = op {
                op.set_progress(importable_total, importable_total);
                op.set_stage("finalizing", "Finalizing imported project");
            }
            let _ = &mut attachment_count;
            // Persist default graph preferences for the new project.
            let prefs = GraphPreferences::default();
            tx.execute(
                "INSERT INTO graph_preferences(project_id,prefs_enc,updated_at) VALUES(?1,?2,?3)
                 ON CONFLICT(project_id) DO UPDATE SET prefs_enc=excluded.prefs_enc,updated_at=excluded.updated_at",
                params![project.id, self.enc(&serde_json::to_string(&prefs)?)?, now],
            )?;
            self.audit_conn(
                &tx,
                "import",
                "project.import_archive",
                "project",
                &project.id,
                &format!(
                    "source={};memories={};attachments={};relationships={}",
                    sanitize_project_name(filename),
                    memory_count,
                    attachment_count,
                    relationships
                ),
            )?;
            // Deduplicate warnings and report unsupported files.
            if !unsupported_files.is_empty() {
                merged_warnings.push(format!(
                    "{} file(s) are preserved as encrypted attachments but cannot be previewed as text",
                    unsupported_files.len()
                ));
            }
            merged_warnings.sort();
            merged_warnings.dedup();
            unsupported_files.sort();
            let mut folder_list: Vec<String> = folders.into_iter().collect();
            folder_list.sort();
            Ok(GenericImportOutcome {
                project,
                memory_count,
                attachment_count,
                relationships,
                folder_list,
                unsupported_files,
                warnings: merged_warnings,
            })
        })();
        let outcome = match result {
            Ok(v) => {
                if let Err(e) = tx.commit() {
                    for storage in &written_storage {
                        let _ = fs::remove_file(self.attachments_dir.join(storage));
                    }
                    return Err(e.into());
                }
                v
            }
            Err(e) => {
                drop(tx);
                for storage in &written_storage {
                    let _ = fs::remove_file(self.attachments_dir.join(storage));
                }
                return Err(e);
            }
        };
        drop(conn);
        let project = self
            .list_projects()?
            .into_iter()
            .find(|p| p.id == outcome.project.id)
            .unwrap_or(outcome.project);
        Ok(ProjectImportResult {
            project,
            package_id: String::new(),
            memories_imported: outcome.memory_count,
            attachments_imported: outcome.attachment_count,
            relationships_imported: outcome.relationships,
            folders: outcome.folder_list,
            unsupported_files: outcome.unsupported_files,
            warnings: outcome.warnings,
            remapped_ids: false,
            source_filename: filename.to_string(),
        })
    }
}
