# Architecture

## Goals

1. **Phone-only and free:** the phone is the source of truth; no paid APIs, server account, cloud gateway, automatic sync or remote MCP hosting.
2. **Rust-dominant:** MCP protocol, business logic, retrieval/graph, SQLite, crypto/security, permissions, validation, import/export and the server runtime live in Rust. Kotlin/Compose handles only UI, navigation/lifecycle, foreground service, notifications, permissions, Keystore wrapping, file picker/share and a thin JNI bridge.
3. **Exclusive AI boundary:** MCP is the only external AI integration; no proprietary AI SDK is bundled.
4. **Defense in depth:** field encryption at rest, keyed blind indexes, scoped bearer tokens, rate limits, content-free audit logs and locked/sensitive-memory exclusion at every boundary.

## Rust workspace

`rust/crates/secretvault-core`:

| Module | Responsibility |
|---|---|
| `crypto.rs` | Master key handling, HKDF-SHA256 subkeys (encryption, blind index, content hash), XChaCha20-Poly1305 field encryption, HMAC blind tokens, Argon2id backup wrapping with bounded KDF parameters, AES-GCM envelope support for backups, constant-time compare |
| `db.rs` | SQLite schema/migrations (current schema version 5: v4 `relationships.project_id`, encrypted per-project/global `graph_preferences` table and relationship index plus v5 triggers enforcing relationship endpoint/project boundaries, project-delete cleanup and preference scopes), pragmas, search/filter indexes |
| `vault.rs` / `vault_memories.rs` | Vault open/lock, capture, list/get, update with revisions, version history, delete/restore, lock/unlock, processing hook, merge, folder validation, attachments export, summarized project deletion (graph links/preferences cleaned, memories/attachments preserved unassigned), wipe; locked/sensitive enforcement in restore/merge/AI paths |
| `vault_search.rs` | Keyword (blind tokens), semantic-style (hashed char/word n-gram cosine), hybrid rank fusion, filters (project/tag/kind/layer/folder/sensitivity), snippets, lightweight metadata candidate scan with on-demand body decryption, bounded derived-doc cache invalidated on update, real `folder_overview` counts and server-side `list_documents` |
| `processing.rs` | Deterministic local processing: decision extraction, duplicate content hash, entity extraction, inferred relationships |
| `graph.rs` | Scoped knowledge graph: explicit `scope=project` (requires and validates project existence, isolated to that project) or `scope=global` (explicit opt-in overview across projects); bulk SQL node/edge loading, honest truncation totals, bounded edges (`limit * 8`), project metadata loaded only for projects in scope; per-project/global encrypted graph preferences (validated layout, colors, labels, backgrounds, hidden types); cross-project relationship boundary enforcement; project context, memory sources and relationship lookup with locked/sensitive filtering |
| `mcp.rs` | MCP JSON-RPC handler: initialize, tools/list, tools/call, resources/list/templates/read, prompts/list/get; scope checks; locked denial; sensitive gating; locked/sensitive metadata filtering; input validation; audit |
| `vault_clients.rs` | Local MCP client tokens (prefix, SHA-256 hash at rest, scopes, expiry, created/last-used metadata), individual revocation, bulk revocation, permanent deletion with rate-limit cleanup, atomic secret rotation, rate limiting and content-free audit |
| `attachments.rs` | Attachment validation, encrypted storage, export, file/URI capture; safe deletion (DB metadata transaction first, then encrypted blob), storage stats (`storage.stats`), stored-file inventory (`storage.attachments`), trashed-memory inventory (`storage.deleted`), permanent purge (`storage.purge_memory`/`memories.purge` rejecting active memories) and empty-trash (`storage.purge_deleted`); strict backup record/ID/relationship caps and normalization; project-scoped relationships in backup export/import; reference-checked `.sv` orphan cleanup on vault open |
| `http.rs` | Phone-hosted Streamable HTTP MCP server: loopback default, bounded 4-worker queue (capacity 16), optional gated private-LAN binding, bearer auth, strict header/request-target/Host/Origin/port validation, mandatory JSON Content-Type, bounded body, unauthenticated and per-token rate limits; also hosts `probe_local_mcp` for the in-app connection tester |
| `packages.rs` | Rust-owned portable project packages: streaming safe ZIP scan (no disk extraction), manifest/checksum validation, project export with atomic verified temp file and cancellation/overwrite checks, SecretVault package import with conflict copy/cancel and transactional rollback/encrypted-blob cleanup, generic ZIP import with Markdown/TXT/PDF/DOCX/image handling, folder/link graph generation and unsupported-file preservation; format documented in `docs/PACKAGE_FORMAT.md` |
| `api.rs` | `dispatch(&Arc<Vault>, op, &args)` → `{ok:true,data}` / `{ok:false,error:{code,message}}` used by CLI, JNI and tests; exposes `folders.list`, `documents.list`, `mcp.probe`, scoped `graph`, `graph.preferences.get/save`, `project_package.inspect/export/import`, `clients.delete/revoke_all/rotate`, `projects.delete`, `storage.stats/attachments/deleted/purge_memory/purge_deleted`, `attachments.delete`, backups, `account.wipe` and dashboard/audit operations |

Other workspace crates:

- `rust/crates/secretvault-cli`: CLI (`init`, `capture`, `search`, `mcp-stdio`, `mcp-http`, export/import, clients, benchmark, …). The benchmark includes `ui_overview` and `graph` (project/global) timings.
- `rust/crates/secretvault-jni`: JNI facade exposing the UI handle (`nativeOpen`, `nativeCall`, `nativeClose`, `nativeIsOpen`, `nativeVersion`) plus the foreground-service handle (`nativeServiceStart`, `nativeServiceStatus`, `nativeServiceStop`). A dedicated `SERVICE_HANDLE` means closing/locking the Compose UI does not stop the background server. `nativeIsOpen` lets the repository initialize its locked state from the native handle instead of a disconnected Kotlin boolean.

### JNI vs UniFFI

JNI was kept instead of UniFFI. The Rust/Kotlin boundary is a small, stable JSON dispatcher mirrored by eight JNI functions; UniFFI would add generated bindings, extra runtime/prost/FFI surface and APK size without improving the security boundary. The existing design also keeps Rust ownership of the vault handle explicit (`HANDLE` for UI, `SERVICE_HANDLE` for the foreground service).

## Android layer

- `MainActivity.kt`: deterministic route and tab-stack navigation (tab destinations use `popUpTo(DASHBOARD)` so repeated Home/Vault/Graph switching cannot build stale or duplicate stacks), distinct `project_graph/{id}` route, saveable settings/pending intent state, bounded pending share text, share-sheet intent handling (text/URI), pending notification/deep-link route handling (`open_route=mcp` → MCP Connections), system font-scale support with a clamped large-text multiplier, and `FLAG_SECURE`.
- `McpService.kt`: foreground service that owns `SERVICE_HANDLE`, shows a low-importance notification with **Open SecretVault** and **Stop service** actions, updates running/error state in `McpServiceController`, and stops the Rust server on destroy.
- `McpServiceController.kt`: shared preferences/state controller for service enabled/running, port, LAN mode, boot recovery and last error; combines persisted state with live JNI status and exposes synchronous `reset()` for wipe.
- `BootReceiver.kt`: optional `BOOT_COMPLETED` recovery only when the user enabled **Resume after restart**, the service was enabled, and the Keystore-wrapped key is available.
- `core/NativeBridge.kt`: eight JNI external functions.
- `core/VaultKeys.kt`: generates a random 256-bit master key, wraps/unwraps it with an AndroidKeyStore AES-GCM key using synchronous writes/clears, fails closed if the Keystore key is missing, purges legacy prefs and resets keys on wipe.
- `data/VaultRepository.kt`: JSON dispatcher wrapper, bounded streamed copies for import/attachment/backup/project-package staging (25 MB attachments, 256 MB package archive, 120 MiB backup read), package `CreateDocument` save helper, cancel-marker helpers, stale cache cleanup (`package_`/`export_`/`cancel_` temp files), MCP service controls, `mcp.probe` wrapper, backup share/attachment export helpers and full wipe. Lock state initializes from `NativeBridge.nativeIsOpen()`.
- `ui/`: cosmic-violet Compose design system (`Theme.kt`, `Components.kt`, `Illustrations.kt`, `SvIcons.kt`, `Motion.kt`) and 17 screens, including the setup-focused **MCP Connections** hub, the token-lifecycle registry, project ZIP import preview/conflict handling and export save flow, a minimalist storage manager with file/trash deletion, and the redesigned scoped graph canvas. One unified three-facet gem/keyhole design drives the launcher adaptive foreground/background/monochrome layers, notification icon and Canvas `GemLogo`. There are no app sound effects; haptics are optional. Bundled presentation assets are limited to Outfit font subsets (`res/font/`), generated Material Symbols Rounded vector drawables (`res/drawable/ic_sv_*.xml`) and original launcher icon vectors.

### Why Kotlin remains thin

Crypto, storage, validation, authorization, MCP, graph scoping/preferences, search, backups, ZIP/package handling and HTTP stay in Rust. Kotlin only performs Android-platform work Rust cannot do cleanly through the existing JNI bridge: Compose UI, navigation/lifecycle, foreground service/notification, runtime permission request, Keystore wrapping, `ContentResolver` file picker/URI streaming and `FileProvider` sharing. `ActionRunner` handles only UI coroutine lifecycle (cancellation generations, loading/error state), not vault logic.

## 17 screens

1. Onboarding (create/unlock, recovery key display)
2. Home dashboard (quick capture, recent memories, important projects, search, AI/MCP status)
3. Knowledge Vault (folder overview from Rust, documents/search/global graph links)
4. Memory browser (folder/layer/query filters)
5. Memory details (read/edit/delete, folder, tags, lock, attachments)
6. Search (keyword/semantic/hybrid)
7. Projects (create, **Import ZIP** with validation/preview/naming/conflict notice, import summary)
8. Project details (includes **View graph** entry, **Export ZIP** privacy warning and save flow, acknowledged destructive delete explaining graph/memory consequences)
9. Knowledge graph — isolated **project graph** (`project_graph/{id}`) or explicit **global** overview (tab); redesigned canvas with spatial-grid Force, Hierarchy, Radial and Clusters layouts, pan/zoom, search/type filters, focus/related highlighting, selected-node card, in-canvas appearance dialog and per-project preferences
10. Document viewer (document list/detail, attachments)
11. **MCP Connections** (live service status, setup sections, port, LAN opt-in, boot recovery, scopes, supported clients, copyable Claude Code/JSON/Codex snippets, Rust connection tester, security warnings, troubleshooting, background limits)
12. Connected clients (token registry with status/prefix/created/last-used/expiry/scopes, create with expiry, one-time secret display, rotate, revoke, revoke all, delete permanently, permissions link)
13. Permissions (scope catalog, guarantees, per-client scope editing)
14. Synchronization (local-only statement, backup link — no cloud sync)
15. Security settings (encryption model, audit log, wipe)
16. Storage management (measured stats/ring, separated temp cache cleanup, stored-file deletion, trash restore/permanent purge/empty trash, separately confirmed delete-all-app-data, backup link)
17. Account settings (device-local profile, theme, haptics/large text/reduce motion, vault/device links, lock, community link)

Quick capture, Backup & restore, Review, Document library and About remain utility routes reachable from the tab/dashboard/vault/synchronization/account screens.

## Data model (local SQLite)

- `memories`: id, encrypted title/summary/content/entities/source fields/folder (`folder_enc`), kind, layer, status, sensitivity, locked, project, timestamps, revision, importance, confidence, content hash.
- Blind index tables: HMAC tokens per memory for normalized words/tags; vectors are recomputed locally.
- `memory_versions`: immutable revision snapshots.
- `relationships`: id, from/to, relation, confidence, confirmed, origin, encrypted evidence, optional `project_id` enforcing same-project boundaries on new/inferred links.
- `projects`: encrypted name/description, color, archived flag, revision.
- `graph_preferences`: primary key scope (`project_id` or internal global key), encrypted validated preference JSON, updated timestamp.
- `attachments`: encrypted blob metadata and ciphertext files in the app-private attachments directory.
- `mcp_clients`: token hash, prefix, scopes, expiry, revoked-at, last-used.
- `audit_log`: actor, action, resource type/id, encrypted detail — never memory contents or query text.
- `rate_limits`: per-bucket counters for unauth/auth MCP rate limiting.
- `meta`: schema version (`5`) and settings.

Locked memories remain local and are excluded from MCP responses, graph nodes/context, relationship/summary metadata and default search unless explicitly included by a local UI request; restore/merge refuses to overwrite locked local memories. Graph requests from the UI pass `include_locked=false`, `include_sensitive=false` by default. Full backup exports include locked records so a backup is complete; users are warned to passphrase-protect backups. Deleting a project clears `project_id` on its memories and relationships and removes its graph preferences while preserving memory content; a deleted project's graph returns a not-found error rather than falling back to global data.

## Retrieval pipeline

1. **Keyword:** query tokenized and HMACed with the blind-index key to match blind tokens; candidate metadata is scanned without loading encrypted bodies, then bodies are decrypted and cached on miss.
2. **Semantic:** deterministic hashed character trigrams and word tokens produce sparse vectors; cosine similarity approximates fuzzy matching without a neural model. This is documented as non-neural.
3. **Hybrid:** normalized score fusion with recency/importance boosts.
4. Every hit includes snippet, source attribution, project and scores. Locked/sensitive filtering happens before candidate selection and before returning to MCP. Candidate scan stops after the requested offset + limit.
5. Cache entries are keyed by memory id + fingerprint (fingerprint independent of ciphertext length) and bounded to 64 MiB; updates invalidate them and locking drops them.

## Graph pipeline

`graph` in `api.rs` accepts `scope=project` + `project_id` (or project name), or `scope=global`. Unknown or missing scope targets return a validation error. `graph.rs` validates the project exists before returning (so empty projects return an empty project-scoped graph, not a global fallback), loads only in-scope project metadata, queries eligible memory nodes with SQL filters (`locked=0` unless `include_locked`, `sensitivity='normal'` unless `include_sensitive`), bulk-loads entities and relationships, caps edges at `limit * 8`, and returns `scope`, `project_id`/`project_name`, nodes, edges, `truncated`, honest `total_nodes` (eligible memories plus loaded project/entity nodes when truncated) and counts. Graph preferences are separate per project and for global scope, validated in Rust (`layout`, sizes/opacity, edge style, labels, animation, background, color scheme, accent, per-type colors, hidden types), encrypted at rest and persisted through `graph.preferences.get/save`.

The Android `GraphScreen` requests `max_nodes=500`, `include_sensitive=false`, `include_locked=false`, parses the graph JSON once into immutable `GNode`/`GEdge` models, precomputes colors/labels/related sets, and renders Force/Hierarchy/Radial/Clusters layouts. Force uses a spatial-grid nearby-pair pass rather than all-pairs repulsion, with adaptive iterations; pan/zoom lives in an isolated `GraphViewState`/zoom-control composable and drawing/pointer scopes to avoid whole-screen recomposition on gesture. The canvas has soft node halos/selection rings, type accents, straight/curved low-cost edges, an in-canvas metadata pill and zoom/reset controls, and a floating appearance button opening a modal dialog for layout, node size, links, background, colour scheme/accent, per-type colours, labels and animation. Below it are a compact selected-node card (**Open memory**, **Focus**/related highlight, **Clear**) and a lazy accessible memory list. Search and type filters hide/dim nodes; preferences save through Rust with a short debounce and are remembered per project. Project graphs offer only a separate **Open global overview** action.

## Project package pipeline

`packages.rs` owns the portable format (`secretvault-project-package`, format version 1, documented in `docs/PACKAGE_FORMAT.md`). Export reads the project under the DB lock into logical JSON (project metadata, all assigned memories including locked/sensitive/soft-deleted records, versions, relationships scoped to the project, graph preferences, attachments), checks attachment size/SHA-256 while decrypting, streams the ZIP to a temporary `0600` file, writes a manifest listing every non-manifest path/size/SHA-256, then runs the import safety scan and checksum verification before an atomic rename. Existing destinations are refused unless overwrite is explicitly approved. Kotlin stages picked URIs into app-private bounded cache files, sends them to Rust for inspection/preview/import, and saves verified export files via the system `CreateDocument` picker. Cancellation markers checked between bounded Rust steps roll back imports (including deleting newly written encrypted blobs) and remove temp exports; startup cleanup removes stale staging/markers and unreferenced `.sv` blobs.

Import treats ZIPs as untrusted: central-directory validation rejects traversal/absolute/backslash/control paths, symlinks, special modes, encrypted entries, duplicates, size/ratio/count violations and declared/extracted mismatches before reading payloads; nothing is extracted to disk. SecretVault packages verify manifest/checksums, validate IDs/relationships/preferences, restore encrypted records in one SQLite transaction, and handle conflicts with `copy`/`separate` (new project/memory/attachment/relationship IDs, unique name) or `cancel`/`reject` (conflict error, no writes); nothing is silently merged or overwritten. Generic ZIPs create a new project, decode text/Markdown, extract bounded PDF/DOCX text while preserving originals as encrypted attachments, store images and unsupported files as attachments, preserve folders, resolve wiki/relative Markdown links and same-folder links into project-scoped relationships, and report warnings/unsupported files.

## MCP boundary

- MCP server runs inside Rust on the phone. The Android foreground service keeps it alive; loopback `127.0.0.1` is default.
- Opt-in LAN mode binds `0.0.0.0` but rejects non-private peers, requires Host to match the reached local address and listener port, validates exact Origin authority/port, and still requires a bearer token. It must never be port-forwarded to the internet.
- Tools/resources/prompts are authorized in Rust by scope; locked memories are denied everywhere; sensitive memories need `memory:read:sensitive`; delete requires `memory:delete` and explicit confirm; AI-created memories default to `needs_review`; every tool call is audited without content.
- Android wipe stops both handles, clears vault/cache/service prefs/settings and Keystore keys, and should leave no local tokens or data.
