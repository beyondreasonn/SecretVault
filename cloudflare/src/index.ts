// SecretVault Cloudflare Worker gateway entrypoint.
//
// Endpoints:
//   GET  /health
//   GET  /.well-known/oauth-protected-resource
//   GET  /.well-known/oauth-authorization-server
//   POST /oauth/register              Dynamic Client Registration (public PKCE clients)
//   GET  /oauth/authorize             Consent page
//   POST /oauth/authorize             Consent submit -> redirect with auth code
//   POST /oauth/token                 authorization_code + rotating refresh_token
//   POST /oauth/revoke                RFC 7009 token revocation
//   POST /v1/account/register         Create account + one-time sync token
//   GET  /v1/account                  Account info / quota
//   DELETE /v1/account                Delete account and all server data
//   POST /v1/sync                     Encrypted-at-rest record sync (opt-in)
//   POST /mcp                         Remote MCP Streamable HTTP (OAuth bearer required)

import type { Env } from "./lib.ts";
import {
  HttpError, SERVER_NAME, SERVER_VERSION, json, nowMs, securityHeaders,
} from "./lib.ts";
import { authorizeGet, authorizePost, oauthProtectedResourceMetadata, oauthServerMetadata, registerClient, revokeEndpoint, tokenEndpoint } from "./auth.ts";
import { accountInfo, deleteAccount, handleSync, registerAccount } from "./records.ts";
import { handleMcp } from "./mcp.ts";

function addSecurity(res: Response, env: Env, request: Request): Response {
  const headers = new Headers(res.headers);
  for (const [k, v] of Object.entries(securityHeaders(env, request))) headers.set(k, v);
  const body = res.body;
  return new Response(body, { status: res.status, statusText: res.statusText, headers });
}

export async function route(request: Request, env: Env): Promise<Response> {
  const url = new URL(request.url);
  const path = url.pathname.length > 1 ? url.pathname.replace(/\/+$/, "") : url.pathname;
  const method = request.method.toUpperCase();

  if (method === "OPTIONS") {
    return addSecurity(new Response(null, { status: 204, headers: { "Allow": "GET, POST, DELETE, OPTIONS" } }), env, request);
  }

  try {
    if (path === "/health" && method === "GET") {
      return addSecurity(json({
        status: "ok",
        service: "secretvault-mcp-gateway",
        name: SERVER_NAME,
        version: SERVER_VERSION,
        time: new Date(nowMs()).toISOString(),
        encryption_model: "server-side application encryption (AES-256-GCM under gateway secret); not end-to-end encryption",
        locked_memories: "never accepted from clients and never exposed via MCP",
        auth: "OAuth 2.1 authorization code + PKCE S256, DCR, short-lived access tokens, rotating refresh tokens",
      }), env, request);
    }

    if (path === "/.well-known/oauth-protected-resource" && method === "GET") {
      return addSecurity(oauthProtectedResourceMetadata(url), env, request);
    }
    if (path === "/.well-known/oauth-authorization-server" && method === "GET") {
      return addSecurity(oauthServerMetadata(url), env, request);
    }

    if (path === "/oauth/register" && method === "POST") return addSecurity(await registerClient(env, request), env, request);
    if (path === "/oauth/authorize" && method === "GET") return addSecurity(await authorizeGet(env, request, url), env, request);
    if (path === "/oauth/authorize" && method === "POST") return addSecurity(await authorizePost(env, request), env, request);
    if (path === "/oauth/token" && method === "POST") return addSecurity(await tokenEndpoint(env, request), env, request);
    if (path === "/oauth/revoke" && method === "POST") return addSecurity(await revokeEndpoint(env, request), env, request);

    if (path === "/v1/account/register" && method === "POST") return addSecurity(await registerAccount(env, request), env, request);
    if (path === "/v1/account" && method === "GET") return addSecurity(await accountInfo(env, request), env, request);
    if (path === "/v1/account" && method === "DELETE") return addSecurity(await deleteAccount(env, request), env, request);
    if (path === "/v1/sync" && method === "POST") return addSecurity(await handleSync(env, request), env, request);

    if (path === "/mcp") {
      if (method !== "POST") {
        // Authenticate first so unauthenticated callers get a 401 with resource metadata.
        const res = await handleMcp(env, request, url.origin);
        return addSecurity(res, env, request);
      }
      const res = await handleMcp(env, request, url.origin);
      return addSecurity(res, env, request);
    }

    return addSecurity(json({ error: { code: "not_found", message: "endpoint not found" } }, 404), env, request);
  } catch (e) {
    if (e instanceof HttpError) {
      return addSecurity(json({ error: { code: e.code, message: e.message } }, e.status, e.headers), env, request);
    }
    console.error("secretvault_gateway_error", e instanceof Error ? e.message : "unknown");
    return addSecurity(json({ error: { code: "internal_error", message: "unexpected gateway error" } }, 500), env, request);
  }
}

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    return route(request, env);
  },
};
