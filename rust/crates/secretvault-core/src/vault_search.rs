//! Listing, hybrid/keyword/vector search, dashboard, and tag queries.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use rusqlite::types::Value as SqlValue;
use rusqlite::{params, params_from_iter, Connection};

use crate::error::{Result, SvError};
use crate::models::*;
use crate::now_ms;
use crate::tokenize;
use crate::vault::{contains_ci, RawMemory, Vault, MEMORY_SELECT};

impl Vault {
    pub(crate) fn list_memories_conn(&self, conn: &Connection, filter: &ListFilter) -> Result<Vec<MemorySummary>> {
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
        if let Some(v) = &filter.kind { sql.push_str(" AND m.kind = ?"); vals.push(SqlValue::Text(v.clone())); }
        if let Some(v) = &filter.layer { sql.push_str(" AND m.layer = ?"); vals.push(SqlValue::Text(v.clone())); }
        if let Some(v) = &filter.status { sql.push_str(" AND m.status = ?"); vals.push(SqlValue::Text(v.clone())); }
        if let Some(v) = &filter.sensitivity { sql.push_str(" AND m.sensitivity = ?"); vals.push(SqlValue::Text(v.clone())); }
        if let Some(v) = filter.locked { sql.push_str(" AND m.locked = ?"); vals.push(SqlValue::Integer(v as i64)); }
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
            "importance_desc" => sql.push_str(" ORDER BY m.pinned DESC, m.importance DESC, m.updated_at DESC"),
            _ => sql.push_str(" ORDER BY m.pinned DESC, m.updated_at DESC, m.id DESC"),
        }
        let limit = filter.limit.unwrap_or(50).clamp(1, 500);
        let offset = filter.offset.unwrap_or(0).max(0);
        let query_filter = filter.query.as_deref().map(str::trim).filter(|q| !q.is_empty());
        if query_filter.is_some() {
            // Filter after decryption; cap scan to a bounded window for predictable latency.
            sql.push_str(" LIMIT 2000");
        } else {
            sql.push_str(" LIMIT ? OFFSET ?");
            vals.push(SqlValue::Integer(limit));
            vals.push(SqlValue::Integer(offset));
        }
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(vals.iter()), RawMemory::from_row)?;
        let mut raws = Vec::new();
        for r in rows { raws.push(r?); }
        drop(stmt);

        let mut out = Vec::new();
        for raw in raws {
            if let Some(q) = query_filter {
                let title = self.dec(&raw.title_enc)?;
                let summary = self.dec(&raw.summary_enc)?;
                let content = self.dec(&raw.content_enc)?;
                let tags = self.load_tags(conn, &raw.id)?;
                let hit = contains_ci(&title, q) || contains_ci(&summary, q) || contains_ci(&content, q)
                    || tags.iter().any(|t| contains_ci(t, q));
                if !hit { continue; }
            }
            out.push(self.summary_from_raw(conn, &raw)?);
        }
        if query_filter.is_some() {
            let start = offset as usize;
            let end = (start + limit as usize).min(out.len());
            if start >= out.len() {
                out.clear();
            } else {
                out = out[start..end].to_vec();
            }
        }
        Ok(out)
    }

    pub fn list_memories(&self, filter: &ListFilter) -> Result<Vec<MemorySummary>> {
        let conn = self.conn.lock().map_err(|_| SvError::storage("database lock poisoned"))?;
        self.list_memories_conn(&conn, filter)
    }

    pub fn list_tags(&self) -> Result<Vec<TagCount>> {
        let conn = self.conn.lock().map_err(|_| SvError::storage("database lock poisoned"))?;
        let mut stmt = conn.prepare(
            "SELECT t.name_enc, COUNT(mt.memory_id) AS c FROM tags t JOIN memory_tags mt ON mt.tag_id=t.id
             JOIN memories m ON m.id=mt.memory_id WHERE m.deleted_at IS NULL GROUP BY t.id ORDER BY c DESC, t.id ASC LIMIT 100",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
        let mut out = Vec::new();
        for r in rows {
            let (enc, count) = r?;
            out.push(TagCount { name: self.dec(&enc)?, count });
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
        limit: usize,
    ) -> Result<Vec<RawMemory>> {
        let mut sql = format!("{MEMORY_SELECT} WHERE m.deleted_at IS NULL");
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
            if !kind.is_empty() { sql.push_str(" AND m.kind = ?"); vals.push(SqlValue::Text(kind.clone())); }
        }
        if let Some(layer) = &q.layer {
            if !layer.is_empty() { sql.push_str(" AND m.layer = ?"); vals.push(SqlValue::Text(layer.clone())); }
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
            for h in token_hashes { vals.push(SqlValue::Text(h.clone())); }
        }
        sql.push_str(" ORDER BY m.updated_at DESC LIMIT ?");
        vals.push(SqlValue::Integer(limit as i64));
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(vals.iter()), RawMemory::from_row)?;
        let mut out = Vec::new();
        for r in rows { out.push(r?); }
        Ok(out)
    }

    pub fn search_memory(&self, q: &SearchQuery) -> Result<SearchResponse> {
        let started = Instant::now();
        let query_clean = tokenize::sanitize_text(q.query.trim(), 2000);
        if query_clean.is_empty() {
            return Err(SvError::invalid("query is required"));
        }
        let mode = if q.mode.is_empty() { "hybrid" } else { q.mode.as_str() };
        if !matches!(mode, "keyword" | "semantic" | "hybrid") {
            return Err(SvError::invalid("mode must be keyword, semantic, or hybrid"));
        }
        let limit = q.limit.unwrap_or(10).clamp(1, 50) as usize;
        let conn = self.conn.lock().map_err(|_| SvError::storage("database lock poisoned"))?;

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
        let q_token_hashes: Vec<String> = q_tokens.iter().map(|t| self.crypto.blind_token(t)).collect();

        let mut candidate_map: HashMap<String, RawMemory> = HashMap::new();
        match mode {
            "keyword" => {
                let use_filter = !q_token_hashes.is_empty();
                for raw in self.search_candidate_rows(&conn, q, project_id.as_deref(), &q_token_hashes, use_filter, 400)? {
                    candidate_map.insert(raw.id.clone(), raw);
                }
            }
            "semantic" => {
                for raw in self.search_candidate_rows(&conn, q, project_id.as_deref(), &[], false, 350)? {
                    candidate_map.insert(raw.id.clone(), raw);
                }
            }
            _ => {
                for raw in self.search_candidate_rows(&conn, q, project_id.as_deref(), &q_token_hashes, true, 300)? {
                    candidate_map.insert(raw.id.clone(), raw);
                }
                for raw in self.search_candidate_rows(&conn, q, project_id.as_deref(), &[], false, 100)? {
                    candidate_map.entry(raw.id.clone()).or_insert(raw);
                }
            }
        }
        let total_candidates = candidate_map.len();
        let q_norm = query_clean.to_lowercase();
        let q_set: HashSet<String> = q_tokens.iter().cloned().collect();
        let q_vec = tokenize::vectorize(&query_clean);
        let now = now_ms();
        let mut hits: Vec<SearchHit> = Vec::new();

        for (_, raw) in candidate_map {
            let title = self.dec(&raw.title_enc)?;
            let summary = self.dec(&raw.summary_enc)?;
            let content = self.dec(&raw.content_enc)?;
            let tags = self.load_tags(&conn, &raw.id)?;
            let content_eval: String = content.chars().take(20_000).collect();
            let searchable = format!("{title} {summary} {tags_join}", tags_join = tags.join(" "));
            let mut doc_tokens = HashSet::new();
            for t in tokenize::tokens(&searchable) { doc_tokens.insert(t); }
            for t in tokenize::tokens(&content_eval) { doc_tokens.insert(t); }
            let matched = q_set.iter().filter(|t| doc_tokens.contains(*t)).count();
            let mut lexical = if q_set.is_empty() { 0.0 } else { matched as f64 / q_set.len() as f64 };
            let title_l = title.to_lowercase();
            let summary_l = summary.to_lowercase();
            let content_l = content_eval.to_lowercase();
            let mut phrase_bonus: f64 = 0.0;
            if title_l == q_norm { phrase_bonus += 0.5; }
            else if title_l.contains(&q_norm) { phrase_bonus += 0.35; }
            else if summary_l.contains(&q_norm) { phrase_bonus += 0.2; }
            else if content_l.contains(&q_norm) { phrase_bonus += 0.15; }
            lexical = (lexical + if lexical > 0.0 { phrase_bonus.min(0.4) } else { 0.0 }).clamp(0.0, 1.0);

            let small_content: String = content.chars().take(6000).collect();
            let doc_vec = tokenize::vectorize(&format!("{title} {summary} {small_content}"));
            let vector = tokenize::cosine(&q_vec, &doc_vec).clamp(0.0, 1.0) as f64;
            let age_days = ((now - raw.updated_at).max(0) as f64) / 86_400_000.0;
            let recency = 1.0 / (1.0 + age_days / 30.0);

            let score = match mode {
                "keyword" => lexical * 0.85 + recency * 0.08 + raw.importance * 0.07,
                "semantic" => vector * 0.82 + recency * 0.1 + raw.importance * 0.08,
                _ => lexical * 0.5 + vector * 0.32 + phrase_bonus.min(0.25) + recency * 0.09 + raw.importance * 0.09,
            };
            if mode == "keyword" && lexical == 0.0 { continue; }
            if mode == "hybrid" && lexical == 0.0 && phrase_bonus == 0.0 && vector < 0.12 { continue; }
            if mode == "semantic" && vector <= 0.001 { continue; }
            if score <= 0.001 { continue; }

            let snippet_src = if content.trim().is_empty() { &summary } else { &content };
            let snippet = tokenize::snippet(snippet_src, &q_tokens, 240);
            let summary_model = self.summary_from_raw(&conn, &raw)?;
            hits.push(SearchHit {
                source: SourceAttribution {
                    memory_id: raw.id.clone(),
                    source_type: raw.source_type.clone(),
                    source_ref: summary_model.source_ref.clone(),
                    project_id: raw.project_id.clone(),
                    project_name: summary_model.project_name.clone(),
                    title: summary_model.title.clone(),
                },
                memory: summary_model,
                score,
                lexical_score: lexical,
                vector_score: vector,
                snippet,
            });
        }
        hits.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.memory.updated_at.cmp(&a.memory.updated_at)));
        hits.truncate(limit);
        Ok(SearchResponse {
            query: query_clean,
            mode: mode.to_string(),
            hits,
            total_candidates,
            took_ms: started.elapsed().as_millis() as u64,
        })
    }

    pub fn dashboard(&self) -> Result<DashboardStats> {
        let (total_memories, total_projects, raw_count, processed_count, long_term_count, decision_count,
             locked_count, needs_review_count, attachment_count, total_tags, active_clients, revoked_clients, sync_last_at) = {
            let conn = self.conn.lock().map_err(|_| SvError::storage("database lock poisoned"))?;
            let q = |sql: &str| -> Result<i64> { Ok(conn.query_row(sql, [], |r| r.get(0))?) };
            let total_memories = q("SELECT COUNT(*) FROM memories WHERE deleted_at IS NULL")?;
            let total_projects = q("SELECT COUNT(*) FROM projects WHERE archived=0")?;
            let raw_count = q("SELECT COUNT(*) FROM memories WHERE deleted_at IS NULL AND layer='raw'")?;
            let processed_count = q("SELECT COUNT(*) FROM memories WHERE deleted_at IS NULL AND layer='processed'")?;
            let long_term_count = q("SELECT COUNT(*) FROM memories WHERE deleted_at IS NULL AND layer='long_term'")?;
            let decision_count = q("SELECT COUNT(*) FROM memories WHERE deleted_at IS NULL AND layer IN ('decision','historical_decision')")?;
            let locked_count = q("SELECT COUNT(*) FROM memories WHERE deleted_at IS NULL AND locked=1")?;
            let needs_review_count = q("SELECT COUNT(*) FROM memories WHERE deleted_at IS NULL AND status='needs_review'")?;
            let attachment_count = q("SELECT COUNT(*) FROM attachments a JOIN memories m ON m.id=a.memory_id WHERE m.deleted_at IS NULL")?;
            let total_tags = q("SELECT COUNT(*) FROM tags")?;
            let now = now_ms();
            let active_clients = conn.query_row(
                "SELECT COUNT(*) FROM mcp_clients WHERE revoked_at IS NULL AND (expires_at IS NULL OR expires_at > ?1)",
                [now], |r| r.get::<_, i64>(0),
            )?;
            let revoked_clients = q("SELECT COUNT(*) FROM mcp_clients WHERE revoked_at IS NOT NULL")?;
            let sync_last_at = self.meta_get(&conn, "sync_last_at")?.and_then(|s| s.parse::<i64>().ok());
            (total_memories, total_projects, raw_count, processed_count, long_term_count, decision_count,
             locked_count, needs_review_count, attachment_count, total_tags, active_clients, revoked_clients, sync_last_at)
        };
        let recent_memories = self.list_memories(&ListFilter { limit: Some(5), ..Default::default() })?;
        let active_projects: Vec<Project> = self.list_projects()?.into_iter().filter(|p| !p.archived).take(4).collect();
        let storage = self.storage_stats()?;
        Ok(DashboardStats {
            total_memories, total_projects, raw_count, processed_count, long_term_count, decision_count,
            locked_count, needs_review_count, attachment_count, total_tags, recent_memories, active_projects,
            storage, active_clients, revoked_clients, sync_last_at,
            db_path: self.db_path.display().to_string(),
        })
    }
}
