# Release Guide

## Version policy

- Package: `com.secretvault.app`
- `versionName`: `0.1.0`
- `versionCode`: `1`
- Repository visibility: private unless explicitly changed by the owner.
- Never commit signing keys, GitHub tokens, webhook URLs or other secrets. `dist/` and build outputs stay out of Git.

## Build steps

```bash
# Toolchain env used in this environment
export PATH="$HOME/.cargo/bin:$HOME/.toolchains/jdk17/bin:$HOME/.toolchains/gradle/gradle-9.6.0/bin:$HOME/.toolchains/android-sdk/platform-tools:$HOME/.toolchains/android-sdk/cmdline-tools/latest/bin:$PATH"
export JAVA_HOME="$HOME/.toolchains/jdk17"
export ANDROID_HOME="$HOME/.toolchains/android-sdk"

# 1. Rust tests and formatting/lint
cd rust
cargo test --workspace
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings

# 2. Build arm64 JNI library (updates tracked jniLibs/.so)
cd ..
bash scripts/build-android.sh

# 3. Regenerate starter vault and bundle it
python3 scripts/build-starter-vault.py
cp dist/SecretVault-Starter-Vault-v1.0.0.zip android/app/src/main/assets/

# 4. Build the engineering-preview APK
# The current build.gradle.kts signs the release variant with the Android debug
# key (sideloadable preview; not a production key). For production distribution,
# configure a private release keystore outside the repository first.
cd android
gradle --no-daemon :app:assembleRelease
```

## Release artifacts (`dist/`)

Copy and verify only artifacts that exist and passed tests:

- `SecretVault-0.1.0-arm64-release.apk` — engineering-preview APK signed with the Android debug key
- `SecretVault-Starter-Vault-v1.0.0.zip` — deterministic fictional Starter Vault (11 categories, 12 templates, 33 notes)
- `SecretVault-0.1.0-source.tar.gz` — tracked source excluding build artifacts, private material and secrets:
  `git archive --format=tar.gz --prefix=SecretVault-0.1.0/ -o dist/SecretVault-0.1.0-source.tar.gz HEAD`
- `SHA256SUMS.txt` — checksums for the three files above

Only these four assets belong in the `v0.1.0` release. Do not publish internal reports, private documents, design-review tooling, build outputs or credentials.

## Checksums

Generate after the final rebuild and clean commit:

```bash
cd dist
sha256sum SecretVault-0.1.0-arm64-release.apk SecretVault-Starter-Vault-v1.0.0.zip \
  SecretVault-0.1.0-source.tar.gz > SHA256SUMS.txt
sha256sum -c SHA256SUMS.txt
```

## GitHub private release

1. Verify `git status` clean, repository remains private, and the secret/private-material scan passes.
2. Rewrite/push only the cleaned history to the private repository default branch (`master`). Do not leave stale branches/tags containing removed private material.
3. Ensure release `v0.1.0` points at the cleaned commit and contains only the four verified assets listed above. Delete obsolete assets before uploading replacements.
4. Upload assets using a short-lived credential via environment/credential helper; never print tokens.
5. Download or inspect remote asset metadata/sizes/checksums and verify the release notes before claiming delivery.

## Post-release verification

- Confirm repository visibility is private and no sensitive paths/strings remain in the working tree, history, release assets or release notes.
- Confirm `https://discord.gg/csnXKkxdt` is the only community invite link in shipped docs/app copy.
- Inspect the APK contents: no private docs, tooling, credentials or unused native architectures; record versionName/versionCode, size, signature scheme and checksum.
- Install APK on a real arm64 Android device where possible.
- Verify unlock, vault creation, starter ZIP picker/preview/import, memory search/edit, **MCP Connections** service/notification actions, token creation/revocation, connection tester, LAN rejection, backup export/restore and wipe.
- Record honestly any checks not possible in the environment (for example no device/emulator available).
