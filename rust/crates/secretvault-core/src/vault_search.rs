//! Listing, hybrid/keyword/vector search, dashboard, and tag queries.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use rusqlite::types::Value as SqlValue;
use rusqlite::{params_from_iter, Connection};

use crate::error::{Result, SvError};
use crate::models::*;
use crate::now_ms;
use crate::tokenize;
use crate::vault::{contains_ci, RawMemory, Vault, MEMORY_SELECT, SEARCH_CACHE_BUDGET_BYTES};

/// Lean search-scoring row. Candidate scans avoid encrypted bodies, document
/// metadata, project joins and per-row attachment subqueries; only fields
/// needed to score cached document features are selected from SQLite.
struct SearchCandidate {
    id: String,
    updated_at: i64,
    importance: f64,
    fingerprint: u64,
}

#[allow(clippy::too_many_arguments)]
fn search_fingerprint(
    updated_at: i64,
    revision: i64,
    content_hash: &str,
    title_enc_len: usize,
    summary_enc_len: usize,
    sensitivity: &str,
) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    let mut mix = |bytes: &[u8]| {
        for b in bytes {
            h ^= *b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
    };
    mix(&updated_at.to_le_bytes());
    mix(&revision.to_le_bytes());
    mix(content_hash.as_bytes());
    mix(&(title_enc_len as u64).to_le_bytes());
    mix(&(summary_enc_len as u64).to_le_bytes());
    mix(sensitivity.as_bytes());
    h
}

#[inline]
fn lexical_and_phrase(
    q_set: &HashSet<String>,
    q_norm: &str,
    doc: &crate::vault::CachedDoc,
) -> (f64, f64) {
    let matched = q_set
        .iter()
        .filter(|t| doc.tokens.binary_search(t).is_ok())
        .count();
    let mut lexical = if q_set.is_empty() {
        0.0
    } else {
        matched as f64 / q_set.len() as f64
    };
    let mut phrase_bonus: f64 = 0.0;
    if doc.title_l == q_norm {
        phrase_bonus += 0.5;
    } else if doc.title_l.contains(q_norm) {
        phrase_bonus += 0.35;
    } else if doc.summary_l.contains(q_norm) {
        phrase_bonus += 0.2;
    } else if doc.content_l.contains(q_norm) {
        phrase_bonus += 0.15;
    }
    lexical = (lexical
        + if lexical > 0.0 {
            phrase_bonus.min(0.4)
        } else {
            0.0
        })
    .clamp(0.0, 1.0);
    (lexical, phrase_bonus)
}

impl Vault {
    pub(crate) fn list_memories_conn(
        &self,
        conn: &Connection,
        filter: &ListFilter,
    ) -> Result<Vec<MemorySummary>> {
        let mut sql = format!("{MEMORY_SELECT} WHERE 1=1");
        let mut vals: Vec<SqlValue> = Vec::new();
        if !filter.include_deleted {
            sql.push_str(" AND m.deleted_at IS NULL");
        }
        if let Some(v) = &filter.project_id {
            if !v.trim().is_empty() {
                sql.push_str(" AND m.project_id = ?");
                vals.push(SqlValue::Text(v.trim().to_string()));
            }
        }
        if let Some(v) = &filter.kind {
            sql.push_str(" AND m.kind = ?");
            vals.push(SqlValue::Text(v.clone()));
        }
        if let Some(v) = &filter.layer {
            sql.push_str(" AND m.layer = ?");
            vals.push(SqlValue::Text(v.clone()));
        }
        if let Some(v) = &filter.status {
            sql.push_str(" AND m.status = ?");
            vals.push(SqlValue::Text(v.clone()));
        }
        if let Some(v) = &filter.sensitivity {
            sql.push_str(" AND m.sensitivity = ?");
            vals.push(SqlValue::Text(v.clone()));
        }
        if let Some(v) = filter.locked {
            sql.push_str(" AND m.locked = ?");
            vals.push(SqlValue::Integer(v as i64));
        }
        if let Some(tag) = &filter.tag {
            let norm = tokenize::normalize_tag(tag);
            if norm.len() >= 2 {
                sql.push_str(" AND EXISTS (SELECT 1 FROM memory_tags mt JOIN tags t ON t.id=mt.tag_id WHERE mt.memory_id=m.id AND t.name_hash=?)");
                vals.push(SqlValue::Text(self.crypto.tag_hash(&norm)));
            }
        }
        let sort = filter.sort.as_deref().unwrap_or("updated_desc");
        match sort {
            "created_desc" => sql.push_str(" ORDER BY m.created_at DESC, m.id DESC"),
            "importance_desc" => {
                sql.push_str(" ORDER BY m.pinned DESC, m.importance DESC, m.updated_at DESC")
            }
            _ => sql.push_str(" ORDER BY m.pinned DESC, m.updated_at DESC, m.id DESC"),
        }
        let limit = filter.limit.filter(|l| *l > 0).unwrap_or(-1);
        let offset = filter.offset.unwrap_or(0).max(0);
        let query_filter = filter
            .query
            .as_deref()
            .map(str::trim)
            .filter(|q| !q.is_empty());
        let folder_filter = filter
            .folder
            .as_deref()
            .map(str::trim)
            .filter(|f| !f.is_empty());
        let needs_scan = query_filter.is_some() || folder_filter.is_some();
        if !needs_scan {
            sql.push_str(" LIMIT ? OFFSET ?");
            vals.push(SqlValue::Integer(limit));
            vals.push(SqlValue::Integer(offset));
        }
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(vals.iter()), RawMemory::from_row)?;
        let wanted_end = if needs_scan && limit > 0 {
            offset.max(0) as usize + limit as usize
        } else {
            usize::MAX
        };
        let mut out = Vec::new();
        for row in rows {
            let raw = row?;
            if let Some(folder) = folder_filter {
                let resolved = self.dec(&raw.folder_enc)?;
                let matches = if folder.eq_ignore_ascii_case("Unfiled") {
                    resolved.trim().is_empty()
                } else {
                    resolved == folder
                };
                if !matches {
                    continue;
                }
            }
            if let Some(q) = query_filter {
                let title = self.dec(&raw.title_enc)?;
                let summary = self.dec(&raw.summary_enc)?;
                // Only decrypt the body for query scans, not folder-only views.
                let content = self.dec(&raw.content_enc)?;
                let tags = self.load_tags(conn, &raw.id)?;
                let hit = contains_ci(&title, q)
                    || contains_ci(&summary, q)
                    || contains_ci(&content, q)
                    || tags.iter().any(|t| contains_ci(t, q));
                if !hit {
                    continue;
                }
            }
            out.push(self.summary_from_raw(conn, &raw)?);
            // Results are already ordered; stop once offset+limit matches exist
            // instead of decrypting the whole 2000-row scan window.
            if needs_scan && out.len() >= wanted_end {
                break;
            }
        }
        drop(stmt);
        if needs_scan {
            let start = offset.max(0) as usize;
            let end = if limit > 0 {
                (start + limit as usize).min(out.len())
            } else {
                out.len()
            };
            if start >= out.len() {
                out.clear();
            } else {
                out = out[start..end].to_vec();
            }
        }
        Ok(out)
    }

    pub fn list_memories(&self, filter: &ListFilter) -> Result<Vec<MemorySummary>> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        self.list_memories_conn(&conn, filter)
    }

    /// Aggregate folder counts using only the encrypted folder path, source
    /// type and update timestamp. Avoids decrypting summaries/tags/content in
    /// Kotlin for every memory just to show folder rows.
    pub fn folder_overview(&self) -> Result<FolderOverview> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let mut stmt = conn.prepare(
            "SELECT folder_enc, source_type, updated_at FROM memories WHERE deleted_at IS NULL",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })?;
        let mut counts: std::collections::HashMap<String, (i64, i64)> =
            std::collections::HashMap::new();
        let mut total_memories = 0i64;
        for row in rows {
            let (folder_enc, _source_type, updated_at) = row?;
            let resolved = self.dec(&folder_enc)?;
            let name = if resolved.trim().is_empty() {
                "Unfiled".to_string()
            } else {
                resolved
            };
            total_memories += 1;
            let entry = counts.entry(name).or_insert((0, 0));
            entry.0 += 1;
            if updated_at > entry.1 {
                entry.1 = updated_at;
            }
        }
        let mut folders: Vec<FolderSummary> = counts
            .into_iter()
            .map(|(name, (count, last_updated_at))| FolderSummary {
                name,
                count,
                last_updated_at,
            })
            .collect();
        folders.sort_by_key(|a| a.name.to_lowercase());
        Ok(FolderOverview {
            total_memories,
            folders,
        })
    }

    /// List documents/imported material in Rust so the viewer does not fetch
    /// and filter hundreds of unrelated memories in Kotlin. Ordering matches
    /// the previous viewer (most recently updated first).
    pub fn list_documents(&self, limit: Option<i64>) -> Result<Vec<MemorySummary>> {
        self.list_documents_page(limit, 0)
    }

    pub fn list_documents_page(
        &self,
        limit: Option<i64>,
        offset: i64,
    ) -> Result<Vec<MemorySummary>> {
        let limit = limit.filter(|l| *l > 0).unwrap_or(-1);
        let offset = offset.max(0);
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let sql = format!(
            "{MEMORY_SELECT} WHERE m.deleted_at IS NULL AND (m.kind IN ('document','pdf','image','screenshot','audio','voice','url') OR m.source_type='import' OR EXISTS (SELECT 1 FROM attachments a WHERE a.memory_id=m.id)) ORDER BY m.updated_at DESC, m.id DESC LIMIT ?1 OFFSET ?2"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([limit, offset], RawMemory::from_row)?;
        let mut out = Vec::new();
        for row in rows {
            let raw = row?;
            out.push(self.summary_from_raw(&conn, &raw)?);
        }
        Ok(out)
    }

    pub fn list_tags(&self) -> Result<Vec<TagCount>> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let mut stmt = conn.prepare(
            "SELECT t.name_enc, COUNT(mt.memory_id) AS c FROM tags t JOIN memory_tags mt ON mt.tag_id=t.id
             JOIN memories m ON m.id=mt.memory_id WHERE m.deleted_at IS NULL GROUP BY t.id ORDER BY c DESC, t.id ASC",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
        let mut out = Vec::new();
        for r in rows {
            let (enc, count) = r?;
            out.push(TagCount {
                name: self.dec(&enc)?,
                count,
            });
        }
        Ok(out)
    }

    fn search_candidate_rows(
        &self,
        conn: &Connection,
        q: &SearchQuery,
        project_id: Option<&str>,
        token_hashes: &[String],
        use_token_filter: bool,
    ) -> Result<Vec<SearchCandidate>> {
        let mut sql = String::from(
            "SELECT m.id,m.updated_at,m.importance,m.revision,m.content_hash,\
             length(m.title_enc),length(m.summary_enc),m.sensitivity \
             FROM memories m WHERE m.deleted_at IS NULL",
        );
        let mut vals: Vec<SqlValue> = Vec::new();
        if !q.include_sensitive {
            sql.push_str(" AND m.sensitivity = 'normal'");
        }
        if !q.include_locked {
            sql.push_str(" AND m.locked = 0");
        }
        if let Some(pid) = project_id {
            sql.push_str(" AND m.project_id = ?");
            vals.push(SqlValue::Text(pid.to_string()));
        }
        if let Some(kind) = &q.kind {
            if !kind.is_empty() {
                sql.push_str(" AND m.kind = ?");
                vals.push(SqlValue::Text(kind.clone()));
            }
        }
        if let Some(layer) = &q.layer {
            if !layer.is_empty() {
                sql.push_str(" AND m.layer = ?");
                vals.push(SqlValue::Text(layer.clone()));
            }
        }
        if let Some(tag) = &q.tag {
            let norm = tokenize::normalize_tag(tag);
            if norm.len() >= 2 {
                sql.push_str(" AND EXISTS (SELECT 1 FROM memory_tags mt JOIN tags t ON t.id=mt.tag_id WHERE mt.memory_id=m.id AND t.name_hash=?)");
                vals.push(SqlValue::Text(self.crypto.tag_hash(&norm)));
            }
        }
        if use_token_filter && !token_hashes.is_empty() {
            let placeholders = vec!["?"; token_hashes.len()].join(",");
            sql.push_str(&format!(
                " AND EXISTS (SELECT 1 FROM memory_tokens mt WHERE mt.memory_id=m.id AND mt.token_hash IN ({placeholders}))"
            ));
            for h in token_hashes {
                vals.push(SqlValue::Text(h.clone()));
            }
        }
        sql.push_str(" ORDER BY m.updated_at DESC");
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(vals.iter()), |r| {
            let id: String = r.get(0)?;
            let updated_at: i64 = r.get(1)?;
            let importance: f64 = r.get(2)?;
            let revision: i64 = r.get(3)?;
            let content_hash: String = r.get(4)?;
            let title_len: i64 = r.get(5)?;
            let summary_len: i64 = r.get(6)?;
            let sensitivity: String = r.get(7)?;
            let fingerprint = search_fingerprint(
                updated_at,
                revision,
                &content_hash,
                title_len.max(0) as usize,
                summary_len.max(0) as usize,
                &sensitivity,
            );
            Ok(SearchCandidate {
                id,
                updated_at,
                importance,
                fingerprint,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    fn doc_fingerprint(raw: &RawMemory) -> u64 {
        search_fingerprint(
            raw.updated_at,
            raw.revision,
            &raw.content_hash,
            raw.title_enc.chars().count(),
            raw.summary_enc.chars().count(),
            &raw.sensitivity,
        )
    }

    fn build_doc_features(
        &self,
        conn: &Connection,
        raw: &RawMemory,
    ) -> Result<std::sync::Arc<crate::vault::CachedDoc>> {
        let fingerprint = Self::doc_fingerprint(raw);
        let title = self.dec(&raw.title_enc)?;
        let summary = self.dec(&raw.summary_enc)?;
        let content = self.dec(&raw.content_enc)?;
        let tags = self.load_tags(conn, &raw.id)?;
        let title_l = title.to_lowercase();
        let summary_l = summary.to_lowercase();
        let content_l = content.to_lowercase();
        // Tokenize each field once; reuse the same token sequence for the
        // lexical set and hashed vector instead of re-tokenizing a joined copy.
        let mut all_tokens = tokenize::tokens(&title);
        all_tokens.extend(tokenize::tokens(&summary));
        all_tokens.extend(tokenize::tokens(&content));
        let mut token_set: HashSet<String> = all_tokens.iter().cloned().collect();
        for tag in &tags {
            for t in tokenize::tokens(tag) {
                token_set.insert(t);
            }
        }
        let mut tokens: Vec<String> = token_set.into_iter().collect();
        tokens.sort_unstable();
        let vector = tokenize::vectorize_tokens(&all_tokens);
        let bytes = title.capacity()
            + summary.capacity()
            + content.capacity()
            + title_l.capacity()
            + summary_l.capacity()
            + content_l.capacity()
            + tags
                .iter()
                .map(|t| t.capacity() + std::mem::size_of::<String>())
                .sum::<usize>()
            + tokens
                .iter()
                .map(|t| t.capacity() + std::mem::size_of::<String>())
                .sum::<usize>()
            + vector.capacity() * std::mem::size_of::<f32>()
            + std::mem::size_of::<crate::vault::CachedDoc>();
        Ok(std::sync::Arc::new(crate::vault::CachedDoc {
            fingerprint,
            title,
            summary,
            content,
            title_l,
            summary_l,
            content_l,
            tags,
            tokens,
            vector,
            bytes,
        }))
    }

    pub(crate) fn doc_features(
        &self,
        conn: &Connection,
        raw: &RawMemory,
    ) -> Result<std::sync::Arc<crate::vault::CachedDoc>> {
        let fingerprint = Self::doc_fingerprint(raw);
        {
            let mut cache = self
                .search_cache
                .lock()
                .map_err(|_| SvError::storage("search cache lock poisoned"))?;
            if let Some(hit) = cache.get(&raw.id) {
                if hit.fingerprint == fingerprint {
                    return Ok(hit.clone());
                }
            }
        }
        // Candidate rows omit the encrypted body. Load and decrypt it only on a
        // cache miss, one row at a time, keeping peak RAM bounded on large vaults.
        let full;
        let raw = if raw.content_enc.is_empty() {
            full = self.fetch_raw_memory(conn, &raw.id, false)?;
            &full
        } else {
            raw
        };
        let doc = self.build_doc_features(conn, raw)?;
        let mut cache = self
            .search_cache
            .lock()
            .map_err(|_| SvError::storage("search cache lock poisoned"))?;
        cache.insert(raw.id.clone(), doc.clone(), SEARCH_CACHE_BUDGET_BYTES);
        Ok(doc)
    }

    /// Fetches all search-result bodies in one SQL statement instead of one
    /// prepared query per hit, preserving the caller's result order.
    fn fetch_page_raws(&self, conn: &Connection, ids: &[String]) -> Result<Vec<RawMemory>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let placeholders = vec!["?"; ids.len()].join(",");
        let sql = format!("{MEMORY_SELECT} WHERE m.id IN ({placeholders})");
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(ids.iter()), RawMemory::from_row)?;
        let mut by_id: HashMap<String, RawMemory> = HashMap::with_capacity(ids.len());
        for row in rows {
            let raw = row?;
            if raw.deleted_at.is_none() {
                by_id.insert(raw.id.clone(), raw);
            }
        }
        let mut out = Vec::with_capacity(ids.len());
        for id in ids {
            let raw = by_id
                .remove(id)
                .ok_or_else(|| SvError::not_found("memory"))?;
            out.push(raw);
        }
        Ok(out)
    }

    fn summary_from_cached(
        &self,
        raw: &RawMemory,
        doc: &crate::vault::CachedDoc,
    ) -> Result<MemorySummary> {
        Ok(MemorySummary {
            id: raw.id.clone(),
            kind: raw.kind.clone(),
            layer: raw.layer.clone(),
            title: doc.title.clone(),
            summary: doc.summary.clone(),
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
            tags: doc.tags.clone(),
            attachment_count: raw.attachment_count,
        })
    }

    pub fn search_memory(&self, q: &SearchQuery) -> Result<SearchResponse> {
        self.search_memory_with_op(q, None)
    }

    pub fn search_memory_with_op(
        &self,
        q: &SearchQuery,
        op: Option<&crate::progress::OperationGuard>,
    ) -> Result<SearchResponse> {
        let started = Instant::now();
        if let Some(op) = op {
            op.set_stage("preparing", "Preparing encrypted search");
            op.check_cancel()?;
        }
        let query_clean = tokenize::sanitize_text(q.query.trim(), usize::MAX);
        if query_clean.is_empty() {
            return Err(SvError::invalid("query is required"));
        }
        let mode = if q.mode.is_empty() {
            "hybrid"
        } else {
            q.mode.as_str()
        };
        if !matches!(mode, "keyword" | "semantic" | "hybrid") {
            return Err(SvError::invalid(
                "mode must be keyword, semantic, or hybrid",
            ));
        }
        let limit = q.limit.filter(|l| *l > 0).unwrap_or(10) as usize;
        let offset = q.offset.unwrap_or(0).max(0) as usize;
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;

        let mut project_id = q.project_id.clone();
        if project_id.is_none() {
            if let Some(name) = &q.project {
                if !name.trim().is_empty() {
                    project_id = Some(
                        self.find_project_id_by_name_conn(&conn, name)?
                            .ok_or_else(|| SvError::not_found("project"))?,
                    );
                }
            }
        }
        let q_tokens = tokenize::unique_tokens(&query_clean);
        let q_set: HashSet<String> = q_tokens.iter().cloned().collect();
        let q_vec = tokenize::vectorize(&query_clean);
        let q_norm = query_clean.to_lowercase();
        let now = now_ms();

        // Keyword search can use the blind-token index as a prefilter; semantic
        // and hybrid scan every eligible memory so older records are never
        // silently excluded by a recent-window cap.
        let q_token_hashes: Vec<String> = if mode == "keyword" {
            q_tokens
                .iter()
                .map(|t| self.crypto.blind_token(t))
                .collect()
        } else {
            Vec::new()
        };
        let use_token_filter = mode == "keyword" && !q_token_hashes.is_empty();
        let candidates = self.search_candidate_rows(
            &conn,
            q,
            project_id.as_deref(),
            &q_token_hashes,
            use_token_filter,
        )?;
        let total_candidates = candidates.len();
        if let Some(op) = op {
            op.set_stage("scoring", "Scoring accessible memories");
            op.set_progress(0, total_candidates as u64);
            op.check_cancel()?;
        }

        struct Scored {
            score: f64,
            lexical: f64,
            vector: f64,
            candidate_index: usize,
        }
        let mut scored: Vec<Scored> = Vec::with_capacity(candidates.len());
        // Hold the cache lock for the whole candidate pass on this connection;
        // document features are resolved or built one candidate at a time so
        // oversized vaults cannot pin all decrypted memories in memory.
        let mut cache = self
            .search_cache
            .lock()
            .map_err(|_| SvError::storage("search cache lock poisoned"))?;
        for (candidate_index, candidate) in candidates.iter().enumerate() {
            if let Some(op) = op {
                if candidate_index % 8 == 0 {
                    op.check_cancel()?;
                }
                // Polling clients refresh at ~120 ms; writing the progress mutex
                // on every candidate is unnecessary overhead on large scans.
                if candidate_index % 16 == 0 {
                    op.set_progress(candidate_index as u64, total_candidates as u64);
                }
            }
            let doc = match cache.get(&candidate.id) {
                Some(hit) if hit.fingerprint == candidate.fingerprint => hit,
                _ => {
                    let full = self.fetch_raw_memory(&conn, &candidate.id, false)?;
                    let doc = self.build_doc_features(&conn, &full)?;
                    cache.insert(candidate.id.clone(), doc.clone(), SEARCH_CACHE_BUDGET_BYTES);
                    doc
                }
            };
            let age_days = ((now - candidate.updated_at).max(0) as f64) / 86_400_000.0;
            let recency = 1.0 / (1.0 + age_days / 30.0);
            match mode {
                "semantic" => {
                    // Semantic scoring only depends on the vector. Lexical and
                    // phrase fields are computed for the final page below.
                    let vector = tokenize::cosine(&q_vec, &doc.vector).clamp(0.0, 1.0) as f64;
                    if vector <= 0.001 {
                        continue;
                    }
                    let score = vector * 0.82 + recency * 0.1 + candidate.importance * 0.08;
                    if score <= 0.001 {
                        continue;
                    }
                    scored.push(Scored {
                        score,
                        lexical: 0.0,
                        vector,
                        candidate_index,
                    });
                }
                "keyword" => {
                    let (lexical, _phrase_bonus) = lexical_and_phrase(&q_set, &q_norm, &doc);
                    if lexical == 0.0 {
                        continue;
                    }
                    let score = lexical * 0.85 + recency * 0.08 + candidate.importance * 0.07;
                    if score <= 0.001 {
                        continue;
                    }
                    // Keyword ranking ignores vector similarity; it is computed
                    // for the returned page only.
                    scored.push(Scored {
                        score,
                        lexical,
                        vector: 0.0,
                        candidate_index,
                    });
                }
                _ => {
                    let (lexical, phrase_bonus) = lexical_and_phrase(&q_set, &q_norm, &doc);
                    let vector = tokenize::cosine(&q_vec, &doc.vector).clamp(0.0, 1.0) as f64;
                    let score = lexical * 0.5
                        + vector * 0.32
                        + phrase_bonus.min(0.25)
                        + recency * 0.09
                        + candidate.importance * 0.09;
                    if lexical == 0.0 && phrase_bonus == 0.0 && vector < 0.12 {
                        continue;
                    }
                    if score <= 0.001 {
                        continue;
                    }
                    scored.push(Scored {
                        score,
                        lexical,
                        vector,
                        candidate_index,
                    });
                }
            }
        }
        drop(cache);
        if let Some(op) = op {
            op.set_progress(total_candidates as u64, total_candidates as u64);
            op.set_stage("ranking", "Ranking results");
            op.check_cancel()?;
        }
        scored.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| {
                    candidates[b.candidate_index]
                        .updated_at
                        .cmp(&candidates[a.candidate_index].updated_at)
                })
                .then_with(|| {
                    candidates[a.candidate_index]
                        .id
                        .cmp(&candidates[b.candidate_index].id)
                })
        });
        let page: Vec<Scored> = scored.into_iter().skip(offset).take(limit).collect();
        let page_ids: Vec<String> = page
            .iter()
            .map(|s| candidates[s.candidate_index].id.clone())
            .collect();
        let page_raws = self.fetch_page_raws(&conn, &page_ids)?;

        let mut hits: Vec<SearchHit> = Vec::with_capacity(page.len());
        for (s, raw) in page.into_iter().zip(page_raws) {
            let doc = self.doc_features(&conn, &raw)?;
            let (lexical_score, vector_score) = match mode {
                "semantic" => (lexical_and_phrase(&q_set, &q_norm, &doc).0, s.vector),
                "keyword" => (
                    s.lexical,
                    tokenize::cosine(&q_vec, &doc.vector).clamp(0.0, 1.0) as f64,
                ),
                _ => (s.lexical, s.vector),
            };
            let snippet_src = if doc.content.trim().is_empty() {
                &doc.summary
            } else {
                &doc.content
            };
            let snippet = tokenize::snippet(snippet_src, &q_tokens, 240);
            let summary_model = self.summary_from_cached(&raw, &doc)?;
            hits.push(SearchHit {
                source: SourceAttribution {
                    memory_id: raw.id.clone(),
                    source_type: raw.source_type.clone(),
                    source_ref: summary_model.source_ref.clone(),
                    folder: summary_model.folder.clone(),
                    project_id: raw.project_id.clone(),
                    project_name: summary_model.project_name.clone(),
                    title: summary_model.title.clone(),
                },
                memory: summary_model,
                score: s.score,
                lexical_score,
                vector_score,
                snippet,
            });
        }
        Ok(SearchResponse {
            query: query_clean,
            mode: mode.to_string(),
            hits,
            total_candidates,
            took_ms: started.elapsed().as_millis() as u64,
        })
    }

    pub fn dashboard(&self) -> Result<DashboardStats> {
        let (
            total_memories,
            total_projects,
            raw_count,
            processed_count,
            long_term_count,
            decision_count,
            locked_count,
            needs_review_count,
            attachment_count,
            total_tags,
            active_clients,
            revoked_clients,
        ) = {
            let conn = self
                .conn
                .lock()
                .map_err(|_| SvError::storage("database lock poisoned"))?;
            let q = |sql: &str| -> Result<i64> { Ok(conn.query_row(sql, [], |r| r.get(0))?) };
            let total_memories = q("SELECT COUNT(*) FROM memories WHERE deleted_at IS NULL")?;
            let total_projects = q("SELECT COUNT(*) FROM projects WHERE archived=0")?;
            let raw_count =
                q("SELECT COUNT(*) FROM memories WHERE deleted_at IS NULL AND layer='raw'")?;
            let processed_count =
                q("SELECT COUNT(*) FROM memories WHERE deleted_at IS NULL AND layer='processed'")?;
            let long_term_count =
                q("SELECT COUNT(*) FROM memories WHERE deleted_at IS NULL AND layer='long_term'")?;
            let decision_count = q("SELECT COUNT(*) FROM memories WHERE deleted_at IS NULL AND layer IN ('decision','historical_decision')")?;
            let locked_count =
                q("SELECT COUNT(*) FROM memories WHERE deleted_at IS NULL AND locked=1")?;
            let needs_review_count = q(
                "SELECT COUNT(*) FROM memories WHERE deleted_at IS NULL AND status='needs_review'",
            )?;
            let attachment_count = q("SELECT COUNT(*) FROM attachments a JOIN memories m ON m.id=a.memory_id WHERE m.deleted_at IS NULL")?;
            let total_tags = q("SELECT COUNT(*) FROM tags")?;
            let now = now_ms();
            let active_clients = conn.query_row(
                "SELECT COUNT(*) FROM mcp_clients WHERE revoked_at IS NULL AND (expires_at IS NULL OR expires_at > ?1)",
                [now], |r| r.get::<_, i64>(0),
            )?;
            let revoked_clients =
                q("SELECT COUNT(*) FROM mcp_clients WHERE revoked_at IS NOT NULL")?;
            (
                total_memories,
                total_projects,
                raw_count,
                processed_count,
                long_term_count,
                decision_count,
                locked_count,
                needs_review_count,
                attachment_count,
                total_tags,
                active_clients,
                revoked_clients,
            )
        };
        let recent_memories = self.list_memories(&ListFilter {
            limit: Some(5),
            ..Default::default()
        })?;
        let active_projects: Vec<Project> = self
            .list_projects()?
            .into_iter()
            .filter(|p| !p.archived)
            .collect();
        let storage = self.storage_stats()?;
        Ok(DashboardStats {
            total_memories,
            total_projects,
            raw_count,
            processed_count,
            long_term_count,
            decision_count,
            locked_count,
            needs_review_count,
            attachment_count,
            total_tags,
            recent_memories,
            active_projects,
            storage,
            active_clients,
            revoked_clients,
            db_path: self.db_path.display().to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::vault::SearchCache;

    fn cached_doc(bytes: usize) -> std::sync::Arc<crate::vault::CachedDoc> {
        std::sync::Arc::new(crate::vault::CachedDoc {
            fingerprint: 1,
            title: String::new(),
            summary: String::new(),
            content: String::new(),
            title_l: String::new(),
            summary_l: String::new(),
            content_l: String::new(),
            tags: Vec::new(),
            tokens: Vec::new(),
            vector: Vec::new(),
            bytes,
        })
    }

    #[test]
    fn search_cache_evicts_least_recently_used_documents_to_stay_bounded() {
        let mut cache = SearchCache::default();
        cache.insert("a".into(), cached_doc(40), 100);
        cache.insert("b".into(), cached_doc(40), 100);
        assert!(cache.bytes <= 100);
        assert!(cache.get("a").is_some());
        // Inserting c exceeds the 100-byte budget, so the least-recently used
        // entry (b) is evicted while recently used a stays cached.
        cache.insert("c".into(), cached_doc(40), 100);
        assert!(cache.bytes <= 100);
        assert!(cache.get("a").is_some());
        assert!(cache.get("b").is_none());
        assert!(cache.get("c").is_some());
        // A single document larger than the whole budget is never retained.
        cache.insert("huge".into(), cached_doc(101), 100);
        assert!(cache.get("huge").is_none());
        assert!(cache.bytes <= 100);
        cache.remove("a");
        assert!(cache.get("a").is_none());
        assert!(cache.bytes <= 100);
    }
}
