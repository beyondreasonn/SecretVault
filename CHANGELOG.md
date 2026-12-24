# Changelog

All notable changes to SecretVault. Version stays **0.1.0** (`versionCode 1`) for this overhaul.

## v0.1.0 — streaming storage, Rust graph v6, privacy & progress (current)

### Added

- **Unlimited streaming attachments and backups:** new Rust chunked `SVC1` format (1 MiB chunks, XChaCha20-Poly1305 per chunk, AAD binding domain/file chunk size/index/final flag/plain length) streams attachments without loading whole files into memory; legacy whole-buffer attachments still decrypt. Android attachment staging copies in 64 KiB chunks with no arbitrary byte cap. Backup file export uses streaming `SVK2` frames (`secretvault-stream-backup-v1`) with optional `SVB2` Argon2id + chunked XChaCha20-Poly1305 envelope (`secretvault-backup-stream-v1`); import streams records/attachment chunks in one transaction with rollback and temp-blob cleanup. Legacy JSON (`secretvault-export-v1`) and JSON-string (`secretvault-backup-v1`) backups remain supported.
- **No arbitrary app-level storage limits:** removed upload/file/memory/vault-size caps, archive/entry-count/archive-size limits, package ID/memory/attachment/relationship/version/override/link caps and MCP tool-output truncation. Rust ZIP scanning validates paths, duplicates, symlinks/special modes, encryption, directory rules, CRC and sizes while streaming each entry; only disk capacity, ZIP format constraints and platform storage limits apply. Text/PDF/DOCX/generic preview extraction keeps intentional 8 MiB preview-only bounds while always preserving the complete original as an encrypted attachment.
- **Rust graph layout persistence (schema v6):** additive `graph_layout` table keyed by scope and layout, with project-delete trigger cleanup. Organic deterministic golden-spiral placement with hash jitter, spatial-grid Force approximation, radial/hierarchical/cluster layouts, degree/LOD metadata (`degree`, `lod`), `layout_ms` and `positions_persisted`. Saved node coordinates pin existing nodes during recomputation and avoid jumps; full saved layouts skip force recomputation. No default graph node cap; optional caller `max_nodes` still honoured when positive. `graph`, `project.context` and `relationships.find` default `include_locked=false`; graph requests also default `include_sensitive=false`.
- **Rust progress, cancellation and duplicate prevention:** per-vault `OperationRegistry`/`OperationGuard` with stable operation IDs, stages, counts/bytes/percent, `operation.status`, `operation.list` and `operation.cancel`; duplicate running IDs fail with `duplicate_operation`; invalid IDs are rejected (`1–128` letters/digits/`-`/`_`); finished history retains 64 entries. Cancellation is checked before atomic commits and `set_cancellable(false)` closes the commit-cancel window with an honest conflict message. Dropping unfinished work marks it interrupted. Legacy cancel-file markers remain supported.
- **Paginated Rust/Android lists:** `SearchQuery.offset`, `list_documents_page`, `list_attachments_page`, `list_deleted_memories_page`, `list_audit_page`, and `project.context` offset support. Android uses 100-item pages for memories/documents/review, 50 for search/storage/audit/project context with explicit **Load more** controls, keyed `LazyColumn` lists, and offset-preserving context loading.
- **MCP-focused privacy mode and hidden connection details:** persisted `privacyMode` defaults on and now hides only private MCP-side connection data: endpoint, port, setup snippets, flow diagram and connection-test details render as `[HIDDEN]` with a dedicated session-only **Reveal endpoint**/**Hide endpoint** control (reset on stop) and **Copy endpoint**; **Connected clients** masks the endpoint while privacy is on. Normal vault content, filenames, previews, search queries/results, document text, graph labels and editable fields are no longer masked. Token/recovery secrets keep dedicated reveal controls; sensitive copies set Android's `IS_SENSITIVE` clipboard extra. `McpService` notifications hide endpoint/host/port/tokens (`Endpoint hidden · loopback only` or `private LAN mode`), use private visibility, silent low-importance channel and no badge; startup text contains no connection details. `FLAG_SECURE` remains enabled. The toggle is in **Account settings → Feedback & accessibility**.
- **Mobile AI compatibility research:** verified from official Anthropic/OpenAI documentation that custom Claude connectors are cloud-brokered across web/desktop/Cowork/mobile and require public HTTPS port 443 (or Enterprise MCP tunnel); OpenAI custom MCP/plugins for ChatGPT web are remote and official mobile support is web-only/not direct; local Codex/Claude Code clients work over loopback or private-LAN mode. Documented practical free alternatives (manual share/copy/import-export, on-device terminal MCP clients, private-Wi-Fi desktop/CLI clients) and rejected unsafe public tunnels.

### Changed

- **Streaming project packages:** project export streams SQLite JSON records and encrypted attachment bytes directly into the ZIP; import/preview stream JSON arrays with custom serde seed/visitor and validate IDs/counts/folders without materialising full arrays. Validation stores only ID sets/counts/folders. Package validation/preview remains an untrusted-input boundary with no arbitrary archive/count caps; safe IDs are no longer length-capped.
- **Android UI:** Security/Storage and Project details converted to keyed lazy lists with merge/collapsible context; list pagination added across memories, search, documents, review, audit, storage, trash and project context; deletion operations wired to Rust progress/cancel cards; backup export/import staging uses unbounded 64 KiB streaming, unique operation IDs, polling/cancel and temp cleanup. Total tag/title/filename truncation removed. Backup screen uses **Backup & restore**, **Export plain backup**, **Export encrypted backup**, **Include attachment bytes**, a **Large backups & safe cancellation** card and clear blank-passphrase warning.
- **Schema version 6:** additive graph-layout persistence migration preserves existing user data; v5 SQLite boundary triggers and project/graph cleanup remain enforced. `SCHEMA_VERSION = 6`.
- **Rust defaults and list APIs:** search/documents/attachments/deleted/audit/project-context paging; audit list default limit `0`; HTTP request-body 1 MiB cap removed while protocol/header/runtime bounds remain; operation/attachment/backup/package/MCP paths moved behind Rust ownership.
- **Documentation refreshed:** architecture, security, design system, user guide, package format, performance (host-only 1,200-memory snapshot), release guide, background service, AI/MCP setup, attributions and changelog updated for schema v6, streaming formats, privacy/progress/hidden endpoint, verified mobile AI limits/sources and exact asset sizes.

### Fixed

- **Graph crash after importing a user-authored package:** project and entity graph node IDs now share one collision-safe namespace with memory IDs. Colliding project IDs get a stable suffix (`project:<id>`, then `#2`, …), entity IDs are similarly reserved, and `belongs_to` edges target the resolved project node ID. This prevents duplicate node IDs and `graph_layout` primary-key collisions when a package legitimately reuses IDs; covered by the new `imported_package_colliding_ids_open_graph_with_unique_nodes` integration test.
- **Graph hardening and layout performance:** persisted `graph_layout` coordinates are validated for finiteness and range before reuse; `GraphScreen` validates stored enum/color/range preferences, deduplicates nodes/edges, skips non-finite coordinates, coerces negative totals and namespaces `LazyColumn` keys (`graph:canvas`, `graph:selected`, `graph:memory:<id>`). `layout_force` now inspects only nearby spatial-grid cells instead of scanning every grid cell per node and iteration.
- **JNI/Kotlin crash containment:** the Android release profile builds with `panic = "unwind"`; all JNI entrypoints wrap execution in `catch_unwind` and return structured `internal_error` JSON instead of aborting, clear pending Java exceptions after failed JNI string conversion, and recover poisoned handles. Kotlin `NativeBridge` returns nullable strings and `VaultRepository.parseEnvelope` surfaces malformed/native error envelopes as API errors instead of crashing; `McpService`/`McpServiceController` handle null JNI responses. Added a JNI unit test that verifies panic containment.

### Verification notes (current)

- `cargo fmt --check`, `cargo clippy --release --workspace --all-targets --offline -- -D warnings`, and `cargo test --release --workspace --offline -- --test-threads=1` cover **14 core unit + 39 integration + 1 JNI unit tests**. Coverage includes schema v5 boundary triggers and v6 additive migration, streaming large attachments/backups/rollback, MCP >1 MiB output/body, operation registry/progress/cancel/commit-conflict, long fields without arbitrary truncation, paged offsets, project package streaming/cancel, graph scale/layout/persistence/low overlap, colliding-ID imported-package graph recovery, JNI panic containment, deletion operations and locked/sensitive read defaults.
- Host benchmark (`rust/target/release/secretvault benchmark --count 1200 --queries 60`, aarch64 Linux host container, **not a phone**) recorded in [docs/PERFORMANCE.md]: 1,200 memories, project graph 301 nodes/1,194 edges p50 17.42 ms / p95 20.50 ms, global graph 1,204 nodes/4,776 edges p50 54.20 ms / p95 75.37 ms, capture p50 17.33 ms / p95 35.75 ms, peak RSS 40,356 KB, 26 MiB streaming attachment add/export and encrypted backup export/import succeeded. Shared-host run-to-run noise applies; no phone or A/B claim is made.
- Android `:app:compileReleaseKotlin` and `:app:assembleRelease` succeed; JNI `.so`, APK resources, manifest and checksums are inspected after assembly. No Android device/emulator/display is available here, so rendered UI, touch/gesture interaction, larger screen matrix, low-RAM behavior, notifications, Keystore/JNI on-device flows, system pickers, share sheet, battery and device performance remain unverified.

## v0.1.0 — storage, graph, icon & privacy polish (previous pass)

- Unified three-facet gem/keyhole launcher/notification/in-app identity; removed old constellation artwork, launcher preview and all sound effects.
- Safe project deletion with summary and schema v5 SQLite triggers; storage stats/inventory, individual attachment deletion, trash restore/purge/empty-trash and acknowledged full wipe.
- Redesigned graph canvas and per-project/global encrypted preferences; custom icon/token/package lifecycle from earlier passes retained.
- Verification for that pass: 13 unit + 30 integration tests, host benchmark (`--count 600 --queries 60`) and Android release build.

## v0.1.0 — Rust packages, token lifecycle & graph customization (earlier pass)

- Added Rust-owned portable project ZIP export/import (format v1), generic ZIP ingestion, untrusted-archive validation, rollback/cancel and generic Markdown/wiki link graph generation.
- Added schema v4 `relationships.project_id` isolation and encrypted per-project/global graph preferences.
- Added full MCP token lifecycle: expiry, one-time secret display, rotation, individual/bulk revocation, permanent deletion and content-free audit.
- Verification for that pass: 12 unit + 28 integration tests, host benchmark and Android release build.

## v0.1.0 — baseline phone-only quality overhaul (earlier pass)

### Changed

- **Rust-dominant core:** encryption, SQLite/schema, validation, search/retrieval, project/global knowledge graphs, relationships, backups, MCP protocol/authorization, HTTP, audit and service handles live in Rust. Kotlin/Compose is limited to UI, navigation/lifecycle, Android APIs and a thin JSON-over-JNI bridge.
- **Per-project isolated graphs:** explicit project scope validates project existence and filters in SQL; global scope is an explicit overview. Locked/sensitive records excluded by default.
- **Phone-only architecture:** removed Cloudflare Worker, remote MCP gateway, cloud sync and starter vault code/assets; data moves only through manual encrypted backups and packages.
- **Background MCP service:** foreground service with own Rust handle, notification actions, optional boot recovery, explicit notification permission flow, loopback default and private-LAN opt-in safeguards.
- **MCP HTTP hardening:** bounded 4-worker pool/queue 16, strict methods/targets/headers/Host/Origin/port/content-type checks, protocol and header bounds, duplicate security-header rejection, bearer auth, failed-auth and per-token rate limits, private-LAN gating.
- **MCP Connections hub:** live status, data flow, settings, authorize client, supported-client matrix, setup snippets, Rust connection tester, warnings, troubleshooting and honest background limits. Endpoint/snippets are now masked by default in the current pass.
- **Security hardening:** locked/sensitive enforcement across MCP read/update/delete/merge/restore/relationships/context/resources/prompts; Keystore-only key unwrap with no plaintext recovery fallback; `allowBackup=false`/data-extraction exclusions; `FileProvider` limited to `cache/exported/`; stale cache/temp/orphan cleanup; full wipe clears vault/cache/service/settings/Keystore state.
- **Search/storage indexes and aggregate UI lists:** lightweight candidate scans, on-demand body decryption, derived-doc cache invalidated on updates, folder/document aggregation in Rust.
- **Dependencies:** `rusqlite` 0.41.1 / bundled `libsqlite3-sys` 0.39.1 (SQLite 3.54.1) for RUSTSEC-2026-0459; `zip` 9.10.0 and `flate2` 1.11.11 with `zlib-rs` backend for Rust-owned packages; removed unused AndroidX libraries; R8 minification/resource shrinking.
- **17-screen cosmic-violet UI:** unified gem/keyhole identity, Outfit typography, 101 Material Symbols Rounded vectors, Canvas illustrations, responsive layouts, reduced-motion support, optional haptics and no sound cues.
- **Repository hygiene:** removed internal research/report material, project-local design/agent tooling, obsolete site files and Starter Vault assets from the maintained repository and release assets; history rewritten to purge private/legacy paths before the private force-push; `.gitignore` excludes private documents, databases, keys and media artifacts.

### Fixed

- MCP resources advertise readable `secretvault://collections/decision`.
- Removed obsolete recency-window search caps; cached derived documents invalidate on update.
- Removed stale sync/cloud copy; wired utility routes; fixed folder filter state and foreground-service startup/teardown race.
- Clarified debug-key preview signing, backup/privacy copy and locked-record behavior.

### Verification notes (baseline pass)

- Rust formatting/clippy, release tests, JNI rebuild and Android release build passed in this environment; host benchmark is container-only evidence, not a phone measurement.
- No Android device/emulator/display was available, so rendered screenshots, touch/gestures, device notifications, Keystore/JNI runtime, pickers, share sheet, battery and device performance remain pending real-device verification.
