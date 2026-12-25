# Performance

## Design measures

- **Rust release profile:** `opt-level = "s"`, LTO, single codegen unit, `panic = "unwind"` (so JNI can catch panics and return structured errors), stripped JNI `.so` to keep APK/RAM overhead low.
- **Bounded concurrency:** HTTP MCP uses a 4-worker pool with queue capacity 16; no unbounded thread-per-connection; SQLite writes are transactional.
- **Streaming, no arbitrary storage caps:** attachments encrypt/decrypt through `SVC1` in 1 MiB chunks; backups stream `SVK2`/`SVB2` frames; project export streams SQLite rows and attachment blobs into the ZIP and import/preview streams JSON arrays via a custom serde seed/visitor with no arbitrary archive/entry/count/path/ID caps. Android stages files with an unbounded 64 KiB-buffered copy, coroutine cancellation and throttled progress reporting. The only intentional preview bounds are 8 MiB for text/PDF/DOCX/generic preview extraction (the complete original is always stored encrypted) and the decrypted search feature cache is bounded to 12 MiB per open vault (LRU), dropped on lock and invalidated on updates. Stale cache/temp files are cleaned on startup.
- **Rust-side paginated aggregate queries:** `folders.list` (`Vault::folder_overview`) scans only folder/source/updated metadata and returns real counts; `documents.list`, `storage.attachments`, `storage.deleted`, `audit.list`, `SearchQuery` and `project.context` support `offset` paging so screens fetch only the page they show. `audit.list` defaults to limit `0` (all), while the UI requests 50-entry pages.
- **Rust-owned scoped graph, bounded scenes and snapshot cache:** `graph` validates project scope in SQL, filters `project_id` plus locked/sensitive flags in SQL, loads project metadata only for in-scope projects, and bulk-fetches entities/relationships. The legacy `graph` operation keeps **no default node/edge cap** (optional `max_nodes` remains honored) for CLI/MCP/export/tests. Interactive Android uses `graph.scene` (default 700 nodes/1,400 edges, caps 1,200/2,400) with viewport/search/focus/hidden-type filtering, deterministic 32×32 spatial-cell hashed round-robin sampling, selected+16-neighbor reserve, prioritized edge budgets and LOD metadata, plus `graph.nodes` offset paging (default 50/max 100). A compact single-entry vault snapshot cache (24 MiB estimated-size budget; oversized snapshots are not retained) is keyed by scope/layout/revision/flags/limit; the revision fingerprint covers graph-affecting tables so preference/layout/audit writes do not rebuild it while memory/relationship/entity edits invalidate it. Layout runs in Rust: deterministic organic golden-spiral start with hash jitter, cancellable spatial-grid Force approximation with adaptive iterations (70/46/28/18/12 for 0–40/41–150/151–600/601–2000/above; grid resolution clamped 6–28), radial/hierarchical/cluster modes, normalized coordinates (~[-1,1]) and persistence in schema v6 `graph_layout` keyed by scope/layout/node. Saved coordinates pin existing nodes; a fully persisted layout skips recomputation; non-force layouts are persisted. `graph`, `graph.scene`, `graph.nodes`, `project.context` and `relationships.find` default `include_locked=false`, and graphs default `include_sensitive=false`.
- **Schema version 6 migration:** additive to v5: v4 `relationships.project_id`, encrypted per-project/global `graph_preferences` table and index, v5 SQLite triggers enforcing relationship endpoint/project boundaries and project-delete cleanup, and v6 `graph_layout` table with `projects_delete_graph_layout` trigger. Existing memories, folders, projects, versions, attachments, tokens, preferences and backups remain intact.
- **Relationship boundary enforcement:** relationships can only connect two memories in the same project (or both unassigned). Explicit `add_relationship` rejects cross-boundary links, inferred relationships skip them, moving a memory deletes newly crossing relationships, SQLite triggers enforce the same invariants, and deleting a project removes its graph links/preferences/layout while leaving memories and attachments preserved and unassigned.
- **Storage inventory and deletion:** `storage.stats` walks attachment metadata/sizes in Rust; `storage.attachments` returns paged stored-file metadata; individual deletion removes DB metadata transactionally before unlinking the encrypted blob; trash purge rejects active memories and removes only trashed records/files; empty-trash is tracked as a cancellable Rust operation. These avoid shipping attachment bytes over JNI.
- **Progress, cancellation, duplicate prevention:** long operations register in Rust `progress::OperationRegistry` with stage/count/byte/percent updates and pollable `operation.status`/`operation.list`/`operation.cancel`; duplicate running IDs are rejected (`duplicate_operation`); finished history retains 64 entries. Deletions, graph generation, streaming packages/backups and searches expose progress and cancellation; cancellation is checked before atomic commits, with `set_cancellable(false)` closing the commit window and late cancellation returning an honest conflict. Android polls status/cancel every 120 ms through `callTracked`, disables duplicate starts, and runs a sibling cancellation watcher so superseded/disposed blocking JNI calls request Rust cancellation immediately rather than waiting for the blocking call to return.
- **Portable ZIP handling in Rust:** package export/import and generic ZIP ingestion live in Rust (`packages.rs`) using `zip` with only the `deflate-flate2-zlib-rs` feature. ZIP entries are validated from the central directory and streamed for every entry's size/CRC; entries are **never extracted to disk**. There are no arbitrary archive-size, entry-count, extracted-size, file-count, path/segment-length, memory/attachment/relationship/version count, override-count or note-link caps; limits are disk capacity, ZIP format constraints and the intentional 8 MiB preview extraction bound. Export streams directly to a temp archive, verifies it with the same scan/checksum path and atomically renames it; attachments are decrypted/verified/encrypted one at a time. Peak memory stays bounded by streaming buffers, but no on-device peak-RAM measurement was possible here.
- **Token lifecycle in Rust:** tokens are `sv_` + 256 random bits. Only a SHA-256 hash and token prefix are stored; secrets are never logged or written to audit entries. Rotation atomically replaces the hash/prefix, clears last-used and returns a new secret once; revocation, bulk revocation and permanent deletion invalidate immediately; deletion also removes related rate-limit buckets. Android clears the one-time secret state and clipboard (when copied) on dismiss/dispose/revoke/rotate.
- **Graph rendering budget:** Rust supplies layout coordinates, degrees, LOD metadata and bounded scene packets; four layouts (Force, Hierarchy, Radial, Clusters) are supported. Force layout uses spatial-grid neighborhood lookup (visiting only nearby cells per node per iteration) instead of scanning every grid cell and checks cancellation; colliding import IDs are resolved once before layout so node/layout keys stay unique. The Android canvas never receives the full graph: `graph.scene` packets are bounded by node/edge budgets and viewport/LOD sampling, and the accessible memory list is paged through `graph.nodes` (50 rows, automatic near-end load plus explicit **Load more memories**). Pan/zoom state lives in an isolated holder consumed by dedicated canvas/zoom composables so gesture recomposition does not rebuild the whole screen; viewport reloads are debounced 160 ms and quantized. Parsed scene models are bounded, colors/labels/related sets are derived on demand, the canvas caches Paint/objects and uses LOD/label thinning and low-cost straight/curved edges. Appearance settings open in a modal dialog; preferences/layouts are debounced and persisted in Rust per project/global scope; animation respects reduced motion. No device-side Compose profiler measurement was possible here.
- **Search performance with bounded LRU caching:** previous recency-window candidate caps were removed; older memories are included. Search scans a lean `SearchCandidate` metadata query (no encrypted body, no project join or attachment subquery), stops after `offset + limit`, and fetches/decrypts bodies only for the returned page in one batched query (cache misses only). Scoring is mode-specific: semantic candidate scoring skips lexical/phrase work; keyword candidates skip vector work and vector computation runs only for the returned page; tokenization is reused once per document for token set + vector; progress mutex updates are throttled to every 16 candidates; query token hashes are computed only for keyword lexical work. The derived-doc feature cache uses shared `Arc<str>` keys/values and remains a byte-bounded LRU (`12 MiB` per open vault, entries larger than the budget are not retained, least-recently-used documents evicted, updates invalidate immediately) so a global semantic scan cannot retain every decrypted memory on a low-RAM device. The cache fingerprint does not depend on ciphertext length.
- **UI lifecycle/cancellation:** `ActionRunner` cancels superseded work and suppresses stale results so rapid tab/screen switching cannot queue stale JNI work. Operations use unique operation IDs and Rust progress/cancel; legacy marker-file cancellation remains supported. Imports roll back and delete newly written attachment files on cancellation/error; exports delete their temp archive; screen disposal requests cancellation and startup cleanup removes stale temp files.
- **Visual/asset budget:** five static Outfit subsets total **170,548 bytes (~167 KiB)** and 101 compact vector drawables total **78,362 bytes (~77 KiB)**; illustrations are Compose Canvas (no bitmap assets); launcher icon layers are vectors; static cosmic background/star field avoids animation loops.
- **Startup and updates:** Compose graph is in-process over a single JNI JSON dispatcher; Rust vault opens only on unlock; service starting is deferred to user action unless boot recovery was explicitly enabled. MCP connection-detail masking happens at render time and endpoint reveal is session-only. The update check runs only on an explicit **Check for Updates** tap, with 8 s timeouts and a 512 KiB response cap; there is no background polling.

## Controlled search A/B benchmark (host container, not a phone)

The v0.2.0 search optimizations were measured against the v0.2.0 build before the search changes (same toolchain, same synthetic workload, same host) using 3 alternating runs per build:

```bash
# pre-optimization binary: /tmp/opencode/secretvault-v020-preopt
# final binary: rust/target/release/secretvault
benchmark --count 1200 --queries 60
```

Each run: 1,200 deterministic synthetic memories; 60 timed samples per local search mode (project-filtered `limit=10`), 15 samples per global mode; search cache warm after the first (cold) query. The table reports the **median of the 3 run-level p50 values** (raw runs: `/tmp/opencode/bench2-preopt-{1,2,3}.json`, `/tmp/opencode/bench2-final-{1,2,3}.json`):

| Search mode (1,200 memories, host) | Pre-optimization median p50 | Final median p50 | Speedup (pre/final) |
|---|---:|---:|---:|
| Local keyword | 6.68 ms | 4.79 ms | **1.40× faster** |
| Local semantic | 4.07 ms | 1.50 ms | **2.71× faster** |
| Local hybrid | 4.07 ms | 2.05 ms | **1.99× faster** |
| Global keyword | 20.56 ms | 12.20 ms | **1.69× faster** |
| Global semantic | 11.90 ms | 3.08 ms | **3.86× faster** |
| Global hybrid | 11.96 ms | 6.05 ms | **1.98× faster** |

Search output equivalence was also checked against the pre-optimization binary across 8 keyword/semantic/hybrid queries (global and project-scoped): ordering, fields, snippets and scores matched within 1e-5 (only recency timestamps drifted between runs).

**Limits:** these are **aarch64 Linux host-container** measurements, not Android phone results; the container is shared, so absolute values and run-to-run noise vary. They support the relative speedup claim for the Rust search path only; on-device latency, JNI/Compose frame time, battery and RAM were not measured because no device/emulator/display is available. Do not extrapolate the multipliers to every vault size or device.

## Host benchmark: v0.2.0 final snapshot

One final release-CLI snapshot after all v0.2.0 changes in the same **aarch64 Linux host container** (not an Android phone; shared-container noise applies). This is a single-run snapshot, not an A/B; the controlled search comparison is above.

```bash
rust/target/release/secretvault benchmark --count 1200 --queries 60
```

Workload: 1,200 synthetic deterministic memories with tags, projects and decision lines; 60 timed queries per local search mode and 15 per global mode; 20 samples each for `folders.list`/`documents.list`; 10 samples each for project and global full-scope graph queries with no node cap; 3 package exports of the 300-memory `Alpha` project plus one import into a fresh target vault; 10 graph-preference save/get samples; a **26 MiB** streaming attachment add/export and encrypted backup export/import roundtrip; token create/list/rotate/revoke-all/delete operations. Search cache is warm after the first (cold) query.

| Metric (1,200 memories, host) | Result |
|---|---:|
| Memories / total storage | 1,200 memories; 46,322,995 bytes total (19,058,688 DB + 27,264,307 attachments); 38,602 bytes/memory |
| Capture mean / p50 / p95 / max | 19.03 / 17.75 / 39.52 / 78.98 ms |
| Indexing total (1,200 captures) | 22,832 ms |
| Local search hybrid p50 / p95 (cold) | 2.05 / 2.85 ms (2.84 ms cold) |
| Local search keyword p50 / p95 (cold) | 4.81 / 5.80 ms (4.12 ms cold) |
| Local search semantic p50 / p95 (cold) | 1.50 / 2.47 ms (1.69 ms cold) |
| Global search hybrid p50 / p95 (cold) | 6.05 / 6.65 ms (5.62 ms cold) |
| Global search keyword p50 / p95 (cold) | 12.20 / 13.45 ms (11.42 ms cold) |
| Global search semantic p50 / p95 (cold) | 3.08 / 3.66 ms (4.18 ms cold) |
| `folders.list` p50 / p95 | 1.60 / 1.82 ms (1 item, 118-byte payload) |
| `documents.list` (0 items) p50 / p95 | 1.29 / 1.69 ms (21-byte payload) |
| Project graph (301 nodes, 1,194 edges, no cap) p50 / p95 | 8.16 / 19.10 ms (359,103-byte payload) |
| Global graph (1,204 nodes, 4,776 edges, no cap) p50 / p95 | 38.05 / 68.70 ms (1,439,178-byte payload) |
| Graph preferences get p50 / p95 | 0.078 / 0.169 ms |
| Graph preferences save p50 / p95 | 0.267 / 0.565 ms |
| Package export (300 memories, 132,387-byte ZIP) p50 / p95 (3 samples) | 96.50 / 109.12 ms |
| Package import (same ZIP into fresh vault) | 263.51 ms |
| Streaming 26 MiB attachment add / export | 351.07 / 385.93 ms roundtrip stages |
| Streaming encrypted backup export / import (29,615,584-byte file, 27,262,976 attachment bytes) | 631.43 / 1,531.12 ms |
| Tokens: create 10 total / list / rotate / revoke all / delete | 2.46 / 0.16 / 0.29 / 0.17 / 0.24 ms |
| Database size | 19,058,688 bytes |
| Peak RSS (`VmHWM` of benchmark process) | 40,824 KB |

Notes and limits:

- These are **host** measurements in a shared container, **not Android phone measurements**. Absolute latency, RAM, battery, thermal behavior and UI/JNI startup time depend on device, Android version and state and were **not measured** here (no device/emulator/adb/display available).
- The CLI benchmark uses full-scope legacy `graph` queries with no node cap (`include_sensitive=true` for the synthetic workload); the Android interactive graph now sends `include_sensitive=false`, `include_locked=false` and uses bounded `graph.scene`/`graph.nodes` (see the host scene probe below). Graph layout correctness, persisted positions, collision-safe imported IDs, bounded scene budgets, paging, cache invalidation, cancellation and increasing-dataset reloads are covered by Rust integration tests (`graph_scales_to_thousands_with_persisted_layout_and_low_overlap`, `graph_scene_filters_privacy_cache_invalidation_and_cancellation`, `graph_scene_stays_bounded_across_increasing_datasets_and_reloads`, `imported_package_colliding_ids_open_graph_with_unique_nodes`), not by on-device perceived smoothness. Timings are host snapshots; differences from earlier snapshots include container noise and are not a controlled A/B result, and no on-device measurement is claimed.
- The synthetic notes-only workload has no document-kind memories, so `documents.list` returns zero items. Package timings cover streaming JSON memories/relationships/preferences and attachment-free 300-memory project export/import; attachment streaming is covered by the separate 26 MiB streaming attachment/backup roundtrip and integration tests.
- Peak RSS includes the benchmark's second vault used for package import and ZIP/token work; database size is consistent with schema v6 and the benchmark's 1,200 memories/attachments plus run-to-run variation. Do not extrapolate linear RAM from this to arbitrary vault sizes; streaming work is chunk-bounded but UI/Compose and SQLite page caches still consume device memory.
- Token timings are local Rust API calls; Android Keystore wrapping and file-picker/save interactions are platform work outside this benchmark.
- Battery impact is expected to come mainly from the foreground MCP service and active client requests; idle battery drain was not measurable in this environment. Stop the service when not needed.
- Release APK size and host binary size are rebuild-dependent; measure the final artifact in the release checklist.

## Host graph scene probe (not a phone)

A separate release build probe on the same **aarch64 Linux host container** compared the legacy uncapped `graph` response with the new Android path (`graph.scene` and `graph.nodes`) in one process. Visit script created synthetic project memories (processing disabled) and relationship inserts, warmed persisted layout, then measured legacy serialization and bounded scene/paging serialization:

| Dataset (host) | Legacy `graph` payload / query+layout | Bounded `graph.scene` payload / cached query | `graph.nodes` first page |
|---|---:|---:|---:|
| 5,000 memories, 5,001 nodes, 10,000 edges | 3,762,554 bytes; 202.8 ms uncached graph build | 312,882 bytes (700 nodes, 809 edges, sampled); 11.6 ms first bounded scene / 10.7 ms cache hit | 50 nodes, 13,894 bytes; 7.1 ms |
| 20,000 memories, 20,001 nodes, 40,000 edges | 15,058,541 bytes; 989.6 ms uncached graph build | 300,663 bytes (700 nodes, 725 edges, sampled); 52.8 ms first bounded scene / 40.3 ms cache hit | 50 nodes, 13,976 bytes; 29.7 ms |

Notes:

- The 20,000-memory case was configured with 35,000 relationship inserts (including duplicates/self-links) resulting in 40,000 graph edges including `belongs_to` edges. Both scene runs used the default interactive budget (700 nodes, 1,400 edges) and the project-scoped default flags.
- The bounded scene payload is ~12× smaller at 5k memories and ~50× smaller at 20k memories than the legacy full-graph JSON, and the visible Compose node/edge/draw budget stays capped instead of growing with vault size. Cached scene time includes running the graph-revision fingerprint and sampling the snapshot; layout positions are not recomputed.
- Probe `VmRSS`/`VmHWM` in the legacy-then-scene process reached 26,808 KB / 85,140 KB at 5k / 20k respectively because the same process first built/serialized the legacy full graph; these are **not** isolated scene-only peak-RAM measurements. Scene-only peak memory and on-device JNI/Compose performance were not measured here.
- These are **host** measurements in a shared container, not Android phone numbers; real-device frame time, memory pressure, touch responsiveness and low-RAM behavior remain unverified because no device/emulator/display is available.

## Scaling guidance

- Search cost is linear in the number of eligible memories for semantic/global scans; keyword search benefits from blind-token prefiltering. For very large vaults, use filters (folder, project, kind, layer) and page through UI lists with **Load more**.
- Capture/indexing cost grows with processing (tokenization, entities, vectors); capture with `run_processing` disabled in bulk imports where appropriate.
- Folder overview decrypts each folder field and is O(memories); for very large vaults prefer filtered/paged `memories.list` for per-folder browsing. `documents.list` is paged in Rust/Android rather than capped.
- Project graph snapshots are bounded by project membership; global snapshots scan eligible memories. The Android canvas is bounded by `graph.scene` node/edge budgets, viewport/LOD sampling and 50-row `graph.nodes` paging, so large vaults no longer send full graph JSON/draw every node over JNI; the compact snapshot still builds once per revision in Rust and oversized snapshots stay request-local. Layout computations are force-iteration-adaptive, cancellable and persisted, so navigating an already-laid-out scope avoids recomputation. Legacy `graph` callers (CLI/MCP/export) still receive the full uncapped graph; for very large vaults prefer project scope, bounded scene/page APIs, search/type filters, or export/pagination. If a huge graph feels heavy on a low-RAM device, use the interactive bounded endpoints and avoid loading every memory page at once.
- Projects, packages and backups have no arbitrary app-level size/count caps, but very large operations take time and disk space; expect long export/import times and temporary disk use. Split projects or move data in smaller batches if a low-RAM/low-storage device is under pressure. Operations expose progress and cancellation, and cancellation before commit/rename rolls back or removes temporary output. Do not run large operations while the phone is critically low on storage.
- Schema v6 migration is additive and runs once at vault open; back up first if you keep a valuable vault and are upgrading from an older build.
