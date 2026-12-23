# Performance

## Design measures

- **Rust release profile:** `opt-level = "s"`, LTO, single codegen unit, panic abort, stripped JNI `.so` to keep APK/RAM overhead low.
- **Bounded concurrency:** HTTP MCP uses a 4-worker pool with queue capacity 16; no unbounded thread-per-connection; SQLite writes are transactional.
- **Bounded memory:** 64 MiB derived-document cache per vault, dropped on lock and invalidated on updates; file-picker/import staging is bounded while streaming (25 MB notes/attachments, 120 MiB backup read) and stale cache files are cleaned on repository startup.
- **Rust-side aggregate queries for UI lists:** `folders.list` (`Vault::folder_overview`) scans only folder/source/updated metadata, decrypts folder names in Rust and returns real folder counts instead of shipping up to 500 full memory records over JNI; `documents.list` (`Vault::list_documents`) filters documents server-side and decrypts only matching documents. Both replace Kotlin-side filtering/counting of `memories.list`.
- **Scoped graph queries in Rust:** `graph` validates the requested project in SQL, filters `project_id` plus locked/sensitive flags in SQL, loads project metadata only for projects in scope, bulk-fetches entities/relationships with bounded `IN` queries and caps edges at `limit * 8`. The UI requests at most 90 nodes and excludes locked/sensitive memories by default. Project and global graphs share the same code path with explicit scope metadata, so a project graph never decrypts or ships unrelated projects' nodes.
- **Schema version 3 indexes:** additive indexes cover project/layer and common filter/graph lookups; the migration from v2 is additive and preserves existing memories/folders/projects (including clearing the old Starter folder label if present).
- **Lazy/paginated UI:** screens load via `ActionRunner`/coroutines off the main thread (`VaultRepository` wraps JNI calls in `Dispatchers.IO`); lists request limits and render lazily; attachments and document content load on demand; temp-cache walks/deletes run on `Dispatchers.IO`; no telemetry/network libraries.
- **Search completeness with caching:** previous recency-window candidate caps were removed; older memories are included. The candidate scan selects lightweight metadata (no encrypted body) and loads/decrypts bodies only on cache miss, stops scanning after `offset + limit`, and folder-only views skip tag decryption. The derived-doc feature-cache hash no longer depends on ciphertext length.
- **Graph rendering budget:** deterministic radial layout (no force simulation loop), `Canvas` remember-cached `Paint`/brushes and projected layout, label throttling/dedup on dense graphs, and an accessible lazy memory list beneath the canvas for large graphs.
- **Lifecycle/UI responsiveness:** `ActionRunner` cancels superseded work and ignores stale results so rapid tab/screen switching cannot queue stale JNI work; skeleton/list states avoid animation when reduced motion is active; `GraphScreen` uses remembered state and caps requested nodes.
- **Visual/asset budget:** five static ~34 KB Outfit subsets (~180 KB total) and 101 compact vector drawables (~404 KB total) replace Material Icons Core; illustrations are drawn with Compose Canvas (no bitmap assets); launcher icon layers are vectors; static cosmic background/star field avoids animation loops.
- **Startup:** Compose graph is in-process over a single JNI JSON dispatcher; Rust vault opens only on unlock; service starting is deferred to user action unless boot recovery was explicitly enabled.

## Host benchmark: before vs after overhaul

Captured on **2026-12-23** with the release CLI benchmark in the same aarch64 Linux shared container:

```bash
rust/target/release/secretvault benchmark --count 600 --queries 60
```

Both JSON captures use the same synthetic deterministic workload: 600 memories with tags, projects and decision lines; 60 timed queries per search mode (local project-filtered and global, `limit=10`); 20 samples each for `folders.list`/`documents.list`; 10 samples each for project and global graph queries. "Before" is baseline commit `8241190`; "after" includes the scoped graph rewrite, schema v3 indexes, Starter removal and UI/aggregate changes. Search cache is warm after the first (cold) query.

| Metric (600 memories) | Before p50 / p95 (ms) | After p50 / p95 (ms) | Change p50 / p95 |
|---|---:|---:|---:|
| Capture (mean 7.33 → 5.90 ms) | 6.02 / 19.32 | 4.42 / 19.99 | −27% / +3% (p95 noise) |
| Indexing total (600 captures) | 4,395 ms total | 3,540 ms total | −19% |
| Local search hybrid | 2.25 / 5.14 | 1.86 / 2.03 | −17% / −61% |
| Local search keyword | 2.32 / 5.00 | 2.49 / 3.62 | +7% / −28% |
| Local search semantic | 2.13 / 5.33 | 1.86 / 2.12 | −13% / −60% |
| Global search hybrid | 4.29 / 7.91 | 4.11 / 4.53 | −4% / −43% |
| Global search keyword | 6.84 / 9.62 | 6.69 / 7.62 | −2% / −21% |
| Global search semantic | 5.03 / 9.01 | 4.19 / 4.89 | −17% / −46% |
| `folders.list` | 0.679 / 2.031 | 0.679 / 0.746 | 0% / −63% |
| `documents.list` (0 items) | 0.410 / 0.448 | 0.464 / 0.522 | +13% / +17% (sub-ms) |
| Project graph (121 nodes, 276 edges) | 5.85 / 11.31 | 5.96 / 6.25 | +2% / −45% |
| Global graph (124 nodes, 379 edges) | 7.78 / 11.70 | 8.44 / 8.81 | +8% / −25% |
| Database size | 8,904,704 bytes | 9,338,880 bytes | +434,176 bytes (~4.9%) |
| Peak RSS | 11,668 KB | 11,636 KB | −32 KB |

Graph payload sizes were nearly unchanged (project 91,078 → 91,171 bytes; global 114,517 → 114,572 bytes) because the synthetic workload's project graph and global graph include most of the same synthetic records; the added scope/truncation metadata is tiny. The database growth comes from the additive schema v3 indexes. Capture mean improved and indexing time dropped ~19%, while p95 capture stayed around 20 ms. Keyword local p50 and global graph p50 rose slightly within run-to-run noise, while tail latencies (p95) dropped substantially across search and graph queries.

Notes and limits:

- These are **host** measurements in a shared container, **not Android phone measurements**. Absolute latency, RAM, battery, thermal behavior and UI/JNI startup time depend on the device, Android version and state and were **not measured** here (no device/emulator/adb/display available).
- Both captures are single-run snapshots ~16 minutes apart; the container shares CPU/IO and absolute timings vary between runs. Compare direction and order of magnitude, not exact percentages.
- Search samples use `limit=10`; local search applies a project filter and global search scans all eligible memories. Warm p50 excludes the first (cold) query; the raw JSON contains cold/p95/max fields and is not committed to the repository.
- The synthetic notes-only workload has no document-kind memories, so `documents.list` returns zero items; its sub-millisecond timing reflects the filtered query scan, not decrypting a full document list. The structural UI benefit is that Kotlin no longer fetches/filters up to 500 full memory rows.
- Battery impact is expected to come mainly from the foreground MCP service and active client requests; idle battery drain was not measurable in this environment. Stop the service when not needed.
- Release APK size and host binary size are rebuild-dependent; measure the final artifact in the release checklist.

## Scaling guidance

- Search cost is linear in the number of eligible memories for semantic/global scans; keyword search benefits from blind-token prefiltering. For very large vaults, use filters (folder, project, kind, layer) and paginate UI lists.
- Capture/indexing cost grows with processing (tokenization, entities, vectors); capture with `run_processing` disabled in bulk imports where appropriate.
- Folder overview decrypts each folder field and is O(memories); for very large vaults prefer `memories.list` filters for per-folder browsing. `documents.list` is capped at 500 most-recent items.
- Project graph queries are bounded by project membership and `max_nodes`; global graph queries scan all eligible memories. Very large graphs are truncated by the node/edge caps, with a truncation indicator in the UI.
