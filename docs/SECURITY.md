# Security & Threat Model

## Assets

- Memory titles, content, summaries, tags, entities, folders, project names, relationship evidence and attachment bytes.
- Master key / AndroidKeystore-wrapped master key.
- MCP client bearer tokens (stored hashed), audit metadata (content-free).
- Backups exported by the user.

## Scope and non-goals

SecretVault `0.1.0` is **phone-only**. There is no Cloudflare Worker, remote MCP gateway, OAuth server, account system or automatic cloud sync in this build. The main network surface is the on-device MCP HTTP server (loopback by default; optional private-LAN mode).

Non-goals / explicit non-claims:

- No protection against a rooted/compromised device while the app is unlocked.
- No formal secure-enclave proof for Android Keystore; wrapping raises the bar but is not an absolute guarantee.
- No guarantee of 24/7 background service uptime against Android/OEM battery management.
- No runtime Android validation of Keystore/JNI/service/notification paths in this environment (no device/emulator available).
- Dependency advisories are not a warranty: the lockfile was scanned with OSV on 2026-12-23 and re-checked before release, but new advisories can appear at any time.

## Adversaries and mitigations

| Adversary | Capability | Mitigations |
|---|---|---|
| Device thief / offline attacker | Reads app-private SQLite, attachment files, backups | XChaCha20-Poly1305 field encryption with per-vault keys derived via HKDF-SHA256; AndroidKeystore AES-GCM wrapping of the 256-bit master key; Argon2id + XChaCha20-Poly1305 encrypted backups; audit log excludes content/query text; Android backup and device-transfer extraction excluded in manifest/rules |
| Malicious/curious MCP client | Valid scoped bearer token, crafted arguments | Rust-enforced per-tool scopes; locked memories denied everywhere (including update/delete/relationship/context/resource/prompt/merge/restore paths); sensitive memories require `memory:read:sensitive` to read, update or delete; strict schemas reject unknown/extra args; AI-created notes default `needs_review`; AI cannot create locked notes; delete requires `memory:delete` + explicit confirm; every call audited without content; rate limits; revocation |
| Local network attacker (LAN opt-in) | Connects over same Wi-Fi | Loopback default; LAN must be explicitly enabled; non-private/non-loopback peers rejected; Host must match reached local IP; Host explicit port must equal listener port; Origin must be an exact loopback/local authority on the listen port; bearer token still required; body limits; duplicate security headers rejected; no permissive CORS; never meant for internet exposure |
| Malicious ZIP / starter archive | Path traversal, zip slip, symlinks, encrypted entries, bombs, extra files, tampered checksums | Strict allow-list and metadata validation in Rust before writes and again inside transaction; limits on ZIP size, entry count, per-file/total uncompressed size and compression ratio; duplicate/traversal/absolute/backslash/NUL/forbidden chars rejected; checksum + manifest verification; atomic rollback; identical existing notes skipped |
| Malicious attachment/file URI or backup | Path traversal, spoofed MIME, oversized content, pathological KDF parameters | Bounded streaming copy before Rust validation (16 MiB starter, 25 MB notes/attachments, 120 MiB backup read); filename sanitization; path-confined encrypted storage; MIME normalization and validation; size limits; backup KDF parameter bounds (8–256 MiB, 1–10 passes, 1–4 lanes) and salt-length validation; backup record/ID/relationship caps and normalization |
| Log/audit leakage | Reads logs/audit DB | No memory contents or query text written to audit/logs; detail encrypted; UI discloses content-free logging; connection-test tokens are validated against control characters/length and never logged |

## Cryptography

- Master key: 32 random bytes, provided on Android by `VaultKeys` and wrapped with AES-GCM under a non-exportable AndroidKeyStore key; only wrapped bytes stored in app-private preferences. Unwrap fails closed without generating a replacement Keystore key. No plaintext recovery preference fallback exists; legacy recovery/sync preference files are cleared synchronously on key creation, unwrap, reset and wipe.
- Subkeys: HKDF-SHA256 with domain-separated info strings for field encryption, blind indexes and content-hash dedup.
- Field encryption: XChaCha20-Poly1305 with a fresh random 192-bit nonce per value; storage envelope base64-encoded.
- Blind indexes: HMAC-SHA256(keyed) over normalized tokens; raw tokens are not stored.
- Duplicate detection: HMAC-SHA256 content hash keyed by the vault dedup key.
- Backups: passphrase-derived key with Argon2id; envelope sealed with XChaCha20-Poly1305 (and AES-GCM envelope support); wrong passphrase fails authentication; restore/merge refuses to overwrite locked local memories.
- MCP tokens: random 256-bit tokens; only SHA-256 hash + prefix stored; revoked tokens fail immediately.

## Token scopes & policy

Allowed scopes: `memory:read`, `memory:write`, `memory:delete`, `memory:read:sensitive`. The legacy `sync` scope is rejected; there is no sync engine or remote auth.

- Locked memories are excluded from MCP read/search/graph/context/resources/prompts and denied for update/delete/merge/restore; relationship and summary metadata is filtered so protected memory IDs/titles do not leak.
- Sensitive memories require `memory:read:sensitive` for read/write interactions allowed by policy. A client without that scope cannot update, delete or downgrade sensitive memories.
- `memory:delete` requires `confirm=true`; deletion is soft-delete.
- `resources/templates/list` and `prompts/list` require `memory:read`.
- Per-client rate limits apply (120 requests/minute per token; 60 failed auth attempts/minute per peer with `429` + `Retry-After`); audit records action/actor/resource without content.
- Permissions changes and revocations are audited.

## Local HTTP MCP server

- Default bind: `127.0.0.1` loopback only.
- Bounded worker pool: 4 workers, queue capacity 16; excess requests are rejected rather than unbounded threads.
- Strict HTTP parsing: uppercase method + absolute-path request target, HTTP/1.0 or 1.1, header count/size caps, no folded headers, control characters rejected, duplicate `Host`/`Content-Length`/`Authorization`/`Content-Type`/`Origin`/`Accept`/`Transfer-Encoding` headers rejected.
- DNS-rebinding / CSRF hardening: mandatory valid `Host`; explicit `Host` port must equal the listener port; `Origin` (when present) must be exact `http://` loopback or reached LAN authority on the listen port, never prefix-matched.
- Bearer token required on `/mcp` (case-insensitive scheme); mandatory `Content-Type: application/json` on POST; `Content-Length` required; body/header limits; no permissive CORS; GET `/mcp` returns 405 (SSE not offered).
- LAN opt-in binds `0.0.0.0`, validates peer IP is private/loopback, checks `Host` matches the local address reached, validates `Origin`, and still requires a bearer token. The UI warns not to expose it publicly.
- `/health` reports only service/transport status (no vault data).

## Android storage & lifecycle

- Vault database and attachments live in app-private storage (`filesDir/vault`).
- Cache is only for explicit temporary exports/starter staging/imports and can be cleared in Storage management. Startup cleanup removes expired exported cache files after 24 hours plus stale `starter_`/`bundled_starter_`/`import_`/`attach_` temp files; imports delete temp files immediately in `finally`.
- `FileProvider` exposes only `cache-path` `exported/` for explicit export/share; vault database and app files are never shared through it. No exports happen automatically.
- Locking clears the UI Rust handle and in-memory key/cache material; a separate foreground-service handle remains until the service is stopped, by design.
- Wipe stops the background service, deletes secrets/data (vault data, attachments, tokens, audit), clears cache/exports/staging and service/settings preferences, deletes the Keystore-wrapped key and alias, and resets in-memory lock state. Service teardown avoids recreating cleared preferences after the wrapping key is gone.
- `android:allowBackup="false"`, `fullBackupContent="false"` and `data_extraction_rules.xml` exclude all domains from cloud backup and device transfer.

## Dependencies & repository hygiene

- Resolved Rust lockfile and declared Android Maven dependencies were queried against OSV on 2026-12-23: no known advisories after upgrading to `rusqlite` 0.41.1 / `libsqlite3-sys` 0.39.1 (bundled SQLite 3.54.1), which addresses RUSTSEC-2026-0459.
- No API keys, passwords, webhook URLs, private keys or GitHub tokens are committed in source or docs.
- Obsolete Cloudflare code/config, internal research/report/evidence material, project-local design/agent tooling and obsolete site artifacts were removed from the maintained repository and release assets; the private repository history is rewritten before publishing the cleaned release.
- Local delivery credentials/PATs should be rotated if they were ever held outside a credential manager; never commit them.
- The Android app has no analytics, crash reporting or telemetry libraries.

## Verification

- Rust unit/integration tests (24 integration tests plus unit tests) cover encrypted-at-rest plaintext scans (including WAL), wrong-key isolation, MCP scope/locked/sensitive enforcement, audit content exclusion, HTTP auth/Host/Origin/port/duplicate-header hardening, rate limits, starter ZIP adversarial cases, backup KDF bounds, token lifecycle and the local loopback probe.
- `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` and the Android release build pass in this environment.
- Secret/private-material scans over tracked files, Git history and release assets are performed before release; `/dist/` and build outputs are ignored by Git.
- Device-level verification checklist is in `docs/ANDROID_BACKGROUND_SERVICE.md`; it remains pending because no Android device is available in this environment.
