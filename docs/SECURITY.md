# Security & Threat Model

## Assets

- Memory titles, content, summaries, tags, entities, folders, project names, relationship evidence and attachment bytes.
- Master key / AndroidKeystore-wrapped master key.
- MCP client bearer tokens (stored hashed), audit metadata (content-free).
- Backups and portable project packages exported by the user.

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
| Device thief / offline attacker | Reads app-private SQLite, attachment files, backups, exported packages | XChaCha20-Poly1305 field encryption with per-vault keys derived via HKDF-SHA256; AndroidKeystore AES-GCM wrapping of the 256-bit master key; Argon2id + XChaCha20-Poly1305 encrypted backups; audit log excludes content/query text; Android backup and device-transfer extraction excluded in manifest/rules. Note: backups exported without a passphrase are plain JSON and the UI labels the export button accordingly; portable project ZIPs are also unencrypted and include locked/sensitive/soft-deleted project records, and the export dialog warns before saving. |
| Malicious/curious MCP client | Valid scoped bearer token, crafted arguments | Rust-enforced per-tool scopes; locked memories denied everywhere (including update/delete/relationship/context/resource/prompt/merge/restore paths); sensitive memories require `memory:read:sensitive` to read, update or delete; graph queries exclude locked/sensitive records by default; strict schemas reject unknown/extra args; AI-created notes default `needs_review`; AI cannot create locked notes; delete requires `memory:delete` + explicit confirm; every call audited without content; rate limits; revocation |
| Local network attacker (LAN opt-in) | Connects over same Wi-Fi | Loopback default; LAN must be explicitly enabled; non-private/non-loopback peers rejected; Host must match reached local IP; Host explicit port must equal listener port; Origin must be an exact loopback/local authority on the listen port; bearer token still required; body limits; duplicate security headers rejected; no permissive CORS; never meant for internet exposure |
| Malicious attachment/file URI or backup | Path traversal, spoofed MIME, oversized content, pathological KDF parameters | Bounded streaming copy before Rust validation (25 MB notes/attachments, 256 MB package archive, 120 MiB backup read); filename sanitization; path-confined encrypted storage; MIME normalization and validation; size limits; backup KDF parameter bounds (8–256 MiB, 1–10 passes, 1–4 lanes) and salt-length validation; backup record/ID/relationship caps and normalization. Imported backups never overwrite locked local memories or newer unlocked records. |
| Malicious project or generic ZIP | Path traversal, absolute paths, symlinks, ZIP bombs, duplicate entries, malformed central directory, tampered manifest/checksums, huge file/memory counts, unknown future format, prompt-injection text in imported notes | Rust validates the entire central directory before reading payloads; rejects traversal/absolute/backslash/control paths, symlinks/special modes, encrypted entries, duplicates, >256 MB archive, >384 MB extracted total, >28 MB entry, >4,000 entries, >3,500 files, >100:1 compression ratio and package count caps; never extracts entries to disk; streams with CRC/size checks. SecretVault packages verify the manifest and SHA-256 for every listed file and reject extra/unlisted files, bad IDs/relationships/preferences, malformed JSON and future format versions. Imports run in one SQLite transaction and clean newly written `.sv` blobs on rollback/cancel; conflicts require separate-copy semantics (`copy`) or refusal (`cancel`), never silent merge/overwrite. Imported text is data only and is never executed or interpreted as instructions; unsupported files are preserved as encrypted attachments. |
| Log/audit leakage | Reads logs/audit DB or exported package | No memory contents, query text or token secrets written to audit/logs; detail encrypted; UI discloses content-free logging; connection-test tokens are validated against control characters/length and never logged; token prefixes may appear in UI/audit metadata, never full secrets; project ZIP exports are unencrypted and exclude tokens, keys, keystore and other projects, with an explicit UI privacy warning before saving |

## Cryptography

- Master key: 32 random bytes, provided on Android by `VaultKeys` and wrapped with AES-GCM under a non-exportable AndroidKeyStore key; only wrapped bytes stored in app-private preferences. Unwrap fails closed without generating a replacement Keystore key. No plaintext recovery preference fallback exists; legacy recovery/sync preference files are cleared synchronously on key creation, unwrap, reset and wipe.
- Subkeys: HKDF-SHA256 with domain-separated info strings for field encryption, blind indexes and content-hash dedup.
- Field encryption: XChaCha20-Poly1305 with a fresh random 192-bit nonce per value; storage envelope base64-encoded.
- Blind indexes: HMAC-SHA256(keyed) over normalized tokens; raw tokens are not stored.
- Duplicate detection: HMAC-SHA256 content hash keyed by the vault dedup key.
- Backups: passphrase-derived key with Argon2id; envelope sealed with XChaCha20-Poly1305 (and AES-GCM envelope support); wrong passphrase fails authentication; restore/merge refuses to overwrite locked local memories.
- MCP tokens: `sv_` + random 256-bit tokens; only SHA-256 hash + non-secret prefix stored; secrets are shown once and cleared from UI state/clipboard on dismissal/disposal. Rotation atomically replaces hash/prefix, reactivates, clears last-used and preserves expiry unless overridden; revocation, bulk revocation and permanent deletion invalidate immediately; deletion also removes related rate-limit buckets. Tokens authenticate only the local MCP bearer API and never unlock the vault. Audit/log output never contains full secrets.

## Token scopes & policy

Allowed scopes: `memory:read`, `memory:write`, `memory:delete`, `memory:read:sensitive`. The legacy `sync` scope is rejected; there is no sync engine or remote auth.

- Locked memories are excluded from MCP read/search/graph/context/resources/prompts and denied for update/delete/merge/restore; relationship and summary metadata is filtered so protected memory IDs/titles do not leak.
- Sensitive memories require `memory:read:sensitive` for read/write interactions allowed by policy. A client without that scope cannot update, delete or downgrade sensitive memories.
- `memory:delete` requires `confirm=true`; deletion is soft-delete.
- `resources/templates/list` and `prompts/list` require `memory:read`.
- Per-client rate limits apply (120 requests/minute per token; 60 failed auth attempts/minute per peer with `429` + `Retry-After`); audit records action/actor/resource without content.
- Permissions changes, rotates, revocations and deletions are audited without secret material.

## Knowledge graph isolation

- `graph` requires explicit `scope=project` + a project identifier, or `scope=global`. Missing/unknown scopes and unknown project IDs return validation errors — never another project's data or a silent global fallback.
- Project graphs filter memories by `project_id` in SQL and validate project existence even when the project is empty.
- Locked and sensitive memories are excluded unless explicitly requested (`include_locked=false`, `include_sensitive=false` from the Android UI); relationship/entity metadata derived from excluded memories is filtered too.
- The UI keeps project and global graph routes separate (`project_graph/{id}` vs the Graph tab) and requires an explicit action to open the optional global overview from a project graph.
- Schema v4 added `relationships.project_id`; schema v5 adds SQLite triggers that enforce relationship endpoint/project boundaries on insert/update, delete relationships that would cross projects when a memory moves or is purged, remove project-scoped graph preferences and relationships on project deletion, and validate graph-preference scopes. New explicit cross-project relationships are rejected, inferred relationships skip cross-boundaries, moving a memory deletes relationships that would cross projects, and backup import restores only same-project links. Deleting a project clears relationship scope and removes its stored graph preferences while leaving memories/attachments unassigned; graph preference JSON is validated in Rust and stored encrypted (colors, enums, numeric ranges, node types).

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
- Cache is only for explicit temporary exports/imports/attachments and can be cleared in Storage management. Startup cleanup removes expired exported cache files after 24 hours plus stale `import_`/`attach_`/`backup_`/`package_`/`export_`/`cancel_` temp files; imports delete temp files immediately on success/finally. Import/export cancellation markers are checked between bounded Rust steps; cancelled/error imports roll back and remove newly written encrypted attachments, cancelled/error exports remove their temporary ZIP, and `Vault::open` removes unreferenced orphan `.sv` blobs after interrupted processes.
- Storage management never silently deletes user data: temporary cache cleanup is visually and dialog-wise separated from vault deletion; deleting a stored file removes its DB metadata transactionally before removing the encrypted blob; permanent memory purge rejects active memories and only purges trashed records and their attachments; emptying trash requires acknowledgement; deleting all app data is a separate destructive action with explicit acknowledgement that stops the MCP service, calls `account.wipe`, closes native handles, deletes vault/cache storage, clears settings prefs and removes the Keystore-wrapped key. Project deletion removes only the project, its graph links/preferences and scope, preserving memories/attachments as unassigned items.
- `FileProvider` exposes only `cache-path` `exported/` for explicit export/share; vault database and app files are never shared through it. No exports happen automatically.
- Lock state is native-backed: `VaultRepository` initializes its locked UI state from `NativeBridge.nativeIsOpen()` rather than a Kotlin-only flag. Locking clears the UI Rust handle and in-memory key/cache material; a separate foreground-service handle remains until the service is stopped, by design.
- Main activity enables `FLAG_SECURE` so screenshots/recent-app previews do not expose vault content.
- Wipe stops the background service, deletes secrets/data (vault data, attachments, tokens, audit), clears cache/exports/staging and service/settings preferences, deletes the Keystore-wrapped key and alias, and resets in-memory lock state. Service teardown avoids recreating cleared preferences after the wrapping key is gone.
- `android:allowBackup="false"`, `fullBackupContent="false"` and `data_extraction_rules.xml` exclude all domains from cloud backup and device transfer.

## Dependencies & repository hygiene

- Resolved Rust lockfile and declared Android Maven dependencies were queried against OSV on 2026-12-23: no known advisories after upgrading to `rusqlite` 0.41.1 / `libsqlite3-sys` 0.39.1 (bundled SQLite 3.54.1), which addresses RUSTSEC-2026-0459. The restored `zip` 9.10.0, `flate2` 1.1.11, `zlib-rs` 0.6.10, `miniz_oxide` 0.9.1, `simd-adler32` 0.3.10 and `adler2` 2.0.1 crates were also queried with no known advisories at that time.
- No API keys, passwords, webhook URLs, private keys or GitHub tokens are committed in source or docs.
- Obsolete Cloudflare code/config, internal research/report/evidence material, project-local design/agent tooling, Starter Vault assets, legacy starter notes/scripts, the launcher icon preview bitmap and obsolete site artifacts were removed from the maintained repository and release assets. All commits were rewritten to purge those paths from Git history before the private force-push; preserve any personal copies outside the repository. `.gitignore` excludes private documents, research, notes, reports, screenshots, vault databases/backups, key/certificate files and image/media artifacts.
- Local delivery credentials/PATs should be rotated if they were ever held outside a credential manager; never commit them.
- The Android app has no analytics, crash reporting or telemetry libraries.

## Verification

- Rust unit/integration tests (30 integration tests plus 13 unit tests) cover encrypted-at-rest plaintext scans (including WAL), wrong-key isolation, MCP scope/locked/sensitive enforcement, audit content exclusion, HTTP auth/Host/Origin/port/duplicate-header hardening, rate limits, backup KDF bounds, token lifecycle (create/expiry metadata/rotate/revoke/revoke-all/delete/audit redaction), the local loopback probe, isolated project/global graph behavior (including empty/deleted/unknown projects, locked/sensitive exclusion, dense-graph truncation and preference validation), cross-project relationship boundaries, SQLite schema v5 trigger enforcement, storage statistics/inventory, individual attachment deletion, trash restore/purge and active-memory purge rejection, project deletion summary, backup attachment preservation on project delete, full account wipe cleanup, full package roundtrip, generic ZIP import, malicious ZIP rejection, future-version/tampered-checksum rejection, cancellation/retry atomicity/recovery cleanup, and minimal/empty package edge cases.
- `cargo fmt --check`, `cargo clippy --workspace --all-targets --offline -- -D warnings`, `cargo test --release --workspace --offline` (13 unit + 30 integration), JNI rebuild and the Android release build pass in this environment. Device-level package picker/save, graph gestures and storage/token UI interactions remain unverified (no Android device/display here).
- Secret/private-material scans over tracked files, Git history and release assets are performed before release; `/dist/` and build outputs are ignored by Git.
- Device-level verification checklist is in `docs/ANDROID_BACKGROUND_SERVICE.md`; it remains pending because no Android device is available in this environment.
