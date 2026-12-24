# Performance

## Design measures

- **Rust release profile:** `opt-level = "s"`, LTO, single codegen unit, panic abort, stripped JNI `.so` to keep APK/RAM overhead low.
- **Bounded concurrency:** HTTP MCP uses a 4-worker pool with queue capacity 16; no unbounded thread-per-connection; SQLite writes are transactional.
- **Streaming, no arbitrary storage caps:** attachments encrypt/decrypt through `SVC1` in 1 MiB chunks; backups stream `SVK2`/`SVB2` frames; project export streams SQLite rows and attachment blobs into the ZIP and import/preview streams JSON arrays via a custom serde seed/visitor with no arbitrary archive/entry/count/path/ID caps. Android stages files with an unbounded 64 KiB-buffered copy, coroutine cancellation and throttled progress reporting. The only intentional preview bounds are 8 MiB for text/PDF/DOCX/generic preview extraction (the complete original is always stored encrypted) and the derived-document cache is bounded to 64 MiB per vault, dropped on lock and invalidated on updates. Stale cache/temp files are cleaned on startup.
- **Rust-side paginated aggregate queries:** `folders.list` (`Vault::folder_overview`) scans only folder/source/updated metadata and returns real counts; `documents.list`, `storage.attachments`, `storage.deleted`, `audit.list`, `SearchQuery` and `project.context` support `offset` paging so screens fetch only the page they show. `audit.list` defaults to limit `0` (all), while the UI requests 50-entry pages.
- **Rust-owned scoped graph and layout:** `graph` validates project scope in SQL, filters `project_id` plus locked/sensitive flags in SQL, loads project metadata only for in-scope projects, bulk-fetches entities/relationships and applies **no default node cap** (optional caller `max_nodes` remains honored when positive). Layout runs in Rust: deterministic organic golden-spiral starting placement with hash jitter, spatial-grid Force approximation with adaptive iterations (70/46/28/18/12 for 0–40/41–150/151–600/601–2000/above; grid resolution clamped 6–28), radial/hierarchical/cluster modes, degree/LOD metadata (`high`/`medium`/`low`), normalized coordinates (~[-1,1]) and persistence in schema v6 `graph_layout` keyed by scope/layout/node. Saved coordinates pin existing nodes; a fully persisted layout skips recomputation; non-force layouts are persisted. `graph`, `project.context` and `relationships.find` default `include_locked=false`, and graphs default `include_sensitive=false`.
- **Schema version 6 migration:** additive to v5: v4 `relationships.project_id`, encrypted per-project/global `graph_preferences` table and index, v5 SQLite triggers enforcing relationship endpoint/project boundaries and project-delete cleanup, and v6 `graph_layout` table with `projects_delete_graph_layout` trigger. Existing memories, folders, projects, versions, attachments, tokens, preferences and backups remain intact.
- **Relationship boundary enforcement:** relationships can only connect two memories in the same project (or both unassigned). Explicit `add_relationship` rejects cross-boundary links, inferred relationships skip them, moving a memory deletes newly crossing relationships, SQLite triggers enforce the same invariants, and deleting a project removes its graph links/preferences/layout while leaving memories and attachments preserved and unassigned.
- **Storage inventory and deletion:** `storage.stats` walks attachment metadata/sizes in Rust; `storage.attachments` returns paged stored-file metadata; individual deletion removes DB metadata transactionally before unlinking the encrypted blob; trash purge rejects active memories and removes only trashed records/files; empty-trash is tracked as a cancellable Rust operation. These avoid shipping attachment bytes over JNI.
- **Progress, cancellation, duplicate prevention:** long operations register in Rust `progress::OperationRegistry` with stage/count/byte/percent updates and pollable `operation.status`/`operation.list`/`operation.cancel`; duplicate running IDs are rejected (`duplicate_operation`); finished history retains 64 entries. Deletions, graph generation, streaming packages/backups and searches expose progress and cancellation; cancellation is checked before atomic commits, with `set_cancellable(false)` closing the commit window and late cancellation returning an honest conflict. Android polls status/cancel every 120 ms through `callTracked` and disables duplicate starts.
- **Portable ZIP handling in Rust:** package export/import and generic ZIP ingestion live in Rust (`packages.rs`) using `zip` with only the `deflate-flate2-zlib-rs` feature. ZIP entries are validated from the central directory and streamed for every entry's size/CRC; entries are **never extracted to disk**. There are no arbitrary archive-size, entry-count, extracted-size, file-count, path/segment-length, memory/attachment/relationship/version count, override-count or note-link caps; limits are disk capacity, ZIP format constraints and the intentional 8 MiB preview extraction bound. Export streams directly to a temp archive, verifies it with the same scan/checksum path and atomically renames it; attachments are decrypted/verified/encrypted one at a time. Peak memory stays bounded by streaming buffers, but no on-device peak-RAM measurement was possible here.
- **Token lifecycle in Rust:** tokens are `sv_` + 256 random bits. Only a SHA-256 hash and token prefix are stored; secrets are never logged or written to audit entries. Rotation atomically replaces the hash/prefix, clears last-used and returns a new secret once; revocation, bulk revocation and permanent deletion invalidate immediately; deletion also removes related rate-limit buckets. Android clears the one-time secret state and clipboard (when copied) on dismiss/dispose/revoke/rotate.
- **Graph rendering budget:** Rust supplies layout coordinates, degrees and LOD metadata; four layouts (Force, Hierarchy, Radial, Clusters) are supported. Graph JSON is parsed once into immutable models; colors, labels, visibility and related-node sets are precomputed. Pan/zoom state lives in an isolated holder consumed by dedicated canvas/zoom composables so gesture recomposition does not rebuild the whole screen. The canvas caches Paint/objects, uses LOD/label thinning on dense graphs, draws low-cost straight/curved edges, and keeps a lazy accessible memory list beneath the canvas. Appearance settings open in a modal dialog instead of adding a long card column. Preferences/layouts are debounced and persisted in Rust per project/global scope; animation respects reduced motion. No device-side Compose profiler measurement was possible here.
- **Search completeness with caching:** previous recency-window candidate caps were removed; older memories are included. The candidate scan selects lightweight metadata (no encrypted body) and loads/decrypts bodies only on cache miss, stops scanning after `offset + limit`, and folder-only views skip tag decryption. The derived-doc feature-cache hash no longer depends on ciphertext length.
- **UI lifecycle/cancellation:** `ActionRunner` cancels superseded work and suppresses stale results so rapid tab/screen switching cannot queue stale JNI work. Operations use unique operation IDs and Rust progress/cancel; legacy marker-file cancellation remains supported. Imports roll back and delete newly written attachment files on cancellation/error; exports delete their temp archive; screen disposal requests cancellation and startup cleanup removes stale temp files.
- **Visual/asset budget:** five static Outfit subsets total **170,548 bytes (~167 KiB)** and 101 compact vector drawables total **78,362 bytes (~77 KiB)**; illustrations are Compose Canvas (no bitmap assets); launcher icon layers are vectors; static cosmic background/star field avoids animation loops.
- **Startup:** Compose graph is in-process over a single JNI JSON dispatcher; Rust vault opens only on unlock; service starting is deferred to user action unless boot recovery was explicitly enabled. Privacy masking happens at render time and reveal is session-only.

## Host benchmark: current code snapshot

Captured during the current pass with the release CLI benchmark in the same **aarch64 Linux host container** (not an Android phone):

```bash
rust/target/release/secretvault benchmark --count 1200 --queries 60
```

Workload: 1,200 synthetic deterministic memories with tags, projects and decision lines; 60 timed queries per search mode (local project-filtered `limit=10` and global, 15 samples each for global); 20 samples each for `folders.list`/`documents.list`; 10 samples each for project and global full-scope graph queries with no node cap; 3 package exports of the 300-memory `Alpha` project plus one import into a fresh target vault; 10 graph-preference save/get samples; a **26 MiB** streaming attachment add/export and encrypted backup export/import roundtrip; token create/list/rotate/revoke-all/delete operations. Search cache is warm after the first (cold) query. This is a **single host snapshot**, not a phone measurement or an optimization A/B.

| Metric (1,200 memories, host) | Result |
|---|---:|
| Memories / total storage | 1,200 memories; 46,179,635 bytes total (18,915,328 DB + 27,264,307 attachments); 38,483 bytes/memory |
| Capture mean / p50 / p95 / max | 17.42 / 16.72 / 36.05 / 54.56 ms |
| Indexing total (1,200 captures) | 20,903 ms |
| Local search hybrid p50 / p95 (cold) | 3.28 / 3.67 ms (3.34 ms cold) |
| Local search keyword p50 / p95 (cold) | 5.36 / 5.69 ms (5.55 ms cold) |
| Local search semantic p50 / p95 (cold) | 3.13 / 3.40 ms (3.27 ms cold) |
| Global search hybrid p50 / p95 (cold) | 9.25 / 9.67 ms (9.16 ms cold) |
| Global search keyword p50 / p95 (cold) | 16.59 / 17.49 ms (17.49 ms cold) |
| Global search semantic p50 / p95 (cold) | 9.29 / 9.96 ms (10.75 ms cold) |
| `folders.list` p50 / p95 | 1.34 / 1.49 ms (1 item, 118-byte payload) |
| `documents.list` (0 items) p50 / p95 | 0.70 / 0.74 ms (21-byte payload) |
| Project graph (301 nodes, 1,194 edges, no cap) p50 / p95 | 15.84 / 21.59 ms (358,728-byte payload) |
| Global graph (1,204 nodes, 4,776 edges, no cap) p50 / p95 | 45.47 / 144.77 ms (1,436,087-byte payload) |
| Graph preferences get p50 / p95 | 0.089 / 0.114 ms |
| Graph preferences save p50 / p95 | 0.298 / 0.588 ms |
| Package export (300 memories, 132,053-byte ZIP) p50 / p95 (3 samples) | 99.01 / 104.03 ms |
| Package import (same ZIP into fresh vault) | 243.97 ms |
| Streaming 26 MiB attachment add / export | 338.83 / 368.32 ms roundtrip stages |
| Streaming encrypted backup export / import (29,615,584-byte file, 27,262,976 attachment bytes) | 602.15 / 1,523.15 ms |
| Tokens: create 10 total / list / rotate / revoke all / delete | 2.40 / 0.17 / 0.32 / 0.20 / 0.28 ms |
| Database size | 18,915,328 bytes |
| Peak RSS (`VmHWM` of benchmark process) | 40,236 KB |

Notes and limits:

- These are **host** measurements in a shared container, **not Android phone measurements**. Absolute latency, RAM, battery, thermal behavior and UI/JNI startup time depend on device, Android version and state and were **not measured** here (no device/emulator/adb/display available).
- The graph benchmark uses full-scope queries with no node cap (`include_sensitive=true` for the synthetic workload); the Android UI sends `include_sensitive=false`, `include_locked=false` and no `max_nodes`. Graph layout correctness, persisted positions and low-overlap/scaling are covered by Rust integration tests (`graph_scales_to_thousands_with_persisted_layout_and_low_overlap`), not by on-device perceived smoothness.
- The synthetic notes-only workload has no document-kind memories, so `documents.list` returns zero items. Package timings cover streaming JSON memories/relationships/preferences and attachment-free 300-memory project export/import; attachment streaming is covered by the separate 26 MiB streaming attachment/backup roundtrip and integration tests.
- Peak RSS includes the benchmark's second vault used for package import and ZIP/token work; database size is consistent with schema v6 and the benchmark's 1,200 memories/attachments plus run-to-run variation. Do not extrapolate linear RAM from this to arbitrary vault sizes; streaming work is chunk-bounded but UI/Compose and SQLite page caches still consume device memory.
- Token timings are local Rust API calls; Android Keystore wrapping and file-picker/save interactions are platform work outside this benchmark.
- Battery impact is expected to come mainly from the foreground MCP service and active client requests; idle battery drain was not measurable in this environment. Stop the service when not needed.
- Release APK size and host binary size are rebuild-dependent; measure the final artifact in the release checklist.

## Scaling guidance

- Search cost is linear in the number of eligible memories for semantic/global scans; keyword search benefits from blind-token prefiltering. For very large vaults, use filters (folder, project, kind, layer) and page through UI lists with **Load more**.
- Capture/indexing cost grows with processing (tokenization, entities, vectors); capture with `run_processing` disabled in bulk imports where appropriate.
- Folder overview decrypts each folder field and is O(memories); for very large vaults prefer filtered/paged `memories.list` for per-folder browsing. `documents.list` is paged in Rust/Android rather than capped.
- Project graph queries are bounded by project membership; global graph queries scan eligible memories. Rust no longer imposes a default node/edge cap, but very large graphs still produce large JSON payloads and layout work over JNI; layout computations are force-iteration-adaptive and persisted, so navigating an already-laid-out scope avoids recomputation. If a huge graph feels heavy on a low-RAM device, use search/type filters, project scope, or the accessible lazy memory list.
- Projects, packages and backups have no arbitrary app-level size/count caps, but very large operations take time and disk space; expect long export/import times and temporary disk use. Split projects or move data in smaller batches if a low-RAM/low-storage device is under pressure. Operations expose progress and cancellation, and cancellation before commit/rename rolls back or removes temporary output. Do not run large operations while the phone is critically low on storage.
- Schema v6 migration is additive and runs once at vault open; back up first if you keep a valuable vault and are upgrading from an older build.
