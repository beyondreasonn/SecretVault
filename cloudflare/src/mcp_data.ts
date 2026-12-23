// Tool implementations for the remote MCP gateway. All data comes from the
// account's encrypted records, decrypted only inside this Worker request.
// Locked memories are always invisible; sensitive ones need the explicit scope.

import type { Env } from "./lib.ts";
import type { McpAuth } from "./auth.ts";
import type { RecordRow } from "./records.ts";
import { ToolError, nowMs, sanitizeText } from "./lib.ts";
import { readAllRecords, readRecordData, storeRecord } from "./records.ts";

export interface Synced { row: RecordRow; data: Record<string, unknown> }
export interface AccountData {
  memories: Synced[];
  projects: Synced[];
  relationships: Synced[];
}

const DOCUMENT_KINDS = new Set(["document", "pdf", "image", "screenshot", "audio", "voice", "url"]);
const VALID_STATUS = new Set(["needs_review", "confirmed", "archived", "superseded"]);
const VALID_SENSITIVITY = new Set(["normal", "sensitive", "restricted"]);
const VALID_KINDS = new Set(["note", "text", "url", "document", "conversation", "decision", "concept", "person", "topic", "other"]);
const VALID_LAYERS = new Set(["raw", "processed", "long_term", "project_context", "decision"]);

export async function loadAccountData(env: Env, accountId: string): Promise<AccountData> {
  const rows = await readAllRecords(env, accountId);
  const out: AccountData = { memories: [], projects: [], relationships: [] };
  for (const row of rows) {
    let data: Record<string, unknown> | null = null;
    try { data = await readRecordData(env, row); } catch { data = null; }
    if (!data) continue;
    if (row.collection === "memory") out.memories.push({ row, data });
    else if (row.collection === "project") out.projects.push({ row, data });
    else if (row.collection === "relationship") out.relationships.push({ row, data });
  }
  return out;
}

export function isSensitive(data: Record<string, unknown>): boolean {
  const s = typeof data.sensitivity === "string" ? data.sensitivity : "normal";
  return s !== "normal";
}
export function visibilityOf(data: Record<string, unknown>, auth: McpAuth): "ok" | "locked" | "sensitive" {
  if (data.locked === true) return "locked";
  if (isSensitive(data) && !auth.scope.has("memory:read:sensitive")) return "sensitive";
  return "ok";
}
export function visible(s: Synced, auth: McpAuth): boolean {
  return visibilityOf(s.data, auth) === "ok";
}

function str(v: unknown, fallback = ""): string { return typeof v === "string" ? v : fallback; }
function num(v: unknown, fallback = 0): number { return typeof v === "number" && Number.isFinite(v) ? v : fallback; }
function strArr(v: unknown): string[] {
  return Array.isArray(v) ? v.filter((x): x is string => typeof x === "string").map((s) => s.trim()).filter(Boolean) : [];
}

export function summarize(s: Synced, projectName?: string): Record<string, unknown> {
  const d = s.data;
  return {
    id: s.row.record_id,
    kind: str(d.kind, "note"),
    layer: str(d.layer, "raw"),
    title: str(d.title, "Untitled"),
    summary: str(d.summary),
    source_type: str(d.source_type, "mcp"),
    source_ref: str(d.source_ref),
    project_id: d.project_id ?? null,
    project_name: projectName ?? null,
    status: str(d.status, "needs_review"),
    sensitivity: str(d.sensitivity, "normal"),
    locked: false,
    pinned: d.pinned === true,
    importance: num(d.importance, 0.5),
    confidence: num(d.confidence, 0.5),
    created_at: num(d.created_at, s.row.updated_at),
    updated_at: num(d.updated_at, s.row.updated_at),
    revision: num(d.revision, s.row.revision),
    tags: strArr(d.tags),
    attachment_count: Array.isArray(d.attachments) ? d.attachments.length : 0,
  };
}

function projectNameMap(data: AccountData): Map<string, string> {
  const m = new Map<string, string>();
  for (const p of data.projects) m.set(p.row.record_id, str(p.data.name, "Project"));
  return m;
}

function findMemory(data: AccountData, auth: McpAuth, id: string): Synced {
  const mem = data.memories.find((m) => m.row.record_id === id);
  if (!mem) throw new ToolError("not_found", "memory not found");
  const vis = visibilityOf(mem.data, auth);
  if (vis === "locked") throw new ToolError("locked", "memory is locked from AI access");
  if (vis === "sensitive") throw new ToolError("forbidden", "memory is sensitive and requires memory:read:sensitive scope");
  return mem;
}
function findMemoryForMutation(data: AccountData, auth: McpAuth, id: string): Synced {
  const mem = data.memories.find((m) => m.row.record_id === id);
  if (!mem) throw new ToolError("not_found", "memory not found");
  if (mem.data.locked === true) throw new ToolError("locked", "locked memories cannot be read, modified or deleted by AI clients");
  if (isSensitive(mem.data) && !auth.scope.has("memory:read:sensitive")) throw new ToolError("forbidden", "sensitive memory requires memory:read:sensitive scope");
  return mem;
}

export function tokenize(text: string): string[] {
  return Array.from(new Set((text.toLowerCase().match(/[a-z0-9][a-z0-9_'-]{1,}/g) || []).filter((t) => t.length >= 2)));
}

function scoreMemory(d: Record<string, unknown>, terms: string[]): { score: number; lex: number } {
  const title = str(d.title).toLowerCase();
  const summary = str(d.summary).toLowerCase();
  const tags = strArr(d.tags).join(" ").toLowerCase();
  const content = str(d.content).toLowerCase();
  let score = 0;
  for (const term of terms) {
    if (title.includes(term)) score += title.startsWith(term) ? 5 : 3.5;
    if (tags.includes(term)) score += 2.5;
    if (summary.includes(term)) score += 2;
    const idx = content.indexOf(term);
    if (idx >= 0) score += 1.5 + Math.min(1.5, (content.split(term).length - 1) * 0.2);
  }
  if (terms.length > 0) score = score / (1 + terms.length * 0.15);
  return { score, lex: score };
}

function snippetFor(content: string, terms: string[], max = 220): string {
  const clean = content.replace(/\s+/g, " ").trim();
  if (!clean) return "";
  if (!terms.length) return clean.slice(0, max);
  const lower = clean.toLowerCase();
  let best = 0;
  for (const t of terms) {
    const i = lower.indexOf(t);
    if (i >= 0) { best = Math.max(0, i - 60); break; }
  }
  const slice = clean.slice(best, best + max);
  return (best > 0 ? "…" : "") + slice + (best + max < clean.length ? "…" : "");
}

function filterAndScore(
  data: AccountData,
  auth: McpAuth,
  query: string,
  opts: { project?: string; tag?: string; kind?: string; layer?: string; limit?: number; documentsOnly?: boolean },
): { hits: Array<Record<string, unknown>>; total: number } {
  const terms = tokenize(query);
  const projectsByName = new Map<string, string>();
  for (const p of data.projects) projectsByName.set(str(p.data.name).trim().toLowerCase(), p.row.record_id);
  const projFilter = opts.project ? (projectsByName.get(opts.project.trim().toLowerCase()) ?? opts.project.trim()) : null;
  const pnames = projectNameMap(data);
  const scored: Array<{ mem: Synced; score: number; lex: number }> = [];
  for (const m of data.memories) {
    if (!visible(m, auth)) continue;
    const d = m.data;
    if (opts.documentsOnly) {
      const hasAtt = Array.isArray(d.attachments) && d.attachments.length > 0;
      const kind = str(d.kind, "note");
      if (!hasAtt && !DOCUMENT_KINDS.has(kind) && str(d.source_type) !== "import") continue;
    }
    if (projFilter && str(d.project_id) !== projFilter) continue;
    if (opts.tag && !strArr(d.tags).map((t) => t.toLowerCase()).includes(opts.tag.toLowerCase())) continue;
    if (opts.kind && str(d.kind, "note") !== opts.kind) continue;
    if (opts.layer && str(d.layer, "raw") !== opts.layer) continue;
    const s = scoreMemory(d, terms);
    if (terms.length > 0 && s.score <= 0) continue;
    scored.push({ mem: m, score: s.score, lex: s.lex });
  }
  scored.sort((a, b) => b.score - a.score || num(b.mem.data.updated_at) - num(a.mem.data.updated_at));
  const total = scored.length;
  const limit = Math.min(50, Math.max(1, opts.limit ?? 10));
  const hits = scored.slice(0, limit).map(({ mem, score, lex }) => {
    const projectId = typeof mem.data.project_id === "string" ? mem.data.project_id : null;
    return {
      memory: summarize(mem, projectId ? pnames.get(projectId) : undefined),
      snippet: snippetFor(str(mem.data.content), terms),
      score: Math.round(score * 1000) / 1000,
      lexical_score: Math.round(lex * 1000) / 1000,
      vector_score: 0,
      source: {
        memory_id: mem.row.record_id,
        source_type: str(mem.data.source_type, "mcp"),
        source_ref: str(mem.data.source_ref),
        project_id: projectId,
        project_name: projectId ? pnames.get(projectId) ?? null : null,
      },
    };
  });
  return { hits, total };
}

function getStringArg(args: Record<string, unknown>, key: string, required = false, max = 100000): string {
  const v = args[key];
  if (v === undefined || v === null) {
    if (required) throw new ToolError("invalid_input", `${key} is required`);
    return "";
  }
  if (typeof v !== "string") throw new ToolError("invalid_input", `${key} must be a string`);
  if (v.length > max) throw new ToolError("invalid_input", `${key} exceeds ${max} characters`);
  const s = key === "content" ? v : sanitizeText(v, max);
  if (required && s.trim() === "") throw new ToolError("invalid_input", `${key} must not be empty`);
  return s;
}
function getIntArg(args: Record<string, unknown>, key: string, min: number, max: number, fallback: number): number {
  const v = args[key];
  if (v === undefined || v === null) return fallback;
  if (typeof v !== "number" || !Number.isFinite(v)) throw new ToolError("invalid_input", `${key} must be a number`);
  return Math.min(max, Math.max(min, Math.trunc(v)));
}
function getTagsArg(args: Record<string, unknown>): string[] | undefined {
  if (args.tags === undefined) return undefined;
  if (!Array.isArray(args.tags)) throw new ToolError("invalid_input", "tags must be an array of strings");
  return Array.from(new Set(args.tags.map((t) => sanitizeText(t, 40).replace(/^#/, "")).filter(Boolean))).slice(0, 20);
}

async function persist(env: Env, accountId: string, collection: string, id: string, updatedAt: number, revision: number, deleted: boolean, data: Record<string, unknown> | null): Promise<void> {
  const existing = await env.DB.prepare(
    "SELECT account_id,collection,record_id,updated_at,revision,deleted,seq,r2_key,size FROM records WHERE account_id=? AND collection=? AND record_id=?"
  ).bind(accountId, collection, id).first<RecordRow>();
  await storeRecord(env, accountId, { collection, id, updated_at: updatedAt, revision, deleted, data }, existing);
  void env.DB;
}

async function ensureProject(env: Env, accountId: string, data: AccountData, nameOrId: string | undefined | null): Promise<string | null> {
  if (!nameOrId || !nameOrId.trim()) return null;
  const clean = sanitizeText(nameOrId, 80);
  if (!clean) return null;
  const target = clean.toLowerCase();
  const existing = data.projects.find((p) => p.row.record_id === nameOrId.trim() || str(p.data.name).trim().toLowerCase() === target);
  if (existing) return existing.row.record_id;
  const id = "proj_" + Math.random().toString(36).slice(2, 10) + Date.now().toString(36);
  const now = nowMs();
  const project = {
    id, name: clean, description: "", color: "#8B5CF6", created_at: now, updated_at: now,
    archived: false, revision: 1,
  };
  await persist(env, accountId, "project", id, now, 1, false, project);
  data.projects.push({ row: { account_id: accountId, collection: "project", record_id: id, updated_at: now, revision: 1, deleted: 0, seq: 0, r2_key: null, size: 0 }, data: project });
  return id;
}

function extractEntities(content: string, existing: string[] = []): string[] {
  const set = new Set(existing);
  const wiki = /\[\[([^\]\n]{2,80})\]\]/g;
  let m: RegExpExecArray | null;
  while ((m = wiki.exec(content)) !== null && set.size < 24) {
    const e = sanitizeText(m[1], 80);
    if (e) set.add(e);
  }
  const caps = content.match(/(?:^|[.!?]\s+|\n)([A-Z][a-z]+(?:\s+[A-Z][a-z]+){0,3})/g) || [];
  for (const c of caps) {
    const e = sanitizeText(c.replace(/^[.!?\s]+/, ""), 60);
    if (e && e.length > 2 && set.size < 24) set.add(e);
  }
  return Array.from(set).slice(0, 24);
}

function deriveSummary(content: string, max = 220): string {
  const clean = content.replace(/\s+/g, " ").trim();
  if (clean.length <= max) return clean;
  const cut = clean.slice(0, max);
  const lastSpace = cut.lastIndexOf(" ");
  return (lastSpace > 80 ? cut.slice(0, lastSpace) : cut) + "…";
}

function newId(prefix: string): string {
  const bytes = new Uint8Array(9);
  crypto.getRandomValues(bytes);
  let s = "";
  for (const b of bytes) s += b.toString(16).padStart(2, "0");
  return prefix + s;
}

export async function callTool(env: Env, auth: McpAuth, name: string, args: Record<string, unknown>): Promise<Record<string, unknown>> {
  const data = await loadAccountData(env, auth.account_id);
  const actor = `mcp:${auth.client_id}`;
  switch (name) {
    case "search_memory": {
      const query = getStringArg(args, "query", true, 1000);
      const mode = getStringArg(args, "mode", false, 20) || "hybrid";
      if (!["keyword", "semantic", "hybrid"].includes(mode)) throw new ToolError("invalid_input", "mode must be keyword, semantic or hybrid");
      const started = Date.now();
      const { hits, total } = filterAndScore(data, auth, query, {
        project: getStringArg(args, "project") || undefined,
        tag: getStringArg(args, "tag") || undefined,
        kind: getStringArg(args, "kind") || undefined,
        layer: getStringArg(args, "layer") || undefined,
        limit: getIntArg(args, "limit", 1, 50, 10),
      });
      return { query, mode, hits, total_candidates: total, took_ms: Date.now() - started, retrieval_note: "Gateway retrieval is deterministic lexical scoring over decrypted synced records; local device retrieval additionally uses hashed n-gram vectors." };
    }
    case "search_documents": {
      const query = getStringArg(args, "query", true, 1000);
      const started = Date.now();
      const { hits, total } = filterAndScore(data, auth, query, {
        project: getStringArg(args, "project") || undefined,
        limit: getIntArg(args, "limit", 1, 50, 10),
        documentsOnly: true,
      });
      return { query, hits, total_candidates: total, took_ms: Date.now() - started };
    }
    case "save_memory": {
      const content = getStringArg(args, "content", true, 100000).trim();
      if (!content) throw new ToolError("invalid_input", "content is required");
      const titleArg = getStringArg(args, "title", false, 200);
      const title = titleArg || deriveSummary(content, 80) || "Untitled";
      const kind = getStringArg(args, "kind", false, 40) || "note";
      const layer = getStringArg(args, "layer", false, 40) || "raw";
      if (!VALID_KINDS.has(kind)) throw new ToolError("invalid_input", "unsupported kind");
      if (!VALID_LAYERS.has(layer)) throw new ToolError("invalid_input", "unsupported layer");
      const sensitivity = getStringArg(args, "sensitivity", false, 20) || "normal";
      if (!VALID_SENSITIVITY.has(sensitivity)) throw new ToolError("invalid_input", "sensitivity must be normal, sensitive or restricted");
      if (sensitivity !== "normal" && !auth.scope.has("memory:read:sensitive")) {
        throw new ToolError("forbidden", "creating sensitive memories requires memory:read:sensitive scope");
      }
      if (args.locked === true) throw new ToolError("invalid_input", "AI clients cannot create locked memories through MCP");
      const tags = getTagsArg(args) ?? [];
      const projectName = getStringArg(args, "project", false, 80) || undefined;
      const projectId = await ensureProject(env, auth.account_id, data, projectName);
      const id = newId("mem_");
      const now = nowMs();
      const mem = {
        id, kind, layer, title, content, summary: deriveSummary(content), source_type: "mcp",
        source_ref: `mcp:${auth.client_id}`, project_id: projectId, status: "needs_review",
        sensitivity, locked: false, pinned: false, importance: 0.5, confidence: 0.6,
        tags, entities: extractEntities(content), attachments: [], created_at: now, updated_at: now, revision: 1,
      };
      await persist(env, auth.account_id, "memory", id, now, 1, false, mem);
      return {
        id, title, status: "needs_review", layer, kind, revision: 1, project_id: projectId,
        project_name: projectName ?? null, sensitivity,
        note: "AI-created memories default to needs_review until confirmed by the user on-device.",
      };
    }
    case "update_memory": {
      const id = getStringArg(args, "id", true, 128);
      const mem = findMemoryForMutation(data, auth, id);
      const prev = mem.data;
      const now = nowMs();
      const next: Record<string, unknown> = { ...prev };
      if (args.title !== undefined) next.title = getStringArg(args, "title", false, 200) || str(prev.title, "Untitled");
      if (args.content !== undefined) {
        const content = getStringArg(args, "content", false, 100000);
        if (!content.trim()) throw new ToolError("invalid_input", "content must not be empty");
        next.content = content;
        if (args.summary === undefined) next.summary = deriveSummary(content);
        next.entities = extractEntities(content, strArr(prev.entities));
      }
      if (args.summary !== undefined) next.summary = getStringArg(args, "summary", false, 2000);
      if (args.status !== undefined) {
        const status = getStringArg(args, "status", false, 40);
        if (!VALID_STATUS.has(status)) throw new ToolError("invalid_input", "unsupported status");
        next.status = status;
      }
      if (args.tags !== undefined) next.tags = getTagsArg(args) ?? [];
      if (args.project !== undefined) next.project_id = await ensureProject(env, auth.account_id, data, getStringArg(args, "project", false, 80));
      if (args.sensitivity !== undefined) {
        const s = getStringArg(args, "sensitivity", false, 20);
        if (!VALID_SENSITIVITY.has(s)) throw new ToolError("invalid_input", "sensitivity must be normal, sensitive or restricted");
        if (s !== "normal" && !auth.scope.has("memory:read:sensitive")) throw new ToolError("forbidden", "requires memory:read:sensitive scope");
        next.sensitivity = s;
      }
      if (args.locked === true || args.locked === false) throw new ToolError("invalid_input", "AI clients cannot change the locked flag");
      const revision = num(prev.revision, mem.row.revision) + 1;
      next.revision = revision;
      next.updated_at = now;
      next.locked = false;
      await persist(env, auth.account_id, "memory", id, now, revision, false, next);
      const pnames = projectNameMap(data);
      const updated = { row: { ...mem.row, updated_at: now, revision }, data: next };
      return { ...summarize(updated, typeof next.project_id === "string" ? pnames.get(next.project_id) : undefined), content: str(next.content), change_reason: getStringArg(args, "change_reason", false, 200) || "mcp update" };
    }
    case "delete_memory": {
      const id = getStringArg(args, "id", true, 128);
      if (args.confirm !== true) throw new ToolError("invalid_input", "confirm=true is required to delete a memory");
      const mem = findMemoryForMutation(data, auth, id);
      const now = nowMs();
      const revision = num(mem.data.revision, mem.row.revision) + 1;
      await persist(env, auth.account_id, "memory", id, now, revision, true, null);
      return { deleted: true, id, revision, note: "Soft-deleted on the gateway; local devices receive a tombstone on next sync." };
    }
    case "get_memory": {
      const id = getStringArg(args, "id", true, 128);
      return memoryDetail(data, auth, id);
    }
    case "list_projects": {
      const pnames = projectNameMap(data);
      const projects = data.projects.map((p) => {
        const pid = p.row.record_id;
        const mems = data.memories.filter((m) => visible(m, auth) && str(m.data.project_id) === pid);
        return {
          id: pid, name: str(p.data.name, "Project"), description: str(p.data.description),
          color: str(p.data.color, "#8B5CF6"), created_at: num(p.data.created_at, p.row.updated_at),
          updated_at: num(p.data.updated_at, p.row.updated_at), archived: p.data.archived === true,
          revision: num(p.data.revision, p.row.revision), memory_count: mems.length,
          decision_count: mems.filter((m) => ["decision", "historical_decision"].includes(str(m.data.layer))).length,
        };
      });
      void pnames;
      return { projects };
    }
    case "get_project_context": {
      const projectId = getStringArg(args, "project_id", false, 128);
      const projectName = getStringArg(args, "project", false, 100);
      if (!projectId && !projectName) throw new ToolError("invalid_input", "project or project_id is required");
      return projectContext(data, auth, { projectId: projectId || undefined, projectName: projectName || undefined, limit: getIntArg(args, "limit", 1, 50, 12) });
    }
    case "find_relationships": {
      const memoryId = getStringArg(args, "memory_id", false, 128);
      const entity = getStringArg(args, "entity", false, 100);
      if (!memoryId && !entity) throw new ToolError("invalid_input", "memory_id or entity is required");
      return findRelationships(data, auth, memoryId || undefined, entity || undefined);
    }
    case "get_knowledge_graph": {
      const projectId = getStringArg(args, "project_id", false, 128);
      const projectName = getStringArg(args, "project", false, 100);
      return knowledgeGraph(data, auth, {
        projectId: projectId || undefined, projectName: projectName || undefined,
        maxNodes: getIntArg(args, "max_nodes", 10, 300, 120),
      });
    }
    case "get_memory_sources": {
      const id = getStringArg(args, "id", true, 128);
      return memorySources(data, auth, id);
    }
    default:
      throw new ToolError("unknown_tool", `unknown tool: ${name}`);
  }
}

export function memoryDetail(data: AccountData, auth: McpAuth, id: string): Record<string, unknown> {
  const mem = findMemory(data, auth, id);
  const pnames = projectNameMap(data);
  const relations = relationshipsFor(data, auth, id);
  const d = mem.data;
  return {
    ...summarize(mem, typeof d.project_id === "string" ? pnames.get(d.project_id) : undefined),
    content: str(d.content),
    entities: strArr(d.entities),
    attachments: Array.isArray(d.attachments) ? d.attachments : [],
    relationships: relations,
    versions: [],
    duplicate_ids: [],
  };
}

function otherEndpointVisible(data: AccountData, auth: McpAuth, rel: Synced, selfId: string): Synced | null {
  const from = str(rel.data.from_id), to = str(rel.data.to_id);
  const otherId = from === selfId ? to : from;
  if (!otherId || otherId === selfId) return null;
  const other = data.memories.find((m) => m.row.record_id === otherId);
  if (!other || !visible(other, auth)) return null;
  return other;
}
function relationshipsFor(data: AccountData, auth: McpAuth, memoryId: string): Array<Record<string, unknown>> {
  const pnames = projectNameMap(data);
  const out: Array<Record<string, unknown>> = [];
  for (const rel of data.relationships) {
    const from = str(rel.data.from_id), to = str(rel.data.to_id);
    if (from !== memoryId && to !== memoryId) continue;
    const other = otherEndpointVisible(data, auth, rel, memoryId);
    const fromMem = data.memories.find((m) => m.row.record_id === from);
    const toMem = data.memories.find((m) => m.row.record_id === to);
    if (fromMem && !visible(fromMem, auth)) continue;
    if (toMem && !visible(toMem, auth)) continue;
    out.push({
      id: rel.row.record_id, from_id: from, to_id: to, relation: str(rel.data.relation, "related_to"),
      confidence: num(rel.data.confidence, 0.5), confirmed: rel.data.confirmed === true,
      origin: str(rel.data.origin, "inference"), evidence: str(rel.data.evidence),
      created_at: num(rel.data.created_at, rel.row.updated_at),
      from_label: fromMem ? str(fromMem.data.title) : from, to_label: toMem ? str(toMem.data.title) : to,
      to_project_name: other && typeof other.data.project_id === "string" ? pnames.get(other.data.project_id) ?? "" : "",
    });
  }
  return out;
}
function findRelationships(data: AccountData, auth: McpAuth, memoryId?: string, entity?: string): Record<string, unknown> {
  const pnames = projectNameMap(data);
  if (memoryId) {
    const mem = findMemory(data, auth, memoryId);
    const relations = relationshipsFor(data, auth, memoryId);
    const relatedIds = new Set<string>();
    for (const r of relations) relatedIds.add(str(r.from_id) === memoryId ? str(r.to_id) : str(r.from_id));
    const related = Array.from(relatedIds).map((rid) => data.memories.find((m) => m.row.record_id === rid))
      .filter((m): m is Synced => !!m && visible(m, auth))
      .map((m) => summarize(m, typeof m.data.project_id === "string" ? pnames.get(m.data.project_id) : undefined));
    return { memory: summarize(mem, typeof mem.data.project_id === "string" ? pnames.get(mem.data.project_id) : undefined), relationships: relations, related_memories: related };
  }
  const target = (entity || "").trim().toLowerCase();
  const mems = data.memories.filter((m) => visible(m, auth) && (
    strArr(m.data.entities).some((e) => e.toLowerCase() === target || e.toLowerCase().includes(target)) ||
    str(m.data.title).toLowerCase().includes(target)
  ));
  const ids = new Set(mems.map((m) => m.row.record_id));
  const relations: Array<Record<string, unknown>> = [];
  const seen = new Set<string>();
  for (const m of mems) {
    for (const rel of relationshipsFor(data, auth, m.row.record_id)) {
      const id = str(rel.id);
      if (seen.has(id)) continue;
      if (ids.has(str(rel.from_id)) && ids.has(str(rel.to_id))) { seen.add(id); relations.push(rel); }
    }
  }
  return {
    entity: target,
    memories: mems.map((m) => summarize(m, typeof m.data.project_id === "string" ? pnames.get(m.data.project_id) : undefined)),
    relationships: relations,
  };
}

function projectRecord(data: AccountData, projectId?: string, projectName?: string): Synced {
  if (projectId) {
    const p = data.projects.find((x) => x.row.record_id === projectId);
    if (!p) throw new ToolError("not_found", "project not found");
    return p;
  }
  const target = (projectName || "").trim().toLowerCase();
  const p = data.projects.find((x) => str(x.data.name).trim().toLowerCase() === target || x.row.record_id === target);
  if (!p) throw new ToolError("not_found", "project not found");
  return p;
}

export function projectContext(data: AccountData, auth: McpAuth, opts: { projectId?: string; projectName?: string; limit: number }): Record<string, unknown> {
  const proj = projectRecord(data, opts.projectId, opts.projectName);
  const pid = proj.row.record_id;
  const name = str(proj.data.name, "Project");
  const mems = data.memories.filter((m) => visible(m, auth) && str(m.data.project_id) === pid);
  const pnames = projectNameMap(data);
  const mapped = mems.map((m) => summarize(m, pnames.get(pid)));
  const decisions = mapped.filter((m) => ["decision", "historical_decision"].includes(str(m.layer)));
  const longTerm = mapped.filter((m) => ["long_term", "project_context"].includes(str(m.layer)));
  const recent = mapped.slice(0, opts.limit);
  let text = `# Project: ${name}\n`;
  if (str(proj.data.description).trim()) text += `${str(proj.data.description).trim()}\n`;
  text += `\n(project_id: ${pid}; memories: ${mems.length})\n`;
  if (decisions.length) {
    text += "\n## Confirmed and reviewable decisions\n";
    for (const d of decisions.slice(0, 8)) text += `- [${d.id}] ${d.title} — ${String(d.summary).slice(0, 220)} (status: ${d.status}; source: ${d.source_type})\n`;
  }
  if (longTerm.length) {
    text += "\n## Long-term and project context\n";
    for (const m of longTerm.slice(0, 8)) text += `- [${m.id}] ${m.title} — ${String(m.summary).slice(0, 220)} (status: ${m.status})\n`;
  }
  if (recent.length) {
    text += "\n## Recent material\n";
    for (const m of recent) text += `- [${m.id}] ${m.title} (${m.layer}/${m.kind}; status: ${m.status}) — ${String(m.summary).slice(0, 200)}\n`;
  }
  return {
    project: {
      id: pid, name, description: str(proj.data.description), color: str(proj.data.color, "#8B5CF6"),
      created_at: num(proj.data.created_at, proj.row.updated_at), updated_at: num(proj.data.updated_at, proj.row.updated_at),
      archived: proj.data.archived === true, revision: num(proj.data.revision, proj.row.revision),
      memory_count: mems.length, decision_count: decisions.length,
    },
    decisions, long_term: longTerm, memories: recent, tags: [],
    context_text: text.slice(0, 12000),
  };
}

function stableHash(s: string): string {
  let h = 2166136261;
  for (let i = 0; i < s.length; i++) { h ^= s.charCodeAt(i); h = Math.imul(h, 16777619); }
  return (h >>> 0).toString(16);
}

function knowledgeGraph(data: AccountData, auth: McpAuth, opts: { projectId?: string; projectName?: string; maxNodes: number }): Record<string, unknown> {
  let pid: string | null = null;
  if (opts.projectId || opts.projectName) pid = projectRecord(data, opts.projectId, opts.projectName).row.record_id;
  const pnames = projectNameMap(data);
  const mems = data.memories.filter((m) => visible(m, auth) && (!pid || str(m.data.project_id) === pid)).slice(0, opts.maxNodes);
  const ids = new Set(mems.map((m) => m.row.record_id));
  const nodes: Array<Record<string, unknown>> = [];
  const edges: Array<Record<string, unknown>> = [];
  const seenNodes = new Set<string>();
  const seenProjects = new Set<string>();
  for (const m of mems) {
    const d = m.data;
    const layer = str(d.layer, "raw"), kind = str(d.kind, "note");
    const type = ["decision", "historical_decision"].includes(layer) ? "decision"
      : ["document", "pdf"].includes(kind) ? "document"
      : ["person", "concept", "entity", "topic"].includes(kind) ? "concept" : "memory";
    nodes.push({
      id: m.row.record_id, label: str(d.title, "Untitled").slice(0, 60), type,
      layer, kind, project_id: d.project_id ?? null, weight: 0.6 + num(d.importance, 0.5) * 0.8,
      inferred: false, locked: false,
    });
    seenNodes.add(m.row.record_id);
    const p = typeof d.project_id === "string" ? d.project_id : null;
    if (p) {
      if (!seenProjects.has(p)) {
        seenProjects.add(p);
        nodes.push({
          id: p, label: pnames.get(p) ?? "Project", type: "project", layer: null, kind: null,
          project_id: p, weight: 1.4, inferred: false, locked: false,
        });
        seenNodes.add(p);
      }
      edges.push({ id: `belongs:${m.row.record_id}:${p}`, from: m.row.record_id, to: p, relation: "belongs_to", confirmed: true, inferred: false, weight: 1.0 });
    }
    for (const ent of strArr(d.entities).slice(0, 10)) {
      const eid = `entity:${stableHash(ent.toLowerCase())}`;
      if (!seenNodes.has(eid)) {
        nodes.push({ id: eid, label: ent.slice(0, 48), type: "concept", layer: null, kind: null, project_id: null, weight: 0.8, inferred: true, locked: false });
        seenNodes.add(eid);
      }
      edges.push({ id: `mentions:${m.row.record_id}:${eid}`, from: m.row.record_id, to: eid, relation: "mentions", confirmed: false, inferred: true, weight: 0.55 });
    }
  }
  for (const rel of data.relationships) {
    const from = str(rel.data.from_id), to = str(rel.data.to_id);
    if (!ids.has(from) || !ids.has(to)) continue;
    const confirmed = rel.data.confirmed === true;
    const origin = str(rel.data.origin, "inference");
    edges.push({
      id: rel.row.record_id, from, to, relation: str(rel.data.relation, "related_to"),
      confirmed, inferred: !confirmed || origin === "inference" || origin === "extraction",
      weight: num(rel.data.confidence, 0.5),
    });
  }
  const maxEdges = opts.maxNodes * 5;
  const truncated = edges.length > maxEdges || nodes.length > opts.maxNodes * 2;
  if (edges.length > maxEdges) edges.length = maxEdges;
  return { nodes: nodes.slice(0, opts.maxNodes * 2), edges, total_nodes: nodes.length, total_edges: edges.length, truncated };
}

function memorySources(data: AccountData, auth: McpAuth, id: string): Record<string, unknown> {
  const mem = findMemory(data, auth, id);
  const pnames = projectNameMap(data);
  const d = mem.data;
  const sourceRef = str(d.source_ref);
  let sourceMemory: Record<string, unknown> | null = null;
  if (sourceRef.startsWith("secretvault://memories/")) {
    const targetId = sourceRef.slice("secretvault://memories/".length);
    const target = data.memories.find((m) => m.row.record_id === targetId);
    if (target && visible(target, auth)) sourceMemory = summarize(target, typeof target.data.project_id === "string" ? pnames.get(target.data.project_id) : undefined);
  }
  const projectId = typeof d.project_id === "string" ? d.project_id : null;
  return {
    memory_id: id, title: str(d.title), source_type: str(d.source_type),
    source_ref: sourceRef, project_id: projectId, project_name: projectId ? pnames.get(projectId) ?? null : null,
    attachments: Array.isArray(d.attachments) ? d.attachments : [],
    versions: [], relationships: relationshipsFor(data, auth, id), entities: strArr(d.entities),
    source_memory: sourceMemory, locked: false, sensitivity: str(d.sensitivity, "normal"),
  };
}

export function resourcesRead(env: Env, auth: McpAuth, data: AccountData, uri: string): Record<string, unknown> | null {
  if (uri === "secretvault://projects") {
    const projects = data.projects.filter((p) => p.data.locked !== true).map((p) => {
      const pid = p.row.record_id;
      const mems = data.memories.filter((m) => visible(m, auth) && str(m.data.project_id) === pid);
      return { id: pid, name: str(p.data.name), description: str(p.data.description), color: str(p.data.color, "#8B5CF6"), memory_count: mems.length };
    });
    return { uri, mimeType: "application/json", text: JSON.stringify({ projects }) };
  }
  if (uri.startsWith("secretvault://projects/")) {
    const id = decodeURIComponent(uri.slice("secretvault://projects/".length));
    try {
      const ctx = projectContext(data, auth, { projectId: id, limit: 20 });
      return { uri, mimeType: "application/json", text: JSON.stringify(ctx) };
    } catch { return null; }
  }
  if (uri.startsWith("secretvault://memories/")) {
    const id = decodeURIComponent(uri.slice("secretvault://memories/".length));
    try {
      const detail = memoryDetail(data, auth, id);
      return { uri, mimeType: "application/json", text: JSON.stringify(detail) };
    } catch { return null; }
  }
  if (uri.startsWith("secretvault://collections/")) {
    const layer = decodeURIComponent(uri.slice("secretvault://collections/".length));
    const pnames = projectNameMap(data);
    const memories = data.memories.filter((m) => visible(m, auth) && str(m.data.layer, "raw") === layer)
      .slice(0, 100).map((m) => summarize(m, typeof m.data.project_id === "string" ? pnames.get(m.data.project_id) : undefined));
    return { uri, mimeType: "application/json", text: JSON.stringify({ layer, memories }) };
  }
  return null;
}

export { resourcesRead as readResource };
