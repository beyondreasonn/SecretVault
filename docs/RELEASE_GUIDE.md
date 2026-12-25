# Release Guide

## Version policy

- Package: `com.secretvault.app`
- `versionName`: `0.2.0`
- `versionCode`: `2`
- Repository visibility: public (`beyondreasonn/SecretVault`). Release tag `v0.2.0` is a normal published release (not a draft, not a prerelease) with strict SemVer-compatible tag naming so the in-app update checker can select it.
- Keep the existing `v0.1.0` tag/release (`494104875`) and its assets untouched. `v0.2.0` is published as a new coordinated release; never rewrite or force-push published history.
- Never commit signing keys, GitHub tokens, webhook URLs or other secrets. `dist/` and build outputs stay out of Git.
- Schema version remains **6** (additive v6 graph-layout persistence on top of v5 project/graph SQLite boundaries); v0.2.0 opens existing v6 vaults without destructive migration.
- Current Rust verification: **27 core unit + 43 integration + 1 JNI unit tests**; formatting and clippy clean. Controlled search A/B and final host snapshot are documented in `docs/PERFORMANCE.md` (host container only, not a phone).

## Build steps

The Android release build does **not** rebuild Rust automatically. Rebuild the JNI `.so` first so `jniLibs/` contains the current Rust core (update checker evaluation, search optimizations, stateless utilities, atomic exports, migration hardening, streaming storage/backups/packages, schema v6 graph layout, progress/cancel registry, pagination, hidden-endpoint/privacy-compatible APIs, `nativeIsOpen`, bounded graph scenes/node pages, scoped graphs/preferences, token lifecycle, Rust ZIP parsing, storage inventory/purge, project deletion and wipe).

```bash
# Toolchain env used in this environment
export PATH="$HOME/.cargo/bin:$HOME/.toolchains/jdk17/bin:$HOME/.toolchains/gradle/gradle-9.6.0/bin:$HOME/.toolchains/android-sdk/platform-tools:$HOME/.toolchains/android-sdk/cmdline-tools/latest/bin:$PATH"
export JAVA_HOME="$HOME/.toolchains/jdk17"
export ANDROID_HOME="$HOME/.toolchains/android-sdk"

# 1. Rust formatting/lint and release tests (offline works with cached crates)
cd rust
cargo fmt --all -- --check
cargo clippy --release --workspace --all-targets --offline -- -D warnings
cargo test --release --workspace --offline -- --test-threads=1

# 2. Build arm64 JNI library (updates tracked jniLibs/.so)
cd ..
bash scripts/build-android.sh

# 3. Verify the JNI library is current and Starter-free
nm -D android/app/src/main/jniLibs/arm64-v8a/libsecretvault_jni.so | grep -E 'nativeIsOpen|nativeCall'
! strings android/app/src/main/jniLibs/arm64-v8a/libsecretvault_jni.so | grep -qi 'starter'

# Optional host benchmark (single host snapshot; not a phone measurement)
./rust/target/release/secretvault benchmark --count 1200 --queries 60

# 4. Build the engineering-preview APK
# The current build.gradle.kts signs the release variant with the Android debug
# key (sideloadable preview; not a production key). For production distribution,
# configure a private release keystore outside the repository first.
cd android
/root/.toolchains/gradle/gradle-9.6.0/bin/gradle --no-daemon --offline :app:compileReleaseKotlin
/root/.toolchains/gradle/gradle-9.6.0/bin/gradle --no-daemon --offline :app:assembleRelease
```

The release APK output is `android/app/build/outputs/apk/release/app-release.apk` (confirm the exact filename in the Gradle output). Verify it before staging:

```bash
APK=android/app/build/outputs/apk/release/app-release.apk
"$ANDROID_HOME/cmdline-tools/latest/bin/apkanalyzer" manifest version-name "$APK"   # 0.2.0
"$ANDROID_HOME/cmdline-tools/latest/bin/apkanalyzer" manifest version-code "$APK"   # 2
"$ANDROID_HOME/cmdline-tools/latest/bin/apksigner" verify --verbose "$APK"          # v2 true
sha256sum "$APK"
unzip -l "$APK" | grep -E 'libsecretvault|classes.*dex|AndroidManifest'
```

Note: some SDK `aapt`/`aapt2` binaries in this environment cannot execute because their dynamic loader is unavailable; `apkanalyzer` and `apksigner` work and are the recommended manifest/signature checks.

## Release artifacts (`dist/`)

Stage only final artifacts that exist and passed tests. Keep the existing v0.1.0 files in `dist/` locally if desired, but only upload the three v0.2.0 files to the `v0.2.0` release:

- `SecretVault-0.2.0-arm64-release.apk` — engineering-preview APK signed with the Android debug key
- `SecretVault-0.2.0-source.tar.gz` — tracked source from the final release commit, excluding build artifacts, private material and secrets:
  `git archive --format=tar.gz --prefix=SecretVault-0.2.0/ -o dist/SecretVault-0.2.0-source.tar.gz HEAD`
- `SHA256SUMS.txt` — checksums for the two files above

Do not publish internal reports, private documents, design-review tooling, build outputs, test-only APKs or credentials. The `v0.1.0` release assets (`SecretVault-0.1.0-arm64-release.apk`, `SecretVault-0.1.0-source.tar.gz`, `SHA256SUMS.txt`) remain untouched in their own release.

## Checksums

Generate after the final rebuild and clean commit:

```bash
cd dist
sha256sum SecretVault-0.2.0-arm64-release.apk \
  SecretVault-0.2.0-source.tar.gz > SHA256SUMS.txt
sha256sum -c SHA256SUMS.txt
```

## Coordinated v0.2.0 publication

All development, testing, documentation and website edits must be finished locally before touching live GitHub or the download page.

1. Confirm `git status` is clean after one consolidated commit on `master`; verify tests, APK manifest/signature/hash, docs and the secret/private-material scan. Confirm local `v0.1.0` tag still points to `e6071cd725233c01eec07255c14432498b99f573` and is not moved.
2. Create annotated tag `v0.2.0` on the final commit and push `master` plus the tag once (`git push origin master v0.2.0`). Never force-push.
3. Create a **draft** GitHub release for tag `v0.2.0` with release notes (highlights, measured host search multipliers, upgrade/data-preservation notes, APK SHA-256, debug-signer warning, download links). Upload the APK, source archive and `SHA256SUMS.txt` in one batch; verify remote asset names/sizes and checksums, then publish the release (set draft false). If any upload fails, delete the draft and fix locally before retrying; do not leave a partial release live.
4. Push one consolidated `gh-pages` deployment commit updating `index.html` (version, APK/source filenames and sizes, APK/source SHA-256 values, release links, test counts, update-checker and search-speed notes) and any CSS changes. Keep the page static with no analytics/tracking.
5. Send one concise Discord webhook announcement with key improvements and the real measured host search multipliers (1.4×–3.9× median p50 across modes; state host-container, not phone). Never invent benchmark results.
6. Verify before claiming delivery: release is published with 3 assets and matching hashes; download URLs return HTTP 200 with correct sizes; live download page shows v0.2.0/checksums; Discord webhook returned success (HTTP 2xx/message id).

## Post-release verification

- Confirm repository is public, `master` and `v0.2.0` point to the final commit, `v0.1.0` release/tag/assets are unchanged, and no sensitive paths/strings remain in the working tree, release assets or release notes.
- Confirm `https://discord.gg/csnXKkxdt` is the only community invite link in shipped docs/app copy.
- Inspect the APK contents: no Starter ZIP/assets, no private docs/tooling/credentials, arm64-v8a native library only, launcher adaptive/round/monochrome resources present, versionName `0.2.0` / versionCode `2`, size, signature scheme and checksum.
- Verify no preview bitmaps, screenshots or private documents are tracked or included in release assets.
- Confirm the portable package format version (`1`) and schema version (`6`) are consistent with `docs/PACKAGE_FORMAT.md` and release notes; current test counts are **27 core unit + 43 integration + 1 JNI unit**.
- Inspect the APK for the unified gem/keyhole launcher foreground/background/monochrome layers, notification icon, adaptive/round icon XML and Canvas-rendered in-app mark (the source tree also retains `ic_sv_gem.xml`; unused resources may be shrunk from the release APK); confirm no sound/WAV resources or legacy icon variations and no preview bitmaps are packaged.
- Confirm privacy/auth controls in the packaged release: no `FLAG_SECURE` (screenshots/recordings allowed), **Hide MCP connection details** default on/toggle, MCP endpoint reveal reset, hidden endpoint/port/snippets/flow/test details `[HIDDEN]` with **Reveal endpoint**/**Copy endpoint**, notification text **Endpoint hidden** without host/port/token, sensitive clipboard flag, private/low/silent/no-badge notification channel. Confirm ordinary titles, content, filenames, search fields and graph labels are not masked.
- Confirm update-checker behavior in release assets: Account settings → Updates has **Check for Updates**, the release tag `v0.2.0` is stable SemVer and selected by `updates.evaluate`, draft/prerelease handling is correct, and links are restricted to the official GitHub repository. Note that on-device network behavior could not be runtime-verified here.
- Install APK on a real arm64 Android device where possible.
- Verify schema v6 migration from an earlier v3/v4/v5/v6 vault (v5 relationship scope backfill/triggers and v6 graph-layout table, preserved memories/projects/attachments/tokens/preferences), upgrade from v0.1.0, unlock, vault creation, memory capture/search/edit, project creation, ZIP import preview/cancel/conflict-copy/future-version, generic ZIP import and unsupported-file warnings, streaming export privacy warning + save picker + progress/cancel + non-overwriting/atomic behavior, isolated project graph vs optional global graph with persisted stable positions, bounded scene/LOD reloads during pan/zoom, lazy paged memory list and no full-graph JSON path in the Android UI (legacy `graph` remains uncapped for CLI/MCP/export), graph selection/layouts/appearance persistence across restart, project delete summary/dialog/acknowledgement/progress/cancel and preserved unassigned memories/attachments, storage stats/stored-file deletion/trash restore-purge/empty-trash/temp-cache cleanup/delete-all-app-data with progress, folder/list pagination (**Load more**), **MCP Connections** hidden endpoint/reveal/copy/service/notification actions, token creation with expiry, one-time secret clearing, rotate, revoke, revoke-all, permanent delete, connection tester, LAN rejection, streaming backup export/import/cancel/restore and wipe. Confirm app sound effects are absent and haptics still work. Exercise MCP-only privacy masking/reveal on **MCP Connections** and **Connected clients** (endpoint/port/snippets/flow/test details), verify normal memory/search/document/graph content and filenames remain visible, and check reveal reset, allowed screenshots/recordings, notifications and clipboard.
- Test realistic large vaults, large files, large packages/backups, cancellation/interrupted operations, multiple screen sizes/font scales and low-RAM behavior; record measured RAM/CPU/storage/responsiveness honestly. Synthetic Rust tests/benchmarks cover thousands of graph nodes, large streaming files/backups/packages, rollback and cancel; real-device performance and low-RAM behavior remain pending.
- Check `docs/PACKAGE_FORMAT.md` remains accurate if any package field, limit, conflict rule or format version changes. Never manually edit exported packages as a substitute for testing; use the Rust integration tests.
- Record honestly any checks not possible in the environment (for example no device/emulator/display available).
