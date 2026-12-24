//! Android JNI facade. All business logic lives in `secretvault-core`; this
//! crate only converts Java strings to Rust and holds the open vault handle.

use std::sync::{Arc, Mutex};

use jni::objects::{JClass, JString};
use jni::sys::{jboolean, jint, jstring};
use jni::JNIEnv;
use secretvault_core::api::dispatch;
use secretvault_core::Vault;

struct Handle {
    vault: Arc<Vault>,
}

static HANDLE: Mutex<Option<Handle>> = Mutex::new(None);

/// Dedicated handle owned by the Android foreground service. It is independent
/// of the UI handle so locking or closing the Compose UI never stops a running
/// phone-hosted MCP server.
static SERVICE_HANDLE: Mutex<Option<Arc<Vault>>> = Mutex::new(None);

fn to_jstring(env: &mut JNIEnv, s: String) -> jstring {
    match env.new_string(s) {
        Ok(js) => js.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_secretvault_app_core_NativeBridge_nativeOpen(
    mut env: JNIEnv,
    _class: JClass,
    db_path: JString,
    attachments_dir: JString,
    key_hex: JString,
) -> jstring {
    let result = (|| -> Result<String, jni::errors::Error> {
        let db_path: String = env.get_string(&db_path)?.into();
        let attachments_dir: String = env.get_string(&attachments_dir)?.into();
        let key_hex: String = env.get_string(&key_hex)?.into();
        let mut guard = HANDLE.lock().unwrap_or_else(|e| e.into_inner());
        *guard = None;
        match Vault::open_hex(&db_path, &attachments_dir, &key_hex) {
            Ok(vault) => {
                let info = serde_json::json!({
                    "ok": true,
                    "data": {
                        "version": env!("CARGO_PKG_VERSION"),
                        "db_path": vault.db_path.display().to_string()
                    }
                });
                *guard = Some(Handle {
                    vault: Arc::new(vault),
                });
                Ok(info.to_string())
            }
            Err(e) => Ok(serde_json::json!({"ok": false, "error": e.body()}).to_string()),
        }
    })();
    match result {
        Ok(s) => to_jstring(&mut env, s),
        Err(e) => to_jstring(&mut env, serde_json::json!({"ok": false, "error": {"code": "jni_error", "message": e.to_string()}}).to_string()),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_secretvault_app_core_NativeBridge_nativeCall(
    mut env: JNIEnv,
    _class: JClass,
    op: JString,
    args_json: JString,
) -> jstring {
    let result = (|| -> Result<String, jni::errors::Error> {
        let op: String = env.get_string(&op)?.into();
        let args_json: String = env.get_string(&args_json)?.into();
        let args: serde_json::Value =
            serde_json::from_str(&args_json).unwrap_or(serde_json::json!({}));
        // Clone the Arc and release the handle mutex before dispatch so
        // concurrent operation.status / operation.cancel / service calls are
        // never blocked behind a long-running import, export, search or graph.
        let vault = {
            let guard = HANDLE.lock().unwrap_or_else(|e| e.into_inner());
            match guard.as_ref() {
                Some(handle) => Some(Arc::clone(&handle.vault)),
                None => None,
            }
        };
        let Some(vault) = vault else {
            return Ok(serde_json::json!({"ok": false, "error": {"code": "vault_locked", "message": "vault is not open"}}).to_string());
        };
        Ok(dispatch(&vault, &op, &args).to_string())
    })();
    match result {
        Ok(s) => to_jstring(&mut env, s),
        Err(e) => to_jstring(&mut env, serde_json::json!({"ok": false, "error": {"code": "jni_error", "message": e.to_string()}}).to_string()),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_secretvault_app_core_NativeBridge_nativeClose(
    _env: JNIEnv,
    _class: JClass,
) {
    let mut guard = HANDLE.lock().unwrap_or_else(|e| e.into_inner());
    *guard = None;
}

#[no_mangle]
pub extern "system" fn Java_com_secretvault_app_core_NativeBridge_nativeIsOpen(
    _env: JNIEnv,
    _class: JClass,
) -> jboolean {
    let guard = HANDLE.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_some() {
        1
    } else {
        0
    }
}

#[no_mangle]
pub extern "system" fn Java_com_secretvault_app_core_NativeBridge_nativeVersion(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    to_jstring(&mut env, env!("CARGO_PKG_VERSION").to_string())
}

#[no_mangle]
pub extern "system" fn Java_com_secretvault_app_core_NativeBridge_nativeServiceStart(
    mut env: JNIEnv,
    _class: JClass,
    db_path: JString,
    attachments_dir: JString,
    key_hex: JString,
    port: jint,
    allow_lan: jboolean,
) -> jstring {
    let result = (|| -> Result<String, jni::errors::Error> {
        let db_path: String = env.get_string(&db_path)?.into();
        let attachments_dir: String = env.get_string(&attachments_dir)?.into();
        let key_hex: String = env.get_string(&key_hex)?.into();
        let mut guard = SERVICE_HANDLE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(old) = guard.take() {
            let _ = old.stop_http_server();
        }
        match Vault::open_hex(&db_path, &attachments_dir, &key_hex) {
            Ok(vault) => {
                let vault = Arc::new(vault);
                let args = serde_json::json!({
                    "port": port.max(0) as u16,
                    "lan": allow_lan != 0,
                });
                let response = dispatch(&vault, "mcp.start", &args);
                if response.get("ok").and_then(|v| v.as_bool()) == Some(true) {
                    *guard = Some(vault);
                } else {
                    let _ = vault.stop_http_server();
                }
                Ok(response.to_string())
            }
            Err(e) => Ok(serde_json::json!({"ok": false, "error": e.body()}).to_string()),
        }
    })();
    match result {
        Ok(s) => to_jstring(&mut env, s),
        Err(e) => to_jstring(
            &mut env,
            serde_json::json!({"ok": false, "error": {"code": "jni_error", "message": e.to_string()}}).to_string(),
        ),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_secretvault_app_core_NativeBridge_nativeServiceStatus(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    let vault = {
        let guard = SERVICE_HANDLE.lock().unwrap_or_else(|e| e.into_inner());
        guard.clone()
    };
    let response = match vault {
        Some(vault) => dispatch(&vault, "mcp.status", &serde_json::json!({})),
        None => serde_json::json!({
            "ok": true,
            "data": {
                "running": false,
                "port": 0,
                "endpoint": "",
                "active_clients": 0,
                "mode": "loopback",
                "bind_address": "",
                "lan_enabled": false,
                "note": "Background MCP service is not running."
            }
        }),
    };
    to_jstring(&mut env, response.to_string())
}

#[no_mangle]
pub extern "system" fn Java_com_secretvault_app_core_NativeBridge_nativeServiceStop(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    let vault = {
        let mut guard = SERVICE_HANDLE.lock().unwrap_or_else(|e| e.into_inner());
        guard.take()
    };
    let response = match vault {
        Some(vault) => {
            let stopped = dispatch(&vault, "mcp.stop", &serde_json::json!({}));
            drop(vault);
            stopped
        }
        None => serde_json::json!({
            "ok": true,
            "data": {
                "running": false,
                "port": 0,
                "endpoint": "",
                "active_clients": 0,
                "mode": "loopback",
                "bind_address": "",
                "lan_enabled": false,
                "note": "Background MCP service is not running."
            }
        }),
    };
    to_jstring(&mut env, response.to_string())
}
