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
        "storage.attachments" => Ok(serde_json::to_value(
            vault.list_attachments(opt_i64(args, "limit"))?,
        )?),
        "storage.deleted" => Ok(serde_json::to_value(
            vault.list_deleted_memories(opt_i64(args, "limit"))?,
        )?),
        "storage.purge_deleted" => Ok(serde_json::to_value(vault.purge_deleted_memories(actor)?)?),
        "audit.list" => {
            let limit = opt_i64(args, "limit").unwrap_or(100);
            Ok(serde_json::to_value(vault.list_audit(limit)?)?)
        }
        "tags.list" => Ok(serde_json::to_value(vault.list_tags()?)?),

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
            let summary = vault.delete_project(&id, actor)?;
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
            Ok(serde_json::to_value(vault.list_documents(limit)?)?)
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
            Ok(serde_json::to_value(vault.purge_memory(&id, actor)?)?)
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
            Ok(serde_json::to_value(vault.search_memory(&q)?)?)
        }
        "graph" => {
            let include_sensitive = opt_bool(args, "include_sensitive").unwrap_or(false);
            let include_locked = opt_bool(args, "include_locked").unwrap_or(true);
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
            let g = vault.get_knowledge_graph(
                project_id.as_deref(),
                project.as_deref(),
                opt_i64(args, "max_nodes").map(|v| v as usize),
                include_sensitive,
                include_locked,
            )?;
            Ok(serde_json::to_value(g)?)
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
            let include_locked = opt_bool(args, "include_locked").unwrap_or(true);
            vault.get_project_context(
                opt_str(args, "project_id").as_deref(),
                opt_str(args, "project").as_deref(),
                opt_i64(args, "limit"),
                include_sensitive,
                include_locked,
            )
        }
        "relationships.find" => {
            let include_sensitive = opt_bool(args, "include_sensitive").unwrap_or(false);
            let include_locked = opt_bool(args, "include_locked").unwrap_or(true);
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
            let detail = vault.capture_file(
                Path::new(&path),
                &filename,
                &mime,
                opt_str(args, "title").as_deref(),
                &opt_str(args, "description").unwrap_or_default(),
                opt_str(args, "project").as_deref(),
                &opt_str_vec(args, "tags"),
                opt_str(args, "kind").as_deref(),
                actor,
            )?;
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
            let att =
                vault.add_attachment(&memory_id, Path::new(&path), &filename, &mime, actor)?;
            Ok(serde_json::to_value(att)?)
        }
        "attachments.export" => {
            let id = arg_str(args, "id")?;
            let dest = arg_str(args, "dest")?;
            let att = vault.export_attachment(&id, Path::new(&dest))?;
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
            let cancel = opt_str(args, "cancel_file").map(std::path::PathBuf::from);
            Ok(serde_json::to_value(vault.export_project_package(
                &project_id,
                Path::new(&dest),
                overwrite,
                cancel.as_deref(),
            )?)?)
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
            Ok(serde_json::to_value(
                vault.import_project_package(Path::new(&path), &opts)?,
            )?)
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
