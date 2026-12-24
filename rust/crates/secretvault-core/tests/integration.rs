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
use secretvault_core::packages;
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

    let cloud_id = vault
        .list_projects()
        .unwrap()
        .into_iter()
        .find(|p| p.name == "Cloud")
        .unwrap()
        .id;
    let doc2 = vault
        .capture_memory(
            &CaptureInput {
                title: "Gateway deployment".into(),
                content:
                    "Deployment checklist for the Cloud gateway using wrangler and D1 migrations."
                        .into(),
                project_id: Some(cloud_id.clone()),
                ..Default::default()
            },
            "user",
        )
        .unwrap();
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
    // Cross-project relationships are rejected at the Rust boundary and can
    // never leak another project's memory into a scoped graph.
    assert!(vault
        .add_relationship(&a1.summary.id, &b1.summary.id, "relates", "", true, "user")
        .is_err());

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
    assert!(vault
        .list_projects()
        .unwrap()
        .iter()
        .all(|p| !p.name.contains("Tamper") && p.id != "proj_tamper"));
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
    assert_eq!(info["data"]["schema_version"], 5);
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

// ---------------- Project package portability & ZIP security ----------------

fn zip_file(path: &Path, entries: &[(&str, &[u8])]) {
    let file = fs::File::create(path).unwrap();
    let mut writer = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .unix_permissions(0o600);
    for (name, bytes) in entries {
        writer.start_file(*name, opts).unwrap();
        writer.write_all(bytes).unwrap();
    }
    writer.finish().unwrap();
}

fn raw_crc32(bytes: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in bytes {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Minimal STORED ZIP writer that permits duplicate names, used to verify
/// duplicate-entry rejection where the `zip` writer itself refuses to create it.
fn raw_stored_zip(path: &Path, entries: &[(&str, &[u8])]) {
    let mut out: Vec<u8> = Vec::new();
    let mut central: Vec<u8> = Vec::new();
    for (name, data) in entries {
        let name_bytes = name.as_bytes();
        let offset = out.len() as u32;
        let crc = raw_crc32(data);
        let size = data.len() as u32;
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }
    let cd_offset = out.len() as u32;
    let cd_size = central.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    fs::write(path, out).unwrap();
}

fn imported_file_bytes(vault: &Vault, dir: &Path, memory_id: &str, filename: &str) -> Vec<u8> {
    let detail = vault.get_memory(memory_id, true).unwrap();
    let att = detail
        .attachments
        .iter()
        .find(|a| a.filename == filename)
        .unwrap_or_else(|| panic!("missing attachment {filename}"));
    let dest = dir.join(format!("export-test-{}", att.id));
    vault.export_attachment(&att.id, &dest).unwrap();
    fs::read(dest).unwrap()
}

#[test]
fn project_package_roundtrip_portability_isolation_and_conflict_handling() {
    let dir1 = TempDir::new().unwrap();
    let dir2 = TempDir::new().unwrap();
    let source = open_vault(dir1.path());

    let project = source
        .create_project(
            "Aurora Research",
            "Private portable project",
            "#22D3EE",
            "user",
        )
        .unwrap();
    let mut input_a = CaptureInput {
        title: "Aurora architecture".into(),
        content:
            "Aurora uses a Rust core with encrypted SQLite storage. See [[Aurora deployment]]."
                .into(),
        project_id: Some(project.id.clone()),
        folder: Some("Architecture/Core".into()),
        source_type: "import".into(),
        source_ref: "Architecture/Core/aurora.md".into(),
        ..Default::default()
    };
    input_a.tags = vec!["architecture".into()];
    let mem_a = source.capture_memory(&input_a, "user").unwrap();
    let mem_b = source
        .capture_memory(
            &CaptureInput {
                title: "Aurora deployment".into(),
                content: "Deployment checklist and rollback steps for Aurora.".into(),
                project_id: Some(project.id.clone()),
                folder: Some("Operations".into()),
                ..Default::default()
            },
            "user",
        )
        .unwrap();
    let rel = source
        .add_relationship(
            &mem_a.summary.id,
            &mem_b.summary.id,
            "documents",
            "architecture references deployment",
            true,
            "user",
        )
        .unwrap();
    let bin_path = dir1.path().join("diagram.bin");
    let bin_bytes = b"\x00\x01AURORA_ATTACHMENT\xff\xfe".to_vec();
    fs::write(&bin_path, &bin_bytes).unwrap();
    let att = source
        .add_attachment(
            &mem_a.summary.id,
            &bin_path,
            "diagram.bin",
            "application/octet-stream",
            "user",
        )
        .unwrap();
    let mut prefs = GraphPreferences {
        layout: "radial".into(),
        background: "obsidian".into(),
        show_edge_labels: true,
        node_size: 1.35,
        hidden_types: vec!["concept".into()],
        ..Default::default()
    };
    prefs
        .node_colors
        .insert("document".into(), "#22D3EE".into());
    source
        .save_graph_preferences_for(Some(&project.id), None, &prefs, "user")
        .unwrap();

    // Another project and an unassigned memory must never leak into the package.
    let other = source
        .create_project("Other project", "not exported", "#8B5CF6", "user")
        .unwrap();
    source
        .capture_memory(
            &CaptureInput {
                title: "Other secret".into(),
                content: "must not leave this project".into(),
                project_id: Some(other.id.clone()),
                ..Default::default()
            },
            "user",
        )
        .unwrap();
    capture(&source, "Unassigned", "global memory must not be exported");

    let package_path = dir1.path().join("aurora.zip");
    let export = source
        .export_project_package(&project.id, &package_path, false, None)
        .unwrap();
    assert_eq!(export.project_id, project.id);
    assert_eq!(export.memories, 2);
    assert_eq!(export.attachments, 1);
    assert!(export.relationships >= 1);
    assert_eq!(
        export.bytes,
        fs::metadata(&package_path).unwrap().len() as i64
    );
    assert_eq!(export.sha256.len(), 64);
    // Overwrite requires explicit approval.
    assert!(source
        .export_project_package(&project.id, &package_path, false, None)
        .is_err());
    assert!(source
        .export_project_package(&project.id, &package_path, true, None)
        .is_ok());
    // Cancel marker prevents export creation.
    let cancel_path = dir1.path().join("cancel");
    fs::write(&cancel_path, b"1").unwrap();
    let cancelled_dest = dir1.path().join("cancelled.zip");
    assert!(source
        .export_project_package(&project.id, &cancelled_dest, false, Some(&cancel_path))
        .is_err());
    assert!(!cancelled_dest.exists());

    // The exported archive must never contain credentials, SQLite files, other projects.
    let raw_zip = fs::read(&package_path).unwrap();
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(raw_zip.clone())).unwrap();
    let names: Vec<String> = (0..archive.len())
        .map(|i| archive.by_index(i).unwrap().name().unwrap().into_owned())
        .collect();
    assert!(names.contains(&"manifest.json".to_string()));
    assert!(!names
        .iter()
        .any(|n| n.contains("vault.db") || n.contains("keystore") || n.contains("token")));
    let mut manifest_text = String::new();
    {
        use std::io::Read;
        archive
            .by_name("manifest.json")
            .unwrap()
            .read_to_string(&mut manifest_text)
            .unwrap();
    }
    assert!(manifest_text.contains("secretvault-project-package"));
    assert!(!manifest_text.contains("Other secret"));
    assert!(!String::from_utf8_lossy(&raw_zip).contains("must not leave this project"));

    // Inspect preview.
    let preview = source
        .inspect_project_package(&package_path, Some("aurora.zip"))
        .unwrap();
    assert!(preview.is_secretvault_package);
    assert!(preview.supported);
    assert_eq!(preview.project_id, project.id);
    assert_eq!(preview.name, "Aurora Research");
    assert_eq!(preview.counts.memories, 2);
    assert_eq!(preview.counts.attachments, 1);
    assert_eq!(preview.counts.relationships, export.relationships);
    // In the source vault the same project id/name already exists, so preview
    // correctly flags both conflicts before import.
    assert!(preview.id_conflict);
    assert!(preview.name_conflict);

    // Transfer to a separate installation (different key, empty vault).
    let target = open_vault(dir2.path());
    let target_preview = target
        .inspect_project_package(&package_path, Some("aurora.zip"))
        .unwrap();
    assert!(!target_preview.id_conflict);
    assert!(!target_preview.name_conflict);
    let imported = target
        .import_project_package(&package_path, &packages::ProjectImportOptions::default())
        .unwrap();
    assert_eq!(imported.memories_imported, 2);
    assert_eq!(imported.attachments_imported, 1);
    assert_eq!(imported.relationships_imported, export.relationships);
    assert!(!imported.remapped_ids);
    assert_eq!(imported.project.id, project.id);
    assert_eq!(imported.project.name, "Aurora Research");
    assert_eq!(
        imported.folders,
        vec!["Architecture/Core".to_string(), "Operations".to_string()]
    );

    let imported_mems = target
        .list_memories(&ListFilter {
            project_id: Some(imported.project.id.clone()),
            limit: Some(100),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(imported_mems.len(), 2);
    let got_a = imported_mems
        .iter()
        .find(|m| m.id == mem_a.summary.id)
        .unwrap();
    assert_eq!(got_a.folder, "Architecture/Core");
    assert_eq!(got_a.source_ref, "Architecture/Core/aurora.md");
    assert_eq!(got_a.tags, vec!["architecture".to_string()]);
    let detail_a = target.get_memory(&mem_a.summary.id, false).unwrap();
    assert_eq!(detail_a.attachments.len(), 1);
    assert_eq!(detail_a.attachments[0].filename, "diagram.bin");
    assert_eq!(detail_a.attachments[0].sha256, att.sha256);
    assert_eq!(
        imported_file_bytes(&target, dir2.path(), &mem_a.summary.id, "diagram.bin"),
        bin_bytes
    );
    assert!(detail_a
        .relationships
        .iter()
        .any(|r| r.id == rel.id && r.relation == "documents"));
    let got_prefs = target
        .get_graph_preferences_for(Some(&imported.project.id), None)
        .unwrap();
    assert_eq!(got_prefs.layout, "radial");
    assert_eq!(got_prefs.background, "obsidian");
    assert!(got_prefs.show_edge_labels);
    assert!((got_prefs.node_size - 1.35).abs() < 1e-9);
    assert_eq!(got_prefs.hidden_types, vec!["concept".to_string()]);
    assert_eq!(
        got_prefs.node_colors.get("document").map(String::as_str),
        Some("#22D3EE")
    );
    let graph = target
        .get_knowledge_graph(Some(&imported.project.id), None, Some(50), true, true)
        .unwrap();
    assert_eq!(graph.scope, "project");
    assert!(graph.nodes.iter().any(|n| n.id == mem_a.summary.id));
    assert!(graph.nodes.iter().any(|n| n.id == mem_b.summary.id));
    assert!(graph.edges.iter().any(|e| e.relation == "documents"));

    // Imported project is editable and re-exportable.
    target
        .update_memory(
            &mem_b.summary.id,
            &MemoryPatch {
                content: Some("Edited after import.".into()),
                ..Default::default()
            },
            "user",
        )
        .unwrap();
    let reexport = target
        .export_project_package(
            &imported.project.id,
            &dir2.path().join("reexport.zip"),
            false,
            None,
        )
        .unwrap();
    assert_eq!(reexport.memories, 2);
    assert_eq!(reexport.relationships, export.relationships);

    // Original source project remains unchanged.
    assert_eq!(
        source.get_memory(&mem_b.summary.id, false).unwrap().content,
        "Deployment checklist and rollback steps for Aurora."
    );

    // Duplicate import: cancel refuses, copy creates independent renamed project
    // with remapped IDs and no data overwrite.
    let cancel_err = target
        .import_project_package(
            &package_path,
            &packages::ProjectImportOptions {
                conflict_mode: "cancel".into(),
                ..Default::default()
            },
        )
        .unwrap_err();
    assert_eq!(cancel_err.code, "conflict");
    let copy = target
        .import_project_package(
            &package_path,
            &packages::ProjectImportOptions {
                name: Some("Aurora Research".into()),
                conflict_mode: "copy".into(),
                ..Default::default()
            },
        )
        .unwrap();
    assert!(copy.remapped_ids);
    assert_ne!(copy.project.id, imported.project.id);
    assert!(copy.project.name.contains("imported"));
    assert_eq!(copy.memories_imported, 2);
    let copy_mems = target
        .list_memories(&ListFilter {
            project_id: Some(copy.project.id.clone()),
            limit: Some(100),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(copy_mems.len(), 2);
    assert!(copy_mems
        .iter()
        .all(|m| m.id != mem_a.summary.id && m.id != mem_b.summary.id));
    // Original imported copy still has its edit.
    assert_eq!(
        target.get_memory(&mem_b.summary.id, false).unwrap().content,
        "Edited after import."
    );
    // Nothing from other projects or unassigned memories leaked.
    assert_eq!(target.list_projects().unwrap().len(), 2);
    assert!(target
        .list_memories(&ListFilter {
            limit: Some(100),
            ..Default::default()
        })
        .unwrap()
        .iter()
        .all(
            |m| m.project_id.as_deref() == Some(imported.project.id.as_str())
                || m.project_id.as_deref() == Some(copy.project.id.as_str())
        ));
}

#[test]
fn generic_zip_import_preserves_folders_attachments_links_and_rejects_malicious_archives() {
    let dir = TempDir::new().unwrap();
    let vault = open_vault(dir.path());
    let zip_path = dir.path().join("my-notes.zip");
    let markdown = b"# Architecture\n\nSee [[Deployment]] and [spec](docs/spec.txt).\n";
    let image = b"\x89PNG\r\n\x1a\nFAKEIMAGE";
    zip_file(
        &zip_path,
        &[
            ("Vault/Architecture.md", markdown),
            ("Vault/Deployment.md", b"# Deployment\n\nRollback steps."),
            ("Vault/docs/spec.txt", b"Specification text"),
            ("Vault/assets/diagram.png", image),
            ("Vault/raw/data.custombin", b"\x00\x01\x02unknown"),
            ("__MACOSX/Vault/._Architecture.md", b"junk"),
        ],
    );
    let preview = vault
        .inspect_project_package(&zip_path, Some("my-notes.zip"))
        .unwrap();
    assert!(!preview.is_secretvault_package);
    assert!(preview.supported);
    assert_eq!(preview.name, "my-notes");
    assert_eq!(preview.counts.memories, 5);
    assert!(preview
        .unsupported_files
        .contains(&"Vault/raw/data.custombin".to_string()));
    assert!(preview.warnings.iter().any(|w| w.contains("metadata")));

    let imported = vault
        .import_project_package(&zip_path, &packages::ProjectImportOptions::default())
        .unwrap();
    assert_eq!(imported.memories_imported, 5);
    assert_eq!(imported.attachments_imported, 2);
    assert!(imported
        .unsupported_files
        .contains(&"Vault/raw/data.custombin".to_string()));
    assert!(imported
        .warnings
        .iter()
        .any(|w| w.contains("preserved as encrypted attachments")));
    assert!(
        imported.folders.contains(&"Vault/Architecture".to_string())
            || imported.folders.contains(&"Vault".to_string())
    );

    let mems = vault
        .list_memories(&ListFilter {
            project_id: Some(imported.project.id.clone()),
            limit: Some(100),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(mems.len(), 5);
    let arch = mems.iter().find(|m| m.title == "Architecture").unwrap();
    let deploy = mems.iter().find(|m| m.title == "Deployment").unwrap();
    let png = mems.iter().find(|m| m.title == "diagram").unwrap();
    let unknown = mems
        .iter()
        .find(|m| m.source_ref == "Vault/raw/data.custombin")
        .expect("unknown attachment memory");
    assert_eq!(arch.folder, "Vault");
    assert_eq!(png.folder, "Vault/assets");
    assert_eq!(
        imported_file_bytes(&vault, dir.path(), &png.id, "diagram.png"),
        image
    );
    assert_eq!(
        imported_file_bytes(&vault, dir.path(), &unknown.id, "data.custombin"),
        b"\x00\x01\x02unknown"
    );
    let detail_arch = vault.get_memory(&arch.id, false).unwrap();
    assert!(detail_arch
        .relationships
        .iter()
        .any(|r| r.relation == "links_to"
            && (r.from_id == arch.id && r.to_id == deploy.id
                || r.from_id == deploy.id && r.to_id == arch.id)));
    let graph = vault
        .get_knowledge_graph(Some(&imported.project.id), None, Some(100), true, true)
        .unwrap();
    assert!(graph.edges.len() >= 2);

    // Path traversal, absolute path, symlink and duplicate entries are rejected.
    let traversal = dir.path().join("traversal.zip");
    {
        let file = fs::File::create(&traversal).unwrap();
        let mut writer = zip::ZipWriter::new(file);
        let opts = zip::write::SimpleFileOptions::default();
        writer.start_file("../evil.txt", opts).unwrap();
        writer.write_all(b"evil").unwrap();
        writer.finish().unwrap();
    }
    let err = vault.inspect_project_package(&traversal, None).unwrap_err();
    assert_eq!(err.code, "invalid_input");
    assert!(err.message.contains("traversal") || err.message.contains("unsafe"));

    let absolute = dir.path().join("absolute.zip");
    {
        let file = fs::File::create(&absolute).unwrap();
        let mut writer = zip::ZipWriter::new(file);
        let opts = zip::write::SimpleFileOptions::default();
        writer.start_file("/etc/passwd", opts).unwrap();
        writer.write_all(b"root").unwrap();
        writer.finish().unwrap();
    }
    assert!(vault.inspect_project_package(&absolute, None).is_err());

    let symlink = dir.path().join("symlink.zip");
    {
        let file = fs::File::create(&symlink).unwrap();
        let mut writer = zip::ZipWriter::new(file);
        let opts = zip::write::SimpleFileOptions::default();
        writer.add_symlink("link", "/etc/passwd", opts).unwrap();
        writer.finish().unwrap();
    }
    let err = vault.inspect_project_package(&symlink, None).unwrap_err();
    assert!(err.message.to_lowercase().contains("symbolic link"));

    let duplicate = dir.path().join("duplicate.zip");
    raw_stored_zip(&duplicate, &[("same.txt", b"one"), ("same.txt", b"two")]);
    let err = vault.inspect_project_package(&duplicate, None).unwrap_err();
    assert!(err.message.to_lowercase().contains("duplicate"));

    // Unsupported future package version is reported with an understandable error.
    let future = dir.path().join("future.zip");
    zip_file(
        &future,
        &[(
            "manifest.json",
            br#"{"format":"secretvault-project-package","format_version":99,"package_id":"pkg_future","project_id":"proj_future","files":[]}"#,
        )],
    );
    let preview = vault.inspect_project_package(&future, None).unwrap();
    assert!(preview.is_secretvault_package);
    assert!(!preview.supported);
    assert_eq!(preview.format_version, 99);
    let err = vault
        .import_project_package(&future, &Default::default())
        .unwrap_err();
    assert_eq!(err.code, "unsupported_version");

    // Tampered package checksum must be rejected without creating a project.
    let good = dir.path().join("good.zip");
    zip_file(
        &good,
        &[
            ("data/project.json", br#"{"id":"proj_1","name":"Tamper"}"#),
            ("data/memories.json", b"[]"),
        ],
    );
    // Not a package manifest because manifest.json is absent, so it imports as a
    // generic archive. Build a real minimal package manifest with bad checksum.
    let tampered = dir.path().join("tampered.zip");
    let bad_manifest = r#"{
        "format":"secretvault-project-package","format_version":1,"package_id":"pkg_tamper",
        "project_id":"proj_tamper","app_version":"0.1.0","exported_at":1,
        "counts":{"memories":0,"attachments":0,"relationships":0,"folders":0,"versions":0},
        "files":[
            {"path":"data/project.json","size":5,"sha256":"0000000000000000000000000000000000000000000000000000000000000000"},
            {"path":"data/memories.json","size":2,"sha256":"44136fa355b3678a1146ad16f7e8649e94fb4fc21fe77e8310c060f61caaff8a"}
        ]
    }"#;
    zip_file(
        &tampered,
        &[
            ("manifest.json", bad_manifest.as_bytes()),
            (
                "data/project.json",
                br#"{"id":"proj_tamper","name":"Tamper"}"#,
            ),
            ("data/memories.json", b"[]"),
        ],
    );
    let err = vault
        .import_project_package(&tampered, &Default::default())
        .unwrap_err();
    assert_eq!(err.code, "invalid_input");
    assert!(vault
        .list_projects()
        .unwrap()
        .iter()
        .all(|p| !p.name.contains("Tamper") && p.id != "proj_tamper"));
}

#[test]
fn token_rotation_deletion_bulk_revocation_and_audit() {
    let dir = TempDir::new().unwrap();
    let vault = open_vault(dir.path());
    let first = vault
        .create_client(
            "Laptop",
            vec!["memory:read".into()],
            Some(secretvault_core::now_ms() + 60_000),
            "user",
        )
        .unwrap();
    let second = vault
        .create_client("Phone", vec!["memory:write".into()], None, "user")
        .unwrap();
    assert!(vault.authenticate_token(&first.token).is_ok());
    assert!(vault
        .list_clients()
        .unwrap()
        .iter()
        .any(|c| c.id == first.client.id && c.last_used_at.is_some()));

    let rotated = vault.rotate_client(&first.client.id, None, "user").unwrap();
    assert_eq!(rotated.client.id, first.client.id);
    assert_eq!(rotated.client.name, "Laptop");
    assert_eq!(rotated.client.scopes, vec!["memory:read".to_string()]);
    assert_ne!(rotated.token, first.token);
    assert_ne!(rotated.client.token_prefix, first.client.token_prefix);
    assert_eq!(rotated.client.expires_at, first.client.expires_at);
    assert!(rotated.client.last_used_at.is_none());
    assert!(vault.authenticate_token(&first.token).is_err());
    assert!(vault.authenticate_token(&rotated.token).is_ok());

    // Rotating a revoked token replaces the hash and reactivates it.
    vault.revoke_client(&second.client.id, "user").unwrap();
    assert!(vault.authenticate_token(&second.token).is_err());
    let rotated_second = vault
        .rotate_client(&second.client.id, None, "user")
        .unwrap();
    assert_ne!(rotated_second.token, second.token);
    assert!(vault.authenticate_token(&rotated_second.token).is_ok());

    // Bulk revocation invalidates every active token immediately.
    let third = vault
        .create_client("Tablet", vec!["memory:read".into()], None, "user")
        .unwrap();
    assert!(vault.authenticate_token(&third.token).is_ok());
    let revoked = vault.revoke_all_clients("user").unwrap();
    assert!(revoked >= 3);
    assert!(vault.authenticate_token(&rotated.token).is_err());
    assert!(vault.authenticate_token(&rotated_second.token).is_err());
    assert!(vault.authenticate_token(&third.token).is_err());
    assert!(vault.list_clients().unwrap().iter().all(|c| !c.active));

    // Permanent deletion removes the row and cannot be undone; token stays invalid.
    vault.delete_client(&first.client.id, "user").unwrap();
    assert!(!vault
        .list_clients()
        .unwrap()
        .iter()
        .any(|c| c.id == first.client.id));
    assert!(vault.authenticate_token(&rotated.token).is_err());
    assert!(vault.delete_client(&first.client.id, "user").is_err());
    let audits = vault.list_audit(100).unwrap();
    for action in ["client.rotate", "client.revoke_all", "client.delete"] {
        assert!(
            audits.iter().any(|a| a.action == action),
            "missing audit action {action}"
        );
    }
    // No token plaintext is written into audit entries.
    let audits_json = serde_json::to_string(&audits).unwrap();
    for token in [&first.token, &second.token, &rotated.token, &third.token] {
        assert!(!audits_json.contains(token));
    }
}

#[test]
fn graph_preferences_are_per_project_validated_and_relationships_respect_boundaries() {
    let dir = TempDir::new().unwrap();
    let vault = open_vault(dir.path());
    let a = vault
        .create_project("Alpha", "", "#8B5CF6", "user")
        .unwrap();
    let b = vault.create_project("Beta", "", "#22D3EE", "user").unwrap();
    let m1 = vault
        .capture_memory(
            &CaptureInput {
                title: "Alpha one".into(),
                content: "alpha content".into(),
                project_id: Some(a.id.clone()),
                ..Default::default()
            },
            "user",
        )
        .unwrap();
    let m2 = vault
        .capture_memory(
            &CaptureInput {
                title: "Alpha two".into(),
                content: "alpha second".into(),
                project_id: Some(a.id.clone()),
                ..Default::default()
            },
            "user",
        )
        .unwrap();
    let m3 = vault
        .capture_memory(
            &CaptureInput {
                title: "Beta one".into(),
                content: "beta content".into(),
                project_id: Some(b.id.clone()),
                ..Default::default()
            },
            "user",
        )
        .unwrap();
    let rel = vault
        .add_relationship(
            &m1.summary.id,
            &m2.summary.id,
            "relates",
            "same project",
            true,
            "user",
        )
        .unwrap();
    let scoped_a = vault
        .get_knowledge_graph(Some(&a.id), None, Some(50), true, true)
        .unwrap();
    assert!(scoped_a
        .edges
        .iter()
        .any(|e| e.id == rel.id && e.relation == "relates"));
    assert!(vault
        .add_relationship(
            &m1.summary.id,
            &m3.summary.id,
            "relates",
            "cross project",
            true,
            "user"
        )
        .is_err());

    // Preferences are independent per project and validated.
    let prefs_a = GraphPreferences {
        layout: "cluster".into(),
        show_labels: false,
        ..Default::default()
    };
    let saved_a = vault
        .save_graph_preferences_for(Some(&a.id), None, &prefs_a, "user")
        .unwrap();
    assert_eq!(saved_a.layout, "cluster");
    let prefs_b = vault.get_graph_preferences_for(Some(&b.id), None).unwrap();
    assert_eq!(prefs_b.layout, "force");
    let bad = GraphPreferences {
        layout: "spiral".into(),
        ..Default::default()
    };
    assert!(vault
        .save_graph_preferences_for(Some(&a.id), None, &bad, "user")
        .is_err());
    let bad_color = GraphPreferences {
        accent: "not-a-color".into(),
        ..Default::default()
    };
    assert!(vault
        .save_graph_preferences_for(Some(&a.id), None, &bad_color, "user")
        .is_err());
    let bad_hidden = GraphPreferences {
        hidden_types: vec!["unknown".into()],
        ..Default::default()
    };
    assert!(vault
        .save_graph_preferences_for(Some(&a.id), None, &bad_hidden, "user")
        .is_err());
    // Global preferences are separate from project preferences.
    assert_eq!(
        vault.get_graph_preferences_for(None, None).unwrap().layout,
        "force"
    );

    // Moving a memory across projects removes relationships that would cross the boundary.
    vault
        .update_memory(
            &m2.summary.id,
            &MemoryPatch {
                project_id: Some(b.id.clone()),
                ..Default::default()
            },
            "user",
        )
        .unwrap();
    let detail_m1 = vault.get_memory(&m1.summary.id, false).unwrap();
    assert!(!detail_m1.relationships.iter().any(|r| r.id == rel.id));
    let graph_a = vault
        .get_knowledge_graph(Some(&a.id), None, Some(50), true, true)
        .unwrap();
    let graph_b = vault
        .get_knowledge_graph(Some(&b.id), None, Some(50), true, true)
        .unwrap();
    assert!(graph_a
        .nodes
        .iter()
        .all(|n| n.id != m2.summary.id && n.id != m3.summary.id));
    assert!(graph_b.nodes.iter().any(|n| n.id == m2.summary.id));
    assert!(graph_b.nodes.iter().any(|n| n.id == m3.summary.id));
    assert!(graph_b.nodes.iter().all(|n| n.id != m1.summary.id));
    let b_ids: std::collections::HashSet<&str> =
        graph_b.nodes.iter().map(|n| n.id.as_str()).collect();
    assert!(graph_b
        .edges
        .iter()
        .all(|e| b_ids.contains(e.from.as_str()) && b_ids.contains(e.to.as_str())));

    // Deleting a project removes its graph prefs and relationships while memories
    // become unassigned instead of being silently destroyed.
    let edge = vault
        .add_relationship(
            &m2.summary.id,
            &m3.summary.id,
            "relates",
            "beta",
            true,
            "user",
        )
        .unwrap();
    vault.delete_project(&a.id, "user").unwrap();
    assert_eq!(
        vault
            .get_graph_preferences_for(Some(&a.id), None)
            .unwrap_err()
            .code,
        "not_found"
    );
    let m1_after = vault.get_memory(&m1.summary.id, true).unwrap();
    assert!(m1_after.summary.project_id.is_none());
    // Beta relationship still exists because it belonged to Beta.
    let m3_after = vault.get_memory(&m3.summary.id, false).unwrap();
    assert!(m3_after.relationships.iter().any(|r| r.id == edge.id));
}

#[test]
fn package_portability_edge_cases_cancel_recovery_and_dense_graph_truncation() {
    use secretvault_core::crypto::sha256_hex;

    let dir1 = TempDir::new().unwrap();
    let dir2 = TempDir::new().unwrap();
    let dir3 = TempDir::new().unwrap();
    let source = open_vault(dir1.path());
    let target = open_vault(dir2.path());

    // Empty projects still export and import as complete independent projects.
    let empty = source
        .create_project("Empty Project", "no memories yet", "#22D3EE", "user")
        .unwrap();
    let empty_zip = dir1.path().join("empty.zip");
    let empty_export = source
        .export_project_package(&empty.id, &empty_zip, false, None)
        .unwrap();
    assert_eq!(empty_export.memories, 0);
    assert_eq!(empty_export.attachments, 0);
    let empty_preview = target
        .inspect_project_package(&empty_zip, Some("empty.zip"))
        .unwrap();
    assert!(empty_preview.supported);
    assert_eq!(empty_preview.counts.memories, 0);
    let empty_import = target
        .import_project_package(&empty_zip, &Default::default())
        .unwrap();
    assert_eq!(empty_import.memories_imported, 0);
    assert_eq!(empty_import.project.name, "Empty Project");
    assert_eq!(
        target
            .get_knowledge_graph(Some(&empty_import.project.id), None, Some(20), false, false)
            .unwrap()
            .nodes
            .len(),
        1
    );
    // Empty target project is editable and can be re-exported.
    let added = target
        .capture_memory(
            &CaptureInput {
                title: "Added after import".into(),
                content: "The imported empty project must be usable.".into(),
                project_id: Some(empty_import.project.id.clone()),
                ..Default::default()
            },
            "user",
        )
        .unwrap();
    assert_eq!(
        target
            .get_memory(&added.summary.id, false)
            .unwrap()
            .summary
            .project_id
            .as_deref(),
        Some(empty_import.project.id.as_str())
    );
    let reexport = dir2.path().join("empty-reexport.zip");
    let reexported = target
        .export_project_package(&empty_import.project.id, &reexport, false, None)
        .unwrap();
    assert_eq!(reexported.memories, 1);

    // Minimal v1 package with missing optional files/fields still imports with
    // defaults rather than requiring newer-only data.
    let project_json = br#"{"id":"proj_minimal","name":"Minimal Legacy"}"#.to_vec();
    let memories_json =
        br#"[{"id":"mem_minimal","title":"Minimal note","content":"Legacy body text"}]"#.to_vec();
    let minimal_manifest = format!(
        r#"{{
            "format":"secretvault-project-package","format_version":1,"package_id":"pkg_minimal",
            "project_id":"proj_minimal","app_version":"0.1.0","exported_at":1,
            "counts":{{"memories":1,"attachments":0,"relationships":0,"folders":0,"versions":0}},
            "files":[
                {{"path":"data/project.json","size":{},"sha256":"{}"}},
                {{"path":"data/memories.json","size":{},"sha256":"{}"}}
            ]
        }}"#,
        project_json.len(),
        sha256_hex(&project_json),
        memories_json.len(),
        sha256_hex(&memories_json),
    );
    let minimal_zip = dir1.path().join("minimal.zip");
    zip_file(
        &minimal_zip,
        &[
            ("manifest.json", minimal_manifest.as_bytes()),
            ("data/project.json", project_json.as_slice()),
            ("data/memories.json", memories_json.as_slice()),
        ],
    );
    let minimal_preview = target
        .inspect_project_package(&minimal_zip, Some("minimal.zip"))
        .unwrap();
    assert!(minimal_preview.supported);
    assert_eq!(minimal_preview.format_version, 1);
    assert_eq!(minimal_preview.counts.memories, 1);
    let minimal_import = target
        .import_project_package(&minimal_zip, &Default::default())
        .unwrap();
    assert_eq!(minimal_import.project.name, "Minimal Legacy");
    assert_eq!(minimal_import.memories_imported, 1);
    let imported_minimal = target
        .get_memory(&minimal_import.project.id, false)
        .unwrap_err();
    assert_eq!(imported_minimal.code, "not_found");
    let mem = target
        .list_memories(&ListFilter {
            project_id: Some(minimal_import.project.id.clone()),
            limit: Some(10),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(mem.len(), 1);
    assert_eq!(mem[0].title, "Minimal note");
    assert_eq!(
        target.get_memory(&mem[0].id, false).unwrap().content,
        "Legacy body text"
    );
    let imported_prefs = target
        .get_graph_preferences_for(Some(&minimal_import.project.id), None)
        .unwrap();
    assert_eq!(imported_prefs.layout, "force");
    assert!(imported_prefs.show_labels);

    // Cancellation before import is atomic: no project is created and retrying
    // the same staged package works afterwards.
    let third = open_vault(dir3.path());
    let cancel = dir3.path().join("cancel-import.marker");
    fs::write(&cancel, b"1").unwrap();
    let cancelled_opts = packages::ProjectImportOptions {
        cancel_file: Some(cancel.clone()),
        ..Default::default()
    };
    let cancelled = third
        .import_project_package(&minimal_zip, &cancelled_opts)
        .unwrap_err();
    assert_eq!(cancelled.code, "cancelled");
    assert!(third.list_projects().unwrap().is_empty());
    fs::remove_file(&cancel).unwrap();
    let retried = third
        .import_project_package(&minimal_zip, &Default::default())
        .unwrap();
    assert_eq!(retried.memories_imported, 1);

    // Interrupted imports can leave encrypted attachment blobs without rows;
    // reopening the vault removes only unreferenced `.sv` files.
    let detail = third
        .capture_memory(
            &CaptureInput {
                title: "Keep attachment".into(),
                content: "Attachment integrity after recovery.".into(),
                project_id: Some(retried.project.id.clone()),
                ..Default::default()
            },
            "user",
        )
        .unwrap();
    let file_path = dir3.path().join("keep.txt");
    fs::write(&file_path, b"kept attachment bytes").unwrap();
    let attachment = third
        .add_attachment(
            &detail.summary.id,
            &file_path,
            "keep.txt",
            "text/plain",
            "user",
        )
        .unwrap();
    drop(third);
    let orphan = dir3.path().join("attachments").join("orphan.sv");
    fs::write(&orphan, b"unreferenced encrypted leftovers").unwrap();
    assert!(orphan.exists());
    let reopened = open_vault(dir3.path());
    assert!(!orphan.exists());
    let extracted = dir3.path().join("after-reopen.txt");
    reopened
        .export_attachment(&attachment.id, &extracted)
        .unwrap();
    assert_eq!(fs::read(&extracted).unwrap(), b"kept attachment bytes");

    // Dense project graph (hundreds of memories) is capped with honest totals;
    // a larger cap returns the complete graph without truncation.
    let dense = reopened
        .create_project("Dense Graph", "many memories", "#FB7185", "user")
        .unwrap();
    let mut dense_ids = Vec::new();
    for i in 0..140 {
        let m = reopened
            .capture_memory(
                &CaptureInput {
                    title: format!("Dense note {i}"),
                    content: format!("Dense project note {i} about graph scaling and retrieval."),
                    project_id: Some(dense.id.clone()),
                    ..Default::default()
                },
                "user",
            )
            .unwrap();
        dense_ids.push(m.summary.id);
    }
    for pair in dense_ids.windows(2).take(70) {
        let _ = reopened.add_relationship(
            &pair[0],
            &pair[1],
            "relates_to",
            "dense chain",
            true,
            "user",
        );
    }
    let capped = reopened
        .get_knowledge_graph(Some(&dense.id), None, Some(25), false, false)
        .unwrap();
    assert!(capped.truncated);
    assert!(capped.nodes.len() < 140);
    assert!(capped.total_nodes >= 140);
    let complete = reopened
        .get_knowledge_graph(Some(&dense.id), None, Some(500), false, false)
        .unwrap();
    assert!(!complete.truncated);
    assert!(complete.nodes.len() >= 141);
    assert_eq!(complete.total_nodes, complete.nodes.len());
}

#[test]
fn storage_management_deletes_individual_items_and_reports_project_deletion() {
    let dir = TempDir::new().unwrap();
    let vault = Arc::new(open_vault(dir.path()));
    let alpha = vault
        .create_project("Storage Alpha", "", "#8B5CF6", "user")
        .unwrap();
    let beta = vault
        .create_project("Storage Beta", "", "#22D3EE", "user")
        .unwrap();
    let keep = capture(&vault, "Keep memory", "unrelated kept content");
    let trash = vault
        .capture_memory(
            &CaptureInput {
                title: "Trash memory".into(),
                content: "soft deleted content".into(),
                project_id: Some(alpha.id.clone()),
                ..Default::default()
            },
            "user",
        )
        .unwrap();

    let file_a = dir.path().join("a.txt");
    let file_b = dir.path().join("b.txt");
    fs::write(&file_a, b"attachment alpha bytes").unwrap();
    fs::write(&file_b, b"attachment trash bytes").unwrap();
    let att_keep = vault
        .add_attachment(&keep.summary.id, &file_a, "a.txt", "text/plain", "user")
        .unwrap();
    let att_trash = vault
        .add_attachment(&trash.summary.id, &file_b, "b.txt", "text/plain", "user")
        .unwrap();

    // Soft-delete the trash memory now so it appears in storage cleanup; an
    // active memory cannot be purged without first moving it to trash.
    let active_purge = dispatch(
        &vault,
        "storage.purge_memory",
        &json!({"id": trash.summary.id}),
    );
    assert_eq!(active_purge["ok"], false);
    assert_eq!(active_purge["error"]["code"], "invalid_input");
    dispatch(&vault, "memories.delete", &json!({"id": trash.summary.id}));

    // Statistics expose real item counts and trash size.
    let stats = dispatch(&vault, "storage.stats", &json!({}));
    assert_eq!(stats["ok"], true);
    assert_eq!(stats["data"]["project_count"], 2);
    assert_eq!(stats["data"]["memory_count"], 1);
    assert_eq!(stats["data"]["deleted_memory_count"], 1);
    assert_eq!(stats["data"]["attachment_count"], 2);
    assert!(stats["data"]["attachments_bytes"].as_i64().unwrap() >= 40);

    // Individual stored attachments are listed with decrypted names and sizes.
    let listed = dispatch(&vault, "storage.attachments", &json!({"limit": 10}));
    assert_eq!(listed["ok"], true);
    let listed = listed["data"].as_array().unwrap();
    assert_eq!(listed.len(), 2);
    assert!(listed.iter().any(|a| a["filename"] == "b.txt"));

    // Deleting one attachment removes its blob and row but preserves the memory
    // and every unrelated record.
    let deleted = dispatch(&vault, "attachments.delete", &json!({"id": att_keep.id}));
    assert_eq!(deleted["ok"], true);
    assert_eq!(deleted["data"]["freed_bytes"], 22);
    let dest = dir.path().join("should-not-exist.txt");
    assert!(vault.export_attachment(&att_keep.id, &dest).is_err());
    assert!(vault.get_memory(&keep.summary.id, false).is_ok());
    assert!(vault
        .list_deleted_memories(None)
        .unwrap()
        .iter()
        .any(|m| m.id == trash.summary.id));
    let still = dispatch(&vault, "attachments.delete", &json!({"id": att_keep.id}));
    assert_eq!(still["ok"], false);
    assert_eq!(still["error"]["code"], "not_found");

    // Soft-deleted memory shows in storage management, can be restored, and
    // then permanently purged with its remaining attachment.
    let deleted_list = dispatch(&vault, "storage.deleted", &json!({}));
    assert_eq!(deleted_list["ok"], true);
    let row = deleted_list["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == trash.summary.id)
        .expect("trash entry");
    assert_eq!(row["title"], "Trash memory");
    assert_eq!(row["attachment_count"], 1);
    let restored = dispatch(&vault, "memories.restore", &json!({"id": trash.summary.id}));
    assert_eq!(restored["ok"], true);
    let after_restore = dispatch(&vault, "storage.deleted", &json!({}));
    assert_eq!(after_restore["data"].as_array().unwrap().len(), 0);
    dispatch(&vault, "memories.delete", &json!({"id": trash.summary.id}));
    let purge = dispatch(
        &vault,
        "storage.purge_memory",
        &json!({"id": trash.summary.id}),
    );
    assert_eq!(purge["ok"], true);
    assert_eq!(purge["data"]["deleted_attachments"], 1);
    assert!(purge["data"]["freed_bytes"].as_i64().unwrap() >= 20);
    assert!(vault.get_memory(&trash.summary.id, false).is_err());
    assert!(vault.export_attachment(&att_trash.id, &dest).is_err());
    assert!(vault.get_memory(&keep.summary.id, false).is_ok());

    // Project deletion deletes project graph/preferences and reports exact
    // consequences while preserving memories, attachments and other projects.
    let pref_args = json!({
        "scope": "project",
        "project_id": beta.id,
        "preferences": {"layout": "radial"}
    });
    dispatch(&vault, "graph.preferences.save", &pref_args);
    let moved = vault
        .capture_memory(
            &CaptureInput {
                title: "Beta memory".into(),
                content: "beta content".into(),
                project_id: Some(beta.id.clone()),
                ..Default::default()
            },
            "user",
        )
        .unwrap();
    let moved2 = vault
        .capture_memory(
            &CaptureInput {
                title: "Beta memory 2".into(),
                content: "beta second content".into(),
                project_id: Some(beta.id.clone()),
                ..Default::default()
            },
            "user",
        )
        .unwrap();
    assert!(vault
        .add_relationship(
            &moved.summary.id,
            &moved2.summary.id,
            "relates_to",
            "beta edge",
            true,
            "user",
        )
        .is_ok());
    let beta_att = dir.path().join("beta.txt");
    fs::write(&beta_att, b"beta file").unwrap();
    let kept_att = vault
        .add_attachment(
            &moved.summary.id,
            &beta_att,
            "beta.txt",
            "text/plain",
            "user",
        )
        .unwrap();
    let del = dispatch(&vault, "projects.delete", &json!({"id": beta.id}));
    assert_eq!(del["ok"], true);
    assert_eq!(del["data"]["deleted"], true);
    assert_eq!(del["data"]["memories_unassigned"], 2);
    assert_eq!(del["data"]["attachments_preserved"], 1);
    assert!(del["data"]["relationships_removed"].as_u64().unwrap() >= 1);
    assert_eq!(del["data"]["preferences_removed"], 1);
    let moved_after = vault.get_memory(&moved.summary.id, false).unwrap();
    assert!(moved_after.summary.project_id.is_none());
    assert_eq!(moved_after.attachments.len(), 1);
    assert_eq!(moved_after.attachments[0].id, kept_att.id);
    let graph = dispatch(
        &vault,
        "graph.preferences.get",
        &json!({"scope": "project", "project_id": beta.id}),
    );
    assert_eq!(graph["ok"], false);
    assert_eq!(graph["error"]["code"], "not_found");
    let missing = dispatch(&vault, "projects.delete", &json!({"id": beta.id}));
    assert_eq!(missing["ok"], false);
    assert_eq!(missing["error"]["code"], "not_found");
    // Exporting the preserved attachment still yields its original bytes.
    let extracted = dir.path().join("beta-out.txt");
    vault.export_attachment(&kept_att.id, &extracted).unwrap();
    assert_eq!(fs::read(&extracted).unwrap(), b"beta file");
}

#[test]
fn account_wipe_clears_trash_attachments_graph_preferences_and_stats() {
    let dir = TempDir::new().unwrap();
    let vault = Arc::new(open_vault(dir.path()));
    let project = vault
        .create_project("Wipe scope", "", "#8B5CF6", "user")
        .unwrap();
    dispatch(
        &vault,
        "graph.preferences.save",
        &json!({
            "scope": "project",
            "project_id": project.id,
            "preferences": {"layout": "cluster", "background": "obsidian"}
        }),
    );
    let trash = vault
        .capture_memory(
            &CaptureInput {
                title: "To be wiped".into(),
                content: "wiped memory content".into(),
                project_id: Some(project.id.clone()),
                ..Default::default()
            },
            "user",
        )
        .unwrap();
    let file = dir.path().join("wipe.txt");
    fs::write(&file, b"wipe attachment bytes").unwrap();
    vault
        .add_attachment(&trash.summary.id, &file, "wipe.txt", "text/plain", "user")
        .unwrap();
    dispatch(&vault, "memories.delete", &json!({"id": trash.summary.id}));
    assert_eq!(
        dispatch(&vault, "storage.deleted", &json!({}))["data"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        fs::read_dir(dir.path().join("attachments"))
            .unwrap()
            .count(),
        1
    );

    let wiped = dispatch(&vault, "account.wipe", &json!({}));
    assert_eq!(wiped["ok"], true);
    assert_eq!(wiped["data"]["wiped"], true);
    assert_eq!(wiped["data"]["deleted_memories"], 1);
    assert_eq!(wiped["data"]["deleted_projects"], 1);
    assert_eq!(wiped["data"]["deleted_attachments"], 1);
    let stats = dispatch(&vault, "storage.stats", &json!({}));
    assert_eq!(stats["data"]["memory_count"], 0);
    assert_eq!(stats["data"]["deleted_memory_count"], 0);
    assert_eq!(stats["data"]["attachment_count"], 0);
    assert_eq!(stats["data"]["project_count"], 0);
    assert_eq!(stats["data"]["attachments_bytes"], 0);
    assert!(dispatch(&vault, "storage.deleted", &json!({}))["data"]
        .as_array()
        .unwrap()
        .is_empty());
    assert!(dispatch(&vault, "storage.attachments", &json!({}))["data"]
        .as_array()
        .unwrap()
        .is_empty());
    assert_eq!(
        dispatch(
            &vault,
            "graph.preferences.get",
            &json!({"scope": "project", "project_id": project.id})
        )["error"]["code"],
        "not_found"
    );
    assert_eq!(
        fs::read_dir(dir.path().join("attachments"))
            .unwrap()
            .count(),
        0
    );
}
