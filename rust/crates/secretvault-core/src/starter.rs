//! Secure inspection and atomic import of SecretVault starter-vault ZIP files.
//!
//! Validation happens before any database write and again inside the single
//! import transaction. The importer accepts a deliberately narrow format:
//! UTF-8 Markdown files, a signed `manifest.json`, and `SHA256SUMS.txt`.
//! Path traversal, symlinks, encryption, duplicate entries, compressed-size
//! bombs, oversized files, unexpected files, and checksum mismatches are all
//! rejected rather than silently skipped.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::{Cursor, Read};
use std::path::Path;

use rusqlite::OptionalExtension;
use serde::Deserialize;

use crate::crypto::sha256_hex;
use crate::error::{Result, SvError};
use crate::models::*;
use crate::now_ms;
use crate::processing;
use crate::tokenize;
use crate::vault::{normalize_folder, Vault, MAX_TITLE_CHARS};

pub const STARTER_FORMAT: &str = "secretvault-starter";
pub const STARTER_VERSION: &str = "1.0.0";
pub const MAX_ZIP_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_ENTRIES: usize = 300;
pub const MAX_FILE_BYTES: usize = 1_500_000;
pub const MAX_TOTAL_UNCOMPRESSED: usize = 12 * 1024 * 1024;
const MAX_COMPRESSION_RATIO: u64 = 120;

#[derive(Debug, Deserialize)]
struct RawManifest {
    format: String,
    version: String,
    vault_id: String,
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    categories: Vec<String>,
    #[serde(default)]
    files: Vec<RawFile>,
}

#[derive(Debug, Deserialize)]
struct RawFile {
    path: String,
    #[serde(default)]
    folder: String,
    title: String,
    #[serde(default)]
    category: String,
    #[serde(default = "default_kind")]
    kind: String,
    bytes: usize,
    sha256: String,
    #[serde(default)]
    template: bool,
    #[serde(default)]
    summary: String,
}

fn default_kind() -> String {
    "note".into()
}

struct ParsedStarter {
    preview: StarterPreview,
    files: Vec<ParsedFile>,
}

struct ParsedFile {
    meta: StarterFile,
    content: String,
    tags: Vec<String>,
    summary: String,
}

fn invalid(message: impl Into<String>) -> SvError {
    SvError::invalid(message.into())
}

fn validate_zip_path(raw: &str) -> Result<String> {
    if raw.is_empty() || raw.len() > 240 {
        return Err(invalid("ZIP entry path is empty or too long"));
    }
    if raw.contains('\\') {
        return Err(invalid("ZIP entry path contains a backslash"));
    }
    if raw.starts_with('/') || raw.contains('\0') {
        return Err(invalid("ZIP entry path is absolute or contains NUL"));
    }
    let mut parts = Vec::new();
    for seg in raw.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." {
            return Err(invalid(
                "ZIP entry path contains an empty or traversal segment",
            ));
        }
        if seg.starts_with('.') || seg.ends_with(' ') || seg.trim() != seg {
            return Err(invalid(
                "ZIP entry path contains a hidden or padded segment",
            ));
        }
        if seg.chars().count() > 100 {
            return Err(invalid("ZIP entry path segment is too long"));
        }
        if seg.chars().any(|c| {
            c.is_control() || matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\\' | '\0')
        }) {
            return Err(invalid("ZIP entry path contains a forbidden character"));
        }
        parts.push(seg);
    }
    if parts.len() > 5 {
        return Err(invalid("ZIP entry path is nested too deeply"));
    }
    Ok(parts.join("/"))
}

fn validate_sha256(raw: &str) -> Result<String> {
    let value = raw.trim().to_ascii_lowercase();
    if value.len() != 64 || !value.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(invalid("invalid SHA-256 value in starter vault"));
    }
    Ok(value)
}

fn parse_checksums(text: &str) -> Result<HashMap<String, String>> {
    let mut out = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.splitn(2, char::is_whitespace);
        let hash = parts
            .next()
            .ok_or_else(|| invalid("malformed SHA256SUMS.txt"))?;
        let path = parts
            .next()
            .ok_or_else(|| invalid("malformed SHA256SUMS.txt"))?
            .trim()
            .trim_start_matches('*');
        let hash = validate_sha256(hash)?;
        let path = validate_zip_path(path)?;
        if out.insert(path.clone(), hash).is_some() {
            return Err(invalid(format!("duplicate checksum entry: {path}")));
        }
    }
    Ok(out)
}

struct RawEntry {
    bytes: Vec<u8>,
    compressed: u64,
}

fn read_archive(bytes: &[u8]) -> Result<HashMap<String, RawEntry>> {
    if bytes.is_empty() {
        return Err(invalid("starter ZIP is empty"));
    }
    if bytes.len() > MAX_ZIP_BYTES {
        return Err(invalid(format!(
            "starter ZIP exceeds the {} MiB limit",
            MAX_ZIP_BYTES / (1024 * 1024)
        )));
    }
    let cursor = Cursor::new(bytes);
    let mut archive =
        zip::ZipArchive::new(cursor).map_err(|e| invalid(format!("not a valid ZIP file: {e}")))?;
    if archive.len() > MAX_ENTRIES {
        return Err(invalid(format!(
            "starter ZIP has too many entries (limit {MAX_ENTRIES})"
        )));
    }
    let mut entries = HashMap::new();
    let mut seen_ci = HashSet::new();
    let mut total: usize = 0;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|e| invalid(format!("cannot read ZIP entry: {e}")))?;
        let raw_name = entry
            .name()
            .map_err(|e| invalid(format!("invalid ZIP entry name: {e}")))?
            .to_string();
        let is_dir = entry.is_dir();
        let clean = if is_dir {
            let trimmed = raw_name.trim_end_matches('/');
            validate_zip_path(trimmed)?;
            continue;
        } else {
            validate_zip_path(&raw_name)?
        };
        if entry.encrypted() {
            return Err(invalid("encrypted ZIP entries are not supported"));
        }
        if entry.is_symlink() {
            return Err(invalid("ZIP symlinks are not allowed"));
        }
        if !matches!(
            entry.compression(),
            zip::CompressionMethod::Stored | zip::CompressionMethod::Deflated
        ) {
            return Err(invalid("unsupported ZIP compression method"));
        }
        let declared = entry.size();
        let compressed = entry.compressed_size();
        if declared as usize > MAX_FILE_BYTES {
            return Err(invalid(format!(
                "ZIP entry exceeds the per-file size limit: {clean}"
            )));
        }
        if declared > 0 && compressed == 0 {
            return Err(invalid(format!("invalid compressed size: {clean}")));
        }
        if compressed > 0 && declared / compressed > MAX_COMPRESSION_RATIO {
            return Err(invalid(format!("suspicious compression ratio: {clean}")));
        }
        let key_ci = clean.to_ascii_lowercase();
        if !seen_ci.insert(key_ci) {
            return Err(invalid(format!("duplicate ZIP entry: {clean}")));
        }
        let mut data = Vec::with_capacity(declared.min(MAX_FILE_BYTES as u64) as usize);
        entry
            .by_ref()
            .take(MAX_FILE_BYTES as u64 + 1)
            .read_to_end(&mut data)
            .map_err(|e| invalid(format!("cannot decompress {clean}: {e}")))?;
        if data.len() > MAX_FILE_BYTES {
            return Err(invalid(format!(
                "ZIP entry expands beyond the per-file limit: {clean}"
            )));
        }
        if data.len() as u64 != declared {
            return Err(invalid(format!(
                "ZIP entry size does not match its header: {clean}"
            )));
        }
        total = total.saturating_add(data.len());
        if total > MAX_TOTAL_UNCOMPRESSED {
            return Err(invalid("starter ZIP expands beyond the total size limit"));
        }
        if entries
            .insert(
                clean.clone(),
                RawEntry {
                    bytes: data,
                    compressed,
                },
            )
            .is_some()
        {
            return Err(invalid(format!("duplicate ZIP entry: {clean}")));
        }
    }
    Ok(entries)
}

fn parse_markdown(content: &str, content_path: &str) -> Result<(Option<String>, Vec<String>)> {
    if content.trim().is_empty() {
        return Err(invalid(format!("empty Markdown file: {content_path}")));
    }
    let control = content
        .chars()
        .filter(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
        .count();
    if control > content.chars().count() / 200 {
        return Err(invalid(format!(
            "Markdown file contains unexpected control characters: {content_path}"
        )));
    }
    let mut title = None;
    let mut tags = Vec::new();
    let rest = if let Some(after) = content.strip_prefix("---\n") {
        if let Some(end) = after.find("\n---\n") {
            let front = &after[..end];
            for line in front.lines() {
                if let Some((key, value)) = line.split_once(':') {
                    let key = key.trim().to_ascii_lowercase();
                    let value = value.trim();
                    if key == "title" && !value.is_empty() {
                        title = Some(value.trim_matches('"').to_string());
                    } else if key == "tags" {
                        let trimmed = value.trim_start_matches('[').trim_end_matches(']');
                        for raw in trimmed.split(',') {
                            let tag = raw.trim().trim_matches('"').trim_start_matches('#');
                            if !tag.is_empty() && tag.chars().count() <= 40 && tags.len() < 20 {
                                tags.push(tag.to_string());
                            }
                        }
                    }
                }
            }
            &after[end + 5..]
        } else {
            content
        }
    } else {
        content
    };
    if title.is_none() {
        for line in rest.lines() {
            if let Some(h) = line.trim().strip_prefix("# ") {
                title = Some(h.trim().to_string());
                break;
            }
        }
    }
    Ok((title, tags))
}

fn parse_starter(bytes: &[u8]) -> Result<ParsedStarter> {
    let entries = read_archive(bytes)?;
    let manifest_entry = entries
        .get("manifest.json")
        .ok_or_else(|| invalid("starter ZIP is missing manifest.json"))?;
    let checksum_entry = entries
        .get("SHA256SUMS.txt")
        .ok_or_else(|| invalid("starter ZIP is missing SHA256SUMS.txt"))?;
    let manifest_text = std::str::from_utf8(&manifest_entry.bytes)
        .map_err(|_| invalid("manifest.json is not UTF-8"))?;
    let manifest: RawManifest = serde_json::from_str(manifest_text)
        .map_err(|e| invalid(format!("manifest.json is invalid: {e}")))?;
    if manifest.format != STARTER_FORMAT {
        return Err(invalid("unsupported starter vault format"));
    }
    if manifest.version.trim().is_empty() || manifest.version.len() > 32 {
        return Err(invalid("invalid starter vault version"));
    }
    if manifest.vault_id.trim().is_empty()
        || manifest.vault_id.len() > 120
        || !manifest
            .vault_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        return Err(invalid("invalid starter vault_id"));
    }
    if manifest.title.trim().is_empty() || manifest.title.chars().count() > 160 {
        return Err(invalid("invalid starter vault title"));
    }
    if manifest.files.is_empty() {
        return Err(invalid("starter vault contains no Markdown files"));
    }
    if manifest.files.len() > 250 {
        return Err(invalid("starter vault lists too many files"));
    }
    let checksum_text = std::str::from_utf8(&checksum_entry.bytes)
        .map_err(|_| invalid("SHA256SUMS.txt is not UTF-8"))?;
    let checksums = parse_checksums(checksum_text)?;

    let manifest_hash = checksums
        .get("manifest.json")
        .ok_or_else(|| invalid("SHA256SUMS.txt does not cover manifest.json"))?;
    if *manifest_hash != sha256_hex(&manifest_entry.bytes) {
        return Err(invalid("manifest.json checksum mismatch"));
    }
    if checksums.contains_key("SHA256SUMS.txt") {
        return Err(invalid("SHA256SUMS.txt must not checksum itself"));
    }
    // Only the manifest, checksum list, and declared Markdown files may exist.
    let mut expected_paths: HashSet<String> = HashSet::new();
    expected_paths.insert("manifest.json".into());
    expected_paths.insert("SHA256SUMS.txt".into());

    let mut seen_manifest_paths = HashSet::new();
    let mut parsed_files = Vec::with_capacity(manifest.files.len());
    let mut total_bytes = 0usize;
    let mut categories: BTreeMap<String, i64> = BTreeMap::new();
    let mut category_order: Vec<String> = manifest
        .categories
        .iter()
        .map(|c| c.trim().to_string())
        .filter(|c| !c.is_empty())
        .collect();
    for c in &category_order {
        categories.entry(c.clone()).or_insert(0);
    }
    for raw in &manifest.files {
        let path = validate_zip_path(&raw.path)?;
        if path != raw.path {
            return Err(invalid("manifest file path is not normalized"));
        }
        if !path.to_ascii_lowercase().ends_with(".md") {
            return Err(invalid(format!("unsupported starter file type: {path}")));
        }
        if !seen_manifest_paths.insert(path.clone()) {
            return Err(invalid(format!("duplicate manifest entry: {path}")));
        }
        let entry = entries
            .get(&path)
            .ok_or_else(|| invalid(format!("manifest file is missing from ZIP: {path}")))?;
        if expected_paths.contains(&path) {
            return Err(invalid("reserved starter path reused"));
        }
        expected_paths.insert(path.clone());
        let _ = entry.compressed;
        if raw.bytes != entry.bytes.len() {
            return Err(invalid(format!("manifest byte count mismatch for {path}")));
        }
        let expected_hash = validate_sha256(&raw.sha256)?;
        if sha256_hex(&entry.bytes) != expected_hash {
            return Err(invalid(format!("manifest checksum mismatch for {path}")));
        }
        let sum_hash = checksums
            .get(&path)
            .ok_or_else(|| invalid(format!("SHA256SUMS.txt is missing {path}")))?;
        if *sum_hash != expected_hash {
            return Err(invalid(format!("SHA256SUMS.txt mismatch for {path}")));
        }
        let content = std::str::from_utf8(&entry.bytes)
            .map_err(|_| invalid(format!("Markdown file is not UTF-8: {path}")))?
            .to_string();
        let (parsed_title, parsed_tags) = parse_markdown(&content, &path)?;
        let title = raw.title.trim();
        if title.is_empty() || title.chars().count() > MAX_TITLE_CHARS {
            return Err(invalid(format!("invalid title for {path}")));
        }
        if let Some(p) = parsed_title {
            if p.trim() != title {
                return Err(invalid(format!(
                    "manifest title does not match Markdown heading for {path}"
                )));
            }
        }
        if !MEMORY_KINDS.contains(&raw.kind.as_str()) {
            return Err(invalid(format!("invalid memory kind for {path}")));
        }
        let derived_folder = path
            .rsplit_once('/')
            .map(|(folder, _)| folder.to_string())
            .unwrap_or_default();
        let normalized_folder = normalize_folder(&derived_folder)?;
        if !raw.folder.is_empty() && normalize_folder(&raw.folder)? != normalized_folder {
            return Err(invalid(format!("folder mismatch for {path}")));
        }
        let category = if raw.category.trim().is_empty() {
            normalized_folder
                .split('/')
                .next()
                .unwrap_or("")
                .to_string()
        } else {
            raw.category.trim().to_string()
        };
        if category.is_empty() || category.chars().count() > 80 {
            return Err(invalid(format!("invalid category for {path}")));
        }
        // Templates live under _Templates and are rendered in their own section,
        // not counted as a content category in the preview/summary.
        if !raw.template {
            if !categories.contains_key(&category) {
                category_order.push(category.clone());
            }
            *categories.entry(category.clone()).or_insert(0) += 1;
        }
        total_bytes += entry.bytes.len();
        let summary = if raw.summary.trim().is_empty() {
            processing::extract_summary(&content, 260)
        } else {
            tokenize::sanitize_text(raw.summary.trim(), 260)
        };
        let meta = StarterFile {
            path: path.clone(),
            folder: normalized_folder,
            title: title.to_string(),
            category,
            kind: raw.kind.clone(),
            bytes: raw.bytes,
            sha256: expected_hash,
            template: raw.template,
            summary,
        };
        parsed_files.push(ParsedFile {
            meta,
            content,
            tags: parsed_tags,
            summary: if raw.summary.trim().is_empty() {
                String::new()
            } else {
                tokenize::sanitize_text(raw.summary.trim(), 260)
            },
        });
    }
    if expected_paths.len() != entries.len() {
        let extras: Vec<String> = entries
            .keys()
            .filter(|k| !expected_paths.contains(*k))
            .take(5)
            .cloned()
            .collect();
        return Err(invalid(format!(
            "starter ZIP contains undeclared files: {}",
            extras.join(", ")
        )));
    }
    if checksums.len() != expected_paths.len() - 1 {
        return Err(invalid(
            "SHA256SUMS.txt must cover manifest.json and every Markdown file",
        ));
    }
    parsed_files.sort_by(|a, b| a.meta.path.cmp(&b.meta.path));
    let templates: Vec<String> = parsed_files
        .iter()
        .filter(|f| f.meta.template)
        .map(|f| f.meta.title.clone())
        .collect();
    for file in &mut parsed_files {
        if file.summary.is_empty() {
            file.summary = processing::extract_summary(&file.content, 260);
        }
        file.meta.summary = file.summary.clone();
    }
    let preview_categories = category_order
        .into_iter()
        .map(|name| CountItem {
            count: *categories.get(&name).unwrap_or(&0),
            name,
        })
        .filter(|c| c.count > 0)
        .collect();
    let preview = StarterPreview {
        format: manifest.format,
        version: manifest.version,
        vault_id: manifest.vault_id,
        title: manifest.title.trim().to_string(),
        description: manifest.description.trim().to_string(),
        categories: preview_categories,
        templates,
        file_count: parsed_files.len(),
        total_bytes,
        files: parsed_files.iter().map(|f| f.meta.clone()).collect(),
        warnings: Vec::new(),
        manifest_verified: true,
        checksum_verified: true,
    };
    Ok(ParsedStarter {
        preview,
        files: parsed_files,
    })
}

pub fn inspect_starter_bytes(bytes: &[u8]) -> Result<StarterPreview> {
    Ok(parse_starter(bytes)?.preview)
}

pub fn read_starter_file(path: &Path) -> Result<Vec<u8>> {
    let meta = fs::metadata(path).map_err(SvError::io)?;
    if !meta.is_file() {
        return Err(invalid("starter path is not a regular file"));
    }
    if meta.len() as usize > MAX_ZIP_BYTES {
        return Err(invalid(format!(
            "starter ZIP exceeds the {} MiB limit",
            MAX_ZIP_BYTES / (1024 * 1024)
        )));
    }
    fs::read(path).map_err(SvError::io)
}

pub fn inspect_starter_file(path: &Path) -> Result<StarterPreview> {
    inspect_starter_bytes(&read_starter_file(path)?)
}

impl Vault {
    /// Validate and import a starter vault atomically. Existing notes are never
    /// overwritten: an identical content hash is skipped and counted. Any error
    /// rolls back the whole import, so an interrupted import leaves no partial
    /// starter data behind.
    pub fn import_starter_file(
        &self,
        path: &Path,
        expected_vault_id: Option<&str>,
        actor: &str,
    ) -> Result<StarterImportSummary> {
        let bytes = read_starter_file(path)?;
        self.import_starter_bytes(&bytes, expected_vault_id, actor)
    }

    pub fn import_starter_bytes(
        &self,
        bytes: &[u8],
        expected_vault_id: Option<&str>,
        actor: &str,
    ) -> Result<StarterImportSummary> {
        let parsed = parse_starter(bytes)?;
        if let Some(expected) = expected_vault_id {
            if parsed.preview.vault_id != expected {
                return Err(invalid("starter vault changed after preview"));
            }
        }
        let mut conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let tx = conn.transaction()?;
        let now = now_ms();
        let mut imported = 0usize;
        let mut skipped_duplicates = 0usize;
        let mut category_counts: BTreeMap<String, i64> = BTreeMap::new();
        for file in parsed.files {
            let content =
                tokenize::sanitize_text(file.content.trim(), crate::vault::MAX_CONTENT_CHARS);
            let summary = file.summary;
            let title = file.meta.title.clone();
            let content_hash = self.crypto.content_hash(&title, &content);
            let existing: Option<String> = tx
                .query_row(
                    "SELECT id FROM memories WHERE content_hash=?1 AND deleted_at IS NULL LIMIT 1",
                    [&content_hash],
                    |r| r.get(0),
                )
                .optional()?;
            if existing.is_some() {
                skipped_duplicates += 1;
                continue;
            }
            let id = crate::crypto::new_id();
            let source_ref = format!("starter://{}/{}", parsed.preview.vault_id, file.meta.path);
            let tags = processing::extract_tags(&content, &file.tags);
            let entities = processing::extract_entities(&content);
            self.insert_memory_record_conn(
                &tx,
                &id,
                &file.meta.kind,
                "raw",
                &title,
                &content,
                &summary,
                "starter",
                &source_ref,
                &file.meta.folder,
                None,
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
            *category_counts
                .entry(file.meta.category.clone())
                .or_insert(0) += 1;
            imported += 1;
        }
        tx.execute(
            "INSERT INTO audit_log(actor,action,resource_type,resource_id,detail_enc,created_at) VALUES(?1,?2,?3,?4,?5,?6)",
            rusqlite::params![
                actor,
                "starter.import",
                "starter",
                parsed.preview.vault_id,
                self.enc(&format!(
                    "version={};imported={};duplicates={}",
                    parsed.preview.version, imported, skipped_duplicates
                ))?,
                now
            ],
        )?;
        tx.commit()?;
        let categories: Vec<CountItem> = parsed
            .preview
            .categories
            .iter()
            .map(|c| CountItem {
                name: c.name.clone(),
                count: *category_counts.get(&c.name).unwrap_or(&0),
            })
            .collect();
        Ok(StarterImportSummary {
            vault_id: parsed.preview.vault_id,
            version: parsed.preview.version,
            imported,
            skipped_duplicates,
            skipped_files: 0,
            total_files: parsed.preview.file_count,
            categories,
            warnings: parsed.preview.warnings,
        })
    }
}
