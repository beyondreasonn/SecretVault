# Performance

## Design measures

- **Rust release profile:** `opt-level = "s"`, LTO, single codegen unit, panic abort, stripped JNI `.so` (about 2.3 MB) to keep APK/RAM overhead low.
- **Bounded concurrency:** HTTP MCP uses a 4-worker pool with queue capacity 16; no unbounded thread-per-connection; SQLite writes are transactional.
- **Bounded memory:** 64 MiB derived-document cache per vault, dropped on lock and invalidated on updates; ZIP decompression reads bounded chunks and enforces byte/ratio limits; file-picker staging is bounded while streaming (16 MiB starter ZIP, 25 MB notes/attachments, 120 MiB backup read) and stale cache files are cleaned on repository startup.
- **Rust-side aggregate queries for UI lists:** `folders.list` (`Vault::folder_overview`) scans only folder/source/updated metadata, decrypts folder names in Rust and returns real folder counts instead of shipping up to 500 full memory records over JNI; `documents.list` (`Vault::list_documents`) filters documents server-side and decrypts only matching documents. Both replace Kotlin-side filtering/counting of `memories.list`.
- **Lazy/paginated UI:** screens load via `ActionRunner`/coroutines off the main thread (`VaultRepository` wraps JNI calls in `Dispatchers.IO`); lists request limits (e.g. 20–500) and render lazily; attachments and document content load on demand; temp-cache walks/deletes run on `Dispatchers.IO`; no telemetry/network libraries.
- **Search completeness with caching:** previous recency-window candidate caps were removed; older memories are included. The candidate scan selects lightweight metadata (no encrypted body) and loads/decrypts bodies only on cache miss, stops scanning after `offset + limit`, and folder-only views skip tag decryption. Added indexes cover project/layer and common filters. The derived-doc feature-cache hash no longer depends on ciphertext length.
- **Visual/asset budget:** five static ~34 KB Outfit subsets (~180 KB total) and 101 compact vector drawables (~404 KB total) replace Material Icons Core; illustrations are drawn with Compose Canvas (no bitmap assets). Static cosmic background/star field avoids animation loops.
- **Startup:** Compose graph is in-process over a single JNI JSON dispatcher; Rust vault opens only on unlock; service starting is deferred to user action unless boot recovery was explicitly enabled.

## Host measurements (Linux container, release build)

Measured on **2026-12-23** with `rust/target/release/secretvault benchmark --count N --queries 100` on this development environment (Linux aarch64 shared container, release profile, rusqlite 0.41.1 / bundled SQLite 3.54.1). This is the Rust core/CLI benchmark, not an Android UI/JNI measurement. Raw JSON is intentionally not committed to the repository; the synthetic workload is deterministic and reproducible with the command above.

| Memories | Capture avg / p95 (ms) | DB size | Peak RSS (host) | Indexing total | Local search p50 keyword / semantic / hybrid (ms) | Global search p50 k / s / h (ms) |
|---:|---:|---:|---:|---:|---:|---:|
| 250 | 6.22 / 19.52 | 3.67 MB | 9.0 MB | 1.56 s | 1.77 / 1.59 / 1.59 | 3.11 / 2.49 / 2.51 |
| 1,000 | 8.65 / 25.26 | 14.23 MB | 13.3 MB | 8.65 s | 4.64 / 2.87 / 2.85 | 14.69 / 7.03 / 6.65 |
| 5,000 | 25.05 / 51.60 | 70.85 MB | 36.8 MB | 125.24 s | 39.28 / 20.97 / 20.60 | 93.29 / 42.96 / 37.74 |

### UI aggregate queries (same benchmark runs, 20 samples each)

| Memories | `folders.list` p50 / p95 (ms) | `documents.list` p50 / p95 (ms) |
|---:|---:|---:|
| 250 | 0.28 / 0.33 | 0.29 / 0.32 |
| 1,000 | 1.10 / 1.63 | 0.64 / 0.78 |
| 5,000 | 12.01 / 13.87 | 9.09 / 9.53 |

Notes:

- Local search samples use `limit=10` plus a project filter; global search scans all eligible memories (`limit=10`, 25 queries per mode). Warm p50 excludes the first (cold) query; use the benchmark JSON output for cold/p95/max fields.
- The synthetic notes-only workload has no document-kind memories, so `documents.list` returns zero items there; its timing reflects the filtered query scan, not decrypting a full document list. The UI benefit is structural: Kotlin no longer fetches and filters up to 500 full memory rows, and real vaults only decrypt matching documents.
- Capture average/p95 includes processing/indexing work. The shared container is subject to CPU/IO contention, so absolute timings vary between runs; compare scaling and order of magnitude rather than treating these as phone benchmarks.
- These are **host** measurements in a shared container, **not** Android device measurements. Real phone latency, RAM, battery, thermal behavior and startup time depend on the device, Android version and thermal/battery state and were **not measured** here (no device/emulator/adb/display available).
- Battery impact is expected to come mainly from the foreground MCP service and active client requests; idle battery drain was not measurable in this environment. Stop the service when not needed to avoid keeping the process alive.

## Scaling guidance

- Search cost is linear in the number of eligible memories for semantic/global scans; keyword search benefits from blind-token prefiltering. For very large vaults, use filters (folder, project, kind, layer) and paginate UI lists.
- Capture/indexing cost grows with processing (tokenization, entities, vectors); capture with `run_processing` disabled in bulk imports where appropriate (starter import uses deterministic processing within one transaction).
- Folder overview decrypts each folder field and is O(memories); for very large vaults prefer `memories.list` filters for per-folder browsing. `documents.list` is capped at 500 most-recent items.
- Release APK size and host binary measurements are rebuild-dependent; verify the final artifact size/contents in the release checklist rather than relying on historical numbers.
