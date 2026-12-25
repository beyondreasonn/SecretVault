//! Cancellation and measurable progress for long-running vault operations.
//!
//! Long operations create an `OperationGuard` in the per-vault registry. The
//! Android UI can poll `operation.status` and request cancellation through
//! `operation.cancel` while the blocking JNI call runs on an I/O thread. The
//! legacy marker-file cancellation path remains supported for compatibility.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{Result, SvError};
use crate::now_ms;
use crate::vault::Vault;

const MAX_OPERATION_HISTORY: usize = 64;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OperationInfo {
    pub id: String,
    pub kind: String,
    pub label: String,
    pub stage: String,
    pub status: String,
    pub current: u64,
    pub total: u64,
    pub percent: Option<f64>,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub started_at: i64,
    pub updated_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    pub cancellable: bool,
}

pub struct OperationState {
    info: Mutex<OperationInfo>,
    cancel: AtomicBool,
    cancel_file: Option<PathBuf>,
}

impl OperationState {
    fn snapshot(&self) -> OperationInfo {
        self.info.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn update(&self, mutate: impl FnOnce(&mut OperationInfo)) {
        let mut info = self.info.lock().unwrap_or_else(|e| e.into_inner());
        mutate(&mut info);
        info.updated_at = now_ms();
        if info.total > 0 {
            info.percent = Some(
                ((info.current.min(info.total) as f64 / info.total as f64) * 100.0)
                    .clamp(0.0, 100.0),
            );
        } else if info.bytes_total > 0 {
            info.percent = Some(
                ((info.bytes_done.min(info.bytes_total) as f64 / info.bytes_total as f64) * 100.0)
                    .clamp(0.0, 100.0),
            );
        }
    }

    pub fn is_cancelled(&self) -> bool {
        if self.cancel.load(Ordering::Relaxed) {
            return true;
        }
        self.cancel_file
            .as_ref()
            .map(|p| p.exists())
            .unwrap_or(false)
    }

    fn mark_cancelled(&self) {
        self.update(|info| {
            if info.status == "running" {
                info.status = "cancelled".into();
                info.error = Some("Operation cancelled".into());
                info.finished_at = Some(now_ms());
            }
        });
    }
}

#[derive(Clone, Default)]
pub struct OperationRegistry {
    ops: Arc<Mutex<HashMap<String, Arc<OperationState>>>>,
}

impl OperationRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn begin(
        &self,
        requested_id: Option<&str>,
        kind: &str,
        label: &str,
        total: u64,
        cancel_file: Option<&Path>,
    ) -> Result<OperationGuard> {
        let id = match requested_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(id) => {
                if id.len() > 128
                    || !id
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
                {
                    return Err(SvError::invalid(
                        "operation_id must be 1–128 letters, digits, '-' or '_'",
                    ));
                }
                id.to_string()
            }
            None => crate::crypto::new_id(),
        };
        let mut ops = self.ops.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(existing) = ops.get(&id) {
            let snapshot = existing.snapshot();
            if snapshot.status == "running" {
                return Err(SvError::new(
                    "duplicate_operation",
                    format!("operation {id} is already running"),
                ));
            }
        }
        // Keep the registry bounded. Evict the oldest finished operations
        // first; refuse new work only when every slot is genuinely running.
        if ops.len() >= MAX_OPERATION_HISTORY {
            let mut finished: Vec<(i64, String)> = ops
                .iter()
                .filter_map(|(key, state)| {
                    let info = state.snapshot();
                    (info.status != "running").then_some((info.started_at, key.clone()))
                })
                .collect();
            finished.sort_by_key(|(started_at, _)| *started_at);
            for (_, key) in finished {
                ops.remove(&key);
                if ops.len() < MAX_OPERATION_HISTORY {
                    break;
                }
            }
            if ops.len() >= MAX_OPERATION_HISTORY {
                return Err(SvError::conflict(
                    "too many operations are currently running; wait for one to finish",
                ));
            }
        }
        let now = now_ms();
        let info = OperationInfo {
            id: id.clone(),
            kind: kind.to_string(),
            label: label.to_string(),
            stage: "starting".into(),
            status: "running".into(),
            current: 0,
            total,
            percent: if total > 0 { Some(0.0) } else { None },
            bytes_done: 0,
            bytes_total: total,
            message: String::new(),
            error: None,
            started_at: now,
            updated_at: now,
            finished_at: None,
            result: None,
            cancellable: true,
        };
        let state = Arc::new(OperationState {
            info: Mutex::new(info),
            cancel: AtomicBool::new(false),
            cancel_file: cancel_file.map(Path::to_path_buf),
        });
        ops.insert(id.clone(), state.clone());
        Ok(OperationGuard {
            state,
            registry: self.clone(),
            finished: AtomicBool::new(false),
        })
    }

    pub fn status(&self, id: &str) -> Option<OperationInfo> {
        let ops = self.ops.lock().unwrap_or_else(|e| e.into_inner());
        ops.get(id).map(|s| s.snapshot())
    }

    pub fn list(&self) -> Vec<OperationInfo> {
        let ops = self.ops.lock().unwrap_or_else(|e| e.into_inner());
        let mut out: Vec<OperationInfo> = ops.values().map(|s| s.snapshot()).collect();
        out.sort_by_key(|o| std::cmp::Reverse(o.started_at));
        out
    }

    pub fn cancel(&self, id: &str) -> Result<OperationInfo> {
        let state = {
            let ops = self.ops.lock().unwrap_or_else(|e| e.into_inner());
            ops.get(id).cloned()
        }
        .ok_or_else(|| SvError::not_found("operation"))?;
        let snapshot = state.snapshot();
        if snapshot.status != "running" {
            return Ok(snapshot);
        }
        if !snapshot.cancellable {
            return Err(SvError::conflict(
                "operation has committed its changes and is completing cleanup",
            ));
        }
        state.cancel.store(true, Ordering::SeqCst);
        if let Some(path) = &state.cancel_file {
            let _ = path.parent().map(std::fs::create_dir_all);
            let _ = std::fs::OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(path);
        }
        Ok(state.snapshot())
    }
}

/// Progress handle passed to long-running Rust operations. Dropping a handle
/// that never finished marks it as interrupted/failed so polls cannot hang.
pub struct OperationGuard {
    state: Arc<OperationState>,
    registry: OperationRegistry,
    finished: AtomicBool,
}

impl OperationGuard {
    pub fn id(&self) -> String {
        self.state
            .info
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .id
            .clone()
    }

    pub fn info(&self) -> OperationInfo {
        self.state.snapshot()
    }

    pub fn set_stage(&self, stage: &str, message: &str) {
        self.state.update(|info| {
            info.stage = stage.to_string();
            info.message = message.to_string();
        });
    }

    pub fn set_total(&self, total: u64) {
        self.state.update(|info| {
            info.total = total;
            info.bytes_total = total;
        });
    }

    pub fn set_progress(&self, current: u64, total: u64) {
        self.state.update(|info| {
            info.current = current;
            info.total = total;
        });
    }

    /// Marks an irreversible commit point reached so later cleanup cannot be
    /// cancelled into a partially-deleted vault state.
    pub fn set_cancellable(&self, cancellable: bool) {
        self.state.update(|info| {
            info.cancellable = cancellable;
        });
    }

    pub fn set_bytes(&self, done: u64, total: Option<u64>) {
        self.state.update(|info| {
            info.bytes_done = done;
            if let Some(total) = total {
                info.bytes_total = total;
            }
        });
    }

    pub fn check_cancel(&self) -> Result<()> {
        if self.state.is_cancelled() {
            self.state.mark_cancelled();
            self.finished.store(true, Ordering::SeqCst);
            Err(SvError::new("cancelled", "Operation cancelled"))
        } else {
            Ok(())
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.state.is_cancelled()
    }

    pub fn succeed(&self, result: Option<Value>) {
        if self.finished.swap(true, Ordering::SeqCst) {
            return;
        }
        self.state.update(|info| {
            info.status = "succeeded".into();
            info.stage = "done".into();
            info.current = info.current.max(info.total);
            info.bytes_done = info.bytes_done.max(info.bytes_total);
            if info.total > 0 || info.bytes_total > 0 {
                info.percent = Some(100.0);
            }
            info.finished_at = Some(now_ms());
            info.result = result;
            info.error = None;
        });
        let _ = &self.registry;
    }

    pub fn fail(&self, error: &SvError) {
        if self.finished.swap(true, Ordering::SeqCst) {
            return;
        }
        self.state.update(|info| {
            info.status = if error.code == "cancelled" {
                "cancelled".into()
            } else {
                "failed".into()
            };
            info.message = error.message.clone();
            info.error = Some(error.message.clone());
            info.finished_at = Some(now_ms());
        });
    }
}

impl Drop for OperationGuard {
    fn drop(&mut self) {
        if self.finished.load(Ordering::SeqCst) {
            return;
        }
        if self.state.is_cancelled() {
            self.state.mark_cancelled();
        } else {
            self.state.update(|info| {
                if info.status == "running" {
                    info.status = "failed".into();
                    info.error = Some("Operation interrupted".into());
                    info.finished_at = Some(now_ms());
                }
            });
        }
        let _ = &self.registry;
    }
}

/// Helper used by operations that support both an operation handle and the
/// legacy cancel marker passed through older API clients.
pub fn check_cancel(op: Option<&OperationGuard>, cancel_file: Option<&Path>) -> Result<()> {
    if let Some(op) = op {
        op.check_cancel()?;
    }
    if let Some(path) = cancel_file {
        if path.exists() {
            if let Some(op) = op {
                op.fail(&SvError::new("cancelled", "Operation cancelled"));
            }
            return Err(SvError::new("cancelled", "Operation cancelled"));
        }
    }
    Ok(())
}

/// Runs a closure while keeping the operation status in sync with its result.
pub fn run_tracked<T>(guard: &OperationGuard, f: impl FnOnce() -> Result<T>) -> Result<T> {
    match f() {
        Ok(value) => {
            guard.succeed(None);
            Ok(value)
        }
        Err(e) => {
            guard.fail(&e);
            Err(e)
        }
    }
}

impl Vault {
    pub fn begin_operation(
        &self,
        requested_id: Option<&str>,
        kind: &str,
        label: &str,
        total: u64,
        cancel_file: Option<&Path>,
    ) -> Result<OperationGuard> {
        self.operations
            .begin(requested_id, kind, label, total, cancel_file)
    }

    pub fn operation_status(&self, id: &str) -> Result<OperationInfo> {
        self.operations
            .status(id)
            .ok_or_else(|| SvError::not_found("operation"))
    }

    pub fn list_operations(&self) -> Vec<OperationInfo> {
        self.operations.list()
    }

    pub fn cancel_operation(&self, id: &str) -> Result<OperationInfo> {
        self.operations.cancel(id)
    }
}
