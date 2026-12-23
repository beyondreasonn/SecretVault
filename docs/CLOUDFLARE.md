# Cloudflare Gateway Deployment

The gateway is a Cloudflare Worker (TypeScript) using **D1** for metadata/accounts/tokens and **R2** for encrypted record blobs. It uses WebCrypto/fetch web-standard APIs only (no runtime npm dependencies), so the same code runs under Node 24 tests with SQLite/R2 shims and under Wrangler/Workers.

> **Not deployed in this environment.** No Cloudflare credentials/token were available. The code and tests are complete, but deployment, live D1/R2 behavior and real MCP-client OAuth interoperability remain to be verified by the operator.

## Files

```text
cloudflare/
├── wrangler.toml              # bindings, vars, compatibility date, secrets notes
├── package.json               # npm test / wrangler scripts
├── migrations/0001_init.sql   # D1 schema
├── src/
│   ├── index.ts               # routes, security headers, error mapping
│   ├── lib.ts                 # D1/R2/Env types, HTTP helpers, AES-GCM at rest, rate limit, audit
│   ├── auth.ts                # OAuth 2.1 DCR/PKCE/token rotation/revocation, MCP auth, quota
│   ├── records.ts             # accounts, sync, encrypted storage, deletion
│   ├── mcp_data.ts            # remote tools/resources over synced data
│   └── mcp.ts                 # MCP JSON-RPC handler, tool schemas, prompts, resources
└── test/worker.test.ts        # 63 assertions, node --experimental-strip-types + node:sqlite
```

## Endpoints

| Method & path | Auth | Purpose |
|---|---|---|
| `GET /health` | none | Service/version/encryption-model status (no secrets) |
| `GET /.well-known/oauth-protected-resource` | none | RFC 9728 protected-resource metadata (`resource`, `authorization_servers`, scopes) |
| `GET /.well-known/oauth-authorization-server` | none | Authorization-server metadata (endpoints, PKCE S256, public clients) |
| `POST /oauth/register` | none (rate-limited) | Dynamic Client Registration; https or loopback redirect URIs; `sync` scope forbidden |
| `GET /oauth/authorize` | none | OAuth consent page (HTML, CSP, no-referrer) |
| `POST /oauth/authorize` | account sync token in form | Verify account token, issue 10-min single-use auth code, redirect with `code`/`state` |
| `POST /oauth/token` | none | `authorization_code` + PKCE verifier → access + refresh; `refresh_token` rotation with reuse detection |
| `POST /oauth/revoke` | none | Revoke access/refresh token |
| `POST /v1/account/register` | none (rate-limited) | Create account; returns one-time `sv_sync_...` token; stores SHA-256 only |
| `GET /v1/account` | `Bearer sv_sync_...` | Account id, record count, server seq, MCP usage, quota, encryption model |
| `DELETE /v1/account` | `Bearer sv_sync_...` | Delete D1 rows, R2 objects, tokens, auth codes, usage, audit; mark account deleted |
| `POST /v1/sync` | `Bearer sv_sync_...` | Push/pull records; AES-256-GCM envelope at rest; drops locked memories; conflict resolution |
| `POST /mcp` | `Bearer sv_at_...` | Remote MCP (Streamable HTTP); 401 includes `resource_metadata` |

`OPTIONS` returns 204 with security headers; CORS is only emitted for `ALLOWED_ORIGIN` if that secret/var is set. `GET`/`DELETE /mcp` return 405 after auth.

## Sync protocol

Request:

```json
{
  "since_seq": 0,
  "records": [
    {
      "collection": "memory",
      "id": "mem_...",
      "updated_at": 1798004379523,
      "revision": 1,
      "deleted": false,
      "data": { "...": "client memory fields (locked must be false/absent)" }
    }
  ]
}
```

- Collections: `memory`, `project`, `relationship`.
- Limits: 500 records/request, 2 MiB request body default, 512 KiB record data default, 5,000 records/account default (all via vars in `wrangler.toml`).
- Conflict rule: incoming wins only if `updated_at` is newer, or equal `updated_at` and `revision >= existing.revision`; otherwise the server copy is returned in `records` and `conflicts` increments. Clients resolve and retry.
- Response: `{ server_seq, records, accepted, conflicts, skipped_locked }`. `records` contains all rows with `seq > since_seq` (limit 1000) plus returned server copies for conflicts. Deleted rows come back as tombstones `{collection,id,updated_at,revision,deleted:true}`.
- Locked memories: if `collection == "memory"` and `data.locked === true`, the record is skipped (`skipped_locked++`) and never written/returned. Clients should exclude them before upload; the gateway enforces it independently.
- At-rest envelope: `base64(12-byte IV || AES-256-GCM(JSON({collection,id,updated_at,revision,deleted:false,data})))` in R2 at `a/<account_id>/<collection>/<urlencoded id>.enc`; D1 stores the index row and ciphertext size. Tombstones delete the R2 object.
- Audit entry `sync.push` stores only counts (`accepted`, `conflicts`, `skipped_locked`).

## Security configuration

Set secrets with Wrangler (never commit):

```bash
# 32 random bytes, base64
openssl rand -base64 32 | tr -d '\n' | npx wrangler secret put DATA_ENCRYPTION_KEY
# optional: exact browser origin for CORS; omit to disable CORS
npx wrangler secret put ALLOWED_ORIGIN
```

- `wrangler.toml` vars: token TTLs (900 s / 30 d), quota/limits, rate-limit per minute (sync 120, MCP 120, auth 30), `DAILY_MCP_QUOTA` (default 5000 if unset).
- Security headers on all responses: `X-Content-Type-Options: nosniff`, `Referrer-Policy: no-referrer`, `X-Frame-Options: DENY`, restrictive `Permissions-Policy`; JSON uses `Cache-Control: no-store`.
- Consent page has strict CSP (`default-src 'none'; style-src 'unsafe-inline'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'`), `no-referrer`, and escapes all client-supplied fields.
- Tokens: random 256-bit values with prefixes (`sv_sync_`, `sv_at_`, `sv_rt_`, `sv_code_`, `sv_client_`); only SHA-256 hashes stored for sync/access/refresh/auth codes. `sv_code_` is single-use and 10-minute TTL.
- Refresh reuse: rotated token has `revoked_at` set; presenting it again revokes all access+refresh tokens in that `family_id` and audits `oauth.refresh_reuse`.
- Account deletion returns counts; note that local device data/backups are separate and must be wiped on-device.

## Why D1 + R2?

- D1 gives transactional SQL index metadata, token lookups and audit/usage counters without managing a database server.
- R2 stores ciphertext blobs with object-level delete and no D1 row-size pressure.
- Workers provides TLS termination, global anycast and WebCrypto.

### Durable Objects / Turnstile

Durable Objects are not required for v0.1.0 because all state is in D1/R2 and sync is request/response. A DO per account would improve serialization of concurrent syncs and exact rate-limit counters; the D1 rate limiter is intentionally documented as approximate under heavy parallel bursts. Turnstile is not wired yet; for public registration add it to `/v1/account/register` and `/oauth/authorize` to deter automation.

## Local verification (done here)

```bash
cd cloudflare
npm test
# cloudflare worker tests: 63 assertions passed
```

The test harness uses `node:sqlite` (`DatabaseSync`) with a D1-compatible shim and an in-memory R2 shim, applies `migrations/0001_init.sql`, and calls the Worker `fetch` handler directly. Coverage: health/metadata, registration validation, DCR/redirect filtering, consent, PKCE success/failure, single-use code, sync push/pull/conflicts/collection validation/locked ingress drop, ciphertext-at-rest assertion (R2 contains no plaintext titles/content), MCP initialize/notification/202, 11 tools, 5 prompts, 3 resource templates, resource listing, locked search/get/resource denial, sensitive scope gating, delete scope + confirm, refresh rotation + reuse family revocation, revoke endpoint, account deletion wiping D1+R2, tenant isolation.

## Deployment runbook (operator)

```bash
cd cloudflare
npm install -D wrangler typescript @cloudflare/workers-types   # dev-only if you want typecheck
npx wrangler login
npx wrangler d1 create secretvault-db            # copy database_id into wrangler.toml
npx wrangler r2 bucket create secretvault-blobs
npx wrangler d1 migrations apply secretvault-db --remote
openssl rand -base64 32 | tr -d '\n' | npx wrangler secret put DATA_ENCRYPTION_KEY
# set workers_dev = true or configure a custom domain / route in wrangler.toml
npx wrangler deploy
```

Post-deploy smoke checks:

```bash
curl https://<host>/health
curl https://<host>/.well-known/oauth-protected-resource
curl -i -X POST https://<host>/mcp   # expect 401 + WWW-Authenticate resource_metadata
# register an account, sync one non-locked memory, run OAuth flow from an MCP client,
# call tools/list (expect 11 tools) and search_memory; verify locked memory is absent.
```

Operational checks: enable Workers Logpush/alerts for 5xx and rate-limit spikes, set D1 backup/Time Travel retention, budget alerts for Workers/D1/R2, and rotate `DATA_ENCRYPTION_KEY` only with a re-encryption migration (v0.1.0 has no key-rotation job).

## Limits of local tests

Local D1 shim does not reproduce every D1/Workers runtime constraint (e.g., CPU time limits, D1 write throughput, R2 consistency semantics, request duration). Real deployment testing is still required. The Worker uses `nodejs_compat` only for compatibility in this scaffold; code relies on standard Web APIs, but verify under Wrangler before removing the flag.
