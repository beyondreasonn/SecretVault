//! JSON operation dispatcher shared by the Android JNI facade and CLI.
//!
//! Every operation takes a JSON object of arguments and returns a JSON envelope
//! `{"ok": true, "data": ...}` or `{"ok": false, "error": {"code", "message"}}`.
//! Keeping this surface in Rust means the Android layer contains no business logic.

use std::path::Path;
use std::sync::Arc;

use serde_json::{json, Value};

use crate::error::{Result, SvError};
use crate::models::*;
use crate::vault::Vault;

fn arg_str(args: &Value, key: &str) -> Result<String> {
    args.get(key)
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .ok_or_else(|| SvError::invalid(format!("{key} is required")))
}

fn opt_str(args: &Value, key: &str) -> Option<String> {
    args.get(key).and_then(|v| v.as_str()).map(str::to_string)
}

fn opt_i64(args: &Value, key: &str) -> Option<i64> {
    args.get(key).and_then(|v| v.as_i64())
}

fn opt_bool(args: &Value, key: &str) -> Option<bool> {
    args.get(key).and_then(|v| v.as_bool())
}

fn opt_str_vec(args: &Value, key: &str) -> Vec<String> {
    args.get(key)
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn from_args<T: serde::de::DeserializeOwned>(args: &Value) -> Result<T> {
    serde_json::from_value(args.clone())
        .map_err(|e| SvError::invalid(format!("invalid arguments: {e}")))
}

/// Dispatch an operation and always return a JSON envelope.
pub fn dispatch(vault: &Arc<Vault>, op: &str, args: &Value) -> Value {
    match dispatch_inner(vault, op, args) {
        Ok(data) => json!({"ok": true, "data": data}),
        Err(e) => json!({"ok": false, "error": e.body()}),
    }
}

/// Creates a tracked long-running operation when the caller supplies
/// `operation_id` (or a legacy `cancel_file`). Returning an error from the run
/// closure marks the operation failed; dropping the guard marks it interrupted.
fn run_operation<T>(
    vault: &Vault,
    args: &Value,
    kind: &str,
    label: &str,
    total: u64,
    f: impl FnOnce(&crate::progress::OperationGuard) -> Result<T>,
) -> Result<T> {
    let requested = opt_str(args, "operation_id");
    let cancel_file = opt_str(args, "cancel_file").map(std::path::PathBuf::from);
    let guard = vault.begin_operation(
        requested.as_deref(),
        kind,
        label,
        total,
        cancel_file.as_deref(),
    )?;
    match f(&guard) {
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

fn graph_scope_args(args: &Value) -> Result<(String, Option<String>, Option<String>)> {
    let mut project_id = opt_str(args, "project_id");
    let mut project = opt_str(args, "project");
    let scope = match opt_str(args, "scope").as_deref() {
        Some("global") => {
            project_id = None;
            project = None;
            "global".to_string()
        }
        Some("project") => {
            if project_id
                .as_deref()
                .map(str::trim)
                .unwrap_or("")
                .is_empty()
                && project.as_deref().map(str::trim).unwrap_or("").is_empty()
            {
                return Err(SvError::invalid(
                    "project_id or project is required for scope=project",
                ));
            }
            "project".to_string()
        }
        Some(_) => return Err(SvError::invalid("scope must be project or global")),
        None => {
            if project_id
                .as_deref()
                .map(str::trim)
                .unwrap_or("")
                .is_empty()
                && project.as_deref().map(str::trim).unwrap_or("").is_empty()
            {
                "global".to_string()
            } else {
                "project".to_string()
            }
        }
    };
    Ok((scope, project_id, project))
}

fn dispatch_inner(vault: &Arc<Vault>, op: &str, args: &Value) -> Result<Value> {
    let actor = "user";
    match op {
        // ---------- stateless utilities (also available through nativeUtil) ----------
        "util.operation_id"
        | "util.sanitize_filename"
        | "util.unique_export_path"
        | "util.temp_path"
        | "util.cancel_marker"
        | "cache.cleanup"
        | "settings.normalize"
        | "mcp.service_status"
        | "updates.evaluate" => crate::util::dispatch_data(op, args),

        // ---------- system ----------
        "ping" => Ok(json!({"pong": true, "version": env!("CARGO_PKG_VERSION")})),
        "vault.info" => Ok(json!({
            "version": env!("CARGO_PKG_VERSION"),
            "db_path": vault.db_path.display().to_string(),
            "attachments_dir": vault.attachments_dir.display().to_string(),
            "schema_version": crate::db::SCHEMA_VERSION,
        })),
        "dashboard" => Ok(serde_json::to_value(vault.dashboard()?)?),
        "storage.stats" => Ok(serde_json::to_value(vault.storage_stats()?)?),
        "storage.attachments" => Ok(serde_json::to_value(vault.list_attachments_page(
            opt_i64(args, "limit"),
            opt_i64(args, "offset").unwrap_or(0),
        )?)?),
        "storage.deleted" => Ok(serde_json::to_value(vault.list_deleted_memories_page(
            opt_i64(args, "limit"),
            opt_i64(args, "offset").unwrap_or(0),
        )?)?),
        "storage.purge_deleted" => {
            let summary = run_operation(vault, args, "purge_deleted", "Emptying trash", 0, |op| {
                vault.purge_deleted_memories_with_op(actor, Some(op))
            })?;
            Ok(serde_json::to_value(summary)?)
        }
        "audit.list" => {
            let limit = opt_i64(args, "limit").unwrap_or(0);
            let offset = opt_i64(args, "offset").unwrap_or(0);
            Ok(serde_json::to_value(vault.list_audit_page(limit, offset)?)?)
        }
        "tags.list" => Ok(serde_json::to_value(vault.list_tags()?)?),

        // ---------- long-running operations ----------
        "operation.status" => {
            let id = arg_str(args, "id")?;
            Ok(serde_json::to_value(vault.operation_status(&id)?)?)
        }
        "operation.list" => Ok(serde_json::to_value(vault.list_operations())?),
        "operation.cancel" => {
            let id = arg_str(args, "id")?;
            Ok(serde_json::to_value(vault.cancel_operation(&id)?)?)
        }

        // ---------- projects ----------
        "projects.list" => Ok(serde_json::to_value(vault.list_projects()?)?),
        "projects.create" => {
            let p = vault.create_project(
                &arg_str(args, "name")?,
                &opt_str(args, "description").unwrap_or_default(),
                &opt_str(args, "color").unwrap_or_else(|| "#8B5CF6".into()),
                actor,
            )?;
            Ok(serde_json::to_value(p)?)
        }
        "projects.update" => {
            let id = arg_str(args, "id")?;
            let p = vault.update_project(
                &id,
                opt_str(args, "name").as_deref(),
                opt_str(args, "description").as_deref(),
                opt_str(args, "color").as_deref(),
                opt_bool(args, "archived"),
                actor,
            )?;
            Ok(serde_json::to_value(p)?)
        }
        "projects.delete" => {
            let id = arg_str(args, "id")?;
            let summary =
                run_operation(vault, args, "project_delete", "Deleting project", 0, |op| {
                    vault.delete_project_with_op(&id, actor, Some(op))
                })?;
            Ok(serde_json::to_value(summary)?)
        }

        // ---------- memories ----------
        "memories.list" => {
            let filter: ListFilter = from_args(args)?;
            Ok(serde_json::to_value(vault.list_memories(&filter)?)?)
        }
        "folders.list" => Ok(serde_json::to_value(vault.folder_overview()?)?),
        "documents.list" => {
            let limit = opt_i64(args, "limit");
            let offset = opt_i64(args, "offset").unwrap_or(0);
            Ok(serde_json::to_value(
                vault.list_documents_page(limit, offset)?,
            )?)
        }
        "memories.get" => {
            let id = arg_str(args, "id")?;
            let include_deleted = opt_bool(args, "include_deleted").unwrap_or(false);
            Ok(serde_json::to_value(
                vault.get_memory(&id, include_deleted)?,
            )?)
        }
        "memories.capture" => {
            let input: CaptureInput = from_args(args)?;
            Ok(serde_json::to_value(vault.capture_memory(&input, actor)?)?)
        }
        "memories.update" => {
            let id = arg_str(args, "id")?;
            let patch: MemoryPatch = args
                .get("patch")
                .cloned()
                .map(|v: Value| from_args::<MemoryPatch>(&v))
                .transpose()?
                .unwrap_or_else(|| from_args(args).unwrap_or_default());
            Ok(serde_json::to_value(
                vault.update_memory(&id, &patch, actor)?,
            )?)
        }
        "memories.delete" => {
            let id = arg_str(args, "id")?;
            vault.delete_memory(&id, actor)?;
            Ok(json!({"deleted": true, "id": id}))
        }
        "memories.purge" | "storage.purge_memory" => {
            let id = arg_str(args, "id")?;
            let summary = run_operation(
                vault,
                args,
                "purge_memory",
                "Deleting memory forever",
                0,
                |op| vault.purge_memory_with_op(&id, actor, Some(op)),
            )?;
            Ok(serde_json::to_value(summary)?)
        }
        "memories.restore" => {
            let id = arg_str(args, "id")?;
            Ok(serde_json::to_value(
                vault.restore_deleted_memory(&id, actor)?,
            )?)
        }
        "memories.restore_version" => {
            let id = arg_str(args, "memory_id").or_else(|_| arg_str(args, "id"))?;
            let version_id = opt_i64(args, "version_id")
                .ok_or_else(|| SvError::invalid("version_id is required"))?;
            Ok(serde_json::to_value(
                vault.restore_version(&id, version_id, actor)?,
            )?)
        }
        "memories.lock" => {
            let id = arg_str(args, "id")?;
            let locked = opt_bool(args, "locked").unwrap_or(true);
            Ok(serde_json::to_value(vault.set_locked(&id, locked, actor)?)?)
        }
        "memories.process" => {
            let id = arg_str(args, "id")?;
            Ok(serde_json::to_value(vault.process_memory(&id, actor)?)?)
        }
        "memories.merge" => {
            let primary = arg_str(args, "primary_id")?;
            let duplicate = arg_str(args, "duplicate_id")?;
            Ok(serde_json::to_value(
                vault.merge_memories(&primary, &duplicate, actor)?,
            )?)
        }
        "memories.create_manual" | "memories.create" => {
            // Convenience alias used by import flows: delegates to capture.
            let input: CaptureInput = from_args(args)?;
            Ok(serde_json::to_value(vault.capture_memory(&input, actor)?)?)
        }

        // ---------- search / graph ----------
        "search" => {
            let q: SearchQuery = from_args(args)?;
            let result = run_operation(vault, args, "search", q.query.trim(), 0, |op| {
                vault.search_memory_with_op(&q, Some(op))
            })?;
            Ok(serde_json::to_value(result)?)
        }
        "graph" => {
            let include_sensitive = opt_bool(args, "include_sensitive").unwrap_or(false);
            let include_locked = opt_bool(args, "include_locked").unwrap_or(false);
            let mut project_id = opt_str(args, "project_id");
            let mut project = opt_str(args, "project");
            match opt_str(args, "scope").as_deref() {
                Some("global") => {
                    project_id = None;
                    project = None;
                }
                Some("project") => {
                    if project_id
                        .as_deref()
                        .map(str::trim)
                        .unwrap_or("")
                        .is_empty()
                        && project.as_deref().map(str::trim).unwrap_or("").is_empty()
                    {
                        return Err(SvError::invalid(
                            "project_id or project is required for scope=project",
                        ));
                    }
                }
                Some(_) => return Err(SvError::invalid("scope must be project or global")),
                None => {}
            }
            let g = run_operation(
                vault,
                args,
                "graph",
                if project_id.is_some() || project.is_some() {
                    "Project graph"
                } else {
                    "Global graph"
                },
                0,
                |op| {
                    vault.get_knowledge_graph_with_op(
                        project_id.as_deref(),
                        project.as_deref(),
                        opt_i64(args, "max_nodes").map(|v| v as usize),
                        include_sensitive,
                        include_locked,
                        Some(op),
                    )
                },
            )?;
            Ok(serde_json::to_value(g)?)
        }
        "graph.scene" => {
            let (scope, pid, pname) = graph_scope_args(args)?;
            let viewport = args
                .get("viewport")
                .and_then(|v| v.as_array())
                .and_then(|arr| {
                    if arr.len() == 4 {
                        let mut out = [0.0f64; 4];
                        for (i, slot) in out.iter_mut().enumerate() {
                            *slot = arr[i].as_f64()?;
                        }
                        Some(out)
                    } else {
                        None
                    }
                });
            let q = GraphSceneQuery {
                project_id: pid,
                project: pname,
                include_sensitive: opt_bool(args, "include_sensitive").unwrap_or(false),
                include_locked: opt_bool(args, "include_locked").unwrap_or(false),
                hidden_types: opt_str_vec(args, "hidden_types"),
                query: opt_str(args, "query").unwrap_or_default(),
                selected_id: opt_str(args, "selected_id"),
                focus_selected: opt_bool(args, "focus_selected").unwrap_or(false),
                viewport,
                max_nodes: opt_i64(args, "max_nodes")
                    .filter(|v| *v > 0)
                    .map(|v| v as usize),
                max_edges: opt_i64(args, "max_edges")
                    .filter(|v| *v > 0)
                    .map(|v| v as usize),
                force_refresh: opt_bool(args, "force_refresh").unwrap_or(false),
            };
            let label = if scope == "global" {
                "Global graph"
            } else {
                "Project graph"
            };
            let scene = run_operation(vault, args, "graph_scene", label, 0, |op| {
                vault.get_graph_scene(&q, Some(op))
            })?;
            Ok(serde_json::to_value(scene)?)
        }
        "graph.nodes" => {
            let (scope, pid, pname) = graph_scope_args(args)?;
            let q = GraphNodePageQuery {
                project_id: pid,
                project: pname,
                include_sensitive: opt_bool(args, "include_sensitive").unwrap_or(false),
                include_locked: opt_bool(args, "include_locked").unwrap_or(false),
                hidden_types: opt_str_vec(args, "hidden_types"),
                query: opt_str(args, "query").unwrap_or_default(),
                selected_id: opt_str(args, "selected_id"),
                focus_selected: opt_bool(args, "focus_selected").unwrap_or(false),
                offset: opt_i64(args, "offset").unwrap_or(0).max(0) as usize,
                limit: opt_i64(args, "limit")
                    .filter(|v| *v > 0)
                    .map(|v| v as usize),
            };
            let label = if scope == "global" {
                "Global graph nodes"
            } else {
                "Project graph nodes"
            };
            let page = run_operation(vault, args, "graph_nodes", label, 0, |op| {
                vault.get_graph_node_page(&q, Some(op))
            })?;
            Ok(serde_json::to_value(page)?)
        }
        "graph.preferences.get" => {
            let (scope, pid, pname) = graph_scope_args(args)?;
            let prefs = vault.get_graph_preferences_for(pid.as_deref(), pname.as_deref())?;
            Ok(json!({"scope": scope, "preferences": prefs}))
        }
        "graph.preferences.save" => {
            let (_scope, pid, pname) = graph_scope_args(args)?;
            let raw = args
                .get("preferences")
                .cloned()
                .unwrap_or_else(|| args.clone());
            let prefs: GraphPreferences = from_args(&raw)?;
            let saved = vault.save_graph_preferences_for(
                pid.as_deref(),
                pname.as_deref(),
                &prefs,
                actor,
            )?;
            Ok(serde_json::to_value(saved)?)
        }
        "project.context" => {
            let include_sensitive = opt_bool(args, "include_sensitive").unwrap_or(false);
            let include_locked = opt_bool(args, "include_locked").unwrap_or(false);
            vault.get_project_context_page(
                opt_str(args, "project_id").as_deref(),
                opt_str(args, "project").as_deref(),
                opt_i64(args, "limit"),
                opt_i64(args, "offset").unwrap_or(0),
                include_sensitive,
                include_locked,
            )
        }
        "relationships.find" => {
            let include_sensitive = opt_bool(args, "include_sensitive").unwrap_or(false);
            let include_locked = opt_bool(args, "include_locked").unwrap_or(false);
            vault.find_relationships(
                opt_str(args, "memory_id").as_deref(),
                opt_str(args, "entity").as_deref(),
                include_sensitive,
                include_locked,
            )
        }
        "relationships.add" => {
            let rel = vault.add_relationship(
                &arg_str(args, "from_id")?,
                &arg_str(args, "to_id")?,
                &arg_str(args, "relation")?,
                &opt_str(args, "evidence").unwrap_or_default(),
                opt_bool(args, "confirmed").unwrap_or(true),
                actor,
            )?;
            Ok(serde_json::to_value(rel)?)
        }
        "relationships.confirm" => {
            let id = arg_str(args, "id")?;
            let confirmed = opt_bool(args, "confirmed").unwrap_or(true);
            vault.confirm_relationship(&id, confirmed, actor)?;
            Ok(json!({"id": id, "confirmed": confirmed}))
        }
        "memories.sources" => {
            let id = arg_str(args, "id")?;
            let include_sensitive = opt_bool(args, "include_sensitive").unwrap_or(true);
            let include_locked = opt_bool(args, "include_locked").unwrap_or(true);
            vault.get_memory_sources(&id, include_sensitive, include_locked)
        }

        // ---------- attachments ----------
        "files.capture" => {
            let path = arg_str(args, "path")?;
            let filename = opt_str(args, "filename").unwrap_or_else(|| {
                Path::new(&path)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("attachment")
                    .to_string()
            });
            let mime = opt_str(args, "mime").unwrap_or_else(|| "application/octet-stream".into());
            let total = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            let detail = run_operation(vault, args, "file_capture", &filename, total, |op| {
                vault.capture_file_with_op(
                    Path::new(&path),
                    &filename,
                    &mime,
                    opt_str(args, "title").as_deref(),
                    &opt_str(args, "description").unwrap_or_default(),
                    opt_str(args, "project").as_deref(),
                    &opt_str_vec(args, "tags"),
                    opt_str(args, "kind").as_deref(),
                    actor,
                    Some(op),
                )
            })?;
            Ok(serde_json::to_value(detail)?)
        }
        "attachments.add" => {
            let memory_id = arg_str(args, "memory_id")?;
            let path = arg_str(args, "path")?;
            let filename = opt_str(args, "filename").unwrap_or_else(|| {
                Path::new(&path)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("attachment")
                    .to_string()
            });
            let mime = opt_str(args, "mime").unwrap_or_else(|| "application/octet-stream".into());
            let total = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            let att = run_operation(vault, args, "attachment_add", &filename, total, |op| {
                vault.add_attachment_with_op(
                    &memory_id,
                    Path::new(&path),
                    &filename,
                    &mime,
                    actor,
                    Some(op),
                )
            })?;
            Ok(serde_json::to_value(att)?)
        }
        "attachments.export" => {
            let id = arg_str(args, "id")?;
            let dest = arg_str(args, "dest")?;
            let overwrite = opt_bool(args, "overwrite").unwrap_or(false);
            let att = run_operation(vault, args, "attachment_export", &id, 0, |op| {
                vault.export_attachment_with_options(&id, Path::new(&dest), overwrite, Some(op))
            })?;
            Ok(serde_json::to_value(att)?)
        }
        "attachments.delete" => {
            let id = arg_str(args, "id")?;
            Ok(serde_json::to_value(vault.delete_attachment(&id, actor)?)?)
        }

        // ---------- portable project packages ----------
        "project.package.export" | "project_package.export" => {
            let project_id = arg_str(args, "project_id").or_else(|_| arg_str(args, "id"))?;
            let dest = arg_str(args, "dest").or_else(|_| arg_str(args, "path"))?;
            let overwrite = opt_bool(args, "overwrite").unwrap_or(false);
            let result =
                run_operation(vault, args, "package_export", "Project package", 0, |op| {
                    vault.export_project_package_with_op(
                        &project_id,
                        Path::new(&dest),
                        overwrite,
                        None,
                        Some(op),
                    )
                })?;
            Ok(serde_json::to_value(result)?)
        }
        "project.package.inspect" | "project_package.inspect" => {
            let path = arg_str(args, "path")?;
            let source = opt_str(args, "filename");
            Ok(serde_json::to_value(vault.inspect_project_package(
                Path::new(&path),
                source.as_deref(),
            )?)?)
        }
        "project.package.import" | "project_package.import" => {
            let path = arg_str(args, "path")?;
            let opts = crate::packages::ProjectImportOptions {
                name: opt_str(args, "name"),
                description: opt_str(args, "description"),
                color: opt_str(args, "color"),
                conflict_mode: opt_str(args, "conflict_mode").unwrap_or_else(|| "copy".into()),
                cancel_file: opt_str(args, "cancel_file").map(std::path::PathBuf::from),
                source_filename: opt_str(args, "filename"),
            };
            let total = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            let result = run_operation(
                vault,
                args,
                "package_import",
                "Importing package",
                total,
                |op| vault.import_project_package_with_op(Path::new(&path), &opts, Some(op)),
            )?;
            Ok(serde_json::to_value(result)?)
        }

        // ---------- backup ----------
        "backup.export" => {
            let passphrase = opt_str(args, "passphrase");
            let include_attachments = opt_bool(args, "include_attachments").unwrap_or(false);
            let data = vault.export_backup(passphrase.as_deref(), include_attachments)?;
            Ok(
                json!({"data": data, "encrypted": passphrase.as_deref().map(|p| !p.is_empty()).unwrap_or(false)}),
            )
        }
        "backup.import" => {
            let data = arg_str(args, "data")?;
            let passphrase = opt_str(args, "passphrase");
            Ok(serde_json::to_value(
                vault.import_backup(&data, passphrase.as_deref())?,
            )?)
        }
        "backup.export_file" | "backup.exportFile" => {
            let dest = arg_str(args, "dest").or_else(|_| arg_str(args, "path"))?;
            let overwrite = opt_bool(args, "overwrite").unwrap_or(false);
            let passphrase = opt_str(args, "passphrase");
            let include_attachments = opt_bool(args, "include_attachments").unwrap_or(true);
            let result =
                run_operation(vault, args, "backup_export", "Exporting backup", 0, |op| {
                    vault.export_backup_file(
                        Path::new(&dest),
                        overwrite,
                        passphrase.as_deref(),
                        include_attachments,
                        Some(op),
                    )
                })?;
            Ok(serde_json::to_value(result)?)
        }
        "backup.import_file" | "backup.importFile" => {
            let source = arg_str(args, "path")
                .or_else(|_| arg_str(args, "source"))
                .or_else(|_| arg_str(args, "file"))?;
            let passphrase = opt_str(args, "passphrase");
            let total = std::fs::metadata(&source).map(|m| m.len()).unwrap_or(0);
            let result = run_operation(
                vault,
                args,
                "backup_import",
                "Importing backup",
                total,
                |op| vault.import_backup_file(Path::new(&source), passphrase.as_deref(), Some(op)),
            )?;
            Ok(serde_json::to_value(result)?)
        }
        "account.wipe" => Ok(serde_json::to_value(vault.delete_all_data()?)?),

        // ---------- MCP clients ----------
        "clients.list" => Ok(serde_json::to_value(vault.list_clients()?)?),
        "clients.create" => {
            let name = opt_str(args, "name").unwrap_or_else(|| "MCP client".into());
            let scopes = opt_str_vec(args, "scopes");
            let scopes = if scopes.is_empty() {
                vec!["memory:read".to_string()]
            } else {
                scopes
            };
            let expires_at = opt_i64(args, "expires_at");
            Ok(serde_json::to_value(
                vault.create_client(&name, scopes, expires_at, actor)?,
            )?)
        }
        "clients.revoke" => {
            let id = arg_str(args, "id")?;
            vault.revoke_client(&id, actor)?;
            Ok(json!({"revoked": true, "id": id}))
        }
        "clients.update_scopes" => {
            let id = arg_str(args, "id")?;
            let scopes = opt_str_vec(args, "scopes");
            Ok(serde_json::to_value(
                vault.update_client_scopes(&id, scopes, actor)?,
            )?)
        }
        "clients.delete" => {
            let id = arg_str(args, "id")?;
            vault.delete_client(&id, actor)?;
            Ok(json!({"deleted": true, "id": id}))
        }
        "clients.revoke_all" => {
            let count = vault.revoke_all_clients(actor)?;
            Ok(json!({"revoked": count}))
        }
        "clients.rotate" => {
            let id = arg_str(args, "id")?;
            let expires_at = opt_i64(args, "expires_at");
            Ok(serde_json::to_value(
                vault.rotate_client(&id, expires_at, actor)?,
            )?)
        }

        // ---------- local MCP server ----------
        "mcp.status" => Ok(serde_json::to_value(vault.http_server_status()?)?),
        "mcp.start" => {
            let port = opt_i64(args, "port").unwrap_or(0).clamp(0, 65535) as u16;
            let allow_lan = opt_bool(args, "lan").unwrap_or(false)
                || opt_str(args, "mode").as_deref() == Some("lan");
            Ok(serde_json::to_value(
                vault.start_http_server_with_mode(port, allow_lan)?,
            )?)
        }
        "mcp.stop" => Ok(serde_json::to_value(vault.stop_http_server()?)?),
        "mcp.probe" => {
            let port = opt_i64(args, "port").unwrap_or(0);
            let port = u16::try_from(port)
                .ok()
                .filter(|p| *p >= 1024)
                .ok_or_else(|| SvError::invalid("port must be between 1024 and 65535"))?;
            let token = opt_str(args, "token");
            crate::http::probe_local_mcp(port, token.as_deref())
        }
        "mcp.call" => {
            // Local privileged invocation path (used by CLI/tests/Android testing panel).
            let auth = crate::auth::AuthContext::full_local_user();
            let request = args.get("request").cloned().unwrap_or_else(|| json!({}));
            let resp = vault.handle_mcp_request(&auth, &request);
            Ok(json!({"response": resp}))
        }

        _ => Err(SvError::new(
            "unknown_operation",
            format!("unknown operation: {op}"),
        )),
    }
}
