// Account tokens, encrypted record storage (D1 metadata + R2 ciphertext) and sync.

import type { Env } from "./lib.ts";
import {
  ALLOWED_COLLECTIONS, ALLOWED_SCOPES, HttpError, MAX_SYNC_RECORDS_PER_REQUEST,
  audit, bearerToken, checkRateLimit, clientIp, decryptPayload, encryptPayload, envInt,
  newId, nowMs, randomToken, readJsonBody, recordR2Key, sha256hex, sanitizeText,
} from "./lib.ts";

export interface AccountRow { id: string; email: string | null; seq: number; token_prefix: string }
export interface RecordRow {
  account_id: string; collection: string; record_id: string; updated_at: number;
  revision: number; deleted: number; seq: number; r2_key: string | null; size: number;
}
export interface IncomingRecord {
  collection: string; id: string; updated_at: number; revision: number;
  deleted?: boolean; data?: Record<string, unknown> | null;
}
export interface StoredRecordRow {
  id: string; title: string; kind: string; layer: string; content: string; summary: string;
  [key: string]: unknown;
}

const MAX_SYNC_BODY_BYTES_DEFAULT = 2 * 1024 * 1024;
const MAX_RECORD_BYTES_DEFAULT = 512 * 1024;

export async function accountFromToken(env: Env, request: Request): Promise<AccountRow> {
  const token = bearerToken(request);
  if (!token || !token.startsWith("sv_sync_")) throw new HttpError(401, "unauthorized", "valid sync token required", { "WWW-Authenticate": "Bearer" });
  const hash = await sha256hex(token);
  const row = await env.DB.prepare("SELECT id,email,seq,token_prefix FROM accounts WHERE token_hash=? AND deleted_at IS NULL").bind(hash).first<AccountRow>();
  if (!row) throw new HttpError(401, "unauthorized", "invalid or revoked sync token", { "WWW-Authenticate": "Bearer" });
  return row;
}

export async function registerAccount(env: Env, request: Request): Promise<Response> {
  await checkRateLimit(env, `register:${clientIp(request)}`, 10);
  const body = await readJsonBody(request, 4096).catch(() => ({} as Record<string, unknown>));
  let email: string | null = null;
  if (body.email !== undefined && body.email !== null && body.email !== "") {
    const clean = sanitizeText(body.email, 200).toLowerCase();
    if (!/^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(clean)) throw new HttpError(400, "invalid_input", "email is not valid");
    email = clean;
  }
  const id = newId("acct_", 12);
  const token = randomToken("sv_sync_", 32);
  const hash = await sha256hex(token);
  const prefix = token.slice(0, 12);
  const now = nowMs();
  await env.DB.prepare("INSERT INTO accounts(id,email,token_hash,token_prefix,created_at,seq,deleted_at) VALUES(?,?,?,?,?,0,NULL)")
    .bind(id, email, hash, prefix, now).run();
  await audit(env, id, `acct:${id}`, "account.create", "account", id, "method=token");
  return new Response(JSON.stringify({
    account_id: id,
    sync_token: token,
    token_prefix: prefix,
    encryption_model: "server-side application encryption (AES-256-GCM under gateway secret), not end-to-end encryption",
    locked_memories: "excluded by clients before upload; gateway additionally drops any incoming record marked locked",
    token_note: "Store this token securely. It is shown once and only its SHA-256 hash is kept by the gateway.",
  }), {
    status: 201,
    headers: {
      "Content-Type": "application/json; charset=utf-8",
      "Cache-Control": "no-store",
      "Pragma": "no-cache",
    },
  });
}

export async function accountInfo(env: Env, request: Request): Promise<Response> {
  const acct = await accountFromToken(env, request);
  await checkRateLimit(env, `acctinfo:${acct.id}`, 60);
  const count = await env.DB.prepare("SELECT COUNT(*) AS n FROM records WHERE account_id=?").bind(acct.id).first<{ n: number }>();
  const usage = await env.DB.prepare("SELECT COALESCE(SUM(mcp_calls),0) AS n FROM usage WHERE account_id=?").bind(acct.id).first<{ n: number }>();
  return jsonSafe({
    account_id: acct.id,
    email: acct.email,
    record_count: count?.n ?? 0,
    server_seq: acct.seq,
    mcp_calls_total: usage?.n ?? 0,
    quota_records: envInt(env, "MAX_RECORDS_PER_ACCOUNT", 5000),
    encryption_model: "server-side application encryption (not E2EE)",
  });
}

export async function deleteAccount(env: Env, request: Request): Promise<Response> {
  const acct = await accountFromToken(env, request);
  await checkRateLimit(env, `acctdelete:${acct.id}`, 5);
  const rows = await env.DB.prepare("SELECT r2_key FROM records WHERE account_id=? AND r2_key IS NOT NULL").bind(acct.id).all<{ r2_key: string }>();
  let deletedObjects = 0;
  for (const r of rows.results) {
    try { await env.BLOBS.delete(r.r2_key); deletedObjects++; } catch { /* continue wiping metadata */ }
  }
  const records = await env.DB.prepare("SELECT COUNT(*) AS n FROM records WHERE account_id=?").bind(acct.id).first<{ n: number }>();
  await env.DB.prepare("DELETE FROM records WHERE account_id=?").bind(acct.id).run();
  await env.DB.prepare("DELETE FROM access_tokens WHERE account_id=?").bind(acct.id).run();
  await env.DB.prepare("DELETE FROM refresh_tokens WHERE account_id=?").bind(acct.id).run();
  await env.DB.prepare("DELETE FROM auth_codes WHERE account_id=?").bind(acct.id).run();
  await env.DB.prepare("DELETE FROM usage WHERE account_id=?").bind(acct.id).run();
  await env.DB.prepare("DELETE FROM audit_log WHERE account_id=?").bind(acct.id).run();
  await env.DB.prepare("UPDATE accounts SET deleted_at=?, email=NULL WHERE id=?").bind(nowMs(), acct.id).run();
  return jsonSafe({
    deleted: true,
    account_id: acct.id,
    deleted_records: records?.n ?? 0,
    deleted_objects: deletedObjects,
    note: "Local device data and backups are separate and must be wiped on-device.",
  });
}

function jsonSafe(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json; charset=utf-8", "Cache-Control": "no-store" },
  });
}

export function validateIncomingRecord(raw: unknown, maxRecordBytes: number): IncomingRecord {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) throw new HttpError(400, "invalid_input", "each record must be an object");
  const r = raw as Record<string, unknown>;
  const collection = r.collection;
  if (typeof collection !== "string" || !(ALLOWED_COLLECTIONS as readonly string[]).includes(collection)) {
    throw new HttpError(400, "invalid_input", "unsupported record collection");
  }
  const id = r.id;
  if (typeof id !== "string" || id.length < 1 || id.length > 128 || !/^[A-Za-z0-9_.:-]+$/.test(id)) {
    throw new HttpError(400, "invalid_input", "record id is invalid");
  }
  const updatedAt = r.updated_at;
  if (typeof updatedAt !== "number" || !Number.isFinite(updatedAt) || updatedAt <= 0) throw new HttpError(400, "invalid_input", "updated_at must be a positive integer");
  const revision = r.revision;
  if (typeof revision !== "number" || !Number.isInteger(revision) || revision < 1) throw new HttpError(400, "invalid_input", "revision must be a positive integer");
  const deleted = r.deleted === true;
  let data: Record<string, unknown> | null = null;
  if (!deleted) {
    if (!r.data || typeof r.data !== "object" || Array.isArray(r.data)) throw new HttpError(400, "invalid_input", "data object is required for non-deleted records");
    data = r.data as Record<string, unknown>;
    const size = new TextEncoder().encode(JSON.stringify(data)).length;
    if (size > maxRecordBytes) throw new HttpError(413, "record_too_large", `record data exceeds ${maxRecordBytes} bytes`);
  }
  return { collection, id, updated_at: Math.trunc(updatedAt), revision: Math.trunc(revision), deleted, data };
}

export async function storeRecord(
  env: Env,
  accountId: string,
  rec: IncomingRecord,
  existing: RecordRow | null,
): Promise<{ seq: number }> {
  const maxRecords = envInt(env, "MAX_RECORDS_PER_ACCOUNT", 5000);
  if (!existing) {
    const count = await env.DB.prepare("SELECT COUNT(*) AS n FROM records WHERE account_id=?").bind(accountId).first<{ n: number }>();
    if ((count?.n ?? 0) >= maxRecords) throw new HttpError(413, "quota_exceeded", `account record quota (${maxRecords}) reached`);
  }
  const deleted = rec.deleted === true;
  let r2Key: string | null = null;
  let size = 0;
  if (!deleted) {
    const payload = {
      collection: rec.collection, id: rec.id, updated_at: rec.updated_at,
      revision: rec.revision, deleted: false, data: rec.data ?? {},
    };
    const sealed = await encryptPayload(env, payload);
    r2Key = recordR2Key(accountId, rec.collection, rec.id);
    size = sealed.length;
    if (size > envInt(env, "MAX_RECORD_BYTES", MAX_RECORD_BYTES_DEFAULT) * 2) throw new HttpError(413, "record_too_large", "encrypted record exceeds storage limit");
    await env.BLOBS.put(r2Key, sealed);
  } else if (existing?.r2_key) {
    try { await env.BLOBS.delete(existing.r2_key); } catch { /* best effort tombstone cleanup */ }
  }
  await env.DB.prepare("UPDATE accounts SET seq = seq + 1 WHERE id=?").bind(accountId).run();
  const seqRow = await env.DB.prepare("SELECT seq FROM accounts WHERE id=?").bind(accountId).first<{ seq: number }>();
  const seq = seqRow?.seq ?? 0;
  await env.DB.prepare(
    `INSERT INTO records(account_id,collection,record_id,updated_at,revision,deleted,seq,r2_key,size)
     VALUES(?,?,?,?,?,?,?,?,?)
     ON CONFLICT(account_id,collection,record_id) DO UPDATE SET
       updated_at=excluded.updated_at, revision=excluded.revision, deleted=excluded.deleted,
       seq=excluded.seq, r2_key=excluded.r2_key, size=excluded.size`
  ).bind(accountId, rec.collection, rec.id, rec.updated_at, rec.revision, deleted ? 1 : 0, seq, r2Key, size).run();
  return { seq };
}

export async function readRecordData(env: Env, row: RecordRow): Promise<Record<string, unknown> | null> {
  if (row.deleted) return null;
  if (!row.r2_key) return null;
  const obj = await env.BLOBS.get(row.r2_key);
  if (!obj) return null;
  const envelope = await decryptPayload<{ data?: Record<string, unknown> }>(env, await obj.text());
  return envelope.data ?? null;
}

export async function recordToSync(env: Env, row: RecordRow): Promise<Record<string, unknown>> {
  const base: Record<string, unknown> = {
    collection: row.collection, id: row.record_id, updated_at: row.updated_at,
    revision: row.revision, deleted: row.deleted !== 0,
  };
  if (row.deleted) return base;
  const data = await readRecordData(env, row);
  if (data === null) return { ...base, deleted: true };
  base.data = data;
  return base;
}

export async function handleSync(env: Env, request: Request): Promise<Response> {
  const acct = await accountFromToken(env, request);
  await checkRateLimit(env, `sync:${acct.id}`, envInt(env, "RATE_LIMIT_SYNC_PER_MIN", 120));
  const maxBody = envInt(env, "MAX_SYNC_BODY_BYTES", MAX_SYNC_BODY_BYTES_DEFAULT);
  const body = await readJsonBody(request, maxBody);
  const rawRecords = body.records;
  if (rawRecords === undefined) throw new HttpError(400, "invalid_input", "records array is required");
  if (!Array.isArray(rawRecords)) throw new HttpError(400, "invalid_input", "records must be an array");
  if (rawRecords.length > MAX_SYNC_RECORDS_PER_REQUEST) throw new HttpError(413, "payload_too_large", `at most ${MAX_SYNC_RECORDS_PER_REQUEST} records per sync`);
  const sinceCandidate = typeof body.since_seq === "number" ? body.since_seq : typeof body.server_seq === "number" ? body.server_seq : 0;
  const since = Number.isFinite(sinceCandidate) ? Math.max(0, Math.trunc(sinceCandidate)) : 0;
  const maxRecordBytes = envInt(env, "MAX_RECORD_BYTES", MAX_RECORD_BYTES_DEFAULT);

  let accepted = 0;
  let conflicts = 0;
  let skippedLocked = 0;
  const conflictMap = new Map<string, Record<string, unknown>>();

  for (const raw of rawRecords) {
    const rec = validateIncomingRecord(raw, maxRecordBytes);
    if (rec.collection === "memory" && rec.data && rec.data.locked === true) {
      // Locked memories must never be stored or exposed by the gateway.
      skippedLocked++;
      continue;
    }
    const existing = await env.DB.prepare(
      "SELECT account_id,collection,record_id,updated_at,revision,deleted,seq,r2_key,size FROM records WHERE account_id=? AND collection=? AND record_id=?"
    ).bind(acct.id, rec.collection, rec.id).first<RecordRow>();
    if (existing) {
      const newer = rec.updated_at > existing.updated_at || (rec.updated_at === existing.updated_at && rec.revision >= existing.revision);
      if (!newer) {
        conflicts++;
        const serverCopy = await recordToSync(env, existing);
        conflictMap.set(`${existing.collection}:${existing.record_id}`, serverCopy);
        continue;
      }
    }
    if (rec.collection === "memory" && rec.deleted && existing) {
      // Tombstone allowed to remove previously synced copies.
    }
    await storeRecord(env, acct.id, rec, existing);
    accepted++;
  }

  const latest = await env.DB.prepare("SELECT seq FROM accounts WHERE id=?").bind(acct.id).first<{ seq: number }>();
  const serverSeq = latest?.seq ?? 0;
  const delta = await env.DB.prepare(
    "SELECT account_id,collection,record_id,updated_at,revision,deleted,seq,r2_key,size FROM records WHERE account_id=? AND seq > ? ORDER BY seq ASC LIMIT 1000"
  ).bind(acct.id, since).all<RecordRow>();
  const outMap = new Map<string, Record<string, unknown>>();
  for (const row of delta.results) {
    outMap.set(`${row.collection}:${row.record_id}`, await recordToSync(env, row));
  }
  for (const [key, value] of conflictMap) outMap.set(key, value);

  await audit(env, acct.id, `acct:${acct.id}`, "sync.push", "account", acct.id, `accepted=${accepted};conflicts=${conflicts};skipped_locked=${skippedLocked}`);
  return jsonSafe({
    server_seq: serverSeq,
    records: Array.from(outMap.values()),
    accepted,
    conflicts,
    skipped_locked: skippedLocked,
  });
}

export async function readAllRecords(env: Env, accountId: string): Promise<RecordRow[]> {
  const rows = await env.DB.prepare(
    "SELECT account_id,collection,record_id,updated_at,revision,deleted,seq,r2_key,size FROM records WHERE account_id=? AND deleted=0 ORDER BY updated_at DESC"
  ).bind(accountId).all<RecordRow>();
  return rows.results;
}

export function scopeIncludes(scope: Set<string>, needed: string): boolean {
  return scope.has(needed);
}

export function allowedScopesForToken(): readonly string[] { return ALLOWED_SCOPES; }
