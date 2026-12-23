# Security & Threat Model

## Assets

- Memory contents, titles, summaries, tags, entities, project names, relationship evidence, attachment bytes.
- Master key / wrapped master key; on-device Keystore key.
- MCP client tokens, OAuth access/refresh tokens, account sync tokens, gateway `DATA_ENCRYPTION_KEY`.
- Audit metadata (timestamps, actor, action, resource IDs) — sensitive but content-free.

## Adversaries and assumptions

| Adversary | Capability | Mitigations |
|---|---|---|
| Device thief / offline attacker | Reads app-private files, SQLite DB, attachment directory, backups | Field ciphertext XChaCha20-Poly1305; HKDF split keys; master key wrapped by AndroidKeyStore AES-GCM key (non-exportable hardware-backed where available); Argon2id-wrapped encrypted backups; no plaintext in logs/audit |
| Malicious or curious MCP client | Valid scoped token, tries to read locked/sensitive/out-of-scope data, inject arguments | Locked memories denied for read/update/delete/resources/graph/context; sensitive memories require `memory:read:sensitive`; strict tool schemas with unknown-argument rejection; per-tool scopes; AI saves default to `needs_review`; AI cannot create/change locked flag; audit of every call without content |
| Network attacker (local HTTP MCP) | Intercepts loopback? | Server binds 127.0.0.1 only; bearer auth; Host/Origin checks; body limits; no permissive CORS |
| Network attacker (remote gateway) | Intercepts/redirects OAuth, steals codes/tokens | HTTPS-only redirect URIs except loopback http; PKCE S256 mandatory (43–128 char verifier/challenge); single-use 10-min auth codes; short-lived access tokens (default 900 s); refresh rotation with reuse detection revoking the whole family; token hashes only at rest; `Cache-Control: no-store`; generic error responses |
| Malicious OAuth client / open redirect | Registers arbitrary redirect URIs | DCR allows only https or loopback (127.0.0.1/localhost/[::1]) without fragments; redirect_uri must exactly match a registered URI; no wildcard; `sync` scope not available to OAuth clients |
| Abuse / resource exhaustion | Spams registration, sync, MCP, authorize, token | Per-IP/per-token rate-limit buckets (D1), daily MCP quota, sync body (2 MiB default), per-request record cap (500), record size cap (512 KiB), record count quota (5,000), attachment validation, loopback body limits |
| Malicious attachment / file URI | Path traversal, spoofed MIME, oversized file | Filename sanitization; path-confined storage; MIME normalization strips parameters and validates type/subtype; size cap; type allowlist |
| Cross-tenant access | One account tries to read another's records | Every record/token/auth-code/usage/audit query keyed by `account_id` (or token hash resolving to one); object keys are `a/<account_id>/<collection>/<record_id>.enc`; tokens random 256-bit; cross-tenant test |
| Server compromise (gateway) | Reads D1 + R2 + secrets | Gateway can decrypt synced records by design (server-side application encryption, not E2EE); locked memories never reach gateway; per-account token hashes; minimize secrets/logs; account deletion wipes D1 rows and R2 objects |
| Insider/log leakage | Memory contents in logs or audit | Audit records only action/resource/status; errors generic; no memory content logged in Worker (`console.error` only message for unexpected errors) |

## Non-goals / explicitly not claimed

- **No end-to-end encryption for cloud sync.** The gateway must decrypt synced records to answer remote MCP tools. The README, Worker responses (`/health`, registration, account info) and UI state this. Local-only mode retains the master key on-device.
- **No protection against a rooted/compromised device with the app unlocked** or against a malicious OS/Keystore that extracts keys while the app runs. Keystore wrapping raises the bar; it is not a formal secure enclave proof.
- **No runtime Android validation of Keystore/JNI flows yet** (no device in this environment).
- **No proof of D1 rate-limit atomicity under global concurrency.** Bucket updates are read-then-write and can over-admit slightly under bursty parallel requests; a production deployment should move to Durable Objects or an edge rate-limit primitive.
- **No automated dependency CVE monitoring wired in CI**; run `cargo audit`/`npm audit` in CI once the repo has credentials. Dependencies are intentionally minimal: `rusqlite` (bundled SQLite), `serde`, `serde_json`, `chacha20poly1305`, `hkdf`, `hmac`, `sha2`, `argon2`, `getrandom`, `base64`, `hex`, `tiny_http` (loopback server), plus JNI. Worker uses WebCrypto/fetch only (no runtime npm dependencies).

## Crypto details

- Master key: 32 random bytes, hex/bytes input. HKDF-SHA256 with domain-separated info strings derives independent 32-byte keys for field encryption, blind indexing and content dedup hashes.
- Field encryption: XChaCha20-Poly1305 (24-byte random nonce, 16-byte tag), authenticated encryption; each field has its own nonce/ciphertext envelope.
- Blind index: HMAC-SHA256 over normalized tokens using the blind-index key; raw terms are not stored in the index.
- Dedup: HMAC-SHA256 content hash using the dedup key (not plain SHA-256 of content).
- Backups: entire export encrypted with Argon2id-derived key (salt + params stored alongside) and AEAD; wrong passphrase fails authentication.
- Android master key wrap: random 256-bit vault key encrypted with an AndroidKeyStore AES-GCM key (`VaultKeys.kt`); app-private preferences store only wrapped bytes.
- Worker at-rest: AES-256-GCM via WebCrypto, random 12-byte IV per record, gateway secret 32 bytes base64. Token/code storage uses SHA-256 hashes (tokens have 256 bits of entropy, so unsalted hashing is acceptable for lookup).
- PKCE: S256 only; verifier checked against stored challenge via SHA-256 base64url.

## Token lifecycle and scopes

Allowed scopes: `memory:read`, `memory:write`, `memory:delete`, `memory:read:sensitive`, `sync` (sync scope is reserved for the account sync token, not OAuth).

- Access token TTL default 900 s; refresh TTL default 30 days.
- Refresh token reuse of a rotated token revokes all refresh and access tokens in the family and writes `oauth.refresh_reuse` audit.
- Revocation endpoint marks access/refresh tokens revoked.
- Account deletion wipes records, tokens, auth codes, usage, audit and R2 blobs, then marks account deleted with nulled email; the sync token stops working.
- Local MCP client tokens: stored hashed, prefix shown once (first 8 chars + `...`), scopes/expiry enforced, revocable, audit log.

## Tool-level authorization matrix (remote MCP)

| Tool | Required scope | Locked memories | Sensitive memories |
|---|---|---|---|
| `search_memory`, `search_documents` | `memory:read` | Excluded from results | Excluded unless `memory:read:sensitive` |
| `get_memory`, `get_memory_sources`, `find_relationships`, `get_project_context`, `list_projects`, `get_knowledge_graph` | `memory:read` | Not found / excluded from nodes, context, relations, source lookups | Excluded unless `memory:read:sensitive` |
| `save_memory` | `memory:write` | Cannot create `locked=true`; rejected | Creating sensitive/restricted requires `memory:read:sensitive`; status defaults `needs_review` |
| `update_memory` | `memory:write` | Denied (ingress never stores locked, so not found; if present, explicit locked denial) | Requires sensitive scope to read; changing sensitivity to sensitive requires it; locked flag immutable |
| `delete_memory` | `memory:delete` + `confirm=true` | Denied | Requires sensitive scope to access |

Local MCP applies the same rules in Rust (`mcp.rs`), with locked memories explicitly returning `locked` errors and audit entries for every call without content.

## Threat model for data flows

```text
capture -> validate -> encrypt fields -> blind tokens -> SQLite
                                 └-> attachments encrypted to vault dir
search  -> tokenize -> HMAC tokens -> candidate IDs -> decrypt -> rank -> snippets
MCP     -> auth/scope/rate -> validate args -> locked/sensitive filter -> tool -> audit(no content)
sync    -> client excludes locked -> TLS -> Worker auth -> drop locked -> AES-GCM -> R2 + D1 meta
backup  -> serialize -> Argon2id -> AEAD -> file
delete  -> local wipe / account delete (D1 + R2) + audit
```

## Recommendations for production

1. Rotate the GitHub PAT used for delivery and never store it in `.git/config`; use a credential helper or GitHub App.
2. Replace the debug signing key with a private release keystore and enable Play App Signing if distributing via Play.
3. Run `cargo audit`, `npm audit` (when any dev deps are added), `cargo deny`, and Android lint in CI.
4. Add certificate pinning only if remote sync stability/operational cost is acceptable; rely on platform TLS by default.
5. Add Turnstile/hosted CAPTCHA and per-account email verification before public account registration.
6. Move rate limiting to Durable Objects or an edge limiter for strict global enforcement; add anomaly alerts on `oauth.refresh_reuse`, `rate_limited` and MCP delete bursts.
7. Obtain an independent security review before storing highly sensitive personal data at scale; add Android hardware-backed Keystore attestation checks where available.
