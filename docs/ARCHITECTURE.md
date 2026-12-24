# Architecture

## Goals

1. **Phone-only and free:** the phone is the source of truth; no paid APIs, server account, cloud gateway, automatic sync or remote MCP hosting.
2. **Rust-dominant:** MCP protocol, business logic, retrieval/graph, SQLite, crypto/security, streaming storage/backups/packages, progress/cancel state, permissions, validation and the server runtime live in Rust. Kotlin/Compose handles only UI, navigation/lifecycle, foreground service, notifications, permissions, Keystore wrapping, file picker/share and a thin JNI bridge.
3. **Unlimited streaming storage:** there are no arbitrary app-level upload, file-count, memory-count, vault-size, archive, entry-count or graph-node caps. Files, backups and project packages stream in chunks; practical limits are device storage, memory, battery and protocol/runtime bounds. Text/PDF/DOCX/generic preview extraction keeps an intentional 8 MiB preview-only bound while storing the complete original encrypted.
4. **Exclusive AI boundary:** MCP is the only external AI integration; no proprietary AI SDK is bundled.
5. **Defense in depth and privacy by default:** field encryption at rest, keyed blind indexes, scoped bearer tokens, rate limits, content-free audit logs, locked/sensitive-memory exclusion, `FLAG_SECURE`, masked UI content, hidden MCP endpoint and hidden notification details.

## Rust workspace

`rust/crates/secretvault-core`:

| Module | Responsibility |
|---|---|
| `crypto.rs` | Master key handling, HKDF-SHA256 subkeys (encryption, blind index, content hash), XChaCha20-Poly1305 field encryption, HMAC blind tokens, Argon2id backup wrapping with bounded KDF parameters, AES-GCM envelope support for legacy backups, constant-time compare. Streaming `SVC1` chunked XChaCha20-Poly1305 file cipher (`STREAM_CHUNK_SIZE` 1 MiB, decoder accepts 4 KiB–16 MiB chunks, AAD binds domain/file chunk size/chunk index/final flag/plain length); legacy whole-buffer decrypt fallback preserved |
| `db.rs` | SQLite schema/migrations (current schema version 6: v4 `relationships.project_id`, encrypted per-project/global `graph_preferences`, v5 triggers enforcing relationship endpoint/project boundaries and project-delete cleanup, v6 additive `graph_layout(scope_key, layout, node_id, x, y, updated_at)` with `projects_delete_graph_layout` trigger), pragmas, search/filter indexes |
| `vault.rs` / `vault_memories.rs` | Vault open/lock, capture, paginated list/get, update with revisions, version history, delete/restore, lock/unlock, processing hook, merge, folder validation, attachments export, summarized project deletion (graph links/preferences/layout cleaned, memories/attachments preserved unassigned), paged `list_documents_page`/`list_audit_page`, wipe; locked/sensitive enforcement in restore/merge/AI paths; arbitrary field/size caps removed |
| `vault_search.rs` | Keyword (blind tokens), semantic-style (hashed char/word n-gram cosine), hybrid rank fusion, filters (project/tag/kind/layer/folder/sensitivity), snippets, lightweight metadata candidate scan with on-demand body decryption, bounded derived-doc cache invalidated on update, real `folder_overview` counts, server-side paged `list_documents_page` and `SearchQuery.offset` paging |
| `processing.rs` | Deterministic local processing: decision extraction, duplicate content hash, entity extraction, inferred relationships |
| `graph.rs` | Scoped knowledge graph: explicit `scope=project` (validates project existence, isolated) or `scope=global` (explicit opt-in overview); bulk SQL loading with no default node/edge cap and optional caller `max_nodes` honoured when positive; Rust-owned layout coordinates normalized ~[-1,1] with deterministic organic golden-spiral start + hash jitter, spatial-grid Force approximation, radial/hierarchical/cluster modes, degree/LOD metadata (`degree`, `lod`), persisted per-scope/layout coordinates in schema v6 (`layout_ms`, `positions_persisted`), saved coordinates pin existing nodes and skip recompute when complete; encrypted validated graph preferences; cross-project relationship boundary enforcement; offset-paged project context, memory sources and relationship lookup with locked/sensitive filtering |
| `mcp.rs` | MCP JSON-RPC handler: initialize, tools/list, tools/call, resources/list/templates/read, prompts/list/get; scope checks; locked denial; sensitive gating; locked/sensitive metadata filtering; input validation; complete untruncated tool output; audit |
| `vault_clients.rs` | Local MCP client tokens (prefix, SHA-256 hash at rest, scopes, expiry, created/last-used metadata), individual revocation, bulk revocation, permanent deletion with rate-limit cleanup, atomic secret rotation, rate limiting and content-free audit |
| `attachments.rs` | Streaming attachment staging (`SVC1`), validation, encrypted storage, export, file/URI capture; safe deletion (DB metadata transaction first, then encrypted blob), storage stats (`storage.stats`), paged stored-file inventory (`storage.attachments`) and trash inventory (`storage.deleted`), permanent purge (`storage.purge_memory`/`memories.purge` rejecting active memories) and empty-trash (`storage.purge_deleted`) through tracked/cancellable operations; streaming backup record/ID/relationship handling with no arbitrary count caps; project-scoped relationships in backup export/import; reference-checked `.sv` orphan cleanup on vault open |
| `backup.rs` | Portable backups: unencrypted streaming `SVK2` frame payload (`secretvault-stream-backup-v1`) and optional encrypted `SVB2` envelope (`secretvault-backup-stream-v1`: magic + bounded JSON Argon2id header ≤1 MiB + `SVC1` chunked XChaCha20-Poly1305 stream); sequential export/import with progress stages, single-transaction rollback and temp-blob cleanup; legacy JSON (`secretvault-export-v1`) and JSON-string (`secretvault-backup-v1`) import compatibility |
| `progress.rs` | Per-vault `OperationRegistry`/`OperationGuard`: stable operation IDs, stages, counts, bytes, percent, `operation.status`/`list`/`cancel`; duplicate running IDs rejected (`duplicate_operation`); finished history capped at 64; cancellation checked before atomic commit with `set_cancellable(false)` closing the commit window and honest conflict message; dropped unfinished guards mark interrupted; legacy marker-file cancellation retained |
| `http.rs` | Phone-hosted Streamable HTTP MCP server: loopback default, bounded 4-worker queue (capacity 16), optional gated private-LAN binding, bearer auth, strict header/request-target/Host/Origin/port validation, mandatory JSON Content-Type, header/protocol/runtime bounds (no arbitrary 1 MiB body cap), unauthenticated and per-token rate limits; also hosts `probe_local_mcp` for the in-app connection tester |
| `packages.rs` | Rust-owned portable project packages: streaming safe ZIP scan (no disk extraction, no arbitrary archive/entry/size/count limits), manifest/checksum validation, streaming SQLite records + encrypted attachments directly into ZIP, streaming JSON array import/preview via custom serde seed/visitor, ID sets/counts/folders only in preview, conflict copy/cancel with transactional rollback/encrypted-blob cleanup, generic ZIP import with folder/link graph generation, 8 MiB preview-only extraction bounds while preserving originals as encrypted attachments; format documented in `docs/PACKAGE_FORMAT.md` |
| `api.rs` | `dispatch(&Arc<Vault>, op, &args)` → `{ok:true,data}` / `{ok:false,error:{code,message}}` used by CLI, JNI and tests; exposes paged `documents.list`, `storage.attachments`, `storage.deleted`, `audit.list`, search `offset`, `project.context` `offset`, `folders.list`, `mcp.probe`, scoped `graph`, `graph.preferences.get/save`, `project_package.inspect/export/import`, `clients.delete/revoke_all/rotate`, `projects.delete`, storage operations, `operation.status/list/cancel`, backups, `account.wipe` and dashboard/audit operations; `graph`, `project.context` and `relationships.find` default `include_locked=false` and graphs default `include_sensitive=false` |

Other workspace crates:

- `rust/crates/secretvault-cli`: CLI (`init`, `capture`, `search`, `mcp-stdio`, `mcp-http`, export/import, clients, benchmark, …). The benchmark includes `ui_overview`, scoped `graph`, streaming attachment/backup and package measurements.
- `rust/crates/secretvault-jni`: JNI facade exposing the UI handle (`nativeOpen`, `nativeCall`, `nativeClose`, `nativeIsOpen`, `nativeVersion`) plus the foreground-service handle (`nativeServiceStart`, `nativeServiceStatus`, `nativeServiceStop`). A dedicated `SERVICE_HANDLE` means closing/locking the Compose UI does not stop the background server. `nativeIsOpen` lets the repository initialize its locked state from the native handle instead of a disconnected Kotlin boolean.

### JNI vs UniFFI

JNI was kept instead of UniFFI. The Rust/Kotlin boundary is a small, stable JSON dispatcher mirrored by eight JNI functions; UniFFI would add generated bindings, extra runtime/prost/FFI surface and APK size without improving the security boundary. The existing design also keeps Rust ownership of the vault handle explicit (`HANDLE` for UI, `SERVICE_HANDLE` for the foreground service).

## Android layer

- `MainActivity.kt`: deterministic route and tab-stack navigation (tab destinations use `popUpTo(DASHBOARD)`), distinct `project_graph/{id}` route, saveable settings/pending intent state, bounded pending share text, share-sheet intent handling (text/URI), pending notification/deep-link route handling (`open_route=mcp` → MCP Connections), system font-scale support with a clamped large-text multiplier, `FLAG_SECURE`, and a `LocalPrivacyReveal` provider whose session-only reveal resets on `onStop` and when locked.
- `ui/Privacy.kt`: `privacyHidden()`, `privateText` (`••••••`), private text fallbacks, `maskedConnection`/`maskedEndpointText` (`[HIDDEN]`), sensitive-clipboard copy (`ClipDescription.EXTRA_IS_SENSITIVE`) and clear helpers. Persisted `AppSettings.privacyMode` defaults to **on**.
- `McpService.kt`: foreground service that owns `SERVICE_HANDLE`, shows a silent low-importance private-visibility notification whose title is **SecretVault MCP is running** and text is **Endpoint hidden · loopback only** or **Endpoint hidden · private LAN mode** (never host/port/token), with **Open SecretVault** and **Stop service** actions; startup text contains no connection details; updates running/error state in `McpServiceController` and stops the Rust server on destroy.
- `McpServiceController.kt`: shared preferences/state controller for service enabled/running, port, LAN mode, boot recovery and last error; combines persisted state with live JNI status and exposes synchronous `reset()` for wipe.
- `BootReceiver.kt`: optional `BOOT_COMPLETED` recovery only when the user enabled **Resume after restart**, the service was enabled, and the Keystore-wrapped key is available.
- `core/NativeBridge.kt`: eight JNI external functions.
- `core/VaultKeys.kt`: generates a random 256-bit master key, wraps/unwraps it with an AndroidKeyStore AES-GCM key using synchronous writes/clears, fails closed if the Keystore key is missing, purges legacy prefs and resets keys on wipe.
- `data/VaultRepository.kt`: JSON dispatcher wrapper; unbounded 64 KiB-buffered streaming staging for import/attachment/backup/project-package copies with coroutine cancellation (`ensureActive`) and throttled progress reporting; unique operation IDs; `callTracked` injecting `operation_id` and polling `operation.status`/cancel every 120 ms; package `CreateDocument` save helper; stale cache cleanup (expired exports after 24 h plus `backup_`/`package_`/`export_`/`import_`/`attach_`/`cancel_` temp files); MCP service controls, `mcp.probe` wrapper, backup share/attachment export helpers and full wipe. Lock state initializes from `NativeBridge.nativeIsOpen()`.
- `ui/`: cosmic-violet Compose design system (`Theme.kt`, `Components.kt`, `Illustrations.kt`, `SvIcons.kt`, `Motion.kt`) and 17 screens, including the setup-focused **MCP Connections** hub with hidden-by-default endpoint/snippets, token lifecycle registry, project ZIP import preview/conflict handling and export flow, minimalist storage manager with file/trash deletion, paginated lists with explicit **Load more** controls and keyed `LazyColumn` rendering, progress/cancel cards, privacy eye/eye-off top-bar action, and the redesigned scoped graph canvas. One unified three-facet gem/keyhole design drives the launcher adaptive foreground/background/monochrome layers, notification icon and Canvas `GemLogo`. There are no app sound effects; haptics are optional. Bundled presentation assets are limited to Outfit font subsets (`res/font/`), generated Material Symbols Rounded vector drawables (`res/drawable/ic_sv_*.xml`) and original launcher icon vectors.

### Why Kotlin remains thin

Crypto, storage, validation, authorization, MCP, graph scoping/layout/preferences, search, backups, ZIP/package handling, cancel/progress registry and HTTP stay in Rust. Kotlin only performs Android-platform work Rust cannot do cleanly through the existing JNI bridge: Compose UI, navigation/lifecycle, foreground service/notification, runtime permission request, Keystore wrapping, `ContentResolver` file picker/URI streaming, privacy reveal state and `FileProvider` sharing. `ActionRunner` and progress polling handle only UI coroutine lifecycle, not vault logic.

## 17 screens

1. Onboarding (create/unlock, recovery key display)
2. Home dashboard (quick capture, recent memories, important projects, search, AI/MCP status)
3. Knowledge Vault (folder overview from Rust, documents/search/global graph links)
4. Memory browser (folder/layer/query filters, paged with **Load more memories**)
5. Memory details (read/edit/delete, folder, tags, lock, attachments, privacy-masked fields)
6. Search (keyword/semantic/hybrid, paged results with **Load more results**)
7. Projects (create, **Import ZIP** with validation/preview/naming/conflict notice, import summary, progress/cancel)
8. Project details (offset-paged/collapsible context with **Load more context**, **View graph**, **Export ZIP** privacy warning and save flow, progress/cancel, acknowledged destructive delete explaining graph/memory consequences)
9. Knowledge graph — isolated **project graph** (`project_graph/{id}`) or explicit **global** overview; Rust layout/persisted coordinates, organic Force/Hierarchy/Radial/Clusters, pan/zoom, search/type filters, focus/related highlighting, selected-node card, in-canvas appearance dialog and per-project preferences
10. Document viewer (Rust paged `documents.list`, detail, attachments)
11. **MCP Connections** (live status, masked endpoint with **Reveal endpoint**/**Copy endpoint**, setup sections, port, LAN opt-in, boot recovery, scopes, supported clients, masked copyable Claude Code/JSON/Codex snippets, Rust connection tester, security warnings, troubleshooting, background limits)
12. Connected clients (token registry with status/prefix/created/last-used/expiry/scopes, create with expiry, one-time secret display, rotate, revoke, revoke all, delete permanently, permissions link)
13. Permissions (scope catalog, guarantees, per-client scope editing)
14. Synchronization (local-only statement, backup link — no cloud sync)
15. Security settings (encryption model, paged audit log with **Load more audit entries**, lazy list, wipe)
16. Storage management (measured stats/ring, separated temp cache cleanup, lazy paged stored files **Load more files** and trash **Load more trash**, restore/permanent purge/empty trash, separately confirmed delete-all-app-data, backup link)
17. Account settings (device-local profile, theme, haptics/large text/reduce motion, **Privacy mode** toggle, vault/device links, lock, community link)

Quick capture, Backup & restore, Review, Document library and About remain utility routes reachable from the tab/dashboard/vault/synchronization/account screens.

## Data model (local SQLite, schema v6)

- `memories`: id, encrypted title/summary/content/entities/source fields/folder (`folder_enc`), kind, layer, status, sensitivity, locked, project, timestamps, revision, importance, confidence, content hash.
- Blind index tables: HMAC tokens per memory for normalized words/tags; vectors are recomputed locally.
- `memory_versions`: immutable revision snapshots.
- `relationships`: id, from/to, relation, confidence, confirmed, origin, encrypted evidence, optional `project_id` enforcing same-project boundaries on new/inferred links.
- `projects`: encrypted name/description, color, archived flag, revision.
- `graph_preferences`: primary key scope (`project_id` or internal global key), encrypted validated preference JSON, updated timestamp.
- `graph_layout`: primary key `(scope_key, layout, node_id)`, normalized `x`/`y` coordinates, `updated_at`; project-delete trigger removes scope rows.
- `attachments`: encrypted blob metadata and ciphertext files in the app-private attachments directory (`SVC1` or legacy format).
- `mcp_clients`: token hash, prefix, scopes, expiry, revoked-at, last-used.
- `audit_log`: actor, action, resource type/id, encrypted detail — never memory contents or query text.
- `rate_limits`: per-bucket counters for unauth/auth MCP rate limiting.
- `meta`: schema version (`6`) and settings.

Locked memories remain local and are excluded from MCP responses, graph nodes/context, relationship/summary metadata and default search unless explicitly included by a local UI request; restore/merge refuses to overwrite locked local memories. Graph requests from the UI pass `include_locked=false`, `include_sensitive=false` by default, and Rust `graph`/`project.context`/`relationships.find` default `include_locked=false`. Full backup exports include locked records so a backup is complete; users are warned to passphrase-protect backups. Deleting a project clears `project_id` on its memories and relationships and removes its graph preferences/layout scope while preserving memory content; a deleted project's graph returns a not-found error rather than falling back to global data.

## Retrieval pipeline

1. **Keyword:** query tokenized and HMACed with the blind-index key to match blind tokens; candidate metadata is scanned without loading encrypted bodies, then bodies are decrypted and cached on miss.
2. **Semantic:** deterministic hashed character trigrams and word tokens produce sparse vectors; cosine similarity approximates fuzzy matching without a neural model. This is documented as non-neural.
3. **Hybrid:** normalized score fusion with recency/importance boosts.
4. Every hit includes snippet, source attribution, project and scores. Locked/sensitive filtering happens before candidate selection and before returning to MCP. Candidate scan stops after the requested offset + limit, and results support offset paging.
5. Cache entries are keyed by memory id + fingerprint (independent of ciphertext length) and bounded to 64 MiB; updates invalidate them and locking drops them.

## Graph pipeline

`graph` in `api.rs` accepts `scope=project` + `project_id` (or project name), or `scope=global`. Unknown or missing scope targets return a validation error. `graph.rs` validates the project exists before returning (empty projects return an empty project-scoped graph, not a global fallback), loads only in-scope project metadata, queries eligible memory nodes with SQL filters (`locked=0` unless `include_locked`, `sensitivity='normal'` unless `include_sensitive`), bulk-loads entities and relationships with no default node cap and no arbitrary edge multiplier cap, and returns `scope`, `project_id`/`project_name`, nodes, edges, `truncated`/honest totals, `layout_ms` and counts. The Android UI sends no `max_nodes`, `include_sensitive=false`, `include_locked=false`. Optional caller `max_nodes` remains supported when positive.

Rust owns graph generation and layout. Nodes start on a deterministic organic golden spiral (`spiral_position`) with hash-derived angle/radius jitter; Force uses a spatial-grid nearby-pair approximation with adaptive iterations (70/46/28/18/12 for 0–40/41–150/151–600/601–2000/above), grid resolution clamped 6–28, and other modes are radial/hierarchical/clusters. Coordinates are normalized to ~[-1,1], saved per `(scope, layout, node_id)` in schema v6, and returned with degree/LOD metadata (`high`/`medium`/`low`). Saved positions pin existing nodes; a fully saved layout skips force recomputation and non-force layouts are persisted. Graph preferences are separate per project and for global scope, validated in Rust (layout, sizes/opacity, edge style, labels, animation, background, color scheme, accent, per-type colors with no arbitrary override count cap, hidden types), encrypted at rest and persisted through `graph.preferences.get/save`.

The Android `GraphScreen` parses the graph JSON once into immutable `GNode`/`GEdge` models with precomputed colors/labels/related sets and renders the Rust-provided coordinates/layouts. Pan/zoom lives in an isolated `GraphViewState`/zoom-control composable and drawing/pointer scopes to avoid whole-screen recomposition on gesture. The canvas has soft node halos/selection rings, type accents, low-cost straight/curved edges, LOD-based label density, an in-canvas metadata pill and zoom/reset controls, and a floating appearance button opening a modal dialog. Below it are a compact selected-node card (**Open memory**, **Focus**/related highlight, **Clear**) and a lazy accessible memory list. Search and type filters hide/dim nodes; preferences/layout save through Rust with a short debounce and are remembered per project. Project graphs offer only a separate **Open global overview** action.

## Project package pipeline

`packages.rs` owns the portable format (`secretvault-project-package`, format version 1, documented in `docs/PACKAGE_FORMAT.md`). Export streams SQLite project records and decrypted/verified encrypted attachment blobs directly into the ZIP (`PackageZip::entry`), checks attachment size/SHA-256 while streaming, writes temp `0600` output, writes a manifest listing every non-manifest path/size/SHA-256, then scans/verifies before atomic rename. Existing destinations are refused unless overwrite is explicitly approved. Import/preview streams JSON arrays with a custom `DeserializeSeed`/`Visitor` (`stream_zip_json_array`), validates ID/count/folder/relationship wiring without materialising full arrays, and surveys attachments via separate ZIP readers. Kotlin stages picked URIs into app-private unbounded streaming cache files, sends them to Rust for inspection/preview/import, and saves verified export files via the system `CreateDocument` picker. Cancellation is checked between steps and rolls back imports (including deleting newly written encrypted blobs) and removes temp exports; startup cleanup removes stale staging/markers and unreferenced `.sv` blobs.

Import treats ZIPs as untrusted: central-directory validation rejects traversal/absolute/backslash/control paths, symlinks, special modes, encrypted entries, duplicates, directory mismatches and declared/extracted size/CRC mismatches before reading payloads; it streams every entry to verify size/CRC and never extracts to disk. There are no arbitrary archive size, entry count, extracted size, path/segment length, logical ID length, package count or note-link caps; only disk capacity and ZIP format constraints apply. SecretVault packages verify manifest/checksums, validate IDs/relationships/preferences, and restore encrypted records in one SQLite transaction. Conflicts use `copy`/`separate` (fresh project/memory/attachment/relationship IDs, unbounded unique name suffix) or `cancel`/`reject` (no writes); nothing is silently merged or overwritten. Generic ZIPs create a new project, decode text/Markdown, extract preview text from PDF/DOCX with internal preview-only bounds (8 MiB XML/preview parts), preserve originals as encrypted attachments, store images and unsupported files as attachments, preserve/sanitize folders without truncation, resolve wiki/relative Markdown and same-folder links without arbitrary count caps into project-scoped relationships, and report warnings/unsupported files.

## Backups

`backup.rs` provides the current portable file formats and legacy import:

- **Plain streaming `SVK2`:** length-prefixed frames (1 header, 2 project, 3 memory, 4 relationship, 5 attachment metadata, 6 attachment data, 7 end) with format string `secretvault-stream-backup-v1`. Attachments stream without buffering whole files.
- **Encrypted streaming `SVB2`:** magic + u32 JSON Argon2id envelope (≤1 MiB header) + `SVC1` chunked XChaCha20-Poly1305 stream, format string `secretvault-backup-stream-v1`. Wrong passkeys fail authentication; pathological KDF parameters are rejected.
- **Legacy compatibility:** `secretvault-export-v1` JSON and `secretvault-backup-v1` JSON-string backups remain importable.
- Export reports staged progress; import derives the key and restores within one transaction, cleans temp blobs on error/cancel, and reports progress. Locked/newer local records are never overwritten. Android labels blank-passphrase exports as unencrypted (**Export plain backup**) and supports cancellation.

## MCP boundary

- MCP server runs inside Rust on the phone. The Android foreground service keeps it alive; loopback `127.0.0.1` is default.
- Opt-in LAN mode binds `0.0.0.0` but rejects non-private peers, requires Host to match the reached local address and listener port, validates exact Origin authority/port, and still requires a bearer token. It must never be port-forwarded to the internet.
- Tools/resources/prompts are authorized in Rust by scope; locked memories are denied everywhere; sensitive memories need `memory:read:sensitive`; delete requires `memory:delete` and explicit confirm; AI-created memories default to `needs_review`; every tool call is audited without content.
- The UI and foreground notification hide endpoint/host/port/token details by default; reveals are dedicated, session-only for the endpoint, and copy actions use Android's sensitive clipboard flag.
- Android wipe stops both handles, clears vault/cache/service prefs/settings and Keystore keys, and should leave no local tokens or data.
