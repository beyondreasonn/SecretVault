//! Knowledge graph, project context, relationship queries and source attribution.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};

use crate::error::{Result, SvError};
use crate::models::*;
use crate::now_ms;
use crate::progress::OperationGuard;
use crate::vault::{
    validate_color, validate_enum, RawMemory, Vault, MEMORY_SELECT, MEMORY_SELECT_LIGHT,
};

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
        self.get_knowledge_graph_with_op(
            project_id,
            project,
            max_memories,
            include_sensitive,
            include_locked,
            None,
        )
    }

    pub fn get_knowledge_graph_with_op(
        &self,
        project_id: Option<&str>,
        project: Option<&str>,
        max_memories: Option<usize>,
        include_sensitive: bool,
        include_locked: bool,
        op: Option<&OperationGuard>,
    ) -> Result<KnowledgeGraph> {
        let started = Instant::now();
        if let Some(op) = op {
            op.set_stage("loading", "Loading encrypted graph records");
            op.check_cancel()?;
        }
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
        let scope_key = scoped_project
            .as_ref()
            .map(|(id, _)| id.clone())
            .unwrap_or_else(|| GRAPH_GLOBAL_KEY.to_string());
        // Layout is Rust-owned and uses the persisted per-scope preference.
        let layout = {
            let stored: Option<String> = conn
                .query_row(
                    "SELECT prefs_enc FROM graph_preferences WHERE project_id=?1",
                    [&scope_key],
                    |r| r.get(0),
                )
                .optional()?;
            stored
                .and_then(|enc| self.dec(&enc).ok())
                .and_then(|raw| serde_json::from_str::<GraphPreferences>(&raw).ok())
                .map(|p| p.layout)
                .filter(|l| GRAPH_LAYOUTS.contains(&l.as_str()))
                .unwrap_or_else(|| "force".into())
        };

        // No arbitrary node cap: by default the whole eligible scope is built.
        // A caller-supplied max is still honored for small previews.
        let limit = max_memories.filter(|n| *n > 0);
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
        let mut sql = format!(
            "{MEMORY_SELECT_LIGHT}{where_sql} ORDER BY m.pinned DESC, m.importance DESC, m.updated_at DESC"
        );
        if let Some(limit) = limit {
            sql.push_str(" LIMIT ?");
            vals.push(rusqlite::types::Value::Integer(limit as i64));
        }
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(vals.iter()), RawMemory::from_row)?;
        let mut raws = Vec::with_capacity(total_eligible.min(4096));
        for r in rows {
            raws.push(r?);
        }
        drop(stmt);
        let truncated = limit.map(|l| total_eligible > l).unwrap_or(false);
        if let Some(op) = op {
            op.set_progress(raws.len() as u64, total_eligible as u64);
            op.set_stage("building", "Building graph relationships");
            op.check_cancel()?;
        }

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

        // Project nodes share the node-id namespace with memories, entities and
        // other projects. User-authored packages can legitimately contain a
        // memory id equal to its project id (or any other project id), so
        // disambiguate the project node instead of emitting duplicate ids and
        // failing on graph_layout's (scope, layout, node_id) key.
        let mut sorted_projects: Vec<&String> = project_ids.iter().collect();
        sorted_projects.sort();
        let mut used_node_ids: HashSet<String> = memory_ids.clone();
        let mut project_node_ids: HashMap<String, String> =
            HashMap::with_capacity(project_ids.len());
        for pid in sorted_projects {
            let base = if memory_ids.contains(pid) {
                format!("project:{pid}")
            } else {
                pid.clone()
            };
            let node_id = reserve_graph_node_id(base, &mut used_node_ids);
            project_node_ids.insert(pid.clone(), node_id);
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
                label: title,
                node_type: node_type.to_string(),
                layer: Some(raw.layer.clone()),
                kind: Some(raw.kind.clone()),
                project_id: raw.project_id.clone(),
                weight: 0.6 + raw.importance * 0.8,
                inferred: false,
                locked: raw.locked,
                x: 0.0,
                y: 0.0,
                degree: 0,
                lod: String::new(),
            });
            if let Some(pid) = &raw.project_id {
                let project_node = project_node_ids
                    .get(pid)
                    .cloned()
                    .unwrap_or_else(|| pid.clone());
                edges.push(GraphEdge {
                    id: format!("belongs:{}:{}", raw.id, pid),
                    from: raw.id.clone(),
                    to: project_node,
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
            let node_id = project_node_ids
                .get(pid)
                .cloned()
                .unwrap_or_else(|| pid.clone());
            nodes.push(GraphNode {
                id: node_id,
                label,
                node_type: "project".into(),
                layer: None,
                kind: None,
                project_id: Some(pid.clone()),
                weight: 1.4,
                inferred: false,
                locked: false,
                x: 0.0,
                y: 0.0,
                degree: 0,
                lod: String::new(),
            });
        }

        // Entity mentions are loaded in chunked IN queries (respecting SQLite
        // variable limits for thousands of nodes) and decrypted once per entity.
        if !memory_ids.is_empty() {
            let mut ids: Vec<String> = memory_ids.iter().cloned().collect();
            ids.sort();
            let mut entity_node_ids: HashMap<String, String> = HashMap::new();
            for chunk in ids.chunks(400) {
                if let Some(op) = op {
                    op.check_cancel()?;
                }
                let list = chunk.iter().map(|_| "?").collect::<Vec<_>>().join(",");
                let sql = format!(
                    "SELECT me.memory_id, e.name_hash, e.name_enc FROM memory_entities me \
                     JOIN entities e ON e.id=me.entity_id WHERE me.memory_id IN ({list}) \
                     ORDER BY me.memory_id, e.id"
                );
                let mut estmt = conn.prepare(&sql)?;
                let params_iter = chunk.iter().map(|s| s.as_str());
                let erows = estmt.query_map(rusqlite::params_from_iter(params_iter), |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                    ))
                })?;
                for er in erows {
                    let (mid, name_hash, name_enc) = er?;
                    let eid_key = format!("entity:{name_hash}");
                    let eid = if let Some(existing) = entity_node_ids.get(&eid_key) {
                        existing.clone()
                    } else {
                        let node_id = reserve_graph_node_id(eid_key.clone(), &mut used_node_ids);
                        entity_node_ids.insert(eid_key, node_id.clone());
                        let label = self.dec(&name_enc)?;
                        nodes.push(GraphNode {
                            id: node_id.clone(),
                            label,
                            node_type: "concept".into(),
                            layer: None,
                            kind: None,
                            project_id: None,
                            weight: 0.8,
                            inferred: true,
                            locked: false,
                            x: 0.0,
                            y: 0.0,
                            degree: 0,
                            lod: String::new(),
                        });
                        node_id
                    };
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
        }

        // Explicit and inferred relationships whose endpoints are both visible.
        // Load once and filter in Rust to avoid SQLite variable limits.
        {
            let mut rstmt = conn.prepare(
                "SELECT id,from_id,to_id,relation,confidence,confirmed,origin \
                 FROM relationships ORDER BY created_at",
            )?;
            let rrows = rstmt.query_map([], |r| {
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
                if from_id == to_id
                    || !memory_ids.contains(&from_id)
                    || !memory_ids.contains(&to_id)
                {
                    continue;
                }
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
        if let Some(op) = op {
            op.set_stage("layout", "Laying out graph coordinates");
            op.check_cancel()?;
        }

        // Load persisted positions keyed by scope + layout mode. Returning
        // saved coordinates verbatim keeps navigation stable across reloads.
        let saved: HashMap<String, (f64, f64)> = {
            let mut stmt = conn
                .prepare("SELECT node_id,x,y FROM graph_layout WHERE scope_key=?1 AND layout=?2")?;
            let rows = stmt.query_map(params![scope_key, layout], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, f64>(1)?,
                    r.get::<_, f64>(2)?,
                ))
            })?;
            let mut m = HashMap::new();
            for r in rows {
                let (id, x, y) = r?;
                // Ignore corrupted or non-finite persisted coordinates so they
                // never reach the JSON response or poison all_saved.
                if x.is_finite()
                    && y.is_finite()
                    && (-1.0..=1.0).contains(&x)
                    && (-1.0..=1.0).contains(&y)
                {
                    m.insert(id, (x, y));
                }
            }
            m
        };
        let all_saved = nodes.is_empty() || nodes.iter().all(|n| saved.contains_key(&n.id));
        let mut positions_persisted = false;
        let positions: Vec<(f64, f64)> = if all_saved {
            nodes
                .iter()
                .map(|n| saved.get(&n.id).copied().unwrap_or((0.0, 0.0)))
                .collect()
        } else {
            let computed = compute_graph_positions(&nodes, &edges, &layout, &saved);
            let tx = conn.unchecked_transaction()?;
            tx.execute(
                "DELETE FROM graph_layout WHERE scope_key=?1 AND layout=?2",
                params![scope_key, layout],
            )?;
            {
                let mut ins = tx.prepare(
                    "INSERT INTO graph_layout(scope_key,layout,node_id,x,y,updated_at) \
                     VALUES(?1,?2,?3,?4,?5,?6)",
                )?;
                let now = now_ms();
                for (idx, node) in nodes.iter().enumerate() {
                    let (x, y) = computed[idx];
                    ins.execute(params![scope_key, layout, node.id, x, y, now])?;
                }
            }
            tx.commit()?;
            positions_persisted = true;
            computed
        };
        if all_saved {
            positions_persisted = true;
        }

        let mut degrees: HashMap<String, usize> = HashMap::new();
        for edge in &edges {
            *degrees.entry(edge.from.clone()).or_insert(0) += 1;
            *degrees.entry(edge.to.clone()).or_insert(0) += 1;
        }
        for (idx, node) in nodes.iter_mut().enumerate() {
            node.x = positions[idx].0;
            node.y = positions[idx].1;
            let degree = degrees.get(&node.id).copied().unwrap_or(0);
            node.degree = degree;
            node.lod = if node.node_type == "project" || degree >= 8 {
                "high".into()
            } else if degree >= 2 {
                "medium".into()
            } else {
                "low".into()
            };
        }
        let total_nodes = if truncated {
            total_eligible + nodes.len().saturating_sub(raws.len())
        } else {
            nodes.len()
        };
        let total_edges = edges.len();
        if let Some(op) = op {
            op.set_progress(1, 1);
        }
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
            layout,
            layout_ms: started.elapsed().as_millis() as u64,
            positions_persisted,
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
        self.get_project_context_page(
            project_id,
            project_name,
            limit,
            0,
            include_sensitive,
            include_locked,
        )
    }

    /// Paginated project context for lazy UI rendering. The MCP-facing
    /// `get_project_context` call above remains an unpaginated convenience
    /// wrapper with offset 0.
    #[allow(clippy::too_many_arguments)]
    pub fn get_project_context_page(
        &self,
        project_id: Option<&str>,
        project_name: Option<&str>,
        limit: Option<i64>,
        offset: i64,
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

        let limit_n = limit.filter(|l| *l > 0).unwrap_or(-1);
        let offset_n = offset.max(0);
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
            sql.push_str(" GROUP BY t.id ORDER BY c DESC, t.id ASC");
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
            sql.push_str(" ORDER BY m.pinned DESC, m.updated_at DESC LIMIT ? OFFSET ?");
            vals.push(rusqlite::types::Value::Integer(max));
            vals.push(rusqlite::types::Value::Integer(offset_n));
            let mut stmt = conn.prepare(&sql)?;
            let rows =
                stmt.query_map(rusqlite::params_from_iter(vals.iter()), RawMemory::from_row)?;
            let mut out = Vec::new();
            for r in rows {
                out.push(self.summary_from_raw(&conn, &r?)?);
            }
            Ok(out)
        };
        let decisions = load(Some(&["decision", "historical_decision"]), limit_n)?;
        let long_term = load(Some(&["long_term", "project_context"]), limit_n)?;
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
                    d.id, d.title, d.summary, d.status, d.source_type
                ));
            }
        }
        if !long_term.is_empty() {
            context.push_str("\n## Long-term and project context\n");
            for m in &long_term {
                context.push_str(&format!(
                    "- [{}] {} — {} (status: {})\n",
                    m.id, m.title, m.summary, m.status
                ));
            }
        }
        if !recent.is_empty() {
            context.push_str("\n## Recent material\n");
            for m in &recent {
                context.push_str(&format!(
                    "- [{}] {} ({}/{}; status: {}) — {}\n",
                    m.id, m.title, m.layer, m.kind, m.status, m.summary
                ));
            }
        }
        let context_text = context;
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

// ---------------------------------------------------------------------------
// Rust-owned graph layout (normalized coordinates in roughly [-1, 1]).
// Deterministic, organic (non-grid) initial placement with a spatial-grid
// force approximation so thousands of nodes lay out in bounded time.
// ---------------------------------------------------------------------------

fn stable_hash(text: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in text.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// Reserves a unique graph node id. Existing valid ids are kept verbatim; a
/// colliding id gets a stable prefix/suffix derived from its base.
fn reserve_graph_node_id(base: String, used: &mut HashSet<String>) -> String {
    if used.insert(base.clone()) {
        return base;
    }
    let mut n = 2usize;
    loop {
        let candidate = format!("{base}#{n}");
        if used.insert(candidate.clone()) {
            return candidate;
        }
        n += 1;
    }
}

fn hash_unit(h: u64, salt: u64) -> f64 {
    let mut x = h.wrapping_add(salt.wrapping_mul(0x9E3779B97F4A7C15));
    x ^= x >> 30;
    x = x.wrapping_mul(0xBF58476D1CE4E5B9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94D049BB133111EB);
    x ^= x >> 31;
    (x & 0xFFFFFF) as f64 / 16_777_216.0
}

fn fit_positions(pos: &mut [(f64, f64)]) {
    let mut max_abs: f64 = 0.0;
    for (x, y) in pos.iter() {
        max_abs = max_abs.max(x.abs()).max(y.abs());
    }
    if max_abs > 0.0 {
        let scale = 0.96 / max_abs;
        for (x, y) in pos.iter_mut() {
            *x *= scale;
            *y *= scale;
        }
    }
}

fn spiral_position(i: usize, n: usize, hash: u64) -> (f64, f64) {
    let golden = 2.399_963_229_728_65_f64;
    let jitter_a = (hash_unit(hash, 1) - 0.5) * 0.42;
    let jitter_r = 0.90 + hash_unit(hash, 2) * 0.20;
    let angle = (i as f64) * golden + jitter_a;
    let radius = (((i as f64) + 0.5) / (n.max(1) as f64)).sqrt() * 0.86 * jitter_r;
    (angle.cos() * radius, angle.sin() * radius)
}

fn layout_force(
    nodes: &[GraphNode],
    edges: &[GraphEdge],
    saved: &HashMap<String, (f64, f64)>,
) -> Vec<(f64, f64)> {
    let n = nodes.len();
    if n == 0 {
        return Vec::new();
    }
    let has_saved = nodes.iter().any(|node| saved.contains_key(&node.id));
    let mut xs = vec![0.0_f64; n];
    let mut ys = vec![0.0_f64; n];
    let mut pinned = vec![false; n];
    for (i, node) in nodes.iter().enumerate() {
        if let Some((x, y)) = saved.get(&node.id) {
            xs[i] = *x;
            ys[i] = *y;
            pinned[i] = has_saved;
        } else {
            let (x, y) = spiral_position(i, n, stable_hash(&node.id));
            xs[i] = x;
            ys[i] = y;
        }
    }
    if nodes.iter().all(|node| saved.contains_key(&node.id)) {
        return xs.into_iter().zip(ys).collect();
    }
    let mut index_by_id: HashMap<&str, usize> = HashMap::with_capacity(n * 2);
    for (i, node) in nodes.iter().enumerate() {
        index_by_id.insert(node.id.as_str(), i);
    }
    let mut edge_pairs: Vec<(usize, usize)> = Vec::with_capacity(edges.len());
    let mut seen_pairs: HashSet<(usize, usize)> = HashSet::with_capacity(edges.len() * 2);
    for edge in edges {
        let Some(&a) = index_by_id.get(edge.from.as_str()) else {
            continue;
        };
        let Some(&b) = index_by_id.get(edge.to.as_str()) else {
            continue;
        };
        if a == b {
            continue;
        }
        let pair = if a < b { (a, b) } else { (b, a) };
        if seen_pairs.insert(pair) {
            edge_pairs.push(pair);
        }
    }
    let iterations = match n {
        0..=40 => 70,
        41..=150 => 46,
        151..=600 => 28,
        601..=2000 => 18,
        _ => 12,
    };
    let grid_n = (((n as f64) / 5.0).sqrt().round() as usize).clamp(6, 28);
    let cell_span = 2.2_f64;
    let cell_size = cell_span / grid_n as f64;
    let cells_total = grid_n * grid_n;
    let repulsion = 0.014_f64;
    let spring = 0.028_f64;
    let gravity = 0.012_f64;
    let max_step = 0.08_f64;
    let mut cell_of = vec![0usize; n];
    let mut cell_count = vec![0usize; cells_total];
    let mut cell_sum_x = vec![0.0_f64; cells_total];
    let mut cell_sum_y = vec![0.0_f64; cells_total];
    let mut cell_head = vec![usize::MAX; cells_total];
    let mut cell_next = vec![usize::MAX; n];
    let mut fx = vec![0.0_f64; n];
    let mut fy = vec![0.0_f64; n];

    for _ in 0..iterations {
        cell_count.fill(0);
        cell_sum_x.fill(0.0);
        cell_sum_y.fill(0.0);
        cell_head.fill(usize::MAX);
        for i in 0..n {
            let gx = (((xs[i] + 1.1) / cell_size).floor() as isize).clamp(0, grid_n as isize - 1)
                as usize;
            let gy = (((ys[i] + 1.1) / cell_size).floor() as isize).clamp(0, grid_n as isize - 1)
                as usize;
            let c = gx * grid_n + gy;
            cell_of[i] = c;
            cell_count[c] += 1;
            cell_sum_x[c] += xs[i];
            cell_sum_y[c] += ys[i];
            cell_next[i] = cell_head[c];
            cell_head[c] = i;
        }
        for i in 0..n {
            if pinned[i] {
                continue;
            }
            let mut axis_x = 0.0_f64;
            let mut axis_y = 0.0_f64;
            let own = cell_of[i];
            let mut j = cell_head[own];
            while j != usize::MAX {
                if j != i {
                    let mut dx = xs[i] - xs[j];
                    let mut dy = ys[i] - ys[j];
                    let mut d2 = dx * dx + dy * dy;
                    if d2 < 0.0004 {
                        dx += (((i + j) % 7) as f64 - 3.0) * 0.01;
                        dy += (((i * 3 + j) % 7) as f64 - 3.0) * 0.01;
                        d2 = dx * dx + dy * dy + 0.0004;
                    }
                    let inv = repulsion / d2;
                    let d = d2.sqrt();
                    axis_x += dx / d * inv;
                    axis_y += dy / d * inv;
                }
                j = cell_next[j];
            }
            // Only inspect local neighboring cells instead of scanning the
            // whole grid for every node and iteration. Gravity still supplies
            // the long-range contraction and this keeps layout O(n) for large
            // imported projects while remaining deterministic.
            let own_gx = own / grid_n;
            let own_gy = own % grid_n;
            let radius = if grid_n <= 10 { 2isize } else { 3isize };
            let min_gx = (own_gx as isize - radius).max(0) as usize;
            let max_gx = (own_gx as isize + radius).min(grid_n as isize - 1) as usize;
            let min_gy = (own_gy as isize - radius).max(0) as usize;
            let max_gy = (own_gy as isize + radius).min(grid_n as isize - 1) as usize;
            for gx in min_gx..=max_gx {
                let row_offset = gx * grid_n;
                for gy in min_gy..=max_gy {
                    let c = row_offset + gy;
                    if c == own {
                        continue;
                    }
                    let count = cell_count[c];
                    if count == 0 {
                        continue;
                    }
                    let cx = cell_sum_x[c] / count as f64;
                    let cy = cell_sum_y[c] / count as f64;
                    let mut dx = xs[i] - cx;
                    let mut dy = ys[i] - cy;
                    let mut d2 = dx * dx + dy * dy;
                    if d2 < 0.0016 {
                        dx += (((i + c) % 7) as f64 - 3.0) * 0.008;
                        dy += (((i * 3 + c) % 7) as f64 - 3.0) * 0.008;
                        d2 = dx * dx + dy * dy + 0.0016;
                    }
                    let inv = repulsion * count as f64 / d2;
                    let d = d2.sqrt();
                    axis_x += dx / d * inv;
                    axis_y += dy / d * inv;
                }
            }
            fx[i] = axis_x;
            fy[i] = axis_y;
        }
        for &(a, b) in &edge_pairs {
            let dx = xs[b] - xs[a];
            let dy = ys[b] - ys[a];
            let dist = (dx * dx + dy * dy).sqrt().max(0.001);
            let pull = (dist - 0.42) * spring;
            let ux = dx / dist;
            let uy = dy / dist;
            if !pinned[a] {
                fx[a] += ux * pull;
                fy[a] += uy * pull;
            }
            if !pinned[b] {
                fx[b] -= ux * pull;
                fy[b] -= uy * pull;
            }
        }
        for i in 0..n {
            if pinned[i] {
                continue;
            }
            fx[i] -= xs[i] * gravity;
            fy[i] -= ys[i] * gravity;
            xs[i] = (xs[i] + fx[i].clamp(-max_step, max_step)).clamp(-0.96, 0.96);
            ys[i] = (ys[i] + fy[i].clamp(-max_step, max_step)).clamp(-0.96, 0.96);
        }
    }
    let mut out: Vec<(f64, f64)> = xs.into_iter().zip(ys).collect();
    if !has_saved {
        fit_positions(&mut out);
    }
    out
}

fn layout_radial(nodes: &[GraphNode]) -> Vec<(f64, f64)> {
    let n = nodes.len();
    if n == 0 {
        return Vec::new();
    }
    let mut out = vec![(0.0, 0.0); n];
    let projects: Vec<usize> = nodes
        .iter()
        .enumerate()
        .filter(|(_, node)| node.node_type == "project")
        .map(|(i, _)| i)
        .collect();
    let mut others: Vec<usize> = nodes
        .iter()
        .enumerate()
        .filter(|(_, node)| node.node_type != "project")
        .map(|(i, _)| i)
        .collect();
    others.sort_by_key(|&i| stable_hash(&nodes[i].id));
    let project_ring = if projects.len() <= 1 { 0.0 } else { 0.30 };
    for (k, &i) in projects.iter().enumerate() {
        let angle = (k as f64 / projects.len() as f64) * std::f64::consts::TAU
            + (hash_unit(stable_hash(&nodes[i].id), 3) - 0.5) * 0.35
            - std::f64::consts::FRAC_PI_2;
        out[i] = (angle.cos() * project_ring, angle.sin() * project_ring);
    }
    let m = others.len().max(1);
    let rings = (((m as f64) / 14.0).sqrt().ceil() as usize).clamp(1, 14);
    for (k, &i) in others.iter().enumerate() {
        let h = stable_hash(&nodes[i].id);
        let ring = k % rings;
        let angle = (k as f64) * 2.399_963_229_728_65 + (hash_unit(h, 4) - 0.5) * 0.5;
        let inner = if projects.len() <= 1 { 0.18 } else { 0.46 };
        let radius = if rings == 1 {
            0.62
        } else {
            inner + (0.94 - inner) * (ring as f64 / (rings - 1) as f64)
        };
        let wobble = 0.92 + hash_unit(h, 5) * 0.14;
        let idx = (k * rings + ring) % m;
        let _ = idx;
        out[i] = (
            (angle.cos() * radius * wobble).clamp(-0.96, 0.96),
            (angle.sin() * radius * wobble).clamp(-0.96, 0.96),
        );
    }
    out
}

fn layout_hierarchical(nodes: &[GraphNode]) -> Vec<(f64, f64)> {
    let n = nodes.len();
    if n == 0 {
        return Vec::new();
    }
    let level_of = |node: &GraphNode| -> usize {
        match node.node_type.as_str() {
            "project" => 0,
            "decision" => 1,
            "document" => 2,
            "concept" | "person" => 3,
            _ => 2,
        }
    };
    let mut groups: Vec<Vec<usize>> = vec![Vec::new(); 4];
    for (i, node) in nodes.iter().enumerate() {
        groups[level_of(node)].push(i);
    }
    for group in groups.iter_mut() {
        group.sort_by_key(|&i| stable_hash(&nodes[i].id));
    }
    let mut out = vec![(0.0, 0.0); n];
    let levels = groups.iter().filter(|g| !g.is_empty()).count().max(1);
    let band = 1.84 / levels as f64;
    let mut level_idx = 0usize;
    for group in &groups {
        if group.is_empty() {
            continue;
        }
        let y_base = -0.90 + band * (level_idx as f64 + 0.5);
        let rows = ((group.len() as f64) / 36.0).ceil() as usize;
        let per_row = (group.len() + rows - 1) / rows.max(1);
        for (k, &i) in group.iter().enumerate() {
            let h = stable_hash(&nodes[i].id);
            let row = k / per_row.max(1);
            let col = k % per_row.max(1);
            let x = if per_row <= 1 {
                0.0
            } else {
                -0.92 + 1.84 * (col as f64 / (per_row - 1) as f64)
            };
            let stagger = if row.is_multiple_of(2) {
                0.0
            } else {
                0.5 / per_row.max(1) as f64
            };
            let jitter_x = (hash_unit(h, 6) - 0.5) * 0.05;
            let jitter_y = (hash_unit(h, 7) - 0.5) * (band * 0.22);
            let row_gap = if rows <= 1 {
                0.0
            } else {
                band * 0.62 / rows as f64
            };
            let y = y_base + (row as f64 - (rows - 1) as f64 / 2.0) * row_gap + jitter_y;
            out[i] = (
                (x + stagger + jitter_x).clamp(-0.96, 0.96),
                y.clamp(-0.96, 0.96),
            );
        }
        level_idx += 1;
    }
    out
}

fn layout_cluster(nodes: &[GraphNode]) -> Vec<(f64, f64)> {
    let n = nodes.len();
    if n == 0 {
        return Vec::new();
    }
    let mut groups: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, node) in nodes.iter().enumerate() {
        groups.entry(node.node_type.as_str()).or_default().push(i);
    }
    let mut keys: Vec<&str> = groups.keys().copied().collect();
    keys.sort_unstable();
    for key in &keys {
        if let Some(group) = groups.get_mut(key) {
            group.sort_by_key(|&i| stable_hash(&nodes[i].id));
        }
    }
    let count = keys.len().max(1);
    let centers: Vec<(f64, f64)> = keys
        .iter()
        .enumerate()
        .map(|(k, key)| {
            if count == 1 {
                (0.0, 0.0)
            } else {
                let angle = (k as f64 / count as f64) * std::f64::consts::TAU
                    + (hash_unit(stable_hash(key), 8) - 0.5) * 0.25
                    - std::f64::consts::FRAC_PI_2;
                let radius = if count <= 2 { 0.42 } else { 0.56 };
                (angle.cos() * radius, angle.sin() * radius)
            }
        })
        .collect();
    let mut out = vec![(0.0, 0.0); n];
    for (k, key) in keys.iter().enumerate() {
        let Some(group) = groups.get(key) else {
            continue;
        };
        let (cx, cy) = centers[k];
        let max_r = (0.10 + (group.len() as f64).sqrt() * 0.035).min(0.36);
        for (idx, &i) in group.iter().enumerate() {
            let h = stable_hash(&nodes[i].id);
            let angle = idx as f64 * 2.399_963_229_728_65 + (hash_unit(h, 9) - 0.5) * 0.5;
            let r = max_r
                * (((idx as f64 + 0.5) / group.len() as f64).sqrt())
                * (0.88 + hash_unit(h, 10) * 0.24);
            out[i] = (
                (cx + angle.cos() * r).clamp(-0.96, 0.96),
                (cy + angle.sin() * r).clamp(-0.96, 0.96),
            );
        }
    }
    out
}

fn compute_graph_positions(
    nodes: &[GraphNode],
    edges: &[GraphEdge],
    layout: &str,
    saved: &HashMap<String, (f64, f64)>,
) -> Vec<(f64, f64)> {
    let mut out = match layout {
        "hierarchical" => layout_hierarchical(nodes),
        "radial" => layout_radial(nodes),
        "cluster" => layout_cluster(nodes),
        _ => layout_force(nodes, edges, saved),
    };
    if layout != "force" {
        for (i, node) in nodes.iter().enumerate() {
            if let Some((x, y)) = saved.get(&node.id) {
                out[i] = (*x, *y);
            }
        }
        if saved.is_empty() {
            fit_positions(&mut out);
        }
    }
    out
}
