# Release Guide

## Version policy

- Package: `com.secretvault.app`
- `versionName`: `0.1.0`
- `versionCode`: `1`
- Repository visibility: private unless explicitly changed by the owner.
- Never commit signing keys, GitHub tokens, webhook URLs or other secrets. `dist/` and build outputs stay out of Git.
- The Starter Vault ZIP is no longer built, bundled or released.
- Current Rust verification: **15 core unit + 41 integration + 1 JNI unit tests**; schema version **6** (additive v6 graph-layout persistence on top of v5 project/graph SQLite boundaries).

## Build steps

The Android release build does **not** rebuild Rust automatically. Rebuild the JNI `.so` first so `jniLibs/` contains the current Rust core (streaming attachments/backups/packages, schema v6 graph layout, progress/cancel registry, pagination, hidden-endpoint/privacy-compatible APIs, `nativeIsOpen`, bounded graph scenes/node pages, scoped graphs/preferences, token lifecycle, Rust ZIP parsing, storage inventory/purge, project deletion and wipe, with no Starter code).

```bash
# Toolchain env used in this environment
export PATH="$HOME/.cargo/bin:$HOME/.toolchains/jdk17/bin:$HOME/.toolchains/gradle/gradle-9.6.0/bin:$HOME/.toolchains/android-sdk/platform-tools:$HOME/.toolchains/android-sdk/cmdline-tools/latest/bin:$PATH"
export JAVA_HOME="$HOME/.toolchains/jdk17"
export ANDROID_HOME="$HOME/.toolchains/android-sdk"

# 1. Rust formatting/lint and release tests (offline works with cached crates)
cd rust
cargo fmt --check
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
gradle --no-daemon --offline :app:compileReleaseKotlin
gradle --no-daemon --offline :app:assembleRelease
```

The release APK output is `android/app/build/outputs/apk/release/app-release.apk` (confirm the exact filename in the Gradle output).

## Release artifacts (`dist/`)

Copy and verify only artifacts that exist and passed tests:

- `SecretVault-0.1.0-arm64-release.apk` — engineering-preview APK signed with the Android debug key
- `SecretVault-0.1.0-source.tar.gz` — tracked source excluding build artifacts, private material and secrets:
  `git archive --format=tar.gz --prefix=SecretVault-0.1.0/ -o dist/SecretVault-0.1.0-source.tar.gz HEAD`
- `SHA256SUMS.txt` — checksums for the two files above

Only these three assets belong in the `v0.1.0` release. Remove obsolete release assets including `SecretVault-Starter-Vault-v1.0.0.zip`. Do not publish internal reports, private documents, design-review tooling, build outputs or credentials.

## Checksums

Generate after the final rebuild and clean commit:

```bash
cd dist
sha256sum SecretVault-0.1.0-arm64-release.apk \
  SecretVault-0.1.0-source.tar.gz > SHA256SUMS.txt
sha256sum -c SHA256SUMS.txt
```

## GitHub private release (`494104875`)

1. Verify `git status` clean, repository remains private, and the secret/private-material scan passes (including no tokens in tracked files, tag history or release notes).
2. Commit this pass, force-push the cleaned history to the private repository default branch (`master`), and move the annotated `v0.1.0` tag to the final commit (`git tag -f -a v0.1.0 -m 'SecretVault v0.1.0' <commit>` then force-push the tag). Never leave stale branches/tags containing removed private material, preview images or Starter assets.
3. Ensure the existing release ID `494104875` (`v0.1.0`) targets the final commit and contains only the three verified assets listed above. Delete obsolete assets before uploading replacements.
4. Upload assets using a short-lived credential via environment/credential helper; never print tokens or credentials.
5. Download or inspect remote asset metadata/sizes/checksums (`gh release view 494104875 --repo beyondreasonn/SecretVault --json assets,body,tagName,isDraft`) and verify release notes and checksums before claiming delivery.

## Post-release verification

- Confirm repository visibility is private and no sensitive paths/strings remain in the working tree, history, release assets or release notes.
- Confirm `https://discord.gg/csnXKkxdt` is the only community invite link in shipped docs/app copy.
- Inspect the APK contents: no Starter ZIP/assets, no private docs/tooling/credentials, arm64-v8a native library only, launcher adaptive/round/monochrome resources present, versionName `0.1.0` / versionCode `1`, size, signature scheme and checksum.
- Verify no preview bitmaps, screenshots or private documents are tracked or included in release assets.
- Confirm the portable package format version (`1`) and schema version (`6`) are consistent with `docs/PACKAGE_FORMAT.md` and release notes; current test counts are **15 core unit + 41 integration + 1 JNI unit**.
- Inspect the APK for the unified gem/keyhole launcher foreground/background/monochrome layers, notification icon, adaptive/round icon XML and Canvas-rendered in-app mark (the source tree also retains `ic_sv_gem.xml`; unused resources may be shrunk from the release APK); confirm no sound/WAV resources or legacy icon variations and no preview bitmaps are packaged.
- Confirm privacy/auth controls in the packaged release: no `FLAG_SECURE` (screenshots/recordings allowed), **Hide MCP connection details** default on/toggle, MCP endpoint reveal reset, hidden endpoint/port/snippets/flow/test details `[HIDDEN]` with **Reveal endpoint**/**Copy endpoint**, notification text **Endpoint hidden** without host/port/token, sensitive clipboard flag, private/low/silent/no-badge notification channel. Confirm ordinary titles, content, filenames, search fields and graph labels are not masked.
- Confirm Git history was rewritten and force-pushed with no `starter-vault/`, starter scripts/ZIPs, `launcher-icon-preview.png`, private notes/reports or credentials; personal copies stay outside the repository.
- Install APK on a real arm64 Android device where possible.
- Verify schema v6 migration from an earlier v3/v4/v5 vault (v5 relationship scope backfill/triggers and v6 graph-layout table, preserved memories/projects/attachments/tokens/preferences), unlock, vault creation, memory capture/search/edit, project creation, ZIP import preview/cancel/conflict-copy/future-version, generic ZIP import and unsupported-file warnings, streaming export privacy warning + save picker + progress/cancel, isolated project graph vs optional global graph with persisted stable positions, bounded scene/LOD reloads during pan/zoom, lazy paged memory list and no full-graph JSON path in the Android UI (legacy `graph` remains uncapped for CLI/MCP/export), graph selection/layouts/appearance persistence across restart, project delete summary/dialog/acknowledgement/progress/cancel and preserved unassigned memories/attachments, storage stats/stored-file deletion/trash restore-purge/empty-trash/temp-cache cleanup/delete-all-app-data with progress, folder/list pagination (**Load more**), **MCP Connections** hidden endpoint/reveal/copy/service/notification actions, token creation with expiry, one-time secret clearing, rotate, revoke, revoke-all, permanent delete, connection tester, LAN rejection, streaming backup export/import/cancel/restore and wipe. Confirm app sound effects are absent and haptics still work. Exercise MCP-only privacy masking/reveal on **MCP Connections** and **Connected clients** (endpoint/port/snippets/flow/test details), verify normal memory/search/document/graph content and filenames remain visible, and check reveal reset, allowed screenshots/recordings, notifications and clipboard.
- Test realistic large vaults, large files, large packages/backups, cancellation/interrupted operations, multiple screen sizes/font scales and low-RAM behavior; record measured RAM/CPU/storage/responsiveness honestly. New synthetic Rust tests/benchmark cover thousands of graph nodes, large streaming files/backups/packages, rollback and cancel; real-device performance and low-RAM behavior remain pending.
- Check `docs/PACKAGE_FORMAT.md` remains accurate if any package field, limit, conflict rule or format version changes. Never manually edit exported packages as a substitute for testing; use the Rust integration tests.
- Record honestly any checks not possible in the environment (for example no device/emulator/display available).
