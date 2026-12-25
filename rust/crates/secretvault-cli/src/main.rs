//! SecretVault command line interface.

use std::fs;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use secretvault_core::api::dispatch;
use secretvault_core::auth::AuthContext;
use secretvault_core::models::*;
use secretvault_core::Vault;
use serde_json::{json, Value};

struct Cli {
    db: PathBuf,
    attachments: PathBuf,
    key: String,
    args: Vec<String>,
}

fn usage() -> &'static str {
    "SecretVault 0.2.0 — local-first encrypted memory vault

USAGE:
  secretvault [--db PATH] [--attachments DIR] [--key HEX | --key-file PATH] <command> [options]

COMMANDS:
  init                                   Create vault and a new 256-bit key file
  capture --content TEXT | --stdin       Capture a memory (--title, --kind, --layer, --project, --tags a,b, --lock, --sensitive)
  list [--layer L] [--kind K] [--project P] [--tag T] [--query Q] [--limit N]
  search <query> [--mode keyword|semantic|hybrid] [--project P] [--limit N] [--sensitive] [--json]
  get <id>                               Show a memory with versions, attachments and relationships
  update <id> [--title T] [--content C] [--lock|--unlock] [--layer L] [--project P]
  delete <id>                            Soft-delete a memory
  process <id>                           Run local memory processing again
  project list | project create <name> [--description D] [--color HEX] | project delete <id>
  graph [--project P]                    Print knowledge graph JSON
  token create --name NAME --scopes memory:read,memory:write [--expires-days N]
  token list | token revoke <id>
  mcp-stdio                              Run MCP server over stdio (newline-delimited JSON-RPC)
  mcp-http [--port 8765]                 Run loopback Streamable HTTP MCP server (127.0.0.1 only)
  export <file> [--passphrase PP] [--attachments]
  import <file> [--passphrase PP]
  stats                                  Print dashboard JSON
  audit [--limit N]
  benchmark [--count N] [--queries N]    Measure search latency on a temporary vault
"
}

fn take_flag(args: &[String], name: &str) -> Option<String> {
    let mut out = None;
    let mut i = 0;
    while i < args.len() {
        if args[i] == name {
            if i + 1 < args.len() {
                out = Some(args[i + 1].clone());
            }
            i += 2;
        } else if let Some(rest) = args[i].strip_prefix(&format!("{name}=")) {
            out = Some(rest.to_string());
            i += 1;
        } else {
            i += 1;
        }
    }
    out
}

fn has_flag(args: &[String], name: &str) -> bool {
    args.iter().any(|a| a == name)
}

fn positionals(args: &[String]) -> Vec<String> {
    let flags_with_value = [
        "--title",
        "--content",
        "--kind",
        "--layer",
        "--project",
        "--project-id",
        "--tags",
        "--source-type",
        "--source-ref",
        "--sensitivity",
        "--importance",
        "--status",
        "--mode",
        "--limit",
        "--tag",
        "--query",
        "--description",
        "--color",
        "--name",
        "--scopes",
        "--expires-days",
        "--port",
        "--passphrase",
        "--since",
        "--count",
        "--queries",
        "--summary",
        "--id",
    ];
    let mut out = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if flags_with_value.contains(&a.as_str()) {
            i += 2;
            continue;
        }
        if a.starts_with("--") || a == "-" {
            i += 1;
            continue;
        }
        out.push(a.clone());
        i += 1;
    }
    out
}

fn load(args: &[String]) -> Result<Cli, String> {
    let db = take_flag(args, "--db")
        .map(PathBuf::from)
        .or_else(|| std::env::var("SECRETVAULT_DB").ok().map(PathBuf::from))
        .unwrap_or_else(|| {
            let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
            PathBuf::from(home).join(".secretvault").join("vault.db")
        });
    let attachments = take_flag(args, "--attachments")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var("SECRETVAULT_ATTACHMENTS")
                .ok()
                .map(PathBuf::from)
        })
        .unwrap_or_else(|| {
            db.parent()
                .unwrap_or(std::path::Path::new("."))
                .join("attachments")
        });
    let key = if let Some(k) = take_flag(args, "--key") {
        k
    } else if let Ok(k) = std::env::var("SECRETVAULT_KEY") {
        k
    } else if let Some(path) = take_flag(args, "--key-file") {
        fs::read_to_string(&path)
            .map_err(|e| format!("cannot read key file {path}: {e}"))?
            .trim()
            .to_string()
    } else {
        let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
        let default_key = db.parent().unwrap_or(std::path::Path::new(".")).join("key");
        if default_key.exists() {
            fs::read_to_string(&default_key)
                .map_err(|e| e.to_string())?
                .trim()
                .to_string()
        } else {
            let _ = home;
            String::new()
        }
    };
    // Remove global options so the remaining command args are clean.
    let mut rest = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if ["--db", "--attachments", "--key", "--key-file"].contains(&a.as_str()) {
            i += 2;
            continue;
        }
        if a.starts_with("--db=")
            || a.starts_with("--attachments=")
            || a.starts_with("--key=")
            || a.starts_with("--key-file=")
        {
            i += 1;
            continue;
        }
        rest.push(a.clone());
        i += 1;
    }
    Ok(Cli {
        db,
        attachments,
        key,
        args: rest,
    })
}

impl Cli {
    fn open(&self) -> Result<Arc<Vault>, String> {
        if self.key.is_empty() {
            return Err(
                "no key supplied. Run `secretvault init` or pass --key/--key-file/SECRETVAULT_KEY"
                    .into(),
            );
        }
        Vault::open_hex(&self.db, &self.attachments, &self.key)
            .map(Arc::new)
            .map_err(|e| e.to_string())
    }

    fn api(&self, vault: &Arc<Vault>, op: &str, args: Value) -> Result<Value, String> {
        let res = dispatch(vault, op, &args);
        if res.get("ok").and_then(|v| v.as_bool()) == Some(true) {
            Ok(res.get("data").cloned().unwrap_or(Value::Null))
        } else {
            let msg = res
                .pointer("/error/message")
                .and_then(|v| v.as_str())
                .unwrap_or("operation failed");
            Err(msg.to_string())
        }
    }
}

fn print_pretty(v: &Value) {
    println!(
        "{}",
        serde_json::to_string_pretty(v).unwrap_or_else(|_| "{}".into())
    );
}

fn main() {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    if raw.is_empty() || raw[0] == "--help" || raw[0] == "-h" || raw[0] == "help" {
        println!("{}", usage());
        return;
    }
    let cli = match load(&raw) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(2);
        }
    };
    if cli.args.is_empty() {
        println!("{}", usage());
        return;
    }
    if let Err(e) = run(&cli) {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn run(cli: &Cli) -> Result<(), String> {
    let cmd = cli.args[0].as_str();
    let rest = &cli.args[1..];
    match cmd {
        "init" => {
            if cli.key.is_empty() {
                let mut key = [0u8; 32];
                getrandom::getrandom(&mut key).map_err(|e| e.to_string())?;
                let key_hex = hex::encode(key);
                let vault = Vault::open_hex(&cli.db, &cli.attachments, &key_hex)
                    .map_err(|e| e.to_string())?;
                let key_path = cli
                    .db
                    .parent()
                    .unwrap_or(std::path::Path::new("."))
                    .join("key");
                fs::write(&key_path, format!("{key_hex}\n")).map_err(|e| e.to_string())?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = fs::set_permissions(&key_path, fs::Permissions::from_mode(0o600));
                }
                println!("Initialized SecretVault at {}", vault.db_path.display());
                println!("Key file (mode 0600): {}", key_path.display());
                println!("Back up this key file: losing it makes the vault unrecoverable.");
            } else {
                let vault = cli.open()?;
                println!("Opened SecretVault at {}", vault.db_path.display());
            }
            Ok(())
        }
        "capture" => {
            let vault = cli.open()?;
            let content = if has_flag(rest, "--stdin") {
                use std::io::Read;
                let mut s = String::new();
                std::io::stdin()
                    .read_to_string(&mut s)
                    .map_err(|e| e.to_string())?;
                s
            } else {
                take_flag(rest, "--content").unwrap_or_default()
            };
            let mut args = json!({
                "title": take_flag(rest, "--title").unwrap_or_default(),
                "content": content,
                "kind": take_flag(rest, "--kind").unwrap_or_else(|| "note".into()),
                "layer": take_flag(rest, "--layer").unwrap_or_else(|| "raw".into()),
                "source_type": take_flag(rest, "--source-type").unwrap_or_default(),
                "source_ref": take_flag(rest, "--source-ref").unwrap_or_default(),
                "project": take_flag(rest, "--project"),
                "project_id": take_flag(rest, "--project-id"),
                "tags": take_flag(rest, "--tags").map(|t| t.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect::<Vec<_>>()).unwrap_or_default(),
                "sensitivity": take_flag(rest, "--sensitivity"),
                "locked": has_flag(rest, "--lock"),
                "pinned": has_flag(rest, "--pin"),
            });
            if let Some(i) = take_flag(rest, "--importance").and_then(|v| v.parse::<f64>().ok()) {
                args["importance"] = json!(i);
            }
            if let Some(s) = take_flag(rest, "--status") {
                args["status"] = json!(s);
            }
            let data = cli.api(&vault, "memories.capture", args)?;
            println!(
                "Captured memory {}",
                data.pointer("/id").and_then(|v| v.as_str()).unwrap_or("")
            );
            print_pretty(&data);
            Ok(())
        }
        "list" => {
            let vault = cli.open()?;
            let mut args = json!({});
            if let Some(v) = take_flag(rest, "--layer") {
                args["layer"] = json!(v);
            }
            if let Some(v) = take_flag(rest, "--kind") {
                args["kind"] = json!(v);
            }
            if let Some(v) = take_flag(rest, "--project") {
                args["project_id"] = json!(v);
            }
            if let Some(v) = take_flag(rest, "--tag") {
                args["tag"] = json!(v);
            }
            if let Some(v) = take_flag(rest, "--query") {
                args["query"] = json!(v);
            }
            if let Some(v) = take_flag(rest, "--status") {
                args["status"] = json!(v);
            }
            if let Some(v) = take_flag(rest, "--limit").and_then(|v| v.parse::<i64>().ok()) {
                args["limit"] = json!(v);
            }
            let data = cli.api(&vault, "memories.list", args)?;
            let items = data.as_array().cloned().unwrap_or_default();
            if has_flag(rest, "--json") {
                print_pretty(&data);
            } else if items.is_empty() {
                println!("(no memories)");
            } else {
                for m in items {
                    println!(
                        "{}  [{} / {}]  {}  — {}",
                        m["id"].as_str().unwrap_or(""),
                        m["layer"].as_str().unwrap_or(""),
                        m["kind"].as_str().unwrap_or(""),
                        m["title"].as_str().unwrap_or(""),
                        m["summary"]
                            .as_str()
                            .unwrap_or("")
                            .chars()
                            .take(100)
                            .collect::<String>()
                    );
                }
            }
            Ok(())
        }
        "search" => {
            let vault = cli.open()?;
            let pos = positionals(rest);
            let query = take_flag(rest, "--query")
                .or_else(|| pos.first().cloned())
                .ok_or("query is required")?;
            let mut args = json!({
                "query": query,
                "mode": take_flag(rest, "--mode").unwrap_or_else(|| "hybrid".into()),
                "include_sensitive": has_flag(rest, "--sensitive"),
            });
            if let Some(v) = take_flag(rest, "--project") {
                args["project"] = json!(v);
            }
            if let Some(v) = take_flag(rest, "--limit") {
                args["limit"] = json!(v.parse::<i64>().unwrap_or(10));
            }
            if let Some(v) = take_flag(rest, "--kind") {
                args["kind"] = json!(v);
            }
            if let Some(v) = take_flag(rest, "--layer") {
                args["layer"] = json!(v);
            }
            let data = cli.api(&vault, "search", args)?;
            if has_flag(rest, "--json") {
                print_pretty(&data);
            } else {
                println!(
                    "{} hit(s) in {} ms (mode {})",
                    data["hits"].as_array().map(|a| a.len()).unwrap_or(0),
                    data["took_ms"],
                    data["mode"].as_str().unwrap_or("")
                );
                for h in data["hits"].as_array().cloned().unwrap_or_default() {
                    println!(
                        "\n[{}] {}  (score {:.3}, lexical {:.2}, vector {:.2})",
                        h["memory"]["id"].as_str().unwrap_or(""),
                        h["memory"]["title"].as_str().unwrap_or(""),
                        h["score"].as_f64().unwrap_or(0.0),
                        h["lexical_score"].as_f64().unwrap_or(0.0),
                        h["vector_score"].as_f64().unwrap_or(0.0)
                    );
                    println!("  {}", h["snippet"].as_str().unwrap_or(""));
                    println!(
                        "  source: {} {}",
                        h["source"]["source_type"].as_str().unwrap_or(""),
                        h["source"]["source_ref"].as_str().unwrap_or("")
                    );
                }
            }
            Ok(())
        }
        "get" => {
            let vault = cli.open()?;
            let id = positionals(rest)
                .first()
                .cloned()
                .ok_or("memory id is required")?;
            let data = cli.api(&vault, "memories.get", json!({"id": id}))?;
            if has_flag(rest, "--json") {
                print_pretty(&data);
            } else {
                println!("Title: {}\nID: {}\nKind/Layer: {}/{}\nStatus: {}\nSensitivity: {}\nLocked: {}\nProject: {}\nTags: {}\nSource: {} {}\n",
                    data["title"].as_str().unwrap_or(""), data["id"].as_str().unwrap_or(""),
                    data["kind"].as_str().unwrap_or(""), data["layer"].as_str().unwrap_or(""),
                    data["status"].as_str().unwrap_or(""), data["sensitivity"].as_str().unwrap_or(""),
                    data["locked"], data["project_name"].as_str().unwrap_or("-"),
                    data["tags"].as_array().map(|a| a.iter().filter_map(|v| v.as_str()).collect::<Vec<_>>().join(", ")).unwrap_or_default(),
                    data["source_type"].as_str().unwrap_or(""), data["source_ref"].as_str().unwrap_or(""));
                println!("{}\n", data["content"].as_str().unwrap_or(""));
                println!(
                    "Attachments: {}  Versions: {}  Relationships: {}  Entities: {}",
                    data["attachments"].as_array().map(|a| a.len()).unwrap_or(0),
                    data["versions"].as_array().map(|a| a.len()).unwrap_or(0),
                    data["relationships"]
                        .as_array()
                        .map(|a| a.len())
                        .unwrap_or(0),
                    data["entities"].as_array().map(|a| a.len()).unwrap_or(0)
                );
            }
            Ok(())
        }
        "update" => {
            let vault = cli.open()?;
            let id = positionals(rest)
                .first()
                .cloned()
                .ok_or("memory id is required")?;
            let mut patch = serde_json::Map::new();
            if let Some(v) = take_flag(rest, "--title") {
                patch.insert("title".into(), json!(v));
            }
            if let Some(v) = take_flag(rest, "--content") {
                patch.insert("content".into(), json!(v));
            }
            if let Some(v) = take_flag(rest, "--summary") {
                patch.insert("summary".into(), json!(v));
            }
            if let Some(v) = take_flag(rest, "--layer") {
                patch.insert("layer".into(), json!(v));
            }
            if let Some(v) = take_flag(rest, "--kind") {
                patch.insert("kind".into(), json!(v));
            }
            if let Some(v) = take_flag(rest, "--status") {
                patch.insert("status".into(), json!(v));
            }
            if let Some(v) = take_flag(rest, "--sensitivity") {
                patch.insert("sensitivity".into(), json!(v));
            }
            if let Some(v) = take_flag(rest, "--tags") {
                patch.insert(
                    "tags".into(),
                    json!(v
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()),
                );
            }
            if has_flag(rest, "--lock") {
                patch.insert("locked".into(), json!(true));
            }
            if has_flag(rest, "--unlock") {
                patch.insert("locked".into(), json!(false));
            }
            if has_flag(rest, "--clear-project") {
                patch.insert("clear_project".into(), json!(true));
            }
            if let Some(v) = take_flag(rest, "--project") {
                let projects = cli.api(&vault, "projects.list", json!({}))?;
                let found = projects.as_array().and_then(|a| {
                    a.iter().find(|p| {
                        p["name"]
                            .as_str()
                            .map(|n| n.eq_ignore_ascii_case(&v))
                            .unwrap_or(false)
                            || p["id"].as_str() == Some(v.as_str())
                    })
                });
                match found {
                    Some(p) => {
                        patch.insert("project_id".into(), p["id"].clone());
                    }
                    None => {
                        let p = cli.api(&vault, "projects.create", json!({"name": v}))?;
                        patch.insert("project_id".into(), p["id"].clone());
                    }
                }
            }
            let patch = Value::Object(patch);
            let data = cli.api(&vault, "memories.update", json!({"id": id, "patch": patch}))?;
            println!(
                "Updated memory {} (revision {})",
                data["id"].as_str().unwrap_or(""),
                data["revision"]
            );
            Ok(())
        }
        "delete" => {
            let vault = cli.open()?;
            let id = positionals(rest)
                .first()
                .cloned()
                .ok_or("memory id is required")?;
            cli.api(&vault, "memories.delete", json!({"id": id}))?;
            println!("Soft-deleted memory {id}");
            Ok(())
        }
        "process" => {
            let vault = cli.open()?;
            let id = positionals(rest)
                .first()
                .cloned()
                .ok_or("memory id is required")?;
            let data = cli.api(&vault, "memories.process", json!({"id": id}))?;
            print_pretty(&data);
            Ok(())
        }
        "project" | "projects" => {
            let vault = cli.open()?;
            let sub = positionals(rest)
                .first()
                .cloned()
                .unwrap_or_else(|| "list".into());
            if sub == "create" {
                let name = take_flag(rest, "--name")
                    .or_else(|| positionals(rest).get(1).cloned())
                    .ok_or("project name is required")?;
                let data = cli.api(
                    &vault,
                    "projects.create",
                    json!({
                        "name": name,
                        "description": take_flag(rest, "--description").unwrap_or_default(),
                        "color": take_flag(rest, "--color").unwrap_or_else(|| "#8B5CF6".into()),
                    }),
                )?;
                println!(
                    "Created project {} ({})",
                    data["id"].as_str().unwrap_or(""),
                    data["name"].as_str().unwrap_or("")
                );
            } else if sub == "delete" {
                let id = positionals(rest)
                    .get(1)
                    .cloned()
                    .ok_or("project id is required")?;
                cli.api(&vault, "projects.delete", json!({"id": id}))?;
                println!("Deleted project {id}");
            } else {
                let data = cli.api(&vault, "projects.list", json!({}))?;
                if has_flag(rest, "--json") {
                    print_pretty(&data);
                } else {
                    for p in data.as_array().cloned().unwrap_or_default() {
                        println!(
                            "{}  {}  ({} memories, {} decisions)",
                            p["id"].as_str().unwrap_or(""),
                            p["name"].as_str().unwrap_or(""),
                            p["memory_count"],
                            p["decision_count"]
                        );
                    }
                }
            }
            Ok(())
        }
        "graph" => {
            let vault = cli.open()?;
            let mut args = json!({});
            if let Some(v) = take_flag(rest, "--project") {
                args["project"] = json!(v);
            }
            let data = cli.api(&vault, "graph", args)?;
            print_pretty(&data);
            Ok(())
        }
        "token" => {
            let vault = cli.open()?;
            let sub = positionals(rest)
                .first()
                .cloned()
                .unwrap_or_else(|| "list".into());
            match sub.as_str() {
                "create" => {
                    let name = take_flag(rest, "--name").unwrap_or_else(|| "MCP client".into());
                    let scopes: Vec<String> = take_flag(rest, "--scopes")
                        .unwrap_or_else(|| "memory:read".into())
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect();
                    let mut args = json!({"name": name, "scopes": scopes});
                    if let Some(days) =
                        take_flag(rest, "--expires-days").and_then(|v| v.parse::<i64>().ok())
                    {
                        args["expires_at"] = json!(secretvault_core::now_ms() + days * 86_400_000);
                    }
                    let data = cli.api(&vault, "clients.create", args)?;
                    println!("Client id: {}", data["client"]["id"].as_str().unwrap_or(""));
                    println!("Scopes: {}", data["client"]["scopes"]);
                    println!(
                        "Token (shown once, store securely): {}",
                        data["token"].as_str().unwrap_or("")
                    );
                }
                "revoke" => {
                    let id = positionals(rest)
                        .get(1)
                        .cloned()
                        .ok_or("client id is required")?;
                    cli.api(&vault, "clients.revoke", json!({"id": id}))?;
                    println!("Revoked client {id}");
                }
                _ => {
                    let data = cli.api(&vault, "clients.list", json!({}))?;
                    print_pretty(&data);
                }
            }
            Ok(())
        }
        "mcp-stdio" => {
            let vault = cli.open()?;
            let auth = if let Some(token) =
                take_flag(rest, "--token").or_else(|| std::env::var("SECRETVAULT_TOKEN").ok())
            {
                vault
                    .authenticate_token(&token)
                    .map_err(|e| e.to_string())?
            } else {
                AuthContext::full_local_user()
            };
            let stdin = std::io::stdin();
            let mut stdout = std::io::stdout();
            for line in stdin.lock().lines() {
                let line = line.map_err(|e| e.to_string())?;
                if line.trim().is_empty() {
                    continue;
                }
                if let Some(resp) = vault.handle_mcp_message(&auth, &line) {
                    writeln!(stdout, "{resp}").map_err(|e| e.to_string())?;
                    stdout.flush().map_err(|e| e.to_string())?;
                }
            }
            Ok(())
        }
        "mcp-http" => {
            let vault = cli.open()?;
            let port = take_flag(rest, "--port")
                .and_then(|v| v.parse::<u16>().ok())
                .unwrap_or(8765);
            let status = vault.start_http_server(port).map_err(|e| e.to_string())?;
            eprintln!(
                "SecretVault MCP server listening on {} (loopback only)",
                status.endpoint
            );
            eprintln!("Press Ctrl-C to stop.");
            loop {
                std::thread::sleep(std::time::Duration::from_secs(3600));
            }
        }
        "export" => {
            let vault = cli.open()?;
            let file = positionals(rest)
                .first()
                .cloned()
                .ok_or("export file path is required")?;
            let data = cli.api(
                &vault,
                "backup.export",
                json!({
                    "passphrase": take_flag(rest, "--passphrase"),
                    "include_attachments": has_flag(rest, "--attachments"),
                }),
            )?;
            let text = data["data"].as_str().unwrap_or("");
            fs::write(&file, text).map_err(|e| e.to_string())?;
            println!(
                "Exported {} bytes to {file} (encrypted={})",
                text.len(),
                data["encrypted"]
            );
            Ok(())
        }
        "import" => {
            let vault = cli.open()?;
            let file = positionals(rest)
                .first()
                .cloned()
                .ok_or("import file path is required")?;
            let text = fs::read_to_string(&file).map_err(|e| e.to_string())?;
            let data = cli.api(
                &vault,
                "backup.import",
                json!({
                    "data": text,
                    "passphrase": take_flag(rest, "--passphrase"),
                }),
            )?;
            print_pretty(&data);
            Ok(())
        }
        "stats" | "dashboard" => {
            let vault = cli.open()?;
            let data = cli.api(&vault, "dashboard", json!({}))?;
            print_pretty(&data);
            Ok(())
        }
        "audit" => {
            let vault = cli.open()?;
            let limit = take_flag(rest, "--limit")
                .and_then(|v| v.parse::<i64>().ok())
                .unwrap_or(50);
            let data = cli.api(&vault, "audit.list", json!({"limit": limit}))?;
            print_pretty(&data);
            Ok(())
        }
        "benchmark" => run_benchmark(
            take_flag(rest, "--count")
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(500),
            take_flag(rest, "--queries")
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(200),
        ),
        _ => Err(format!("unknown command: {cmd}\n\n{}", usage())),
    }
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() as f64 - 1.0) * p).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

fn run_benchmark(count: usize, queries: usize) -> Result<(), String> {
    let tmp = std::env::temp_dir().join(format!("sv_bench_{}", secretvault_core::now_ms()));
    fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let mut key = [0u8; 32];
    getrandom::getrandom(&mut key).map_err(|e| e.to_string())?;
    let key_hex = hex::encode(key);
    let vault = Arc::new(
        Vault::open_hex(tmp.join("bench.db"), tmp.join("attachments"), &key_hex)
            .map_err(|e| e.to_string())?,
    );
    let topics = [
        "architecture",
        "cryptography",
        "android",
        "cloudflare",
        "retrieval",
        "privacy",
        "sync",
        "testing",
        "design",
        "database",
    ];
    let projects = ["Alpha", "Beta", "Gamma", "Delta"];
    for p in projects {
        dispatch(&vault, "projects.create", &json!({"name": p}));
    }
    let t0 = Instant::now();
    let mut capture_samples = Vec::with_capacity(count);
    let mut ids = Vec::new();
    for i in 0..count {
        let topic = topics[i % topics.len()];
        let topic2 = topics[(i * 7 + 3) % topics.len()];
        let content = format!(
            "Note {i}: {topic} and {topic2} notes for the project. The system uses encrypted storage, blind token indexes and deterministic local ranking. \
             Decision: use {topic} budget profile {i} for milestone {}. Structured observation with details about {topic2} reliability and {topic} benchmarks.",
            i % 17
        );
        let cstart = Instant::now();
        let detail = cli_capture_direct(
            &vault,
            &json!({
                "title": format!("{topic} note {i}"),
                "content": content,
                "project": projects[i % projects.len()],
                "tags": [topic, topic2],
                "kind": if i % 5 == 0 { "decision" } else { "note" },
                "layer": if i % 7 == 0 { "long_term" } else { "raw" },
            }),
        )?;
        capture_samples.push(cstart.elapsed().as_secs_f64() * 1000.0);
        ids.push(detail["id"].as_str().unwrap_or("").to_string());
    }
    let indexing_total_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let capture_ms = indexing_total_ms / count.max(1) as f64;
    capture_samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

    let mut results = serde_json::Map::new();
    for mode in ["keyword", "semantic", "hybrid"] {
        let mut samples = Vec::with_capacity(queries);
        let mut cold_ms = 0.0;
        let mut returned = 0usize;
        for q in 0..queries {
            let query = format!(
                "{} {} budget milestone {}",
                topics[q % topics.len()],
                topics[(q * 3 + 1) % topics.len()],
                q % 17
            );
            let start = Instant::now();
            let res = dispatch(
                &vault,
                "search",
                &json!({"query": query, "mode": mode, "limit": 10, "project": projects[q % projects.len()]}),
            );
            let elapsed = start.elapsed().as_secs_f64() * 1000.0;
            if q == 0 {
                cold_ms = elapsed;
            }
            samples.push(elapsed);
            returned += res
                .pointer("/data/hits")
                .and_then(|h| h.as_array())
                .map(|a| a.len())
                .unwrap_or(0);
        }
        samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let warm: Vec<f64> = if samples.len() > 1 {
            samples[1..].to_vec()
        } else {
            samples.clone()
        };
        results.insert(
            mode.to_string(),
            json!({
                "samples": samples.len(),
                "cold_ms": cold_ms,
                "p50_ms": percentile(&warm, 0.50),
                "p95_ms": percentile(&warm, 0.95),
                "max_ms": warm.last().copied().unwrap_or(0.0),
                "mean_ms": warm.iter().sum::<f64>() / warm.len().max(1) as f64,
                "avg_hits": returned as f64 / samples.len().max(1) as f64,
            }),
        );
    }

    // Unfiltered retrieval exercises every eligible memory (scaling check).
    let global_queries = (queries / 4).max(5);
    let mut global_results = serde_json::Map::new();
    for mode in ["keyword", "semantic", "hybrid"] {
        let mut samples = Vec::with_capacity(global_queries);
        let mut cold_ms = 0.0;
        let mut candidates = 0usize;
        for q in 0..global_queries {
            let query = format!(
                "{} {} budget milestone {}",
                topics[q % topics.len()],
                topics[(q * 3 + 1) % topics.len()],
                q % 17
            );
            let start = Instant::now();
            let res = dispatch(
                &vault,
                "search",
                &json!({"query": query, "mode": mode, "limit": 10}),
            );
            let elapsed = start.elapsed().as_secs_f64() * 1000.0;
            if q == 0 {
                cold_ms = elapsed;
            }
            candidates = res
                .pointer("/data/total_candidates")
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as usize;
            samples.push(elapsed);
        }
        samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let warm: Vec<f64> = if samples.len() > 1 {
            samples[1..].to_vec()
        } else {
            samples.clone()
        };
        global_results.insert(
            mode.to_string(),
            json!({
                "samples": samples.len(),
                "cold_ms": cold_ms,
                "p50_ms": percentile(&warm, 0.50),
                "p95_ms": percentile(&warm, 0.95),
                "max_ms": warm.last().copied().unwrap_or(0.0),
                "mean_ms": warm.iter().sum::<f64>() / warm.len().max(1) as f64,
                "candidates": candidates,
            }),
        );
    }

    // Rust-side UI aggregate queries replace loading/decrypting hundreds of
    // full memory rows over JNI just to show folder or document lists.
    let mut ui_overview = serde_json::Map::new();
    for (name, op, args) in [
        ("folders_list", "folders.list", json!({})),
        ("documents_list", "documents.list", json!({"limit": 500})),
    ] {
        let mut samples = Vec::with_capacity(20);
        let mut payload_bytes = 0usize;
        let mut item_count = 0usize;
        for i in 0..20 {
            let start = Instant::now();
            let res = dispatch(&vault, op, &args);
            let elapsed = start.elapsed().as_secs_f64() * 1000.0;
            if i == 0 {
                payload_bytes = serde_json::to_vec(&res).map(|v| v.len()).unwrap_or(0);
                let data = res.get("data");
                item_count = if name == "folders_list" {
                    data.and_then(|d| d.get("folders"))
                        .and_then(|v| v.as_array())
                        .map(|a| a.len())
                        .unwrap_or(0)
                } else {
                    data.and_then(|v| v.as_array())
                        .map(|a| a.len())
                        .unwrap_or(0)
                };
            }
            samples.push(elapsed);
        }
        samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        ui_overview.insert(
            name.to_string(),
            json!({
                "samples": samples.len(),
                "p50_ms": percentile(&samples, 0.50),
                "p95_ms": percentile(&samples, 0.95),
                "items": item_count,
                "payload_bytes": payload_bytes,
            }),
        );
    }

    let mut graph_results = serde_json::Map::new();
    for (name, args) in [
        (
            "project_full",
            json!({"project": "Alpha", "include_sensitive": true}),
        ),
        ("global_full", json!({"include_sensitive": true})),
    ] {
        let mut samples = Vec::with_capacity(10);
        let mut payload_bytes = 0usize;
        let mut nodes = 0usize;
        let mut edges = 0usize;
        for i in 0..10 {
            let start = Instant::now();
            let res = dispatch(&vault, "graph", &args);
            let elapsed = start.elapsed().as_secs_f64() * 1000.0;
            if i == 0 {
                payload_bytes = serde_json::to_vec(&res).map(|v| v.len()).unwrap_or(0);
                nodes = res
                    .pointer("/data/nodes")
                    .and_then(|v| v.as_array())
                    .map(|a| a.len())
                    .unwrap_or(0);
                edges = res
                    .pointer("/data/edges")
                    .and_then(|v| v.as_array())
                    .map(|a| a.len())
                    .unwrap_or(0);
            }
            samples.push(elapsed);
        }
        samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        graph_results.insert(
            name.to_string(),
            json!({
                "samples": samples.len(),
                "p50_ms": percentile(&samples, 0.50),
                "p95_ms": percentile(&samples, 0.95),
                "nodes": nodes,
                "edges": edges,
                "payload_bytes": payload_bytes,
            }),
        );
    }

    // Portable package export/import and token lifecycle operations are also
    // measured because they cross Rust, SQLite, encryption and ZIP handling.
    let alpha_id = dispatch(&vault, "projects.list", &json!({}))
        .pointer("/data")
        .and_then(|d| d.as_array())
        .and_then(|a| {
            a.iter()
                .find(|p| p.get("name").and_then(|n| n.as_str()) == Some("Alpha"))
                .and_then(|p| p.get("id"))
                .and_then(|id| id.as_str())
                .map(str::to_string)
        })
        .unwrap_or_default();
    let package_path = tmp.join("alpha.svproject.zip");
    let mut package_export_ms = Vec::new();
    let mut package_bytes = 0u64;
    let mut package_memories = 0usize;
    for i in 0..3 {
        let start = Instant::now();
        let res = dispatch(
            &vault,
            "project_package.export",
            &json!({"project_id": alpha_id, "dest": package_path, "overwrite": i > 0}),
        );
        package_export_ms.push(start.elapsed().as_secs_f64() * 1000.0);
        if i == 0 {
            package_bytes = fs::metadata(&package_path).map(|m| m.len()).unwrap_or(0);
            package_memories = res
                .pointer("/data/memories")
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as usize;
        }
    }
    package_export_ms.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let import_target = Arc::new(
        Vault::open_hex(
            tmp.join("bench-import.db"),
            tmp.join("import-attachments"),
            &key_hex,
        )
        .map_err(|e| e.to_string())?,
    );
    let import_start = Instant::now();
    let import_res = dispatch(
        &import_target,
        "project_package.import",
        &json!({"path": package_path, "conflict_mode": "copy"}),
    );
    let package_import_ms = import_start.elapsed().as_secs_f64() * 1000.0;
    let package_imported_memories = import_res
        .pointer("/data/memories_imported")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let package_imported_ok = import_res
        .get("ok")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    // Streaming attachment and backup evidence: a 26 MiB attachment (above the
    // old 25 MiB upload cap) is added, exported, backed up encrypted and
    // imported into a fresh vault without holding the payload in SQLite.
    let large_path = tmp.join("bench-large.bin");
    {
        use std::io::Write as _;
        let mut f = fs::File::create(&large_path).map_err(|e| e.to_string())?;
        let mut state: u64 = 0xD1B5_4A32_D192_ED03;
        let mut block = vec![0u8; 1024 * 1024];
        let total_blocks = 26usize;
        for _ in 0..total_blocks {
            for b in block.iter_mut() {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                *b = (state & 0xff) as u8;
            }
            f.write_all(&block).map_err(|e| e.to_string())?;
        }
        f.sync_all().ok();
    }
    let large_bytes = fs::metadata(&large_path).map(|m| m.len()).unwrap_or(0);
    let first_memory_id = ids.first().cloned().unwrap_or_default();
    let stream_add_start = Instant::now();
    let stream_add_res = dispatch(
        &vault,
        "attachments.add",
        &json!({
            "memory_id": first_memory_id,
            "path": large_path,
            "filename": "bench-large.bin",
            "mime": "application/octet-stream",
            "operation_id": "bench-large-attach"
        }),
    );
    let stream_add_ms = stream_add_start.elapsed().as_secs_f64() * 1000.0;
    let stream_att_id = stream_add_res
        .pointer("/data/id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let stream_export_path = tmp.join("bench-large-export.bin");
    let stream_export_start = Instant::now();
    let stream_export_res = dispatch(
        &vault,
        "attachments.export",
        &json!({"id": stream_att_id, "dest": stream_export_path, "operation_id": "bench-large-export"}),
    );
    let stream_export_ms = stream_export_start.elapsed().as_secs_f64() * 1000.0;
    let stream_backup_path = tmp.join("bench-large.svbak");
    let stream_backup_start = Instant::now();
    let stream_backup_res = dispatch(
        &vault,
        "backup.export_file",
        &json!({
            "dest": stream_backup_path,
            "passphrase": "benchmark-passphrase",
            "include_attachments": true,
            "operation_id": "bench-large-backup-export"
        }),
    );
    let stream_backup_export_ms = stream_backup_start.elapsed().as_secs_f64() * 1000.0;
    let stream_backup_bytes = fs::metadata(&stream_backup_path)
        .map(|m| m.len())
        .unwrap_or(0);
    let stream_backup_import_start = Instant::now();
    let stream_backup_import_res = dispatch(
        &import_target,
        "backup.import_file",
        &json!({
            "path": stream_backup_path,
            "passphrase": "benchmark-passphrase",
            "operation_id": "bench-large-backup-import"
        }),
    );
    let stream_backup_import_ms = stream_backup_import_start.elapsed().as_secs_f64() * 1000.0;

    let mut prefs_samples_save = Vec::new();
    let mut prefs_samples_get = Vec::new();
    for _ in 0..10 {
        let start = Instant::now();
        let _ = dispatch(
            &vault,
            "graph.preferences.save",
            &json!({"scope": "project", "project_id": alpha_id, "preferences": {"layout": "cluster"}}),
        );
        prefs_samples_save.push(start.elapsed().as_secs_f64() * 1000.0);
        let start = Instant::now();
        let _ = dispatch(
            &vault,
            "graph.preferences.get",
            &json!({"scope": "project", "project_id": alpha_id}),
        );
        prefs_samples_get.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    prefs_samples_save.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    prefs_samples_get.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

    let token_start = Instant::now();
    let mut token_ids = Vec::new();
    for i in 0..10 {
        let res = dispatch(
            &vault,
            "clients.create",
            &json!({"name": format!("bench-client-{i}"), "scopes": ["memory:read"]}),
        );
        if let Some(id) = res
            .pointer("/data/client/id")
            .and_then(|v| v.as_str())
            .map(str::to_string)
        {
            token_ids.push(id);
        }
    }
    let token_create_10_ms = token_start.elapsed().as_secs_f64() * 1000.0;
    let start = Instant::now();
    let _ = dispatch(&vault, "clients.list", &json!({}));
    let token_list_ms = start.elapsed().as_secs_f64() * 1000.0;
    let start = Instant::now();
    let rotate_client_id = token_ids.first().cloned().unwrap_or_default();
    let _ = dispatch(&vault, "clients.rotate", &json!({"id": rotate_client_id}));
    let token_rotate_ms = start.elapsed().as_secs_f64() * 1000.0;
    let start = Instant::now();
    let _ = dispatch(&vault, "clients.revoke_all", &json!({}));
    let token_revoke_all_ms = start.elapsed().as_secs_f64() * 1000.0;
    let start = Instant::now();
    let _ = dispatch(&vault, "clients.delete", &json!({"id": rotate_client_id}));
    let token_delete_ms = start.elapsed().as_secs_f64() * 1000.0;

    let db_bytes = fs::metadata(tmp.join("bench.db"))
        .map(|m| m.len())
        .unwrap_or(0);
    let attachments_bytes = dir_bytes(&tmp.join("attachments"));
    let peak_rss_kb = read_peak_rss_kb();
    let report = json!({
        "timestamp_ms": secretvault_core::now_ms(),
        "memories": count,
        "queries_per_mode": queries,
        "indexing_total_ms": indexing_total_ms,
        "capture_avg_ms": capture_ms,
        "capture": {
            "mean_ms": capture_ms,
            "p50_ms": percentile(&capture_samples, 0.50),
            "p95_ms": percentile(&capture_samples, 0.95),
            "max_ms": capture_samples.last().copied().unwrap_or(0.0),
        },
        "db_bytes": db_bytes,
        "attachments_bytes": attachments_bytes,
        "total_storage_bytes": db_bytes + attachments_bytes,
        "bytes_per_memory": (db_bytes + attachments_bytes) as f64 / count.max(1) as f64,
        "peak_rss_kb": peak_rss_kb,
        "search": results,
        "global_search": global_results,
        "ui_overview": ui_overview,
        "graph": graph_results,
        "package": {
            "memories": package_memories,
            "archive_bytes": package_bytes,
            "export_samples": package_export_ms.len(),
            "export_p50_ms": percentile(&package_export_ms, 0.50),
            "export_p95_ms": percentile(&package_export_ms, 0.95),
            "import_ok": package_imported_ok,
            "import_ms": package_import_ms,
            "imported_memories": package_imported_memories,
        },
        "streaming": {
            "attachment_bytes": large_bytes,
            "add_ok": stream_add_res.get("ok").and_then(|v| v.as_bool()).unwrap_or(false),
            "add_ms": stream_add_ms,
            "export_ok": stream_export_res.get("ok").and_then(|v| v.as_bool()).unwrap_or(false),
            "export_ms": stream_export_ms,
            "backup_export_ok": stream_backup_res.get("ok").and_then(|v| v.as_bool()).unwrap_or(false),
            "backup_export_ms": stream_backup_export_ms,
            "backup_file_bytes": stream_backup_bytes,
            "backup_import_ok": stream_backup_import_res.get("ok").and_then(|v| v.as_bool()).unwrap_or(false),
            "backup_import_ms": stream_backup_import_ms,
        },
        "graph_preferences": {
            "save_p50_ms": percentile(&prefs_samples_save, 0.50),
            "save_p95_ms": percentile(&prefs_samples_save, 0.95),
            "get_p50_ms": percentile(&prefs_samples_get, 0.50),
            "get_p95_ms": percentile(&prefs_samples_get, 0.95),
        },
        "tokens": {
            "create_10_total_ms": token_create_10_ms,
            "list_ms": token_list_ms,
            "rotate_ms": token_rotate_ms,
            "revoke_all_ms": token_revoke_all_ms,
            "delete_ms": token_delete_ms,
        },
        "environment": {
            "version": env!("CARGO_PKG_VERSION"),
            "target_arch": std::env::consts::ARCH,
            "os": std::env::consts::OS,
            "note": "Release/benchmark timing on host; Android device timings not measured (no device available).",
            "workload": "synthetic deterministic notes with tags, projects and decision lines; full-scope graph queries (no node cap); 26 MiB streaming attachment/backup roundtrip; search cache warm after first (cold) query",
        }
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&report).unwrap_or_default()
    );
    let _ = fs::remove_dir_all(&tmp);
    let _ = ids;
    Ok(())
}

fn dir_bytes(path: &std::path::Path) -> u64 {
    let mut total = 0u64;
    if let Ok(entries) = fs::read_dir(path) {
        for entry in entries.flatten() {
            if let Ok(meta) = entry.metadata() {
                if meta.is_file() {
                    total += meta.len();
                }
            }
        }
    }
    total
}

fn read_peak_rss_kb() -> u64 {
    fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("VmHWM:"))
                .and_then(|l| l.split_whitespace().nth(1))
                .and_then(|v| v.parse::<u64>().ok())
        })
        .unwrap_or(0)
}

fn cli_capture_direct(vault: &Arc<Vault>, args: &Value) -> Result<Value, String> {
    let input: CaptureInput = serde_json::from_value(args.clone()).map_err(|e| e.to_string())?;
    let detail = vault
        .capture_memory(&input, "benchmark")
        .map_err(|e| e.to_string())?;
    serde_json::to_value(detail).map_err(|e| e.to_string())
}
