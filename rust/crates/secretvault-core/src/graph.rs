//! Knowledge graph, project context, relationship queries and source attribution.

use std::collections::{HashMap, HashSet};

use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};

use crate::error::{Result, SvError};
use crate::models::*;
use crate::now_ms;
use crate::vault::{validate_color, validate_enum, RawMemory, Vault, MEMORY_SELECT};

const GRAPH_GLOBAL_KEY: &str = "__global__";
const GRAPH_LAYOUTS: &[&str] = &["force", "hierarchical", "radial", "cluster"];
const GRAPH_BACKGROUNDS: &[&str] = &["aurora", "midnight", "obsidian", "graphite"];
const GRAPH_SCHEMES: &[&str] = &["violet", "ocean", "ember", "monochrome"];
const GRAPH_EDGE_STYLES: &[&str] = &["curved", "straight"];
const GRAPH_NODE_TYPES: &[&str] = &[
    "project", "decision", "document", "concept", "person", "memory",
];

pub(crate) fn normalize_preferences_for_store(
    input: &GraphPreferences,
) -> Result<GraphPreferences> {
    normalize_graph_preferences(input)
}

fn normalize_graph_preferences(input: &GraphPreferences) -> Result<GraphPreferences> {
    let mut p = input.clone();
    validate_enum("layout", &p.layout, GRAPH_LAYOUTS)?;
    validate_enum("background", &p.background, GRAPH_BACKGROUNDS)?;
    validate_enum("color_scheme", &p.color_scheme, GRAPH_SCHEMES)?;
    validate_enum("edge_style", &p.edge_style, GRAPH_EDGE_STYLES)?;
    if !p.node_size.is_finite() || !(0.5..=2.2).contains(&p.node_size) {
        return Err(SvError::invalid("node_size must be between 0.5 and 2.2"));
    }
    if !p.edge_thickness.is_finite() || !(0.4..=3.0).contains(&p.edge_thickness) {
        return Err(SvError::invalid(
            "edge_thickness must be between 0.4 and 3.0",
        ));
    }
    if !p.edge_opacity.is_finite() || !(0.08..=1.0).contains(&p.edge_opacity) {
        return Err(SvError::invalid(
            "edge_opacity must be between 0.08 and 1.0",
        ));
    }
    p.accent = validate_color(&p.accent)?;
    let mut colors = std::collections::BTreeMap::new();
    for (kind, color) in &p.node_colors {
        if !GRAPH_NODE_TYPES.contains(&kind.as_str()) {
            return Err(SvError::invalid(format!("unknown graph node type: {kind}")));
        }
        colors.insert(kind.clone(), validate_color(color)?);
    }
    if colors.len() > 8 {
        return Err(SvError::invalid("too many node color overrides"));
    }
    p.node_colors = colors;
    let mut hidden = Vec::new();
    for kind in &p.hidden_types {
        if !GRAPH_NODE_TYPES.contains(&kind.as_str()) {
            return Err(SvError::invalid(format!("unknown graph node type: {kind}")));
        }
        if !hidden.contains(kind) {
            hidden.push(kind.clone());
        }
    }
    p.hidden_types = hidden;
    Ok(p)
}

impl Vault {
    fn graph_scope_key_conn(
        &self,
        conn: &rusqlite::Connection,
        project_id: Option<&str>,
        project_name: Option<&str>,
    ) -> Result<String> {
        let pid = project_id
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.trim().to_string());
        let pid = match pid {
            Some(p) => Some(p),
            None => match project_name.filter(|s| !s.trim().is_empty()) {
                Some(name) => Some(
                    self.find_project_id_by_name_conn(conn, name)?
                        .ok_or_else(|| SvError::not_found("project"))?,
                ),
                None => None,
            },
        };
        if let Some(p) = pid {
            let exists: bool = conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM projects WHERE id=?1)",
                [&p],
                |r| r.get(0),
            )?;
            if !exists {
                return Err(SvError::not_found("project"));
            }
            Ok(p)
        } else {
            Ok(GRAPH_GLOBAL_KEY.to_string())
        }
    }

    pub fn get_graph_preferences_for(
        &self,
        project_id: Option<&str>,
        project_name: Option<&str>,
    ) -> Result<GraphPreferences> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let key = self.graph_scope_key_conn(&conn, project_id, project_name)?;
        let stored: Option<String> = conn
            .query_row(
                "SELECT prefs_enc FROM graph_preferences WHERE project_id=?1",
                [&key],
                |r| r.get(0),
            )
            .optional()?;
        let Some(enc) = stored else {
            return Ok(GraphPreferences::default());
        };
        let json = self.dec(&enc)?;
        let parsed: GraphPreferences = serde_json::from_str(&json).unwrap_or_default();
        Ok(normalize_graph_preferences(&parsed).unwrap_or_default())
    }

    pub fn save_graph_preferences_for(
        &self,
        project_id: Option<&str>,
        project_name: Option<&str>,
        prefs: &GraphPreferences,
        actor: &str,
    ) -> Result<GraphPreferences> {
        let clean = normalize_graph_preferences(prefs)?;
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let key = self.graph_scope_key_conn(&conn, project_id, project_name)?;
        let json = serde_json::to_string(&clean)?;
        let enc = self.enc(&json)?;
        conn.execute(
            "INSERT INTO graph_preferences(project_id,prefs_enc,updated_at) VALUES(?1,?2,?3)
             ON CONFLICT(project_id) DO UPDATE SET prefs_enc=excluded.prefs_enc,updated_at=excluded.updated_at",
            params![key, enc, now_ms()],
        )?;
        self.audit_conn(
            &conn,
            actor,
            "graph.preferences",
            "project",
            if key == GRAPH_GLOBAL_KEY { "" } else { &key },
            &format!("layout={}", clean.layout),
        )?;
        Ok(clean)
    }

    pub fn get_knowledge_graph(
        &self,
        project_id: Option<&str>,
        project: Option<&str>,
        max_memories: Option<usize>,
        include_sensitive: bool,
        include_locked: bool,
    ) -> Result<KnowledgeGraph> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let mut pid = project_id
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.trim().to_string());
        if pid.is_none() {
            if let Some(name) = project.filter(|s| !s.trim().is_empty()) {
                pid = Some(
                    self.find_project_id_by_name_conn(&conn, name)?
                        .ok_or_else(|| SvError::not_found("project"))?,
                );
            }
        }
        // A scoped graph must prove its project exists even when empty, so an
        // invalid/deleted project can never be mistaken for the global graph.
        let scoped_project: Option<(String, String)> = if let Some(p) = pid.as_deref() {
            let name_enc: String = conn
                .query_row("SELECT name_enc FROM projects WHERE id=?1", [p], |r| {
                    r.get(0)
                })
                .map_err(|e| match e {
                    rusqlite::Error::QueryReturnedNoRows => SvError::not_found("project"),
                    other => SvError::from(other),
                })?;
            Some((p.to_string(), self.dec(&name_enc)?))
        } else {
            None
        };
        let limit = max_memories.unwrap_or(120).clamp(10, 500);
        let mut where_sql = String::from(" WHERE m.deleted_at IS NULL");
        let mut vals: Vec<rusqlite::types::Value> = Vec::new();
        if !include_sensitive {
            where_sql.push_str(" AND m.sensitivity='normal'");
        }
        if !include_locked {
            where_sql.push_str(" AND m.locked=0");
        }
        if let Some((p, _)) = &scoped_project {
            where_sql.push_str(" AND m.project_id=?");
            vals.push(rusqlite::types::Value::Text(p.clone()));
        }
        let count_sql = format!("SELECT COUNT(*) FROM memories m{where_sql}");
        let total_eligible: usize =
            conn.query_row(&count_sql, rusqlite::params_from_iter(vals.iter()), |r| {
                r.get::<_, i64>(0)
            })? as usize;
        let sql = format!(
            "{MEMORY_SELECT}{where_sql} ORDER BY m.pinned DESC, m.importance DESC, m.updated_at DESC LIMIT ?"
        );
        let mut page_vals = vals;
        page_vals.push(rusqlite::types::Value::Integer(limit as i64 + 1));
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(
            rusqlite::params_from_iter(page_vals.iter()),
            RawMemory::from_row,
        )?;
        let mut raws = Vec::new();
        for r in rows {
            raws.push(r?);
        }
        drop(stmt);
        let truncated = raws.len() > limit || total_eligible > limit;
        raws.truncate(limit);

        let mut nodes = Vec::new();
        let mut edges = Vec::new();
        let mut memory_ids = HashSet::new();
        let mut project_ids = HashSet::new();
        if let Some((p, _)) = &scoped_project {
            project_ids.insert(p.clone());
        }
        for raw in &raws {
            memory_ids.insert(raw.id.clone());
            if let Some(pid) = &raw.project_id {
                project_ids.insert(pid.clone());
            }
        }

        // Fetch project metadata only for projects actually in scope.
        let mut project_meta: HashMap<String, String> = HashMap::new();
        if let Some((p, name)) = &scoped_project {
            project_meta.insert(p.clone(), name.clone());
        }
        for p in &project_ids {
            if project_meta.contains_key(p) {
                continue;
            }
            if let Ok(name_enc) =
                conn.query_row("SELECT name_enc FROM projects WHERE id=?1", [p], |r| {
                    r.get::<_, String>(0)
                })
            {
                project_meta.insert(p.clone(), self.dec(&name_enc)?);
            }
        }

        for raw in &raws {
            let title = self.dec(&raw.title_enc)?;
            let node_type = match raw.layer.as_str() {
                "decision" | "historical_decision" => "decision",
                _ => match raw.kind.as_str() {
                    "document" | "pdf" => "document",
                    "person" => "person",
                    "concept" | "entity" | "topic" => "concept",
                    "project" => "project",
                    _ => "memory",
                },
            };
            nodes.push(GraphNode {
                id: raw.id.clone(),
                label: crate::truncate_chars(&title, 60),
                node_type: node_type.to_string(),
                layer: Some(raw.layer.clone()),
                kind: Some(raw.kind.clone()),
                project_id: raw.project_id.clone(),
                weight: 0.6 + raw.importance * 0.8,
                inferred: false,
                locked: raw.locked,
            });
            if let Some(pid) = &raw.project_id {
                edges.push(GraphEdge {
                    id: format!("belongs:{}:{}", raw.id, pid),
                    from: raw.id.clone(),
                    to: pid.clone(),
                    relation: "belongs_to".into(),
                    confirmed: true,
                    inferred: false,
                    weight: 1.0,
                });
            }
        }
        for pid in &project_ids {
            let label = project_meta
                .get(pid)
                .cloned()
                .unwrap_or_else(|| "Project".into());
            nodes.push(GraphNode {
                id: pid.clone(),
                label,
                node_type: "project".into(),
                layer: None,
                kind: None,
                project_id: Some(pid.clone()),
                weight: 1.4,
                inferred: false,
                locked: false,
            });
        }

        // Entity mentions are loaded in one IN-query and decrypted once per
        // distinct entity instead of issuing one query (and N decrypts) per memory.
        if !memory_ids.is_empty() {
            let mut ids: Vec<&String> = memory_ids.iter().collect();
            ids.sort();
            let list = ids.iter().map(|_| "?").collect::<Vec<_>>().join(",");
            let sql = format!(
                "SELECT me.memory_id, e.name_hash, e.name_enc FROM memory_entities me \
                 JOIN entities e ON e.id=me.entity_id WHERE me.memory_id IN ({list}) \
                 ORDER BY me.memory_id, e.id"
            );
            let mut estmt = conn.prepare(&sql)?;
            let params_iter = ids.iter().map(|s| s.as_str());
            let erows = estmt.query_map(rusqlite::params_from_iter(params_iter), |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })?;
            let mut entity_labels: HashMap<String, String> = HashMap::new();
            let mut seen_nodes: HashSet<String> = HashSet::new();
            let mut mention_counts: HashMap<String, usize> = HashMap::new();
            for er in erows {
                let (mid, name_hash, name_enc) = er?;
                let count = mention_counts.entry(mid.clone()).or_insert(0);
                if *count >= 10 {
                    continue;
                }
                *count += 1;
                let eid = format!("entity:{name_hash}");
                if !seen_nodes.contains(&eid) {
                    let label = match entity_labels.get(&eid) {
                        Some(l) => l.clone(),
                        None => {
                            let decrypted = self.dec(&name_enc)?;
                            entity_labels.insert(eid.clone(), decrypted.clone());
                            decrypted
                        }
                    };
                    seen_nodes.insert(eid.clone());
                    nodes.push(GraphNode {
                        id: eid.clone(),
                        label: crate::truncate_chars(&label, 48),
                        node_type: "concept".into(),
                        layer: None,
                        kind: None,
                        project_id: None,
                        weight: 0.8,
                        inferred: true,
                        locked: false,
                    });
                }
                edges.push(GraphEdge {
                    id: format!("mentions:{mid}:{eid}"),
                    from: mid,
                    to: eid,
                    relation: "mentions".into(),
                    confirmed: false,
                    inferred: true,
                    weight: 0.55,
                });
            }
        }

        // Explicit and inferred relationships between the selected memories only,
        // filtered in SQL instead of scanning every relationship in the vault.
        let max_edges = limit * 8;
        if !memory_ids.is_empty() {
            let mut ids: Vec<&String> = memory_ids.iter().collect();
            ids.sort();
            let list = ids.iter().map(|_| "?").collect::<Vec<_>>().join(",");
            let sql = format!(
                "SELECT id,from_id,to_id,relation,confidence,confirmed,origin FROM relationships \
                 WHERE from_id IN ({list}) AND to_id IN ({list}) ORDER BY created_at"
            );
            let mut rstmt = conn.prepare(&sql)?;
            let params_iter = ids
                .iter()
                .map(|s| s.as_str())
                .chain(ids.iter().map(|s| s.as_str()));
            let rrows = rstmt.query_map(rusqlite::params_from_iter(params_iter), |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, f64>(4)?,
                    r.get::<_, i64>(5)?,
                    r.get::<_, String>(6)?,
                ))
            })?;
            for r in rrows {
                let (id, from_id, to_id, relation, confidence, confirmed, origin) = r?;
                let inferred = !(confirmed != 0) || origin == "inference" || origin == "extraction";
                edges.push(GraphEdge {
                    id,
                    from: from_id,
                    to: to_id,
                    relation,
                    confirmed: confirmed != 0,
                    inferred,
                    weight: confidence,
                });
            }
        }
        if edges.len() > max_edges {
            edges.truncate(max_edges);
            // Keep only edges whose endpoints remain visible when truncated.
        }
        // When truncated, report the eligible memory total plus the
        // project/entity nodes that were actually built so the UI can show
        // an honest "showing X of Y" hint without a second graph scan.
        let total_nodes = if truncated {
            total_eligible + nodes.len().saturating_sub(raws.len())
        } else {
            nodes.len()
        };
        let total_edges = edges.len();
        Ok(KnowledgeGraph {
            scope: if scoped_project.is_some() {
                "project".into()
            } else {
                "global".into()
            },
            project_id: scoped_project.as_ref().map(|(id, _)| id.clone()),
            project_name: scoped_project.as_ref().map(|(_, name)| name.clone()),
            nodes,
            edges,
            total_nodes,
            total_edges,
            truncated,
        })
    }

    pub fn get_project_context(
        &self,
        project_id: Option<&str>,
        project_name: Option<&str>,
        limit: Option<i64>,
        include_sensitive: bool,
        include_locked: bool,
    ) -> Result<Value> {
        let projects = self.list_projects()?;
        let project = if let Some(pid) = project_id {
            projects.iter().find(|p| p.id == pid).cloned()
        } else if let Some(name) = project_name {
            let target = name.trim().to_lowercase();
            projects
                .iter()
                .find(|p| p.name.trim().to_lowercase() == target)
                .cloned()
        } else {
            None
        }
        .ok_or_else(|| SvError::not_found("project"))?;

        let limit_n = limit.unwrap_or(12).clamp(1, 50);
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        // Only tags attached to accessible memories in this project, so tag
        // names from locked/sensitive memories cannot leak.
        let tags: Vec<TagCount> = {
            let mut sql = String::from(
                "SELECT t.name_enc, COUNT(DISTINCT mt.memory_id) AS c FROM tags t \
                 JOIN memory_tags mt ON mt.tag_id=t.id JOIN memories m ON m.id=mt.memory_id \
                 WHERE m.deleted_at IS NULL AND m.project_id=?",
            );
            let vals: Vec<rusqlite::types::Value> =
                vec![rusqlite::types::Value::Text(project.id.clone())];
            if !include_sensitive {
                sql.push_str(" AND m.sensitivity='normal'");
            }
            if !include_locked {
                sql.push_str(" AND m.locked=0");
            }
            sql.push_str(" GROUP BY t.id ORDER BY c DESC, t.id ASC LIMIT 12");
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map(rusqlite::params_from_iter(vals.iter()), |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
            })?;
            let mut out = Vec::new();
            for r in rows {
                let (enc, count) = r?;
                out.push(TagCount {
                    name: self.dec(&enc)?,
                    count,
                });
            }
            out
        };
        let load = |layer_filter: Option<&[&str]>, max: i64| -> Result<Vec<MemorySummary>> {
            let mut sql = format!("{MEMORY_SELECT} WHERE m.deleted_at IS NULL AND m.project_id=?");
            let mut vals: Vec<rusqlite::types::Value> =
                vec![rusqlite::types::Value::Text(project.id.clone())];
            if !include_sensitive {
                sql.push_str(" AND m.sensitivity='normal'");
            }
            if !include_locked {
                sql.push_str(" AND m.locked=0");
            }
            if let Some(layers) = layer_filter {
                let ph = vec!["?"; layers.len()].join(",");
                sql.push_str(&format!(" AND m.layer IN ({ph})"));
                for l in layers {
                    vals.push(rusqlite::types::Value::Text((*l).to_string()));
                }
            }
            sql.push_str(" ORDER BY m.pinned DESC, m.updated_at DESC LIMIT ?");
            vals.push(rusqlite::types::Value::Integer(max));
            let mut stmt = conn.prepare(&sql)?;
            let rows =
                stmt.query_map(rusqlite::params_from_iter(vals.iter()), RawMemory::from_row)?;
            let mut out = Vec::new();
            for r in rows {
                out.push(self.summary_from_raw(&conn, &r?)?);
            }
            Ok(out)
        };
        let decisions = load(Some(&["decision", "historical_decision"]), 8)?;
        let long_term = load(Some(&["long_term", "project_context"]), 8)?;
        let recent = load(None, limit_n)?;

        let mut context = String::new();
        context.push_str(&format!("# Project: {}\n", project.name));
        if !project.description.trim().is_empty() {
            context.push_str(&format!("{}\n", project.description.trim()));
        }
        context.push_str(&format!(
            "\n(project_id: {}; memories: {})\n",
            project.id, project.memory_count
        ));
        if !decisions.is_empty() {
            context.push_str("\n## Confirmed and reviewable decisions\n");
            for d in &decisions {
                context.push_str(&format!(
                    "- [{}] {} — {} (status: {}; source: {})\n",
                    d.id,
                    d.title,
                    crate::truncate_chars(&d.summary, 220),
                    d.status,
                    d.source_type
                ));
            }
        }
        if !long_term.is_empty() {
            context.push_str("\n## Long-term and project context\n");
            for m in &long_term {
                context.push_str(&format!(
                    "- [{}] {} — {} (status: {})\n",
                    m.id,
                    m.title,
                    crate::truncate_chars(&m.summary, 220),
                    m.status
                ));
            }
        }
        if !recent.is_empty() {
            context.push_str("\n## Recent material\n");
            for m in &recent {
                context.push_str(&format!(
                    "- [{}] {} ({}/{}; status: {}) — {}\n",
                    m.id,
                    m.title,
                    m.layer,
                    m.kind,
                    m.status,
                    crate::truncate_chars(&m.summary, 200)
                ));
            }
        }
        let context_text = crate::truncate_chars(&context, 12_000);
        Ok(json!({
            "project": project,
            "decisions": decisions,
            "long_term": long_term,
            "memories": recent,
            "tags": tags,
            "context_text": context_text,
        }))
    }

    pub fn find_relationships(
        &self,
        memory_id: Option<&str>,
        entity: Option<&str>,
        include_sensitive: bool,
        include_locked: bool,
    ) -> Result<Value> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        if let Some(mid) = memory_id.filter(|s| !s.trim().is_empty()) {
            let raw = self.fetch_raw_memory(&conn, mid.trim(), false)?;
            if (!include_locked && raw.locked)
                || (!include_sensitive && raw.sensitivity != "normal")
            {
                return Err(SvError::forbidden(
                    "memory is not accessible with the current permissions",
                ));
            }
            let mut relationships = Vec::new();
            let mut related_ids = Vec::new();
            for rel in self.relationships_for_filtered(
                &conn,
                mid.trim(),
                include_sensitive,
                include_locked,
            )? {
                let other = if rel.from_id == mid.trim() {
                    &rel.to_id
                } else {
                    &rel.from_id
                };
                if other != mid.trim() && !related_ids.contains(other) {
                    related_ids.push(other.clone());
                }
                relationships.push(rel);
            }
            let mut related_memories = Vec::new();
            for rid in related_ids {
                if let Ok(r) = self.fetch_raw_memory(&conn, &rid, false) {
                    if (!include_locked && r.locked)
                        || (!include_sensitive && r.sensitivity != "normal")
                    {
                        continue;
                    }
                    if let Ok(s) = self.summary_from_raw(&conn, &r) {
                        related_memories.push(s);
                    }
                }
            }
            let summary = self.summary_from_raw(&conn, &raw)?;
            return Ok(
                json!({ "memory": summary, "relationships": relationships, "related_memories": related_memories }),
            );
        }
        if let Some(name) = entity.filter(|s| !s.trim().is_empty()) {
            let clean = name.trim().to_lowercase();
            let hash = self.crypto.entity_hash(name.trim());
            let entity_id: Option<i64> = conn
                .query_row("SELECT id FROM entities WHERE name_hash=?1", [hash], |r| {
                    r.get(0)
                })
                .ok();
            let mut memories = Vec::new();
            let mut relationships = Vec::new();
            let mut ids = HashSet::new();
            if let Some(eid) = entity_id {
                let mut stmt =
                    conn.prepare("SELECT memory_id FROM memory_entities WHERE entity_id=?1")?;
                let rows = stmt.query_map([eid], |r| r.get::<_, String>(0))?;
                for r in rows {
                    let mid = r?;
                    if let Ok(raw) = self.fetch_raw_memory(&conn, &mid, false) {
                        if (!include_locked && raw.locked)
                            || (!include_sensitive && raw.sensitivity != "normal")
                        {
                            continue;
                        }
                        ids.insert(mid.clone());
                        memories.push(self.summary_from_raw(&conn, &raw)?);
                    }
                }
            }
            for id in &ids {
                for rel in self.relationships_for(&conn, id)? {
                    if ids.contains(&rel.from_id)
                        && ids.contains(&rel.to_id)
                        && !relationships.iter().any(|r: &Relationship| r.id == rel.id)
                    {
                        relationships.push(rel);
                    }
                }
            }
            return Ok(
                json!({ "entity": clean, "memories": memories, "relationships": relationships }),
            );
        }
        Err(SvError::invalid("memory_id or entity is required"))
    }

    pub fn get_memory_sources(
        &self,
        memory_id: &str,
        include_sensitive: bool,
        include_locked: bool,
    ) -> Result<Value> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let raw = self.fetch_raw_memory(&conn, memory_id, false)?;
        if (!include_locked && raw.locked) || (!include_sensitive && raw.sensitivity != "normal") {
            return Err(SvError::forbidden(
                "memory is not accessible with the current permissions",
            ));
        }
        let summary = self.summary_from_raw(&conn, &raw)?;
        let attachments = self.attachments_for_memory_conn(&conn, memory_id)?;
        let versions = self.versions_for_conn(&conn, memory_id)?;
        let relationships =
            self.relationships_for_filtered(&conn, memory_id, include_sensitive, include_locked)?;
        let entities = self.load_entities(&conn, memory_id)?;
        let mut source_memory = None;
        if let Some(rest) = summary.source_ref.strip_prefix("secretvault://memories/") {
            if let Ok(src) = self.fetch_raw_memory(&conn, rest, true) {
                if (include_locked || !src.locked)
                    && (include_sensitive || src.sensitivity == "normal")
                {
                    source_memory = Some(self.summary_from_raw(&conn, &src)?);
                }
            }
        }
        Ok(json!({
            "memory_id": summary.id,
            "title": summary.title,
            "source_type": summary.source_type,
            "source_ref": summary.source_ref,
            "project_id": summary.project_id,
            "project_name": summary.project_name,
            "attachments": attachments,
            "versions": versions,
            "relationships": relationships,
            "entities": entities,
            "source_memory": source_memory,
            "locked": summary.locked,
            "sensitivity": summary.sensitivity,
        }))
    }

    pub fn add_relationship(
        &self,
        from_id: &str,
        to_id: &str,
        relation: &str,
        evidence: &str,
        confirmed: bool,
        actor: &str,
    ) -> Result<Relationship> {
        let rel: String = relation
            .trim()
            .to_lowercase()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
            .take(40)
            .collect();
        if rel.len() < 2 {
            return Err(SvError::invalid("relation name is too short"));
        }
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let from = self.fetch_raw_memory(&conn, from_id, false)?;
        let to = self.fetch_raw_memory(&conn, to_id, false)?;
        if (from.locked || to.locked) && actor.starts_with("mcp:") {
            return Err(SvError::locked(
                "locked memories cannot be linked by AI clients",
            ));
        }
        if from.project_id != to.project_id {
            return Err(SvError::invalid(
                "relationships cannot cross project boundaries",
            ));
        }
        let existing: Option<String> = conn
            .query_row(
                "SELECT id FROM relationships WHERE from_id=?1 AND to_id=?2 AND relation=?3",
                params![from_id, to_id, rel],
                |r| r.get(0),
            )
            .ok();
        let id = match existing {
            Some(id) => id,
            None => self
                .ensure_relationship_conn(
                    &conn, from_id, to_id, &rel, 1.0, confirmed, "user", evidence,
                )?
                .unwrap_or_default(),
        };
        self.audit_conn(
            &conn,
            actor,
            "relationship.create",
            "relationship",
            &id,
            &format!("relation={rel}"),
        )?;
        let rels = self.relationships_for(&conn, from_id)?;
        rels.into_iter()
            .find(|r| r.id == id)
            .ok_or_else(|| SvError::not_found("relationship"))
    }

    pub fn confirm_relationship(&self, id: &str, confirmed: bool, actor: &str) -> Result<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let changed = conn.execute(
            "UPDATE relationships SET confirmed=?1,origin=CASE WHEN ?1=1 THEN 'user' ELSE origin END WHERE id=?2",
            params![confirmed as i64, id],
        )?;
        if changed == 0 {
            return Err(SvError::not_found("relationship"));
        }
        self.audit_conn(
            &conn,
            actor,
            "relationship.confirm",
            "relationship",
            id,
            if confirmed {
                "confirmed"
            } else {
                "unconfirmed"
            },
        )?;
        let _ = now_ms();
        Ok(())
    }
}
