# Performance

## Design measures

- **Rust release profile:** `opt-level = "s"`, LTO, single codegen unit, panic abort, stripped JNI `.so` (about 2.3 MB) to keep APK/RAM overhead low.
- **Bounded concurrency:** HTTP MCP uses a 4-worker pool with queue capacity 16; no unbounded thread-per-connection; SQLite writes are transactional.
- **Bounded memory:** 64 MiB derived-document cache per vault, dropped on lock and invalidated on updates; ZIP decompression reads bounded chunks and enforces byte/ratio limits; file-picker staging is bounded while streaming (16 MiB starter ZIP, 25 MB notes/attachments, 120 MiB backup read) and stale cache files are cleaned on repository startup.
- **Lazy/paginated UI:** screens load via `ActionRunner`/coroutines; lists request limits (e.g. 200/500) and render lazily; attachments and document content load on demand; no telemetry/network libraries.
- **Search completeness with caching:** previous recency-window candidate caps were removed; older memories are included. The candidate scan selects lightweight metadata (no encrypted body) and loads/decrypts bodies only on cache miss, stops scanning after `offset + limit`, and folder-only views skip tag decryption. Added indexes cover project/layer and common filters. The derived-doc feature-cache hash no longer depends on ciphertext length.
- **Startup:** Compose graph is in-process over a single JNI JSON dispatcher; Rust vault opens only on unlock; service starting is deferred to user action unless boot recovery was explicitly enabled.

## Host measurements (Linux container, release build)

Measured on **2026-12-23** with `rust/target/release/secretvault benchmark --count N --queries 100` on this development environment (Linux aarch64 shared container, release profile, rusqlite 0.41.1 / bundled SQLite 3.54.1). This is the Rust core/CLI benchmark, not an Android UI/JNI measurement. Raw JSON is intentionally not committed to the repository; the synthetic workload is deterministic and reproducible with the command above.

| Memories | Capture avg / p95 (ms) | DB size | Peak RSS (host) | Indexing total | Local search p50 keyword / semantic / hybrid (ms) | Global search p50 k / s / h (ms) |
|---:|---:|---:|---:|---:|---:|---:|
| 250 | 10.68 / 32.12 | 3.64 MB | 8.9 MB | 2.67 s | 1.75 / 1.54 / 1.70 | 3.74 / 2.76 / 2.88 |
| 1,000 | 9.71 / 25.81 | 14.09 MB | 13.3 MB | 9.71 s | 5.13 / 3.03 / 3.10 | 15.43 / 7.37 / 7.64 |
| 5,000 | 26.94 / 50.18 | 70.66 MB | 36.6 MB | 134.70 s | 27.09 / 17.28 / 18.83 | 80.97 / 40.26 / 39.98 |

Notes:

- Local search samples use `limit=10` plus a project filter; global search scans all eligible memories (`limit=10`, 25 queries per mode). Warm p50 excludes the first (cold) query; use the benchmark JSON output for cold/p95/max fields.
- Capture average/p95 includes processing/indexing work. The shared container is subject to CPU/IO contention, so absolute timings vary between runs (for example, the 250-row run showed higher capture jitter than 1,000 rows); compare scaling and order of magnitude rather than treating these as phone benchmarks.
- These are **host** measurements in a shared container, **not** Android device measurements. Real phone latency, RAM, battery, thermal behavior and startup time depend on the device, Android version and thermal/battery state and were **not measured** here (no device/emulator/adb/display available).
- Battery impact is expected to come mainly from the foreground MCP service and active client requests; idle battery drain was not measurable in this environment. Stop the service when not needed to avoid keeping the process alive.

## Scaling guidance

- Search cost is linear in the number of eligible memories for semantic/global scans; keyword search benefits from blind-token prefiltering. For very large vaults, use filters (folder, project, kind, layer) and paginate UI lists.
- Capture/indexing cost grows with processing (tokenization, entities, vectors); capture with `run_processing` disabled in bulk imports where appropriate (starter import uses deterministic processing within one transaction).
- Release APK size and host binary measurements are rebuild-dependent; verify the final artifact size/contents in the release checklist rather than relying on historical numbers.
