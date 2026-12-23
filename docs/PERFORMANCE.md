# Performance

## Design measures

- **Rust release profile:** `opt-level = "s"`, LTO, single codegen unit, panic abort, stripped JNI `.so` (~2.3 MB) to keep APK/RAM overhead low.
- **Bounded concurrency:** HTTP MCP uses a 4-worker pool with queue capacity 16; no unbounded thread-per-connection; SQLite writes are transactional.
- **Bounded memory:** 64 MiB derived-document cache per vault, dropped on lock and invalidated on updates; ZIP decompression reads bounded chunks and enforces byte/ratio limits; file-picker staging capped at 16 MiB.
- **Lazy/paginated UI:** screens load via `ActionRunner`/coroutines; lists request limits (e.g. 200/500) and render lazily; attachments and document content load on demand; no telemetry/network libraries.
- **Search completeness with caching:** previous recency-window candidate caps were removed; older memories are included and cached derived docs avoid repeated decryption/tokenization.
- **Startup:** Compose graph is in-process over a single JNI JSON dispatcher; Rust vault opens only on unlock; service starting is deferred to user action unless boot recovery was explicitly enabled.

## Real measurements (host container, current build)

Measured on **2026-12-23** with `rust/target/release/secretvault benchmark --count N --queries 100` on this development environment (Linux aarch64 shared container, release profile). Raw JSON is in `docs/evidence/bench-{250,1000,5000,10000}.json`.

| Memories | Capture avg / p95 (ms) | DB size | Peak RSS (host) | Indexing total | Search p50 keyword / semantic / hybrid (ms) | Global search p50 k/s/h (ms) |
|---:|---:|---:|---:|---:|---:|---:|
| 250 | 5.32 / 15.71 | 3.56 MB | 9.1 MB | 1.33 s | 1.66 / 1.38 / 1.33 | 3.06 / 2.39 / 2.40 |
| 1,000 | 7.93 / 19.78 | 14.07 MB | 13.7 MB | 7.93 s | 5.16 / 2.79 / 2.80 | 14.92 / 7.66 / 7.83 |
| 5,000 | 25.24 / 45.96 | 70.18 MB | 39.9 MB | 126.18 s | 29.97 / 17.61 / 16.98 | 89.69 / 62.35 / 45.47 |
| 10,000 | 41.33 / 73.70 | 139.75 MB | 69.6 MB | 413.26 s | 46.98 / 28.79 / 31.29 | 150.61 / 80.76 / 81.17 |

Notes:

- Query samples include first cold query; global search scans all eligible memories; local search includes project/scope context in the synthetic workload.
- These are **host** measurements in a shared container, **not** Android device measurements. Real phone latency, RAM, battery, thermal behavior and startup time depend on the device, Android version and thermal/battery state and were **not measured** here (no device/emulator/adb/display available).
- Battery impact is expected to come mainly from the foreground MCP service and active client requests; idle battery drain was not measurable in this environment. Stop the service when not needed to avoid keeping the process alive.

## Scaling guidance

- Search cost is linear in the number of eligible memories for semantic/global scans; keyword search benefits from blind-token prefiltering. For very large vaults, use filters (folder, project, kind, layer) and paginate UI lists.
- Capture/indexing cost grows with processing (tokenization, entities, vectors); capture with `run_processing` disabled in bulk imports where appropriate (starter import uses deterministic processing within one transaction).
