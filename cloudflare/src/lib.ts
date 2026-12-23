// Shared types, HTTP helpers, crypto-at-rest, rate limiting and audit helpers.
// No Cloudflare-only runtime APIs beyond WebCrypto/fetch are used here so the
// same code runs under `node --experimental-strip-types` in local tests.

export interface D1ResultMeta { changes?: number }
export interface D1PreparedStatement {
  bind(...values: unknown[]): D1PreparedStatement;
  first<T = Record<string, unknown>>(col?: string): Promise<T | null>;
  all<T = Record<string, unknown>>(): Promise<{ results: T[]; success: boolean }>;
  run(): Promise<{ success: boolean; meta?: D1ResultMeta }>;
}
export interface D1Database { prepare(query: string): D1PreparedStatement }
export interface R2ObjectBody { text(): Promise<string>; arrayBuffer(): Promise<ArrayBuffer> }
export interface R2Bucket {
  put(key: string, value: string | ArrayBuffer | Uint8Array): Promise<unknown>;
  get(key: string): Promise<R2ObjectBody | null>;
  delete(key: string): Promise<unknown>;
}
export interface Env {
  DB: D1Database;
  BLOBS: R2Bucket;
  DATA_ENCRYPTION_KEY: string;
  ENVIRONMENT?: string;
  ALLOWED_ORIGIN?: string;
  ACCESS_TOKEN_TTL_SECONDS?: string;
  REFRESH_TOKEN_TTL_SECONDS?: string;
  MAX_RECORDS_PER_ACCOUNT?: string;
  MAX_SYNC_BODY_BYTES?: string;
  MAX_RECORD_BYTES?: string;
  RATE_LIMIT_WINDOW_MS?: string;
  RATE_LIMIT_SYNC_PER_MIN?: string;
  RATE_LIMIT_MCP_PER_MIN?: string;
  RATE_LIMIT_AUTH_PER_MIN?: string;
  DAILY_MCP_QUOTA?: string;
}

export const ALLOWED_SCOPES = ["memory:read", "memory:write", "memory:delete", "memory:read:sensitive", "sync"] as const;
export const ALLOWED_COLLECTIONS = ["memory", "project", "relationship"] as const;
export const MAX_SYNC_RECORDS_PER_REQUEST = 500;
export const SERVER_NAME = "secretvault";
export const SERVER_VERSION = "0.1.0";

export class HttpError extends Error {
  status: number;
  code: string;
  headers: Record<string, string>;
  constructor(status: number, code: string, message: string, headers: Record<string, string> = {}) {
    super(message);
    this.status = status;
    this.code = code;
    this.headers = headers;
  }
}

export class ToolError extends Error {
  code: string;
  constructor(code: string, message: string) {
    super(message);
    this.code = code;
  }
}

export const te = new TextEncoder();
export const td = new TextDecoder();

export function nowMs(): number { return Date.now(); }
export function envInt(env: Env, key: keyof Env, fallback: number): number {
  const raw = env[key];
  const n = typeof raw === "string" ? Number.parseInt(raw, 10) : NaN;
  return Number.isFinite(n) && n > 0 ? n : fallback;
}

export function b64encode(bytes: Uint8Array): string {
  let s = "";
  for (let i = 0; i < bytes.length; i++) s += String.fromCharCode(bytes[i]);
  return btoa(s);
}
export function b64decode(str: string): Uint8Array {
  const bin = atob(str);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}
export function b64url(bytes: Uint8Array): string {
  return b64encode(bytes).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/g, "");
}
export function randomBytes(n: number): Uint8Array {
  const b = new Uint8Array(n);
  crypto.getRandomValues(b);
  return b;
}
export function randomToken(prefix: string, bytes = 32): string {
  return prefix + b64url(randomBytes(bytes));
}
export function newId(prefix: string, bytes = 12): string {
  return prefix + b64url(randomBytes(bytes));
}

export async function sha256Bytes(input: string | Uint8Array): Promise<Uint8Array> {
  const data = typeof input === "string" ? te.encode(input) : input;
  const digest = await crypto.subtle.digest("SHA-256", data);
  return new Uint8Array(digest);
}
export async function sha256hex(input: string): Promise<string> {
  const bytes = await sha256Bytes(input);
  return Array.from(bytes).map((b) => b.toString(16).padStart(2, "0")).join("");
}

export function sanitizeText(input: unknown, max: number): string {
  if (typeof input !== "string") return "";
  return input.replace(/[\u0000-\u0008\u000B\u000C\u000E-\u001F\u007F]/g, " ").replace(/\s+/g, " ").trim().slice(0, max);
}
export function escapeHtml(input: string): string {
  return input.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;").replace(/'/g, "&#39;");
}

export function securityHeaders(env: Env, request: Request): Record<string, string> {
  const h: Record<string, string> = {
    "X-Content-Type-Options": "nosniff",
    "Referrer-Policy": "no-referrer",
    "X-Frame-Options": "DENY",
    "Permissions-Policy": "camera=(), microphone=(), geolocation=()",
  };
  const origin = request.headers.get("Origin");
  if (env.ALLOWED_ORIGIN && origin && origin === env.ALLOWED_ORIGIN) {
    h["Access-Control-Allow-Origin"] = origin;
    h["Access-Control-Allow-Headers"] = "authorization, content-type, mcp-protocol-version";
    h["Access-Control-Allow-Methods"] = "GET, POST, DELETE, OPTIONS";
    h["Vary"] = "Origin";
  }
  return h;
}

export function json(body: unknown, status = 200, headers: Record<string, string> = {}): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: {
      "Content-Type": "application/json; charset=utf-8",
      "Cache-Control": "no-store",
      ...headers,
    },
  });
}
export function html(body: string, status = 200, headers: Record<string, string> = {}): Response {
  return new Response(body, {
    status,
    headers: {
      "Content-Type": "text/html; charset=utf-8",
      "Cache-Control": "no-store",
      "Content-Security-Policy": "default-src 'none'; style-src 'unsafe-inline'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'",
      ...headers,
    },
  });
}
export function redirect(location: string, status = 302): Response {
  return new Response(null, { status, headers: { Location: location, "Cache-Control": "no-store" } });
}

export function bearerToken(request: Request): string | null {
  const header = request.headers.get("Authorization");
  if (!header) return null;
  const m = /^Bearer\s+([A-Za-z0-9._~+\/=-]+)$/i.exec(header.trim());
  return m ? m[1] : null;
}

export function clientIp(request: Request): string {
  return request.headers.get("CF-Connecting-IP") || "local";
}

export async function readBodyText(request: Request, maxBytes: number): Promise<string> {
  const declared = request.headers.get("Content-Length");
  if (declared && Number(declared) > maxBytes) throw new HttpError(413, "payload_too_large", `request body exceeds ${maxBytes} bytes`);
  const buf = await request.arrayBuffer();
  if (buf.byteLength > maxBytes) throw new HttpError(413, "payload_too_large", `request body exceeds ${maxBytes} bytes`);
  return td.decode(buf);
}
export async function readJsonBody(request: Request, maxBytes: number): Promise<Record<string, unknown>> {
  const text = await readBodyText(request, maxBytes);
  let parsed: unknown;
  try { parsed = JSON.parse(text); } catch { throw new HttpError(400, "invalid_json", "request body must be valid JSON"); }
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) throw new HttpError(400, "invalid_json", "request body must be a JSON object");
  return parsed as Record<string, unknown>;
}
export async function readFormOrJson(request: Request, maxBytes: number): Promise<Record<string, string>> {
  const type = (request.headers.get("Content-Type") || "").toLowerCase();
  const text = await readBodyText(request, maxBytes);
  if (type.includes("application/json")) {
    const parsed = JSON.parse(text || "{}") as Record<string, unknown>;
    const out: Record<string, string> = {};
    for (const [k, v] of Object.entries(parsed)) if (typeof v === "string") out[k] = v;
    return out;
  }
  const params = new URLSearchParams(text);
  const out: Record<string, string> = {};
  for (const [k, v] of params.entries()) out[k] = v;
  return out;
}

// ---------- encryption at rest (AES-256-GCM, gateway-held key) ----------

const keyCache = new Map<string, Promise<CryptoKey>>();
function importDataKey(env: Env): Promise<CryptoKey> {
  const raw = env.DATA_ENCRYPTION_KEY;
  if (!raw) return Promise.reject(new HttpError(500, "misconfigured", "DATA_ENCRYPTION_KEY secret is not configured"));
  const cached = keyCache.get(raw);
  if (cached) return cached;
  const promise = (async () => {
    let bytes: Uint8Array;
    try { bytes = b64decode(raw); } catch { throw new HttpError(500, "misconfigured", "DATA_ENCRYPTION_KEY must be base64-encoded 32 bytes"); }
    if (bytes.length !== 32) throw new HttpError(500, "misconfigured", "DATA_ENCRYPTION_KEY must decode to 32 bytes");
    return crypto.subtle.importKey("raw", bytes, { name: "AES-GCM" }, false, ["encrypt", "decrypt"]);
  })();
  keyCache.set(raw, promise);
  return promise;
}

export async function encryptPayload(env: Env, payload: unknown): Promise<string> {
  const key = await importDataKey(env);
  const iv = randomBytes(12);
  const ct = await crypto.subtle.encrypt({ name: "AES-GCM", iv }, key, te.encode(JSON.stringify(payload)));
  const combined = new Uint8Array(iv.length + ct.byteLength);
  combined.set(iv, 0);
  combined.set(new Uint8Array(ct), iv.length);
  return b64encode(combined);
}
export async function decryptPayload<T = unknown>(env: Env, sealed: string): Promise<T> {
  const key = await importDataKey(env);
  const bytes = b64decode(sealed);
  if (bytes.length < 12 + 16) throw new HttpError(500, "decrypt_failed", "stored ciphertext is malformed");
  const iv = bytes.slice(0, 12);
  const ct = bytes.slice(12);
  try {
    const plain = await crypto.subtle.decrypt({ name: "AES-GCM", iv }, key, ct);
    return JSON.parse(td.decode(plain)) as T;
  } catch {
    throw new HttpError(500, "decrypt_failed", "stored ciphertext could not be decrypted");
  }
}

// ---------- rate limit & audit ----------

export async function checkRateLimit(env: Env, bucket: string, limit: number, windowMs?: number): Promise<void> {
  const win = windowMs ?? envInt(env, "RATE_LIMIT_WINDOW_MS", 60_000);
  const now = nowMs();
  const windowStart = now - (now % win);
  const row = await env.DB.prepare("SELECT window_start,count FROM rate_limits WHERE bucket=?").bind(bucket).first<{ window_start: number; count: number }>();
  if (row && row.window_start === windowStart) {
    if (row.count >= limit) throw new HttpError(429, "rate_limited", "rate limit exceeded; retry shortly", { "Retry-After": String(Math.ceil(win / 1000)) });
    await env.DB.prepare("UPDATE rate_limits SET count=count+1 WHERE bucket=?").bind(bucket).run();
  } else {
    await env.DB.prepare(
      "INSERT INTO rate_limits(bucket,window_start,count) VALUES(?,?,1) ON CONFLICT(bucket) DO UPDATE SET window_start=excluded.window_start,count=1"
    ).bind(bucket, windowStart).run();
  }
}

export async function audit(env: Env, accountId: string | null, actor: string, action: string, resourceType: string, resourceId: string, detail = ""): Promise<void> {
  try {
    await env.DB.prepare(
      "INSERT INTO audit_log(account_id,actor,action,resource_type,resource_id,detail,created_at) VALUES(?,?,?,?,?,?,?)"
    ).bind(accountId, actor.slice(0, 120), action.slice(0, 80), resourceType.slice(0, 40), resourceId.slice(0, 160), detail.slice(0, 240), nowMs()).run();
  } catch {
    // Audit failure should not break the request path, but tests cover normal writes.
  }
}

export function parseScopeList(input: unknown): string[] {
  const raw = Array.isArray(input) ? input.filter((x): x is string => typeof x === "string").join(" ") : typeof input === "string" ? input : "";
  const parts = Array.from(new Set(raw.split(/\s+/).map((s) => s.trim()).filter(Boolean)));
  for (const p of parts) if (!(ALLOWED_SCOPES as readonly string[]).includes(p)) throw new HttpError(400, "invalid_scope", `unknown scope: ${p}`);
  return parts;
}

export function recordR2Key(accountId: string, collection: string, recordId: string): string {
  return `a/${accountId}/${collection}/${encodeURIComponent(recordId)}.enc`;
}
