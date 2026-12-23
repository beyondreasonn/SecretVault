// JSON-RPC / MCP Streamable HTTP handler for the remote gateway.

import type { Env } from "./lib.ts";
import type { McpAuth } from "./auth.ts";
import {
  HttpError, SERVER_NAME, SERVER_VERSION, ToolError, audit,
  readBodyText,
} from "./lib.ts";
import { authenticateMcp } from "./auth.ts";
import {
  callTool, loadAccountData, memoryDetail, projectContext,
  readResource, summarize, visible,
} from "./mcp_data.ts";

const PROTOCOL_VERSIONS = ["2025-06-18", "2025-03-26", "2024-11-05"];
const MAX_MCP_BODY = 256 * 1024;

const TOOL_DEFS = [
  {
    name: "search_memory",
    description: "Search the user's personal knowledge base. Returns source-attributed hits with snippets, scores and memory ids. Locked memories are never returned; sensitive memories require the memory:read:sensitive scope.",
    inputSchema: {
      type: "object",
      properties: {
        query: { type: "string", minLength: 1, maxLength: 1000 },
        mode: { type: "string", enum: ["keyword", "semantic", "hybrid"] },
        project: { type: "string" }, tag: { type: "string" }, kind: { type: "string" }, layer: { type: "string" },
        limit: { type: "integer", minimum: 1, maximum: 50 },
      },
      required: ["query"], additionalProperties: false,
    },
  },
  {
    name: "save_memory",
    description: "Save a new memory. AI-created memories default to status needs_review until confirmed by the user. Locked memories cannot be created through MCP.",
    inputSchema: {
      type: "object",
      properties: {
        title: { type: "string", maxLength: 200 }, content: { type: "string", minLength: 1, maxLength: 100000 },
        kind: { type: "string" }, layer: { type: "string" }, project: { type: "string" },
        tags: { type: "array", items: { type: "string" } },
        sensitivity: { type: "string", enum: ["normal", "sensitive", "restricted"] },
      },
      required: ["content"], additionalProperties: false,
    },
  },
  {
    name: "update_memory",
    description: "Update an existing unlocked memory. Creates a new revision and preserves history metadata. Locked memories cannot be changed by AI clients.",
    inputSchema: {
      type: "object",
      properties: {
        id: { type: "string" }, title: { type: "string" }, content: { type: "string" },
        summary: { type: "string" }, status: { type: "string", enum: ["needs_review", "confirmed", "archived", "superseded"] },
        tags: { type: "array", items: { type: "string" } }, project: { type: "string" },
        sensitivity: { type: "string", enum: ["normal", "sensitive", "restricted"] },
        change_reason: { type: "string" },
      },
      required: ["id"], additionalProperties: false,
    },
  },
  {
    name: "delete_memory",
    description: "Soft-delete an unlocked memory. Requires confirm=true and the memory:delete scope. Locked memories can never be deleted by AI clients.",
    inputSchema: {
      type: "object",
      properties: { id: { type: "string" }, confirm: { type: "boolean" } },
      required: ["id", "confirm"], additionalProperties: false,
    },
  },
  {
    name: "get_memory",
    description: "Fetch a single unlocked memory with content, tags, entities, attachments metadata and relationships.",
    inputSchema: { type: "object", properties: { id: { type: "string" } }, required: ["id"], additionalProperties: false },
  },
  {
    name: "get_project_context",
    description: "Assemble source-attributed context for a project: decisions, long-term knowledge and recent memories.",
    inputSchema: {
      type: "object",
      properties: { project: { type: "string" }, project_id: { type: "string" }, limit: { type: "integer", minimum: 1, maximum: 50 } },
      additionalProperties: false,
    },
  },
  {
    name: "list_projects",
    description: "List projects with memory and decision counts.",
    inputSchema: { type: "object", properties: {}, additionalProperties: false },
  },
  {
    name: "find_relationships",
    description: "Find confirmed and inferred relationships for a memory or an entity.",
    inputSchema: {
      type: "object",
      properties: { memory_id: { type: "string" }, entity: { type: "string" } },
      additionalProperties: false,
    },
  },
  {
    name: "search_documents",
    description: "Search imported documents, PDFs, images, audio and source-attributed files.",
    inputSchema: {
      type: "object",
      properties: {
        query: { type: "string", minLength: 1, maxLength: 1000 }, project: { type: "string" },
        limit: { type: "integer", minimum: 1, maximum: 50 },
      },
      required: ["query"], additionalProperties: false,
    },
  },
  {
    name: "get_knowledge_graph",
    description: "Return a knowledge graph of projects, memories, decisions and entities with explicit and inferred edges.",
    inputSchema: {
      type: "object",
      properties: { project: { type: "string" }, project_id: { type: "string" }, max_nodes: { type: "integer", minimum: 10, maximum: 300 } },
      additionalProperties: false,
    },
  },
  {
    name: "get_memory_sources",
    description: "Return source attribution, attachments metadata, relationships and provenance for a memory.",
    inputSchema: { type: "object", properties: { id: { type: "string" } }, required: ["id"], additionalProperties: false },
  },
];

const TOOL_REQUIRED_SCOPE: Record<string, string> = {
  search_memory: "memory:read",
  search_documents: "memory:read",
  get_memory: "memory:read",
  get_project_context: "memory:read",
  list_projects: "memory:read",
  find_relationships: "memory:read",
  get_knowledge_graph: "memory:read",
  get_memory_sources: "memory:read",
  save_memory: "memory:write",
  update_memory: "memory:write",
  delete_memory: "memory:delete",
};

const PROMPTS = [
  { name: "retrieve_project_context", description: "Load relevant project context with decisions and source attribution before answering or editing.", arguments: [{ name: "project", description: "Project name", required: true }] },
  { name: "understand_existing_decisions", description: "Review stored decisions for a project or vault and explain status, history and conflicts.", arguments: [{ name: "project", description: "Optional project name", required: false }] },
  { name: "research_stored_knowledge", description: "Research a topic across stored knowledge with cited memory ids and source references.", arguments: [{ name: "topic", description: "Topic or question", required: true }] },
  { name: "update_project_documentation", description: "Draft or update project documentation from stored memories, proposing reviewable memory changes.", arguments: [{ name: "project", description: "Project name", required: true }, { name: "goal", description: "Optional documentation goal", required: false }] },
  { name: "summarize_related_memories", description: "Summarize a memory and its confirmed or inferred relationships for review.", arguments: [{ name: "memory_id", description: "Memory id", required: true }] },
];

interface RpcContext { env: Env; auth: McpAuth; origin: string }

function rpcError(id: unknown, code: number, message: string, data?: unknown): Record<string, unknown> {
  return { jsonrpc: "2.0", id: id ?? null, error: { code, message, ...(data === undefined ? {} : { data }) } };
}
function rpcOk(id: unknown, result: unknown): Record<string, unknown> {
  return { jsonrpc: "2.0", id: id ?? null, result };
}

function toolFailure(code: string, message: string): Record<string, unknown> {
  return {
    content: [{ type: "text", text: `${code}: ${message}` }],
    structuredContent: { error: { code, message } },
    isError: true,
  };
}

function validateToolArgs(def: { name: string; inputSchema: Record<string, unknown> }, args: Record<string, unknown>): void {
  const schema = def.inputSchema as { properties?: Record<string, { type?: string }>; required?: string[] };
  const props = schema.properties || {};
  for (const key of Object.keys(args)) {
    if (!(key in props)) throw new ToolError("invalid_input", `unknown argument: ${key}`);
  }
  for (const req of schema.required || []) {
    if (args[req] === undefined || args[req] === null) throw new ToolError("invalid_input", `${req} is required`);
  }
  for (const [key, spec] of Object.entries(props)) {
    const v = args[key];
    if (v === undefined || v === null || !spec.type) continue;
    if (spec.type === "string" && typeof v !== "string") throw new ToolError("invalid_input", `${key} must be a string`);
    if (spec.type === "integer" && (typeof v !== "number" || !Number.isInteger(v))) throw new ToolError("invalid_input", `${key} must be an integer`);
    if (spec.type === "boolean" && typeof v !== "boolean") throw new ToolError("invalid_input", `${key} must be a boolean`);
    if (spec.type === "array" && !Array.isArray(v)) throw new ToolError("invalid_input", `${key} must be an array`);
  }
}

function requireScope(auth: McpAuth, scope: string): void {
  if (!auth.scope.has(scope)) throw new ToolError("forbidden", `missing required scope: ${scope}`);
}

async function handleRpcMessage(rpc: RpcContext, msg: unknown): Promise<Record<string, unknown> | null> {
  if (!msg || typeof msg !== "object" || Array.isArray(msg)) return rpcError(null, -32600, "invalid request");
  const obj = msg as Record<string, unknown>;
  const hasId = Object.prototype.hasOwnProperty.call(obj, "id");
  const id = obj.id;
  if (obj.jsonrpc !== "2.0") return hasId ? rpcError(id, -32600, "jsonrpc must be \"2.0\"") : null;
  if (typeof obj.method !== "string") return hasId ? rpcError(id, -32600, "method is required") : null;
  const method = obj.method;
  const params = (obj.params && typeof obj.params === "object" && !Array.isArray(obj.params)) ? obj.params as Record<string, unknown> : {};
  if (!hasId) return null; // notifications (initialized, cancelled, progress) never receive a reply

  try {
    switch (method) {
      case "initialize": {
        const requested = typeof params.protocolVersion === "string" ? params.protocolVersion : "";
        const protocolVersion = PROTOCOL_VERSIONS.includes(requested) ? requested : "2025-06-18";
        return rpcOk(id, {
          protocolVersion,
          serverInfo: { name: SERVER_NAME, version: SERVER_VERSION },
          capabilities: { tools: { listChanged: false }, resources: { subscribe: false, listChanged: false }, prompts: { listChanged: false } },
          instructions: "SecretVault remote memory gateway. Use search_memory before answering questions about the user's projects. Cite memory ids and source references. Locked memories are never available to AI clients. AI-created saves default to needs_review.",
        });
      }
      case "ping": return rpcOk(id, {});
      case "tools/list": {
        requireScope(rpc.auth, "memory:read");
        return rpcOk(id, { tools: TOOL_DEFS });
      }
      case "tools/call": {
        const name = typeof params.name === "string" ? params.name : "";
        const rawArgs = params.arguments === undefined ? {} : params.arguments;
        if (!rawArgs || typeof rawArgs !== "object" || Array.isArray(rawArgs)) return rpcOk(id, toolFailure("invalid_input", "arguments must be an object"));
        const def = TOOL_DEFS.find((t) => t.name === name);
        if (!def) {
          await auditTool(rpc, name || "unknown", "unknown_tool", "");
          return rpcOk(id, toolFailure("unknown_tool", `unknown tool: ${name}`));
        }
        const args = rawArgs as Record<string, unknown>;
        const resourceId = typeof args.id === "string" ? args.id : typeof args.memory_id === "string" ? args.memory_id : name;
        try {
          validateToolArgs(def, args);
          requireScope(rpc.auth, TOOL_REQUIRED_SCOPE[name]);
          const result = await callTool(rpc.env, rpc.auth, name, args);
          await auditTool(rpc, name, "ok", resourceId);
          return rpcOk(id, {
            content: [{ type: "text", text: JSON.stringify(result) }],
            structuredContent: result,
            isError: false,
          });
        } catch (e) {
          const te = e instanceof ToolError ? e : new ToolError("internal_error", e instanceof Error ? e.message : "tool failed");
          await auditTool(rpc, name, te.code, resourceId);
          return rpcOk(id, toolFailure(te.code, te.message));
        }
      }
      case "resources/list": {
        requireScope(rpc.auth, "memory:read");
        const data = await loadAccountData(rpc.env, rpc.auth.account_id);
        const resources: Array<Record<string, unknown>> = [
          { uri: "secretvault://projects", name: "Projects", description: "All projects with memory counts", mimeType: "application/json" },
        ];
        for (const p of data.projects) {
          if (p.data.locked === true) continue;
          const name = typeof p.data.name === "string" ? p.data.name : "Project";
          resources.push({ uri: `secretvault://projects/${encodeURIComponent(p.row.record_id)}`, name, description: "Project context and decisions", mimeType: "application/json" });
        }
        return rpcOk(id, { resources });
      }
      case "resources/templates/list": {
        requireScope(rpc.auth, "memory:read");
        return rpcOk(id, { resourceTemplates: [
          { uriTemplate: "secretvault://memories/{id}", name: "Memory record", mimeType: "application/json" },
          { uriTemplate: "secretvault://projects/{id}", name: "Project context", mimeType: "application/json" },
          { uriTemplate: "secretvault://collections/{layer}", name: "Memory collection", mimeType: "application/json" },
        ] });
      }
      case "resources/read": {
        requireScope(rpc.auth, "memory:read");
        const uri = typeof params.uri === "string" ? params.uri : "";
        if (!uri) return rpcError(id, -32602, "uri is required");
        const data = await loadAccountData(rpc.env, rpc.auth.account_id);
        const content = readResource(rpc.env, rpc.auth, data, uri);
        if (!content) return rpcError(id, -32002, "resource not found or not accessible");
        return rpcOk(id, { contents: [content] });
      }
      case "prompts/list": {
        requireScope(rpc.auth, "memory:read");
        return rpcOk(id, { prompts: PROMPTS });
      }
      case "prompts/get": {
        requireScope(rpc.auth, "memory:read");
        const name = typeof params.name === "string" ? params.name : "";
        const args = (params.arguments && typeof params.arguments === "object" && !Array.isArray(params.arguments)) ? params.arguments as Record<string, unknown> : {};
        const text = await promptText(rpc, name, args);
        if (text === null) return rpcError(id, -32602, "unknown prompt or missing required argument");
        return rpcOk(id, { description: PROMPTS.find((p) => p.name === name)?.description, messages: [{ role: "user", content: { type: "text", text } }] });
      }
      default:
        return rpcError(id, -32601, `unknown method: ${method}`);
    }
  } catch (e) {
    if (e instanceof ToolError) {
      return rpcError(id, e.code === "forbidden" ? -32001 : -32000, e.message, { code: e.code });
    }
    return rpcError(id, -32603, e instanceof Error ? e.message : "internal error");
  }
}

async function auditTool(rpc: RpcContext, name: string, status: string, resourceId: string): Promise<void> {
  await audit(rpc.env, rpc.auth.account_id, `mcp:${rpc.auth.client_id}`, `mcp.tool.${name}`.slice(0, 80), "memory", resourceId, `status=${status}`);
}

async function promptText(rpc: RpcContext, name: string, args: Record<string, unknown>): Promise<string | null> {
  const data = await loadAccountData(rpc.env, rpc.auth.account_id);
  const strArg = (k: string) => typeof args[k] === "string" ? (args[k] as string).trim() : "";
  if (name === "retrieve_project_context") {
    const project = strArg("project");
    if (!project) return null;
    let ctx: Record<string, unknown>;
    try { ctx = projectContext(data, rpc.auth, { projectName: project, limit: 12 }); } catch { return null; }
    return `Use the following source-attributed project context when answering. Cite memory ids and flag uncertain or needs_review items.\n\n${ctx.context_text}`;
  }
  if (name === "understand_existing_decisions") {
    const project = strArg("project");
    let ctx: Record<string, unknown> | null = null;
    if (project) {
      try { ctx = projectContext(data, rpc.auth, { projectName: project, limit: 20 }); } catch { return null; }
    }
    const pnames = new Map(data.projects.map((p) => [p.row.record_id, String(p.data.name || "Project")]));
    const decisions = ctx ? (ctx.decisions as Array<Record<string, unknown>>) : data.memories
      .filter((m) => visible(m, rpc.auth) && ["decision", "historical_decision"].includes(String(m.data.layer || "")))
      .map((m) => summarize(m, pnames.get(String(m.data.project_id || ""))));
    const lines = decisions.map((d) => `- [${d.id}] ${d.title} (status: ${d.status}; source: ${d.source_type}) — ${String(d.summary).slice(0, 200)}`).join("\n");
    return `Review these stored decisions. Explain status, trade-offs and any possible conflicts, and cite memory ids. Do not invent decisions.\n\n${lines || "(no decisions stored yet)"}`;
  }
  if (name === "research_stored_knowledge") {
    const topic = strArg("topic");
    if (!topic) return null;
    return `Research the topic "${topic}" using only stored memories. Call search_memory and search_documents first, cite memory ids and source references, and clearly separate confirmed knowledge from needs_review or inferred items. Locked memories are unavailable and must not be requested.`;
  }
  if (name === "update_project_documentation") {
    const project = strArg("project");
    if (!project) return null;
    let ctx: Record<string, unknown>;
    try { ctx = projectContext(data, rpc.auth, { projectName: project, limit: 20 }); } catch { return null; }
    const goal = strArg("goal");
    return `Draft or update documentation for project "${project}"${goal ? ` with goal: ${goal}` : ""}. Base it only on the context below. Propose changes as reviewable memories via update_memory/save_memory and cite memory ids.\n\n${ctx.context_text}`;
  }
  if (name === "summarize_related_memories") {
    const id = strArg("memory_id");
    if (!id) return null;
    try {
      const detail = memoryDetail(data, rpc.auth, id);
      const rels = detail.relationships as Array<Record<string, unknown>>;
      const relText = rels.map((r) => `- ${r.from_label} --[${r.relation}, ${r.confirmed ? "confirmed" : "inferred"}, confidence ${r.confidence}]--> ${r.to_label}${r.evidence ? ` (evidence: ${r.evidence})` : ""}`).join("\n");
      return `Summarize the memory below and its relationships. Distinguish confirmed from inferred relationships and flag anything needs_review.\n\nTitle: ${detail.title}\nId: ${detail.id}\nSummary: ${detail.summary}\nContent:\n${String(detail.content).slice(0, 8000)}\n\nRelationships:\n${relText || "(none)"}`;
    } catch {
      return null;
    }
  }
  return null;
}

function rpcResponseBody(payload: unknown, status = 200, extraHeaders: Record<string, string> = {}): Response {
  return new Response(JSON.stringify(payload), {
    status,
    headers: { "Content-Type": "application/json; charset=utf-8", "Cache-Control": "no-store", ...extraHeaders },
  });
}

export async function handleMcp(env: Env, request: Request, origin: string): Promise<Response> {
  const auth = await authenticateMcp(env, request, origin);
  if (request.method !== "POST") {
    // Streamable HTTP: no standalone SSE stream or session management implemented.
    if (request.method === "GET" || request.method === "DELETE") return new Response(null, { status: 405, headers: { Allow: "POST" } });
    return new Response(null, { status: 405, headers: { Allow: "POST" } });
  }
  const contentType = (request.headers.get("Content-Type") || "").toLowerCase();
  if (!contentType.includes("application/json")) {
    return rpcResponseBody(rpcError(null, -32600, "Content-Type must be application/json"), 415);
  }
  let raw: string;
  try { raw = await readBodyText(request, MAX_MCP_BODY); } catch (e) {
    if (e instanceof HttpError) return rpcResponseBody(rpcError(null, -32600, e.message), e.status);
    throw e;
  }
  let parsed: unknown;
  try { parsed = JSON.parse(raw); } catch {
    return rpcResponseBody(rpcError(null, -32700, "parse error"), 400);
  }
  const rpc: RpcContext = { env, auth, origin };
  if (Array.isArray(parsed)) {
    if (parsed.length === 0) return rpcResponseBody(rpcError(null, -32600, "invalid request"), 400);
    const responses: Array<Record<string, unknown>> = [];
    for (const msg of parsed) {
      const res = await handleRpcMessage(rpc, msg);
      if (res) responses.push(res);
    }
    if (responses.length === 0) return new Response(null, { status: 202 });
    return rpcResponseBody(responses);
  }
  const hadId = parsed && typeof parsed === "object" && !Array.isArray(parsed) && Object.prototype.hasOwnProperty.call(parsed, "id");
  const response = await handleRpcMessage(rpc, parsed);
  if (!response) return new Response(null, { status: 202 });
  // Parse errors / malformed requests without id still get an error response.
  const status = response.error && (!hadId && (response.error as { code: number }).code === -32600) ? 400 : 200;
  return rpcResponseBody(response, status);
}
