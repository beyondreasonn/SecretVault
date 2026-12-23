import { DatabaseSync } from "node:sqlite";
import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
import worker from "../src/index.ts";
import { b64url, sha256Bytes } from "../src/lib.ts";

class D1Shim {
  db: DatabaseSync;
  constructor(db: DatabaseSync) { this.db = db; }
  prepare(query: string) {
    const stmt = this.db.prepare(query);
    const wrap = (values: unknown[]) => ({
      first: async <T>(col?: string) => {
        const row = stmt.get(...(values as never[])) as Record<string, unknown> | undefined;
        if (!row) return null;
        return (col ? row[col] : row) as T;
      },
      all: async <T>() => ({ results: stmt.all(...(values as never[])) as T[], success: true }),
      run: async () => { const r = stmt.run(...(values as never[])); return { success: true, meta: { changes: Number(r.changes) } }; },
    });
    return {
      bind: (...values: unknown[]) => wrap(values),
      first: <T>(col?: string) => wrap([]).first<T>(col),
      all: <T>() => wrap([]).all<T>(),
      run: () => wrap([]).run(),
    };
  }
}
class R2Shim {
  map = new Map<string, Uint8Array>();
  async put(key: string, value: string | ArrayBuffer | Uint8Array) {
    if (typeof value === "string") this.map.set(key, new TextEncoder().encode(value));
    else if (value instanceof Uint8Array) this.map.set(key, value);
    else this.map.set(key, new Uint8Array(value));
  }
  async get(key: string) {
    const v = this.map.get(key);
    if (!v) return null;
    return { text: async () => new TextDecoder().decode(v), arrayBuffer: async () => v.buffer.slice(v.byteOffset, v.byteOffset + v.byteLength) };
  }
  async delete(key: string) { this.map.delete(key); }
}

const sqlite = new DatabaseSync(":memory:");
sqlite.exec(readFileSync(new URL("../migrations/0001_init.sql", import.meta.url), "utf8"));
const env: any = {
  DB: new D1Shim(sqlite),
  BLOBS: new R2Shim(),
  DATA_ENCRYPTION_KEY: Buffer.alloc(32, 7).toString("base64"),
  ACCESS_TOKEN_TTL_SECONDS: "900",
  REFRESH_TOKEN_TTL_SECONDS: "2592000",
  RATE_LIMIT_MCP_PER_MIN: "1000",
  RATE_LIMIT_SYNC_PER_MIN: "1000",
  RATE_LIMIT_AUTH_PER_MIN: "1000",
  DAILY_MCP_QUOTA: "10000",
};
const BASE = "https://gateway.test";
async function call(method: string, path: string, opts: { token?: string; body?: unknown; headers?: Record<string, string> } = {}) {
  const headers: Record<string, string> = { ...(opts.headers || {}) };
  if (opts.token) headers.Authorization = `Bearer ${opts.token}`;
  let body: string | undefined;
  if (opts.body !== undefined) { headers["Content-Type"] = "application/json"; body = JSON.stringify(opts.body); }
  return worker.fetch(new Request(BASE + path, { method, headers, body }), env);
}
let passed = 0;
function ok(cond: unknown, msg: string) { assert.ok(cond, msg); passed++; }

// health + metadata
let r = await call("GET", "/health");
ok(r.status === 200 && (await r.json()).name === "secretvault", "health");
r = await call("GET", "/.well-known/oauth-protected-resource");
ok(r.status === 200 && (await r.json()).authorization_servers[0] === BASE, "protected resource metadata");
r = await call("GET", "/.well-known/oauth-authorization-server");
let meta = await r.json();
ok(meta.code_challenge_methods_supported[0] === "S256", "oauth server metadata");
r = await call("GET", "/mcp");
ok(r.status === 401 && r.headers.get("WWW-Authenticate")?.includes("resource_metadata"), "mcp unauthenticated 401 with metadata");

// account registration
r = await call("POST", "/v1/account/register", { body: { email: "User@Example.com" } });
ok(r.status === 201, "account register");
const acct = await r.json();
ok(acct.sync_token.startsWith("sv_sync_") && acct.account_id.startsWith("acct_"), "token shape");
r = await call("POST", "/v1/account/register", { body: { email: "bad" } });
ok(r.status === 400, "invalid email rejected");

// OAuth DCR + PKCE
r = await call("POST", "/oauth/register", { body: { client_name: "Test MCP", redirect_uris: ["http://127.0.0.1:9999/cb"], scope: "memory:read memory:write memory:read:sensitive" } });
ok(r.status === 201, "DCR works");
const client = await r.json();
r = await call("POST", "/oauth/register", { body: { client_name: "bad", redirect_uris: ["http://evil.example/cb"] } });
ok(r.status === 400, "non-loopback http redirect rejected");
r = await call("POST", "/oauth/register", { body: { client_name: "bad", redirect_uris: ["https://ok.example/cb"], scope: "sync" } });
ok(r.status === 400, "sync scope rejected for OAuth");

const verifier = b64url(new Uint8Array(48).map((_, i) => i + 1));
const challenge = b64url(await sha256Bytes(verifier));
const params = new URLSearchParams({
  response_type: "code", client_id: client.client_id, redirect_uri: "http://127.0.0.1:9999/cb",
  code_challenge: challenge, code_challenge_method: "S256", state: "st-123",
  scope: "memory:read memory:write memory:read:sensitive",
});
r = await call("GET", `/oauth/authorize?${params}`);
ok(r.status === 200 && (await r.text()).includes("Authorize Test MCP"), "consent page");
r = await call("POST", "/oauth/authorize", { headers: { "Content-Type": "application/x-www-form-urlencoded" }, body: undefined });
// use URLSearchParams body via fetch directly for form
const form = new URLSearchParams({ ...Object.fromEntries(params), account_token: acct.sync_token });
r = await worker.fetch(new Request(BASE + "/oauth/authorize", { method: "POST", headers: { "Content-Type": "application/x-www-form-urlencoded" }, body: form.toString() }), env);
ok(r.status === 302, "authorize redirects");
const redir = new URL(r.headers.get("Location")!);
ok(redir.searchParams.get("state") === "st-123" && redir.searchParams.get("code")?.startsWith("sv_code_"), "code + state");
const code = redir.searchParams.get("code")!;

r = await call("POST", "/oauth/token", { body: { grant_type: "authorization_code", code, code_verifier: "wrong-verifier-wrong-verifier-wrong-verifier-wrong", client_id: client.client_id, redirect_uri: "http://127.0.0.1:9999/cb" } });
ok(r.status === 400, "bad PKCE rejected");
r = await call("POST", "/oauth/token", { body: { grant_type: "authorization_code", code, code_verifier: verifier, client_id: client.client_id, redirect_uri: "http://127.0.0.1:9999/cb" } });
ok(r.status === 200, "token exchange");
let toks = await r.json();
ok(toks.access_token.startsWith("sv_at_") && toks.refresh_token.startsWith("sv_rt_"), "token shapes");
r = await call("POST", "/oauth/token", { body: { grant_type: "authorization_code", code, code_verifier: verifier, client_id: client.client_id, redirect_uri: "http://127.0.0.1:9999/cb" } });
ok(r.status === 400, "auth code single-use");

// remote sync push: normal + locked + sensitive + project
const now = Date.now();
const recs = [
  { collection: "project", id: "proj_1", updated_at: now, revision: 1, data: { id: "proj_1", name: "Apollo", description: "Moon mission notes", color: "#8B5CF6", created_at: now, updated_at: now, archived: false, revision: 1 } },
  { collection: "memory", id: "mem_norm", updated_at: now, revision: 1, data: { id: "mem_norm", kind: "note", layer: "raw", title: "Launch checklist", content: "Decision: use methane engine for Apollo launch. Verify tank pressure.", summary: "Launch checklist for Apollo", source_type: "note", source_ref: "device://note/1", project_id: "proj_1", status: "confirmed", sensitivity: "normal", locked: false, pinned: false, importance: 0.8, confidence: 0.9, created_at: now, updated_at: now, revision: 1, tags: ["rocket"], entities: ["Apollo"], attachments: [] } },
  { collection: "memory", id: "mem_locked", updated_at: now, revision: 1, data: { id: "mem_locked", kind: "note", layer: "raw", title: "LOCKED SECRET", content: "locked canary value", summary: "locked canary", source_type: "note", source_ref: "device://note/2", project_id: "proj_1", status: "confirmed", sensitivity: "normal", locked: true, pinned: false, importance: 0.5, confidence: 0.5, created_at: now, updated_at: now, revision: 1, tags: [], entities: [], attachments: [] } },
  { collection: "memory", id: "mem_sens", updated_at: now, revision: 1, data: { id: "mem_sens", kind: "note", layer: "raw", title: "Medical record", content: "sensitive canary value", summary: "medical", source_type: "note", source_ref: "device://note/3", project_id: null, status: "confirmed", sensitivity: "sensitive", locked: false, pinned: false, importance: 0.5, confidence: 0.5, created_at: now, updated_at: now, revision: 1, tags: [], entities: [], attachments: [] } },
];
r = await call("POST", "/v1/sync", { token: acct.sync_token, body: { since_seq: 0, records: recs } });
ok(r.status === 200, "sync push");
let sync = await r.json();
ok(sync.accepted === 3 && sync.skipped_locked === 1, `accepted 3 skipped locked (${sync.accepted}/${sync.skipped_locked})`);
ok(!JSON.stringify(sync).includes("locked canary"), "locked memory never returned");
r = await call("GET", "/v1/account", { token: acct.sync_token });
let ainfo = await r.json();
ok(ainfo.record_count === 3, "record count excludes locked");
// verify R2 data is ciphertext (no plaintext canary)
const rawBlobs = Array.from((env.BLOBS as R2Shim).map.values()).map((b) => new TextDecoder().decode(b)).join("\n");
ok(!rawBlobs.includes("Launch checklist") && !rawBlobs.includes("Apollo"), "R2 stores ciphertext, not plaintext");

// MCP initialize / tools/list / prompts / resources
async function rpc(method: string, params: unknown, token = toks.access_token, id: number | string = 1) {
  const res = await call("POST", "/mcp", { token, body: { jsonrpc: "2.0", id, method, params } });
  return { status: res.status, body: await res.json() };
}
r = await call("POST", "/mcp", { token: toks.access_token, body: { jsonrpc: "2.0", method: "notifications/initialized" } });
ok(r.status === 202, "notification accepted with 202");
let rr = await rpc("initialize", { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "test", version: "1" } });
ok(rr.body.result.protocolVersion === "2025-06-18" && rr.body.result.capabilities.tools, "initialize");
rr = await rpc("tools/list", {});
ok(rr.body.result.tools.length === 11, "11 MCP tools");
const toolNames = rr.body.result.tools.map((t: any) => t.name).sort();
assert.deepEqual(toolNames, ["delete_memory","find_relationships","get_knowledge_graph","get_memory","get_memory_sources","get_project_context","list_projects","save_memory","search_documents","search_memory","update_memory"].sort());
passed++;
rr = await rpc("prompts/list", {});
ok(rr.body.result.prompts.length === 5, "5 prompts");
rr = await rpc("resources/templates/list", {});
ok(rr.body.result.resourceTemplates.length === 3, "resource templates");
rr = await rpc("resources/list", {});
ok(rr.body.result.resources.some((x: any) => x.uri === "secretvault://projects/proj_1"), "project resource listed");

// search excludes locked, includes normal
rr = await rpc("tools/call", { name: "search_memory", arguments: { query: "locked canary" } });
ok(rr.body.result.structuredContent.hits.every((h: any) => h.memory.id !== "mem_locked") && !JSON.stringify(rr.body.result.structuredContent.hits).includes("locked canary"), "locked canary not searchable");
rr = await rpc("tools/call", { name: "search_memory", arguments: { query: "methane engine launch" } });
ok(rr.body.result.structuredContent.hits.length >= 1 && rr.body.result.structuredContent.hits[0].memory.id === "mem_norm", "normal memory found");
ok(rr.body.result.structuredContent.hits[0].source.memory_id === "mem_norm", "source attribution");
rr = await rpc("tools/call", { name: "get_memory", arguments: { id: "mem_locked" } });
ok(rr.body.result.isError === true && /not_found|locked/.test(rr.body.result.content[0].text) && !JSON.stringify(rr.body.result).includes("locked canary"), "locked get_memory denied");
rr = await rpc("resources/read", { uri: "secretvault://memories/mem_locked" });
ok(rr.body.error && rr.body.error.code === -32002, "locked resource not accessible");
rr = await rpc("tools/call", { name: "get_memory", arguments: { id: "mem_sens" } });
ok(rr.body.result.isError === false, "sensitive readable with sensitive scope");

// delete scope: token lacks memory:delete -> denied; save default needs_review
rr = await rpc("tools/call", { name: "delete_memory", arguments: { id: "mem_norm", confirm: true } });
ok(rr.body.result.isError === true && /memory:delete/.test(rr.body.result.content[0].text), "delete scope enforced");
rr = await rpc("tools/call", { name: "save_memory", arguments: { title: "AI note", content: "Use titanium for the lander frame.", project: "Apollo", tags: ["metal"] } });
ok(rr.body.result.isError === false && rr.body.result.structuredContent.status === "needs_review", "save defaults needs_review");
const aiId = rr.body.result.structuredContent.id;
rr = await rpc("tools/call", { name: "update_memory", arguments: { id: aiId, content: "Use titanium alloy for the lander frame." } });
ok(rr.body.result.isError === false && rr.body.result.structuredContent.revision === 2, "update increments revision");
rr = await rpc("tools/call", { name: "update_memory", arguments: { id: "mem_locked", content: "hacked" } });
ok(rr.body.result.isError === true && /not_found|locked/.test(rr.body.result.content[0].text), "locked update denied");
rr = await rpc("tools/call", { name: "search_memory", arguments: { query: "titanium", project: "Apollo" } });
ok(rr.body.result.structuredContent.hits.some((h: any) => h.memory.id === aiId), "project filter by name");
rr = await rpc("tools/call", { name: "get_project_context", arguments: { project: "Apollo" } });
ok(rr.body.result.isError === false && /Apollo/.test(rr.body.result.structuredContent.context_text), "project context");
ok(!JSON.stringify(rr.body.result).includes("locked canary"), "context excludes locked");
rr = await rpc("tools/call", { name: "get_knowledge_graph", arguments: { project_id: "proj_1" } });
ok(rr.body.result.structuredContent.nodes.some((n: any) => n.id === "mem_norm"), "knowledge graph");
rr = await rpc("tools/call", { name: "find_relationships", arguments: { entity: "Apollo" } });
ok(rr.body.result.isError === false, "find relationships");
rr = await rpc("tools/call", { name: "get_memory_sources", arguments: { id: "mem_norm" } });
ok(rr.body.result.structuredContent.source_ref === "device://note/1", "memory sources");
rr = await rpc("tools/call", { name: "search_documents", arguments: { query: "launch" } });
ok(rr.body.result.isError === false, "search documents");
rr = await rpc("tools/call", { name: "delete_memory", arguments: { id: "mem_norm" } });
ok(rr.body.result.isError === true, "delete requires confirm and scope");
rr = await rpc("tools/call", { name: "search_memory", arguments: { query: "launch" } });
ok(rr.body.result.isError === false, "search after mutations");

// refresh rotation + reuse detection
r = await call("POST", "/oauth/token", { body: { grant_type: "refresh_token", refresh_token: toks.refresh_token, client_id: client.client_id } });
ok(r.status === 200, "refresh rotation");
const rotated = await r.json();
ok(rotated.refresh_token !== toks.refresh_token, "new refresh token issued");
r = await call("POST", "/oauth/token", { body: { grant_type: "refresh_token", refresh_token: toks.refresh_token, client_id: client.client_id } });
ok(r.status === 400, "reused refresh token rejected");
rr = await rpc("tools/call", { name: "list_projects", arguments: {} }, rotated.access_token);
ok(rr.status === 401, "family revoked after reuse (new access token rejected)");
// fresh login for deletion test
const params2 = new URLSearchParams({ ...Object.fromEntries(params), state: "s2", scope: "memory:read memory:write memory:delete memory:read:sensitive" });
const form2 = new URLSearchParams({ ...Object.fromEntries(params2), account_token: acct.sync_token });
r = await worker.fetch(new Request(BASE + "/oauth/authorize", { method: "POST", headers: { "Content-Type": "application/x-www-form-urlencoded" }, body: form2.toString() }), env);
const code2 = new URL(r.headers.get("Location")!).searchParams.get("code")!;
r = await call("POST", "/oauth/token", { body: { grant_type: "authorization_code", code: code2, code_verifier: verifier, client_id: client.client_id, redirect_uri: "http://127.0.0.1:9999/cb" } });
ok(r.status === 200, "second login");
const toks2 = await r.json();
rr = await rpc("tools/call", { name: "delete_memory", arguments: { id: "mem_norm", confirm: true } }, toks2.access_token);
ok(rr.body.result.isError === false && rr.body.result.structuredContent.deleted === true, "delete allowed with memory:delete scope + confirm");
// test revoke + account delete
r = await call("POST", "/oauth/revoke", { body: { token: toks2.refresh_token } });
ok(r.status === 200, "revoke endpoint");
r = await call("POST", "/oauth/token", { body: { grant_type: "refresh_token", refresh_token: toks2.refresh_token, client_id: client.client_id } });
ok(r.status === 400, "revoked refresh rejected");
r = await call("DELETE", "/v1/account", { token: acct.sync_token });
ok(r.status === 200, "account delete");
const del = await r.json();
ok(del.deleted === true && del.deleted_records >= 3 && env.BLOBS.map.size === 0, "account deletion wipes records+blobs");
r = await call("GET", "/v1/account", { token: acct.sync_token });
ok(r.status === 401, "deleted account token rejected");

// sync conflict + quota/size checks
r = await call("POST", "/v1/account/register", { body: {} });
const acct2 = await r.json();
r = await call("POST", "/v1/sync", { token: acct2.sync_token, body: { records: [{ collection: "memory", id: "m1", updated_at: 500, revision: 2, data: { title: "new", locked: false } }] } });
ok(r.status === 200, "second account push");
r = await call("POST", "/v1/sync", { token: acct2.sync_token, body: { records: [{ collection: "memory", id: "m1", updated_at: 400, revision: 1, data: { title: "old" } }] } });
sync = await r.json();
ok(sync.conflicts === 1 && sync.records.some((x: any) => x.id === "m1" && x.data.title === "new"), "stale write conflict returns server copy");
r = await call("POST", "/v1/sync", { token: acct2.sync_token, body: { records: [{ collection: "nope", id: "x", updated_at: 1, revision: 1, data: {} }] } });
ok(r.status === 400, "unknown collection rejected");
// cross-tenant isolation: acct2 cannot see acct1 (deleted) and separate m1
r = await call("POST", "/v1/sync", { token: acct2.sync_token, body: { records: [{ collection: "memory", id: "m1", updated_at: 600, revision: 3, data: { title: "tenant2" } }] } });
ok(r.status === 200, "tenant isolation update");

console.log(`cloudflare worker tests: ${passed} assertions passed`);
