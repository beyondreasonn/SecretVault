> **Update (polish pass):** Current results are **12 unit + 15 integration Rust tests**, 63 Worker assertions, 31/31 MCP harness checks, and 250/1,000/5,000/10,000-memory host benchmarks. See `TESTING_REPORT.md`, `PERFORMANCE_REPORT.md` and `docs/evidence/`. The baseline record below is preserved for history.

# Testing & Verification

All results below were produced in this environment (aarch64 Linux container on shared mobile hardware; no Android device, emulator or adb).

## Rust workspace

```bash
cd rust
export PATH="$HOME/.cargo/bin:$PATH"
cargo test --workspace
```

Observed at baseline: **12 unit tests + 13 integration tests pass**, 0 failed.

Integration coverage (`rust/crates/secretvault-core/tests/integration.rs`):

1. Encryption at rest (raw DB/files do not contain plaintext; ciphertext fields don't leak).
2. CRUD, version history, restore version.
3. Processing: decision extraction/provenance, duplicates, entities, inferred relationships.
4. Search modes (keyword/semantic/hybrid), filters, snippets/source attribution.
5. MCP protocol/tools/resources/prompts, scope enforcement, locked-memory denial, sensitive gating.
6. Local client tokens, expiry/revocation, rate limits.
7. Attachments validation/storage/export.
8. Knowledge graph, project context, memory sources.
9. Encrypted backup export/import and conflicts.
10. Sync export/apply/ack, conflicts, locked exclusion.
11. Audit log does not contain memory content.
12. API dispatch (`ping`, vault/dashboard/tags/projects/memories/search/graph/etc.).
13. Loopback HTTP MCP: auth, Host checks, body limits.

Not covered by automated tests: Android Compose UI rendering/interaction, AndroidKeyStore wrap/unwrap on a real device, JNI end-to-end calls on Android, share-sheet intent handling on Android, real WorkManager/background behavior (not implemented), real Cloudflare deployment.

## Cloudflare Worker

```bash
cd cloudflare
npm test
# cloudflare worker tests: 63 assertions passed
```

Uses Node 24 (`--experimental-strip-types`) with `node:sqlite` as a D1-compatible shim and an in-memory R2 shim; applies `migrations/0001_init.sql` and invokes the Worker `fetch` handler. Covered: health and OAuth metadata, unauthenticated `/mcp` 401 challenge, account registration/validation, DCR redirect and sync-scope filtering, consent page, PKCE success/failure, single-use auth code, token exchange, sync push + locked ingress drop + ciphertext-at-rest assertion, remote MCP initialize/notification/batch semantics, 11 tools, 5 prompts, 3 resource templates, resources listing/read, locked search/get/resource denial, sensitive scope gating, tool arg validation, delete scope + confirm, refresh rotation + reuse family revocation, revocation endpoint, account deletion wiping D1+R2, stale-write conflict returning server copy, unknown collection rejection, tenant isolation.

Not covered: real Workers/Wrangler runtime, real D1/R2 limits and consistency, live DNS/TLS, an actual MCP client UI completing OAuth against a deployed gateway, Wrangler typecheck/build (no npm dev dependencies installed; plain Node strip-types execution works).

## Android APK artifact checks

Baseline artifact: `android/app/build/outputs/apk/release/app-release.apk` (10,128,552 bytes). Current polish APK: 10,139,528 bytes, SHA-256 `53debf21b9263f49287811f3386e0c7e434001d41234d364cd4a042caaf21760`.

- SHA-256: `c772f6cc3193b02f01c035ceb8ab6d6a0edfa5a944837d7d2f4f014466440bfe`
- `apksigner verify --verbose --print-certs`: Verifies; APK Signature Scheme v2: true (v1/v3/v3.1/v4 false); signer `CN=Android Debug` (`C=US, O=Android`), certificate SHA-256 `043488bb0d5b5872ad257f747dfd27fdd31b0b5c73c34eec57c129ab4a829c72`.
- `aapt2 dump badging` (arm64-host aapt2 from Gradle cache): `package: name='com.secretvault.app' versionCode='1' versionName='0.1.0' compileSdkVersion='36' targetSdkVersion='36'`; `application-label:'SecretVault'`; launchable activity `com.secretvault.app.MainActivity`; native-code `arm64-v8a`.
- APK contents include `classes.dex`, `classes2.dex`, `lib/arm64-v8a/libsecretvault_jni.so` (~2.1 MiB), `resources.arsc`, generated WAV sound cues, adaptive icon.
- JNI library (`readelf`): exports `Java_com_secretvault_app_core_NativeBridge_nativeOpen`, `..._nativeCall`, `..._nativeClose`, `..._nativeVersion`; LOAD segment alignment 0x4000 (16 KB page compatible).

## Host benchmark

See `docs/BENCHMARK.md` and `docs/RESEARCH_PAPER.pdf`. Running a release benchmark on the shared host gives keyword ~10.4 ms mean, semantic ~9.8 ms, hybrid ~11.2 ms over 250 memories with 100 queries per mode; these are host numbers, not device numbers.

## Reproducibility commands

```bash
# Rust tests
cd rust && cargo test --workspace

# Release benchmark
cargo run --release -p secretvault-cli -- benchmark --count 250 --queries 100

# Worker tests
cd ../cloudflare && npm test

# Android native build + APK
cd ..
./scripts/build-android.sh
cd android
export JAVA_HOME=/root/.toolchains/jdk17 ANDROID_HOME=/root/.toolchains/android-sdk
export PATH="$JAVA_HOME/bin:$HOME/.toolchains/gradle/gradle-9.6.0/bin:$PATH"
gradle --no-daemon :app:assembleRelease
```

## Honest gaps

1. No real-device Android runtime test; the UI/Keystore/JNI integration is unexecuted on Android.
2. No Cloudflare deployment; no live remote OAuth/MCP end-to-end test.
3. No neural embedding benchmark/evaluation; retrieval is deterministic lexical + hashed n-grams.
4. No accessibility audit with TalkBack/UiAutomator on device.
5. No fuzzing/penetration test or dependency CVE scan run in this environment (`cargo audit`/`npm audit` recommended in CI).
6. Benchmark uses one host and one synthetic dataset (250 memories); no statistical variance across devices or larger corpora.
