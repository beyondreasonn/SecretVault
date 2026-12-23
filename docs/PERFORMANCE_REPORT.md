# Performance report — v0.1.0 polish

## Environment and method

- **Host, not phone:** Linux `aarch64` shared mobile-hardware container (no Android device/emulator).
  All numbers are **host release-build** measurements, not device measurements.
- **Build:** `cargo build --release -p secretvault-cli`; Rust `0.1.0`, SQLite bundled.
- **Command:** `./target/release/secretvault benchmark --count N --queries 100` for
  `N = 250, 1000, 5000, 10000`.
- **Workload:** deterministic synthetic notes with 4 projects, 10 topics, tags, occasional
  `Decision:` lines and long-term layers. Each run starts from a fresh temporary vault and key.
- **What is timed:**
  - indexing/capture: all N captures including field encryption, blind tokens, processing,
    decision extraction and similarity links, measured per capture (and total wall time);
  - project-filtered search: 100 queries per mode (keyword/semantic/hybrid), `limit=10`,
    filter to one of 4 projects; the first query per mode is reported separately as `cold_ms`;
    mean/p50/p95/max are over the remaining warm samples;
  - global search: `queries/4 = 25` unfiltered queries per mode over every eligible memory,
    run after the project-filtered pass (so these are warm); `candidates` confirms full scan;
  - storage: SQLite DB + attachments directory on disk;
  - memory: process `VmHWM` (peak RSS) from `/proc/self/status`.
- Raw evidence: `docs/evidence/bench-{250,1000,5000,10000}.json`.

## Summary across vault sizes

### Project-filtered search (mean / p50 / p95 / max ms)

| Size | Mode | Mean | p50 | p95 | Max | First query (cold) |
|---:|---|---:|---:|---:|---:|---:|
| 250 | Keyword | 1.58 | 1.44 | 2.04 | 3.38 | 2.8 |
| 250 | Semantic | 1.38 | 1.35 | 1.53 | 1.68 | 1.3 |
| 250 | Hybrid | 1.29 | 1.28 | 1.49 | 1.74 | 1.7 |
| 1,000 | Keyword | 4.80 | 4.52 | 5.75 | 11.12 | 11.1 |
| 1,000 | Semantic | 2.70 | 2.67 | 2.89 | 3.53 | 3.1 |
| 1,000 | Hybrid | 2.53 | 2.54 | 2.65 | 2.76 | 2.6 |
| 5,000 | Keyword | 35.28 | 30.90 | 44.04 | 184.10 | 184.1 |
| 5,000 | Semantic | 15.88 | 15.70 | 17.16 | 18.97 | 16.3 |
| 5,000 | Hybrid | 17.69 | 17.20 | 21.33 | 23.02 | 17.1 |
| 10,000 | Keyword | 78.71 | 58.94 | 72.17 | 672.41 | 672.4 |
| 10,000 | Semantic | 40.76 | 39.30 | 49.20 | 57.50 | 36.4 |
| 10,000 | Hybrid | 39.30 | 38.47 | 42.49 | 98.57 | 43.1 |

### Global unfiltered search (all eligible memories; mean / p95 / max ms)

| Size | Mode | Candidates | Mean | p95 | Max |
|---:|---|---:|---:|---:|---:|
| 250 | Keyword | 250 | 2.81 | 3.57 | 4.95 |
| 250 | Semantic | 250 | 2.12 | 2.21 | 2.25 |
| 250 | Hybrid | 250 | 2.10 | 2.17 | 2.17 |
| 1,000 | Keyword | 1,000 | 12.71 | 14.18 | 14.69 |
| 1,000 | Semantic | 1,000 | 7.06 | 7.20 | 8.03 |
| 1,000 | Hybrid | 1,000 | 7.01 | 7.33 | 7.34 |
| 5,000 | Keyword | 5,000 | 129.73 | 149.20 | 152.11 |
| 5,000 | Semantic | 5,000 | 65.54 | 72.65 | 82.31 |
| 5,000 | Hybrid | 5,000 | 62.96 | 67.16 | 67.53 |
| 10,000 | Keyword | 10,000 | 235.07 | 391.64 | 734.88 |
| 10,000 | Semantic | 10,000 | 121.44 | 133.00 | 159.90 |
| 10,000 | Hybrid | 10,000 | 117.40 | 126.27 | 131.19 |

### Indexing, storage and memory

| Memories | Indexing total | Capture mean | Capture p95 / max | DB size | Bytes / memory | Peak RSS |
|---:|---:|---:|---:|---:|---:|---:|
| 250 | 2.42 s | 9.69 ms | 17.02 / 23.10 ms | 3.56 MiB | 14,845 B | 7.3 MiB |
| 1,000 | 13.71 s | 13.71 ms | 25.17 / 56.00 ms | 14.17 MiB | 14,848 B | 13.3 MiB |
| 5,000 | 162.77 s | 32.55 ms | 52.66 / 1,466.5 ms | 70.79 MiB | 14,848 B | 36.9 MiB |
| 10,000 | 471.04 s | 47.10 ms | 85.45 / 1,511.7 ms | 141.86 MiB | 14,848 B | 67.5 MiB |

Notes:
- Capture/indexing is the dominant cost and grows super-linearly with vault size on this
  synthetic workload (9.7 ms → 47.1 ms mean at 10k; occasional 1.5 s outliers, likely SQLite
  write/checkpoint or GC pauses on the shared host). Full-vault blind-index maintenance and
  automatic local processing are the main contributors; this was not micro-optimized further in
  this pass and is a clear target for a future incremental/batched import path.
- Search scales roughly with candidate count: keyword prefiltering uses the blind-token index
  but still scans matched ids; semantic/hybrid decrypt-then-cache every eligible memory once
  and then score cached features. The 64 MiB cache holds all 10k synthetic derived docs
  (peak RSS 67.5 MiB) and is dropped on lock.
- Keyword global search has high tail latency (p95 392 ms, max 735 ms at 10k) due to large
  `IN (...)`/`EXISTS` token-index scans plus ranking of many matches; semantic/hybrid are more
  stable.
- Storage is ~14.85 KB per synthetic memory including ciphertext, blind-token rows, versions,
  relationships and SQLite overhead, linear with size.
- Proper percentiles are reported for warm samples. The cold/first-query number includes
  decrypting and tokenizing candidates into the derived-doc cache; it is a one-time cost per
  session/data subset.

## Before vs after (250 memories, host release)

| Metric | Baseline v0.1.0 (`3bc9c46`) | Polish branch | Change |
|---|---:|---:|---:|
| Capture average | 62.84 ms | 9.69 ms | ~6.5x faster |
| Keyword mean / p95 | 10.37 / 11.99 ms | 1.58 / 2.04 ms | ~6.6x faster mean |
| Semantic mean / p95 | 9.80 / 10.01 ms | 1.38 / 1.53 ms | ~7.1x faster mean |
| Hybrid mean / p95 | 11.19 / 11.53 ms | 1.29 / 1.49 ms | ~8.7x faster mean |
| DB bytes / memory | 15,303 B | 14,845 B | ~3% smaller |

The improvement comes from batching writes in a single transaction, removing repeated
decryption/tag queries via the derived-doc cache, tokenizer/vectorizer allocation reductions,
and removing the old recency-cap query pattern. Baseline at 1,000+ was not recorded with the
old binary; the new 1k–10k numbers are the reproducible reference going forward.

Caveats:
- Single host (shared mobile-hardware container), single synthetic dataset, one run per size.
- **No Android device measurements were possible** (no device/emulator). Rust core speed is
  expected to differ on ARM phones due to CPU, storage speed, Keystore/UI overhead and memory
  pressure; treat these as host upper-bound/reference numbers only.
- "Semantic" is deterministic hashed word/character n-gram cosine, not a neural model; these
  numbers measure latency, not retrieval quality.
- Benchmark query set uses synthetic repeated topics; real vaults with more diverse text may
  have different cache/token distributions.
