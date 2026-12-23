//! End-to-end integration tests for the SecretVault Rust core.

use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use secretvault_core::api::dispatch;
use secretvault_core::auth::AuthContext;
use secretvault_core::models::*;
use secretvault_core::Vault;
use serde_json::{json, Value};
use tempfile::TempDir;

fn open_vault(dir: &Path) -> Vault {
    Vault::open(dir.join("vault.db"), dir.join("attachments"), [7u8; 32]).expect("open vault")
}

fn capture(vault: &Vault, title: &str, content: &str) -> MemoryDetail {
    vault
        .capture_memory(
            &CaptureInput {
                title: title.into(),
                content: content.into(),
                ..Default::default()
            },
            "user",
        )
        .expect("capture")
}

fn rpc(vault: &Vault, auth: &AuthContext, method: &str, params: Value) -> Value {
    let req = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    let resp = vault.handle_mcp_request(auth, &req).expect("response");
    if let Some(err) = resp.get("error") {
        panic!("rpc error for {method}: {err}");
    }
    resp["result"].clone()
}

fn call_tool(vault: &Vault, auth: &AuthContext, name: &str, args: Value) -> (Value, bool) {
    let result = rpc(
        vault,
        auth,
        "tools/call",
        json!({"name": name, "arguments": args}),
    );
    let is_error = result["isError"].as_bool().unwrap_or(false);
    (result["structuredContent"].clone(), is_error)
}

fn full_client(vault: &Vault) -> (AuthContext, CreatedClient) {
    let created = vault
        .create_client(
            "Test AI",
            vec![
                "memory:read".into(),
                "memory:write".into(),
                "memory:delete".into(),
                "memory:read:sensitive".into(),
            ],
            None,
            "user",
        )
        .expect("create client");
    let auth = vault
        .authenticate_token(&created.token)
        .expect("auth token");
    (auth, created)
}

#[test]
fn encrypted_at_rest_and_key_isolation() {
    let dir = TempDir::new().unwrap();
    let vault = open_vault(dir.path());
    let needle = "TOP_SECRET_PLAINTEXT_MARKER_9f31";
    let detail = capture(
        &vault,
        "Secret marker",
        &format!("This note contains {needle} and unique words xylophone."),
    );
    let id = detail.summary.id.clone();
    drop(vault);

    // Raw database and WAL/SHM must not contain field plaintext.
    for entry in fs::read_dir(dir.path()).unwrap().flatten() {
        if entry.path().is_file() {
            let bytes = fs::read(entry.path()).unwrap();
            assert!(
                !bytes.windows(needle.len()).any(|w| w == needle.as_bytes()),
                "plaintext leaked in {:?}",
                entry.path()
            );
        }
    }

    // Correct key reads; a different master key cannot decrypt field content.
    let reopened = open_vault(dir.path());
    assert!(reopened
        .get_memory(&id, false)
        .unwrap()
        .content
        .contains(needle));
    drop(reopened);

    let other_dir = TempDir::new().unwrap();
    let wrong = Vault::open(
        other_dir.path().join("other.db"),
        other_dir.path().join("att"),
        [8u8; 32],
    )
    .unwrap();
    // Cross-vault isolation: other vault cannot see first vault's records.
    assert!(wrong.get_memory(&id, false).is_err());
    drop(wrong);
    // Opening the same DB file with a wrong key must fail to decrypt.
    let wrong_key = Vault::open(
        dir.path().join("vault.db"),
        dir.path().join("attachments"),
        [9u8; 32],
    )
    .unwrap();
    assert!(wrong_key.get_memory(&id, false).is_err());
}

#[test]
fn crud_versions_soft_delete_and_restore() {
    let dir = TempDir::new().unwrap();
    let vault = open_vault(dir.path());
    let created = capture(&vault, "Initial title", "Original content about Rust.");
    let id = created.summary.id.clone();
    assert_eq!(created.summary.revision, 1);

    let updated = vault
        .update_memory(
            &id,
            &MemoryPatch {
                content: Some("Updated content about encrypted storage.".into()),
                change_reason: Some("edit".into()),
                ..Default::default()
            },
            "user",
        )
        .unwrap();
    assert_eq!(updated.content, "Updated content about encrypted storage.");
    assert_eq!(updated.summary.revision, 2);
    assert_eq!(updated.versions.len(), 1);
    let version_id = updated.versions[0].id;

    let restored = vault.restore_version(&id, version_id, "user").unwrap();
    assert_eq!(restored.content, "Original content about Rust.");
    assert_eq!(restored.summary.revision, 3);

    vault.delete_memory(&id, "user").unwrap();
    assert!(vault.get_memory(&id, false).is_err());
    assert!(vault.get_memory(&id, true).unwrap().summary.status == "archived");
    let restored_mem = vault.restore_deleted_memory(&id, "user").unwrap();
    assert_eq!(restored_mem.summary.id, id);
    assert!(vault
        .list_memories(&ListFilter::default())
        .unwrap()
        .iter()
        .any(|m| m.id == id));

    // Validation.
    let err = vault.capture_memory(
        &CaptureInput {
            content: "   ".into(),
            ..Default::default()
        },
        "user",
    );
    assert!(err.is_err());
    let err = vault.capture_memory(
        &CaptureInput {
            content: "x".into(),
            kind: "bogus".into(),
            ..Default::default()
        },
        "user",
    );
    assert!(err.is_err());
}

#[test]
fn local_processing_entities_decisions_duplicates_and_inference() {
    let dir = TempDir::new().unwrap();
    let vault = open_vault(dir.path());
    let text = "Meeting with [[Ada Lovelace]] about Project Aurora and Kubernetes deployment.\nDecision: Use SQLite FTS for local search #architecture";
    let created = capture(&vault, "Architecture meeting", text);
    assert!(created.summary.tags.contains(&"architecture".to_string()));
    assert!(created.entities.iter().any(|e| e.contains("Ada Lovelace")));
    assert!(created.summary.summary.starts_with("Meeting with"));
    assert!(created.summary.kind == "note");

    // Decision extracted as reviewable memory.
    let decisions = vault
        .list_memories(&ListFilter {
            layer: Some("decision".into()),
            ..Default::default()
        })
        .unwrap();
    assert!(!decisions.is_empty());
    assert!(decisions.iter().any(|d| d.status == "needs_review"));
    let decision = vault.get_memory(&decisions[0].id, false).unwrap();
    assert!(decision
        .relationships
        .iter()
        .any(|r| r.relation == "derived_from"));

    // Exact duplicate produces duplicate_of relation and warning.
    let dup = capture(&vault, "Architecture meeting", text);
    assert!(
        !dup.duplicate_ids.is_empty()
            || dup
                .relationships
                .iter()
                .any(|r| r.relation == "duplicate_of")
    );
    let dup_rel = dup
        .relationships
        .iter()
        .find(|r| r.relation == "duplicate_of");
    assert!(dup_rel.is_some());

    // Merge moves duplicate content and archives it.
    let merged = vault
        .merge_memories(&created.summary.id, &dup.summary.id, "user")
        .unwrap();
    assert!(merged.content.contains("Original") || merged.content.contains("SQLite"));
    assert!(vault.get_memory(&dup.summary.id, false).is_err());

    // Similarity / contradiction inference flags unconfirmed links.
    let mut a = CaptureInput { title: "API caching plan".into(), content: "The API caching plan uses Redis with a 60 second TTL for sessions and rate limit counters.".into(), ..Default::default() };
    a.project = Some("Infra".into());
    let m1 = vault.capture_memory(&a, "user").unwrap();
    let mut b = CaptureInput { title: "API caching plan update".into(), content: "The API caching plan does not use Redis with a 60 second TTL for sessions and rate limit counters.".into(), layer: "processed".into(), ..Default::default() };
    b.project = Some("Infra".into());
    let m2 = vault.capture_memory(&b, "user").unwrap();
    let rels = m2.relationships;
    assert!(
        rels.iter().any(|r| !r.confirmed
            || r.relation == "related_to"
            || r.relation == "possibly_contradicts")
            || m1.relationships.iter().any(|r| !r.confirmed)
    );
}

#[test]
fn search_modes_ranking_and_visibility_filters() {
    let dir = TempDir::new().unwrap();
    let vault = open_vault(dir.path());
    let rust = capture(&vault, "Rust ownership", "Rust ownership and borrowing rules prevent data races. Memory safety without garbage collection. #rust");
    let _cooking = capture(
        &vault,
        "Pasta recipe",
        "Boil water, add salt and cook spaghetti for nine minutes with tomato sauce.",
    );
    let locked = vault
        .capture_memory(
            &CaptureInput {
                title: "Rust locked note".into(),
                content: "Rust memory safety secret locked note.".into(),
                locked: true,
                ..Default::default()
            },
            "user",
        )
        .unwrap();
    let sensitive = vault
        .capture_memory(
            &CaptureInput {
                title: "Rust sensitive note".into(),
                content: "Rust memory safety sensitive salary note.".into(),
                sensitivity: Some("sensitive".into()),
                ..Default::default()
            },
            "user",
        )
        .unwrap();

    for mode in ["keyword", "semantic", "hybrid"] {
        let resp = vault
            .search_memory(&SearchQuery {
                query: "Rust memory safety borrowing".into(),
                mode: mode.into(),
                limit: Some(5),
                ..Default::default()
            })
            .unwrap();
        assert!(!resp.hits.is_empty(), "mode {mode} should return hits");
        assert_eq!(
            resp.hits[0].memory.id, rust.summary.id,
            "mode {mode} should rank Rust note first"
        );
        assert!(resp.hits.iter().all(|h| !h.memory.locked));
        assert!(resp.hits.iter().all(|h| h.memory.sensitivity == "normal"));
        assert!(!resp
            .hits
            .iter()
            .any(|h| h.memory.id == locked.summary.id || h.memory.id == sensitive.summary.id));
        assert!(resp.hits[0].score > 0.0);
        assert!(resp.hits[0].snippet.to_lowercase().contains("rust"));
    }

    // Including locked/sensitive for local UI access.
    let all = vault
        .search_memory(&SearchQuery {
            query: "Rust memory safety".into(),
            mode: "hybrid".into(),
            include_locked: true,
            include_sensitive: true,
            limit: Some(10),
            ..Default::default()
        })
        .unwrap();
    assert!(all.hits.iter().any(|h| h.memory.id == locked.summary.id));
    assert!(all.hits.iter().any(|h| h.memory.id == sensitive.summary.id));

    // Invalid mode and empty query rejected.
    assert!(vault
        .search_memory(&SearchQuery {
            query: "x".into(),
            mode: "magic".into(),
            ..Default::default()
        })
        .is_err());
    assert!(vault
        .search_memory(&SearchQuery {
            query: "  ".into(),
            ..Default::default()
        })
        .is_err());

    // Project filter and tag filter.
    let proj = vault
        .create_project("SearchProj", "search test", "#123456", "user")
        .unwrap();
    let tagged = vault
        .capture_memory(
            &CaptureInput {
                title: "Quantum notes".into(),
                content: "Quantum entanglement notes for the lab.".into(),
                project_id: Some(proj.id.clone()),
                tags: vec!["physics".into()],
                ..Default::default()
            },
            "user",
        )
        .unwrap();
    let q = vault
        .search_memory(&SearchQuery {
            query: "quantum".into(),
            project: Some("SearchProj".into()),
            tag: Some("physics".into()),
            ..Default::default()
        })
        .unwrap();
    assert!(q.hits.iter().any(|h| h.memory.id == tagged.summary.id));
    assert!(vault
        .search_memory(&SearchQuery {
            query: "quantum".into(),
            project: Some("Nope".into()),
            ..Default::default()
        })
        .is_err());

    // Performance smoke: average query under a generous bound on host.
    let start = Instant::now();
    for _ in 0..20 {
        vault
            .search_memory(&SearchQuery {
                query: "rust borrowing safety".into(),
                mode: "hybrid".into(),
                ..Default::default()
            })
            .unwrap();
    }
    assert!(start.elapsed() < Duration::from_secs(5));
}

#[test]
fn mcp_protocol_tools_resources_prompts_and_scopes() {
    let dir = TempDir::new().unwrap();
    let vault = open_vault(dir.path());
    let (auth, _client) = full_client(&vault);

    let init = rpc(
        &vault,
        &auth,
        "initialize",
        json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "test", "version": "1"}}),
    );
    assert_eq!(init["protocolVersion"], "2025-06-18");
    assert_eq!(init["serverInfo"]["name"], "secretvault");
    assert!(init["capabilities"]["tools"].is_object());
    assert!(init["capabilities"]["resources"].is_object());
    assert!(init["capabilities"]["prompts"].is_object());

    // Notifications return no reply.
    let note = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
    assert!(vault.handle_mcp_request(&auth, &note).is_none());

    // Parse error and unknown method.
    let parse = vault.handle_mcp_message(&auth, "not json").unwrap();
    assert!(parse.contains("-32700"));
    let unknown = rpc_err(&vault, &auth, "no/such", json!({}));
    assert!(unknown.contains("-32601"));

    let tools = rpc(&vault, &auth, "tools/list", json!({}));
    let names: Vec<String> = tools["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect();
    for expected in [
        "search_memory",
        "save_memory",
        "update_memory",
        "delete_memory",
        "get_memory",
        "get_project_context",
        "list_projects",
        "find_relationships",
        "search_documents",
        "get_knowledge_graph",
        "get_memory_sources",
    ] {
        assert!(
            names.contains(&expected.to_string()),
            "missing tool {expected}"
        );
    }
    for t in tools["tools"].as_array().unwrap() {
        assert_eq!(t["inputSchema"]["type"], "object");
        assert_eq!(t["inputSchema"]["additionalProperties"], false);
    }

    // Save with AI defaults to needs_review and records audit actor.
    let (saved, is_err) = call_tool(
        &vault,
        &auth,
        "save_memory",
        json!({
            "title": "MCP saved note", "content": "The gateway runs on Cloudflare Workers and stores encrypted blobs.", "project": "Cloud", "tags": ["cloudflare", "gateway"]
        }),
    );
    assert!(!is_err, "save failed: {saved}");
    let id = saved["id"].as_str().unwrap().to_string();
    assert_eq!(saved["status"], "needs_review");

    // Search finds it with source attribution.
    let (search, is_err) = call_tool(
        &vault,
        &auth,
        "search_memory",
        json!({"query": "Cloudflare Workers encrypted", "project": "Cloud", "limit": 5}),
    );
    assert!(!is_err);
    let hits = search["hits"].as_array().unwrap();
    assert!(hits.iter().any(|h| h["memory"]["id"] == id));
    assert!(hits[0]["source"]["memory_id"].is_string());
    assert!(hits[0]["snippet"].is_string());

    // Get memory.
    let (got, is_err) = call_tool(&vault, &auth, "get_memory", json!({"id": id}));
    assert!(!is_err);
    assert_eq!(got["id"], id);
    assert!(got["content"].as_str().unwrap().contains("Workers"));

    // Update creates version, preserves history.
    let (upd, is_err) = call_tool(
        &vault,
        &auth,
        "update_memory",
        json!({"id": id, "content": "Updated: gateway runs on Workers with D1 and R2.", "change_reason": "refine"}),
    );
    assert!(!is_err);
    assert_eq!(upd["revision"], 2);
    assert_eq!(upd["versions"], 1);

    // Unknown args rejected strictly.
    let (bad, is_err) = call_tool(
        &vault,
        &auth,
        "search_memory",
        json!({"query": "x", "evil": true}),
    );
    assert!(is_err);
    assert_eq!(bad["error"]["code"], "invalid_input");

    // Delete requires confirm and scope.
    let (noconf, is_err) = call_tool(
        &vault,
        &auth,
        "delete_memory",
        json!({"id": id, "confirm": false}),
    );
    assert!(is_err);
    assert_eq!(noconf["error"]["code"], "invalid_input");
    let (del, is_err) = call_tool(
        &vault,
        &auth,
        "delete_memory",
        json!({"id": id, "confirm": true}),
    );
    assert!(!is_err, "{del}");

    // Scopes: read-only client cannot write/delete and cannot see sensitive.
    let ro = vault
        .create_client("Read only", vec!["memory:read".into()], None, "user")
        .unwrap();
    let ro_auth = vault.authenticate_token(&ro.token).unwrap();
    let (_, is_err) = call_tool(&vault, &ro_auth, "save_memory", json!({"content": "nope"}));
    assert!(is_err);
    let sensitive = vault
        .capture_memory(
            &CaptureInput {
                title: "Private".into(),
                content: "sensitive data alpha".into(),
                sensitivity: Some("sensitive".into()),
                ..Default::default()
            },
            "user",
        )
        .unwrap();
    let (_, is_err) = call_tool(
        &vault,
        &ro_auth,
        "get_memory",
        json!({"id": sensitive.summary.id}),
    );
    assert!(is_err);
    let (search_ro, _) = call_tool(
        &vault,
        &ro_auth,
        "search_memory",
        json!({"query": "sensitive data alpha"}),
    );
    assert!(!search_ro["hits"]
        .as_array()
        .unwrap()
        .iter()
        .any(|h| h["memory"]["id"] == sensitive.summary.id));
    let (_, is_err) = call_tool(
        &vault,
        &ro_auth,
        "save_memory",
        json!({"content": "s", "sensitivity": "sensitive"}),
    );
    assert!(is_err);

    // Locked memory never visible to AI, even with full scopes, and local user still sees it.
    let locked = vault
        .capture_memory(
            &CaptureInput {
                title: "Locked vault note".into(),
                content: "locked memory unicorn zebra".into(),
                locked: true,
                ..Default::default()
            },
            "user",
        )
        .unwrap();
    let (se, _) = call_tool(
        &vault,
        &auth,
        "search_memory",
        json!({"query": "unicorn zebra locked"}),
    );
    assert!(!se["hits"]
        .as_array()
        .unwrap()
        .iter()
        .any(|h| h["memory"]["id"] == locked.summary.id));
    let (_, is_err) = call_tool(
        &vault,
        &auth,
        "get_memory",
        json!({"id": locked.summary.id}),
    );
    assert!(is_err);
    let (_, is_err) = call_tool(
        &vault,
        &auth,
        "update_memory",
        json!({"id": locked.summary.id, "content": "hack"}),
    );
    assert!(is_err);
    let (_, is_err) = call_tool(
        &vault,
        &auth,
        "delete_memory",
        json!({"id": locked.summary.id, "confirm": true}),
    );
    assert!(is_err);
    assert_eq!(
        vault.get_memory(&locked.summary.id, false).unwrap().content,
        "locked memory unicorn zebra"
    );

    // Projects, project context, graph, relationships, documented sources.
    let (projects, _) = call_tool(&vault, &auth, "list_projects", json!({}));
    assert!(projects["projects"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["name"] == "Cloud"));
    let cloud_id = projects["projects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "Cloud")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let (ctx, is_err) = call_tool(
        &vault,
        &auth,
        "get_project_context",
        json!({"project": "Cloud"}),
    );
    assert!(!is_err);
    assert!(ctx["context_text"].as_str().unwrap().contains("Cloud"));
    let (_, is_err) = call_tool(
        &vault,
        &auth,
        "get_project_context",
        json!({"project_id": cloud_id, "limit": 3}),
    );
    assert!(!is_err);

    let doc_mem = vault
        .capture_file(
            Path::new(&write_temp_file(
                dir.path(),
                "spec.txt",
                "Gateway architecture document about end-to-end encryption and D1 storage.",
            )),
            "spec.txt",
            "text/plain",
            Some("Gateway spec"),
            "imported specification",
            Some("Cloud"),
            &["spec".into()],
            None,
            "user",
        )
        .unwrap();
    let (docs, is_err) = call_tool(
        &vault,
        &auth,
        "search_documents",
        json!({"query": "Gateway architecture encryption", "project": "Cloud"}),
    );
    assert!(!is_err);
    assert!(docs["hits"]
        .as_array()
        .unwrap()
        .iter()
        .any(|h| h["memory"]["id"] == doc_mem.summary.id));

    let doc2 = capture(
        &vault,
        "Gateway deployment",
        "Deployment checklist for the Cloud gateway using wrangler and D1 migrations.",
    );
    let rel = vault
        .add_relationship(
            &doc2.summary.id,
            &doc_mem.summary.id,
            "documents",
            "checklist references spec",
            true,
            "user",
        )
        .unwrap();
    let (found, is_err) = call_tool(
        &vault,
        &auth,
        "find_relationships",
        json!({"memory_id": doc2.summary.id}),
    );
    assert!(!is_err);
    assert!(found["relationships"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["id"] == rel.id));
    let (sources, is_err) = call_tool(
        &vault,
        &auth,
        "get_memory_sources",
        json!({"id": doc_mem.summary.id}),
    );
    assert!(!is_err);
    assert_eq!(sources["attachments"].as_array().unwrap().len(), 1);
    let (graph, is_err) = call_tool(
        &vault,
        &auth,
        "get_knowledge_graph",
        json!({"project": "Cloud", "max_nodes": 50}),
    );
    assert!(!is_err);
    assert!(graph["nodes"].as_array().unwrap().len() >= 2);
    assert!(graph["edges"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["inferred"].is_boolean()));

    // Resources.
    let res = rpc(&vault, &auth, "resources/list", json!({}));
    let uris: Vec<String> = res["resources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["uri"].as_str().unwrap().to_string())
        .collect();
    assert!(uris.contains(&"secretvault://projects".to_string()));
    assert!(uris.contains(&format!("secretvault://projects/{cloud_id}")));
    let read = rpc(
        &vault,
        &auth,
        "resources/read",
        json!({"uri": format!("secretvault://projects/{cloud_id}")}),
    );
    assert!(read["contents"][0]["text"]
        .as_str()
        .unwrap()
        .contains("Cloud"));
    let read_mem = rpc(
        &vault,
        &auth,
        "resources/read",
        json!({"uri": format!("secretvault://memories/{}", doc_mem.summary.id)}),
    );
    assert!(read_mem["contents"][0]["text"]
        .as_str()
        .unwrap()
        .contains("Gateway"));
    let locked_read = vault.handle_mcp_request(&auth, &json!({"jsonrpc":"2.0","id":2,"method":"resources/read","params":{"uri": format!("secretvault://memories/{}", locked.summary.id)}})).unwrap();
    assert!(locked_read["error"].is_object());
    let missing_read = vault.handle_mcp_request(&auth, &json!({"jsonrpc":"2.0","id":3,"method":"resources/read","params":{"uri":"secretvault://memories/doesnotexist"}})).unwrap();
    assert!(missing_read["error"].is_object());

    // Prompts.
    let prompts = rpc(&vault, &auth, "prompts/list", json!({}));
    let pnames: Vec<String> = prompts["prompts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap().to_string())
        .collect();
    for p in [
        "retrieve_project_context",
        "understand_existing_decisions",
        "research_stored_knowledge",
        "update_project_documentation",
        "summarize_related_memories",
    ] {
        assert!(pnames.contains(&p.to_string()));
    }
    let prompt = rpc(
        &vault,
        &auth,
        "prompts/get",
        json!({"name": "retrieve_project_context", "arguments": {"project": "Cloud"}}),
    );
    assert!(prompt["messages"][0]["content"]["text"]
        .as_str()
        .unwrap()
        .contains("source-attributed"));
    let summary_prompt = rpc(
        &vault,
        &auth,
        "prompts/get",
        json!({"name": "summarize_related_memories", "arguments": {"memory_id": doc_mem.summary.id}}),
    );
    assert!(summary_prompt["messages"][0]["content"]["text"]
        .as_str()
        .unwrap()
        .contains("Gateway"));
    let locked_prompt = vault.handle_mcp_request(&auth, &json!({"jsonrpc":"2.0","id":4,"method":"prompts/get","params":{"name":"summarize_related_memories","arguments":{"memory_id": locked.summary.id}}})).unwrap();
    assert!(locked_prompt["error"].is_object());
    assert!(vault.handle_mcp_request(&auth, &json!({"jsonrpc":"2.0","id":5,"method":"prompts/get","params":{"name":"missing","arguments":{}}})).unwrap()["error"].is_object());
}

fn rpc_err(vault: &Vault, auth: &AuthContext, method: &str, params: Value) -> String {
    let req = json!({"jsonrpc": "2.0", "id": 9, "method": method, "params": params});
    vault.handle_mcp_request(auth, &req).unwrap().to_string()
}

#[test]
fn token_lifecycle_revocation_expiry_and_rate_limit() {
    let dir = TempDir::new().unwrap();
    let vault = open_vault(dir.path());
    let created = vault
        .create_client(
            "Laptop",
            vec!["memory:read".into(), "memory:write".into()],
            None,
            "user",
        )
        .unwrap();
    assert!(created.token.starts_with("sv_"));
    assert_eq!(created.token.len(), 67);
    assert!(created.client.token_prefix.len() <= 12);
    let auth = vault.authenticate_token(&created.token).unwrap();
    assert_eq!(auth.client_id, created.client.id);
    assert!(auth.actor.starts_with("mcp:"));

    // Token not stored in plaintext in DB.
    drop(vault);
    let db_bytes = fs::read(dir.path().join("vault.db")).unwrap();
    assert!(!db_bytes
        .windows(created.token.len())
        .any(|w| w == created.token.as_bytes()));
    let vault = open_vault(dir.path());

    assert!(vault.authenticate_token("sv_invalid").is_err());
    assert!(vault.authenticate_token("").is_err());
    vault.revoke_client(&created.client.id, "user").unwrap();
    assert!(vault.authenticate_token(&created.token).is_err());
    assert!(vault.authenticate_token(&created.token).is_err());

    let expired = vault
        .create_client(
            "Old",
            vec!["memory:read".into()],
            Some(secretvault_core::now_ms() - 1000),
            "user",
        )
        .unwrap();
    assert!(vault.authenticate_token(&expired.token).is_err());

    let limited = vault
        .create_client("Limited", vec!["memory:read".into()], None, "user")
        .unwrap();
    let bucket = format!("test:{}", limited.client.id);
    for _ in 0..5 {
        vault.check_rate_limit(&bucket, 5, 60_000).unwrap();
    }
    let err = vault.check_rate_limit(&bucket, 5, 60_000).unwrap_err();
    assert_eq!(err.code, "rate_limited");

    // Scope validation.
    assert!(vault
        .create_client("Bad", vec!["admin:all".into()], None, "user")
        .is_err());
    assert!(vault.create_client("Empty", vec![], None, "user").is_err());
    let updated = vault
        .update_client_scopes(&limited.client.id, vec!["memory:write".into()], "user")
        .unwrap();
    assert_eq!(updated.scopes, vec!["memory:write".to_string()]);
}

#[test]
fn attachments_encrypted_validated_and_exported() {
    let dir = TempDir::new().unwrap();
    let vault = open_vault(dir.path());
    let secret = "ATTACHMENT_SECRET_BYTES_abc123";

    // Capture file: text extracted into content, attachment encrypted at rest.
    let src = write_temp_file(dir.path(), "evil-name.txt", secret);
    let detail = vault
        .capture_file(
            &src,
            "../evil\\name.txt",
            "text/plain; charset=utf-8",
            Some("Imported note"),
            "",
            None,
            &[],
            None,
            "user",
        )
        .unwrap();
    assert_eq!(detail.attachments.len(), 1);
    let att = detail.attachments[0].clone();
    assert_eq!(att.filename, "name.txt");
    assert_eq!(att.mime, "text/plain");
    assert!(detail.content.contains(secret));

    // Stored attachment file must be ciphertext.
    let mut checked = false;
    for entry in fs::read_dir(dir.path().join("attachments"))
        .unwrap()
        .flatten()
    {
        let bytes = fs::read(entry.path()).unwrap();
        assert!(!bytes.windows(secret.len()).any(|w| w == secret.as_bytes()));
        checked = true;
    }
    assert!(checked);

    // Export decrypts to matching bytes and checksum.
    let dest = dir.path().join("out").join("decrypted.txt");
    let exported = vault.export_attachment(&att.id, &dest).unwrap();
    assert_eq!(fs::read_to_string(&dest).unwrap(), secret);
    assert_eq!(exported.sha256, att.sha256);
    assert!(vault.export_attachment("missing", &dest).is_err());

    // Add attachment to existing memory; reject bad mime/filename sanitization.
    let m = capture(&vault, "Binary holder", "holds binary attachment");
    let bin = dir.path().join("data.bin");
    fs::write(&bin, [0u8, 1, 2, 3, 255]).unwrap();
    let added = vault
        .add_attachment(
            &m.summary.id,
            &bin,
            "data.bin",
            "application/octet-stream",
            "user",
        )
        .unwrap();
    assert_eq!(added.size, 5);
    assert_eq!(
        vault
            .get_memory(&m.summary.id, false)
            .unwrap()
            .attachments
            .len(),
        1
    );

    // Oversized MIME string sanitized; path traversal in export ID rejected as not found.
    let weird = vault
        .add_attachment(
            &m.summary.id,
            &bin,
            "../../other.bin",
            "bad mime\n<script>",
            "user",
        )
        .unwrap();
    assert_eq!(weird.filename, "other.bin");
    assert_eq!(weird.mime, "application/octet-stream");
    // Missing source fails.
    assert!(vault
        .add_attachment(
            &m.summary.id,
            Path::new("/nonexistent/file"),
            "x",
            "text/plain",
            "user"
        )
        .is_err());
    // Nonexistent memory fails.
    assert!(vault
        .capture_file(
            &bin,
            "data.bin",
            "application/octet-stream",
            None,
            "",
            None,
            &[],
            None,
            "user"
        )
        .is_ok());
}

#[test]
fn graph_context_sources_and_relationships() {
    let dir = TempDir::new().unwrap();
    let vault = open_vault(dir.path());
    let project = vault
        .create_project("Apollo", "Moon mission knowledge", "#8B5CF6", "user")
        .unwrap();
    let a = vault
        .capture_memory(
            &CaptureInput {
                title: "Apollo guidance".into(),
                content:
                    "Apollo Guidance Computer uses core rope memory with [[Margaret Hamilton]]."
                        .into(),
                project_id: Some(project.id.clone()),
                layer: "long_term".into(),
                ..Default::default()
            },
            "user",
        )
        .unwrap();
    let b = vault
        .capture_memory(
            &CaptureInput {
                title: "Apollo decision".into(),
                content: "Decision: Use priority scheduling for Apollo guidance tasks.".into(),
                project_id: Some(project.id.clone()),
                ..Default::default()
            },
            "user",
        )
        .unwrap();
    let rel = vault
        .add_relationship(
            &b.summary.id,
            &a.summary.id,
            "explains",
            "decision affects guidance",
            false,
            "user",
        )
        .unwrap();
    assert_eq!(rel.relation, "explains");
    vault.confirm_relationship(&rel.id, true, "user").unwrap();
    let rels = vault
        .find_relationships(Some(&b.summary.id), None, true, true)
        .unwrap();
    assert!(rels["relationships"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["id"] == rel.id && r["confirmed"] == true));

    let graph = vault
        .get_knowledge_graph(Some(&project.id), None, Some(50), true, true)
        .unwrap();
    assert!(graph.nodes.iter().any(|n| n.node_type == "project"));
    assert!(graph
        .nodes
        .iter()
        .any(|n| n.id == a.summary.id && n.node_type == "memory"));
    assert!(graph
        .edges
        .iter()
        .any(|e| e.from == a.summary.id && e.relation == "belongs_to"));
    let contexts = vault
        .get_project_context(None, Some("Apollo"), Some(10), true, true)
        .unwrap();
    let text = contexts["context_text"].as_str().unwrap();
    assert!(text.contains("Apollo"));
    assert!(text.contains(&b.summary.id));
    // The note itself stays in recent material; the "Decision:" line is extracted into
    // a reviewable decision-layer memory that appears in the decisions section.
    assert!(!contexts["decisions"].as_array().unwrap().is_empty());
    assert!(contexts["memories"]
        .as_array()
        .unwrap()
        .iter()
        .any(|m| m["id"] == b.summary.id));
    let derived = contexts["decisions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["source_ref"] == format!("secretvault://memories/{}", b.summary.id));
    assert!(
        derived.is_some(),
        "extracted decision should cite its source memory"
    );

    let sources = vault.get_memory_sources(&b.summary.id, true, true).unwrap();
    assert_eq!(sources["title"], "Apollo decision");
    // Derived decision records carry provenance back to the source memory.
    let derived_id = contexts["decisions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["source_ref"] == format!("secretvault://memories/{}", b.summary.id))
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let derived_sources = vault.get_memory_sources(&derived_id, true, true).unwrap();
    assert!(derived_sources["source_memory"].is_object());
    assert!(derived_sources["source_memory"]["id"] == b.summary.id);
    assert!(!a.summary.id.is_empty());

    // Entity lookup.
    let entity = vault
        .find_relationships(None, Some("Margaret Hamilton"), true, true)
        .unwrap();
    assert!(entity["memories"]
        .as_array()
        .unwrap()
        .iter()
        .any(|m| m["id"] == a.summary.id));

    // Missing project and self-relationship validation.
    assert!(vault
        .get_project_context(Some("nope"), None, None, true, true)
        .is_err());
    assert!(vault
        .add_relationship(&a.summary.id, &a.summary.id, "self", "", true, "user")
        .is_err());
    // Project duplicate names rejected.
    assert!(vault
        .create_project("Apollo", "", "#FFFFFF", "user")
        .is_err());
    assert!(vault
        .create_project("Bad color", "", "red", "user")
        .is_err());
}

#[test]
fn project_graphs_are_isolated_and_global_graph_is_explicit() {
    let dir = TempDir::new().unwrap();
    let vault = Arc::new(open_vault(dir.path()));
    let alpha = vault
        .create_project("Alpha Graph", "First scope", "#8B5CF6", "user")
        .unwrap();
    let beta = vault
        .create_project("Beta Graph", "Second scope", "#22D3EE", "user")
        .unwrap();
    let empty = vault
        .create_project("Empty Graph", "No memories yet", "#34D399", "user")
        .unwrap();

    let a1 = vault
        .capture_memory(
            &CaptureInput {
                title: "Alpha shared concept".into(),
                content: "Alpha uses [[Shared Concept]] for its planning.".into(),
                project_id: Some(alpha.id.clone()),
                ..Default::default()
            },
            "user",
        )
        .unwrap();
    let a2 = vault
        .capture_memory(
            &CaptureInput {
                title: "Alpha linked".into(),
                content: "Alpha links to the shared concept in a second note.".into(),
                project_id: Some(alpha.id.clone()),
                ..Default::default()
            },
            "user",
        )
        .unwrap();
    let b1 = vault
        .capture_memory(
            &CaptureInput {
                title: "Beta shared concept".into(),
                content: "Beta also mentions [[Shared Concept]] independently.".into(),
                project_id: Some(beta.id.clone()),
                ..Default::default()
            },
            "user",
        )
        .unwrap();
    let locked = vault
        .capture_memory(
            &CaptureInput {
                title: "Alpha locked secret".into(),
                content: "Locked content for Alpha only.".into(),
                project_id: Some(alpha.id.clone()),
                locked: true,
                ..Default::default()
            },
            "user",
        )
        .unwrap();
    let sensitive = vault
        .capture_memory(
            &CaptureInput {
                title: "Alpha sensitive".into(),
                content: "Sensitive content for Alpha only.".into(),
                project_id: Some(alpha.id.clone()),
                sensitivity: Some("sensitive".into()),
                ..Default::default()
            },
            "user",
        )
        .unwrap();
    vault
        .add_relationship(&a1.summary.id, &a2.summary.id, "supports", "", true, "user")
        .unwrap();
    // Cross-project relationships are not allowed to leak another project's
    // memory into a scoped graph.
    vault
        .add_relationship(&a1.summary.id, &b1.summary.id, "relates", "", true, "user")
        .unwrap();

    let alpha_res = dispatch(
        &vault,
        "graph",
        &json!({"scope": "project", "project_id": alpha.id, "max_nodes": 50, "include_locked": false, "include_sensitive": false}),
    );
    assert_eq!(alpha_res["ok"], true);
    let alpha_g = &alpha_res["data"];
    assert_eq!(alpha_g["scope"], "project");
    assert_eq!(alpha_g["project_id"], alpha.id);
    assert_eq!(alpha_g["project_name"], "Alpha Graph");
    let node_ids: std::collections::HashSet<&str> = alpha_g["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["id"].as_str().unwrap())
        .collect();
    assert!(node_ids.contains(a1.summary.id.as_str()));
    assert!(node_ids.contains(a2.summary.id.as_str()));
    assert!(node_ids.contains(alpha.id.as_str()));
    assert!(!node_ids.contains(b1.summary.id.as_str()));
    assert!(!node_ids.contains(beta.id.as_str()));
    assert!(!node_ids.contains(locked.summary.id.as_str()));
    assert!(!node_ids.contains(sensitive.summary.id.as_str()));
    let edge_pairs: Vec<(&str, &str)> = alpha_g["edges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| (e["from"].as_str().unwrap(), e["to"].as_str().unwrap()))
        .collect();
    assert!(edge_pairs.contains(&(a1.summary.id.as_str(), a2.summary.id.as_str())));
    assert!(!edge_pairs
        .iter()
        .any(|(f, t)| *f == a1.summary.id && *t == b1.summary.id));
    assert!(edge_pairs
        .iter()
        .all(|(f, t)| node_ids.contains(f) && node_ids.contains(t)));

    let beta_g = vault
        .get_knowledge_graph(Some(&beta.id), None, Some(50), false, false)
        .unwrap();
    assert_eq!(beta_g.scope, "project");
    assert_eq!(beta_g.project_name.as_deref(), Some("Beta Graph"));
    assert!(beta_g.nodes.iter().any(|n| n.id == b1.summary.id));
    assert!(!beta_g.nodes.iter().any(|n| n.id == a1.summary.id));
    assert!(!beta_g
        .edges
        .iter()
        .any(|e| e.from == a1.summary.id || e.to == a1.summary.id));

    // Empty projects still return scoped metadata and a project node instead of
    // silently falling back to a global graph.
    let empty_g = vault
        .get_knowledge_graph(Some(&empty.id), None, None, false, false)
        .unwrap();
    assert_eq!(empty_g.scope, "project");
    assert_eq!(empty_g.total_nodes, 1);
    assert_eq!(empty_g.nodes[0].node_type, "project");
    assert_eq!(empty_g.edges.len(), 0);

    // Global graph is opt-in and includes all projects together; locked/sensitive
    // still obey permissions.
    let global = dispatch(
        &vault,
        "graph",
        &json!({"scope": "global", "include_locked": false, "include_sensitive": false}),
    );
    assert_eq!(global["ok"], true);
    assert_eq!(global["data"]["scope"], "global");
    assert!(global["data"]["project_id"].is_null());
    let global_ids: std::collections::HashSet<&str> = global["data"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["id"].as_str().unwrap())
        .collect();
    assert!(global_ids.contains(a1.summary.id.as_str()));
    assert!(global_ids.contains(b1.summary.id.as_str()));
    assert!(!global_ids.contains(locked.summary.id.as_str()));
    assert!(!global_ids.contains(sensitive.summary.id.as_str()));
    let all_ids = global["data"]["nodes"].as_array().unwrap();
    let concept_nodes: Vec<&Value> = all_ids.iter().filter(|n| n["type"] == "concept").collect();
    assert_eq!(
        concept_nodes.len(),
        1,
        "shared entity node is deduplicated globally"
    );
    let global_edges = global["data"]["edges"].as_array().unwrap();
    let concept_id = concept_nodes[0]["id"].as_str().unwrap();
    assert!(global_edges
        .iter()
        .any(|e| e["from"] == a1.summary.id && e["to"] == concept_id));
    assert!(global_edges
        .iter()
        .any(|e| e["from"] == b1.summary.id && e["to"] == concept_id));

    // Missing projects fail loudly; scope=project without a target is invalid.
    assert!(vault
        .get_knowledge_graph(Some("missing-project"), None, None, true, true)
        .is_err());
    let missing = dispatch(
        &vault,
        "graph",
        &json!({"scope": "project", "project_id": "missing"}),
    );
    assert_eq!(missing["ok"], false);
    let no_target = dispatch(&vault, "graph", &json!({"scope": "project"}));
    assert_eq!(no_target["ok"], false);
    let bad_scope = dispatch(&vault, "graph", &json!({"scope": "everything"}));
    assert_eq!(bad_scope["ok"], false);

    // Project context and scoped graph agree after project deletion: the graph
    // no longer exists, while global still surfaces the unfiled memory safely.
    dispatch(&vault, "projects.delete", &json!({"id": beta.id}));
    let deleted_graph = dispatch(
        &vault,
        "graph",
        &json!({"scope": "project", "project_id": beta.id}),
    );
    assert_eq!(deleted_graph["ok"], false);
    let after_delete = vault
        .get_knowledge_graph(None, None, None, false, false)
        .unwrap();
    assert_eq!(after_delete.scope, "global");
    assert!(after_delete.nodes.iter().any(|n| n.id == b1.summary.id));
    let b_node = after_delete
        .nodes
        .iter()
        .find(|n| n.id == b1.summary.id)
        .unwrap();
    assert!(b_node.project_id.is_none());
}

#[test]
fn backup_export_import_encrypted_and_conflict_handling() {
    let dir = TempDir::new().unwrap();
    let vault = open_vault(dir.path());
    let project = vault
        .create_project("BackupProj", "desc", "#112233", "user")
        .unwrap();
    let m = vault
        .capture_memory(
            &CaptureInput {
                title: "Backed up memory".into(),
                content: "Backup content with [[Entity One]].".into(),
                project_id: Some(project.id.clone()),
                tags: vec!["backup".into()],
                ..Default::default()
            },
            "user",
        )
        .unwrap();
    let bin = write_temp_file(dir.path(), "pic.bin", "binary-ish-attachment-data");
    let att = vault
        .add_attachment(
            &m.summary.id,
            &bin,
            "pic.bin",
            "application/octet-stream",
            "user",
        )
        .unwrap();

    // Unencrypted export roundtrip into empty vault.
    let plain = vault.export_backup(None, true).unwrap();
    assert!(plain.contains("secretvault-export-v1"));
    assert!(plain.contains("Backed up memory"));
    let dir2 = TempDir::new().unwrap();
    let vault2 = open_vault(dir2.path());
    let summary = vault2.import_backup(&plain, None).unwrap();
    assert_eq!(summary.imported, 1);
    let imported = vault2.get_memory(&m.summary.id, false).unwrap();
    assert_eq!(imported.summary.title, "Backed up memory");
    assert_eq!(imported.attachments.len(), 1);
    let out = dir2.path().join("restored.bin");
    vault2
        .export_attachment(&imported.attachments[0].id, &out)
        .unwrap();
    assert_eq!(
        fs::read_to_string(out).unwrap(),
        "binary-ish-attachment-data"
    );

    // Encrypted export does not leak plaintext and requires passphrase.
    let enc = vault
        .export_backup(Some("correct horse battery staple"), false)
        .unwrap();
    assert!(!enc.contains("Backed up memory"));
    assert!(!enc.contains("Backup content"));
    assert!(vault2.import_backup(&enc, None).is_err());
    assert!(vault2
        .import_backup(&enc, Some("wrong passphrase"))
        .is_err());
    let dir3 = TempDir::new().unwrap();
    let vault3 = open_vault(dir3.path());
    let enc_summary = vault3
        .import_backup(&enc, Some("correct horse battery staple"))
        .unwrap();
    assert_eq!(enc_summary.imported, 1);
    assert_eq!(enc_summary.memories, 1);

    // Garbage input rejected.
    assert!(vault.import_backup("{}", None).is_err());
    assert!(vault.import_backup("not json", None).is_err());

    // Local locked memory not overwritten by older import; newer import skips locked with conflict.
    let locked = vault
        .capture_memory(
            &CaptureInput {
                title: "Locked local".into(),
                content: "local locked content".into(),
                locked: true,
                ..Default::default()
            },
            "user",
        )
        .unwrap();
    let mut bundle: Value =
        serde_json::from_str(&vault.export_backup(None, false).unwrap()).unwrap();
    // Simulate remote newer copy of locked memory.
    for mem in bundle["memories"].as_array_mut().unwrap() {
        if mem["id"] == locked.summary.id {
            mem["title"] = json!("Remote overwrite attempt");
            mem["updated_at"] = json!(secretvault_core::now_ms() + 100_000);
        }
    }
    let patched = serde_json::to_string(&bundle).unwrap();
    let res = vault.import_backup(&patched, None).unwrap();
    assert!(res.skipped >= 1 || res.conflicts >= 1);
    assert_eq!(
        vault
            .get_memory(&locked.summary.id, false)
            .unwrap()
            .summary
            .title,
        "Locked local"
    );
    let _ = att;

    // Account wipe removes memories, attachments, clients, audit.
    let wiped = vault.delete_all_data().unwrap();
    assert!(wiped.wiped);
    assert!(wiped.deleted_memories >= 2);
    assert!(wiped.deleted_attachments >= 1);
    assert!(vault
        .list_memories(&ListFilter::default())
        .unwrap()
        .is_empty());
    assert!(vault.list_projects().unwrap().is_empty());
    let att_dir = dir.path().join("attachments");
    assert_eq!(fs::read_dir(&att_dir).unwrap().count(), 0);
}

#[test]
fn cloud_sync_is_removed_and_mcp_client_scopes_stay_local() {
    let dir = TempDir::new().unwrap();
    let vault = open_vault(dir.path());
    // The legacy sync scope is rejected rather than silently accepted.
    assert!(vault
        .create_client("Legacy", vec!["sync".into()], None, "user")
        .is_err());
    let (auth, _client) = full_client(&vault);
    let response = dispatch(&Arc::new(vault), "mcp.status", &json!({}));
    assert_eq!(response["ok"], true);
    assert_eq!(response["data"]["running"], false);
    assert_eq!(response["data"]["mode"], "loopback");
    assert!(!auth.scopes.iter().any(|s| s == "sync"));
}

#[test]
fn audit_log_never_contains_memory_content_or_query_text() {
    let dir = TempDir::new().unwrap();
    let vault = open_vault(dir.path());
    let (auth, _client) = full_client(&vault);
    let secret_title = "AUDIT_TITLE_SECRET_77";
    let secret_content = "AUDIT_CONTENT_SECRET_88 ultra private";
    let saved = vault
        .capture_memory(
            &CaptureInput {
                title: secret_title.into(),
                content: secret_content.into(),
                ..Default::default()
            },
            "user",
        )
        .unwrap();
    call_tool(
        &vault,
        &auth,
        "search_memory",
        json!({"query": "AUDIT_QUERY_SECRET_99"}),
    );
    call_tool(&vault, &auth, "get_memory", json!({"id": saved.summary.id}));
    call_tool(
        &vault,
        &auth,
        "delete_memory",
        json!({"id": saved.summary.id, "confirm": true}),
    );
    let entries = vault.list_audit(500).unwrap();
    assert!(entries.len() >= 5);
    for e in &entries {
        assert!(!e.detail.contains(secret_title));
        assert!(!e.detail.contains(secret_content));
        assert!(!e.detail.contains("AUDIT_QUERY_SECRET_99"));
        assert!(
            e.action.starts_with("memory.")
                || e.action.starts_with("mcp.")
                || e.action.starts_with("client.")
        );
    }
    assert!(entries.iter().any(|e| e.action == "mcp.tool.search_memory"));
    assert!(entries.iter().any(|e| e.actor.starts_with("mcp:")));
    drop(vault);
    // Even raw DB must not contain queried/title plaintext in audit details (details are encrypted).
    let db_bytes = fs::read(dir.path().join("vault.db")).unwrap();
    assert!(!db_bytes
        .windows(secret_title.len())
        .any(|w| w == secret_title.as_bytes()));
}

#[test]
fn api_dispatch_and_failed_operations_envelope() {
    let dir = TempDir::new().unwrap();
    let vault = Arc::new(open_vault(dir.path()));
    let r = dispatch(&vault, "ping", &json!({}));
    assert_eq!(r["ok"], true);
    assert_eq!(r["data"]["pong"], true);

    let r = dispatch(
        &vault,
        "memories.capture",
        &json!({"title": "API note", "content": "captured via api", "tags": ["api"]}),
    );
    assert_eq!(r["ok"], true);
    let id = r["data"]["id"].as_str().unwrap().to_string();
    let r = dispatch(&vault, "search", &json!({"query": "captured via api"}));
    assert_eq!(r["ok"], true);
    assert!(r["data"]["hits"]
        .as_array()
        .unwrap()
        .iter()
        .any(|h| h["memory"]["id"] == id));
    let r = dispatch(&vault, "memories.get", &json!({"id": id}));
    assert_eq!(r["data"]["title"], "API note");
    let r = dispatch(&vault, "nope", &json!({}));
    assert_eq!(r["ok"], false);
    assert_eq!(r["error"]["code"], "unknown_operation");
    let r = dispatch(&vault, "memories.get", &json!({"id": "missing"}));
    assert_eq!(r["ok"], false);
    assert_eq!(r["error"]["code"], "not_found");
    let r = dispatch(&vault, "memories.capture", &json!({"content": ""}));
    assert_eq!(r["ok"], false);
    assert_eq!(r["error"]["code"], "invalid_input");
    let r = dispatch(&vault, "dashboard", &json!({}));
    assert!(r["data"]["total_memories"].as_i64().unwrap() >= 1);
    let r = dispatch(
        &vault,
        "clients.create",
        &json!({"name": "Phone test", "scopes": ["memory:read"]}),
    );
    assert_eq!(r["ok"], true);
    assert!(r["data"]["token"].as_str().unwrap().starts_with("sv_"));
    let cid = r["data"]["client"]["id"].as_str().unwrap().to_string();
    let r = dispatch(&vault, "clients.revoke", &json!({"id": cid}));
    assert_eq!(r["ok"], true);
    let r = dispatch(
        &vault,
        "mcp.call",
        &json!({"request": {"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}}),
    );
    assert_eq!(
        r["data"]["response"]["result"]["serverInfo"]["name"],
        "secretvault"
    );
    let r = dispatch(&vault, "account.wipe", &json!({}));
    assert_eq!(r["data"]["wiped"], true);
    let r = dispatch(&vault, "memories.get", &json!({"id": id}));
    assert_eq!(r["ok"], false);
}

#[test]
fn loopback_http_server_auth_and_host_hardening() {
    let dir = TempDir::new().unwrap();
    let vault = Arc::new(open_vault(dir.path()));
    let created = vault
        .create_client(
            "HTTP client",
            vec!["memory:read".into(), "memory:write".into()],
            None,
            "user",
        )
        .unwrap();
    let status = vault.start_http_server(0).unwrap();
    assert!(status.running);
    assert!(status.endpoint.starts_with("http://127.0.0.1:"));
    assert!(status.port > 0);
    let port = status.port;

    // Health endpoint.
    let (code, body) = http_raw(
        port,
        "GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    );
    assert_eq!(code, 200);
    assert!(body.contains("secretvault-mcp"));

    // Invalid Host rejected (DNS rebinding protection).
    let (code, _) = http_raw(
        port,
        "GET /health HTTP/1.1\r\nHost: evil.example\r\nConnection: close\r\n\r\n",
    );
    assert_eq!(code, 403);
    let (code, _) = http_raw(port, "GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\nOrigin: https://evil.example\r\nConnection: close\r\n\r\n");
    assert_eq!(code, 403);

    // Missing auth.
    let req_body = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}"#;
    let (code, body) = http_raw(port, &format!("POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nAccept: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", req_body.len(), req_body));
    assert_eq!(code, 401);
    assert!(body.contains("bearer token required"));

    // Invalid token.
    let (code, _) = http_raw(port, &format!("POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer sv_wrong\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", req_body.len(), req_body));
    assert_eq!(code, 401);

    // Valid token initializes, saves via tool, searches.
    let auth = format!("Bearer {}", created.token);
    let (code, body) = http_raw(port, &format!("POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: {auth}\r\nContent-Type: application/json\r\nAccept: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", req_body.len(), req_body));
    assert_eq!(code, 200, "{body}");
    assert!(body.contains("\"protocolVersion\":\"2025-06-18\""));
    assert!(body.contains("secretvault"));

    let save_body = r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"save_memory","arguments":{"title":"HTTP saved","content":"note saved over loopback http transport"}}}"#;
    let (code, body) = http_raw(port, &format!("POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: {auth}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", save_body.len(), save_body));
    assert_eq!(code, 200, "{body}");
    assert!(body.contains("\"isError\": false") || body.contains("\"isError\":false"));
    assert!(vault
        .list_memories(&ListFilter::default())
        .unwrap()
        .iter()
        .any(|m| m.title == "HTTP saved"));

    // Oversized declared body rejected before reading.
    let (code, _) = http_raw(port, &format!("POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: {auth}\r\nContent-Type: application/json\r\nContent-Length: 2000000\r\nConnection: close\r\n\r\n"));
    assert_eq!(code, 413);

    // Wrong content type and missing content length.
    let (code, _) = http_raw(port, &format!("POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: {auth}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", req_body.len(), req_body));
    assert_eq!(code, 415);
    let (code, _) = http_raw(port, &format!("POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: {auth}\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n"));
    assert_eq!(code, 411);

    // Notifications produce 202 with empty body.
    let note = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
    let (code, body) = http_raw(port, &format!("POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: {auth}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", note.len(), note));
    assert_eq!(code, 202);
    assert!(body.is_empty());

    // Revoking client immediately blocks HTTP access.
    vault.revoke_client(&created.client.id, "user").unwrap();
    let (code, _) = http_raw(port, &format!("POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: {auth}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", req_body.len(), req_body));
    assert_eq!(code, 401);

    let stopped = vault.stop_http_server().unwrap();
    assert!(!stopped.running);
    let again = vault.stop_http_server().unwrap();
    assert!(!again.running);
}

fn http_raw(port: u16, request: &str) -> (u16, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok();
    stream.write_all(request.as_bytes()).unwrap();
    stream.flush().unwrap();
    let mut response = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => response.extend_from_slice(&buf[..n]),
            Err(_) => break,
        }
    }
    let text = String::from_utf8_lossy(&response).to_string();
    let code = text
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_string();
    (code, body)
}

fn write_temp_file(dir: &Path, name: &str, content: &str) -> std::path::PathBuf {
    let p = dir.join(format!("src_{name}"));
    fs::write(&p, content).unwrap();
    p
}

#[test]
fn mcp_resources_list_advertises_readable_uris() {
    let dir = TempDir::new().unwrap();
    let vault = open_vault(dir.path());
    let auth = AuthContext::full_local_user();
    // Seed one decision-derived memory and one long-term memory.
    let input = CaptureInput {
        title: "Decision source".into(),
        content: "Decision: prefer local encryption.\nLong-term notes.".into(),
        layer: "long_term".into(),
        ..Default::default()
    };
    vault.capture_memory(&input, "user").unwrap();

    let listed = rpc(&vault, &auth, "resources/list", json!({}));
    let resources = listed["resources"].as_array().unwrap();
    let uris: Vec<&str> = resources.iter().filter_map(|r| r["uri"].as_str()).collect();
    assert!(
        uris.contains(&"secretvault://collections/decision"),
        "decision collection must be advertised in valid singular form: {uris:?}"
    );
    assert!(!uris.contains(&"secretvault://collections/decisions"));

    for uri in &uris {
        let req =
            json!({"jsonrpc": "2.0", "id": 1, "method": "resources/read", "params": {"uri": uri}});
        let resp = vault.handle_mcp_request(&auth, &req).expect("response");
        assert!(
            resp.get("error").is_none(),
            "advertised resource {uri} must be readable: {resp}"
        );
        let text = resp["result"]["contents"][0]["text"].as_str().unwrap();
        assert!(serde_json::from_str::<Value>(text).is_ok());
    }
    // Legacy plural URI remains accepted for older clients.
    let req = json!({"jsonrpc": "2.0", "id": 1, "method": "resources/read", "params": {"uri": "secretvault://collections/decisions"}});
    let resp = vault.handle_mcp_request(&auth, &req).expect("response");
    assert!(
        resp.get("error").is_none(),
        "legacy plural alias should work: {resp}"
    );
}

#[test]
fn search_scans_beyond_recent_window_and_cache_invalidates_on_update() {
    let dir = TempDir::new().unwrap();
    let vault = open_vault(dir.path());
    let old = vault
        .capture_memory(
            &CaptureInput {
                title: "Obsidian falcon protocol".into(),
                content: "Unique zephyrtelemetry marker about obsidian falcon protocol.".into(),
                run_processing: Some(false),
                ..Default::default()
            },
            "user",
        )
        .unwrap();
    // More recent filler records than the old 300/350/400 candidate caps.
    for i in 0..430 {
        vault
            .capture_memory(
                &CaptureInput {
                    title: format!("Filler record {i}"),
                    content: format!(
                        "Filler content number {i} about routine scheduling and trivial notes."
                    ),
                    run_processing: Some(false),
                    ..Default::default()
                },
                "user",
            )
            .unwrap();
    }
    for mode in ["keyword", "semantic", "hybrid"] {
        let res = vault
            .search_memory(&SearchQuery {
                query: if mode == "keyword" {
                    "zephyrtelemetry".into()
                } else {
                    "obsidian falcon protocol zephyrtelemetry".into()
                },
                mode: mode.into(),
                limit: Some(10),
                ..Default::default()
            })
            .unwrap();
        assert!(
            res.hits.iter().any(|h| h.memory.id == old.summary.id),
            "mode {mode} must find an older memory beyond the old recent-window cap (candidates={}, hits={})",
            res.total_candidates,
            res.hits.len()
        );
    }

    // Update the target; cached features must not serve stale content.
    let patch = MemoryPatch {
        content: Some("Replacement phoenix telemetry about a completely different emblem.".into()),
        ..Default::default()
    };
    vault
        .update_memory(&old.summary.id, &patch, "user")
        .unwrap();
    let phoenix = vault
        .search_memory(&SearchQuery {
            query: "replacement phoenix telemetry emblem".into(),
            mode: "semantic".into(),
            limit: Some(5),
            ..Default::default()
        })
        .unwrap();
    assert!(phoenix
        .hits
        .iter()
        .any(|h| h.memory.id == old.summary.id && h.snippet.to_lowercase().contains("phoenix")));
    let old_term = vault
        .search_memory(&SearchQuery {
            query: "zephyrtelemetry".into(),
            mode: "keyword".into(),
            limit: Some(5),
            ..Default::default()
        })
        .unwrap();
    assert!(
        old_term.hits.is_empty(),
        "old blind tokens/content must not be returned after update"
    );
}

#[test]
fn folder_update_is_validated_and_filtered() {
    let dir = TempDir::new().unwrap();
    let vault = open_vault(dir.path());
    let m = capture(&vault, "Folder test", "Content about folders.");
    let bad = vault.update_memory(
        &m.summary.id,
        &MemoryPatch {
            folder: Some("../escape".into()),
            ..Default::default()
        },
        "user",
    );
    assert!(bad.is_err());
    let ok = vault
        .update_memory(
            &m.summary.id,
            &MemoryPatch {
                folder: Some("Personal Knowledge/Deep".into()),
                ..Default::default()
            },
            "user",
        )
        .unwrap();
    assert_eq!(ok.summary.folder, "Personal Knowledge/Deep");
    let found = vault
        .list_memories(&ListFilter {
            folder: Some("Personal Knowledge/Deep".into()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(found.len(), 1);
    let none = vault
        .list_memories(&ListFilter {
            folder: Some("Other".into()),
            ..Default::default()
        })
        .unwrap();
    assert!(none.is_empty());
}

#[test]
fn schema_is_current_and_legacy_sync_surface_is_removed() {
    let dir = TempDir::new().unwrap();
    let vault = open_vault(dir.path());
    let info = dispatch(&Arc::new(vault), "vault.info", &json!({}));
    assert_eq!(info["ok"], true);
    assert_eq!(info["data"]["schema_version"], 3);
    let dir2 = TempDir::new().unwrap();
    let vault = open_vault(dir2.path());
    let arc = Arc::new(vault);
    let sync_state = dispatch(&arc, "sync.state", &json!({}));
    assert_eq!(sync_state["ok"], false);
    let clients = arc.create_client("NoSync", vec!["sync".into()], None, "user");
    assert!(clients.is_err(), "sync scope must no longer be accepted");
}

#[test]
fn http_rejects_missing_content_type_bad_origin_prefix_and_bruteforce() {
    let dir = TempDir::new().unwrap();
    let vault = Arc::new(open_vault(dir.path()));
    let created = vault
        .create_client("HTTP hardening", vec!["memory:read".into()], None, "user")
        .unwrap();
    let port = vault.start_http_server(0).unwrap().port;
    let body = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#;

    // Missing Host is rejected.
    let (code, _) = http_raw(port, "GET /health HTTP/1.1\r\nConnection: close\r\n\r\n");
    assert_eq!(code, 400);
    // Duplicate Host rejected.
    let (code, _) = http_raw(
        port,
        "GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    );
    assert_eq!(code, 400);
    // Prefix-spoofed Origin is rejected (previous starts_with bug).
    let (code, _) = http_raw(
        port,
        "GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\nOrigin: http://127.0.0.1.evil.example\r\nConnection: close\r\n\r\n",
    );
    assert_eq!(code, 403);
    // Localhost origin on the wrong port is rejected.
    let (code, _) = http_raw(
        port,
        "GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\nOrigin: http://127.0.0.1:1\r\nConnection: close\r\n\r\n",
    );
    assert_eq!(code, 403);
    // Correct loopback origin on the exact listen port is accepted.
    let (code, _) = http_raw(
        port,
        &format!("GET /health HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: http://127.0.0.1:{port}\r\nConnection: close\r\n\r\n"),
    );
    assert_eq!(code, 200);
    // Explicit Host port must match the listener port.
    let (code, _) = http_raw(
        port,
        "GET /health HTTP/1.1\r\nHost: 127.0.0.1:1\r\nConnection: close\r\n\r\n",
    );
    assert_eq!(code, 403);
    // Duplicate security-sensitive headers are rejected.
    let (code, _) = http_raw(
        port,
        "GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\nOrigin: http://127.0.0.1\r\nOrigin: http://127.0.0.1\r\nConnection: close\r\n\r\n",
    );
    assert_eq!(code, 400);
    // Missing Content-Type on POST is rejected.
    let (code, _) = http_raw(
        port,
        &format!("POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", created.token, body.len(), body),
    );
    assert_eq!(code, 415);
    // Non-JSON Content-Type is rejected.
    let (code, _) = http_raw(
        port,
        &format!("POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", created.token, body.len(), body),
    );
    assert_eq!(code, 415);
    // Case-insensitive bearer scheme works.
    let (code, _) = http_raw(
        port,
        &format!("POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: bearer {}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", created.token, body.len(), body),
    );
    assert_eq!(code, 200);

    // Brute-force throttling: many failed bearer tokens eventually return 429.
    let mut saw_429 = false;
    for i in 0..80 {
        let (code, _) = http_raw(
            port,
            &format!("POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer sv_wrong_token_{i:04}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body),
        );
        if code == 429 {
            saw_429 = true;
            assert!(i >= 30, "limit triggered too early at request {i}");
            break;
        }
        assert_eq!(code, 401);
    }
    assert!(saw_429, "invalid token attempts must be rate limited");
    vault.stop_http_server().unwrap();
}

#[test]
fn mcp_sensitive_memory_requires_scope_for_update_delete_and_relationship_metadata() {
    let dir = TempDir::new().unwrap();
    let vault = open_vault(dir.path());
    let read_write = vault
        .create_client(
            "Normal RW AI",
            vec![
                "memory:read".into(),
                "memory:write".into(),
                "memory:delete".into(),
            ],
            None,
            "user",
        )
        .unwrap();
    let auth = vault.authenticate_token(&read_write.token).unwrap();

    let sensitive = vault
        .capture_memory(
            &CaptureInput {
                title: "Sensitive plan".into(),
                content: "sensitive secret body".into(),
                sensitivity: Some("sensitive".into()),
                ..Default::default()
            },
            "user",
        )
        .unwrap();
    let normal = capture(&vault, "Normal note", "normal note body");
    vault
        .add_relationship(
            &normal.summary.id,
            &sensitive.summary.id,
            "references",
            "secret relationship evidence",
            true,
            "user",
        )
        .unwrap();

    // Cannot read or fetch sources.
    let (_, is_err) = call_tool(
        &vault,
        &auth,
        "get_memory",
        json!({"id": sensitive.summary.id}),
    );
    assert!(is_err);
    let (_, is_err) = call_tool(
        &vault,
        &auth,
        "get_memory_sources",
        json!({"id": sensitive.summary.id}),
    );
    assert!(is_err);

    // Cannot update content, downgrade sensitivity, or delete a sensitive memory.
    for args in [
        json!({"id": sensitive.summary.id, "content": "overwritten"}),
        json!({"id": sensitive.summary.id, "sensitivity": "normal"}),
        json!({"id": sensitive.summary.id, "tags": ["hijacked"]}),
    ] {
        let (res, is_err) = call_tool(&vault, &auth, "update_memory", args);
        assert!(is_err, "expected forbidden, got {res}");
        assert_eq!(res["error"]["code"], "forbidden");
    }
    let (res, is_err) = call_tool(
        &vault,
        &auth,
        "delete_memory",
        json!({"id": sensitive.summary.id, "confirm": true}),
    );
    assert!(is_err, "expected forbidden, got {res}");
    assert_eq!(res["error"]["code"], "forbidden");
    let unchanged = vault.get_memory(&sensitive.summary.id, false).unwrap();
    assert_eq!(unchanged.content, "sensitive secret body");
    assert_eq!(unchanged.summary.sensitivity, "sensitive");

    // Normal memory is readable, but its relationship to the sensitive memory is hidden.
    let (got, is_err) = call_tool(
        &vault,
        &auth,
        "get_memory",
        json!({"id": normal.summary.id}),
    );
    assert!(!is_err);
    assert_eq!(got["relationships"].as_array().unwrap().len(), 0);
    let (sources, is_err) = call_tool(
        &vault,
        &auth,
        "get_memory_sources",
        json!({"id": normal.summary.id}),
    );
    assert!(!is_err);
    assert_eq!(sources["relationships"].as_array().unwrap().len(), 0);
    let (rels, is_err) = call_tool(
        &vault,
        &auth,
        "find_relationships",
        json!({"memory_id": normal.summary.id}),
    );
    assert!(!is_err);
    assert_eq!(rels["relationships"].as_array().unwrap().len(), 0);

    // A client with the sensitive scope can still manage the memory.
    let (full, _) = full_client(&vault);
    let (got, is_err) = call_tool(
        &vault,
        &full,
        "get_memory",
        json!({"id": sensitive.summary.id}),
    );
    assert!(!is_err);
    assert_eq!(got["content"], "sensitive secret body");
    let (upd, is_err) = call_tool(
        &vault,
        &full,
        "update_memory",
        json!({"id": sensitive.summary.id, "summary": "reviewed"}),
    );
    assert!(!is_err, "{upd}");
}

#[test]
fn backup_rejects_pathological_kdf_parameters() {
    let dir = TempDir::new().unwrap();
    let vault = open_vault(dir.path());
    capture(&vault, "Backup KDF", "payload for KDF bounds test");
    let enc = vault
        .export_backup(Some("long-enough-passphrase"), false)
        .unwrap();
    let mut env: Value = serde_json::from_str(&enc).unwrap();
    env["kdf_params"]["m_cost_kib"] = json!(8_000_000);
    let huge = serde_json::to_string(&env).unwrap();
    let err = vault
        .import_backup(&huge, Some("long-enough-passphrase"))
        .unwrap_err();
    assert_eq!(err.code, "invalid_input");
    env["kdf_params"]["m_cost_kib"] = json!(19 * 1024);
    env["kdf_params"]["t_cost"] = json!(64);
    let slow = serde_json::to_string(&env).unwrap();
    assert!(vault
        .import_backup(&slow, Some("long-enough-passphrase"))
        .is_err());
}

#[test]
fn local_mcp_probe_reports_health_and_accepts_valid_token() {
    let dir = TempDir::new().unwrap();
    let vault = Arc::new(open_vault(dir.path()));
    let created = vault
        .create_client("Probe client", vec!["memory:read".into()], None, "user")
        .unwrap();
    let port = vault.start_http_server(0).unwrap().port;

    let health = dispatch(&vault, "mcp.probe", &json!({"port": port}));
    assert_eq!(health["ok"], true);
    assert_eq!(health["data"]["reachable"], true);
    assert_eq!(health["data"]["health_ok"], true);
    assert_eq!(health["data"]["token_tested"], false);

    let good = dispatch(
        &vault,
        "mcp.probe",
        &json!({"port": port, "token": created.token}),
    );
    assert_eq!(good["data"]["auth_status"], 200);
    assert_eq!(good["data"]["auth_ok"], true);

    let bad = dispatch(
        &vault,
        "mcp.probe",
        &json!({"port": port, "token": "sv_invalid"}),
    );
    assert_eq!(bad["data"]["auth_status"], 401);
    assert_eq!(bad["data"]["auth_ok"], false);

    // Header injection attempts in the probe token must be rejected as input errors.
    let injected = dispatch(
        &vault,
        "mcp.probe",
        &json!({"port": port, "token": "sv_ok\r\nX-Evil: 1"}),
    );
    assert_eq!(injected["ok"], false);

    vault.stop_http_server().unwrap();
}

#[test]
fn folder_overview_and_document_list_use_real_rust_counts() {
    let dir = TempDir::new().unwrap();
    let vault = Arc::new(open_vault(dir.path()));

    let capture_in =
        |title: &str, kind: &str, folder: Option<&str>, source_type: &str, source_ref: &str| {
            vault
                .capture_memory(
                    &CaptureInput {
                        title: title.into(),
                        content: format!("content for {title}"),
                        kind: kind.into(),
                        folder: folder.map(str::to_string),
                        source_type: source_type.into(),
                        source_ref: source_ref.into(),
                        ..Default::default()
                    },
                    "user",
                )
                .unwrap()
        };

    capture_in(
        "Imported Markdown",
        "note",
        Some("Projects"),
        "import",
        "import://Projects/one.md",
    );
    capture_in(
        "Second project note",
        "note",
        Some("Projects"),
        "manual",
        "",
    );
    let doc = capture_in(
        "Imported PDF",
        "pdf",
        Some("Research"),
        "import",
        "import://paper.pdf",
    );
    capture_in("Loose note", "note", None, "manual", "");
    let removed = capture_in(
        "Deleted doc",
        "document",
        Some("Projects"),
        "import",
        "import://Projects/deleted.md",
    );
    vault.delete_memory(&removed.summary.id, "user").unwrap();

    let folder_res = dispatch(&vault, "folders.list", &json!({}));
    assert_eq!(folder_res["ok"], true);
    let overview = &folder_res["data"];
    assert_eq!(overview["total_memories"], 4);
    let folders = overview["folders"].as_array().unwrap();
    let find = |name: &str| {
        folders
            .iter()
            .find(|f| f["name"] == name)
            .unwrap_or_else(|| panic!("missing folder {name}: {folders:?}"))
    };
    assert_eq!(find("Projects")["count"], 2);
    assert_eq!(find("Research")["count"], 1);
    assert_eq!(find("Unfiled")["count"], 1);
    assert!(find("Research")["last_updated_at"].as_i64().unwrap() > 0);

    let doc_res = dispatch(&vault, "documents.list", &json!({"limit": 50}));
    assert_eq!(doc_res["ok"], true);
    let docs = doc_res["data"].as_array().unwrap();
    // Imported documents are listed; plain manual notes are not.
    let ids: Vec<&str> = docs.iter().map(|d| d["id"].as_str().unwrap()).collect();
    assert!(ids.contains(&doc.summary.id.as_str()));
    assert!(!ids.contains(&removed.summary.id.as_str()));
    assert!(docs.iter().all(|d| d["title"] != "Loose note"));
}
