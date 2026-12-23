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
cargo test --workspace --offline
cargo fmt --check
cargo clippy --workspace --all-targets --offline -- -D warnings

# 2. Build arm64 JNI library (updates tracked jniLibs/.so)
cd ..
bash scripts/build-android.sh

# 3. Regenerate starter vault and bundle it
python3 scripts/build-starter-vault.py
cp dist/SecretVault-Starter-Vault-v1.0.0.zip android/app/src/main/assets/

# 4. Build signed release APK (signing config from local.properties/keystore not in repo)
cd android
gradle --no-daemon :app:assembleRelease
```

## Release artifacts (`dist/`)

Copy and verify only artifacts that exist and passed tests:

- `SecretVault-0.1.0-arm64-release.apk`
- `SecretVault-Starter-Vault-v1.0.0.zip`
- `SecretVault-0.1.0-Research-Paper.pdf` (unchanged copy of `docs/RESEARCH_PAPER.pdf`, SHA-256 `42c21a2c36db9e7e52b4a96a669ba08ef9881aaabce534e6139b6a50c46501c0`)
- `SecretVault-0.1.0-source.tar.gz` (tracked source excluding build artifacts/secrets)
- `SHA256SUMS.txt`

## Checksums

Generate after final rebuild:

```bash
cd dist
sha256sum SecretVault-0.1.0-arm64-release.apk SecretVault-Starter-Vault-v1.0.0.zip \
  SecretVault-0.1.0-Research-Paper.pdf SecretVault-0.1.0-source.tar.gz > SHA256SUMS.txt
```

## GitHub private release

1. Verify `git status` clean and secret scan passes.
2. Push branch/commit to the private repository.
3. Upload verified APK, starter ZIP, paper PDF, source tarball, checksums and release notes to tag/release `v0.1.0` using a short-lived credential via environment/credential helper; never print tokens.
4. Download/verify remote asset sizes and checksums before claiming delivery.

## GitHub Pages

The separate SecretVault site (not combined with Henka) is built as static HTML under the Pages publishing location and uses the exact community URL `https://discord.gg/csnXKkxdt`. Only report a Pages URL after verifying it is enabled and reachable. GitHub Pages may require a public repository or a paid plan on a private repository; record the actual verified outcome honestly in the technical report.

## Discord report

- Use the existing reporting workflow/environment convention; never store, log or print a webhook URL.
- If a webhook is missing, send via the existing fallback channel or report the limitation; never fabricate delivery.
- Verify HTTP success and message id/response before recording a delivery receipt (without exposing the webhook).

## Post-release verification

- Install APK on a real arm64 Android device where possible.
- Verify unlock, vault creation, starter ZIP picker/preview/import, memory search/edit, background MCP service/notification actions, token creation/revocation, LAN rejection, backup export/restore and wipe.
- Record honestly any checks not possible in the environment.
