//! Knowledge graph, project context, relationship queries and source attribution.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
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

const GRAPH_CACHE_BUDGET_BYTES: usize = 24 * 1024 * 1024;
const GRAPH_GRID_DIM: usize = 32;
const GRAPH_SCENE_DEFAULT_NODES: usize = 700;
const GRAPH_SCENE_MAX_NODES: usize = 1200;
const GRAPH_SCENE_DEFAULT_EDGES: usize = 1400;
const GRAPH_SCENE_MAX_EDGES: usize = 2400;
const GRAPH_NODE_PAGE_DEFAULT: usize = 50;
const GRAPH_NODE_PAGE_MAX: usize = 100;
const GRAPH_SELECTED_NEIGHBOR_RESERVE: usize = 16;

#[derive(Clone, Debug, PartialEq, Eq)]
struct GraphCacheKey {
    scope_key: String,
    layout: String,
    revision: u64,
    include_sensitive: bool,
    include_locked: bool,
    limit: Option<usize>,
}

/// Single-entry graph snapshot cache owned by the vault. The snapshot keeps
/// only compact Rust structures; Android receives bounded scene packets.
pub(crate) struct GraphCacheEntry {
    key: GraphCacheKey,
    snapshot: Arc<GraphSnapshot>,
}

#[derive(Clone, Debug)]
struct SnapshotNode {
    id: String,
    label: String,
    node_type: String,
    layer: Option<String>,
    kind: Option<String>,
    project_id: Option<String>,
    weight: f64,
    inferred: bool,
    locked: bool,
    x: f64,
    y: f64,
    degree: usize,
    lod: String,
    memory: bool,
    openable: bool,
    /// True for every row originating from the memories table (including
    /// entity/concept/person memory kinds), used for relationship filtering.
    raw_memory: bool,
}

#[derive(Clone, Debug)]
struct SnapshotEdge {
    id: String,
    from: u32,
    to: u32,
    relation: String,
    confirmed: bool,
    inferred: bool,
    weight: f64,
}

struct GraphSnapshot {
    scope: String,
    project_id: Option<String>,
    project_name: Option<String>,
    layout: String,
    nodes: Vec<SnapshotNode>,
    edges: Vec<SnapshotEdge>,
    /// Node id -> index. Node ids are unique after collision reservation.
    id_index: HashMap<String, u32>,
    adj_start: Vec<u32>,
    adj_edges: Vec<u32>,
    total_nodes: usize,
    total_edges: usize,
    truncated: bool,
    positions_persisted: bool,
}

fn validate_hidden_types(hidden: &[String]) -> Result<()> {
    for kind in hidden {
        if !GRAPH_NODE_TYPES.contains(&kind.as_str()) {
            return Err(SvError::invalid(format!("unknown graph node type: {kind}")));
        }
    }
    Ok(())
}

/// Fingerprints only graph-affecting tables (not audit/preferences/layout
/// writes), so saving appearance/filter preferences or writing persisted
/// coordinates does not force a full snapshot rebuild. Sums of revisions and
/// entity association counts catch edits even when timestamps share a millis.
type GraphRevisionRow = (
    i64,
    i64,
    i64,
    i64,
    i64,
    i64,
    i64,
    i64,
    i64,
    i64,
    String,
    i64,
    i64,
    i64,
);

fn graph_revision_conn(conn: &rusqlite::Connection) -> Result<u64> {
    let values: GraphRevisionRow = conn.query_row(
        "SELECT
                (SELECT COUNT(*) FROM memories),
                (SELECT COALESCE(MAX(updated_at),0) FROM memories),
                (SELECT COALESCE(SUM(revision),0) FROM memories),
                (SELECT COUNT(*) FROM projects),
                (SELECT COALESCE(MAX(updated_at),0) FROM projects),
                (SELECT COALESCE(SUM(revision),0) FROM projects),
                (SELECT COUNT(*) FROM relationships),
                (SELECT COALESCE(MAX(created_at),0) FROM relationships),
                (SELECT COALESCE(SUM(confirmed),0) FROM relationships),
                (SELECT COUNT(*) FROM memory_entities),
                (SELECT COALESCE(MAX(memory_id),'') FROM memory_entities),
                (SELECT COALESCE(SUM(entity_id),0) FROM memory_entities),
                (SELECT COUNT(*) FROM entities),
                (SELECT COALESCE(MAX(id),0) FROM entities)",
        [],
        |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
                r.get(7)?,
                r.get(8)?,
                r.get(9)?,
                r.get(10)?,
                r.get(11)?,
                r.get(12)?,
                r.get(13)?,
            ))
        },
    )?;
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for value in [
        values.0, values.1, values.2, values.3, values.4, values.5, values.6, values.7, values.8,
        values.9, values.11, values.12, values.13,
    ] {
        for byte in (value as u64).to_le_bytes() {
            hash ^= byte as u64;
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    for byte in values.10.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    Ok(hash)
}

fn graph_grid_coord(value: f64, dim: usize) -> usize {
    let clamped = if value.is_finite() {
        value.clamp(-1.0, 1.0)
    } else {
        0.0
    };
    let raw = (((clamped + 1.0) * 0.5) * dim as f64).floor() as isize;
    raw.clamp(0, dim as isize - 1) as usize
}

/// Reserves a unique node id directly in the id index. Existing valid ids are
/// kept verbatim; colliding ids get a stable numeric suffix.
fn reserve_node_id(base: String, id_index: &mut HashMap<String, u32>, idx: u32) -> String {
    if !id_index.contains_key(&base) {
        let node_id = base;
        id_index.insert(node_id.clone(), idx);
        return node_id;
    }
    let mut n = 2usize;
    loop {
        let candidate = format!("{base}#{n}");
        if !id_index.contains_key(&candidate) {
            id_index.insert(candidate.clone(), idx);
            return candidate;
        }
        n += 1;
    }
}

fn normalize_scene_viewport(viewport: Option<[f64; 4]>) -> Option<[f64; 4]> {
    let v = viewport?;
    if !v.iter().all(|x| x.is_finite()) {
        return None;
    }
    let min_x = v[0].min(v[2]).clamp(-1.0, 1.0);
    let max_x = v[0].max(v[2]).clamp(-1.0, 1.0);
    let min_y = v[1].min(v[3]).clamp(-1.0, 1.0);
    let max_y = v[1].max(v[3]).clamp(-1.0, 1.0);
    Some([min_x, min_y, max_x, max_y])
}

impl GraphSnapshot {
    fn estimated_bytes(&self) -> usize {
        let mut total = std::mem::size_of::<Self>();
        total = total.saturating_add(
            self.nodes
                .capacity()
                .saturating_mul(std::mem::size_of::<SnapshotNode>()),
        );
        for n in &self.nodes {
            total = total
                .saturating_add(n.id.capacity())
                .saturating_add(n.label.capacity())
                .saturating_add(n.node_type.capacity())
                .saturating_add(n.layer.as_ref().map_or(0, String::capacity))
                .saturating_add(n.kind.as_ref().map_or(0, String::capacity))
                .saturating_add(n.project_id.as_ref().map_or(0, String::capacity))
                .saturating_add(n.lod.capacity());
        }
        total = total.saturating_add(
            self.edges
                .capacity()
                .saturating_mul(std::mem::size_of::<SnapshotEdge>()),
        );
        for e in &self.edges {
            total = total
                .saturating_add(e.id.capacity())
                .saturating_add(e.relation.capacity());
        }
        total = total
            .saturating_add(
                self.id_index
                    .capacity()
                    .saturating_mul(std::mem::size_of::<(String, u32)>() + 16),
            )
            .saturating_add(
                self.adj_start
                    .capacity()
                    .saturating_mul(std::mem::size_of::<u32>()),
            )
            .saturating_add(
                self.adj_edges
                    .capacity()
                    .saturating_mul(std::mem::size_of::<u32>()),
            );
        total
    }

    fn to_knowledge_graph(&self) -> KnowledgeGraph {
        KnowledgeGraph {
            scope: self.scope.clone(),
            project_id: self.project_id.clone(),
            project_name: self.project_name.clone(),
            nodes: self
                .nodes
                .iter()
                .map(|n| GraphNode {
                    id: n.id.clone(),
                    label: n.label.clone(),
                    node_type: n.node_type.clone(),
                    layer: n.layer.clone(),
                    kind: n.kind.clone(),
                    project_id: n.project_id.clone(),
                    weight: n.weight,
                    inferred: n.inferred,
                    locked: n.locked,
                    x: n.x,
                    y: n.y,
                    degree: n.degree,
                    lod: n.lod.clone(),
                })
                .collect(),
            edges: self
                .edges
                .iter()
                .map(|e| GraphEdge {
                    id: e.id.clone(),
                    from: self.nodes[e.from as usize].id.clone(),
                    to: self.nodes[e.to as usize].id.clone(),
                    relation: e.relation.clone(),
                    confirmed: e.confirmed,
                    inferred: e.inferred,
                    weight: e.weight,
                })
                .collect(),
            total_nodes: self.total_nodes,
            total_edges: self.total_edges,
            truncated: self.truncated,
            layout: self.layout.clone(),
            layout_ms: 0,
            positions_persisted: self.positions_persisted,
        }
    }

    fn selected_index(&self, selected_id: Option<&str>) -> Option<u32> {
        let id = selected_id?.trim();
        if id.is_empty() {
            return None;
        }
        self.id_index.get(id).copied()
    }

    fn neighbor_indices(&self, idx: u32) -> Vec<u32> {
        let mut out = Vec::new();
        let Some(&start) = self.adj_start.get(idx as usize) else {
            return out;
        };
        let Some(&end) = self.adj_start.get(idx as usize + 1) else {
            return out;
        };
        for &edge_idx in &self.adj_edges[start as usize..end as usize] {
            let Some(edge) = self.edges.get(edge_idx as usize) else {
                continue;
            };
            let other = if edge.from == idx { edge.to } else { edge.from };
            if other != idx {
                out.push(other);
            }
        }
        out
    }

    fn node_passes_filter(&self, idx: u32, hidden: &[String], needle: &str) -> bool {
        let Some(node) = self.nodes.get(idx as usize) else {
            return false;
        };
        if hidden.iter().any(|kind| kind == &node.node_type) {
            return false;
        }
        if needle.is_empty() {
            return true;
        }
        node.label.to_lowercase().contains(needle)
            || node.node_type.to_lowercase().contains(needle)
            || node
                .kind
                .as_deref()
                .map(|v| v.to_lowercase().contains(needle))
                .unwrap_or(false)
            || node
                .layer
                .as_deref()
                .map(|v| v.to_lowercase().contains(needle))
                .unwrap_or(false)
    }

    fn filtered_candidates(
        &self,
        hidden: &[String],
        needle: &str,
        selected_id: Option<&str>,
        focus_selected: bool,
        viewport: Option<[f64; 4]>,
    ) -> Vec<u32> {
        let selected_idx = self.selected_index(selected_id);
        if focus_selected {
            let Some(sel) = selected_idx else {
                return Vec::new();
            };
            if !self.node_passes_filter(sel, hidden, needle) {
                return Vec::new();
            }
            let mut out = Vec::new();
            let mut seen = vec![false; self.nodes.len()];
            out.push(sel);
            seen[sel as usize] = true;
            let mut neighbors = self.neighbor_indices(sel);
            neighbors.sort_unstable();
            for other in neighbors {
                if !seen[other as usize]
                    && (other as usize) < self.nodes.len()
                    && self.node_passes_filter(other, hidden, needle)
                {
                    seen[other as usize] = true;
                    out.push(other);
                }
            }
            return out;
        }
        let viewport = normalize_scene_viewport(viewport);
        let mut out = Vec::new();
        for idx in 0..self.nodes.len() {
            let idx_u32 = idx as u32;
            if !self.node_passes_filter(idx_u32, hidden, needle) {
                continue;
            }
            if let Some(v) = viewport {
                let node = &self.nodes[idx];
                let in_view = node.x >= v[0] && node.x <= v[2] && node.y >= v[1] && node.y <= v[3];
                if !in_view && selected_idx != Some(idx_u32) {
                    continue;
                }
            }
            out.push(idx_u32);
        }
        out
    }

    fn node_score(&self, idx: u32, selected_idx: Option<u32>, needle: &str) -> i64 {
        let Some(node) = self.nodes.get(idx as usize) else {
            return 0;
        };
        let mut score: i64 = 0;
        if selected_idx == Some(idx) {
            score = score.saturating_add(1_000_000_000);
        }
        if node.node_type == "project" {
            score = score.saturating_add(100_000);
        }
        if !needle.is_empty() {
            let label = node.label.to_lowercase();
            if label == needle {
                score = score.saturating_add(500_000);
            } else if label.starts_with(needle) {
                score = score.saturating_add(200_000);
            }
        }
        score = score.saturating_add((node.degree.min(10_000) as i64).saturating_mul(100));
        if node.lod == "high" {
            score = score.saturating_add(1_000);
        }
        if node.weight.is_finite() {
            score = score.saturating_add((node.weight.clamp(0.0, 2.0) * 50.0) as i64);
        }
        if node.memory {
            score = score.saturating_add(20);
        }
        score
    }

    fn edge_score(&self, edge_idx: usize, selected_idx: Option<u32>) -> i64 {
        let Some(edge) = self.edges.get(edge_idx) else {
            return 0;
        };
        let mut score: i64 = 0;
        if selected_idx == Some(edge.from) || selected_idx == Some(edge.to) {
            score = score.saturating_add(1_000_000_000);
        }
        if edge.relation == "belongs_to" {
            score = score.saturating_add(100_000);
        }
        if edge.confirmed {
            score = score.saturating_add(10_000);
        }
        if edge.relation != "mentions" {
            score = score.saturating_add(5_000);
        }
        if edge.weight.is_finite() {
            score = score.saturating_add((edge.weight.clamp(0.0, 2.0) * 100.0) as i64);
        }
        score
    }

    fn scene_query_node(&self, idx: u32) -> GraphSceneNode {
        let node = &self.nodes[idx as usize];
        GraphSceneNode {
            id: node.id.clone(),
            label: node.label.clone(),
            node_type: node.node_type.clone(),
            layer: node.layer.clone(),
            kind: node.kind.clone(),
            weight: node.weight,
            inferred: node.inferred,
            locked: node.locked,
            x: node.x,
            y: node.y,
            degree: node.degree,
            lod: node.lod.clone(),
            memory: node.memory,
            openable: node.openable,
        }
    }

    fn scene(&self, q: &GraphSceneQuery, op: Option<&OperationGuard>) -> Result<GraphScene> {
        let needle = q.query.trim().to_lowercase();
        let selected_idx = self.selected_index(q.selected_id.as_deref());
        let focus = q.focus_selected && selected_idx.is_some();
        let candidates = self.filtered_candidates(
            &q.hidden_types,
            &needle,
            q.selected_id.as_deref(),
            q.focus_selected,
            q.viewport,
        );
        let visible_nodes = candidates.len();
        let max_nodes = q
            .max_nodes
            .filter(|v| *v > 0)
            .unwrap_or(GRAPH_SCENE_DEFAULT_NODES)
            .min(GRAPH_SCENE_MAX_NODES);
        let max_edges = q
            .max_edges
            .filter(|v| *v > 0)
            .unwrap_or(GRAPH_SCENE_DEFAULT_EDGES)
            .min(GRAPH_SCENE_MAX_EDGES);
        let detail = if focus {
            "focus"
        } else if !needle.is_empty() {
            "search"
        } else if q.viewport.is_some() {
            "viewport"
        } else {
            "overview"
        };
        let n = self.nodes.len();
        let mut chosen: Vec<u32> = Vec::with_capacity(visible_nodes.min(max_nodes));
        if candidates.len() <= max_nodes {
            chosen = candidates;
        } else {
            let candidate_mask = {
                let mut mask = vec![false; n];
                for &idx in &candidates {
                    mask[idx as usize] = true;
                }
                mask
            };
            let mut chosen_mask = vec![false; n];
            if focus || !needle.is_empty() {
                let mut sorted = candidates;
                sorted.sort_by(|&a, &b| {
                    let sa = self.node_score(a, selected_idx, &needle);
                    let sb = self.node_score(b, selected_idx, &needle);
                    sb.cmp(&sa)
                        .then_with(|| self.nodes[a as usize].id.cmp(&self.nodes[b as usize].id))
                });
                for idx in sorted.into_iter().take(max_nodes) {
                    if !chosen_mask[idx as usize] {
                        chosen_mask[idx as usize] = true;
                        chosen.push(idx);
                    }
                }
            } else {
                // Keep the selected node (and a small local neighborhood) even
                // when a large overview is spatially sampled.
                if let Some(sel) = selected_idx {
                    if candidate_mask[sel as usize] {
                        chosen_mask[sel as usize] = true;
                        chosen.push(sel);
                    }
                }
                if let Some(sel) = selected_idx {
                    let reserve =
                        GRAPH_SELECTED_NEIGHBOR_RESERVE.min(max_nodes.saturating_sub(chosen.len()));
                    if reserve > 0 {
                        let mut neighbors: Vec<u32> = self
                            .neighbor_indices(sel)
                            .into_iter()
                            .filter(|&idx| {
                                candidate_mask[idx as usize] && !chosen_mask[idx as usize]
                            })
                            .collect();
                        neighbors.sort_unstable();
                        neighbors.dedup();
                        neighbors.sort_by(|&a, &b| {
                            let sa = self.node_score(a, selected_idx, &needle);
                            let sb = self.node_score(b, selected_idx, &needle);
                            sb.cmp(&sa).then_with(|| {
                                self.nodes[a as usize].id.cmp(&self.nodes[b as usize].id)
                            })
                        });
                        for idx in neighbors.into_iter().take(reserve) {
                            chosen_mask[idx as usize] = true;
                            chosen.push(idx);
                        }
                    }
                }
                if chosen.len() < max_nodes {
                    let dim = GRAPH_GRID_DIM;
                    let mut buckets: Vec<Vec<u32>> = vec![Vec::new(); dim * dim];
                    for &idx in &candidates {
                        if chosen_mask[idx as usize] {
                            continue;
                        }
                        let node = &self.nodes[idx as usize];
                        let cell =
                            graph_grid_coord(node.x, dim) * dim + graph_grid_coord(node.y, dim);
                        buckets[cell].push(idx);
                    }
                    for bucket in buckets.iter_mut() {
                        bucket.sort_by(|&a, &b| {
                            let sa = self.node_score(a, selected_idx, &needle);
                            let sb = self.node_score(b, selected_idx, &needle);
                            sb.cmp(&sa).then_with(|| {
                                self.nodes[a as usize].id.cmp(&self.nodes[b as usize].id)
                            })
                        });
                    }
                    let mut order: Vec<usize> = buckets
                        .iter()
                        .enumerate()
                        .filter(|(_, bucket)| !bucket.is_empty())
                        .map(|(cell, _)| cell)
                        .collect();
                    order.sort_by(|&a, &b| {
                        hash_unit(a as u64, 17)
                            .partial_cmp(&hash_unit(b as u64, 17))
                            .unwrap_or(std::cmp::Ordering::Equal)
                            .then_with(|| a.cmp(&b))
                    });
                    let mut round = 0usize;
                    while chosen.len() < max_nodes {
                        if round.is_multiple_of(8) {
                            if let Some(op) = op {
                                op.check_cancel()?;
                            }
                        }
                        let mut progressed = false;
                        for &cell in &order {
                            let Some(&idx) = buckets[cell].get(round) else {
                                continue;
                            };
                            if chosen_mask[idx as usize] {
                                continue;
                            }
                            progressed = true;
                            chosen_mask[idx as usize] = true;
                            chosen.push(idx);
                            if chosen.len() >= max_nodes {
                                break;
                            }
                        }
                        if !progressed {
                            break;
                        }
                        round += 1;
                    }
                }
            }
        }

        // Map rendered snapshot node indices to local scene positions.
        let mut local_of = vec![u32::MAX; n];
        for (local, &idx) in chosen.iter().enumerate() {
            local_of[idx as usize] = local as u32;
        }
        let mut edge_candidates: Vec<(usize, i64)> = Vec::new();
        let mut visible_edges = 0usize;
        for (ei, edge) in self.edges.iter().enumerate() {
            if local_of[edge.from as usize] == u32::MAX || local_of[edge.to as usize] == u32::MAX {
                continue;
            }
            if focus {
                let Some(sel) = selected_idx else {
                    break;
                };
                if edge.from != sel && edge.to != sel {
                    continue;
                }
            }
            if ei % 4096 == 0 {
                if let Some(op) = op {
                    op.check_cancel()?;
                }
            }
            visible_edges += 1;
            edge_candidates.push((ei, self.edge_score(ei, selected_idx)));
        }
        let mut edge_indices: Vec<usize> = if edge_candidates.len() <= max_edges {
            edge_candidates.into_iter().map(|(idx, _)| idx).collect()
        } else {
            edge_candidates.sort_by(|a, b| {
                b.1.cmp(&a.1)
                    .then_with(|| self.edges[a.0].id.cmp(&self.edges[b.0].id))
            });
            edge_candidates.truncate(max_edges);
            let mut indices: Vec<usize> = edge_candidates.into_iter().map(|(idx, _)| idx).collect();
            indices.sort_unstable();
            indices
        };

        let scene_nodes: Vec<GraphSceneNode> = chosen
            .iter()
            .map(|&idx| self.scene_query_node(idx))
            .collect();
        let scene_edges: Vec<GraphSceneEdge> = edge_indices
            .drain(..)
            .map(|ei| {
                let edge = &self.edges[ei];
                let from_snap = chosen[local_of[edge.from as usize] as usize] as usize;
                let to_snap = chosen[local_of[edge.to as usize] as usize] as usize;
                GraphSceneEdge {
                    from: self.nodes[from_snap].id.clone(),
                    to: self.nodes[to_snap].id.clone(),
                    relation: edge.relation.clone(),
                    inferred: edge.inferred,
                    belongs_to: edge.relation == "belongs_to",
                }
            })
            .collect();
        let mut bounds = [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        for node in &scene_nodes {
            bounds[0] = bounds[0].min(node.x);
            bounds[1] = bounds[1].min(node.y);
            bounds[2] = bounds[2].max(node.x);
            bounds[3] = bounds[3].max(node.y);
        }
        if !bounds.iter().all(|v| v.is_finite()) {
            bounds = [-1.0, -1.0, 1.0, 1.0];
        }
        let rendered_nodes = scene_nodes.len();
        let sampled = rendered_nodes < visible_nodes || scene_edges.len() < visible_edges;
        Ok(GraphScene {
            scope: self.scope.clone(),
            project_id: self.project_id.clone(),
            project_name: self.project_name.clone(),
            layout: self.layout.clone(),
            total_nodes: self.total_nodes,
            total_edges: self.total_edges,
            visible_nodes,
            visible_edges,
            rendered_nodes,
            sampled,
            detail: detail.to_string(),
            nodes: scene_nodes,
            edges: scene_edges,
            bounds,
            revision: 0,
            cache_hit: false,
            layout_ms: 0,
            positions_persisted: self.positions_persisted,
            truncated: self.truncated,
        })
    }

    fn node_page(
        &self,
        q: &GraphNodePageQuery,
        op: Option<&OperationGuard>,
    ) -> Result<GraphNodePage> {
        let needle = q.query.trim().to_lowercase();
        if let Some(op) = op {
            op.check_cancel()?;
        }
        let mut memory: Vec<u32> = self
            .filtered_candidates(
                &q.hidden_types,
                &needle,
                q.selected_id.as_deref(),
                q.focus_selected,
                None,
            )
            .into_iter()
            .filter(|&idx| self.nodes[idx as usize].memory)
            .collect();
        memory.sort_unstable();
        let total = memory.len();
        let limit = q
            .limit
            .filter(|v| *v > 0)
            .unwrap_or(GRAPH_NODE_PAGE_DEFAULT)
            .min(GRAPH_NODE_PAGE_MAX);
        let offset = q.offset.min(total);
        let end = offset.saturating_add(limit).min(total);
        let nodes: Vec<GraphSceneNode> = memory[offset..end]
            .iter()
            .map(|&idx| self.scene_query_node(idx))
            .collect();
        if let Some(op) = op {
            op.check_cancel()?;
        }
        Ok(GraphNodePage {
            nodes,
            total,
            offset,
            limit,
            has_more: end < total,
        })
    }
}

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
        let limit = max_memories.filter(|n| *n > 0);
        let (snapshot, _cache_hit, _build_ms, _revision) = self.graph_snapshot_for(
            project_id,
            project,
            include_sensitive,
            include_locked,
            limit,
            false,
            op,
        )?;
        let mut graph = snapshot.to_knowledge_graph();
        graph.layout_ms = started.elapsed().as_millis() as u64;
        Ok(graph)
    }

    /// Loads or builds the compact Rust-owned graph snapshot. Only one snapshot
    /// is retained per vault, so switching scopes drops the previous graph.
    /// Oversized snapshots stay request-local instead of being cached.
    #[allow(clippy::too_many_arguments)]
    fn graph_snapshot_for(
        &self,
        project_id: Option<&str>,
        project: Option<&str>,
        include_sensitive: bool,
        include_locked: bool,
        limit: Option<usize>,
        force_refresh: bool,
        op: Option<&OperationGuard>,
    ) -> Result<(Arc<GraphSnapshot>, bool, u64, u64)> {
        let started = Instant::now();
        let conn = self
            .conn
            .lock()
            .map_err(|_| SvError::storage("database lock poisoned"))?;
        let (scope_key, scoped_project) =
            self.resolve_graph_target_conn(&conn, project_id, project)?;
        let layout = self.graph_layout_for_scope_conn(&conn, &scope_key)?;
        let revision_before = graph_revision_conn(&conn)?;
        let cache_key = GraphCacheKey {
            scope_key: scope_key.clone(),
            layout: layout.clone(),
            revision: revision_before,
            include_sensitive,
            include_locked,
            limit,
        };
        if !force_refresh {
            let cache = self.graph_cache.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(entry) = cache.as_ref() {
                if entry.key == cache_key {
                    if let Some(op) = op {
                        op.set_stage("ready", "Using cached graph");
                        op.check_cancel()?;
                        op.set_progress(1, 1);
                    }
                    return Ok((Arc::clone(&entry.snapshot), true, 0, entry.key.revision));
                }
            }
        }
        let snapshot = self.build_graph_snapshot_conn(
            &conn,
            &scope_key,
            scoped_project.as_ref(),
            include_sensitive,
            include_locked,
            limit,
            &layout,
            op,
        )?;
        // Persisting a newly computed layout updates this connection's
        // total_changes counter, so fingerprint the cache key after the write.
        let revision_after = graph_revision_conn(&conn)?;
        let arc = Arc::new(snapshot);
        {
            let mut cache = self.graph_cache.lock().unwrap_or_else(|e| e.into_inner());
            if arc.estimated_bytes() <= GRAPH_CACHE_BUDGET_BYTES {
                *cache = Some(GraphCacheEntry {
                    key: GraphCacheKey {
                        scope_key,
                        layout,
                        revision: revision_after,
                        include_sensitive,
                        include_locked,
                        limit,
                    },
                    snapshot: Arc::clone(&arc),
                });
            } else {
                *cache = None;
            }
        }
        Ok((
            arc,
            false,
            started.elapsed().as_millis() as u64,
            revision_after,
        ))
    }

    fn resolve_graph_target_conn(
        &self,
        conn: &rusqlite::Connection,
        project_id: Option<&str>,
        project: Option<&str>,
    ) -> Result<(String, Option<(String, String)>)> {
        let mut pid = project_id
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.trim().to_string());
        if pid.is_none() {
            if let Some(name) = project.filter(|s| !s.trim().is_empty()) {
                pid = Some(
                    self.find_project_id_by_name_conn(conn, name)?
                        .ok_or_else(|| SvError::not_found("project"))?,
                );
            }
        }
        // A scoped graph must prove its project exists even when empty, so an
        // invalid/deleted project can never be mistaken for the global graph.
        let scoped = if let Some(p) = pid.as_deref() {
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
        let scope_key = scoped
            .as_ref()
            .map(|(id, _)| id.clone())
            .unwrap_or_else(|| GRAPH_GLOBAL_KEY.to_string());
        Ok((scope_key, scoped))
    }

    fn graph_layout_for_scope_conn(
        &self,
        conn: &rusqlite::Connection,
        scope_key: &str,
    ) -> Result<String> {
        let stored: Option<String> = conn
            .query_row(
                "SELECT prefs_enc FROM graph_preferences WHERE project_id=?1",
                [scope_key],
                |r| r.get(0),
            )
            .optional()?;
        Ok(stored
            .and_then(|enc| self.dec(&enc).ok())
            .and_then(|raw| serde_json::from_str::<GraphPreferences>(&raw).ok())
            .map(|p| p.layout)
            .filter(|l| GRAPH_LAYOUTS.contains(&l.as_str()))
            .unwrap_or_else(|| "force".into()))
    }

    #[allow(clippy::too_many_arguments)]
    fn build_graph_snapshot_conn(
        &self,
        conn: &rusqlite::Connection,
        scope_key: &str,
        scoped_project: Option<&(String, String)>,
        include_sensitive: bool,
        include_locked: bool,
        limit: Option<usize>,
        layout: &str,
        op: Option<&OperationGuard>,
    ) -> Result<GraphSnapshot> {
        if let Some(op) = op {
            op.set_stage("loading", "Loading encrypted graph records");
            op.check_cancel()?;
        }
        // No arbitrary node cap: by default the whole eligible scope is built.
        // A caller-supplied max is still honored for small previews. The
        // interactive Android path uses the bounded scene/node-page endpoints
        // instead of this full legacy response.
        let mut where_sql = String::from(" WHERE m.deleted_at IS NULL");
        let mut vals: Vec<rusqlite::types::Value> = Vec::new();
        if !include_sensitive {
            where_sql.push_str(" AND m.sensitivity='normal'");
        }
        if !include_locked {
            where_sql.push_str(" AND m.locked=0");
        }
        if let Some((p, _)) = scoped_project {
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
        let mut nodes: Vec<SnapshotNode> = Vec::with_capacity(total_eligible.min(4096));
        let mut project_ids: HashSet<String> = HashSet::new();
        if let Some((p, _)) = scoped_project {
            project_ids.insert(p.clone());
        }
        let mut id_to_idx: HashMap<String, u32> = HashMap::new();
        let mut raw_count = 0usize;
        {
            let mut stmt = conn.prepare(&sql)?;
            let rows =
                stmt.query_map(rusqlite::params_from_iter(vals.iter()), RawMemory::from_row)?;
            for r in rows {
                if raw_count.is_multiple_of(256) {
                    if let Some(op) = op {
                        op.check_cancel()?;
                        op.set_progress(raw_count as u64, total_eligible as u64);
                    }
                }
                let raw = r?;
                raw_count += 1;
                if let Some(pid) = &raw.project_id {
                    project_ids.insert(pid.clone());
                }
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
                let layer = Some(raw.layer.clone());
                let kind = Some(raw.kind.clone());
                let is_memory =
                    (node_type == "memory" || node_type == "decision" || node_type == "document")
                        && !raw.id.starts_with("entity:")
                        && layer.is_some();
                let openable = is_memory && !layer.as_deref().unwrap_or("").trim().is_empty();
                let idx = nodes.len() as u32;
                id_to_idx.insert(raw.id.clone(), idx);
                nodes.push(SnapshotNode {
                    id: raw.id.clone(),
                    label: title,
                    node_type: node_type.to_string(),
                    layer,
                    kind,
                    project_id: raw.project_id.clone(),
                    weight: 0.6 + raw.importance * 0.8,
                    inferred: false,
                    locked: raw.locked,
                    x: 0.0,
                    y: 0.0,
                    degree: 0,
                    lod: String::new(),
                    memory: is_memory,
                    openable,
                    raw_memory: true,
                });
            }
        }
        drop(vals);
        let memory_node_count = nodes.len();
        let truncated = limit.map(|l| total_eligible > l).unwrap_or(false);
        if let Some(op) = op {
            op.set_progress(raw_count as u64, total_eligible as u64);
            op.set_stage("building", "Building graph relationships");
            op.check_cancel()?;
        }

        // Fetch project metadata only for projects actually in scope.
        let mut project_meta: HashMap<String, String> = HashMap::new();
        if let Some((p, name)) = scoped_project {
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
        let mut project_node_ids: HashMap<String, String> =
            HashMap::with_capacity(project_ids.len());
        let mut project_node_idx: HashMap<String, u32> = HashMap::with_capacity(project_ids.len());
        for pid in &sorted_projects {
            let base = if id_to_idx.contains_key(*pid) {
                format!("project:{pid}")
            } else {
                (*pid).clone()
            };
            let idx = nodes.len() as u32;
            let node_id = reserve_node_id(base, &mut id_to_idx, idx);
            let label = project_meta
                .get(*pid)
                .cloned()
                .unwrap_or_else(|| "Project".into());
            project_node_ids.insert((*pid).clone(), node_id.clone());
            project_node_idx.insert((*pid).clone(), idx);
            nodes.push(SnapshotNode {
                id: node_id,
                label,
                node_type: "project".into(),
                layer: None,
                kind: None,
                project_id: Some((*pid).clone()),
                weight: 1.4,
                inferred: false,
                locked: false,
                x: 0.0,
                y: 0.0,
                degree: 0,
                lod: String::new(),
                memory: false,
                openable: false,
                raw_memory: false,
            });
        }

        let mut edges: Vec<SnapshotEdge> = Vec::with_capacity(memory_node_count.saturating_mul(2));
        for (from_idx, node) in nodes.iter().enumerate().take(memory_node_count) {
            let pid = node.project_id.clone();
            let Some(pid) = pid else {
                continue;
            };
            let Some(&to_idx) = project_node_idx.get(&pid) else {
                continue;
            };
            let from_id = node.id.clone();
            edges.push(SnapshotEdge {
                id: format!("belongs:{from_id}:{pid}"),
                from: from_idx as u32,
                to: to_idx,
                relation: "belongs_to".into(),
                confirmed: true,
                inferred: false,
                weight: 1.0,
            });
        }

        // Entity mentions are loaded in chunked IN queries (respecting SQLite
        // variable limits for thousands of nodes) and decrypted once per entity.
        if raw_count > 0 {
            let mut ids: Vec<String> = nodes[..memory_node_count]
                .iter()
                .map(|n| n.id.clone())
                .collect();
            ids.sort();
            let mut entity_node_idx: HashMap<String, u32> = HashMap::new();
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
                    let Some(&mid_idx) = id_to_idx.get(&mid) else {
                        continue;
                    };
                    if mid_idx as usize >= memory_node_count {
                        continue;
                    }
                    let eidx = if let Some(&existing) = entity_node_idx.get(&name_hash) {
                        existing
                    } else {
                        let idx = nodes.len() as u32;
                        let node_id =
                            reserve_node_id(format!("entity:{name_hash}"), &mut id_to_idx, idx);
                        let label = self.dec(&name_enc)?;
                        nodes.push(SnapshotNode {
                            id: node_id,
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
                            memory: false,
                            openable: false,
                            raw_memory: false,
                        });
                        entity_node_idx.insert(name_hash, idx);
                        idx
                    };
                    let mid_id = nodes[mid_idx as usize].id.clone();
                    let eid = nodes[eidx as usize].id.clone();
                    edges.push(SnapshotEdge {
                        id: format!("mentions:{mid_id}:{eid}"),
                        from: mid_idx,
                        to: eidx,
                        relation: "mentions".into(),
                        confirmed: false,
                        inferred: true,
                        weight: 0.55,
                    });
                }
            }
        }

        // Explicit and inferred relationships whose endpoints are both visible
        // memory records. Load once and filter in Rust to avoid variable limits.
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
            let mut scanned = 0usize;
            for r in rrows {
                scanned += 1;
                if scanned.is_multiple_of(512) {
                    if let Some(op) = op {
                        op.check_cancel()?;
                    }
                }
                let (id, from_id, to_id, relation, confidence, confirmed, origin) = r?;
                if from_id == to_id {
                    continue;
                }
                let (Some(&from_idx), Some(&to_idx)) =
                    (id_to_idx.get(&from_id), id_to_idx.get(&to_id))
                else {
                    continue;
                };
                if from_idx as usize >= memory_node_count || to_idx as usize >= memory_node_count {
                    continue;
                }
                if !nodes[from_idx as usize].raw_memory || !nodes[to_idx as usize].raw_memory {
                    continue;
                }
                let inferred = !(confirmed != 0) || origin == "inference" || origin == "extraction";
                edges.push(SnapshotEdge {
                    id,
                    from: from_idx,
                    to: to_idx,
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
        let n = nodes.len();
        let positions: Vec<(f64, f64)> = if all_saved {
            nodes
                .iter()
                .map(|n| saved.get(&n.id).copied().unwrap_or((0.0, 0.0)))
                .collect()
        } else {
            // Compute on duplicate-edge-free pairs; layout is deterministic and
            // checks cancellation between force iterations.
            let mut seen_pairs: HashSet<(u32, u32)> =
                HashSet::with_capacity(edges.len().saturating_mul(2));
            let mut edge_pairs: Vec<(u32, u32)> = Vec::with_capacity(edges.len());
            for e in &edges {
                let a = e.from;
                let b = e.to;
                if a == b || a as usize >= n || b as usize >= n {
                    continue;
                }
                let pair = if a < b { (a, b) } else { (b, a) };
                if seen_pairs.insert(pair) {
                    edge_pairs.push(pair);
                }
            }
            drop(seen_pairs);
            let computed: Vec<(f64, f64)> =
                compute_graph_positions(&nodes, &edge_pairs, layout, &saved, op)?
                    .into_iter()
                    .enumerate()
                    .map(|(i, (x, y))| {
                        if x.is_finite() && y.is_finite() {
                            (x.clamp(-1.0, 1.0), y.clamp(-1.0, 1.0))
                        } else {
                            let (sx, sy) = spiral_position(i, n, stable_hash(&nodes[i].id));
                            (
                                if sx.is_finite() {
                                    sx.clamp(-1.0, 1.0)
                                } else {
                                    0.0
                                },
                                if sy.is_finite() {
                                    sy.clamp(-1.0, 1.0)
                                } else {
                                    0.0
                                },
                            )
                        }
                    })
                    .collect();
            if let Some(op) = op {
                op.check_cancel()?;
            }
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
                    if idx % 2048 == 0 {
                        if let Some(op) = op {
                            op.check_cancel()?;
                        }
                    }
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

        let mut degrees = vec![0usize; n];
        for edge in &edges {
            if (edge.from as usize) < n && (edge.to as usize) < n {
                degrees[edge.from as usize] += 1;
                degrees[edge.to as usize] += 1;
            }
        }
        for (idx, node) in nodes.iter_mut().enumerate() {
            node.x = positions[idx].0;
            node.y = positions[idx].1;
            node.degree = degrees[idx];
            node.lod = if node.node_type == "project" || node.degree >= 8 {
                "high".into()
            } else if node.degree >= 2 {
                "medium".into()
            } else {
                "low".into()
            };
        }
        let total_nodes = if truncated {
            total_eligible + nodes.len().saturating_sub(raw_count)
        } else {
            nodes.len()
        };
        let total_edges = edges.len();
        let mut adj_start = vec![0u32; n + 1];
        for edge in &edges {
            let a = edge.from as usize;
            let b = edge.to as usize;
            if a < n && b < n {
                adj_start[a + 1] += 1;
                adj_start[b + 1] += 1;
            }
        }
        for i in 0..n {
            adj_start[i + 1] += adj_start[i];
        }
        let mut cursor = adj_start.clone();
        let mut adj_edges = vec![0u32; adj_start[n] as usize];
        for (edge_idx, edge) in edges.iter().enumerate() {
            let a = edge.from as usize;
            let b = edge.to as usize;
            if a >= n || b >= n {
                continue;
            }
            let ei = edge_idx as u32;
            adj_edges[cursor[a] as usize] = ei;
            cursor[a] += 1;
            adj_edges[cursor[b] as usize] = ei;
            cursor[b] += 1;
        }
        let scope = if scoped_project.is_some() {
            "project".to_string()
        } else {
            "global".to_string()
        };
        let project_id_out = scoped_project.map(|(id, _)| id.clone());
        let project_name_out = scoped_project.map(|(_, name)| name.clone());
        let snapshot = GraphSnapshot {
            scope,
            project_id: project_id_out,
            project_name: project_name_out,
            layout: layout.to_string(),
            nodes,
            edges,
            id_index: id_to_idx,
            adj_start,
            adj_edges,
            total_nodes,
            total_edges,
            truncated,
            positions_persisted,
        };
        if let Some(op) = op {
            op.set_progress(1, 1);
        }
        Ok(snapshot)
    }

    /// Bounded, viewport/filter/LOD scene packet for the Android canvas. The
    /// full graph never crosses JNI for interactive rendering.
    pub fn get_graph_scene(
        &self,
        q: &GraphSceneQuery,
        op: Option<&OperationGuard>,
    ) -> Result<GraphScene> {
        validate_hidden_types(&q.hidden_types)?;
        let started = Instant::now();
        let (snapshot, cache_hit, _build_ms, revision) = self.graph_snapshot_for(
            q.project_id.as_deref(),
            q.project.as_deref(),
            q.include_sensitive,
            q.include_locked,
            None, // interactive scenes always derive from the complete eligible snapshot
            q.force_refresh,
            op,
        )?;
        let mut scene = snapshot.scene(q, op)?;
        scene.revision = revision;
        scene.cache_hit = cache_hit;
        scene.layout_ms = started.elapsed().as_millis() as u64;
        Ok(scene)
    }

    /// Paged accessible list of memory nodes matching the active graph filters.
    pub fn get_graph_node_page(
        &self,
        q: &GraphNodePageQuery,
        op: Option<&OperationGuard>,
    ) -> Result<GraphNodePage> {
        validate_hidden_types(&q.hidden_types)?;
        let (snapshot, _cache_hit, _build_ms, _revision) = self.graph_snapshot_for(
            q.project_id.as_deref(),
            q.project.as_deref(),
            q.include_sensitive,
            q.include_locked,
            None,
            false,
            op,
        )?;
        snapshot.node_page(q, op)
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
    nodes: &[SnapshotNode],
    edges: &[(u32, u32)],
    saved: &HashMap<String, (f64, f64)>,
    op: Option<&OperationGuard>,
) -> Result<Vec<(f64, f64)>> {
    let n = nodes.len();
    if n == 0 {
        return Ok(Vec::new());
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
        return Ok(xs.into_iter().zip(ys).collect());
    }
    // Edges are already resolved to unique duplicate-free index pairs by the
    // snapshot builder, so force layout only borrows them here.
    let edge_pairs: Vec<(usize, usize)> = edges
        .iter()
        .map(|&(a, b)| (a as usize, b as usize))
        .collect();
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

    for iteration in 0..iterations {
        if iteration % 4 == 0 {
            if let Some(op) = op {
                op.check_cancel()?;
            }
        }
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
    Ok(out)
}

fn layout_radial(nodes: &[SnapshotNode]) -> Vec<(f64, f64)> {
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

fn layout_hierarchical(nodes: &[SnapshotNode]) -> Vec<(f64, f64)> {
    let n = nodes.len();
    if n == 0 {
        return Vec::new();
    }
    let level_of = |node: &SnapshotNode| -> usize {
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

fn layout_cluster(nodes: &[SnapshotNode]) -> Vec<(f64, f64)> {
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
    nodes: &[SnapshotNode],
    edges: &[(u32, u32)],
    layout: &str,
    saved: &HashMap<String, (f64, f64)>,
    op: Option<&OperationGuard>,
) -> Result<Vec<(f64, f64)>> {
    if let Some(op) = op {
        op.check_cancel()?;
    }
    let mut out = match layout {
        "hierarchical" => layout_hierarchical(nodes),
        "radial" => layout_radial(nodes),
        "cluster" => layout_cluster(nodes),
        _ => layout_force(nodes, edges, saved, op)?,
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
    if let Some(op) = op {
        op.check_cancel()?;
    }
    Ok(out)
}
