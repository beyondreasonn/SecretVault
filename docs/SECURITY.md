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
- No bundled dependency CVE monitoring; `cargo audit` was not available offline here. Dependencies are intentionally minimal and pinned in `rust/Cargo.lock`.

## Adversaries and mitigations

| Adversary | Capability | Mitigations |
|---|---|---|
| Device thief / offline attacker | Reads app-private SQLite, attachment files, backups | XChaCha20-Poly1305 field encryption with per-vault keys derived via HKDF-SHA256; AndroidKeystore AES-GCM wrapping of the 256-bit master key; Argon2id + XChaCha20-Poly1305 encrypted backups; audit log excludes content/query text |
| Malicious/curious MCP client | Valid scoped bearer token, crafted arguments | Rust-enforced per-tool scopes; locked memories denied everywhere; sensitive memories require `memory:read:sensitive`; strict schemas reject unknown/extra args; AI-created notes default `needs_review`; AI cannot create locked notes; delete requires `memory:delete` + explicit confirm; every call audited without content; rate limits; revocation |
| Local network attacker (LAN opt-in) | Connects over same Wi-Fi | Loopback default; LAN must be explicitly enabled; non-private/non-loopback peers rejected; Host must match reached local IP; Origin validated; bearer token still required; body limits; no permissive CORS; never meant for internet exposure |
| Malicious ZIP / starter archive | Path traversal, zip slip, symlinks, encrypted entries, bombs, extra files, tampered checksums | Strict allow-list and metadata validation in Rust before writes and again inside transaction; limits on ZIP size, entry count, per-file/total uncompressed size and compression ratio; duplicate/traversal/absolute/backslash/NUL/forbidden chars rejected; checksum + manifest verification; atomic rollback; identical existing notes skipped |
| Malicious attachment/file URI | Path traversal, spoofed MIME, oversized content | Filename sanitization, path-confined encrypted storage, MIME normalization and validation, size limits |
| Log/audit leakage | Reads logs/audit DB | No memory contents or query text written to audit/logs; detail encrypted; UI discloses content-free logging |

## Cryptography

- Master key: 32 random bytes, provided on Android by `VaultKeys` and wrapped with AES-GCM under a non-exportable AndroidKeyStore key; only wrapped bytes stored in app-private preferences.
- Subkeys: HKDF-SHA256 with domain-separated info strings for field encryption, blind indexes and content-hash dedup.
- Field encryption: XChaCha20-Poly1305 with a fresh random 192-bit nonce per value; storage envelope base64-encoded.
- Blind indexes: HMAC-SHA256(keyed) over normalized tokens; raw tokens are not stored.
- Duplicate detection: HMAC-SHA256 content hash keyed by the vault dedup key.
- Backups: passphrase-derived key with Argon2id; envelope sealed with XChaCha20-Poly1305 (and AES-GCM envelope support); wrong passphrase fails authentication.
- MCP tokens: random 256-bit tokens; only SHA-256 hash + prefix stored; revoked tokens fail immediately.

## Token scopes & policy

Allowed scopes: `memory:read`, `memory:write`, `memory:delete`, `memory:read:sensitive`. The legacy `sync` scope is rejected; there is no sync engine or remote auth.

- Locked memories are excluded from MCP read/search/graph/context/resources and denied for update/delete.
- Sensitive memories require `memory:read:sensitive` for read/write interactions allowed by policy.
- `memory:delete` requires `confirm=true`; deletion is soft-delete.
- Per-client rate limits apply; audit records action/actor/resource without content.
- Permissions changes and revocations are audited.

## Local HTTP MCP server

- Default bind: `127.0.0.1` loopback only.
- Bounded worker pool: 4 workers, queue capacity 16; excess requests are rejected rather than unbounded threads.
- Bearer token required on MCP requests; Host/Origin checks; request-body limits; no permissive CORS.
- LAN opt-in binds `0.0.0.0`, validates peer IP is private/loopback, checks Host matches the local address reached, validates Origin, and still requires a bearer token. The UI warns not to expose it publicly.

## Android storage & lifecycle

- Vault database and attachments live in app-private storage (`filesDir/vault`).
- Cache is only for temporary exports/starter ZIP staging and can be cleared in Storage management.
- Locking clears the UI Rust handle and in-memory key/cache material; a separate foreground-service handle remains until the service is stopped, by design.
- Wipe deletes vault data, attachments, tokens, audit and the Keystore-wrapped key and stops the background service.
- `FileProvider` is used only for explicit export/share; no exports happen automatically.

## Secret handling & repository hygiene

- No API keys, passwords, webhook URLs, private keys or GitHub tokens are committed in source or docs.
- The obsolete Cloudflare directory (including any config) was removed from the repository.
- Local delivery credentials/PATs should be rotated if they were ever held outside a credential manager; never commit them.
- The Android app has no analytics, crash reporting or telemetry libraries.

## Verification

- Rust unit/integration tests cover encrypted-at-rest plaintext scans (including WAL), wrong-key isolation, MCP scope/locked/sensitive enforcement, audit content exclusion, HTTP auth/Host hardening, starter ZIP adversarial cases and token lifecycle/rate limits.
- Secret-pattern scan over tracked files is performed before release; `/dist/` and build outputs are ignored by Git.
- Device-level verification checklist is in `docs/ANDROID_BACKGROUND_SERVICE.md`; it remains pending because no Android device is available in this environment.
