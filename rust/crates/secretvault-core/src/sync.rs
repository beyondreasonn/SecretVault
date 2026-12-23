//! Sync payload and conflict-resolution structures (shared with the Cloudflare gateway).

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncRecord {
    pub collection: String,
    pub id: String,
    pub updated_at: i64,
    #[serde(default)]
    pub revision: i64,
    #[serde(default)]
    pub deleted: bool,
    #[serde(default)]
    pub data: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncPayload {
    pub format: String,
    pub device_id: String,
    pub generated_at: i64,
    pub client_outbox_seq: i64,
    pub server_seq: i64,
    pub records: Vec<SyncRecord>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SyncApplyResult {
    #[serde(default)]
    pub applied: usize,
    #[serde(default)]
    pub skipped: usize,
    #[serde(default)]
    pub conflicts: usize,
    #[serde(default)]
    pub server_seq: i64,
    #[serde(default)]
    pub outbox_acked: i64,
    #[serde(default)]
    pub records_received: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SyncState {
    pub device_id: String,
    pub outbox_seq: i64,
    pub server_seq: i64,
    pub last_sync_at: Option<i64>,
    pub pending_changes: i64,
}
