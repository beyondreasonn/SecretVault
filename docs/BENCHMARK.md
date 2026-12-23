> **Update (polish pass):** New host benchmarks at 250 / 1,000 / 5,000 / 10,000 memories with capture, cold/warm percentiles, global unfiltered search, storage and peak RSS are in `PERFORMANCE_REPORT.md` and raw JSON under `docs/evidence/bench-*.json`. The baseline 250-memory output below is preserved for history.

# Benchmark: v0.1.0 (Host Release Build)

Command:

```bash
cd rust
export PATH="$HOME/.cargo/bin:$PATH"
cargo run --release -p secretvault-cli -- benchmark --count 250 --queries 100
```

Environment: Linux aarch64 host (shared mobile hardware container, no Android device), release build, SQLite vault in temporary directory, 250 synthetic memories, 100 queries per retrieval mode, limit 10 results. Benchmark run during the v0.1.0 build session (timestamp ms `1798004619955`).

Raw output:

```json
{
  "bytes_per_memory": 15302.656,
  "capture_avg_ms": 62.844944372,
  "db_bytes": 3825664,
  "environment": {
    "note": "Release/benchmark timing on host; Android device timings not measured (no device available).",
    "os": "linux",
    "target_arch": "aarch64",
    "version": "0.1.0"
  },
  "memories": 250,
  "queries_per_mode": 100,
  "search": {
    "hybrid": {
      "avg_hits": 10.0,
      "max_ms": 11.653008,
      "mean_ms": 11.193245300000006,
      "p50_ms": 11.183477,
      "p95_ms": 11.528086,
      "samples": 100
    },
    "keyword": {
      "avg_hits": 10.0,
      "max_ms": 32.781133,
      "mean_ms": 10.366968759999999,
      "p50_ms": 9.880859000000001,
      "p95_ms": 11.985156,
      "samples": 100
    },
    "semantic": {
      "avg_hits": 10.0,
      "max_ms": 13.080664,
      "mean_ms": 9.795989439999998,
      "p50_ms": 9.746172000000001,
      "p95_ms": 10.012148999999999,
      "samples": 100
    }
  },
  "timestamp_ms": 1798004619955
}
```

Summary:

| Metric | Mean | p50 | p95 | Max |
|---|---:|---:|---:|---:|
| Keyword | 10.37 ms | 9.88 ms | 11.99 ms | 32.78 ms |
| Semantic (hashed n-grams) | 9.80 ms | 9.75 ms | 10.01 ms | 13.08 ms |
| Hybrid | 11.19 ms | 11.18 ms | 11.53 ms | 11.65 ms |
| Capture (avg) | 62.84 ms | — | — | — |

Storage: 3,825,664 bytes for 250 memories, ~15.3 KB/memory (includes ciphertext, blind-token index rows and SQLite overhead).

Caveats: single host, single dataset size, synthetic queries; debug run was much slower (mean ~82–87 ms search, ~130 ms capture), showing the importance of release builds. Android device latency is unmeasured. The `semantic` mode is deterministic hashed character/word n-gram cosine similarity, not a neural embedding model; the numbers measure speed, not semantic quality. No recall/precision ground-truth evaluation was performed because the synthetic dataset has no labeled relevance judgments.
