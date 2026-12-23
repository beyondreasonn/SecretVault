// OAuth 2.1 (authorization code + PKCE S256, dynamic client registration,
// short-lived access tokens, rotating refresh tokens with reuse detection)
// and bearer authentication for the remote MCP endpoint.

import type { Env } from "./lib.ts";
import {
  ALLOWED_SCOPES, HttpError, audit, b64url, bearerToken, checkRateLimit,
  clientIp, envInt, escapeHtml, html, json, newId, nowMs, parseScopeList, randomToken,
  readFormOrJson, readJsonBody, redirect, sha256Bytes, sha256hex,
} from "./lib.ts";

export interface McpAuth {
  account_id: string;
  client_id: string;
  client_name: string;
  scope: Set<string>;
  token_hash: string;
  family_id: string;
}

interface OAuthClientRow { client_id: string; client_name: string; redirect_uris: string; created_at: number }
interface AuthCodeRow {
  code_hash: string; client_id: string; account_id: string; redirect_uri: string;
  scope: string; code_challenge: string; expires_at: number; used_at: number | null;
}
interface RefreshRow {
  token_hash: string; account_id: string; client_id: string; scope: string;
  family_id: string; expires_at: number; revoked_at: number | null; replaced_by: string | null;
}

const CODE_TTL_MS = 10 * 60 * 1000;
const MAX_OAUTH_BODY = 16 * 1024;

function baseOf(url: URL): string { return url.origin; }

export function oauthProtectedResourceMetadata(url: URL): Response {
  const base = baseOf(url);
  return json({
    resource: base,
    authorization_servers: [base],
    scopes_supported: Array.from(ALLOWED_SCOPES),
    bearer_methods_supported: ["header"],
    resource_name: "SecretVault MCP gateway",
    resource_documentation: `${base}/health`,
  });
}

export function oauthServerMetadata(url: URL): Response {
  const base = baseOf(url);
  return json({
    issuer: base,
    authorization_endpoint: `${base}/oauth/authorize`,
    token_endpoint: `${base}/oauth/token`,
    registration_endpoint: `${base}/oauth/register`,
    revocation_endpoint: `${base}/oauth/revoke`,
    response_types_supported: ["code"],
    grant_types_supported: ["authorization_code", "refresh_token"],
    code_challenge_methods_supported: ["S256"],
    token_endpoint_auth_methods_supported: ["none"],
    revocation_endpoint_auth_methods_supported: ["none"],
    scopes_supported: Array.from(ALLOWED_SCOPES),
    service_documentation: `${base}/health`,
  });
}

function validRedirectUri(raw: string): boolean {
  let u: URL;
  try { u = new URL(raw); } catch { return false; }
  if (u.hash) return false;
  if (u.protocol === "https:") return true;
  if (u.protocol === "http:" && (u.hostname === "127.0.0.1" || u.hostname === "localhost" || u.hostname === "[::1]")) return true;
  return false;
}

export async function registerClient(env: Env, request: Request): Promise<Response> {
  await checkRateLimit(env, `dcr:${clientIp(request)}`, envIntAuth(env, 30));
  const body = await readJsonBody(request, MAX_OAUTH_BODY);
  const name = typeof body.client_name === "string" ? body.client_name.trim().slice(0, 80) : "MCP client";
  const urisRaw = body.redirect_uris;
  if (!Array.isArray(urisRaw) || urisRaw.length < 1 || urisRaw.length > 5) throw new HttpError(400, "invalid_redirect_uri", "redirect_uris must contain 1-5 URIs");
  const uris: string[] = [];
  for (const raw of urisRaw) {
    if (typeof raw !== "string" || raw.length > 500 || !validRedirectUri(raw)) {
      throw new HttpError(400, "invalid_redirect_uri", "redirect_uris must be https or loopback http URIs without fragments");
    }
    if (!uris.includes(raw)) uris.push(raw);
  }
  const requested = body.scope !== undefined ? parseScopeList(body.scope) : [];
  for (const s of requested) if (s === "sync") throw new HttpError(400, "invalid_scope", "sync scope is not available to OAuth clients");
  const clientId = newId("sv_client_", 12);
  await env.DB.prepare("INSERT INTO oauth_clients(client_id,client_name,redirect_uris,created_at) VALUES(?,?,?,?)")
    .bind(clientId, name || "MCP client", JSON.stringify(uris), nowMs()).run();
  return json({
    client_id: clientId,
    client_name: name || "MCP client",
    redirect_uris: uris,
    grant_types: ["authorization_code", "refresh_token"],
    response_types: ["code"],
    token_endpoint_auth_method: "none",
    scope: (requested.length ? requested : ["memory:read"]).join(" "),
  }, 201);
}

function envIntAuth(env: Env, fallback: number): number {
  const raw = env.RATE_LIMIT_AUTH_PER_MIN;
  const n = raw ? Number.parseInt(raw, 10) : NaN;
  return Number.isFinite(n) && n > 0 ? n : fallback;
}

interface AuthorizeParams {
  response_type: string; client_id: string; redirect_uri: string; code_challenge: string;
  code_challenge_method: string; state: string; scope: string;
}

async function parseAuthorizeParams(env: Env, get: (k: string) => string | null): Promise<{ params: AuthorizeParams; client: OAuthClientRow; scopes: string[] }> {
  const responseType = get("response_type") || "";
  if (responseType !== "code") throw new HttpError(400, "invalid_request", "response_type must be code");
  const clientId = get("client_id") || "";
  if (!clientId) throw new HttpError(400, "invalid_request", "client_id is required");
  const client = await env.DB.prepare("SELECT client_id,client_name,redirect_uris,created_at FROM oauth_clients WHERE client_id=?").bind(clientId).first<OAuthClientRow>();
  if (!client) throw new HttpError(400, "invalid_client", "unknown client_id");
  const redirectUri = get("redirect_uri") || "";
  let registered: string[] = [];
  try { registered = JSON.parse(client.redirect_uris) as string[]; } catch { registered = []; }
  if (!redirectUri || !registered.includes(redirectUri)) throw new HttpError(400, "invalid_redirect_uri", "redirect_uri is not registered for this client");
  const challenge = get("code_challenge") || "";
  if (!/^[A-Za-z0-9_-]{43,128}$/.test(challenge)) throw new HttpError(400, "invalid_request", "code_challenge must be a 43-128 character base64url string");
  const method = get("code_challenge_method") || "";
  if (method !== "S256") throw new HttpError(400, "invalid_request", "code_challenge_method must be S256");
  const scopeRaw = get("scope") || "memory:read";
  let scopes: string[];
  try { scopes = parseScopeList(scopeRaw); } catch { throw new HttpError(400, "invalid_scope", "one or more scopes are unknown"); }
  if (scopes.length === 0) scopes = ["memory:read"];
  if (scopes.includes("sync")) throw new HttpError(400, "invalid_scope", "sync scope is not available through OAuth");
  return {
    params: {
      response_type: responseType, client_id: clientId, redirect_uri: redirectUri,
      code_challenge: challenge, code_challenge_method: method, state: get("state") || "", scope: scopes.join(" "),
    },
    client,
    scopes,
  };
}

function hiddenFields(p: AuthorizeParams): string {
  const fields: Array<[string, string]> = [
    ["response_type", p.response_type], ["client_id", p.client_id], ["redirect_uri", p.redirect_uri],
    ["code_challenge", p.code_challenge], ["code_challenge_method", p.code_challenge_method],
    ["state", p.state], ["scope", p.scope],
  ];
  return fields.map(([k, v]) => `<input type="hidden" name="${k}" value="${escapeHtml(v)}">`).join("\n");
}

function consentPage(client: OAuthClientRow, p: AuthorizeParams, error?: string): string {
  const scopeText = p.scope.split(" ").map((s) => `<code>${escapeHtml(s)}</code>`).join(" ");
  return `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<meta name="referrer" content="no-referrer"><title>Authorize SecretVault access</title>
<style>
:root{color-scheme:dark}body{margin:0;background:#07060b;color:#f3f0ff;font-family:system-ui,-apple-system,Segoe UI,Roboto,sans-serif}
main{max-width:440px;margin:0 auto;padding:48px 20px}.card{background:#15121f;border:1px solid #2a2440;border-radius:20px;padding:22px}
h1{font-size:22px;margin:0 0 8px}p{line-height:1.5;color:#c4bcdd;font-size:14px}code{background:#241a3d;color:#c4b5fd;padding:2px 6px;border-radius:6px;font-size:12px}
label{display:block;font-size:13px;color:#c4bcdd;margin:18px 0 6px}input[type=password]{width:100%;box-sizing:border-box;background:#0b0912;color:#f3f0ff;border:1px solid #3b315c;border-radius:12px;padding:12px;font-size:14px}
button{margin-top:16px;width:100%;background:#7c3aed;color:white;border:0;border-radius:12px;padding:13px;font-size:15px;font-weight:600}
.err{background:rgba(251,113,133,.14);border:1px solid rgba(251,113,133,.45);color:#fda4af;border-radius:12px;padding:10px;font-size:13px;margin-bottom:12px}
.meta{font-size:12px;color:#8e84aa;margin-top:14px}
</style></head><body><main><div class="card">
<h1>Authorize ${escapeHtml(client.client_name)}</h1>
<p><strong>${escapeHtml(client.client_name)}</strong> is requesting MCP access to your encrypted SecretVault gateway for scopes: ${scopeText}.</p>
<p>Paste your <strong>sync/account token</strong> (starts with <code>sv_sync_</code>). It is sent only to this gateway over HTTPS and is never stored in the browser.</p>
${error ? `<div class="err">${escapeHtml(error)}</div>` : ""}
<form method="post" action="/oauth/authorize">
${hiddenFields(p)}
<label for="account_token">Account token</label>
<input id="account_token" name="account_token" type="password" autocomplete="off" required minlength="20" spellcheck="false">
<button type="submit">Authorize access</button>
</form>
<p class="meta">Locked memories are never accessible through the gateway. Sensitive memories require the <code>memory:read:sensitive</code> scope. The gateway uses server-side application encryption, not end-to-end encryption.</p>
</div></main></body></html>`;
}

export async function authorizeGet(env: Env, request: Request, url: URL): Promise<Response> {
  await checkRateLimit(env, `authorize:${clientIp(request)}`, envIntAuth(env, 30));
  try {
    const { params, client } = await parseAuthorizeParams(env, (k) => url.searchParams.get(k));
    return html(consentPage(client, params));
  } catch (e) {
    if (e instanceof HttpError) return html(errorPage(e.message), e.status);
    throw e;
  }
}

function errorPage(message: string): string {
  return `<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="referrer" content="no-referrer"><title>Authorization error</title></head><body style="background:#07060b;color:#f3f0ff;font-family:system-ui,sans-serif;padding:40px"><h1>Authorization error</h1><p>${escapeHtml(message)}</p></body></html>`;
}

export async function authorizePost(env: Env, request: Request): Promise<Response> {
  await checkRateLimit(env, `authorize:${clientIp(request)}`, envIntAuth(env, 30));
  const form = await readFormOrJson(request, MAX_OAUTH_BODY);
  let parsed: { params: AuthorizeParams; client: OAuthClientRow };
  try {
    parsed = await parseAuthorizeParams(env, (k) => form[k] ?? null);
  } catch (e) {
    if (e instanceof HttpError) return html(errorPage(e.message), e.status);
    throw e;
  }
  const token = form.account_token || "";
  if (!token || !token.startsWith("sv_sync_")) return html(consentPage(parsed.client, parsed.params, "That does not look like a SecretVault account token."), 401);
  const hash = await sha256hex(token);
  const account = await env.DB.prepare("SELECT id FROM accounts WHERE token_hash=? AND deleted_at IS NULL").bind(hash).first<{ id: string }>();
  if (!account) return html(consentPage(parsed.client, parsed.params, "Account token was not recognized."), 401);
  const code = randomToken("sv_code_", 32);
  const codeHash = await sha256hex(code);
  const now = nowMs();
  await env.DB.prepare(
    "INSERT INTO auth_codes(code_hash,client_id,account_id,redirect_uri,scope,code_challenge,expires_at,used_at) VALUES(?,?,?,?,?,?,?,NULL)"
  ).bind(codeHash, parsed.client.client_id, account.id, parsed.params.redirect_uri, parsed.params.scope, parsed.params.code_challenge, now + CODE_TTL_MS).run();
  await audit(env, account.id, `oauth:${parsed.client.client_id}`, "oauth.authorize", "oauth_client", parsed.client.client_id, "scope_granted");
  const target = new URL(parsed.params.redirect_uri);
  target.searchParams.set("code", code);
  if (parsed.params.state) target.searchParams.set("state", parsed.params.state);
  return redirect(target.toString());
}

async function issueTokens(env: Env, accountId: string, clientId: string, scope: string, familyId: string): Promise<Record<string, unknown>> {
  const accessTtl = envIntAccess(env, "ACCESS_TOKEN_TTL_SECONDS", 900);
  const refreshTtl = envIntAccess(env, "REFRESH_TOKEN_TTL_SECONDS", 30 * 24 * 3600);
  const now = nowMs();
  const access = randomToken("sv_at_", 32);
  const refresh = randomToken("sv_rt_", 32);
  const accessHash = await sha256hex(access);
  const refreshHash = await sha256hex(refresh);
  await env.DB.prepare(
    "INSERT INTO access_tokens(token_hash,account_id,client_id,scope,family_id,expires_at,revoked_at,created_at) VALUES(?,?,?,?,?,?,NULL,?)"
  ).bind(accessHash, accountId, clientId, scope, familyId, now + accessTtl * 1000, now).run();
  await env.DB.prepare(
    "INSERT INTO refresh_tokens(token_hash,account_id,client_id,scope,family_id,expires_at,revoked_at,replaced_by,created_at) VALUES(?,?,?,?,?,?,NULL,NULL,?)"
  ).bind(refreshHash, accountId, clientId, scope, familyId, now + refreshTtl * 1000, now).run();
  return {
    access_token: access, token_type: "Bearer", expires_in: accessTtl,
    refresh_token: refresh, refresh_expires_in: refreshTtl, scope,
  };
}

function envIntAccess(env: Env, key: "ACCESS_TOKEN_TTL_SECONDS" | "REFRESH_TOKEN_TTL_SECONDS", fallback: number): number {
  const raw = env[key];
  const n = raw ? Number.parseInt(raw, 10) : NaN;
  return Number.isFinite(n) && n > 0 ? n : fallback;
}

export async function tokenEndpoint(env: Env, request: Request): Promise<Response> {
  await checkRateLimit(env, `token:${clientIp(request)}`, envIntAuth(env, 30));
  let form: Record<string, string>;
  try { form = await readFormOrJson(request, MAX_OAUTH_BODY); } catch { return oauthError("invalid_request", "malformed token request", 400); }
  const grantType = form.grant_type || "";
  const now = nowMs();
  if (grantType === "authorization_code") {
    const code = form.code || "";
    const verifier = form.code_verifier || "";
    const clientId = form.client_id || "";
    const redirectUri = form.redirect_uri || "";
    if (!code || !verifier || !clientId || !redirectUri) return oauthError("invalid_request", "code, code_verifier, client_id and redirect_uri are required", 400);
    if (!/^[A-Za-z0-9._~-]{43,128}$/.test(verifier)) return oauthError("invalid_grant", "invalid code_verifier", 400);
    const codeHash = await sha256hex(code);
    const row = await env.DB.prepare(
      "SELECT code_hash,client_id,account_id,redirect_uri,scope,code_challenge,expires_at,used_at FROM auth_codes WHERE code_hash=?"
    ).bind(codeHash).first<AuthCodeRow>();
    if (!row || row.used_at !== null || row.expires_at <= now || row.client_id !== clientId || row.redirect_uri !== redirectUri) {
      return oauthError("invalid_grant", "authorization code is invalid, expired or already used", 400);
    }
    const verifierChallenge = b64url(await sha256Bytes(verifier));
    if (verifierChallenge !== row.code_challenge) return oauthError("invalid_grant", "PKCE verification failed", 400);
    const acct = await env.DB.prepare("SELECT id FROM accounts WHERE id=? AND deleted_at IS NULL").bind(row.account_id).first<{ id: string }>();
    if (!acct) return oauthError("invalid_grant", "account is unavailable", 400);
    await env.DB.prepare("UPDATE auth_codes SET used_at=? WHERE code_hash=? AND used_at IS NULL").bind(now, codeHash).run();
    const familyId = newId("fam_", 12);
    const tokens = await issueTokens(env, row.account_id, row.client_id, row.scope, familyId);
    await audit(env, row.account_id, `oauth:${row.client_id}`, "oauth.token", "oauth_client", row.client_id, "grant=authorization_code");
    return json({ ...tokens, scope: row.scope }, 200, { "Cache-Control": "no-store", "Pragma": "no-cache" });
  }
  if (grantType === "refresh_token") {
    const refresh = form.refresh_token || "";
    const clientId = form.client_id || "";
    if (!refresh || !clientId) return oauthError("invalid_request", "refresh_token and client_id are required", 400);
    const hash = await sha256hex(refresh);
    const row = await env.DB.prepare(
      "SELECT token_hash,account_id,client_id,scope,family_id,expires_at,revoked_at,replaced_by FROM refresh_tokens WHERE token_hash=?"
    ).bind(hash).first<RefreshRow>();
    if (!row) return oauthError("invalid_grant", "refresh token is invalid", 400);
    if (row.revoked_at !== null) {
      // Reuse of a rotated refresh token: revoke the whole token family.
      await env.DB.prepare("UPDATE refresh_tokens SET revoked_at=? WHERE family_id=? AND revoked_at IS NULL").bind(now, row.family_id).run();
      await env.DB.prepare("UPDATE access_tokens SET revoked_at=? WHERE family_id=? AND revoked_at IS NULL").bind(now, row.family_id).run();
      await audit(env, row.account_id, `oauth:${row.client_id}`, "oauth.refresh_reuse", "oauth_client", row.client_id, "family_revoked");
      return oauthError("invalid_grant", "refresh token reuse detected; token family revoked", 400);
    }
    if (row.expires_at <= now) return oauthError("invalid_grant", "refresh token has expired", 400);
    if (row.client_id !== clientId) return oauthError("invalid_grant", "client mismatch", 400);
    const acct = await env.DB.prepare("SELECT id FROM accounts WHERE id=? AND deleted_at IS NULL").bind(row.account_id).first<{ id: string }>();
    if (!acct) return oauthError("invalid_grant", "account is unavailable", 400);
    // Rotate: issue a new pair in the same family, then mark the old refresh token used.
    const tokens = await issueTokens(env, row.account_id, row.client_id, row.scope, row.family_id);
    const newRefreshHash = await sha256hex(String(tokens.refresh_token));
    await env.DB.prepare("UPDATE refresh_tokens SET revoked_at=?, replaced_by=? WHERE token_hash=?").bind(now, newRefreshHash, hash).run();
    await audit(env, row.account_id, `oauth:${row.client_id}`, "oauth.refresh", "oauth_client", row.client_id, "rotated");
    return json({ ...tokens, scope: row.scope }, 200, { "Cache-Control": "no-store", "Pragma": "no-cache" });
  }
  return oauthError("unsupported_grant_type", "grant_type must be authorization_code or refresh_token", 400);
}

function oauthError(error: string, description: string, status: number): Response {
  return json({ error, error_description: description }, status, { "Cache-Control": "no-store" });
}

export async function revokeEndpoint(env: Env, request: Request): Promise<Response> {
  await checkRateLimit(env, `revoke:${clientIp(request)}`, envIntAuth(env, 30));
  const form = await readFormOrJson(request, MAX_OAUTH_BODY);
  const token = form.token || "";
  if (token) {
    const hash = await sha256hex(token);
    const now = nowMs();
    await env.DB.prepare("UPDATE access_tokens SET revoked_at=? WHERE token_hash=? AND revoked_at IS NULL").bind(now, hash).run();
    await env.DB.prepare("UPDATE refresh_tokens SET revoked_at=? WHERE token_hash=? AND revoked_at IS NULL").bind(now, hash).run();
  }
  return json({ revoked: true });
}

export async function authenticateMcp(env: Env, request: Request, origin: string): Promise<McpAuth> {
  const token = bearerToken(request);
  const metadata = `${origin}/.well-known/oauth-protected-resource`;
  if (!token || !token.startsWith("sv_at_")) {
    throw new HttpError(401, "unauthorized", "valid OAuth access token required", {
      "WWW-Authenticate": `Bearer realm="secretvault", resource_metadata="${metadata}"`,
    });
  }
  const hash = await sha256hex(token);
  const now = nowMs();
  const row = await env.DB.prepare(
    "SELECT account_id,client_id,scope,family_id,expires_at,revoked_at FROM access_tokens WHERE token_hash=?"
  ).bind(hash).first<{ account_id: string; client_id: string; scope: string; family_id: string; expires_at: number; revoked_at: number | null }>();
  if (!row || row.revoked_at !== null || row.expires_at <= now) {
    throw new HttpError(401, "unauthorized", "access token is invalid, expired or revoked", {
      "WWW-Authenticate": `Bearer realm="secretvault", error="invalid_token", resource_metadata="${metadata}"`,
    });
  }
  const acct = await env.DB.prepare("SELECT id FROM accounts WHERE id=? AND deleted_at IS NULL").bind(row.account_id).first<{ id: string }>();
  if (!acct) throw new HttpError(401, "unauthorized", "account is unavailable", { "WWW-Authenticate": `Bearer realm="secretvault", resource_metadata="${metadata}"` });
  const client = await env.DB.prepare("SELECT client_name FROM oauth_clients WHERE client_id=?").bind(row.client_id).first<{ client_name: string }>();
  await checkRateLimit(env, `mcp:${hash}`, envInt(env, "RATE_LIMIT_MCP_PER_MIN", 120));
  await checkDailyMcpQuota(env, row.account_id);
  return {
    account_id: row.account_id, client_id: row.client_id,
    client_name: client?.client_name ?? "MCP client",
    scope: new Set(row.scope.split(/\s+/).filter(Boolean)),
    token_hash: hash, family_id: row.family_id,
  };
}

async function checkDailyMcpQuota(env: Env, accountId: string): Promise<void> {
  const day = new Date().toISOString().slice(0, 10);
  const row = await env.DB.prepare("SELECT mcp_calls FROM usage WHERE account_id=? AND day=?").bind(accountId, day).first<{ mcp_calls: number }>();
  const quotaRaw = env.DAILY_MCP_QUOTA;
  const quota = quotaRaw && Number.parseInt(quotaRaw, 10) > 0 ? Number.parseInt(quotaRaw, 10) : 5000;
  if ((row?.mcp_calls ?? 0) >= quota) throw new HttpError(429, "quota_exceeded", "daily MCP call quota reached");
  await env.DB.prepare(
    "INSERT INTO usage(account_id,day,mcp_calls) VALUES(?,?,1) ON CONFLICT(account_id,day) DO UPDATE SET mcp_calls=mcp_calls+1"
  ).bind(accountId, day).run();
}
