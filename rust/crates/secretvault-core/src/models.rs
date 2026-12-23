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
    /// Logical folder path from imported Markdown/starter vaults. Stored encrypted.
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
    /// Logical folder path from imported Markdown/starter vaults. Stored encrypted.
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
    pub starter_count: i64,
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
    pub by_kind: Vec<CountItem>,
    pub by_layer: Vec<CountItem>,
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
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
    pub total_nodes: usize,
    pub total_edges: usize,
    pub truncated: bool,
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StarterFile {
    pub path: String,
    pub folder: String,
    pub title: String,
    pub category: String,
    pub kind: String,
    pub bytes: usize,
    pub sha256: String,
    pub template: bool,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StarterPreview {
    pub format: String,
    pub version: String,
    pub vault_id: String,
    pub title: String,
    pub description: String,
    pub categories: Vec<CountItem>,
    pub templates: Vec<String>,
    pub file_count: usize,
    pub total_bytes: usize,
    pub files: Vec<StarterFile>,
    pub warnings: Vec<String>,
    pub manifest_verified: bool,
    pub checksum_verified: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StarterImportSummary {
    pub vault_id: String,
    pub version: String,
    pub imported: usize,
    pub skipped_duplicates: usize,
    pub skipped_files: usize,
    pub total_files: usize,
    pub categories: Vec<CountItem>,
    pub warnings: Vec<String>,
}
