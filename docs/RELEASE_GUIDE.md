# Release Guide

## Version policy

- Package: `com.secretvault.app`
- `versionName`: `0.1.0`
- `versionCode`: `1`
- Repository visibility: private unless explicitly changed by the owner.
- Never commit signing keys, GitHub tokens, webhook URLs or other secrets. `dist/` and build outputs stay out of Git.
- The Starter Vault ZIP is no longer built, bundled or released.

## Build steps

The Android release build does **not** rebuild Rust automatically. Rebuild the JNI `.so` first so `jniLibs/` contains the current Rust core (including `nativeIsOpen`, scoped graphs, graph preferences, token lifecycle and portable package ZIP/Rust ZIP parsing, with no Starter code). Current Rust tests are 12 unit + 28 integration; schema version is 4.

```bash
# Toolchain env used in this environment
export PATH="$HOME/.cargo/bin:$HOME/.toolchains/jdk17/bin:$HOME/.toolchains/gradle/gradle-9.6.0/bin:$HOME/.toolchains/android-sdk/platform-tools:$HOME/.toolchains/android-sdk/cmdline-tools/latest/bin:$PATH"
export JAVA_HOME="$HOME/.toolchains/jdk17"
export ANDROID_HOME="$HOME/.toolchains/android-sdk"

# 1. Rust tests and formatting/lint (offline works with cached crates)
cd rust
cargo fmt --check
cargo clippy --workspace --all-targets --offline -- -D warnings
cargo test --release --workspace --offline

# 2. Build arm64 JNI library (updates tracked jniLibs/.so)
cd ..
bash scripts/build-android.sh

# 3. Verify the JNI library is current and Starter-free
nm -D android/app/src/main/jniLibs/arm64-v8a/libsecretvault_jni.so | grep -E 'nativeIsOpen|nativeCall'
! strings android/app/src/main/jniLibs/arm64-v8a/libsecretvault_jni.so | grep -qi 'starter'

# Optional host benchmark (single host snapshot; not a phone measurement)
./rust/target/release/secretvault benchmark --count 600 --queries 60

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
2. Commit the overhaul, force-push the cleaned history to the private repository default branch (`master`), and move the annotated `v0.1.0` tag to the final commit (`git tag -f -a v0.1.0 -m 'SecretVault v0.1.0' <commit>` then force-push the tag). Never leave stale branches/tags containing removed private material or Starter assets.
3. Ensure the existing release ID `494104875` (`v0.1.0`) targets the final commit and contains only the three verified assets listed above. Delete obsolete assets (including the Starter ZIP) before uploading replacements.
4. Upload assets using a short-lived credential via environment/credential helper; never print tokens or credentials.
5. Download or inspect remote asset metadata/sizes/checksums (`gh release view 494104875 --repo beyondreasonn/SecretVault --json assets,body,tagName,isDraft`) and verify the release notes and checksums before claiming delivery.

## Post-release verification

- Confirm repository visibility is private and no sensitive paths/strings remain in the working tree, history, release assets or release notes.
- Confirm `https://discord.gg/csnXKkxdt` is the only community invite link in shipped docs/app copy.
- Inspect the APK contents: no Starter ZIP/assets, no private docs/tooling/credentials, arm64-v8a native library only, launcher adaptive/round/monochrome resources present, versionName `0.1.0` / versionCode `1`, size, signature scheme and checksum.
- Verify `docs/assets/launcher-icon-preview.png` is labelled as a generated approximation (not a screenshot) and that no fabricated screenshots were added.
- Confirm the portable package format version (`1`) and schema version (`4`) are consistent with `docs/PACKAGE_FORMAT.md` and the release notes.
- Install APK on a real arm64 Android device where possible.
- Verify schema v4 migration from an earlier v3 vault (relationship project scope backfill, preserved memories/projects/attachments/tokens), unlock, vault creation, memory capture/search/edit, project creation, ZIP import preview/cancel/conflict-copy/future-version, generic ZIP import and unsupported-file warnings, export privacy warning + save picker, isolated project graph vs optional global graph, graph layout/appearance persistence across restart, dense/truncated graph totals, project delete behavior, folder/list views, **MCP Connections** service/notification actions, token creation with expiry, one-time secret clearing, rotate, revoke, revoke-all, permanent delete, connection tester, LAN rejection, backup export/restore and wipe.
- Check `docs/PACKAGE_FORMAT.md` remains accurate if any package field, limit, conflict rule or format version changes. Never manually edit exported packages as a substitute for testing; use the Rust integration tests.
- Record honestly any checks not possible in the environment (for example no device/emulator/display available).
