//! Public data models serialized to JSON for the Android app, CLI, and MCP.

use serde::{Deserialize, Serialize};

pub const MEMORY_KINDS: &[&str] = &[
    "note",
    "text",
    "url",
    "document",
    "pdf",
    "image",
    "screenshot",
    "audio",
    "voice",
    "conversation",
    "project",
    "decision",
    "concept",
    "person",
    "entity",
    "topic",
    "other",
];

pub const MEMORY_LAYERS: &[&str] = &[
    "raw",
    "processed",
    "long_term",
    "project_context",
    "decision",
    "historical_decision",
];

pub const SENSITIVITIES: &[&str] = &["normal", "sensitive", "restricted"];

pub const SCOPES: &[&str] = &[
    "memory:read",
    "memory:write",
    "memory:delete",
    "memory:read:sensitive",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub description: String,
    pub color: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub archived: bool,
    #[serde(default)]
    pub memory_count: i64,
    #[serde(default)]
    pub decision_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Attachment {
    pub id: String,
    pub memory_id: String,
    pub filename: String,
    pub mime: String,
    pub size: i64,
    pub sha256: String,
    pub created_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemorySummary {
    pub id: String,
    pub kind: String,
    pub layer: String,
    pub title: String,
    pub summary: String,
    pub source_type: String,
    pub source_ref: String,
    /// Logical folder path from imported Markdown vaults. Stored encrypted.
    #[serde(default)]
    pub folder: String,
    pub project_id: Option<String>,
    pub project_name: Option<String>,
    pub status: String,
    pub sensitivity: String,
    pub locked: bool,
    pub pinned: bool,
    pub importance: f64,
    pub confidence: f64,
    pub created_at: i64,
    pub updated_at: i64,
    pub revision: i64,
    pub tags: Vec<String>,
    #[serde(default)]
    pub attachment_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryDetail {
    #[serde(flatten)]
    pub summary: MemorySummary,
    pub content: String,
    pub entities: Vec<String>,
    pub attachments: Vec<Attachment>,
    pub relationships: Vec<Relationship>,
    pub versions: Vec<MemoryVersion>,
    #[serde(default)]
    pub duplicate_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryVersion {
    pub id: i64,
    pub memory_id: String,
    pub revision: i64,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    pub summary: String,
    pub changed_by: String,
    pub change_reason: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Relationship {
    pub id: String,
    pub from_id: String,
    pub to_id: String,
    pub relation: String,
    pub confidence: f64,
    pub confirmed: bool,
    pub origin: String,
    pub evidence: String,
    pub created_at: i64,
    #[serde(default)]
    pub from_label: String,
    #[serde(default)]
    pub to_label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TagCount {
    pub name: String,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaptureInput {
    pub title: String,
    pub content: String,
    #[serde(default = "default_kind")]
    pub kind: String,
    #[serde(default = "default_layer")]
    pub layer: String,
    #[serde(default)]
    pub source_type: String,
    #[serde(default)]
    pub source_ref: String,
    /// Optional logical folder path (e.g. "Projects/Alpha").
    #[serde(default)]
    pub folder: Option<String>,
    #[serde(default)]
    pub project: Option<String>,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub sensitivity: Option<String>,
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub importance: Option<f64>,
    #[serde(default)]
    pub confidence: Option<f64>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub run_processing: Option<bool>,
}

fn default_kind() -> String {
    "note".into()
}
fn default_layer() -> String {
    "raw".into()
}

impl Default for CaptureInput {
    fn default() -> Self {
        Self {
            title: String::new(),
            content: String::new(),
            kind: default_kind(),
            layer: default_layer(),
            source_type: String::new(),
            source_ref: String::new(),
            folder: None,
            project: None,
            project_id: None,
            tags: vec![],
            sensitivity: None,
            locked: false,
            pinned: false,
            importance: None,
            confidence: None,
            status: None,
            run_processing: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct MemoryPatch {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub layer: Option<String>,
    #[serde(default)]
    pub source_type: Option<String>,
    #[serde(default)]
    pub source_ref: Option<String>,
    #[serde(default)]
    pub folder: Option<String>,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub clear_project: bool,
    #[serde(default)]
    pub tags: Option<Vec<String>>,
    #[serde(default)]
    pub sensitivity: Option<String>,
    #[serde(default)]
    pub locked: Option<bool>,
    #[serde(default)]
    pub pinned: Option<bool>,
    #[serde(default)]
    pub importance: Option<f64>,
    #[serde(default)]
    pub confidence: Option<f64>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub change_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ListFilter {
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub layer: Option<String>,
    #[serde(default)]
    pub folder: Option<String>,
    #[serde(default)]
    pub tag: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub locked: Option<bool>,
    #[serde(default)]
    pub sensitivity: Option<String>,
    #[serde(default)]
    pub query: Option<String>,
    #[serde(default)]
    pub include_deleted: bool,
    #[serde(default)]
    pub limit: Option<i64>,
    #[serde(default)]
    pub offset: Option<i64>,
    #[serde(default)]
    pub sort: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchQuery {
    pub query: String,
    #[serde(default = "default_search_mode")]
    pub mode: String,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub project: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub layer: Option<String>,
    #[serde(default)]
    pub tag: Option<String>,
    #[serde(default)]
    pub limit: Option<i64>,
    #[serde(default)]
    pub offset: Option<i64>,
    #[serde(default)]
    pub include_sensitive: bool,
    #[serde(default)]
    pub include_locked: bool,
}

fn default_search_mode() -> String {
    "hybrid".into()
}

impl Default for SearchQuery {
    fn default() -> Self {
        Self {
            query: String::new(),
            mode: default_search_mode(),
            project_id: None,
            project: None,
            kind: None,
            layer: None,
            tag: None,
            limit: None,
            offset: None,
            include_sensitive: false,
            include_locked: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceAttribution {
    pub memory_id: String,
    pub source_type: String,
    pub source_ref: String,
    /// Logical folder path from imported Markdown vaults. Stored encrypted.
    #[serde(default)]
    pub folder: String,
    pub project_id: Option<String>,
    pub project_name: Option<String>,
    pub title: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchHit {
    pub memory: MemorySummary,
    pub score: f64,
    pub lexical_score: f64,
    pub vector_score: f64,
    pub snippet: String,
    pub source: SourceAttribution,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResponse {
    pub query: String,
    pub mode: String,
    pub hits: Vec<SearchHit>,
    pub total_candidates: usize,
    pub took_ms: u64,
}

/// Real folder counts for the Knowledge Vault screen. Folders are encrypted
/// per record, so counts come from decrypting only the folder column in Rust
/// instead of loading full memory rows into Kotlin.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FolderSummary {
    pub name: String,
    pub count: i64,
    pub last_updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FolderOverview {
    pub total_memories: i64,
    pub folders: Vec<FolderSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CountItem {
    pub name: String,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DashboardStats {
    pub total_memories: i64,
    pub total_projects: i64,
    pub raw_count: i64,
    pub processed_count: i64,
    pub long_term_count: i64,
    pub decision_count: i64,
    pub locked_count: i64,
    pub needs_review_count: i64,
    pub attachment_count: i64,
    pub total_tags: i64,
    pub recent_memories: Vec<MemorySummary>,
    pub active_projects: Vec<Project>,
    pub storage: StorageStats,
    pub active_clients: i64,
    pub revoked_clients: i64,
    pub db_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorageStats {
    pub db_bytes: i64,
    pub attachments_bytes: i64,
    pub total_bytes: i64,
    pub attachment_count: i64,
    pub memory_count: i64,
    #[serde(default)]
    pub project_count: i64,
    #[serde(default)]
    pub deleted_memory_count: i64,
    pub by_kind: Vec<CountItem>,
    pub by_layer: Vec<CountItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredAttachmentInfo {
    pub id: String,
    pub memory_id: String,
    pub filename: String,
    pub mime: String,
    pub size: i64,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeletedMemoryInfo {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub layer: String,
    pub deleted_at: i64,
    pub attachment_count: i64,
    pub attachment_bytes: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PurgeSummary {
    pub deleted_memories: usize,
    pub deleted_attachments: usize,
    pub freed_bytes: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AttachmentDeleteSummary {
    pub deleted: bool,
    pub id: String,
    pub freed_bytes: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectDeleteSummary {
    pub deleted: bool,
    pub id: String,
    pub memories_unassigned: usize,
    pub attachments_preserved: usize,
    pub relationships_removed: usize,
    pub preferences_removed: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphNode {
    pub id: String,
    pub label: String,
    #[serde(rename = "type")]
    pub node_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layer: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    pub weight: f64,
    pub inferred: bool,
    pub locked: bool,
    /// Rust-computed layout coordinate in normalized graph space [-1, 1].
    #[serde(default)]
    pub x: f64,
    #[serde(default)]
    pub y: f64,
    /// Number of visible edges incident to this node.
    #[serde(default)]
    pub degree: usize,
    /// Level-of-detail hint: high | medium | low.
    #[serde(default)]
    pub lod: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphEdge {
    pub id: String,
    pub from: String,
    pub to: String,
    pub relation: String,
    pub confirmed: bool,
    pub inferred: bool,
    pub weight: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KnowledgeGraph {
    /// `project` when scoped to one project, `global` for the all-project view.
    pub scope: String,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub project_name: Option<String>,
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
    pub total_nodes: usize,
    pub total_edges: usize,
    pub truncated: bool,
    /// Layout mode used by the Rust layout engine (force, hierarchical, radial, cluster).
    #[serde(default)]
    pub layout: String,
    /// Time spent querying + laying out the graph in Rust.
    #[serde(default)]
    pub layout_ms: u64,
    /// True when coordinates are persisted per scope/layout for stable navigation.
    #[serde(default)]
    pub positions_persisted: bool,
}

/// Bounded render packet for the Android graph canvas. The legacy full
/// [`KnowledgeGraph`] response remains available for CLI/MCP/export callers.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphSceneNode {
    pub id: String,
    pub label: String,
    #[serde(rename = "type")]
    pub node_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layer: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    pub weight: f64,
    pub inferred: bool,
    pub locked: bool,
    pub x: f64,
    pub y: f64,
    pub degree: usize,
    pub lod: String,
    pub memory: bool,
    pub openable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphSceneEdge {
    pub from: String,
    pub to: String,
    pub relation: String,
    pub inferred: bool,
    pub belongs_to: bool,
}

/// Query for a bounded graph scene render packet. Coordinates are normalized
/// graph space (`[-1, 1]`); `viewport` is `[min_x, min_y, max_x, max_y]`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GraphSceneQuery {
    pub project_id: Option<String>,
    pub project: Option<String>,
    pub include_sensitive: bool,
    pub include_locked: bool,
    pub hidden_types: Vec<String>,
    pub query: String,
    pub selected_id: Option<String>,
    pub focus_selected: bool,
    pub viewport: Option<[f64; 4]>,
    pub max_nodes: Option<usize>,
    pub max_edges: Option<usize>,
    pub force_refresh: bool,
}

/// Query for the lazily paged accessible node list under the graph.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GraphNodePageQuery {
    pub project_id: Option<String>,
    pub project: Option<String>,
    pub include_sensitive: bool,
    pub include_locked: bool,
    pub hidden_types: Vec<String>,
    pub query: String,
    pub selected_id: Option<String>,
    pub focus_selected: bool,
    pub offset: usize,
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphScene {
    pub scope: String,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub project_name: Option<String>,
    pub layout: String,
    pub total_nodes: usize,
    pub total_edges: usize,
    /// Nodes matching the requested filters before LOD/sampling.
    pub visible_nodes: usize,
    /// Edges between matching nodes before the render edge budget.
    pub visible_edges: usize,
    pub rendered_nodes: usize,
    pub sampled: bool,
    /// Effective scene mode: overview | viewport | search | focus.
    pub detail: String,
    pub nodes: Vec<GraphSceneNode>,
    pub edges: Vec<GraphSceneEdge>,
    /// Bounds of rendered nodes as `[min_x, min_y, max_x, max_y]`.
    pub bounds: [f64; 4],
    pub revision: u64,
    pub cache_hit: bool,
    pub layout_ms: u64,
    pub positions_persisted: bool,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphNodePage {
    pub nodes: Vec<GraphSceneNode>,
    pub total: usize,
    pub offset: usize,
    pub limit: usize,
    pub has_more: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpClientInfo {
    pub id: String,
    pub name: String,
    pub token_prefix: String,
    pub scopes: Vec<String>,
    pub created_at: i64,
    pub last_used_at: Option<i64>,
    pub revoked_at: Option<i64>,
    pub expires_at: Option<i64>,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreatedClient {
    pub client: McpClientInfo,
    /// Returned exactly once at creation; only a hash is stored.
    pub token: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEntry {
    pub id: i64,
    pub actor: String,
    pub action: String,
    pub resource_type: String,
    pub resource_id: String,
    pub detail: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpServerStatus {
    pub running: bool,
    pub port: u16,
    pub endpoint: String,
    pub active_clients: i64,
    /// "loopback" (default) or "lan" (explicit opt-in, private peers only).
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub bind_address: String,
    #[serde(default)]
    pub lan_enabled: bool,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessResult {
    pub memory_id: String,
    pub summary: String,
    pub entities: Vec<String>,
    pub tags: Vec<String>,
    pub duplicate_ids: Vec<String>,
    pub created_decision_ids: Vec<String>,
    pub inferred_relationship_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupExportSummary {
    pub path: String,
    pub bytes: u64,
    pub encrypted: bool,
    pub projects: usize,
    pub memories: usize,
    pub relationships: usize,
    pub attachments: usize,
    pub attachment_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupSummary {
    pub memories: usize,
    pub projects: usize,
    pub relationships: usize,
    pub imported: usize,
    pub skipped: usize,
    pub conflicts: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeleteSummary {
    pub deleted_memories: usize,
    pub deleted_projects: usize,
    pub deleted_attachments: usize,
    pub wiped: bool,
}

/// Per-project (or optional global) graph visualization preferences.
/// Layout geometry is computed by Rust; styling/rendering stays in Compose.
/// Validated values are persisted by Rust so they survive restarts and travel
/// inside project packages.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GraphPreferences {
    /// force | hierarchical | radial | cluster
    pub layout: String,
    pub node_size: f64,
    pub edge_thickness: f64,
    pub edge_opacity: f64,
    /// curved | straight
    pub edge_style: String,
    pub show_labels: bool,
    pub show_edge_labels: bool,
    pub animate: bool,
    /// aurora | midnight | obsidian | graphite
    pub background: String,
    /// violet | ocean | ember | monochrome
    pub color_scheme: String,
    pub accent: String,
    /// Optional per-node-type accent overrides (#RRGGBB).
    pub node_colors: std::collections::BTreeMap<String, String>,
    pub hidden_types: Vec<String>,
}

impl Default for GraphPreferences {
    fn default() -> Self {
        Self {
            layout: "force".into(),
            node_size: 1.0,
            edge_thickness: 1.0,
            edge_opacity: 0.62,
            edge_style: "curved".into(),
            show_labels: true,
            show_edge_labels: false,
            animate: true,
            background: "aurora".into(),
            color_scheme: "violet".into(),
            accent: "#8B5CF6".into(),
            node_colors: std::collections::BTreeMap::new(),
            hidden_types: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ProjectPackageCounts {
    pub memories: usize,
    pub attachments: usize,
    pub relationships: usize,
    pub folders: usize,
    pub versions: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectPackagePreview {
    pub is_secretvault_package: bool,
    pub supported: bool,
    pub package_id: String,
    pub format_version: i64,
    pub app_version: String,
    pub exported_at: i64,
    /// Logical project ID carried by the package (empty for generic ZIPs
    /// until import creates one).
    pub project_id: String,
    pub name: String,
    pub description: String,
    pub color: String,
    pub counts: ProjectPackageCounts,
    pub id_conflict: bool,
    pub name_conflict: bool,
    pub unsupported_files: Vec<String>,
    pub warnings: Vec<String>,
    pub source_filename: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectImportResult {
    pub project: Project,
    pub package_id: String,
    pub memories_imported: usize,
    pub attachments_imported: usize,
    pub relationships_imported: usize,
    pub folders: Vec<String>,
    pub unsupported_files: Vec<String>,
    pub warnings: Vec<String>,
    pub remapped_ids: bool,
    pub source_filename: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectExportResult {
    pub path: String,
    pub bytes: i64,
    pub sha256: String,
    pub package_id: String,
    pub project_id: String,
    pub memories: usize,
    pub attachments: usize,
    pub relationships: usize,
    pub files: Vec<String>,
}
