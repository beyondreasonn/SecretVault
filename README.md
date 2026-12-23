# SecretVault

**SecretVault** (working name during early exploration: *Mnema*) is a local-first, Rust-first Android personal AI memory vault. It encrypts memories at rest, exposes them to external AI clients exclusively through an MCP server (with explicit scopes and locked-memory exclusion), and offers an optional Cloudflare remote gateway for sync and remote MCP access.

> **Status: v0.1.0 engineering preview.** Host-side Rust tests, worker tests, and an APK build pass. The Android UI has **not** been run on a physical device or emulator in this environment. The Cloudflare Worker is implemented and tested against a local D1/R2 shim, **not deployed**. See [Limitations](#limitations).

## What is in this release

| Component | Location | State |
|---|---|---|
| Rust core (crypto, SQLite, blind-token + hashed n-gram retrieval, processing, graph, MCP, sync, backups, audit, loopback HTTP) | `rust/crates/secretvault-core` | Implemented; 12 unit + 13 integration tests pass |
| Rust CLI (`init`, `capture`, `search`, `mcp-stdio`, `mcp-http`, `benchmark`, …) | `rust/crates/secretvault-cli` | Implemented |
| Rust JNI facade (`api::dispatch`) | `rust/crates/secretvault-jni` | Implemented; arm64-v8a `.so` built |
| Android app (Kotlin + Jetpack Compose, 17 screens) | `android/` | Builds a signed release APK; runtime untested on device |
| Cloudflare Worker gateway (OAuth 2.1, remote MCP, D1+R2 sync) | `cloudflare/` | Implemented; 63 local assertions pass; not deployed |
| Research paper | `docs/RESEARCH_PAPER.pdf` | Generated from real measurements and cited sources |
| Delivery evidence | `docs/DELIVERY.md` | Verified release + Discord receipt (no webhook URL) |

## Architecture at a glance

```text
┌────────────────────────── Android phone ──────────────────────────┐
│ Jetpack Compose UI (17 screens)                                    │
│        │ NativeBridge (JNI, single JSON op dispatcher)             │
│        ▼                                                           │
│ Rust core ── SQLite (field ciphertext + blind tokens)             │
│   │  XChaCha20-Poly1305 field encryption                           │
│   │  HKDF-SHA256 subkeys, HMAC blind indexes, hashed n-grams       │
│   │  attachments encrypted at rest, audit log without contents     │
│   └─ local MCP server (stdio / loopback Streamable HTTP)           │
└───────────────────────────────┬────────────────────────────────────┘
                                │ opt-in, client excludes locked memories
                                ▼
┌──────────────── Cloudflare Worker gateway ────────────────────────┐
│ OAuth 2.1 PKCE S256 + DCR, short-lived access tokens, rotating     │
│ refresh tokens (reuse revokes family), scoped remote MCP (11 tools)│
│ D1 metadata + R2 AES-256-GCM ciphertext under gateway secret       │
└────────────────────────────────────────────────────────────────────┘
```

## Key design choices

- **Rust-first:** all substantive logic (storage, crypto, retrieval, processing, graph, MCP tool execution, sync, backup/restore, validation, HTTP) lives in Rust. Kotlin is a thin UI + JNI layer.
- **Local encryption:** per-vault 256-bit master key split with HKDF-SHA256 into encryption, blind-index and dedup subkeys. Field contents are encrypted with XChaCha20-Poly1305. On Android the master key is wrapped with an AndroidKeyStore AES-GCM key.
- **Retrieval:** encrypted HMAC blind-token matching for keyword search plus deterministic hashed character/word n-gram vector cosine for “semantic” search. This is **not** a neural embedding model; it is fast, offline, deterministic and dependency-free.
- **AI boundary:** MCP is the only external AI integration. Locked memories can never be read, updated or deleted by AI clients. Sensitive memories require an explicit `memory:read:sensitive` scope. AI-created memories default to `needs_review`. Every tool call is audited without memory content.
- **Honest cloud model:** the remote gateway uses **server-side application encryption**, not end-to-end encryption, because it must decrypt records to serve remote MCP tools. Locked memories never reach the gateway. Sync is opt-in.
- **Processing:** local deterministic heuristics only — decision extraction (`Decision:` lines become derived `decision`-layer memories with `source_ref=secretvault://memories/<id>` and a `derived_from` relation), duplicate detection by keyed content hash, entity extraction, and inferred (`confirmed=false`) relationships. Richer reasoning is delegated to MCP clients.

## Quick start (CLI)

```bash
cd rust
export PATH="$HOME/.cargo/bin:$PATH"

# Create a vault and key (default db ~/.secretvault/vault.db, key ~/.secretvault/key)
cargo run -p secretvault-cli -- init

# Capture, search, inspect
cargo run -p secretvault-cli -- capture --title "Apollo notes" --content "Decision: use methane engine." --project Apollo --tags rocket,engine
cargo run -p secretvault-cli -- search methane --mode hybrid
cargo run -p secretvault-cli -- list --limit 10

# Local MCP over stdio (for MCP clients that spawn a process)
cargo run -p secretvault-cli -- mcp-stdio

# Local loopback Streamable HTTP MCP (127.0.0.1 only)
cargo run -p secretvault-cli -- mcp-http --port 8765
```

Run `cargo run -p secretvault-cli -- --help` for all commands (`token`, `export`/`import` encrypted backups, `sync-export`, `project`, `graph`, `audit`, `benchmark`).

## Android build

Prerequisites used here: JDK 17, Gradle 9.6.0, Android SDK 36, NDK 28.2.13676358, Rust with `aarch64-linux-android` target, host clang 18.

```bash
# 1. Cross-compile the Rust JNI library for arm64-v8a
./scripts/build-android.sh
# (uses scripts/android-aarch64-clang.sh and copies libsecretvault_jni.so into android/app/src/main/jniLibs/arm64-v8a/)

# 2. Build the release APK (debug-key signed sideload build in this environment)
cd android
export JAVA_HOME=/root/.toolchains/jdk17
export ANDROID_HOME=/root/.toolchains/android-sdk
export PATH="$JAVA_HOME/bin:$HOME/.toolchains/gradle/gradle-9.6.0/bin:$PATH"
gradle --no-daemon :app:assembleRelease
```

Artifact: `android/app/build/outputs/apk/release/app-release.apk` (package `com.secretvault.app`, versionName `0.1.0`, versionCode `1`, min/target SDK 36, arm64-v8a only, ~9.66 MiB).

**Signing:** the release APK is signed with the Android debug keystore (`CN=Android Debug`, certificate SHA-256 `043488bb0d5b5872ad257f747dfd27fdd31b0b5c73c34eec57c129ab4a829c72`). This is suitable for sideloading and evaluation only; production distribution requires a private release keystore and Play/App Bundle signing. Installing requires allowing installs from unknown sources.

## Cloudflare gateway

```bash
cd cloudflare
# Local tests (Node 24 with node:sqlite + experimental-strip-types; no network needed)
npm test

# Deploy (requires Cloudflare account credentials; not performed here)
npx wrangler d1 create secretvault-db
npx wrangler r2 bucket create secretvault-blobs
# put the returned database_id into wrangler.toml
npx wrangler d1 migrations apply secretvault-db --remote
npx wrangler secret put DATA_ENCRYPTION_KEY   # base64 of 32 random bytes
npx wrangler deploy
```

See `docs/CLOUDFLARE.md` for endpoints, schema, OAuth flow, quotas and limits.

## Tests

```bash
cd rust && export PATH="$HOME/.cargo/bin:$PATH" && cargo test --workspace
cd ../cloudflare && npm test
```

Results from this environment:

- Rust: **12 unit + 13 integration tests pass** (`cargo test --workspace`), including encryption-at-rest, CRUD/versions/restore, processing/decisions/duplicates, all search modes/filters, MCP protocol/tools/resources/prompts/scopes/locked memories, token/rate limits, attachments, graph/context/sources, encrypted backup/import/conflicts, sync/ack/conflicts/locked exclusion, audit no-content leakage, API dispatch, loopback HTTP auth/host/body-limit.
- Cloudflare Worker: **63 assertions pass** (`npm test`) using an in-memory SQLite D1 shim and in-memory R2 shim: health/metadata, registration, DCR/PKCE, token rotation + reuse family revocation, sync/quota/conflict/cross-tenant checks, remote MCP initialize/tools/list/resources/prompts, 11 tools, locked-memory exclusion (including at ingress), sensitive scope gating, delete scope + confirm, account deletion wiping D1+R2.
- APK: built; `apksigner verify` passes v2; manifest/package inspected with an arm64 `aapt2`; JNI exports and 16 KB LOAD alignment checked with `readelf`.

## Benchmark (host, release build)

`cargo run --release -p secretvault-cli -- benchmark --count 250 --queries 100` on the aarch64 host (not a phone):

| Metric | Value |
|---|---|
| Vault size / 250 memories | 3,825,664 bytes (~15.3 KB/memory) |
| Capture average | 62.8 ms |
| Keyword search mean / p50 / p95 | 10.37 / 9.88 / 11.99 ms |
| Semantic (hashed n-gram) mean / p50 / p95 | 9.80 / 9.75 / 10.01 ms |
| Hybrid mean / p50 / p95 | 11.19 / 11.18 / 11.53 ms |

These are host measurements on shared mobile hardware; Android device performance is unmeasured. Full data: `docs/BENCHMARK.md`.

## Limitations

- **No real-device Android runtime test.** There is no emulator/device/adb in this environment. The APK builds and passes artifact inspection, but UI flows, KeyStore wrapping, share-sheet capture and JNI calls have not been exercised on a phone. Treat v0.1.0 as an evaluable engineering preview.
- **Cloudflare Worker is not deployed.** No Cloudflare credentials were available. It is tested locally against equivalent D1/R2 interfaces; real Workers runtime differences, real D1/R2 limits and live OAuth with a hosted MCP client remain to be validated.
- **Not end-to-end encrypted for cloud sync.** The gateway decrypts synced records server-side to serve remote MCP. Local-only usage keeps the master key on-device. Locked memories are excluded from sync by the client and dropped by the gateway.
- **Retrieval is lexical + hashed n-grams, not neural embeddings.** It is deterministic and offline, but semantic generalization is limited compared with embedding models.
- **Processing is heuristic.** Decision extraction, entities, duplicates and inferred links are deterministic local heuristics, not an LLM. Richer processing is intentionally left to MCP clients.
- **Debug-key signed sideload APK.** Not production-signed.
- **v0.1.0 scope:** single-user vault per database; no multi-user local accounts; no full background sync daemon (sync is explicit/API-driven from the app/CLI).

## Repository layout

```text
rust/                  Cargo workspace: core, cli, jni
android/               Kotlin + Jetpack Compose app, JNI lib, resources
cloudflare/            Worker gateway (TypeScript), D1 migration, tests
scripts/               Android cross-compile/build helpers, release verification
docs/                  Architecture, security/threat model, MCP, Cloudflare, privacy,
                       testing, benchmark, research paper (PDF + HTML), delivery evidence
```

## License / provenance

Private repository `beyondreasonn/SecretVault`. “Mnema” is retained only as the earlier working name/provenance; all code and releases use **SecretVault**.
