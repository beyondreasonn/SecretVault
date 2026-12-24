# Performance

## Design measures

- **Rust release profile:** `opt-level = "s"`, LTO, single codegen unit, panic abort, stripped JNI `.so` to keep APK/RAM overhead low.
- **Bounded concurrency:** HTTP MCP uses a 4-worker pool with queue capacity 16; no unbounded thread-per-connection; SQLite writes are transactional.
- **Bounded memory:** 64 MiB derived-document cache per vault, dropped on lock and invalidated on updates. Android file-picker/import staging streams in 32 KiB chunks with a 25 MB attachment limit, 256 MB package archive limit and 120 MiB backup read limit; stale cache files are cleaned on repository startup.
- **Rust-side aggregate queries for UI lists:** `folders.list` (`Vault::folder_overview`) scans only folder/source/updated metadata, decrypts folder names in Rust and returns real folder counts instead of shipping up to 500 full memory records over JNI; `documents.list` (`Vault::list_documents`) filters documents server-side and decrypts only matching documents.
- **Scoped graph queries in Rust:** `graph` validates the requested project in SQL, filters `project_id` plus locked/sensitive flags in SQL, counts eligible in-scope memories, loads project metadata only for projects in scope, bulk-fetches entities/relationships with bounded `IN` queries and caps edges at `limit * 8`. `max_nodes` is clamped to `10..=500`; the UI requests 500 and excludes locked/sensitive memories by default. When truncated, `total_nodes` reports eligible memories plus loaded project/entity nodes so the truncation pill is honest rather than reporting only the returned page. Project and global graphs share the same code path, so a project graph never decrypts or ships unrelated projects' nodes.
- **Schema version 5 migration:** additive v4 `relationships.project_id` column, `graph_preferences` table (encrypted preferences per project/global scope) and `idx_relationships_project` index, plus v5 SQLite triggers. The migration backfills only legacy relationships whose endpoints share one real project; existing memories, folders, projects, versions, attachments, tokens and backups remain intact. Legacy cross-project relationship rows are not deleted but are excluded from scoped graphs and blocked for new writes. Schema v5 triggers enforce relationship endpoint/project boundaries on insert/update, clean relationships/scope and preferences when projects are deleted or memories move/purge, and validate graph-preference scopes even outside the Rust API.
- **Relationship boundary enforcement:** relationships can only connect two memories in the same project (or both unassigned). Explicit `add_relationship` rejects cross-boundary links, inferred relationships skip them, moving a memory deletes newly crossing relationships, SQLite triggers enforce the same invariants at the database layer, and deleting a project removes its graph links/preferences while leaving memories and attachments preserved and unassigned.
- **Storage inventory and deletion:** `storage.stats` walks attachment metadata and sizes in Rust; `storage.attachments` returns stored-file metadata ordered by size for the UI; individual deletion removes DB metadata transactionally before unlinking the encrypted blob; trash purge rejects active memories and removes only trashed records and their files; empty-trash runs in bounded transactions. These operations avoid shipping attachment bytes over JNI and keep delete semantics in Rust.
- **Portable ZIP handling in Rust:** package export/import and generic ZIP ingestion live in Rust (`packages.rs`) using `zip` with only the `deflate-flate2-zlib-rs` feature. ZIP entries are validated from the central directory and streamed for size/CRC checks; entries are **never extracted to disk**. Input is bounded by 256 MB archive, 384 MB total extracted, 28 MB per entry, 4,000 entries, 3,500 files, 100:1 compression ratio, 20,000 memories, 10,000 attachments, 50,000 relationships and 50,000 versions. Export writes a temp archive, verifies it with the same scan/checksum path and atomically renames it; attachments are decrypted/verified one at a time. Large packages remain bounded by these limits, though JSON payloads for the upper caps can still be sizable on a low-RAM phone; no on-device peak-RAM measurement was possible here.
- **Token lifecycle in Rust:** tokens are `sv_` + 256 random bits. Only a SHA-256 hash and token prefix are stored; secrets are never logged or written to audit entries. Rotation atomically replaces the hash/prefix, clears last-used and returns a new secret once; revocation, bulk revocation and permanent deletion invalidate immediately; deletion also removes related rate-limit buckets. Android clears the one-time secret state and clipboard (when copied) on dismiss/dispose/revoke/rotate.
- **Graph rendering budget:** four deterministic layouts (Force, Hierarchy, Radial, Clusters). The Force layout uses a spatial grid to consider nearby pairs instead of O(n²) all-pairs repulsion and adapts iterations downward as node count grows (42 at ≤60 nodes, 24 at ≤120, 10 at ≤220, 5 at ≤340, 3 above). Graph JSON is parsed once into immutable models; colors, labels, visibility and related-node sets are precomputed. Pan/zoom state lives in an isolated holder consumed by dedicated canvas/zoom composables so gesture recomposition does not rebuild the whole screen. The canvas caches Paint/objects, thins labels on dense graphs, draws straight low-cost edges without glow/edge labels on heavy edge sets (>180 edges), and keeps an accessible lazy memory list beneath the canvas. Appearance settings open in a modal dialog instead of adding a long card column. Preferences are debounced and persisted in Rust per project/global scope; animation respects reduced motion. No device-side Compose profiler measurement was possible here.
- **Search completeness with caching:** previous recency-window candidate caps were removed; older memories are included. The candidate scan selects lightweight metadata (no encrypted body) and loads/decrypts bodies only on cache miss, stops scanning after `offset + limit`, and folder-only views skip tag decryption. The derived-doc feature-cache hash no longer depends on ciphertext length.
- **UI lifecycle/cancellation:** `ActionRunner` cancels superseded work and suppresses stale results so rapid tab/screen switching cannot queue stale JNI work. Import/export create a cache cancel marker checked by Rust between bounded steps; imports roll back and delete newly written attachment files on cancellation/error; exports delete their temp archive. Screen disposal requests cancellation and startup cleanup removes stale marker/package/export temp files. Skeleton/list states avoid animation when reduced motion is active.
- **Visual/asset budget:** five static ~34 KB Outfit subsets (~180 KB total) and 101 compact vector drawables (~404 KB total) replace Material Icons Core; illustrations are drawn with Compose Canvas (no bitmap assets); launcher icon layers are vectors; static cosmic background/star field avoids animation loops.
- **Startup:** Compose graph is in-process over a single JNI JSON dispatcher; Rust vault opens only on unlock; service starting is deferred to user action unless boot recovery was explicitly enabled.

## Host benchmark: current code snapshot

Captured on **2026-12-23** with the release CLI benchmark in the same aarch64 Linux shared container:

```bash
rust/target/release/secretvault benchmark --count 600 --queries 60
```

Workload: 600 synthetic deterministic memories with tags, projects and decision lines; 60 timed queries per search mode (local project-filtered and global, `limit=10`); 20 samples each for `folders.list`/`documents.list`; 10 samples each for project and global graph queries; 3 package exports of the 150-memory `Alpha` project plus one import into a fresh target vault; 10 graph-preference save/get samples; token create/list/rotate/revoke-all/delete operations. Search cache is warm after the first (cold) query. This is a **single host snapshot**, not a controlled before/after A/B; host background load and new benchmark sections mean small deltas should not be treated as optimization claims.

| Metric (600 memories, host) | Result |
|---|---:|
| Capture mean / p50 / p95 / max | 6.44 / 4.81 / 20.73 / 36.04 ms |
| Indexing total (600 captures) | 3,865 ms |
| Local search hybrid p50 / p95 | 1.77 / 1.90 ms |
| Local search keyword p50 / p95 | 2.23 / 4.22 ms |
| Local search semantic p50 / p95 | 1.87 / 2.40 ms |
| Global search hybrid p50 / p95 | 4.04 / 4.29 ms |
| Global search keyword p50 / p95 | 5.12 / 5.91 ms |
| Global search semantic p50 / p95 | 4.20 / 4.36 ms |
| `folders.list` p50 / p95 | 0.64 / 0.71 ms (1 item, 116-byte payload) |
| `documents.list` (0 items) p50 / p95 | 0.44 / 0.50 ms (21-byte payload) |
| Project graph (121 nodes, 450 edges) p50 / p95 | 6.39 / 6.83 ms (129,784-byte payload) |
| Global graph (124 nodes, 360 edges) p50 / p95 | 8.30 / 8.59 ms (110,364-byte payload) |
| Package export (150 memories, 60,291-byte ZIP) p50 / p95 (3 samples) | 40.71 / 43.84 ms |
| Package import (same ZIP into fresh vault, no attachments) | 98.28 ms |
| Graph preferences save p50 / p95 | 0.16 / 0.28 ms |
| Graph preferences get p50 / p95 | 0.05 / 0.06 ms |
| Tokens: create 10 total / list / rotate / revoke all / delete | 1.36 / 0.09 / 0.19 / 0.16 / 0.16 ms |
| Database size | 9,588,736 bytes |
| Peak RSS (`VmHWM` of benchmark process) | 14,292 KB |

Notes and limits:

- These are **host** measurements in a shared container, **not Android phone measurements**. Absolute latency, RAM, battery, thermal behavior and UI/JNI startup time depend on device, Android version and state and were **not measured** here (no device/emulator/adb/display available).
- The synthetic notes-only workload has no document-kind memories and no attachments, so `documents.list` returns zero items and package export/import timings cover JSON memories/relationships/preferences but not attachment encryption/decryption. Attachment bounds and encryption paths are covered by integration tests, not by this benchmark.
- Peak RSS includes the benchmark's second in-memory vault used for package import and the extra ZIP/token work; it is not directly comparable to the earlier algorithm-only snapshot. Database size is 9,588,736 bytes, consistent with additive schema v5 trigger/preferences/index changes plus small run-to-run storage variation.
- Graph timings use `max_nodes=120, include_sensitive=true` for the benchmark workload; the Android UI requests 500 and excludes locked/sensitive. Dense-graph integration coverage creates 140 memories with 70 chain relationships and verifies truncation metadata at a lower cap and complete retrieval at 500; UI layout correctness/perceived smoothness cannot be measured without a device.
- Token timings are local Rust API calls; Android Keystore wrapping and file-picker/save interactions are platform work outside this benchmark.
- Battery impact is expected to come mainly from the foreground MCP service and active client requests; idle battery drain was not measurable in this environment. Stop the service when not needed.
- Release APK size and host binary size are rebuild-dependent; measure the final artifact in the release checklist.

## Scaling guidance

- Search cost is linear in the number of eligible memories for semantic/global scans; keyword search benefits from blind-token prefiltering. For very large vaults, use filters (folder, project, kind, layer) and paginate UI lists.
- Capture/indexing cost grows with processing (tokenization, entities, vectors); capture with `run_processing` disabled in bulk imports where appropriate.
- Folder overview decrypts each folder field and is O(memories); for very large vaults prefer `memories.list` filters for per-folder browsing. `documents.list` is capped at 500 most-recent items.
- Project graph queries are bounded by project membership and `max_nodes` (max 500 from the UI); global graph queries scan eligible memories. Very large graphs are truncated by node/edge caps, with an honest truncation count and the accessible memory list still available. The force layout intentionally reduces iterations on large graphs; radial/hierarchical/cluster layouts are linear or near-linear and may be preferable for hundreds of nodes.
- Project packages are bounded by the archive/entry/count limits above. For projects near the 384 MB/3,500-file/20,000-memory ceilings, expect long export/import times and high temporary memory/disk use; split projects or export fewer attachments if a low-RAM device is under pressure. Import/export cancellation is checked between bounded steps, and large operations should not be run while the phone is critically low on storage.
- Schema v5 migration is additive and runs once at vault open; back up first if you keep a valuable vault and are upgrading from an older build.
