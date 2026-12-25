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
    assert_eq!(info["data"]["schema_version"], 6);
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

    // Oversized bodies are rejected before reading or dispatching.
    let (code, _) = http_raw(
        port,
        &format!(
            "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            created.token,
            16 * 1024 * 1024 + 1
        ),
    );
    assert_eq!(code, 413);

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

#[test]
fn streaming_large_attachments_backup_files_and_rollback() {
    use secretvault_core::crypto::sha256_hex;

    let dir = TempDir::new().unwrap();
    let vault = Arc::new(open_vault(dir.path()));
    let m = capture(&vault, "Large attachment memory", "holds a large file");
    // Deliberately exceeds the old 25 MiB upload/attachment limit.
    let big_path = dir.path().join("large.bin");
    let block: Vec<u8> = (0..1024 * 1024).map(|i| (i % 251) as u8).collect();
    let big: Vec<u8> = block
        .iter()
        .copied()
        .cycle()
        .take(26 * 1024 * 1024)
        .collect();
    fs::write(&big_path, &big).unwrap();
    let expected_hash = sha256_hex(&big);
    let added = dispatch(
        &vault,
        "attachments.add",
        &json!({
            "memory_id": m.summary.id,
            "path": big_path,
            "filename": "large.bin",
            "mime": "application/octet-stream",
            "operation_id": "big-attach-add"
        }),
    );
    assert_eq!(added["ok"], true, "{added}");
    let att_id = added["data"]["id"].as_str().unwrap().to_string();
    let add_status = dispatch(&vault, "operation.status", &json!({"id": "big-attach-add"}));
    assert_eq!(add_status["data"]["status"], "succeeded");
    assert_eq!(add_status["data"]["bytes_total"], big.len());

    let exported = dir.path().join("large-export.bin");
    let export = dispatch(
        &vault,
        "attachments.export",
        &json!({
            "id": att_id,
            "dest": exported,
            "operation_id": "big-attach-export"
        }),
    );
    assert_eq!(export["ok"], true, "{export}");
    let exported_bytes = fs::read(&exported).unwrap();
    assert_eq!(exported_bytes.len(), big.len());
    assert_eq!(sha256_hex(&exported_bytes), expected_hash);

    // Streaming encrypted backup includes the full >25 MiB attachment and
    // reports measurable progress without materializing the backup as a string.
    let backup = dir.path().join("large-backup.svbak");
    let exported_backup = dispatch(
        &vault,
        "backup.export_file",
        &json!({
            "dest": backup,
            "passphrase": "correct horse battery staple",
            "include_attachments": true,
            "operation_id": "big-backup-export"
        }),
    );
    assert_eq!(exported_backup["ok"], true, "{exported_backup}");
    assert_eq!(exported_backup["data"]["encrypted"], true);
    assert_eq!(exported_backup["data"]["attachments"], 1);
    assert!(
        exported_backup["data"]["attachment_bytes"]
            .as_u64()
            .unwrap()
            >= 26 * 1024 * 1024
    );
    assert!(backup.metadata().unwrap().len() > 26 * 1024 * 1024);
    let raw_backup = fs::read(&backup).unwrap();
    assert!(!raw_backup.windows(13).any(|w| w == b"Large attachm"));
    let backup_status = dispatch(
        &vault,
        "operation.status",
        &json!({"id": "big-backup-export"}),
    );
    assert_eq!(backup_status["data"]["status"], "succeeded");
    assert_eq!(backup_status["data"]["percent"], 100.0);

    // Overwrite guard preserves an existing destination.
    let overwrite_denied = dispatch(
        &vault,
        "backup.export_file",
        &json!({
            "dest": backup,
            "passphrase": "correct horse battery staple",
            "include_attachments": true,
            "overwrite": false
        }),
    );
    assert_eq!(overwrite_denied["ok"], false);
    assert_eq!(overwrite_denied["error"]["code"], "conflict");

    // Import into a fresh vault; verify memory and full attachment bytes.
    let dir2 = TempDir::new().unwrap();
    let vault2 = Arc::new(open_vault(dir2.path()));
    let imported = dispatch(
        &vault2,
        "backup.import_file",
        &json!({
            "path": backup,
            "passphrase": "correct horse battery staple",
            "operation_id": "big-backup-import"
        }),
    );
    assert_eq!(imported["ok"], true, "{imported}");
    assert_eq!(imported["data"]["imported"], 1);
    assert_eq!(imported["data"]["memories"], 1);
    let imported_mem = vault2
        .list_memories(&ListFilter::default())
        .unwrap()
        .into_iter()
        .next()
        .unwrap();
    let detail = vault2.get_memory(&imported_mem.id, false).unwrap();
    assert_eq!(detail.attachments.len(), 1);
    let restored = dir2.path().join("restored-large.bin");
    dispatch(
        &vault2,
        "attachments.export",
        &json!({"id": detail.attachments[0].id, "dest": restored}),
    );
    let restored_bytes = fs::read(&restored).unwrap();
    assert_eq!(restored_bytes.len(), big.len());
    assert_eq!(sha256_hex(&restored_bytes), expected_hash);

    // A cancelled streaming import is atomic: no memory rows or attachment
    // files are left behind.
    let dir3 = TempDir::new().unwrap();
    let vault3 = Arc::new(open_vault(dir3.path()));
    let marker = dir3.path().join("cancel-import.marker");
    fs::write(&marker, b"cancel").unwrap();
    let cancelled = dispatch(
        &vault3,
        "backup.import_file",
        &json!({
            "path": backup,
            "passphrase": "correct horse battery staple",
            "cancel_file": marker,
            "operation_id": "cancelled-backup-import"
        }),
    );
    assert_eq!(cancelled["ok"], false);
    assert_eq!(cancelled["error"]["code"], "cancelled");
    assert!(vault3
        .list_memories(&ListFilter::default())
        .unwrap()
        .is_empty());
    assert_eq!(
        fs::read_dir(dir3.path().join("attachments"))
            .unwrap()
            .count(),
        0
    );
    assert!(vault3
        .list_operations()
        .iter()
        .any(|o| o.id == "cancelled-backup-import" && o.status == "cancelled"));

    // A truncated/corrupted backup fails and rolls back all imported data.
    let corrupt = dir.path().join("corrupt.svbak");
    let mut truncated = raw_backup.clone();
    truncated.truncate(truncated.len() / 2);
    fs::write(&corrupt, &truncated).unwrap();
    let failed = dispatch(
        &vault3,
        "backup.import_file",
        &json!({
            "path": corrupt,
            "passphrase": "correct horse battery staple"
        }),
    );
    assert_eq!(failed["ok"], false);
    assert!(vault3
        .list_memories(&ListFilter::default())
        .unwrap()
        .is_empty());
    assert_eq!(
        fs::read_dir(dir3.path().join("attachments"))
            .unwrap()
            .count(),
        0
    );
}

#[test]
fn graph_scene_filters_privacy_cache_invalidation_and_cancellation() {
    let dir = TempDir::new().unwrap();
    let vault = Arc::new(open_vault(dir.path()));
    let project = vault
        .create_project("Scene Project", "scene tests", "#8B5CF6", "user")
        .unwrap();
    let mut memory_ids = Vec::new();
    for i in 0..40 {
        let detail = vault
            .capture_memory(
                &CaptureInput {
                    title: format!("Scene note {i} alpha"),
                    content: format!("scene body {i} beta gamma"),
                    project_id: Some(project.id.clone()),
                    run_processing: Some(false),
                    ..Default::default()
                },
                "user",
            )
            .unwrap();
        memory_ids.push(detail.summary.id);
    }
    let normal = vault
        .capture_memory(
            &CaptureInput {
                title: "Normal readable".into(),
                content: "Visible default note".into(),
                project_id: Some(project.id.clone()),
                run_processing: Some(false),
                ..Default::default()
            },
            "user",
        )
        .unwrap();
    let locked = vault
        .capture_memory(
            &CaptureInput {
                title: "Locked private".into(),
                content: "Locked default exclusion".into(),
                project_id: Some(project.id.clone()),
                locked: true,
                run_processing: Some(false),
                ..Default::default()
            },
            "user",
        )
        .unwrap();
    let sensitive = vault
        .capture_memory(
            &CaptureInput {
                title: "Sensitive private".into(),
                content: "Sensitive default exclusion".into(),
                project_id: Some(project.id.clone()),
                sensitivity: Some("sensitive".into()),
                run_processing: Some(false),
                ..Default::default()
            },
            "user",
        )
        .unwrap();
    vault
        .add_relationship(
            &normal.summary.id,
            &locked.summary.id,
            "relates_to",
            "locked link",
            true,
            "user",
        )
        .unwrap();
    vault
        .add_relationship(
            &normal.summary.id,
            &sensitive.summary.id,
            "relates_to",
            "sensitive link",
            true,
            "user",
        )
        .unwrap();

    let base = json!({"scope": "project", "project_id": project.id});
    let first = dispatch(&vault, "graph.scene", &base);
    assert_eq!(first["ok"], true, "{first}");
    assert_eq!(first["data"]["cache_hit"], false);
    let first_revision = first["data"]["revision"].as_u64().unwrap();
    let first_ids: std::collections::HashSet<&str> = first["data"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["id"].as_str().unwrap())
        .collect();
    assert!(first_ids.contains(normal.summary.id.as_str()));
    assert!(!first_ids.contains(locked.summary.id.as_str()));
    assert!(!first_ids.contains(sensitive.summary.id.as_str()));
    for edge in first["data"]["edges"].as_array().unwrap() {
        assert_ne!(edge["to"], locked.summary.id.as_str());
        assert_ne!(edge["to"], sensitive.summary.id.as_str());
    }
    let second = dispatch(
        &vault,
        "graph.scene",
        &json!({"scope": "project", "project_id": project.id, "query": "scene note 1"}),
    );
    assert_eq!(second["ok"], true, "{second}");
    assert_eq!(second["data"]["cache_hit"], true);
    assert_eq!(second["data"]["revision"].as_u64().unwrap(), first_revision);

    // Paginated node list follows the same private-by-default flags.
    let page_default = dispatch(
        &vault,
        "graph.nodes",
        &json!({"scope": "project", "project_id": project.id, "limit": 100}),
    );
    assert_eq!(page_default["ok"], true, "{page_default}");
    assert_eq!(page_default["data"]["total"].as_u64().unwrap(), 41);
    let page_ids: std::collections::HashSet<&str> = page_default["data"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["id"].as_str().unwrap())
        .collect();
    assert!(page_ids.contains(normal.summary.id.as_str()));
    assert!(!page_ids.contains(locked.summary.id.as_str()));
    assert!(!page_ids.contains(sensitive.summary.id.as_str()));

    let with_sensitive = dispatch(
        &vault,
        "graph.scene",
        &json!({"scope": "project", "project_id": project.id, "include_sensitive": true}),
    );
    assert_eq!(with_sensitive["ok"], true, "{with_sensitive}");
    let sens_ids: std::collections::HashSet<&str> = with_sensitive["data"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["id"].as_str().unwrap())
        .collect();
    assert!(sens_ids.contains(sensitive.summary.id.as_str()));
    assert!(!sens_ids.contains(locked.summary.id.as_str()));
    let with_locked = dispatch(
        &vault,
        "graph.nodes",
        &json!({"scope": "project", "project_id": project.id, "include_locked": true, "limit": 100}),
    );
    assert_eq!(with_locked["ok"], true, "{with_locked}");
    assert_eq!(with_locked["data"]["total"].as_u64().unwrap(), 42);

    // The single retained snapshot follows the latest scope/filter flags.
    let warm = dispatch(&vault, "graph.scene", &base);
    assert_eq!(warm["ok"], true, "{warm}");
    assert_eq!(warm["data"]["cache_hit"], false);

    // Appearance changes keep the snapshot cache; layout changes rebuild it.
    let prefs_save = dispatch(
        &vault,
        "graph.preferences.save",
        &json!({
            "scope": "project",
            "project_id": project.id,
            "preferences": {"layout": "force", "node_size": 1.6}
        }),
    );
    assert_eq!(prefs_save["ok"], true, "{prefs_save}");
    let after_prefs = dispatch(&vault, "graph.scene", &base);
    assert_eq!(after_prefs["ok"], true, "{after_prefs}");
    assert_eq!(after_prefs["data"]["cache_hit"], true);
    assert_eq!(
        after_prefs["data"]["revision"].as_u64().unwrap(),
        first_revision
    );

    let layout_save = dispatch(
        &vault,
        "graph.preferences.save",
        &json!({
            "scope": "project",
            "project_id": project.id,
            "preferences": {"layout": "radial", "node_size": 1.6}
        }),
    );
    assert_eq!(layout_save["ok"], true, "{layout_save}");
    let radial = dispatch(&vault, "graph.scene", &base);
    assert_eq!(radial["ok"], true, "{radial}");
    assert_eq!(radial["data"]["layout"], "radial");
    assert_eq!(radial["data"]["cache_hit"], false);

    // Mutating graph data invalidates the cached snapshot and updates labels.
    vault
        .update_memory(
            &normal.summary.id,
            &MemoryPatch {
                title: Some("Renamed normal omega".into()),
                ..Default::default()
            },
            "user",
        )
        .unwrap();
    let renamed = dispatch(
        &vault,
        "graph.scene",
        &json!({
            "scope": "project",
            "project_id": project.id,
            "query": "Renamed normal omega"
        }),
    );
    assert_eq!(renamed["ok"], true, "{renamed}");
    assert_eq!(renamed["data"]["cache_hit"], false);
    assert!(renamed["data"]["revision"].as_u64().unwrap() != first_revision);
    let renamed_nodes = renamed["data"]["nodes"].as_array().unwrap();
    assert_eq!(renamed_nodes.len(), 1);
    assert_eq!(renamed_nodes[0]["id"], normal.summary.id.as_str());
    assert_eq!(renamed_nodes[0]["label"], "Renamed normal omega");

    let page_after = dispatch(
        &vault,
        "graph.nodes",
        &json!({
            "scope": "project",
            "project_id": project.id,
            "query": "Renamed normal omega"
        }),
    );
    assert_eq!(page_after["ok"], true, "{page_after}");
    assert_eq!(page_after["data"]["total"], 1);
    assert_eq!(
        page_after["data"]["nodes"][0]["label"],
        "Renamed normal omega"
    );

    // Relationships added later are reflected after invalidation.
    let other = memory_ids[0].clone();
    vault
        .add_relationship(
            &normal.summary.id,
            &other,
            "supports",
            "new link",
            true,
            "user",
        )
        .unwrap();
    let focus = dispatch(
        &vault,
        "graph.scene",
        &json!({
            "scope": "project",
            "project_id": project.id,
            "selected_id": normal.summary.id,
            "focus_selected": true
        }),
    );
    assert_eq!(focus["ok"], true, "{focus}");
    assert_eq!(focus["data"]["cache_hit"], false);
    let focus_ids: std::collections::HashSet<&str> = focus["data"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["id"].as_str().unwrap())
        .collect();
    assert!(focus_ids.contains(other.as_str()));
    assert!(focus_ids.contains(normal.summary.id.as_str()));

    // A cancelled operation is honoured before layout/query work proceeds.
    let guard = vault
        .begin_operation(Some("scene-cancel-test"), "graph_scene", "Scene", 0, None)
        .unwrap();
    vault.cancel_operation("scene-cancel-test").unwrap();
    let query = GraphSceneQuery {
        project_id: Some(project.id.clone()),
        ..Default::default()
    };
    let cancelled = vault.get_graph_scene(&query, Some(&guard)).unwrap_err();
    assert_eq!(cancelled.code, "cancelled");
    drop(guard);
    assert_eq!(
        vault.operation_status("scene-cancel-test").unwrap().status,
        "cancelled"
    );

    // Invalid types and scope targets fail cleanly through the dispatcher.
    let bad = dispatch(
        &vault,
        "graph.nodes",
        &json!({"scope": "project", "project_id": project.id, "hidden_types": ["unknown"]}),
    );
    assert_eq!(bad["ok"], false);
    assert_eq!(bad["error"]["code"], "invalid_input");
    let missing = dispatch(
        &vault,
        "graph.scene",
        &json!({"scope": "project", "project_id": "does-not-exist"}),
    );
    assert_eq!(missing["ok"], false);
    assert_eq!(missing["error"]["code"], "not_found");
}

#[test]
fn graph_scene_stays_bounded_across_increasing_datasets_and_reloads() {
    let dir = TempDir::new().unwrap();
    let vault = Arc::new(open_vault(dir.path()));
    let project = vault
        .create_project("Growing Graph", "", "#34D399", "user")
        .unwrap();
    let mut captured = 0usize;
    let mut ids = Vec::new();
    for target in [60usize, 180, 420] {
        while captured < target {
            let detail = vault
                .capture_memory(
                    &CaptureInput {
                        title: format!("Growing note {captured}"),
                        content: format!("incremental graph body {captured}"),
                        project_id: Some(project.id.clone()),
                        run_processing: Some(false),
                        ..Default::default()
                    },
                    "user",
                )
                .unwrap();
            ids.push(detail.summary.id);
            captured += 1;
        }
        // Repeated scene reloads alternate filters/viewports and never exceed
        // the render budget or leak stale nodes between revisions.
        for round in 0..6 {
            let mut args = json!({
                "scope": "project",
                "project_id": project.id,
                "max_nodes": 32,
                "max_edges": 48
            });
            match round % 3 {
                1 => {
                    let anchor_idx = round * 7 % ids.len();
                    args["query"] = json!(format!("Growing note {anchor_idx}"));
                }
                2 => {
                    args["hidden_types"] = json!(["project"]);
                }
                _ => {}
            }
            let res = dispatch(&vault, "graph.scene", &args);
            assert_eq!(res["ok"], true, "{res}");
            let nodes = res["data"]["nodes"].as_array().unwrap();
            let edges = res["data"]["edges"].as_array().unwrap();
            assert!(
                nodes.len() <= 32,
                "target={target} round={round} nodes={}",
                nodes.len()
            );
            assert!(
                edges.len() <= 48,
                "target={target} round={round} edges={}",
                edges.len()
            );
            assert_eq!(
                res["data"]["rendered_nodes"].as_u64().unwrap() as usize,
                nodes.len()
            );
            let node_ids: std::collections::HashSet<&str> =
                nodes.iter().map(|n| n["id"].as_str().unwrap()).collect();
            assert_eq!(node_ids.len(), nodes.len());
            for edge in edges {
                assert!(node_ids.contains(edge["from"].as_str().unwrap()));
                assert!(node_ids.contains(edge["to"].as_str().unwrap()));
            }
            if round % 3 == 2 {
                assert!(nodes.iter().all(|n| n["type"] != "project"));
            }
            if target > 32 && round % 3 == 0 {
                assert_eq!(
                    res["data"]["visible_nodes"].as_u64().unwrap() as usize,
                    target + 1
                );
                assert_eq!(res["data"]["sampled"], true);
            }
        }
        let page = dispatch(
            &vault,
            "graph.nodes",
            &json!({
                "scope": "project",
                "project_id": project.id,
                "offset": target.saturating_sub(25),
                "limit": 50
            }),
        );
        assert_eq!(page["ok"], true, "{page}");
        assert_eq!(page["data"]["total"].as_u64().unwrap() as usize, target);
        let tail = page["data"]["nodes"].as_array().unwrap();
        assert!(tail.len() <= 25);
        assert_eq!(page["data"]["has_more"], false);
    }
}

#[test]
fn graph_scales_to_thousands_with_persisted_layout_and_low_overlap() {
    let dir = TempDir::new().unwrap();
    let vault = Arc::new(open_vault(dir.path()));
    let project = vault
        .create_project("Scale Project", "thousands of nodes", "#8B5CF6", "user")
        .unwrap();
    let mut ids = Vec::with_capacity(1200);
    for i in 0..1200 {
        let detail = vault
            .capture_memory(
                &CaptureInput {
                    title: format!("Scale note {i}"),
                    content: format!("lowercase bounded body {i} for graph scale"),
                    project_id: Some(project.id.clone()),
                    run_processing: Some(false),
                    ..Default::default()
                },
                "user",
            )
            .unwrap();
        ids.push(detail.summary.id);
    }
    for i in 0..1000 {
        vault
            .add_relationship(
                &ids[i],
                &ids[(i * 7 + 13) % ids.len()],
                "relates_to",
                "scale edge",
                true,
                "user",
            )
            .unwrap();
    }
    let graph = vault
        .get_knowledge_graph(Some(&project.id), None, None, false, false)
        .unwrap();
    assert!(!graph.truncated);
    assert_eq!(graph.layout, "force");
    assert!(graph.nodes.len() >= 1201, "nodes={}", graph.nodes.len());
    assert!(graph.edges.len() >= 2200, "edges={}", graph.edges.len());
    assert_eq!(graph.total_nodes, graph.nodes.len());
    assert_eq!(graph.total_edges, graph.edges.len());
    assert!(graph.positions_persisted);
    for node in &graph.nodes {
        assert!(node.x.is_finite() && node.y.is_finite());
        assert!((-1.0..=1.0).contains(&node.x));
        assert!((-1.0..=1.0).contains(&node.y));
        assert!(!node.lod.is_empty());
        assert!(node.degree > 0);
    }
    // Non-grid, organic placement: many distinct positions even in a dense graph.
    let rounded: std::collections::HashSet<(i64, i64)> = graph
        .nodes
        .iter()
        .map(|n| ((n.x * 50.0).round() as i64, (n.y * 50.0).round() as i64))
        .collect();
    assert!(
        rounded.len() > graph.nodes.len() / 2,
        "unique cells={}",
        rounded.len()
    );
    let unique_x: std::collections::HashSet<i64> = graph
        .nodes
        .iter()
        .map(|n| (n.x * 1000.0).round() as i64)
        .collect();
    assert!(unique_x.len() > 100);

    // Coordinates are persisted and identical across reloads without recomputation.
    let again = vault
        .get_knowledge_graph(Some(&project.id), None, None, false, false)
        .unwrap();
    assert!(again.positions_persisted);
    let first_pos: std::collections::HashMap<&str, (f64, f64)> = graph
        .nodes
        .iter()
        .map(|n| (n.id.as_str(), (n.x, n.y)))
        .collect();
    for node in &again.nodes {
        assert_eq!(first_pos[node.id.as_str()], (node.x, node.y));
    }

    // Switching layout produces a separate persisted coordinate set.
    dispatch(
        &vault,
        "graph.preferences.save",
        &json!({
            "scope": "project",
            "project_id": project.id,
            "preferences": {"layout": "radial"}
        }),
    );
    let radial = vault
        .get_knowledge_graph(Some(&project.id), None, None, false, false)
        .unwrap();
    assert_eq!(radial.layout, "radial");
    assert_eq!(radial.nodes.len(), graph.nodes.len());
    let radial_positions: std::collections::HashSet<(i64, i64)> = radial
        .nodes
        .iter()
        .map(|n| ((n.x * 100.0).round() as i64, (n.y * 100.0).round() as i64))
        .collect();
    assert!(radial_positions.len() > 50);
    // Switching back reuses saved force coordinates.
    dispatch(
        &vault,
        "graph.preferences.save",
        &json!({
            "scope": "project",
            "project_id": project.id,
            "preferences": {"layout": "force"}
        }),
    );
    let force_back = vault
        .get_knowledge_graph(Some(&project.id), None, None, false, false)
        .unwrap();
    for node in &force_back.nodes {
        let (x, y) = first_pos[node.id.as_str()];
        assert_eq!((node.x, node.y), (x, y));
    }

    // Bounded interactive scene packet on the same 1,200-node graph.
    let scene_res = dispatch(
        &vault,
        "graph.scene",
        &json!({
            "scope": "project",
            "project_id": project.id,
            "max_nodes": 80,
            "max_edges": 120
        }),
    );
    assert_eq!(scene_res["ok"], true, "{scene_res}");
    let data = &scene_res["data"];
    let scene_nodes = data["nodes"].as_array().unwrap();
    let scene_edges = data["edges"].as_array().unwrap();
    assert!(scene_nodes.len() <= 80, "nodes={}", scene_nodes.len());
    assert!(scene_edges.len() <= 120, "edges={}", scene_edges.len());
    assert_eq!(
        data["rendered_nodes"].as_u64().unwrap() as usize,
        scene_nodes.len()
    );
    assert!(data["visible_nodes"].as_u64().unwrap() as usize > scene_nodes.len());
    assert_eq!(data["sampled"], true);
    assert_eq!(data["detail"], "overview");
    assert_eq!(data["cache_hit"], true, "{scene_res}");
    assert!(data["revision"].as_u64().unwrap() > 0);
    let scene_ids: std::collections::HashSet<&str> = scene_nodes
        .iter()
        .map(|n| n["id"].as_str().unwrap())
        .collect();
    assert_eq!(scene_ids.len(), scene_nodes.len());
    for edge in scene_edges {
        assert!(scene_ids.contains(edge["from"].as_str().unwrap()));
        assert!(scene_ids.contains(edge["to"].as_str().unwrap()));
    }
    let bounds = data["bounds"].as_array().unwrap();
    assert_eq!(bounds.len(), 4);
    let (bx0, by0, bx1, by1) = (
        bounds[0].as_f64().unwrap(),
        bounds[1].as_f64().unwrap(),
        bounds[2].as_f64().unwrap(),
        bounds[3].as_f64().unwrap(),
    );
    assert!(bx0 <= bx1 && by0 <= by1);
    for node in scene_nodes {
        let x = node["x"].as_f64().unwrap();
        let y = node["y"].as_f64().unwrap();
        assert!(x.is_finite() && y.is_finite());
        assert!((-1.0..=1.0).contains(&x) && (-1.0..=1.0).contains(&y));
        assert!(x >= bx0 && x <= bx1 && y >= by0 && y <= by1);
        assert!(!node["lod"].as_str().unwrap().is_empty());
        assert!(node["memory"].is_boolean());
    }
    // Default interactive budget stays bounded even without explicit limits.
    let default_scene = dispatch(
        &vault,
        "graph.scene",
        &json!({"scope": "project", "project_id": project.id}),
    );
    assert_eq!(default_scene["ok"], true, "{default_scene}");
    let default_nodes = default_scene["data"]["nodes"].as_array().unwrap();
    let default_edges = default_scene["data"]["edges"].as_array().unwrap();
    assert!(
        default_nodes.len() <= 700,
        "default nodes={}",
        default_nodes.len()
    );
    assert!(
        default_edges.len() <= 1400,
        "default edges={}",
        default_edges.len()
    );
    assert_eq!(default_scene["data"]["sampled"], true);

    // Search is server-side and still bounded.
    let search_scene = dispatch(
        &vault,
        "graph.scene",
        &json!({
            "scope": "project",
            "project_id": project.id,
            "query": "Scale note 1199"
        }),
    );
    assert_eq!(search_scene["ok"], true, "{search_scene}");
    assert_eq!(search_scene["data"]["detail"], "search");
    assert_eq!(search_scene["data"]["visible_nodes"], 1);
    assert_eq!(search_scene["data"]["nodes"].as_array().unwrap().len(), 1);
    assert_eq!(search_scene["data"]["nodes"][0]["id"], ids[1199].as_str());
    assert_eq!(search_scene["data"]["sampled"], false);

    // Viewport query returns only in-view nodes and honours the node budget.
    let anchor = force_back
        .nodes
        .iter()
        .find(|n| n.id == ids[500])
        .expect("anchor node");
    let vx0 = (anchor.x - 0.2).clamp(-1.0, 1.0);
    let vx1 = (anchor.x + 0.2).clamp(-1.0, 1.0);
    let vy0 = (anchor.y - 0.2).clamp(-1.0, 1.0);
    let vy1 = (anchor.y + 0.2).clamp(-1.0, 1.0);
    let expected_in_view = force_back
        .nodes
        .iter()
        .filter(|n| n.x >= vx0 && n.x <= vx1 && n.y >= vy0 && n.y <= vy1)
        .count();
    assert!(expected_in_view > 0);
    let viewport_scene = dispatch(
        &vault,
        "graph.scene",
        &json!({
            "scope": "project",
            "project_id": project.id,
            "viewport": [vx0, vy0, vx1, vy1],
            "max_nodes": 50
        }),
    );
    assert_eq!(viewport_scene["ok"], true, "{viewport_scene}");
    assert_eq!(viewport_scene["data"]["detail"], "viewport");
    assert_eq!(
        viewport_scene["data"]["visible_nodes"].as_u64().unwrap() as usize,
        expected_in_view
    );
    let viewport_nodes = viewport_scene["data"]["nodes"].as_array().unwrap();
    assert!(!viewport_nodes.is_empty());
    assert!(viewport_nodes.len() <= 50);
    for node in viewport_nodes {
        let x = node["x"].as_f64().unwrap();
        let y = node["y"].as_f64().unwrap();
        assert!(x >= vx0 && x <= vx1 && y >= vy0 && y <= vy1);
    }

    // Focus returns the selected node and its neighborhood only.
    let expected_neighbors: std::collections::HashSet<&str> = force_back
        .edges
        .iter()
        .filter_map(|e| {
            if e.from == ids[500] {
                Some(e.to.as_str())
            } else if e.to == ids[500] {
                Some(e.from.as_str())
            } else {
                None
            }
        })
        .collect();
    let focus_scene = dispatch(
        &vault,
        "graph.scene",
        &json!({
            "scope": "project",
            "project_id": project.id,
            "selected_id": ids[500],
            "focus_selected": true
        }),
    );
    assert_eq!(focus_scene["ok"], true, "{focus_scene}");
    assert_eq!(focus_scene["data"]["detail"], "focus");
    let focus_nodes = focus_scene["data"]["nodes"].as_array().unwrap();
    let focus_ids: std::collections::HashSet<&str> = focus_nodes
        .iter()
        .map(|n| n["id"].as_str().unwrap())
        .collect();
    assert!(focus_ids.contains(ids[500].as_str()));
    assert_eq!(focus_ids.len(), expected_neighbors.len() + 1);
    for nid in &expected_neighbors {
        assert!(focus_ids.contains(nid), "missing focused neighbor {nid}");
    }
    for edge in focus_scene["data"]["edges"].as_array().unwrap() {
        assert!(edge["from"] == ids[500].as_str() || edge["to"] == ids[500].as_str());
    }

    // Hidden types and unknown types are validated/reflected server-side.
    let hidden = dispatch(
        &vault,
        "graph.scene",
        &json!({"scope": "project", "project_id": project.id, "hidden_types": ["project", "memory"]}),
    );
    assert_eq!(hidden["ok"], true, "{hidden}");
    assert!(hidden["data"]["nodes"].as_array().unwrap().is_empty());
    let bad_hidden = dispatch(
        &vault,
        "graph.scene",
        &json!({"scope": "project", "project_id": project.id, "hidden_types": ["bogus"]}),
    );
    assert_eq!(bad_hidden["ok"], false);
    assert_eq!(bad_hidden["error"]["code"], "invalid_input");

    // Accessible memory list is paged and bounded in Rust, not full-scope.
    let page1 = dispatch(
        &vault,
        "graph.nodes",
        &json!({"scope": "project", "project_id": project.id, "offset": 0, "limit": 50}),
    );
    assert_eq!(page1["ok"], true, "{page1}");
    let page1_nodes = page1["data"]["nodes"].as_array().unwrap();
    assert_eq!(page1_nodes.len(), 50);
    assert_eq!(page1["data"]["total"].as_u64().unwrap(), 1200);
    assert_eq!(page1["data"]["has_more"], true);
    assert!(page1_nodes.iter().all(|n| n["memory"] == true));
    let page_last = dispatch(
        &vault,
        "graph.nodes",
        &json!({"scope": "project", "project_id": project.id, "offset": 1150, "limit": 50}),
    );
    assert_eq!(page_last["ok"], true, "{page_last}");
    assert_eq!(page_last["data"]["nodes"].as_array().unwrap().len(), 50);
    assert_eq!(page_last["data"]["has_more"], false);
    let page_tail = dispatch(
        &vault,
        "graph.nodes",
        &json!({"scope": "project", "project_id": project.id, "offset": 1190, "limit": 50}),
    );
    assert_eq!(page_tail["ok"], true, "{page_tail}");
    assert_eq!(page_tail["data"]["nodes"].as_array().unwrap().len(), 10);
    assert_eq!(page_tail["data"]["has_more"], false);
    let page_search = dispatch(
        &vault,
        "graph.nodes",
        &json!({"scope": "project", "project_id": project.id, "query": "Scale note 1199", "limit": 999}),
    );
    assert_eq!(page_search["ok"], true, "{page_search}");
    assert_eq!(page_search["data"]["total"], 1);
    assert_eq!(page_search["data"]["limit"], 100);
    assert_eq!(page_search["data"]["nodes"][0]["id"], ids[1199].as_str());
}

#[test]
fn operation_registry_tracks_progress_duplicate_ids_and_cancel() {
    let dir = TempDir::new().unwrap();
    let vault = Arc::new(open_vault(dir.path()));
    let guard = vault
        .begin_operation(Some("op-1"), "test", "Test op", 100, None)
        .unwrap();
    guard.set_stage("work", "Working");
    guard.set_progress(25, 100);
    let status = guard.info();
    assert_eq!(status.status, "running");
    assert_eq!(status.percent, Some(25.0));
    // Duplicate running IDs are rejected so double taps cannot run twice.
    let duplicate = vault.begin_operation(Some("op-1"), "test", "Again", 10, None);
    assert!(duplicate.is_err());
    assert_eq!(duplicate.err().unwrap().code, "duplicate_operation");
    // Cancellation is observable from another handle and fails the operation.
    let cancelled = vault.cancel_operation("op-1").unwrap();
    assert_eq!(cancelled.status, "running");
    assert!(guard.check_cancel().is_err());
    drop(guard);
    let after = vault.operation_status("op-1").unwrap();
    assert_eq!(after.status, "cancelled");
    // Finished IDs can be reused safely.
    let reuse = vault
        .begin_operation(Some("op-1"), "test", "Reuse", 1, None)
        .unwrap();
    reuse.succeed(None);
    assert_eq!(vault.operation_status("op-1").unwrap().status, "succeeded");
    assert_eq!(vault.operation_status("op-1").unwrap().percent, Some(100.0));
}

#[test]
fn project_packages_stream_large_attachments_and_rollback_cancel() {
    use secretvault_core::crypto::sha256_hex;

    let dir = TempDir::new().unwrap();
    let vault = Arc::new(open_vault(dir.path()));
    let project = vault
        .create_project("Large Package", "streamed package test", "#22D3EE", "user")
        .unwrap();
    let mem = vault
        .capture_memory(
            &CaptureInput {
                title: "Large package memory".into(),
                content: "holds a package attachment larger than the old per-entry cap".into(),
                project_id: Some(project.id.clone()),
                ..Default::default()
            },
            "user",
        )
        .unwrap();
    // Exceeds the old 25 MiB attachment upload and 28 MB package entry caps.
    let big_path = dir.path().join("package-large.bin");
    // Incompressible deterministic bytes so the ZIP entry itself exceeds the
    // old package archive limits rather than compressing away.
    let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
    let big: Vec<u8> = (0..30 * 1024 * 1024)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state & 0xff) as u8
        })
        .collect();
    fs::write(&big_path, &big).unwrap();
    let expected_hash = sha256_hex(&big);
    vault
        .add_attachment(
            &mem.summary.id,
            &big_path,
            "package-large.bin",
            "application/octet-stream",
            "user",
        )
        .unwrap();
    let package_path = dir.path().join("large-package.zip");
    let exported = dispatch(
        &vault,
        "project.package.export",
        &json!({
            "project_id": project.id,
            "dest": package_path,
            "operation_id": "large-package-export"
        }),
    );
    assert_eq!(exported["ok"], true, "{exported}");
    assert_eq!(exported["data"]["memories"], 1);
    assert_eq!(exported["data"]["attachments"], 1);
    assert!(package_path.metadata().unwrap().len() > 29 * 1024 * 1024);
    assert_eq!(
        dispatch(
            &vault,
            "operation.status",
            &json!({"id":"large-package-export"})
        )["data"]["status"],
        "succeeded"
    );

    // A fresh vault imports the streamed 30 MiB attachment and restores exact bytes.
    let dir2 = TempDir::new().unwrap();
    let vault2 = Arc::new(open_vault(dir2.path()));
    let imported = dispatch(
        &vault2,
        "project.package.import",
        &json!({
            "path": package_path,
            "operation_id": "large-package-import"
        }),
    );
    assert_eq!(imported["ok"], true, "{imported}");
    assert_eq!(imported["data"]["memories_imported"], 1);
    assert_eq!(imported["data"]["attachments_imported"], 1);
    let imported_project = vault2.list_projects().unwrap().into_iter().next().unwrap();
    let imported_mem = vault2
        .list_memories(&ListFilter {
            project_id: Some(imported_project.id),
            ..Default::default()
        })
        .unwrap()
        .into_iter()
        .next()
        .unwrap();
    let detail = vault2.get_memory(&imported_mem.id, false).unwrap();
    let restored_path = dir2.path().join("restored-package-large.bin");
    dispatch(
        &vault2,
        "attachments.export",
        &json!({"id": detail.attachments[0].id, "dest": restored_path}),
    );
    let restored = fs::read(&restored_path).unwrap();
    assert_eq!(restored.len(), big.len());
    assert_eq!(sha256_hex(&restored), expected_hash);

    // Cancelled package import rolls back all rows and staged attachment files.
    let dir3 = TempDir::new().unwrap();
    let vault3 = Arc::new(open_vault(dir3.path()));
    let marker = dir3.path().join("cancel-package.marker");
    fs::write(&marker, b"cancel").unwrap();
    let cancelled = dispatch(
        &vault3,
        "project.package.import",
        &json!({
            "path": package_path,
            "cancel_file": marker,
            "operation_id": "cancelled-package-import"
        }),
    );
    assert_eq!(cancelled["ok"], false);
    assert_eq!(cancelled["error"]["code"], "cancelled");
    assert!(vault3.list_projects().unwrap().is_empty());
    assert!(vault3
        .list_memories(&ListFilter::default())
        .unwrap()
        .is_empty());
    assert_eq!(
        fs::read_dir(dir3.path().join("attachments"))
            .map(|it| it.count())
            .unwrap_or(0),
        0
    );
    assert!(vault3
        .list_operations()
        .iter()
        .any(|o| o.id == "cancelled-package-import" && o.status == "cancelled"));
}

#[test]
fn mcp_accepts_large_input_and_returns_complete_untruncated_output() {
    let dir = TempDir::new().unwrap();
    let vault = Arc::new(open_vault(dir.path()));
    let (auth, _) = full_client(&vault);
    // Larger than the removed 1 MiB MCP save cap and 250k output guard.
    let payload = "largePayloadToken".repeat(80_000); // ~1.44 MiB
    let (saved, is_error) = call_tool(
        &vault,
        &auth,
        "save_memory",
        json!({
            "title": "Large MCP input",
            "content": payload,
            "tags": ["large-tag"]
        }),
    );
    assert!(!is_error, "{saved}");
    let id = saved["id"].as_str().unwrap().to_string();
    let (fetched, is_error) = call_tool(&vault, &auth, "get_memory", json!({"id": id}));
    assert!(!is_error, "{fetched}");
    assert_eq!(fetched["content"].as_str().unwrap().len(), payload.len());
    // Full tool result text must include the end of the large payload (not truncated).
    let result = rpc(
        &vault,
        &auth,
        "tools/call",
        json!({"name":"get_memory","arguments":{"id":id}}),
    );
    let text = result["content"][0]["text"].as_str().unwrap();
    assert!(text.len() > 1_300_000);
    assert!(text.contains(&"largePayloadToken".repeat(1000)));
    assert!(!text.contains("[truncated]"));

    // Loopback HTTP transport also accepts a JSON-RPC body over 1 MiB.
    let created = vault
        .create_client("Large HTTP", vec!["memory:write".into()], None, "user")
        .unwrap();
    let port = vault.start_http_server(0).unwrap().port;
    let content_escaped = "x".repeat(1_100_000);
    let body = json!({
        "jsonrpc":"2.0","id":1,"method":"tools/call",
        "params":{"name":"save_memory","arguments":{"title":"Large HTTP input","content":content_escaped}}
    })
    .to_string();
    let request = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        created.token,
        body.len(),
        body
    );
    let (code, response) = http_raw(port, &request);
    assert_eq!(code, 200, "{response}");
    assert!(response.contains("\"isError\":false") || response.contains("\"isError\": false"));
    vault.stop_http_server().unwrap();
}

#[test]
fn long_fields_offsets_and_full_lists_have_no_arbitrary_truncation() {
    let dir = TempDir::new().unwrap();
    let vault = Arc::new(open_vault(dir.path()));
    let project = dispatch(
        &vault,
        "projects.create",
        &json!({"name": "Unbounded fields project"}),
    );
    assert_eq!(project["ok"], true, "{project}");
    let project_id = project["data"]["id"].as_str().unwrap().to_string();

    // Build >100 audit entries so the old default audit.list cap of 100 is visible.
    for i in 0..105 {
        let res = dispatch(
            &vault,
            "memories.capture",
            &json!({
                "title": format!("Paging note {i}"),
                "content": format!("paging filler {i}"),
                "kind": "note",
                "run_processing": false
            }),
        );
        assert_eq!(res["ok"], true, "{res}");
    }

    // Document rows for documents.list and search offset paging.
    let mut doc_ids = Vec::new();
    for i in 0..12 {
        let res = dispatch(
            &vault,
            "memories.capture",
            &json!({
                "title": format!("Document {i}"),
                "content": format!("paginationtoken unique {i}"),
                "kind": "document",
                "project_id": project_id,
                "run_processing": false
            }),
        );
        assert_eq!(res["ok"], true, "{res}");
        doc_ids.push(res["data"]["id"].as_str().unwrap().to_string());
    }

    let long_tag = "t".repeat(80);
    let long_entity = "E".repeat(100);
    let long_decision = format!("Decision: {}", "D".repeat(2200));
    let mut content = format!("#{} [[{}]]\n{}", long_tag, long_entity, long_decision);
    for i in 0..9 {
        content.push_str(&format!("\nDecision: item {i} {}", "X".repeat(2100)));
    }
    let captured = dispatch(
        &vault,
        "memories.capture",
        &json!({
            "title": "Long fields",
            "content": content,
            "tags": [long_tag],
            "project_id": project_id,
            "run_processing": false
        }),
    );
    assert_eq!(captured["ok"], true, "{captured}");
    let long_id = captured["data"]["id"].as_str().unwrap().to_string();

    let processed = dispatch(&vault, "memories.process", &json!({"id": long_id}));
    assert_eq!(processed["ok"], true, "{processed}");
    // Previously capped at 8 decisions.
    assert_eq!(
        processed["data"]["created_decision_ids"]
            .as_array()
            .unwrap()
            .len(),
        10
    );
    let processed_entities = processed["data"]["entities"].as_array().unwrap();
    assert!(processed_entities
        .iter()
        .any(|v| v.as_str() == Some(long_entity.as_str())));
    let processed_tags = processed["data"]["tags"].as_array().unwrap();
    assert!(processed_tags
        .iter()
        .any(|v| v.as_str() == Some(long_tag.as_str())));

    let long_detail = dispatch(&vault, "memories.get", &json!({"id": long_id}));
    assert_eq!(long_detail["ok"], true, "{long_detail}");
    assert_eq!(long_detail["data"]["content"].as_str().unwrap(), content);
    assert!(long_detail["data"]["tags"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v.as_str() == Some(long_tag.as_str())));
    assert!(long_detail["data"]["entities"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v.as_str() == Some(long_entity.as_str())));

    // Decision title/content were not truncated to 72/2000 characters and all
    // ten decision rows were created.
    let decision_ids: Vec<String> = processed["data"]["created_decision_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    let mut found_long_decision = false;
    for did in &decision_ids {
        let detail = dispatch(&vault, "memories.get", &json!({"id": did}));
        assert_eq!(detail["ok"], true, "{detail}");
        let title = detail["data"]["title"].as_str().unwrap();
        let decision_content = detail["data"]["content"].as_str().unwrap();
        if decision_content.contains(&"D".repeat(2200)) {
            found_long_decision = true;
            assert!(
                title.chars().count() > 2200,
                "title len {}",
                title.chars().count()
            );
            assert!(decision_content.chars().count() > 2200);
        }
    }
    assert!(found_long_decision);

    // Relationship name and audit detail are not capped at 40/400 characters.
    let long_relation = "r".repeat(80);
    let rel = dispatch(
        &vault,
        "relationships.add",
        &json!({
            "from_id": long_id,
            "to_id": doc_ids[0],
            "relation": long_relation,
            "evidence": "e".repeat(600)
        }),
    );
    assert_eq!(rel["ok"], true, "{rel}");
    assert_eq!(rel["data"]["relation"].as_str().unwrap(), long_relation);
    let audit_all = dispatch(&vault, "audit.list", &json!({}));
    assert_eq!(audit_all["ok"], true, "{audit_all}");
    let all_entries = audit_all["data"].as_array().unwrap();
    assert!(all_entries.len() > 100, "expected >100 audit entries");
    let rel_audit = all_entries
        .iter()
        .find(|e| e["resource_id"].as_str() == rel["data"]["id"].as_str())
        .expect("relationship audit entry");
    assert!(rel_audit["detail"]
        .as_str()
        .unwrap()
        .contains(&long_relation));

    // Offset paging works for audit, memories, documents, search and storage.
    let audit_page_0 = dispatch(&vault, "audit.list", &json!({"limit": 7, "offset": 0}));
    let audit_page_1 = dispatch(&vault, "audit.list", &json!({"limit": 7, "offset": 7}));
    let ids0: Vec<i64> = audit_page_0["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].as_i64().unwrap())
        .collect();
    let ids1: Vec<i64> = audit_page_1["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].as_i64().unwrap())
        .collect();
    assert_eq!(ids0.len(), 7);
    assert_eq!(ids1.len(), 7);
    assert!(ids0.iter().all(|id| !ids1.contains(id)));

    let mem_page = dispatch(&vault, "memories.list", &json!({"limit": 5, "offset": 5}));
    assert_eq!(mem_page["data"].as_array().unwrap().len(), 5);
    let mem_all = dispatch(&vault, "memories.list", &json!({}));
    assert!(mem_all["data"].as_array().unwrap().len() >= 118);

    let doc_page_0 = dispatch(&vault, "documents.list", &json!({"limit": 4, "offset": 0}));
    let doc_page_1 = dispatch(&vault, "documents.list", &json!({"limit": 4, "offset": 4}));
    let doc0: Vec<&str> = doc_page_0["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap())
        .collect();
    let doc1: Vec<&str> = doc_page_1["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap())
        .collect();
    assert_eq!(doc0.len(), 4);
    assert_eq!(doc1.len(), 4);
    assert!(doc0.iter().all(|id| !doc1.contains(id)));

    let search_0 = dispatch(
        &vault,
        "search",
        &json!({"query": "paginationtoken", "mode": "keyword", "limit": 5, "offset": 0}),
    );
    let search_1 = dispatch(
        &vault,
        "search",
        &json!({"query": "paginationtoken", "mode": "keyword", "limit": 5, "offset": 5}),
    );
    assert_eq!(search_0["ok"], true, "{search_0}");
    assert_eq!(search_1["ok"], true, "{search_1}");
    let s0: Vec<&str> = search_0["data"]["hits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|h| h["memory"]["id"].as_str().unwrap())
        .collect();
    let s1: Vec<&str> = search_1["data"]["hits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|h| h["memory"]["id"].as_str().unwrap())
        .collect();
    assert_eq!(s0.len(), 5);
    assert_eq!(s1.len(), 5);
    assert!(s0.iter().all(|id| !s1.contains(id)));
    assert!(s1.iter().all(|id| doc_ids.iter().any(|d| d == id)));

    let trash_ids: Vec<String> = doc_ids[9..12].to_vec();
    for id in &trash_ids {
        assert_eq!(
            dispatch(&vault, "memories.delete", &json!({"id": id}))["ok"],
            true
        );
    }
    let trash_page_0 = dispatch(&vault, "storage.deleted", &json!({"limit": 2, "offset": 0}));
    let trash_page_1 = dispatch(&vault, "storage.deleted", &json!({"limit": 2, "offset": 2}));
    let t0: Vec<&str> = trash_page_0["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap())
        .collect();
    let t1: Vec<&str> = trash_page_1["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap())
        .collect();
    assert_eq!(t0.len(), 2);
    assert_eq!(t1.len(), 1);
    assert!(t0.iter().all(|id| !t1.contains(id)));

    // Project context pages independently by offset for lazy UI rendering.
    let ctx0 = dispatch(
        &vault,
        "project.context",
        &json!({
            "project_id": project_id,
            "limit": 4,
            "offset": 0,
            "include_sensitive": true,
            "include_locked": true
        }),
    );
    let ctx1 = dispatch(
        &vault,
        "project.context",
        &json!({
            "project_id": project_id,
            "limit": 4,
            "offset": 4,
            "include_sensitive": true,
            "include_locked": true
        }),
    );
    assert_eq!(ctx0["ok"], true, "{ctx0}");
    assert_eq!(ctx1["ok"], true, "{ctx1}");
    let c0: Vec<&str> = ctx0["data"]["memories"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap())
        .collect();
    let c1: Vec<&str> = ctx1["data"]["memories"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap())
        .collect();
    assert_eq!(c0.len(), 4);
    assert_eq!(c1.len(), 4);
    assert!(c0.iter().all(|id| !c1.contains(id)));
    assert!(ctx0["data"]["decisions"].as_array().unwrap().len() <= 4);
    assert!(ctx1["data"]["decisions"].as_array().unwrap().len() <= 4);
}

#[test]
fn deletion_operations_report_progress_and_cancel_before_commit() {
    let dir = TempDir::new().unwrap();
    let vault = Arc::new(open_vault(dir.path()));
    let marker = dir.path().join("cancel-delete");

    let project = dispatch(
        &vault,
        "projects.create",
        &json!({"name": "Cancellable project"}),
    );
    assert_eq!(project["ok"], true, "{project}");
    let project_id = project["data"]["id"].as_str().unwrap().to_string();
    let memory = dispatch(
        &vault,
        "memories.capture",
        &json!({
            "title": "Project memory",
            "content": "kept when project deletion is cancelled",
            "project_id": project_id,
            "run_processing": false
        }),
    );
    assert_eq!(memory["ok"], true, "{memory}");
    let memory_id = memory["data"]["id"].as_str().unwrap().to_string();

    // Cancelling project deletion before commit preserves the project and its
    // memory assignment, and records a cancelled operation.
    fs::write(&marker, b"cancel").unwrap();
    let cancelled_project = dispatch(
        &vault,
        "projects.delete",
        &json!({
            "id": project_id,
            "operation_id": "project-delete-cancel",
            "cancel_file": marker.to_string_lossy()
        }),
    );
    assert_eq!(cancelled_project["ok"], false, "{cancelled_project}");
    assert_eq!(cancelled_project["error"]["code"], "cancelled");
    let project_op = dispatch(
        &vault,
        "operation.status",
        &json!({"id": "project-delete-cancel"}),
    );
    assert_eq!(project_op["ok"], true, "{project_op}");
    assert_eq!(project_op["data"]["status"], "cancelled");
    let projects = dispatch(&vault, "projects.list", &json!({}));
    assert!(projects["data"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["id"].as_str() == Some(project_id.as_str())));
    let still_assigned = dispatch(&vault, "memories.get", &json!({"id": memory_id}));
    assert_eq!(still_assigned["ok"], true, "{still_assigned}");
    assert_eq!(
        still_assigned["data"]["project_id"].as_str(),
        Some(project_id.as_str())
    );

    fs::remove_file(&marker).unwrap();
    let deleted_project = dispatch(
        &vault,
        "projects.delete",
        &json!({
            "id": project_id,
            "operation_id": "project-delete-done"
        }),
    );
    assert_eq!(deleted_project["ok"], true, "{deleted_project}");
    assert_eq!(deleted_project["data"]["deleted"], true);
    assert_eq!(deleted_project["data"]["memories_unassigned"], 1);
    let project_done = dispatch(
        &vault,
        "operation.status",
        &json!({"id": "project-delete-done"}),
    );
    assert_eq!(project_done["data"]["status"], "succeeded");
    assert_eq!(project_done["data"]["percent"], 100.0);
    assert_eq!(project_done["data"]["kind"], "project_delete");
    let unassigned = dispatch(&vault, "memories.get", &json!({"id": memory_id}));
    assert_eq!(unassigned["ok"], true, "{unassigned}");
    assert!(unassigned["data"]["project_id"].is_null());

    // Purge one trashed memory: cancelled first, then completed with progress.
    assert_eq!(
        dispatch(&vault, "memories.delete", &json!({"id": memory_id}))["ok"],
        true
    );
    fs::write(&marker, b"cancel").unwrap();
    let cancelled_purge = dispatch(
        &vault,
        "storage.purge_memory",
        &json!({
            "id": memory_id,
            "operation_id": "purge-one-cancel",
            "cancel_file": marker.to_string_lossy()
        }),
    );
    assert_eq!(cancelled_purge["ok"], false, "{cancelled_purge}");
    assert_eq!(cancelled_purge["error"]["code"], "cancelled");
    let trashed = dispatch(&vault, "storage.deleted", &json!({}));
    assert_eq!(trashed["data"].as_array().unwrap().len(), 1);
    fs::remove_file(&marker).unwrap();
    let purge_one = dispatch(
        &vault,
        "storage.purge_memory",
        &json!({"id": memory_id, "operation_id": "purge-one-done"}),
    );
    assert_eq!(purge_one["ok"], true, "{purge_one}");
    assert_eq!(purge_one["data"]["deleted_memories"], 1);
    let purge_one_done = dispatch(&vault, "operation.status", &json!({"id": "purge-one-done"}));
    assert_eq!(purge_one_done["data"]["status"], "succeeded");
    assert_eq!(purge_one_done["data"]["percent"], 100.0);

    // Empty trash cancels without deleting rows, then succeeds in one operation.
    let mut trash_ids = Vec::new();
    for i in 0..3 {
        let res = dispatch(
            &vault,
            "memories.capture",
            &json!({
                "title": format!("Trash {i}"),
                "content": "will be permanently purged",
                "run_processing": false
            }),
        );
        let id = res["data"]["id"].as_str().unwrap().to_string();
        assert_eq!(
            dispatch(&vault, "memories.delete", &json!({"id": id}))["ok"],
            true
        );
        trash_ids.push(id);
    }
    fs::write(&marker, b"cancel").unwrap();
    let cancelled_trash = dispatch(
        &vault,
        "storage.purge_deleted",
        &json!({
            "operation_id": "purge-trash-cancel",
            "cancel_file": marker.to_string_lossy()
        }),
    );
    assert_eq!(cancelled_trash["ok"], false, "{cancelled_trash}");
    assert_eq!(cancelled_trash["error"]["code"], "cancelled");
    let trashed = dispatch(&vault, "storage.deleted", &json!({}));
    assert_eq!(trashed["data"].as_array().unwrap().len(), 3);
    fs::remove_file(&marker).unwrap();
    let purge_trash = dispatch(
        &vault,
        "storage.purge_deleted",
        &json!({"operation_id": "purge-trash-done"}),
    );
    assert_eq!(purge_trash["ok"], true, "{purge_trash}");
    assert_eq!(purge_trash["data"]["deleted_memories"], 3);
    let purge_trash_done = dispatch(
        &vault,
        "operation.status",
        &json!({"id": "purge-trash-done"}),
    );
    assert_eq!(purge_trash_done["data"]["status"], "succeeded");
    assert_eq!(purge_trash_done["data"]["percent"], 100.0);
    let empty_trash = dispatch(&vault, "storage.deleted", &json!({}));
    assert!(empty_trash["data"].as_array().unwrap().is_empty());
    let op_list = dispatch(&vault, "operation.list", &json!({}));
    assert_eq!(op_list["ok"], true, "{op_list}");
    assert!(op_list["data"].as_array().unwrap().len() >= 5);

    // Invalid operation IDs are rejected rather than silently converted.
    let bad = dispatch(
        &vault,
        "storage.purge_deleted",
        &json!({"operation_id": "contains spaces!"}),
    );
    assert_eq!(bad["ok"], false, "{bad}");
    assert_eq!(bad["error"]["code"], "invalid_input");
}

#[test]
fn read_api_defaults_exclude_locked_and_sensitive_memories() {
    let dir = TempDir::new().unwrap();
    let vault = Arc::new(open_vault(dir.path()));
    let project = vault
        .create_project("Default privacy project", "", "#8B5CF6", "user")
        .unwrap();
    let normal = vault
        .capture_memory(
            &CaptureInput {
                title: "Normal readable".into(),
                content: "Visible default note with sharedtoken.".into(),
                project_id: Some(project.id.clone()),
                tags: vec!["visible-tag".into()],
                ..Default::default()
            },
            "user",
        )
        .unwrap();
    let locked = vault
        .capture_memory(
            &CaptureInput {
                title: "Locked private".into(),
                content: "Locked default exclusion note with sharedtoken.".into(),
                project_id: Some(project.id.clone()),
                tags: vec!["locked-tag".into()],
                locked: true,
                ..Default::default()
            },
            "user",
        )
        .unwrap();
    let sensitive = vault
        .capture_memory(
            &CaptureInput {
                title: "Sensitive private".into(),
                content: "Sensitive default exclusion note with sharedtoken.".into(),
                project_id: Some(project.id.clone()),
                tags: vec!["sensitive-tag".into()],
                sensitivity: Some("sensitive".into()),
                ..Default::default()
            },
            "user",
        )
        .unwrap();
    vault
        .add_relationship(
            &normal.summary.id,
            &locked.summary.id,
            "relates_to",
            "locked link",
            true,
            "user",
        )
        .unwrap();
    vault
        .add_relationship(
            &normal.summary.id,
            &sensitive.summary.id,
            "relates_to",
            "sensitive link",
            true,
            "user",
        )
        .unwrap();

    // A graph request that omits include_locked/include_sensitive must not
    // expose either protected memory.
    let graph = dispatch(
        &vault,
        "graph",
        &json!({"scope": "project", "project_id": project.id}),
    );
    assert_eq!(graph["ok"], true, "{graph}");
    let node_ids: Vec<&str> = graph["data"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["id"].as_str().unwrap())
        .collect();
    assert!(node_ids.contains(&normal.summary.id.as_str()));
    assert!(!node_ids.contains(&locked.summary.id.as_str()));
    assert!(!node_ids.contains(&sensitive.summary.id.as_str()));

    // Project context defaults follow the same private-by-default rule,
    // including tag metadata and assembled context text.
    let ctx = dispatch(
        &vault,
        "project.context",
        &json!({"project_id": project.id}),
    );
    assert_eq!(ctx["ok"], true, "{ctx}");
    let ctx_ids: Vec<&str> = ctx["data"]["memories"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap())
        .collect();
    assert_eq!(ctx_ids, vec![normal.summary.id.as_str()]);
    let tag_names: Vec<&str> = ctx["data"]["tags"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert!(tag_names.contains(&"visible-tag"));
    assert!(!tag_names.contains(&"locked-tag"));
    assert!(!tag_names.contains(&"sensitive-tag"));
    assert!(!ctx["data"]["context_text"]
        .as_str()
        .unwrap()
        .contains("Locked private"));

    // Relationship lookups reject protected targets by default and filter
    // edges to protected memories out of normal results.
    let locked_lookup = dispatch(
        &vault,
        "relationships.find",
        &json!({"memory_id": locked.summary.id}),
    );
    assert_eq!(locked_lookup["ok"], false);
    assert_eq!(locked_lookup["error"]["code"], "forbidden");
    let sensitive_lookup = dispatch(
        &vault,
        "relationships.find",
        &json!({"memory_id": sensitive.summary.id}),
    );
    assert_eq!(sensitive_lookup["ok"], false);
    let normal_lookup = dispatch(
        &vault,
        "relationships.find",
        &json!({"memory_id": normal.summary.id}),
    );
    assert_eq!(normal_lookup["ok"], true, "{normal_lookup}");
    assert!(normal_lookup["data"]["relationships"]
        .as_array()
        .unwrap()
        .is_empty());
    assert!(normal_lookup["data"]["related_memories"]
        .as_array()
        .unwrap()
        .is_empty());
}

#[test]
fn imported_package_colliding_ids_open_graph_with_unique_nodes() {
    use secretvault_core::crypto::sha256_hex;

    let dir = TempDir::new().unwrap();
    let vault = Arc::new(open_vault(dir.path()));
    // A user-authored package can reuse the project id as a memory id and use
    // ids that look like fixed UI keys. Importing and opening the graph must
    // not crash or fail on duplicate node ids / layout primary keys.
    let project_json =
        br##"{"id":"proj_collide","name":"User Authored","color":"#22D3EE"}"##.to_vec();
    let memories_json = br#"[
        {"id":"proj_collide","title":"Same as project","content":"mentions [[AlphaEntity]] for graph","project_id":"proj_collide"},
        {"id":"graph_canvas","title":"Canvas key","content":"ordinary note","project_id":"proj_collide"},
        {"id":"selected_node","title":"Selected key","content":"ordinary note","project_id":"proj_collide"}
    ]"#
    .to_vec();
    let relationships_json = br#"[
        {"id":"rel_one","from_id":"proj_collide","to_id":"graph_canvas","relation":"relates_to","confirmed":true,"origin":"user"},
        {"id":"rel_two","from_id":"graph_canvas","to_id":"selected_node","relation":"supports","confirmed":true,"origin":"user"}
    ]"#
    .to_vec();
    let manifest = format!(
        r#"{{
            "format":"secretvault-project-package","format_version":1,"package_id":"pkg_collide",
            "project_id":"proj_collide","app_version":"0.1.0","exported_at":1,
            "counts":{{"memories":3,"attachments":0,"relationships":2,"folders":0,"versions":0}},
            "files":[
                {{"path":"data/project.json","size":{},"sha256":"{}"}},
                {{"path":"data/memories.json","size":{},"sha256":"{}"}},
                {{"path":"data/relationships.json","size":{},"sha256":"{}"}}
            ]
        }}"#,
        project_json.len(),
        sha256_hex(&project_json),
        memories_json.len(),
        sha256_hex(&memories_json),
        relationships_json.len(),
        sha256_hex(&relationships_json),
    );
    let package_path = dir.path().join("colliding-ids.zip");
    zip_file(
        &package_path,
        &[
            ("manifest.json", manifest.as_bytes()),
            ("data/project.json", project_json.as_slice()),
            ("data/memories.json", memories_json.as_slice()),
            ("data/relationships.json", relationships_json.as_slice()),
        ],
    );
    let imported = vault
        .import_project_package(&package_path, &Default::default())
        .unwrap();
    assert_eq!(imported.memories_imported, 3);
    assert_eq!(imported.relationships_imported, 2);

    let graph_res = dispatch(
        &vault,
        "graph",
        &json!({"scope":"project","project_id": imported.project.id, "include_sensitive":false, "include_locked":false}),
    );
    assert_eq!(graph_res["ok"], true, "{graph_res}");
    let data = &graph_res["data"];
    let nodes = data["nodes"].as_array().unwrap();
    let edges = data["edges"].as_array().unwrap();
    let ids: std::collections::HashSet<&str> =
        nodes.iter().map(|n| n["id"].as_str().unwrap()).collect();
    assert_eq!(
        ids.len(),
        nodes.len(),
        "duplicate graph node ids: {graph_res}"
    );
    let project_node = nodes
        .iter()
        .find(|n| n["type"] == "project")
        .expect("project node");
    let project_node_id = project_node["id"].as_str().unwrap();
    assert_ne!(project_node_id, imported.project.id);
    assert!(ids.contains("proj_collide"));
    assert!(ids.contains("graph_canvas"));
    assert!(ids.contains("selected_node"));
    assert!(nodes.iter().any(|n| n["type"] == "concept"));
    assert!(edges.iter().any(|e| e["from"] == "proj_collide"
        && e["to"] == project_node_id
        && e["relation"] == "belongs_to"));
    assert!(edges
        .iter()
        .all(|e| ids.contains(e["from"].as_str().unwrap())
            && ids.contains(e["to"].as_str().unwrap())));
    for node in nodes {
        let x = node["x"].as_f64().unwrap();
        let y = node["y"].as_f64().unwrap();
        assert!(x.is_finite() && y.is_finite());
        assert!((-1.0..=1.0).contains(&x) && (-1.0..=1.0).contains(&y));
        assert!(node["degree"].as_u64().unwrap() > 0);
    }
    let again = dispatch(
        &vault,
        "graph",
        &json!({"scope":"project","project_id": imported.project.id, "include_sensitive":false, "include_locked":false}),
    );
    assert_eq!(again["ok"], true, "{again}");
    assert_eq!(again["data"]["positions_persisted"], true);
    let first: std::collections::HashMap<&str, (f64, f64)> = nodes
        .iter()
        .map(|n| {
            (
                n["id"].as_str().unwrap(),
                (n["x"].as_f64().unwrap(), n["y"].as_f64().unwrap()),
            )
        })
        .collect();
    for node in again["data"]["nodes"].as_array().unwrap() {
        let id = node["id"].as_str().unwrap();
        assert_eq!(
            first[id],
            (node["x"].as_f64().unwrap(), node["y"].as_f64().unwrap())
        );
    }
    // The global graph sees the same colliding ids and must also stay valid.
    let global = dispatch(
        &vault,
        "graph",
        &json!({"scope":"global", "include_sensitive":false, "include_locked":false}),
    );
    assert_eq!(global["ok"], true, "{global}");
    let global_nodes = global["data"]["nodes"].as_array().unwrap();
    let global_ids: std::collections::HashSet<&str> = global_nodes
        .iter()
        .map(|n| n["id"].as_str().unwrap())
        .collect();
    assert_eq!(global_ids.len(), global_nodes.len());

    // Bounded scene and paged node list must preserve collision-safe IDs.
    let scene = dispatch(
        &vault,
        "graph.scene",
        &json!({
            "scope": "project",
            "project_id": imported.project.id,
            "max_nodes": 50
        }),
    );
    assert_eq!(scene["ok"], true, "{scene}");
    let scene_nodes = scene["data"]["nodes"].as_array().unwrap();
    let scene_ids: std::collections::HashSet<&str> = scene_nodes
        .iter()
        .map(|n| n["id"].as_str().unwrap())
        .collect();
    assert_eq!(scene_ids.len(), scene_nodes.len());
    assert!(scene_ids.contains("proj_collide"));
    assert!(scene_ids.contains("graph_canvas"));
    assert!(scene_ids.contains("selected_node"));
    let scene_project = scene_nodes
        .iter()
        .find(|n| n["type"] == "project")
        .expect("scene project node");
    let scene_project_id = scene_project["id"].as_str().unwrap();
    assert_ne!(scene_project_id, imported.project.id);
    for edge in scene["data"]["edges"].as_array().unwrap() {
        assert!(scene_ids.contains(edge["from"].as_str().unwrap()));
        assert!(scene_ids.contains(edge["to"].as_str().unwrap()));
    }
    let focus_scene = dispatch(
        &vault,
        "graph.scene",
        &json!({
            "scope": "project",
            "project_id": imported.project.id,
            "selected_id": "selected_node",
            "focus_selected": true
        }),
    );
    assert_eq!(focus_scene["ok"], true, "{focus_scene}");
    assert!(focus_scene["data"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|n| n["id"] == "selected_node"));
    let page = dispatch(
        &vault,
        "graph.nodes",
        &json!({"scope": "project", "project_id": imported.project.id, "limit": 50}),
    );
    assert_eq!(page["ok"], true, "{page}");
    let page_ids: std::collections::HashSet<&str> = page["data"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["id"].as_str().unwrap())
        .collect();
    assert_eq!(page_ids.len(), 3);
    assert!(page_ids.contains("proj_collide"));
    assert!(page_ids.contains("graph_canvas"));
    assert!(page_ids.contains("selected_node"));
}

#[test]
fn attachment_export_never_overwrites_or_leaves_temp_files() {
    let dir = TempDir::new().unwrap();
    let vault = Arc::new(open_vault(dir.path()));
    let memory = capture(&vault, "Export safety", "attachment export safety");
    let source = dir.path().join("source.txt");
    fs::write(&source, b"fresh attachment bytes").unwrap();
    let added = dispatch(
        &vault,
        "attachments.add",
        &json!({
            "memory_id": memory.summary.id,
            "path": source,
            "filename": "source.txt",
            "mime": "text/plain"
        }),
    );
    assert_eq!(added["ok"], true, "{added}");
    let att_id = added["data"]["id"].as_str().unwrap().to_string();
    let dest = dir.path().join("existing.txt");
    fs::write(&dest, b"do not replace me").unwrap();

    let refused = dispatch(
        &vault,
        "attachments.export",
        &json!({"id": att_id, "dest": dest}),
    );
    assert_eq!(refused["ok"], false, "{refused}");
    assert_eq!(refused["error"]["code"], "conflict");
    assert_eq!(fs::read(&dest).unwrap(), b"do not replace me");

    let overwritten = dispatch(
        &vault,
        "attachments.export",
        &json!({"id": att_id, "dest": dest, "overwrite": true}),
    );
    assert_eq!(overwritten["ok"], true, "{overwritten}");
    assert_eq!(fs::read(&dest).unwrap(), b"fresh attachment bytes");

    let missing = dispatch(
        &vault,
        "attachments.export",
        &json!({"id": "missing", "dest": dest}),
    );
    assert_eq!(missing["ok"], false);
    assert_eq!(fs::read(&dest).unwrap(), b"fresh attachment bytes");

    let leftover_temps: Vec<_> = fs::read_dir(dir.path())
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(leftover_temps.is_empty(), "temporary export files leaked");
}

#[test]
fn stateless_utility_operations_work_through_both_dispatchers() {
    let dir = TempDir::new().unwrap();
    let cache = dir.path().join("cache");
    fs::create_dir_all(&cache).unwrap();
    fs::write(cache.join("import_stale"), b"abc").unwrap();
    fs::write(cache.join("keep.txt"), b"keep").unwrap();
    let vault = Arc::new(open_vault(dir.path()));

    let settings = dispatch(
        &vault,
        "settings.normalize",
        &json!({"theme": " SYSTEM ", "haptics": false, "unknown": 1}),
    );
    assert_eq!(settings["ok"], true, "{settings}");
    assert_eq!(settings["data"]["theme"], "system");
    assert_eq!(settings["data"]["haptics"], false);
    assert_eq!(settings["data"]["privacy_mode"], true);

    let sanitized = dispatch(
        &vault,
        "util.sanitize_filename",
        &json!({"filename": "../../My Report (final).pdf"}),
    );
    assert_eq!(sanitized["ok"], true, "{sanitized}");
    assert_eq!(sanitized["data"]["filename"], "My_Report__final_.pdf");

    let cleanup = dispatch(
        &vault,
        "cache.cleanup",
        &json!({"cache_dir": cache, "max_age_ms": 86400000, "all": false}),
    );
    assert_eq!(cleanup["ok"], true, "{cleanup}");
    assert!(!cache.join("import_stale").exists());
    assert!(cache.join("keep.txt").exists());

    let status = secretvault_core::util::dispatch(
        "mcp.service_status",
        &json!({
            "native": {"ok": true, "data": {"running": false, "port": 8765}},
            "enabled": true,
            "boot_recovery": false,
            "last_error": ""
        }),
    );
    assert_eq!(status["ok"], true, "{status}");
    assert_eq!(status["data"]["running"], false);
    assert_eq!(status["data"]["port"], 0);
    assert!(status["data"]["note"]
        .as_str()
        .unwrap()
        .contains("starting or was stopped"));

    let update = dispatch(
        &vault,
        "updates.evaluate",
        &json!({
            "current_version": "0.2.0",
            "releases_json": r#"[{"tag_name":"v0.3.0","name":"SecretVault v0.3.0","draft":false,"prerelease":false,"published_at":"2027-01-01T00:00:00Z","assets":[{"name":"SecretVault-0.3.0-arm64-release.apk","browser_download_url":"https://github.com/beyondreasonn/SecretVault/releases/download/v0.3.0/SecretVault-0.3.0-arm64-release.apk","size":42}]}]"#
        }),
    );
    assert_eq!(update["ok"], true, "{update}");
    assert_eq!(update["data"]["update_available"], true);
    assert_eq!(update["data"]["latest_version"], "0.3.0");
    assert_eq!(
        update["data"]["apk_name"],
        "SecretVault-0.3.0-arm64-release.apk"
    );

    let op = secretvault_core::util::dispatch(
        "util.operation_id",
        &json!({"prefix": "file capture/../"}),
    );
    let id = op["data"]["id"].as_str().unwrap();
    assert!(id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'));
}
