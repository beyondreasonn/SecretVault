# SecretVault v0.1.0 — Technical Report (Phone-Only Overhaul)

## 1. Purpose and constraints

This overhaul continues SecretVault v0.1.0 as a free, lightweight, Rust-dominant, phone-hosted Android Second Brain. Package remains `com.secretvault.app`, version `0.1.0`, versionCode `1`. No paid APIs/subscriptions/hosting, cloud gateways, remote MCP hosting, mandatory remote auth or automatic cloud sync are permitted: the phone itself hosts the MCP service, defaulting to loopback, with optional gated private-LAN access only.

The original research paper (`docs/RESEARCH_PAPER.pdf`) is unchanged (SHA-256 `42c21a2c36db9e7e52b4a96a669ba08ef9881aaabce534e6139b6a50c46501c0`); this report documents the engineering overhaul around it.

## 2. Architecture and Rust/Kotlin boundary

- **Rust (`secretvault-core`)** owns MCP JSON-RPC tools/resources/prompts, retrieval/graph, SQLite schema/migrations, crypto, permissions/tokens/rate limits, starter ZIP inspection/import, backups, validation and the local HTTP server.
- **Kotlin/Compose** is limited to UI/navigation, foreground service/lifecycle, notifications, runtime permissions, AndroidKeystore key wrapping, file picker/share/FileProvider and JNI bridging.
- **JNI chosen over UniFFI:** the existing single JSON dispatcher and a small six-function JNI surface keep APK/runtime overhead lower than generating UniFFI bindings.
- **Phone-only cleanup:** removed Cloudflare Worker code, remote MCP/OAuth gateway, cloud sync engine (`sync.rs`, `vault_sync.rs`), sync scope, sync outbox and sync UI. Schema is now version 2 with encrypted `folder_enc` and legacy `sync_outbox` dropped.
- **Starter import:** strict Rust `starter.rs` validates manifest/checksums and archive safety before/inside one SQLite transaction; `StarterImportPanel` supports file picker and bundled ZIP with preview before import.

## 3. Background MCP service

`McpService` is an Android foreground service with a low-importance notification and **Open SecretVault** / **Stop service** actions. It owns a dedicated Rust `SERVICE_HANDLE` separate from the UI `HANDLE`, so locking/closing the UI does not kill the MCP server. `McpServiceController` tracks state/error honestly; `BootReceiver` supports opt-in `BOOT_COMPLETED` recovery only when enabled and the Keystore-wrapped key exists. The UI and docs state honestly that Android/OEM battery policies can still stop the service and no 24/7 guarantee is made.

MCP HTTP hardening: bounded 4-worker queue (capacity 16), loopback default, optional explicit LAN binding to `0.0.0.0` that rejects non-private peers and mismatched Host/Origin while still requiring bearer authentication. No cloud tunnel/gateway is provided.

## 4. MCP compatibility and security

- Supports initialize/ping, tools, resources, resource templates and prompts over stdio and local Streamable HTTP; bearer token auth; scoped tools; revocation/rate limits.
- Locked memories are denied everywhere for AI; sensitive memories require `memory:read:sensitive`; deletes require `memory:delete` + confirm; AI-created notes default to `needs_review`; strict argument validation.
- Audit log records actor/action/resource without memory content or query text.
- Field encryption (XChaCha20-Poly1305), HKDF subkeys, keyed blind indexes, Argon2id backups, Keystore-wrapped master key on Android.
- Starter ZIP validation rejects traversal/absolute paths, backslashes, forbidden chars, hidden/padded segments, duplicates, symlinks, encrypted entries, compression bombs/oversize, unsupported compression, missing/extra/undeclared files, bad manifest/checksums, non-UTF-8/empty Markdown, folder mismatches and mismatched preview vault id. Import is atomic and skips identical existing content.
- Security scan: no secrets/tokens/webhook URLs/private keys found in tracked source/docs; obsolete `cloudflare/` removed while preserving a local copy outside the repo. `cargo audit` was unavailable offline; dependencies are minimal/pinned in `Cargo.lock`. Rotate any GitHub PAT used outside a credential store.

## 5. UI/UX redesign and skills

Deep near-black surfaces, rich violet accents, muted purple supporting colors, compact 14 dp cards, restrained typography/spacing tokens (`SvSpacing`, `SvRadius`, `SvDesign`) and no glows/blurs/emoji icons. Motion is adapted from the Motion repo into `Motion.kt` (spring press feedback, reduced-motion support). 17 screens implemented:

Onboarding, Home dashboard (quick capture, recent memories, important projects, search, MCP status), Knowledge vault, Memory browser, Memory details, Search, Projects, Project details, Knowledge graph, Document viewer, MCP connections, Connected clients, Permissions, Synchronization, Security settings, Storage management, Account settings.

Four repos were inspected/installed project-locally under `.opencode/skills/` with licenses (Magic UI `28abf27`, Motion `95c12c6` adapted as `motion-compose`, shadcn/ui `b37b8de`, UI/UX Pro Max `8b5fb8c`); see `DEVELOPMENT_SKILLS.md`. Skills are not included in the APK.

## 6. Bugs fixed during overhaul

- Fixed MCP resources plural resource URI mismatch (kept legacy read alias).
- Fixed search recency-window caps hiding older memories and stale cache after update.
- Fixed HTTP server mutex ordering deadlock surfaced during service hardening.
- Removed unavailable sync APIs/token helpers and obsolete screens/copy (Cloudflare/LockScreen/FilesScreen/Cloud sync) so UI and Rust agree.
- Fixed starter categories preview incorrectly counting `_Templates` as a 12th content category.
- Fixed Android compile issues (missing lazy `items` import, removed stale routes/imports).

## 7. Verification and benchmarks

- Rust: `cargo test --workspace --offline` passes unit + integration tests (including new starter/security/folder/schema/sync-removal tests). `cargo fmt --check` and `cargo clippy` run before release (see final delivery notes).
- Benchmarks rerun on the current build for 250/1,000/5,000/10,000 memories; raw JSON in `docs/evidence/bench-*.json` and summary in `docs/PERFORMANCE.md`. Host container release numbers: 10,000 memories — capture avg 41.33 ms, search p50 keyword 46.98 ms / semantic 28.79 ms / hybrid 31.29 ms, DB 139.75 MB, peak host RSS 69.6 MB.
- Android release APK built successfully (arm64-v8a JNI `.so` includes the six NativeBridge symbols including service start/status/stop).
- Starter vault: 33 notes (21 across exact 11 categories + 12 templates), deterministic ZIP SHA-256 `0a9349445b939026dda9e89aed273fc2e2a9d5eb9f33570cccc31020ae0e9b9f`.

## 8. Honest limitations (not verified on device)

This environment is an aarch64 mobile-hardware container with **no Android device, emulator, KVM, adb device or display**. Therefore:

- No actual rendered UI screenshots or visual device QA; visual polish is source/compile verified only.
- Foreground service lifecycle, notification actions, boot recovery, runtime notification permission, file picker/share and AndroidKeystore/JNI on-device behavior were not runtime tested.
- Battery use and real-device RAM/CPU/startup/thermal performance were not measured; benchmark numbers are host-only.
- **GitHub Pages is not live:** the account is on GitHub Free and the private `beyondreasonn/SecretVault` repository does not support Pages (API returns HTTP 422: "Your current plan does not support GitHub Pages for this repository"). A separate public site repository `beyondreasonn/SecretVault-site` was created to satisfy the "separate site" requirement, but the available fine-grained token was scoped only to `SecretVault`, so it could neither push site content/enable Pages nor delete the newly created empty repo (403). No Pages URL is claimed. The finished static site source is preserved at `/root/projects/SecretVault-site/` (also staged from `/tmp/opencode/secretvault-site`) for the owner to publish or remove the empty repo.
- **Private release updated and verified:** `v0.1.0` assets were re-uploaded and downloaded back with matching SHA-256 (APK `b192c09ebda9ea0c477a015a86a78f5e93a05c91aa9a471de9573d6edd7bc841`, starter ZIP `0a9349445b939026dda9e89aed273fc2e2a9d5eb9f33570cccc31020ae0e9b9f`, source tarball and paper checksums in `SHA256SUMS.txt`). The release remains private.
- **Discord report delivery** is recorded in the final chat response with its verified message id/status; no webhook URL is stored in the repository or docs.
