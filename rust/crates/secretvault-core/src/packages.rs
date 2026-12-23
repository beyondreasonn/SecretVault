//! Portable project packages: secure ZIP export/import, generic archive
//! ingestion, manifest verification, and graph restoration.
//!
//! Package format version 1 is documented in docs/PACKAGE_FORMAT.md. It is a
//! logical JSON format independent of live SQLite internals. ZIP handling is
//! intentionally conservative: entries are validated before reading, never
//! extracted to disk, and bounded by count/size/ratio limits.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};

use flate2::read::ZlibDecoder;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zip::read::ZipArchive;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::crypto::{new_id, sha256_hex};
use crate::error::{Result, SvError};
use crate::models::*;
use crate::now_ms;
use crate::processing;
use crate::tokenize;
use crate::vault::{
    normalize_folder, validate_color, Vault, MAX_ATTACHMENT_BYTES, MAX_CONTENT_CHARS,
    MAX_FOLDER_CHARS, MAX_SOURCE_REF_CHARS, MAX_SUMMARY_CHARS, MAX_TITLE_CHARS, MEMORY_STATUSES,
};

pub const PACKAGE_FORMAT: &str = "secretvault-project-package";
pub const PACKAGE_FORMAT_VERSION: i64 = 1;

const MAX_ARCHIVE_BYTES: u64 = 256 * 1024 * 1024;
const MAX_TOTAL_UNCOMPRESSED: u64 = 384 * 1024 * 1024;
const MAX_SINGLE_ENTRY: u64 = 28 * 1024 * 1024;
const MAX_ENTRIES: usize = 4000;
const MAX_FILES: usize = 3500;
const MAX_COMPRESSION_RATIO: u64 = 100;
const MAX_PACKAGE_MEMORIES: usize = 20_000;
const MAX_PACKAGE_ATTACHMENTS: usize = 10_000;
const MAX_PACKAGE_RELATIONSHIPS: usize = 50_000;
const MAX_PACKAGE_VERSIONS: usize = 50_000;
const MAX_GENERIC_LINKS: usize = 2000;
const MAX_GENERIC_FOLDER_LINKS: usize = 1000;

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

fn check_cancel(cancel_file: Option<&Path>) -> Result<()> {
    if let Some(path) = cancel_file {
        if path.exists() {
            return Err(SvError::new("cancelled", "Operation cancelled"));
        }
    }
    Ok(())
}

fn validate_zip_path(raw: &str) -> Result<(String, bool)> {
    if raw.is_empty() {
        return Err(SvError::invalid("ZIP contains an empty entry name"));
    }
    if raw.len() > 400 {
        return Err(SvError::invalid("ZIP entry path is too long"));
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
        if seg.len() > 240 {
            return Err(SvError::invalid("ZIP entry name segment is too long"));
        }
    }
    Ok((trimmed.to_string(), is_dir))
}

/// Validate the complete ZIP directory without extracting anything. Streams
/// every entry to confirm actual decompressed size and CRC, enforcing entry
/// count, size, single-file, total-size and decompression-ratio limits.
fn scan_zip(path: &Path, verify_contents: bool) -> Result<Vec<ZipEntryMeta>> {
    let meta = fs::metadata(path).map_err(SvError::io)?;
    if !meta.is_file() {
        return Err(SvError::invalid("selected archive is not a file"));
    }
    if meta.len() > MAX_ARCHIVE_BYTES {
        return Err(SvError::new(
            "package_too_large",
            "ZIP archive exceeds the 256 MB import limit",
        ));
    }
    let file = File::open(path).map_err(SvError::io)?;
    let mut archive = ZipArchive::new(file).map_err(zip_err)?;
    // The zip crate indexes entries by name and collapses duplicates; detect
    // them from the raw central directory before reading any contents.
    if archive.has_duplicate_names() {
        return Err(SvError::invalid("ZIP contains duplicate entry names"));
    }
    if archive.len() > MAX_ENTRIES {
        return Err(SvError::invalid(
            "ZIP contains too many entries (limit 4000)",
        ));
    }
    let mut entries = Vec::with_capacity(archive.len());
    let mut seen: HashSet<String> = HashSet::new();
    let mut file_count = 0usize;
    let mut total_header: u64 = 0;
    let mut total_compressed: u64 = 0;
    let mut total_actual: u64 = 0;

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
        if is_dir {
            if entry.size() != 0 {
                return Err(SvError::invalid("ZIP directory entry has non-zero size"));
            }
        } else {
            file_count += 1;
            if file_count > MAX_FILES {
                return Err(SvError::invalid("ZIP contains too many files (limit 3500)"));
            }
        }
        let dedupe = name.to_lowercase();
        if !seen.insert(dedupe) {
            return Err(SvError::invalid(format!(
                "ZIP contains a duplicate entry: {name}"
            )));
        }
        let size = entry.size();
        let compressed = entry.compressed_size();
        if size > MAX_SINGLE_ENTRY {
            return Err(SvError::invalid(format!(
                "ZIP entry exceeds the 28 MB single-file limit: {name}"
            )));
        }
        let ratio = size / compressed.max(1);
        if size > 64 * 1024 && ratio > MAX_COMPRESSION_RATIO {
            return Err(SvError::invalid(format!(
                "ZIP entry exceeds the decompression-ratio limit: {name}"
            )));
        }
        total_header = total_header.saturating_add(size);
        total_compressed = total_compressed.saturating_add(compressed);
        if total_header > MAX_TOTAL_UNCOMPRESSED {
            return Err(SvError::invalid(
                "ZIP extracted size exceeds the 384 MB limit",
            ));
        }
        entries.push(ZipEntryMeta {
            name,
            index: i,
            is_dir,
            size,
        });
    }
    if total_compressed > 0 && total_header / total_compressed > MAX_COMPRESSION_RATIO {
        return Err(SvError::invalid(
            "ZIP overall decompression ratio exceeds the limit",
        ));
    }
    if verify_contents {
        for meta in &entries {
            if meta.is_dir {
                continue;
            }
            let mut entry = archive.by_index(meta.index).map_err(zip_err)?;
            let mut buf = [0u8; 32 * 1024];
            let mut count: u64 = 0;
            loop {
                let n = entry.read(&mut buf).map_err(zip_err)?;
                if n == 0 {
                    break;
                }
                count += n as u64;
                total_actual = total_actual.saturating_add(n as u64);
                if count > meta.size || count > MAX_SINGLE_ENTRY {
                    return Err(SvError::invalid(format!(
                        "ZIP entry size mismatch for {}",
                        meta.name
                    )));
                }
                if total_actual > MAX_TOTAL_UNCOMPRESSED {
                    return Err(SvError::invalid(
                        "ZIP extracted size exceeds the 384 MB limit",
                    ));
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

fn read_entry_with_limit(archive: &mut ZipArchive<File>, name: &str, max: u64) -> Result<Vec<u8>> {
    let mut entry = archive.by_name(name).map_err(zip_err)?;
    if entry.size() > max {
        return Err(SvError::invalid(format!(
            "archive entry is too large: {name}"
        )));
    }
    let mut out = Vec::with_capacity(entry.size().min(8 * 1024 * 1024) as usize);
    let mut buf = [0u8; 32 * 1024];
    loop {
        let n = entry.read(&mut buf).map_err(zip_err)?;
        if n == 0 {
            break;
        }
        if out.len() as u64 + n as u64 > max {
            return Err(SvError::invalid(format!(
                "archive entry is too large: {name}"
            )));
        }
        out.extend_from_slice(&buf[..n]);
    }
    Ok(out)
}

fn read_zip_file(path: &Path, name: &str, max: u64) -> Result<Vec<u8>> {
    let file = File::open(path).map_err(SvError::io)?;
    let mut archive = ZipArchive::new(file).map_err(zip_err)?;
    read_entry_with_limit(&mut archive, name, max)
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

fn write_zip_bytes(
    zip: &mut ZipWriter<File>,
    name: &str,
    bytes: &[u8],
    files: &mut Vec<PackageFileRef>,
    cancel_file: Option<&Path>,
) -> Result<()> {
    check_cancel(cancel_file)?;
    zip.start_file(name, zip_options()).map_err(zip_err)?;
    zip.write_all(bytes).map_err(zip_err)?;
    files.push(PackageFileRef {
        path: name.to_string(),
        size: bytes.len() as u64,
        sha256: sha256_hex(bytes),
    });
    Ok(())
}

fn valid_logical_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
}

fn clamp_ts(v: i64, min: i64, max: i64) -> i64 {
    v.clamp(min, max)
}

fn sanitize_project_name(raw: &str) -> String {
    let clean = tokenize::sanitize_text(raw.trim(), 120);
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
    for n in 1..=9999 {
        let suffix = if n == 1 {
            " (imported)".to_string()
        } else {
            format!(" (imported {n})")
        };
        let mut candidate = base
            .chars()
            .take(120usize.saturating_sub(suffix.chars().count()))
            .collect::<String>();
        candidate.push_str(&suffix);
        if vault
            .find_project_id_by_name_conn(conn, &candidate)?
            .is_none()
        {
            return Ok(candidate);
        }
    }
    Err(SvError::conflict("unable to choose a unique project name"))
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

struct ExportSnapshot {
    project: PackageProject,
    memories: Vec<PackageMemory>,
    relationships: Vec<PackageRelationship>,
    attachments: Vec<ExportAttachmentRef>,
}

impl Vault {
    pub fn export_project_package(
        &self,
        project_id: &str,
        dest: &Path,
        overwrite: bool,
        cancel_file: Option<&Path>,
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
        let snapshot = {
            let conn = self
                .conn
                .lock()
                .map_err(|_| SvError::storage("database lock poisoned"))?;
            self.export_snapshot_conn(&conn, project_id)?
        };
        check_cancel(cancel_file)?;
        let preferences = self.get_graph_preferences_for(Some(project_id), None)?;
        let graph_snapshot = self
            .get_knowledge_graph(Some(project_id), None, Some(500), true, true)
            .ok();
        let package_id = new_id();
        let exported_at = now_ms();
        let project_json = serde_json::to_vec_pretty(&snapshot.project)?;
        let memories_json = serde_json::to_vec_pretty(&snapshot.memories)?;
        let relationships_json = serde_json::to_vec_pretty(&snapshot.relationships)?;
        let prefs_json = serde_json::to_vec_pretty(&preferences)?;
        let graph_json = serde_json::to_vec_pretty(&graph_snapshot)?;

        let parent = dest.parent().filter(|p| !p.as_os_str().is_empty());
        if let Some(p) = parent {
            fs::create_dir_all(p).map_err(SvError::io)?;
        }
        let temp_path = dest.with_extension(format!("svtmp-{}", new_id()));
        let result = (|| -> Result<(Vec<String>, Vec<PackageFileRef>)> {
            let file = File::create(&temp_path).map_err(SvError::io)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(&temp_path, fs::Permissions::from_mode(0o600));
            }
            let mut zip = ZipWriter::new(file);
            let mut files = Vec::new();
            let mut names = Vec::new();
            write_zip_bytes(
                &mut zip,
                "data/project.json",
                &project_json,
                &mut files,
                cancel_file,
            )?;
            names.push("data/project.json".into());
            write_zip_bytes(
                &mut zip,
                "data/memories.json",
                &memories_json,
                &mut files,
                cancel_file,
            )?;
            names.push("data/memories.json".into());
            write_zip_bytes(
                &mut zip,
                "data/relationships.json",
                &relationships_json,
                &mut files,
                cancel_file,
            )?;
            names.push("data/relationships.json".into());
            write_zip_bytes(
                &mut zip,
                "data/graph-preferences.json",
                &prefs_json,
                &mut files,
                cancel_file,
            )?;
            names.push("data/graph-preferences.json".into());
            write_zip_bytes(
                &mut zip,
                "data/graph.json",
                &graph_json,
                &mut files,
                cancel_file,
            )?;
            names.push("data/graph.json".into());

            let mut total_attachment_bytes: u64 = 0;
            for att in &snapshot.attachments {
                check_cancel(cancel_file)?;
                let enc = fs::read(self.attachments_dir.join(&att.storage_name)).map_err(|_| {
                    SvError::storage(format!(
                        "attachment blob is missing for imported attachment {}",
                        att.id
                    ))
                })?;
                let bytes = self.crypto.decrypt_bytes(&enc)?;
                if bytes.len() > MAX_ATTACHMENT_BYTES {
                    return Err(SvError::invalid("attachment exceeds local limit"));
                }
                let sha = sha256_hex(&bytes);
                if sha != att.sha256 || bytes.len() as i64 != att.size {
                    return Err(SvError::storage(format!(
                        "attachment integrity check failed for {}",
                        att.id
                    )));
                }
                total_attachment_bytes = total_attachment_bytes.saturating_add(bytes.len() as u64);
                if total_attachment_bytes > MAX_TOTAL_UNCOMPRESSED {
                    return Err(SvError::invalid(
                        "project attachments exceed the 384 MB package limit",
                    ));
                }
                let path = format!("attachments/{}", att.id);
                write_zip_bytes(&mut zip, &path, &bytes, &mut files, cancel_file)?;
                names.push(path);
            }
            let manifest = PackageManifest {
                format: PACKAGE_FORMAT.into(),
                format_version: PACKAGE_FORMAT_VERSION,
                package_id: package_id.clone(),
                project_id: project_id.to_string(),
                app_version: env!("CARGO_PKG_VERSION").into(),
                exported_at,
                counts: ProjectPackageCounts {
                    memories: snapshot.memories.len(),
                    attachments: snapshot.attachments.len(),
                    relationships: snapshot.relationships.len(),
                    folders: snapshot
                        .memories
                        .iter()
                        .map(|m| m.folder.clone())
                        .filter(|f| !f.is_empty())
                        .collect::<HashSet<_>>()
                        .len(),
                    versions: snapshot.memories.iter().map(|m| m.versions.len()).sum(),
                },
                files: files.clone(),
            };
            let manifest_bytes = serde_json::to_vec_pretty(&manifest)?;
            check_cancel(cancel_file)?;
            zip.start_file("manifest.json", zip_options())
                .map_err(zip_err)?;
            zip.write_all(&manifest_bytes).map_err(zip_err)?;
            let _finished = zip.finish().map_err(zip_err)?;
            names.insert(0, "manifest.json".into());
            Ok((names, files))
        })();

        let (names, _) = match result {
            Ok(v) => v,
            Err(e) => {
                let _ = fs::remove_file(&temp_path);
                return Err(e);
            }
        };
        // Verify the archive we just wrote (checksums + ZIP safety) before it
        // can replace a destination file.
        let verify = (|| -> Result<()> {
            let entries = scan_zip(&temp_path, true)?;
            let manifest_bytes = read_zip_file(&temp_path, "manifest.json", MAX_SINGLE_ENTRY)?;
            let manifest: PackageManifest = serde_json::from_slice(&manifest_bytes)?;
            verify_manifest_files(&temp_path, &manifest, &entries)?;
            Ok(())
        })();
        if let Err(e) = verify {
            let _ = fs::remove_file(&temp_path);
            return Err(e);
        }
        check_cancel(cancel_file)?;
        if dest.exists() && !overwrite {
            let _ = fs::remove_file(&temp_path);
            return Err(SvError::conflict(
                "destination already exists; overwrite was not approved",
            ));
        }
        if let Err(e) = fs::rename(&temp_path, dest) {
            let _ = fs::remove_file(&temp_path);
            return Err(SvError::io(e));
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
                    snapshot.memories.len(),
                    snapshot.attachments.len(),
                    snapshot.relationships.len()
                ),
            )?;
        }
        Ok(ProjectExportResult {
            path: dest.display().to_string(),
            bytes: bytes.max(0),
            sha256,
            package_id,
            project_id: project_id.to_string(),
            memories: snapshot.memories.len(),
            attachments: snapshot.attachments.len(),
            relationships: snapshot.relationships.len(),
            files: names,
        })
    }

    fn export_snapshot_conn(
        &self,
        conn: &rusqlite::Connection,
        project_id: &str,
    ) -> Result<ExportSnapshot> {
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

        let mut memories = Vec::new();
        let mut attachment_refs = Vec::new();
        {
            let mut stmt = conn.prepare(
                "SELECT id,kind,layer,title_enc,content_enc,summary_enc,source_type,source_ref_enc,
                        folder_enc,status,sensitivity,locked,pinned,importance,confidence,
                        deleted_at,created_at,updated_at,revision
                 FROM memories WHERE project_id=?1 ORDER BY created_at, id",
            )?;
            let rows = stmt.query_map([project_id], |r| {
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
                    r.get::<_, String>(9)?,
                    r.get::<_, String>(10)?,
                    r.get::<_, i64>(11)?,
                    r.get::<_, i64>(12)?,
                    r.get::<_, f64>(13)?,
                    r.get::<_, f64>(14)?,
                    r.get::<_, Option<i64>>(15)?,
                    r.get::<_, i64>(16)?,
                    r.get::<_, i64>(17)?,
                    r.get::<_, i64>(18)?,
                ))
            })?;
            for row in rows {
                let (
                    id,
                    kind,
                    layer,
                    title_enc,
                    content_enc,
                    summary_enc,
                    source_type,
                    source_ref_enc,
                    folder_enc,
                    status,
                    sensitivity,
                    locked,
                    pinned,
                    importance,
                    confidence,
                    deleted_at,
                    created_at,
                    updated_at,
                    revision,
                ) = row?;
                let tags = self.load_tags(conn, &id)?;
                let entities = self.load_entities(conn, &id)?;
                let mut versions = Vec::new();
                {
                    let mut vstmt = conn.prepare(
                        "SELECT revision,title_enc,content_enc,summary_enc,changed_by,change_reason,created_at
                         FROM memory_versions WHERE memory_id=?1 ORDER BY created_at, id LIMIT 1000",
                    )?;
                    let vrows = vstmt.query_map([&id], |r| {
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
                    let arows = astmt.query_map([&id], |r| {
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
                        let (aid, fn_enc, mime, size, sha, storage_name, ca) = a?;
                        attachments.push(PackageAttachment {
                            id: aid.clone(),
                            filename: self.dec(&fn_enc)?,
                            mime,
                            size,
                            sha256: sha.clone(),
                            created_at: ca,
                            path: format!("attachments/{aid}"),
                        });
                        attachment_refs.push(ExportAttachmentRef {
                            id: aid,
                            storage_name,
                            sha256: sha,
                            size,
                        });
                    }
                }
                memories.push(PackageMemory {
                    id,
                    kind,
                    layer,
                    title: self.dec(&title_enc)?,
                    content: self.dec(&content_enc)?,
                    summary: self.dec(&summary_enc)?,
                    source_type,
                    source_ref: self.dec(&source_ref_enc)?,
                    folder: self.dec(&folder_enc)?,
                    project_id: Some(project_id.to_string()),
                    status,
                    sensitivity,
                    locked: locked != 0,
                    pinned: pinned != 0,
                    importance,
                    confidence,
                    created_at,
                    updated_at,
                    revision,
                    deleted_at,
                    tags,
                    entities,
                    versions,
                    attachments,
                });
            }
        }
        let mut relationships = Vec::new();
        {
            let mut stmt = conn.prepare(
                "SELECT r.id,r.from_id,r.to_id,r.relation,r.confidence,r.confirmed,r.origin,
                        r.evidence_enc,r.created_at
                 FROM relationships r
                 JOIN memories mf ON mf.id=r.from_id
                 JOIN memories mt ON mt.id=r.to_id
                 WHERE mf.project_id=?1 AND mt.project_id=?1
                 ORDER BY r.created_at, r.id",
            )?;
            let rows = stmt.query_map([project_id], |r| {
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
            for row in rows {
                let (id, from_id, to_id, relation, confidence, confirmed, origin, evidence_enc, ca) =
                    row?;
                relationships.push(PackageRelationship {
                    id,
                    from_id,
                    to_id,
                    relation,
                    confidence,
                    confirmed: confirmed != 0,
                    origin,
                    evidence: self.dec(&evidence_enc)?,
                    created_at: ca,
                });
            }
        }
        Ok(ExportSnapshot {
            project,
            memories,
            relationships,
            attachments: attachment_refs,
        })
    }
}

// ---------------- Package verification / detection ----------------

fn verify_manifest_files(
    path: &Path,
    manifest: &PackageManifest,
    entries: &[ZipEntryMeta],
) -> Result<()> {
    if manifest.files.len() > MAX_ENTRIES {
        return Err(SvError::invalid("package manifest lists too many files"));
    }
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
        if f.size > MAX_SINGLE_ENTRY {
            return Err(SvError::invalid(
                "package file exceeds single-file size limit",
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
            if total > meta.size || total > MAX_SINGLE_ENTRY {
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
    let bytes = read_zip_file(path, "manifest.json", MAX_SINGLE_ENTRY)?;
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
    memories: Vec<PackageMemory>,
    relationships: Vec<PackageRelationship>,
    preferences: GraphPreferences,
    attachment_paths: HashMap<String, PackageFileRef>,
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
    if manifest.package_id.trim().is_empty() || manifest.package_id.len() > 128 {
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
    let project_bytes = read_entry_with_limit(&mut archive, "data/project.json", MAX_SINGLE_ENTRY)?;
    let memories_bytes =
        read_entry_with_limit(&mut archive, "data/memories.json", MAX_SINGLE_ENTRY)?;
    let relationships_bytes = if has_entry("data/relationships.json") {
        read_entry_with_limit(&mut archive, "data/relationships.json", MAX_SINGLE_ENTRY)?
    } else {
        Vec::new()
    };
    let preferences_bytes = if has_entry("data/graph-preferences.json") {
        read_entry_with_limit(
            &mut archive,
            "data/graph-preferences.json",
            MAX_SINGLE_ENTRY,
        )?
    } else {
        Vec::new()
    };
    let project: PackageProject = serde_json::from_slice(&project_bytes)
        .map_err(|e| SvError::invalid(format!("invalid package project metadata: {e}")))?;
    if project.id != manifest.project_id || !valid_logical_id(&project.id) {
        return Err(SvError::invalid(
            "package project metadata does not match manifest project_id",
        ));
    }
    let memories: Vec<PackageMemory> = serde_json::from_slice(&memories_bytes)
        .map_err(|e| SvError::invalid(format!("invalid package memories: {e}")))?;
    if memories.len() > MAX_PACKAGE_MEMORIES {
        return Err(SvError::invalid("package contains too many memories"));
    }
    let relationships: Vec<PackageRelationship> = if relationships_bytes.is_empty() {
        Vec::new()
    } else {
        serde_json::from_slice(&relationships_bytes)
            .map_err(|e| SvError::invalid(format!("invalid package relationships: {e}")))?
    };
    if relationships.len() > MAX_PACKAGE_RELATIONSHIPS {
        return Err(SvError::invalid("package contains too many relationships"));
    }
    let preferences: GraphPreferences = if preferences_bytes.is_empty() {
        GraphPreferences::default()
    } else {
        serde_json::from_slice(&preferences_bytes)
            .map_err(|e| SvError::invalid(format!("invalid package graph preferences: {e}")))?
    };
    let mut memory_ids = HashSet::new();
    let mut attachment_total = 0usize;
    let mut version_total = 0usize;
    let mut attachment_paths = HashMap::new();
    let memory_by_id: HashMap<&str, &PackageMemory> =
        memories.iter().map(|m| (m.id.as_str(), m)).collect();
    for m in &memories {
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
        version_total += m.versions.len();
        if version_total > MAX_PACKAGE_VERSIONS {
            return Err(SvError::invalid(
                "package contains too many memory versions",
            ));
        }
        for a in &m.attachments {
            attachment_total += 1;
            if attachment_total > MAX_PACKAGE_ATTACHMENTS {
                return Err(SvError::invalid("package contains too many attachments"));
            }
            if !valid_logical_id(&a.id) {
                return Err(SvError::invalid(
                    "package contains an invalid attachment id",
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
            let fref = fref.clone();
            if a.size < 0
                || a.size as u64 != fref.size
                || a.sha256.to_lowercase() != fref.sha256.to_lowercase()
            {
                return Err(SvError::invalid(format!(
                    "attachment metadata does not match package payload: {}",
                    a.id
                )));
            }
            if a.size as u64 > MAX_ATTACHMENT_BYTES as u64 {
                return Err(SvError::invalid(
                    "package attachment exceeds the 25 MB local attachment limit",
                ));
            }
            if attachment_paths
                .insert(a.path.clone(), fref.clone())
                .is_some()
            {
                return Err(SvError::invalid("package has duplicate attachment ids"));
            }
        }
    }
    // Validate relationship metadata early.
    for r in &relationships {
        if r.from_id == r.to_id
            || !memory_by_id.contains_key(r.from_id.as_str())
            || !memory_by_id.contains_key(r.to_id.as_str())
        {
            return Err(SvError::invalid(
                "package relationship references missing or invalid memory ids",
            ));
        }
    }
    // Validate optional data/graph.json if present (snapshot format sanity).
    if has_entry("data/graph.json") {
        let graph_bytes = read_entry_with_limit(&mut archive, "data/graph.json", MAX_SINGLE_ENTRY)?;
        let _: serde_json::Value = serde_json::from_slice(&graph_bytes)
            .map_err(|e| SvError::invalid(format!("invalid package graph snapshot: {e}")))?;
    }
    Ok(ParsedSecretVaultPackage {
        manifest: manifest.clone(),
        project,
        memories,
        relationships,
        preferences,
        attachment_paths,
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
                    let clean = tokenize::sanitize_text(seg, 120);
                    let clean = clean.trim();
                    if !clean.is_empty() {
                        parts.push(clean.to_string());
                    }
                }
                if !parts.is_empty() {
                    let joined = parts.join("/");
                    folders.insert(joined.chars().take(MAX_FOLDER_CHARS).collect());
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
                counts: ProjectPackageCounts {
                    memories: parsed.memories.len(),
                    attachments: parsed.attachment_paths.len(),
                    relationships: parsed.relationships.len(),
                    folders: parsed
                        .memories
                        .iter()
                        .map(|m| m.folder.clone())
                        .filter(|f| !f.is_empty())
                        .collect::<HashSet<_>>()
                        .len(),
                    versions: parsed.memories.iter().map(|m| m.versions.len()).sum(),
                },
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
        let mode = conflict_mode(opts)?;
        check_cancel(opts.cancel_file.as_deref())?;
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
            self.import_secretvault_package(path, &manifest, &entries, opts, &mode, &filename)
        } else {
            self.import_generic_archive(path, &entries, opts, &mode, &filename)
        }
    }
}

// ---------------- SecretVault package import ----------------

impl Vault {
    fn import_secretvault_package(
        &self,
        path: &Path,
        manifest: &PackageManifest,
        entries: &[ZipEntryMeta],
        opts: &ProjectImportOptions,
        mode: &str,
        filename: &str,
    ) -> Result<ProjectImportResult> {
        let parsed = parse_secretvault_package(path, manifest, entries)?;
        check_cancel(opts.cancel_file.as_deref())?;
        let desired_name_raw = opts
            .name
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&parsed.project.name);
        let desired_name = sanitize_project_name(desired_name_raw);
        let desired_desc = opts
            .description
            .as_deref()
            .map(|s| tokenize::sanitize_text(s.trim(), 2000))
            .unwrap_or_else(|| tokenize::sanitize_text(parsed.project.description.trim(), 2000));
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
            for m in &parsed.memories {
                if mstmt.query_row([&m.id], |r| r.get::<_, bool>(0))? {
                    id_collision = true;
                    break;
                }
            }
            if !id_collision {
                let mut astmt =
                    conn.prepare("SELECT EXISTS(SELECT 1 FROM attachments WHERE id=?1)")?;
                for m in &parsed.memories {
                    for a in &m.attachments {
                        if astmt.query_row([&a.id], |r| r.get::<_, bool>(0))? {
                            id_collision = true;
                            break;
                        }
                    }
                    if id_collision {
                        break;
                    }
                }
            }
            if !id_collision {
                let mut rstmt =
                    conn.prepare("SELECT EXISTS(SELECT 1 FROM relationships WHERE id=?1)")?;
                for r in &parsed.relationships {
                    if !r.id.is_empty() && rstmt.query_row([&r.id], |r| r.get::<_, bool>(0))? {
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
        let mut memory_id_map: HashMap<String, String> = HashMap::new();
        let mut attachment_id_map: HashMap<String, String> = HashMap::new();
        for m in &parsed.memories {
            let new_mid = if remap { new_id() } else { m.id.clone() };
            memory_id_map.insert(m.id.clone(), new_mid);
            for a in &m.attachments {
                let new_aid = if remap { new_id() } else { a.id.clone() };
                attachment_id_map.insert(a.id.clone(), new_aid);
            }
        }
        check_cancel(opts.cancel_file.as_deref())?;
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
            let mut folders: HashSet<String> = HashSet::new();
            let file = File::open(path).map_err(SvError::io)?;
            let mut archive = ZipArchive::new(file).map_err(zip_err)?;
            for (idx, m) in parsed.memories.iter().enumerate() {
                check_cancel(opts.cancel_file.as_deref())?;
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
                    tokenize::sanitize_text(&m.source_type, 40)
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
                    let by = tokenize::sanitize_text(&v.changed_by, 80);
                    let reason = tokenize::sanitize_text(&v.change_reason, 200);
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
                    check_cancel(opts.cancel_file.as_deref())?;
                    let new_aid = attachment_id_map
                        .get(&a.id)
                        .cloned()
                        .unwrap_or_else(|| a.id.clone());
                    let bytes = {
                        let mut entry = archive.by_name(&a.path).map_err(zip_err)?;
                        if entry.size() as usize > MAX_ATTACHMENT_BYTES {
                            return Err(SvError::invalid("attachment exceeds local limit"));
                        }
                        let mut buf = Vec::with_capacity(entry.size() as usize);
                        entry.read_to_end(&mut buf).map_err(zip_err)?;
                        buf
                    };
                    if bytes.len() > MAX_ATTACHMENT_BYTES {
                        return Err(SvError::invalid("attachment exceeds local limit"));
                    }
                    if sha256_hex(&bytes).to_lowercase() != a.sha256.to_lowercase() {
                        return Err(SvError::invalid(format!(
                            "attachment checksum mismatch for {}",
                            a.id
                        )));
                    }
                    self.add_attachment_bytes_with_id_conn(
                        &tx,
                        &new_aid,
                        &new_mid,
                        &a.filename,
                        &a.mime,
                        &bytes,
                        clamp_ts(a.created_at, 0, 4_102_444_800_000),
                        "import",
                        &mut written_storage,
                    )?;
                    attachments_imported += 1;
                }
            }
            let mut relationships_imported = 0usize;
            for r in &parsed.relationships {
                check_cancel(opts.cancel_file.as_deref())?;
                let from = memory_id_map
                    .get(&r.from_id)
                    .cloned()
                    .ok_or_else(|| SvError::invalid("invalid relationship source"))?;
                let to = memory_id_map
                    .get(&r.to_id)
                    .cloned()
                    .ok_or_else(|| SvError::invalid("invalid relationship target"))?;
                if from == to {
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
                    return Err(SvError::invalid(
                        "package contains an invalid relationship name",
                    ));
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
                        self.enc(&tokenize::sanitize_text(&r.evidence, 500))?,
                        clamp_ts(r.created_at, 0, 4_102_444_800_000),
                        target_project_id
                    ],
                )?;
                relationships_imported += 1;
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
                    manifest.package_id,
                    parsed.memories.len(),
                    attachments_imported,
                    relationships_imported,
                    remap
                ),
            )?;
            let memory_count = parsed.memories.len();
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
        if !target.is_empty() && targets.len() < 100 {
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
            if targets.len() < 200 {
                targets.push(format!("path:{resolved}"));
            }
        }
        rest = &after[close + 1..];
    }
    targets
}

impl Vault {
    fn import_generic_archive(
        &self,
        path: &Path,
        entries: &[ZipEntryMeta],
        opts: &ProjectImportOptions,
        mode: &str,
        filename: &str,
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
            .map(|s| tokenize::sanitize_text(s.trim(), 2000))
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

            for meta in entries {
                if meta.is_dir {
                    continue;
                }
                if meta.name.starts_with("__MACOSX/")
                    || meta.name.rsplit('/').next() == Some(".DS_Store")
                {
                    continue;
                }
                check_cancel(opts.cancel_file.as_deref())?;
                let bytes = {
                    let mut entry = archive.by_index(meta.index).map_err(zip_err)?;
                    let mut buf = Vec::with_capacity(meta.size.min(8 * 1024 * 1024) as usize);
                    let mut take = (&mut entry).take(MAX_SINGLE_ENTRY + 1);
                    take.read_to_end(&mut buf).map_err(zip_err)?;
                    if buf.len() as u64 > MAX_SINGLE_ENTRY {
                        return Err(SvError::invalid(format!(
                            "archive entry is too large: {}",
                            meta.name
                        )));
                    }
                    buf
                };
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
                let mut content: String;
                let memory_kind: String;
                let mut attach_original = false;
                let mut is_unsupported = false;
                match kind_class {
                    "text" => {
                        content = decode_text_bytes(&bytes);
                        memory_kind = if ext == "md" || ext == "markdown" || ext == "mdown" {
                            "document".into()
                        } else {
                            "note".into()
                        };
                    }
                    "pdf" => {
                        content = extract_pdf_text(&bytes);
                        if content.trim().is_empty() {
                            content = format!("PDF document attached: {clean_filename}");
                            merged_warnings.push(format!(
                                "No embedded text could be extracted from {}; the PDF is preserved as an attachment",
                                meta.name
                            ));
                        }
                        memory_kind = "pdf".into();
                        attach_original = true;
                    }
                    "docx" => {
                        content = extract_docx_text(&bytes);
                        if content.trim().is_empty() {
                            content = format!("DOCX document attached: {clean_filename}");
                            merged_warnings.push(format!(
                                "No text could be extracted from {}; the DOCX file is preserved as an attachment",
                                meta.name
                            ));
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
                    if bytes.len() > MAX_ATTACHMENT_BYTES {
                        return Err(SvError::invalid(format!(
                            "{} exceeds the 25 MB attachment limit",
                            meta.name
                        )));
                    }
                    let aid = new_id();
                    self.add_attachment_bytes_with_id_conn(
                        &tx,
                        &aid,
                        &mid,
                        &clean_filename,
                        mime,
                        &bytes,
                        now,
                        "import",
                        &mut written_storage,
                    )?;
                    attachment_count += 1;
                }
            }
            // Resolve links between imported files.
            let mut relationships = 0usize;
            let mut seen_links: HashSet<(String, String)> = HashSet::new();
            for (from, source_path, target) in &pending_links {
                if relationships >= MAX_GENERIC_LINKS {
                    break;
                }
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
            let mut folder_links = 0usize;
            for (_, ids) in by_folder {
                if ids.len() < 2 {
                    continue;
                }
                for pair in ids.windows(2) {
                    if folder_links >= MAX_GENERIC_FOLDER_LINKS {
                        break;
                    }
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
                        folder_links += 1;
                        relationships += 1;
                    }
                }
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
            // Keep only useful warnings (bounded) and report unsupported files.
            if !unsupported_files.is_empty() {
                merged_warnings.push(format!(
                    "{} file(s) are preserved as encrypted attachments but cannot be previewed as text",
                    unsupported_files.len()
                ));
            }
            merged_warnings.sort();
            merged_warnings.dedup();
            merged_warnings.truncate(30);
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
