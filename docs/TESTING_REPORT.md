# Testing report — v0.1.0 polish

Date of run: 2026-12-23. Environment: aarch64 Linux container on shared mobile hardware
(no Android device, emulator, adb, display, or Cloudflare account).

## Results summary

| Suite | Command | Result |
|---|---|---|
| Rust formatting | `cargo fmt --all -- --check` | Pass |
| Rust lint | `cargo clippy --workspace --all-targets -- -D warnings` | Pass (no warnings) |
| Rust unit tests | `cargo test --workspace` | **12 passed** |
| Rust integration tests | `cargo test --workspace` | **15 passed** (was 13; +2 regressions) |
| Worker tests | `node --experimental-strip-types test/worker.test.ts` | **63 assertions passed** |
| MCP compatibility harness | fresh release CLI server on 127.0.0.1:8766 + external client script | **31/31 checks passed** (baseline live server: 27/28) |
| Android release build | `./scripts/build-android.sh` + `gradle --no-daemon :app:assembleRelease` | **BUILD SUCCESSFUL** (lintVitalRelease included) |
| APK verification | `apksigner verify --verbose --print-certs` | Verifies; APK Signature Scheme v2 true; debug cert `043488bb...29c72` |
| Package inspection | arm64 `aapt2 dump badging` | `com.secretvault.app`, versionCode 1, versionName 0.1.0, arm64-v8a |
| JNI ELF | `readelf -l libsecretvault_jni.so` | LOAD segments aligned 0x4000 (16 KB compatible) |
| Host benchmarks | release CLI benchmark at 250 / 1,000 / 5,000 / 10,000 memories | Completed; see `PERFORMANCE_REPORT.md` |

## Rust test coverage

Existing suites (all passing) cover:

- field encryption at rest, wrong-key/tamper detection, blind tokens;
- CRUD, soft delete/restore, version history and restore;
- local processing: entities, decisions, duplicates, inferred relationships;
- search modes/ranking/visibility filters, snippets, source attribution;
- MCP protocol, 11 tools, resources/templates/prompts, scopes, locked denial, sensitive gating;
- local client token lifecycle, revocation, expiry, rate limits;
- attachments validation, encrypted storage, export;
- graph, project context, memory sources;
- encrypted backup export/import and conflict handling;
- sync export/apply/ack, conflict policy, locked-memory exclusion;
- audit log content-free guarantee;
- API dispatch envelope and error codes;
- loopback HTTP MCP auth, Host checks and body limits.

New regression tests:

1. `mcp_resources_list_advertises_readable_uris` — lists resources, asserts the decision collection
   is advertised in singular form, reads every advertised URI successfully, and checks the legacy
   plural alias remains readable.
2. `search_scans_beyond_recent_window_and_cache_invalidates_on_update` — inserts an older target,
   then 430 newer filler records, asserts the old memory is found in keyword/semantic/hybrid, then
   updates it and asserts new content is served and stale blind tokens/content are not returned.

## MCP compatibility test

The baseline harness (against the externally managed app server on 127.0.0.1:8765) passed 27/28
checks; the single failure was `resources/list` advertising `secretvault://collections/decisions`
while `resources/read` rejected it.

After the fix, a fresh vault and token were created with the release CLI, `secretvault mcp-http`
was started on 127.0.0.1:8766, and the same client harness (extended to read every advertised
resource and both singular/legacy plural collection URIs) passed **31/31**. The report is saved
at `docs/evidence/mcp-compatibility-after.json`; no token or credential is in the report.

The externally managed server on 8765 was not restarted with new code in this environment, so
live-app verification of the fixed URI requires rebuilding/reinstalling the APK or restarting
that server process; the source/CLI server verification above is the executed evidence.

## Worker tests

`cloudflare/test/worker.test.ts` passed 63 assertions under Node v24.23.0 with `node:sqlite`
(D1 shim) and in-memory R2, covering OAuth/DCR/PKCE/rotation/reuse revocation, sync/quota/
locked ingress drop/conflicts/cross-tenant isolation, remote MCP tools/resources/prompts,
sensitive/delete scope enforcement, account deletion wiping D1+R2. The Worker was **not
deployed**; no live Cloudflare test was run.

## Android build and artifact

- JNI cross-compile: `./scripts/build-android.sh` built `libsecretvault_jni.so` (2.1 MiB).
- Release APK: `android/app/build/outputs/apk/release/app-release.apk`, **10,139,528 bytes**,
  SHA-256 `53debf21b9263f49287811f3386e0c7e434001d41234d364cd4a042caaf21760`.
- Package/version preserved: `com.secretvault.app`, `versionName='0.1.0'`, `versionCode='1'`,
  `native-code: 'arm64-v8a'`, launchable `com.secretvault.app.MainActivity`.
- Signing: v2 verified with debug certificate `043488bb0d5b5872ad257f747dfd27fdd31b0b5c73c34eec57c129ab4a829c72`
  (sideload/evaluation only).
- ELF exports `nativeOpen/nativeCall/nativeClose/nativeVersion`; LOAD alignment 0x4000.

## Bugs found and verified by tests

See `BUG_REPORT.md`. Key testable fixes (MCP URI, search caps/cache) have automated Rust
regressions; Android layout/sound/chip/copy/theme fixes are compile-verified and source-reviewed
but cannot be runtime-verified without a device.

## Not run / limitations (explicit)

1. **No Android runtime tests:** no device/emulator/adb/display. Compose UI interactions, screen
   rendering/screenshots, navigation, touch targets, TalkBack, AndroidKeyStore wrap/unwrap,
   JNI calls on Android, share-sheet intents, file picker, and physical-device performance were
   not executed. No screenshots were captured.
2. **No JVM screenshot runner:** Paparazzi/Roborazzi/Robolectric are not in the offline Gradle
   cache and desktop layoutlib natives are not available for this aarch64 host; no fake renders
   were substituted.
3. **No Cloudflare deployment/live test:** no account credentials; Durable Objects, real D1/R2
   limits, live OAuth client flow, WAF/Turnstile/edge rules remain untested.
4. **No `cargo audit` / `npm audit`:** `cargo audit` is not installed and no network registry
   audit was performed; Worker has no runtime npm dependencies.
5. **No fuzzing/penetration test:** only unit/integration tests and the MCP protocol harness.
6. **No UI automation or accessibility scanner:** manual source review only.
