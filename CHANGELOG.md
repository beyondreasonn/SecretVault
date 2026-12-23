# Changelog

All notable changes to SecretVault. Version stays **0.1.0** (`versionCode 1`) for this overhaul.

## v0.1.0 — phone-only overhaul

### Changed

- **Phone-only architecture:** removed the Cloudflare Worker, remote MCP gateway, cloud sync engine, sync scopes, outbox and remote auth surface. Data moves only through manual encrypted backups or validated Starter Vault ZIP import.
- **Rust-dominant core:** folder paths are persisted as encrypted `folder_enc` (schema version 2), with validation, filtering and export/import support.
- **Background MCP service:** added an Android foreground service (`McpService`) with notification Open/Stop actions, optional boot recovery, notification permission flow and a dedicated JNI service handle independent of the UI handle. Loopback remains the default; optional private-LAN mode rejects non-private peers and mismatched Host/Origin.
- **MCP HTTP hardening:** bounded 4-worker queue with capacity 16; strict request-target and header validation; duplicate security-header rejection; mandatory Host with exact listen-port check; exact Origin authority and port validation; mandatory `application/json` Content-Type on POST; case-insensitive Bearer parsing; enforced unauthenticated 60/min rate limit with `429` + `Retry-After`; authenticated per-token 120/min limit; body limits; bearer authentication; private-LAN gating.
- **MCP Connections hub:** replaced the old MCP screen with a setup-focused **MCP Connections** screen showing live service status, data-flow diagram, server settings, authorization scopes, supported-client matrix, copyable Claude Code / JSON / Codex snippets, a Rust connection tester (`mcp.probe`), security warnings, troubleshooting and honest background-service limits.
- **AI client guide:** added [docs/AI_AGENT_SETUP.md](docs/AI_AGENT_SETUP.md) with verified client/platform compatibility, transport requirements, mobile/cloud limitations, official source links and step-by-step setup for Claude Code, OpenAI Codex CLI/ChatGPT desktop, generic Streamable HTTP clients and troubleshooting.
- **Security hardening:** strict locked/sensitive enforcement across all AI read/update/delete/merge/restore, relationship, project-context, resource and prompt paths; monotonic backup KDF-parameter bounds; backups cap and validate record counts/IDs/relationships; FileProvider restricted to explicit cache exports; streamed size bounds on starter/import/attachment/backup reads; cache/staging cleanup; complete wipe clears vault, cache, service prefs, settings and Keystore key; Keystore-only key unwrap with no plaintext recovery fallback; security-critical prefs cleared synchronously.
- **Search and storage performance:** lightweight memory candidate scan that skips encrypted bodies until needed; body-load stop after requested offset+limit; folder-only views avoid decrypting tags; added project/layer and filter indexes; feature-cache hash no longer depends on ciphertext length.
- **Dependencies:** upgraded bundled SQLite adapter to `rusqlite` 0.41.x / `libsqlite3-sys` 0.39.1 to pick up the patched SQLite release for RUSTSEC-2026-0459; removed unused AndroidX DataStore/DocumentFile/ViewModel/tooling-preview dependencies; enabled release minification and resource shrinking with explicit keep rules.
- **Secure Starter Vault import:** added a deterministic generator (33 notes: 11 categories + 12 templates), bundled ZIP, strict Rust inspector and atomic Rust importer with checksum/manifest validation, path traversal/symlink/duplicate/encryption/bomb/oversize rejection and duplicate-content skipping.
- **17-screen UI:** Onboarding, Home dashboard, Knowledge vault, Memories, Memory details, Search, Projects, Project details, Knowledge graph, Document viewer, MCP Connections, Connected clients, Permissions, Synchronization, Security settings, Storage management, Account settings. Utility routes cover Quick capture, Backup & restore, Review, Document library and About.
- **Cosmic-violet visual redesign:** rebuilt all screens with near-black/violet radial backgrounds, static star dust, original Canvas illustrations (gem wordmark, aurora mountains, rocket, shield, local transfer, crown, real storage ring), rounded glass cards/rows, pill buttons/chips, colorful icon tiles, bottom Home/Vault/Capture/Graph/Account navigation with a glowing central Capture FAB, Account community promo card with **Join Our Discord** gradient pill (`discord.gg/csnXKkxdt`), and brand promise strip. Sync/storage/progress copy remains truthful to local-only functionality with no fake quotas or cloud claims.
- **Typography & icons:** bundled Outfit static subsets (SIL OFL 1.1, license in `docs/licenses/OFL-Outfit.txt`) and 101 Material Symbols Rounded vector drawables (Apache-2.0, ~404 KB), addressed through `SvIcons`/`SvIcon`; removed the direct `material-icons-core` dependency from the app module (Material 3 still brings it transitively for its own components).
- **Design system:** documented tokens (`Theme.kt`), shared components (`Components.kt`), illustrations (`Illustrations.kt`), reduced-motion support/spring press feedback and 48 dp touch targets in [docs/DESIGN_SYSTEM.md](docs/DESIGN_SYSTEM.md); asset/reference licenses are recorded in [docs/ATTRIBUTIONS.md](docs/ATTRIBUTIONS.md).
- **Rust UI aggregate queries:** added `folders.list` (real encrypted folder counts) and `documents.list` (server-side document filtering) so Knowledge Vault and Document Viewer no longer fetch/decrypt up to 500 full memories over JNI; added `ui_overview` timings to the CLI benchmark and moved storage temp-cache measurement/deletion off the UI thread.
- **Repository hygiene:** removed internal research/report/evidence material, project-local agent/design tooling and obsolete site files from the maintained repository and release assets; history was rewritten before publishing the cleaned private repository.

### Fixed

- MCP resources advertise readable `secretvault://collections/decision` (legacy plural accepted on read).
- Search scans beyond the previous recent-window caps and invalidates cached derived documents on update.
- Removed stale sync/cloud copy and obsolete screens from the Android app.
- Connected Document viewer and Synchronization to in-app navigation and added back navigation to utility screens (Backup, Review, Document library, Synchronization).
- Fixed a foreground-service teardown race that could leave a Rust MCP listener running after a stop request during startup.
- Clarified that the current release APK is signed with the Android debug key for engineering-preview sideloading.

### Verification notes

- `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (24 integration tests plus 12 unit tests), host benchmark runs and the Android debug/release builds passed in this environment.
- Host performance measurements and their limits are recorded in [docs/PERFORMANCE.md](docs/PERFORMANCE.md).
- No Android device/emulator/display is available here: rendered screenshots, notifications, Keystore/JNI on-device flows, file picker/share, battery and device performance were not physically verified.
