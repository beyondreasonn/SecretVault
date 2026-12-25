//! Core vault: encrypted SQLite storage, projects, memories, versions, and audit.
//! The vault type, lifecycle, search, graph and MCP live in focused modules
//! using `impl Vault` blocks over the same connection mutex.

use std::collections::BTreeMap;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use rusqlite::{params, Connection, OptionalExtension, Row};

use crate::crypto::{normalize_content, VaultCrypto};
use crate::db;
use crate::error::{Result, SvError};
use crate::models::*;
use crate::now_ms;
use crate::processing;
use crate::progress::{check_cancel, OperationGuard};
use crate::tokenize;

/// Retained for API compatibility with older callers. SecretVault no longer
/// imposes arbitrary title/content/summary/source/folder/attachment caps; the
/// only bounds are device storage and SQLite/technical format constraints.
pub const MAX_TITLE_CHARS: usize = usize::MAX;
pub const MAX_CONTENT_CHARS: usize = usize::MAX;
pub const MAX_SUMMARY_CHARS: usize = usize::MAX;
pub const MAX_SOURCE_REF_CHARS: usize = usize::MAX;
pub const MAX_FOLDER_CHARS: usize = usize::MAX;
pub const MAX_ATTACHMENT_BYTES: usize = usize::MAX;

pub const MEMORY_STATUSES: &[&str] = &[
    "active",
    "needs_review",
    "confirmed",
    "archived",
    "superseded",
];

/// Pre-decrypted, per-document retrieval features. Keeping these in memory
/// avoids re-decrypting and re-tokenizing the whole vault for every search;
/// the cache is dropped with the Vault when the app locks (`nativeClose`).
pub(crate) struct CachedDoc {
    pub(crate) fingerprint: u64,
    pub(crate) title: String,
    pub(crate) summary: String,
    pub(crate) content: String,
    pub(crate) title_l: String,
    pub(crate) summary_l: String,
    pub(crate) content_l: String,
    pub(crate) tags: Vec<String>,
    pub(crate) tokens: Vec<String>,
    pub(crate) vector: Vec<f32>,
    pub(crate) bytes: usize,
}

/// Bounded LRU cache of decrypted search documents. Full-text search caches
/// title/summary/content plus token and vector features; without a byte budget
/// a single global semantic scan on a large vault would retain every decrypted
/// memory for the lifetime of the open vault on a low-RAM phone.
pub(crate) const SEARCH_CACHE_BUDGET_BYTES: usize = 12 * 1024 * 1024;

struct CacheEntry {
    id: Arc<str>,
    doc: Arc<CachedDoc>,
    tick: u64,
}

/// Keys and LRU values are shared `Arc<str>` handles, so a cache hit bumps the
/// recency order by refcount only instead of allocating two strings per
/// candidate row on every search pass.
#[derive(Default)]
pub(crate) struct SearchCache {
    entries: HashMap<Arc<str>, CacheEntry>,
    pub(crate) bytes: usize,
    order: BTreeMap<u64, Arc<str>>,
    next_tick: u64,
}

impl SearchCache {
    pub(crate) fn get(&mut self, id: &str) -> Option<Arc<CachedDoc>> {
        self.next_tick = self.next_tick.wrapping_add(1);
        let new_tick = self.next_tick;
        let entry = self.entries.get_mut(id)?;
        let old_tick = entry.tick;
        entry.tick = new_tick;
        let doc = entry.doc.clone();
        let key = entry.id.clone();
        self.order.remove(&old_tick);
        self.order.insert(new_tick, key);
        Some(doc)
    }

    pub(crate) fn insert(&mut self, id: String, doc: Arc<CachedDoc>, budget_bytes: usize) {
        let key: Arc<str> = Arc::from(id);
        if let Some(old) = self.entries.remove(key.as_ref()) {
            self.bytes = self.bytes.saturating_sub(old.doc.bytes);
            self.order.remove(&old.tick);
        }
        if doc.bytes > budget_bytes {
            return;
        }
        self.next_tick = self.next_tick.wrapping_add(1);
        let tick = self.next_tick;
        self.bytes = self.bytes.saturating_add(doc.bytes);
        self.entries.insert(
            key.clone(),
            CacheEntry {
                id: key.clone(),
                doc,
                tick,
            },
        );
        self.order.insert(tick, key);
        while self.bytes > budget_bytes {
            let Some((&old_tick, _)) = self.order.iter().next() else {
                break;
            };
            let Some(old_id) = self.order.remove(&old_tick) else {
                break;
            };
            if let Some(old) = self.entries.remove(old_id.as_ref()) {
                self.bytes = self.bytes.saturating_sub(old.doc.bytes);
            }
        }
    }

    pub(crate) fn remove(&mut self, id: &str) {
        if let Some(old) = self.entries.remove(id) {
            self.bytes = self.bytes.saturating_sub(old.doc.bytes);
            self.order.remove(&old.tick);
        }
    }
}

/// Attachment blobs currently being encrypted before their database row is
/// committed. Opening a second handle to the same vault must not treat these
/// live staged files as crash leftovers.
static ACTIVE_STAGED_FILES: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();

pub(crate) fn active_staged_files() -> &'static Mutex<HashSet<PathBuf>> {
    ACTIVE_STAGED_FILES.get_or_init(|| Mutex::new(HashSet::new()))
}

pub struct Vault {
    pub db_path: PathBuf,
    pub attachments_dir: PathBuf,
    pub(crate) crypto: VaultCrypto,
    pub(crate) conn: Mutex<Connection>,
    pub(crate) http_server: Mutex<Option<crate::http::HttpServerHandle>>,
    pub(crate) search_cache: Mutex<SearchCache>,
    pub(crate) graph_cache: Mutex<Option<crate::graph::GraphCacheEntry>>,
    pub(crate) operations: crate::progress::OperationRegistry,
}

#[derive(Debug, Clone)]
pub(crate) struct RawMemory {
    pub id: String,
    pub kind: String,
    pub layer: String,
    pub title_enc: String,
    pub content_enc: String,
    pub summary_enc: String,
    pub source_type: String,
    pub source_ref_enc: String,
    pub folder_enc: String,
    pub project_id: Option<String>,
    pub project_name_enc: Option<String>,
    pub status: String,
    pub sensitivity: String,
    pub locked: bool,
    pub pinned: bool,
    pub importance: f64,
    pub confidence: f64,
    pub deleted_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
    pub revision: i64,
    pub content_hash: String,
    pub attachment_count: i64,
}

pub(crate) const MEMORY_SELECT: &str = "SELECT m.id,m.kind,m.layer,m.title_enc,m.content_enc,m.summary_enc,m.source_type,m.source_ref_enc,m.folder_enc,m.project_id,p.name_enc,m.status,m.sensitivity,m.locked,m.pinned,m.importance,m.confidence,m.deleted_at,m.created_at,m.updated_at,m.revision,m.content_hash,(SELECT COUNT(*) FROM attachments a WHERE a.memory_id=m.id) FROM memories m LEFT JOIN projects p ON p.id=m.project_id";

/// Same column layout as `MEMORY_SELECT` but omits the encrypted body, which is
/// the largest column. Used for search candidate scans; bodies are loaded one
/// row at a time only when a document is not yet in the feature cache.
pub(crate) const MEMORY_SELECT_LIGHT: &str = "SELECT m.id,m.kind,m.layer,m.title_enc,'' AS content_enc,m.summary_enc,m.source_type,m.source_ref_enc,m.folder_enc,m.project_id,p.name_enc,m.status,m.sensitivity,m.locked,m.pinned,m.importance,m.confidence,m.deleted_at,m.created_at,m.updated_at,m.revision,m.content_hash,(SELECT COUNT(*) FROM attachments a WHERE a.memory_id=m.id) FROM memories m LEFT JOIN projects p ON p.id=m.project_id";

impl RawMemory {
    pub(crate) fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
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
            project_id: row.get(9)?,
            project_name_enc: row.get(10)?,
            status: row.get(11)?,
            sensitivity: row.get(12)?,
            locked: row.get::<_, i64>(13)? != 0,
            pinned: row.get::<_, i64>(14)? != 0,
            importance: row.get(15)?,
            confidence: row.get(16)?,
            deleted_at: row.get(17)?,
            created_at: row.get(18)?,
            updated_at: row.get(19)?,
            revision: row.get(20)?,
            content_hash: row.get(21)?,
            attachment_count: row.get(22)?,
        })
    }
}

// ---------- validation ----------

pub(crate) fn validate_enum(field: &str, value: &str, allowed: &[&str]) -> Result<()> {
    if allowed.contains(&value) {
        Ok(())
    } else {
        Err(SvError::invalid(format!(
            "invalid {field}: must be one of {}",
            allowed.join(", ")
        )))
    }
}

pub(crate) fn validate_unit(field: &str, value: f64) -> Result<f64> {
    if value.is_finite() && (0.0..=1.0).contains(&value) {
        Ok(value)
    } else {
        Err(SvError::invalid(format!(
            "{field} must be a number between 0 and 1"
        )))
    }
}

pub(crate) fn validate_color(color: &str) -> Result<String> {
    let c = color.trim();
    let ok =
        c.len() == 7 && c.starts_with('#') && c.chars().skip(1).all(|ch| ch.is_ascii_hexdigit());
    if ok {
        Ok(c.to_uppercase())
    } else {
        Err(SvError::invalid("color must be a #RRGGBB hex string"))
    }
}

/// Normalize a logical folder path for imported vaults. Rejects traversal
/// segments and strips empty components so the value is safe to display and
/// use as a filter.
pub(crate) fn normalize_folder(raw: &str) -> Result<String> {
    let mut parts = Vec::new();
    for seg in raw.replace('\\', "/").split('/') {
        let seg = seg.trim();
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return Err(SvError::invalid("folder path cannot contain '..'"));
        }
        let clean = tokenize::sanitize_text(seg, usize::MAX);
        let clean = clean.trim();
        if !clean.is_empty() {
            parts.push(clean.to_string());
        }
    }
    Ok(parts.join("/"))
}

pub(crate) fn clean_title(title: &str, content: &str) -> String {
    let t = tokenize::sanitize_text(title.trim(), MAX_TITLE_CHARS);
    if !t.is_empty() {
        return t;
    }
    let first_line = content
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    let fallback = tokenize::sanitize_text(first_line, usize::MAX);
    if fallback.is_empty() {
        "Untitled".to_string()
    } else {
        fallback
    }
}

// ---------- open / setup ----------

impl Vault {
    pub fn open(
        db_path: impl AsRef<Path>,
        attachments_dir: impl AsRef<Path>,
        master: [u8; 32],
    ) -> Result<Self> {
        let db_path = db_path.as_ref().to_path_buf();
        let attachments_dir = attachments_dir.as_ref().to_path_buf();
        if let Some(parent) = db_path.parent() {
            fs::create_dir_all(parent)?;
            restrict_dir(parent);
        }
        fs::create_dir_all(&attachments_dir)?;
        restrict_dir(&attachments_dir);
        let crypto = VaultCrypto::new(master)?;
        let mut conn = Connection::open(&db_path)?;
        db::migrate(&mut conn)?;
        let vault = Self {
            db_path,
            attachments_dir,
            crypto,
            conn: Mutex::new(conn),
            http_server: Mutex::new(None),
            search_cache: Mutex::new(SearchCache::default()),
            graph_cache: Mutex::new(None),
            operations: crate::progress::OperationRegistry::new(),
        };
        {
            let conn = vault
                .conn
                .lock()
                .map_err(|_| SvError::storage("database lock poisoned"))?;
            if vault.meta_get(&conn, "device_id")?.is_none() {
                let device_id = crate::crypto::new_id();
                vault.meta_set(&conn, "device_id", &device_id)?;
            }
            // Interrupted-import recovery: remove encrypted attachment blobs
            // that are not referenced by any committed attachment row. This
            // only runs while opening the vault, before requests are served.
            let mut referenced = HashSet::new();
            {
                let mut stmt = conn.prepare("SELECT storage_name FROM attachments")?;
                let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
                for r in rows {
                    referenced.insert(r?);
                }
            }
            // Keep the active-staging lock while scanning so a concurrent
            // upload cannot register its file between the check and removal.
            let active = active_staged_files()
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if let Ok(entries) = fs::read_dir(&vault.attachments_dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if !path.is_file() {
                        continue;
                    }
                    let name = entry.file_name().to_string_lossy().to_string();
                    if name.ends_with(".sv")
                        && !referenced.contains(&name)
                        && !active.contains(&path)
                    {
                        let _ = fs::remove_file(path);
                    }
                }
            }
        }
        Ok(vault)
    }

    pub fn open_hex(
        db_path: impl AsRef<Path>,
        attachments_dir: impl AsRef<Path>,
        key_hex: &str,
    ) -> Result<Self> {
        let bytes =
            hex::decode(key_hex.trim()).map_err(|_| SvError::invalid("master key must be hex"))?;
        if bytes.len() != 32 {
            return Err(SvError::invalid(
                "master key must be 32 bytes (64 hex characters)",
            ));
        }
        let mut master = [0u8; 32];
        master.copy_from_slice(&bytes);
        Self::open(db_path, attachments_dir, master)
    }

    pub(crate) fn invalidate_search_doc(&self, memory_id: &str) {
        if let Ok(mut cache) = self.search_cache.lock() {
            cache.remove(memory_id);
        }
    }

    pub(crate) fn meta_get(&self, conn: &Connection, key: &str) -> Result<Option<String>> {
        Ok(conn
            .query_row("SELECT value FROM meta WHERE key=?1", [key], |r| {
                r.get::<_, String>(0)
            })
            .optional()?)
    }

    pub(crate) fn meta_set(&self, conn: &Connection, key: &str, value: &str) -> Result<()> {
        conn.execute(
            "INSERT INTO meta(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub(crate) fn enc(&self, s: &str) -> Result<String> {
        self.crypto.encrypt_str(s)
    }

    pub(crate) fn dec(&self, s: &str) -> Result<String> {
        self.crypto.decrypt_str(s)
    }

    pub(crate) fn audit_conn(
        &self,
        conn: &Connection,
        actor: &str,
        action: &str,
        resource_type: &str,
        resource_id: &str,
        detail: &str,
    ) -> Result<()> {
        // Never store memory content, titles, or query text in audit details.
        let safe = tokenize::sanitize_text(detail, usize::MAX);
        let detail_enc = self.enc(&safe)?;
        conn.execute(
            "INSERT INTO audit_log(actor,action,resource_type,resource_id,detail_enc,created_at) VALUES(?1,?2,?3,?4,?5,?6)",
            params![actor, action, resource_type, resource_id, detail_enc, now_ms()],
        )?;
        Ok(())
    }

    pub fn list_audit(&self, limit: i64) -> Result<Vec<AuditEntry>> {
        self.list_audit_page(limit, 0)
    }

    pub fn list_audit_page(&self, limit: i64, offset: i64) -> Result<Vec<AuditEntry>> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let limit = if limit > 0 { limit } else { -1 };
        let offset = offset.max(0);
        let mut stmt = conn.prepare(
            "SELECT id,actor,action,resource_type,resource_id,detail_enc,created_at FROM audit_log ORDER BY id DESC LIMIT ?1 OFFSET ?2",
        )?;
        let rows = stmt.query_map(rusqlite::params![limit, offset], |r| {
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
        let mut out = Vec::new();
        for row in rows {
            let (id, actor, action, resource_type, resource_id, detail_enc, created_at) = row?;
            out.push(AuditEntry {
                id,
                actor,
                action,
                resource_type,
                resource_id,
                detail: self.dec(&detail_enc).unwrap_or_default(),
                created_at,
            });
        }
        Ok(out)
    }

    // ---------- tags / entities / tokens ----------

    pub(crate) fn ensure_tag(&self, conn: &Connection, name: &str) -> Result<i64> {
        let norm = tokenize::normalize_tag(name);
        if norm.len() < 2 {
            return Err(SvError::invalid("tag is too short"));
        }
        let hash = self.crypto.tag_hash(&norm);
        if let Some(id) = conn
            .query_row("SELECT id FROM tags WHERE name_hash=?1", [&hash], |r| {
                r.get::<_, i64>(0)
            })
            .optional()?
        {
            return Ok(id);
        }
        let enc = self.enc(&norm)?;
        conn.execute(
            "INSERT INTO tags(name_hash,name_enc,created_at) VALUES(?1,?2,?3)",
            params![hash, enc, now_ms()],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub(crate) fn set_memory_tags(
        &self,
        conn: &Connection,
        memory_id: &str,
        tags: &[String],
    ) -> Result<Vec<String>> {
        conn.execute("DELETE FROM memory_tags WHERE memory_id=?1", [memory_id])?;
        let mut normalized = Vec::new();
        let mut seen = HashSet::new();
        for tag in tags {
            let norm = tokenize::normalize_tag(tag);
            if norm.len() < 2 || !seen.insert(norm.clone()) {
                continue;
            }
            let tag_id = self.ensure_tag(conn, &norm)?;
            conn.execute(
                "INSERT OR IGNORE INTO memory_tags(memory_id,tag_id) VALUES(?1,?2)",
                params![memory_id, tag_id],
            )?;
            normalized.push(norm);
        }
        Ok(normalized)
    }

    pub(crate) fn load_tags(&self, conn: &Connection, memory_id: &str) -> Result<Vec<String>> {
        let mut stmt = conn.prepare(
            "SELECT t.name_enc FROM tags t JOIN memory_tags mt ON mt.tag_id=t.id WHERE mt.memory_id=?1 ORDER BY t.id",
        )?;
        let rows = stmt.query_map([memory_id], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(self.dec(&r?)?);
        }
        Ok(out)
    }

    pub(crate) fn load_entities(&self, conn: &Connection, memory_id: &str) -> Result<Vec<String>> {
        let mut stmt = conn.prepare(
            "SELECT e.name_enc FROM entities e JOIN memory_entities me ON me.entity_id=e.id WHERE me.memory_id=?1 ORDER BY e.id",
        )?;
        let rows = stmt.query_map([memory_id], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(self.dec(&r?)?);
        }
        Ok(out)
    }

    pub(crate) fn set_memory_entities(
        &self,
        conn: &Connection,
        memory_id: &str,
        entities: &[String],
    ) -> Result<Vec<String>> {
        conn.execute(
            "DELETE FROM memory_entities WHERE memory_id=?1",
            [memory_id],
        )?;
        let mut kept = Vec::new();
        let mut seen = HashSet::new();
        for entity in entities {
            let name = tokenize::sanitize_text(entity.trim(), usize::MAX);
            if name.chars().count() < 2 {
                continue;
            }
            let key = name.to_lowercase();
            if !seen.insert(key) {
                continue;
            }
            let hash = self.crypto.entity_hash(&name);
            let entity_id: i64 = if let Some(id) = conn
                .query_row("SELECT id FROM entities WHERE name_hash=?1", [&hash], |r| {
                    r.get::<_, i64>(0)
                })
                .optional()?
            {
                id
            } else {
                let enc = self.enc(&name)?;
                conn.execute(
                    "INSERT INTO entities(name_hash,name_enc,kind,created_at) VALUES(?1,?2,'concept',?3)",
                    params![hash, enc, now_ms()],
                )?;
                conn.last_insert_rowid()
            };
            conn.execute(
                "INSERT OR IGNORE INTO memory_entities(memory_id,entity_id) VALUES(?1,?2)",
                params![memory_id, entity_id],
            )?;
            kept.push(name);
        }
        Ok(kept)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn rebuild_tokens(
        &self,
        conn: &Connection,
        memory_id: &str,
        title: &str,
        content: &str,
        summary: &str,
        source_ref: &str,
        tags: &[String],
    ) -> Result<()> {
        conn.execute("DELETE FROM memory_tokens WHERE memory_id=?1", [memory_id])?;
        let mut combined = String::new();
        combined.push_str(title);
        combined.push(' ');
        combined.push_str(summary);
        combined.push(' ');
        combined.push_str(source_ref);
        combined.push(' ');
        combined.push_str(&tags.join(" "));
        combined.push(' ');
        combined.push_str(content);
        let mut stmt = conn
            .prepare("INSERT OR IGNORE INTO memory_tokens(memory_id,token_hash) VALUES(?1,?2)")?;
        for token in tokenize::unique_tokens(&combined) {
            let hash = self.crypto.blind_token(&token);
            stmt.execute(params![memory_id, hash])?;
        }
        Ok(())
    }

    // ---------- projects ----------

    fn project_from_row(&self, row: &Row<'_>) -> rusqlite::Result<Project> {
        let name_enc: String = row.get(1)?;
        let desc_enc: String = row.get(2)?;
        Ok(Project {
            id: row.get(0)?,
            name: self.dec(&name_enc).unwrap_or_default(),
            description: self.dec(&desc_enc).unwrap_or_default(),
            color: row.get(3)?,
            created_at: row.get(4)?,
            updated_at: row.get(5)?,
            archived: row.get::<_, i64>(6)? != 0,
            memory_count: row.get(7)?,
            decision_count: row.get(8)?,
        })
    }

    pub fn list_projects(&self) -> Result<Vec<Project>> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let mut stmt = conn.prepare(
            "SELECT p.id,p.name_enc,p.description_enc,p.color,p.created_at,p.updated_at,p.archived,
             (SELECT COUNT(*) FROM memories m WHERE m.project_id=p.id AND m.deleted_at IS NULL),
             (SELECT COUNT(*) FROM memories m WHERE m.project_id=p.id AND m.deleted_at IS NULL AND m.layer IN ('decision','historical_decision'))
             FROM projects p ORDER BY p.updated_at DESC",
        )?;
        let rows = stmt.query_map([], |r| self.project_from_row(r))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub(crate) fn find_project_id_by_name_conn(
        &self,
        conn: &Connection,
        name: &str,
    ) -> Result<Option<String>> {
        let target = name.trim().to_lowercase();
        let mut stmt = conn.prepare("SELECT id,name_enc FROM projects")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (id, name_enc) = row?;
            let existing = self.dec(&name_enc)?;
            if existing.trim().to_lowercase() == target {
                return Ok(Some(id));
            }
        }
        Ok(None)
    }

    pub(crate) fn insert_project_conn(
        &self,
        conn: &Connection,
        name: &str,
        description: &str,
        color: &str,
    ) -> Result<Project> {
        let name = tokenize::sanitize_text(name.trim(), usize::MAX);
        if name.is_empty() {
            return Err(SvError::invalid("project name is required"));
        }
        let color = validate_color(color)?;
        let desc = tokenize::sanitize_text(description.trim(), usize::MAX);
        let now = now_ms();
        let id = crate::crypto::new_id();
        conn.execute(
            "INSERT INTO projects(id,name_enc,description_enc,color,created_at,updated_at,archived,revision) VALUES(?1,?2,?3,?4,?5,?5,0,1)",
            params![id, self.enc(&name)?, self.enc(&desc)?, color, now],
        )?;
        Ok(Project {
            id,
            name,
            description: desc,
            color,
            created_at: now,
            updated_at: now,
            archived: false,
            memory_count: 0,
            decision_count: 0,
        })
    }

    pub fn create_project(
        &self,
        name: &str,
        description: &str,
        color: &str,
        actor: &str,
    ) -> Result<Project> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        if self.find_project_id_by_name_conn(&conn, name)?.is_some() {
            return Err(SvError::conflict("a project with that name already exists"));
        }
        let project = self.insert_project_conn(&conn, name, description, color)?;
        self.audit_conn(&conn, actor, "project.create", "project", &project.id, "")?;
        Ok(project)
    }

    pub fn update_project(
        &self,
        id: &str,
        name: Option<&str>,
        description: Option<&str>,
        color: Option<&str>,
        archived: Option<bool>,
        actor: &str,
    ) -> Result<Project> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let row = conn
            .query_row(
                "SELECT name_enc,description_enc,color,archived,created_at,updated_at FROM projects WHERE id=?1",
                [id],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, i64>(3)? != 0, r.get::<_, i64>(4)?, r.get::<_, i64>(5)?)),
            )
            .optional()?
            .ok_or_else(|| SvError::not_found("project"))?;
        let mut new_name = self.dec(&row.0)?;
        let mut new_desc = self.dec(&row.1)?;
        let mut new_color = row.2.clone();
        let mut new_archived = row.3;
        if let Some(n) = name {
            let clean = tokenize::sanitize_text(n.trim(), usize::MAX);
            if clean.is_empty() {
                return Err(SvError::invalid("project name is required"));
            }
            if let Some(existing) = self.find_project_id_by_name_conn(&conn, &clean)? {
                if existing != id {
                    return Err(SvError::conflict("a project with that name already exists"));
                }
            }
            new_name = clean;
        }
        if let Some(d) = description {
            new_desc = tokenize::sanitize_text(d.trim(), usize::MAX);
        }
        if let Some(c) = color {
            new_color = validate_color(c)?;
        }
        if let Some(a) = archived {
            new_archived = a;
        }
        let now = now_ms();
        conn.execute(
            "UPDATE projects SET name_enc=?1,description_enc=?2,color=?3,archived=?4,updated_at=?5,revision=revision+1 WHERE id=?6",
            params![self.enc(&new_name)?, self.enc(&new_desc)?, new_color, new_archived as i64, now, id],
        )?;
        self.audit_conn(&conn, actor, "project.update", "project", id, "")?;
        Ok(Project {
            id: id.to_string(),
            name: new_name,
            description: new_desc,
            color: new_color,
            created_at: row.4,
            updated_at: now,
            archived: new_archived,
            memory_count: 0,
            decision_count: 0,
        })
    }

    pub fn delete_project(&self, id: &str, actor: &str) -> Result<ProjectDeleteSummary> {
        self.delete_project_with_op(id, actor, None)
    }

    pub fn delete_project_with_op(
        &self,
        id: &str,
        actor: &str,
        op: Option<&OperationGuard>,
    ) -> Result<ProjectDeleteSummary> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        if let Some(op) = op {
            op.set_stage("checking", "Checking project graph");
            check_cancel(Some(op), None)?;
        }
        let exists: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM projects WHERE id=?1)",
            [id],
            |r| r.get(0),
        )?;
        if !exists {
            return Err(SvError::not_found("project"));
        }
        let memories_unassigned: usize = conn.query_row(
            "SELECT COUNT(*) FROM memories WHERE project_id=?1",
            [id],
            |r| r.get::<_, i64>(0),
        )? as usize;
        let attachments_preserved: usize = conn.query_row(
            "SELECT COUNT(*) FROM attachments a JOIN memories m ON m.id=a.memory_id WHERE m.project_id=?1",
            [id],
            |r| r.get::<_, i64>(0),
        )? as usize;
        let relationships_removed: usize = conn.query_row(
            "SELECT COUNT(*) FROM relationships r WHERE r.project_id=? \
             OR EXISTS(SELECT 1 FROM memories m WHERE m.id=r.from_id AND m.project_id=?) \
             OR EXISTS(SELECT 1 FROM memories m WHERE m.id=r.to_id AND m.project_id=?)",
            params![id, id, id],
            |r| r.get::<_, i64>(0),
        )? as usize;
        let preferences_removed: usize = conn.query_row(
            "SELECT COUNT(*) FROM graph_preferences WHERE project_id=?1",
            [id],
            |r| r.get::<_, i64>(0),
        )? as usize;

        if let Some(op) = op {
            op.set_stage("deleting", "Unlinking project graph");
            let total =
                (relationships_removed + preferences_removed + memories_unassigned + 1) as u64;
            op.set_progress(0, total.max(1));
            check_cancel(Some(op), None)?;
        }
        let tx = conn.unchecked_transaction()?;
        // The project graph is removed with its project, while memories and
        // their attachments are preserved as unassigned vault content. The
        // database trigger also removes links when a memory becomes unassigned.
        tx.execute(
            "DELETE FROM relationships WHERE project_id=? \
             OR EXISTS(SELECT 1 FROM memories m WHERE m.id=relationships.from_id AND m.project_id=?) \
             OR EXISTS(SELECT 1 FROM memories m WHERE m.id=relationships.to_id AND m.project_id=?)",
            params![id, id, id],
        )?;
        tx.execute("DELETE FROM graph_preferences WHERE project_id=?1", [id])?;
        tx.execute("DELETE FROM projects WHERE id=?1", [id])?;
        self.audit_conn(
            &tx,
            actor,
            "project.delete",
            "project",
            id,
            &format!(
                "unassigned={memories_unassigned};attachments={attachments_preserved};relationships_removed={relationships_removed};preferences_removed={preferences_removed}"
            ),
        )?;
        if let Some(op) = op {
            check_cancel(Some(op), None)?;
            // Once the commit starts the graph change is atomic and must finish.
            op.set_cancellable(false);
        }
        tx.commit()?;
        if let Some(op) = op {
            let total =
                (relationships_removed + preferences_removed + memories_unassigned + 1) as u64;
            op.set_progress(total, total);
        }
        Ok(ProjectDeleteSummary {
            deleted: true,
            id: id.to_string(),
            memories_unassigned,
            attachments_preserved,
            relationships_removed,
            preferences_removed,
        })
    }

    pub(crate) fn resolve_project_conn(
        &self,
        conn: &Connection,
        project_id: Option<&str>,
        project_name: Option<&str>,
        create_if_missing: bool,
    ) -> Result<Option<String>> {
        if let Some(pid) = project_id {
            let pid = pid.trim();
            if pid.is_empty() {
                return Ok(None);
            }
            let exists: bool = conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM projects WHERE id=?1)",
                [pid],
                |r| r.get(0),
            )?;
            if !exists {
                return Err(SvError::not_found("project"));
            }
            return Ok(Some(pid.to_string()));
        }
        if let Some(name) = project_name {
            let name = name.trim();
            if name.is_empty() {
                return Ok(None);
            }
            if let Some(id) = self.find_project_id_by_name_conn(conn, name)? {
                return Ok(Some(id));
            }
            if create_if_missing {
                let p = self.insert_project_conn(conn, name, "", "#8B5CF6")?;
                return Ok(Some(p.id));
            }
            return Err(SvError::not_found("project"));
        }
        Ok(None)
    }

    // ---------- memory row helpers ----------

    pub(crate) fn fetch_raw_memory(
        &self,
        conn: &Connection,
        id: &str,
        include_deleted: bool,
    ) -> Result<RawMemory> {
        let sql = format!("{MEMORY_SELECT} WHERE m.id=?1");
        let raw = conn.query_row(&sql, [id], RawMemory::from_row).optional()?;
        match raw {
            Some(r) if include_deleted || r.deleted_at.is_none() => Ok(r),
            _ => Err(SvError::not_found("memory")),
        }
    }

    pub(crate) fn summary_from_raw(
        &self,
        conn: &Connection,
        raw: &RawMemory,
    ) -> Result<MemorySummary> {
        Ok(MemorySummary {
            id: raw.id.clone(),
            kind: raw.kind.clone(),
            layer: raw.layer.clone(),
            title: self.dec(&raw.title_enc)?,
            summary: self.dec(&raw.summary_enc)?,
            source_type: raw.source_type.clone(),
            source_ref: self.dec(&raw.source_ref_enc)?,
            folder: self.dec(&raw.folder_enc)?,
            project_id: raw.project_id.clone(),
            project_name: match &raw.project_name_enc {
                Some(e) => Some(self.dec(e)?),
                None => None,
            },
            status: raw.status.clone(),
            sensitivity: raw.sensitivity.clone(),
            locked: raw.locked,
            pinned: raw.pinned,
            importance: raw.importance,
            confidence: raw.confidence,
            created_at: raw.created_at,
            updated_at: raw.updated_at,
            revision: raw.revision,
            tags: self.load_tags(conn, &raw.id)?,
            attachment_count: raw.attachment_count,
        })
    }

    pub(crate) fn labels_for_ids(
        &self,
        conn: &Connection,
        ids: &[String],
    ) -> Result<std::collections::HashMap<String, String>> {
        let mut map = std::collections::HashMap::new();
        for id in ids {
            if map.contains_key(id) {
                continue;
            }
            let enc: Option<String> = conn
                .query_row("SELECT title_enc FROM memories WHERE id=?1", [id], |r| {
                    r.get(0)
                })
                .optional()?;
            let label = match enc {
                Some(e) => self.dec(&e).unwrap_or_else(|_| "(unreadable)".into()),
                None => {
                    let pname: Option<String> = conn
                        .query_row("SELECT name_enc FROM projects WHERE id=?1", [id], |r| {
                            r.get(0)
                        })
                        .optional()?;
                    match pname {
                        Some(e) => self.dec(&e).unwrap_or_else(|_| "(unreadable)".into()),
                        None => "(deleted)".into(),
                    }
                }
            };
            map.insert(id.clone(), label);
        }
        Ok(map)
    }

    pub(crate) fn relationships_for(
        &self,
        conn: &Connection,
        memory_id: &str,
    ) -> Result<Vec<Relationship>> {
        let mut stmt = conn.prepare(
            "SELECT id,from_id,to_id,relation,confidence,confirmed,origin,evidence_enc,created_at
             FROM relationships WHERE from_id=?1 OR to_id=?1 ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map([memory_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, f64>(4)?,
                r.get::<_, i64>(5)? != 0,
                r.get::<_, String>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, i64>(8)?,
            ))
        })?;
        let mut raws = Vec::new();
        for r in rows {
            raws.push(r?);
        }
        let mut ids = Vec::new();
        for r in &raws {
            ids.push(r.1.clone());
            ids.push(r.2.clone());
        }
        let labels = self.labels_for_ids(conn, &ids)?;
        let mut out = Vec::new();
        for (
            id,
            from_id,
            to_id,
            relation,
            confidence,
            confirmed,
            origin,
            evidence_enc,
            created_at,
        ) in raws
        {
            out.push(Relationship {
                id,
                from_id: from_id.clone(),
                to_id: to_id.clone(),
                relation,
                confidence,
                confirmed,
                origin,
                evidence: self.dec(&evidence_enc)?,
                created_at,
                from_label: labels.get(&from_id).cloned().unwrap_or_default(),
                to_label: labels.get(&to_id).cloned().unwrap_or_default(),
            });
        }
        Ok(out)
    }

    /// Relationships for `memory_id` with links to inaccessible (locked or
    /// sensitive) memories removed, including their labels. Used for AI/MCP
    /// responses so relationship metadata cannot leak protected memories.
    pub(crate) fn relationships_for_filtered(
        &self,
        conn: &Connection,
        memory_id: &str,
        include_sensitive: bool,
        include_locked: bool,
    ) -> Result<Vec<Relationship>> {
        let rels = self.relationships_for(conn, memory_id)?;
        let mut out = Vec::with_capacity(rels.len());
        for rel in rels {
            let other = if rel.from_id == memory_id {
                &rel.to_id
            } else {
                &rel.from_id
            };
            if other == memory_id {
                out.push(rel);
                continue;
            }
            match self.fetch_raw_memory(conn, other, false) {
                Ok(raw)
                    if (include_locked || !raw.locked)
                        && (include_sensitive || raw.sensitivity == "normal") =>
                {
                    out.push(rel);
                }
                _ => {}
            }
        }
        Ok(out)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn ensure_relationship_conn(
        &self,
        conn: &Connection,
        from_id: &str,
        to_id: &str,
        relation: &str,
        confidence: f64,
        confirmed: bool,
        origin: &str,
        evidence: &str,
    ) -> Result<Option<String>> {
        if from_id == to_id {
            return Ok(None);
        }
        // Relationships are owned by one logical scope. Global (unassigned)
        // memories may link to each other, and project memories may link within
        // the same project, but never across a project boundary.
        let from_project: Option<String> = conn
            .query_row(
                "SELECT project_id FROM memories WHERE id=?1",
                [from_id],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        let to_project: Option<String> = conn
            .query_row(
                "SELECT project_id FROM memories WHERE id=?1",
                [to_id],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        if from_project.is_none() && !memory_exists(conn, from_id)? {
            return Ok(None);
        }
        if to_project.is_none() && !memory_exists(conn, to_id)? {
            return Ok(None);
        }
        if from_project != to_project {
            return Ok(None);
        }
        let existing: Option<String> = conn
            .query_row(
                "SELECT id FROM relationships WHERE from_id=?1 AND to_id=?2 AND relation=?3",
                params![from_id, to_id, relation],
                |r| r.get(0),
            )
            .optional()?;
        if existing.is_some() {
            let _ = conn.execute(
                "UPDATE relationships SET project_id=?1 WHERE from_id=?2 AND to_id=?3 AND relation=?4 AND project_id IS NULL",
                params![from_project, from_id, to_id, relation],
            );
            return Ok(None);
        }
        let id = crate::crypto::new_id();
        conn.execute(
            "INSERT INTO relationships(id,from_id,to_id,relation,confidence,confirmed,origin,evidence_enc,created_at,project_id)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![id, from_id, to_id, relation, confidence, confirmed as i64, origin, self.enc(evidence)?, now_ms(), from_project],
        )?;
        Ok(Some(id))
    }

    pub(crate) fn cleanup_cross_project_relationships_conn(
        &self,
        conn: &Connection,
        memory_id: &str,
    ) -> Result<()> {
        // Called when a memory's project membership changes. Any link that
        // would now cross a project boundary is removed (not silently merged
        // into another project), and remaining links are stamped with the
        // shared project scope.
        conn.execute(
            "DELETE FROM relationships
             WHERE (from_id=?1 OR to_id=?1)
               AND COALESCE((SELECT project_id FROM memories WHERE id=relationships.from_id), '')
                 <> COALESCE((SELECT project_id FROM memories WHERE id=relationships.to_id), '')",
            [memory_id],
        )?;
        let new_project: Option<String> = conn
            .query_row(
                "SELECT project_id FROM memories WHERE id=?1",
                [memory_id],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        conn.execute(
            "UPDATE relationships SET project_id=?1
             WHERE (from_id=?2 OR to_id=?2)
               AND COALESCE((SELECT project_id FROM memories WHERE id=relationships.from_id), '')
                 = COALESCE((SELECT project_id FROM memories WHERE id=relationships.to_id), '')",
            params![new_project, memory_id],
        )?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn insert_version_conn(
        &self,
        conn: &Connection,
        memory_id: &str,
        revision: i64,
        title_enc: &str,
        content_enc: &str,
        summary_enc: &str,
        changed_by: &str,
        reason: &str,
        created_at: i64,
    ) -> Result<()> {
        let reason = tokenize::sanitize_text(reason, usize::MAX);
        conn.execute(
            "INSERT INTO memory_versions(memory_id,revision,title_enc,content_enc,summary_enc,changed_by,change_reason,created_at)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
            params![memory_id, revision, title_enc, content_enc, summary_enc, changed_by, reason, created_at],
        )?;
        Ok(())
    }
}

fn memory_exists(conn: &Connection, id: &str) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM memories WHERE id=?1)",
        [id],
        |r| r.get(0),
    )?)
}

pub(crate) fn restrict_dir(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o700));
    }
    #[cfg(not(unix))]
    let _ = path;
}

pub(crate) fn restrict_file(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// Build a normalized lowercase substring for simple in-memory filtering.
pub(crate) fn contains_ci(haystack: &str, needle: &str) -> bool {
    normalize_content(haystack).contains(&normalize_content(needle))
}

// Keep unused import warning-free for functions used by sibling modules.
#[allow(dead_code)]
fn _processing_summary(s: &str) -> String {
    processing::extract_summary(s, 260)
}
