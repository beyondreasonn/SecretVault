# SecretVault

**Your private second brain, running on your phone.**

SecretVault is a free, local-first Android app for capturing notes, projects and documents in an encrypted vault you own. It is built around a Rust core with an on-device MCP server, so compatible AI clients on the same phone can read and write your vault through scoped, audited tools — without an account, subscription, cloud gateway or public internet listener.

## What it does

- **Capture and organize** notes, ideas, projects, research, decisions, reviews and documents in encrypted folders.
- **Search locally** with keyword, semantic-style and hybrid retrieval — fast, offline and deterministic.
- **Host MCP on the phone** in an Android foreground service. Loopback `127.0.0.1` is the default; optional private-Wi-Fi LAN mode is explicitly gated and still requires a bearer token.
- **Control AI access** with per-client bearer tokens, least-privilege scopes, rate limits, revocation and an audit log that never records memory contents. Locked memories are never exposed to AI.
- **Import an organized Starter Vault** — 11 Second Brain categories, 12 reusable templates and clearly fictional sample notes in a validated, checksum-verified ZIP.
- **Export encrypted backups** with Argon2id + XChaCha20-Poly1305, or restore with conflict handling.
- **No hidden cloud**: no automatic cloud sync, no remote MCP gateway, no analytics or tracking.

## Why SecretVault

Most "AI memory" products are cloud services first. SecretVault keeps the vault, keys, retrieval and MCP runtime on your phone. Rust owns security-sensitive and substantive logic; Kotlin/Jetpack Compose handles only UI, Android lifecycle, the foreground service, notifications, permissions, Keystore wrapping, file picker/share and JNI.

## Get started

1. Download the release APK from the [v0.1.0 GitHub release](https://github.com/beyondreasonn/SecretVault/releases/tag/v0.1.0) and install it on an arm64 Android phone.
2. Open SecretVault and tap **Create encrypted vault**. The master key is generated on-device and wrapped by Android Keystore.
3. From **Vault**, import `SecretVault-Starter-Vault-v1.0.0.zip` using **Use bundled copy** or choose the ZIP from your files. Preview and validation happen before anything is written.
4. Open **MCP connections**, start the background service and create a scoped client token under **Connected clients**.
5. Point a local MCP client at the shown endpoint with `Authorization: Bearer <token>`.

## Download in this release

- **APK:** `SecretVault-0.1.0-arm64-release.apk`
- **Starter Vault ZIP:** `SecretVault-Starter-Vault-v1.0.0.zip`
- **Checksums:** `SHA256SUMS.txt`

All release files live on the [v0.1.0 release page](https://github.com/beyondreasonn/SecretVault/releases/tag/v0.1.0). Only artifacts verified by the build and tests are published.

## Starter Vault

The Starter Vault is an importable, fictional Second Brain template. It contains 33 Markdown notes across 11 categories (`Inbox`, `Personal Knowledge`, `Projects`, `Goals and Planning`, `Notes and Ideas`, `Research`, `Learning and Education`, `Work and Productivity`, `Reference Library`, `Daily and Weekly Reviews`, `Archive`) plus 12 reusable templates under `_Templates/`. Every file is UTF-8 Markdown, covered by `manifest.json` and `SHA256SUMS.txt`, and validated by Rust before extraction. See [docs/STARTER_VAULT.md](docs/STARTER_VAULT.md).

## Support

- Community and support: **https://discord.gg/csnXKkxdt**
- Issues: [github.com/beyondreasonn/SecretVault/issues](https://github.com/beyondreasonn/SecretVault/issues)

## Technical documentation

- [Architecture](docs/ARCHITECTURE.md)
- [MCP setup](docs/MCP_SETUP.md)
- [Android background service](docs/ANDROID_BACKGROUND_SERVICE.md)
- [Security & threat model](docs/SECURITY.md)
- [Starter Vault & ZIP import](docs/STARTER_VAULT.md)
- [Performance](docs/PERFORMANCE.md)
- [Design system](docs/DESIGN_SYSTEM.md)
- [Development skills](DEVELOPMENT_SKILLS.md)
- [Release guide](docs/RELEASE_GUIDE.md)
- [Technical report](docs/TECHNICAL_REPORT.md)
- [Changelog](CHANGELOG.md)
- [Original research paper (PDF, unchanged)](docs/RESEARCH_PAPER.pdf)

## Status and honest limits

Version `0.1.0` (versionCode `1`), package `com.secretvault.app`. The Rust core, starter ZIP validation/import, MCP protocol behavior and Android release build are covered by automated tests in this repository. This development environment has no Android device, emulator or display, so rendered UI, notifications, Keystore/JNI on-device behavior, battery use and real-device performance have **not** been visually or physically verified. Android/OEM battery policies can also stop the foreground service, so 24/7 uptime is not guaranteed. See the [technical report](docs/TECHNICAL_REPORT.md) for details.
