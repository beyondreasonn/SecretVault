# SecretVault

**Your private second brain, running on your phone.**

SecretVault is a free, local-first Android app for capturing notes, projects and documents in an encrypted vault you own. It is built around a Rust core with an on-device MCP server, so compatible AI clients on the same phone or private Wi-Fi can read and write your vault through scoped, audited tools — without an account, subscription, cloud gateway or public internet listener.

## What it does

- **Capture and organize** notes, ideas, projects, research notes, decisions, reviews and documents in encrypted folders.
- **Search locally** with keyword, semantic-style and hybrid retrieval — fast, offline and deterministic.
- **Host MCP on the phone** in an Android foreground service. Loopback `127.0.0.1` is the default; optional private-Wi-Fi LAN mode is explicitly gated and still requires a bearer token.
- **Control AI access** with per-client bearer tokens, least-privilege scopes, rate limits, revocation and an audit log that never records memory contents. Locked memories are never exposed to AI.
- **Import an organized Starter Vault** — 11 Second Brain categories, 12 reusable templates and clearly fictional sample notes in a validated, checksum-verified ZIP.
- **Export encrypted backups** with Argon2id + XChaCha20-Poly1305, or restore with conflict handling.
- **No hidden cloud**: no automatic cloud sync, no remote MCP gateway, no analytics or tracking.
- **17-screen cosmic-violet interface**: Outfit typography, original Canvas illustrations (gem, aurora mountains, rocket, shield, storage ring), Material Symbols Rounded icons, a central Capture FAB, truthful local-only labels and real Rust-backed counts/storage data.

## Why SecretVault

Most "AI memory" products are cloud services first. SecretVault keeps the vault, keys, retrieval and MCP runtime on your phone. Rust owns security-sensitive and substantive logic; Kotlin/Jetpack Compose handles only UI, Android lifecycle, the foreground service, notifications, permissions, Keystore wrapping, file picker/share and JNI.

## Get started

1. Download the release APK from the [v0.1.0 GitHub release](https://github.com/beyondreasonn/SecretVault/releases/tag/v0.1.0) and install it on an arm64 Android phone.
2. Open SecretVault and tap **Create encrypted vault**. The master key is generated on-device and wrapped by Android Keystore.
3. From **Vault**, import `SecretVault-Starter-Vault-v1.0.0.zip` using **Use bundled copy** or choose the ZIP from your files. Preview and validation happen before anything is written.
4. Open **MCP Connections** (from Home's local AI card), start the background service and create a scoped client token under **Connected clients**.
5. Follow [docs/AI_AGENT_SETUP.md](docs/AI_AGENT_SETUP.md) for the client you use. A local client on the same phone can use `http://127.0.0.1:8765/mcp`; a laptop/desktop client needs the explicit private-Wi-Fi **LAN mode** setting and the phone's private IP. ChatGPT/Claude web and mobile cloud connectors cannot reach a phone-local server, and SecretVault deliberately does not expose one publicly.

## Download in this release

- **APK:** `SecretVault-0.1.0-arm64-release.apk` (signed with the Android debug key as an engineering preview, not a production key)
- **Starter Vault ZIP:** `SecretVault-Starter-Vault-v1.0.0.zip`
- **Source archive:** `SecretVault-0.1.0-source.tar.gz`
- **Checksums:** `SHA256SUMS.txt`

All release files live on the [v0.1.0 release page](https://github.com/beyondreasonn/SecretVault/releases/tag/v0.1.0). Only artifacts verified by the build and tests are published.

## Starter Vault

The Starter Vault is an importable, fictional Second Brain template. It contains 33 Markdown notes across 11 categories (`Inbox`, `Personal Knowledge`, `Projects`, `Goals and Planning`, `Notes and Ideas`, `Research`, `Learning and Education`, `Work and Productivity`, `Reference Library`, `Daily and Weekly Reviews`, `Archive`) plus 12 reusable templates under `_Templates/`. Every file is UTF-8 Markdown, covered by `manifest.json` and `SHA256SUMS.txt`, and validated by Rust before extraction. See [docs/STARTER_VAULT.md](docs/STARTER_VAULT.md).

## Support

- Community and support: **https://discord.gg/csnXKkxdt**
- Issues: [github.com/beyondreasonn/SecretVault/issues](https://github.com/beyondreasonn/SecretVault/issues)

## Technical documentation

- [Architecture](docs/ARCHITECTURE.md)
- [AI agent / MCP setup guide](docs/AI_AGENT_SETUP.md)
- [MCP setup](docs/MCP_SETUP.md)
- [Android background service](docs/ANDROID_BACKGROUND_SERVICE.md)
- [Security & threat model](docs/SECURITY.md)
- [Starter Vault & ZIP import](docs/STARTER_VAULT.md)
- [Performance](docs/PERFORMANCE.md)
- [Design system](docs/DESIGN_SYSTEM.md)
- [Third-party references, assets & licenses](docs/ATTRIBUTIONS.md)
- [Release guide](docs/RELEASE_GUIDE.md)
- [Changelog](CHANGELOG.md)

## License

Apache License 2.0 — see [LICENSE](LICENSE).

## Status and honest limits

Version `0.1.0` (versionCode `1`), package `com.secretvault.app`. The Rust core, starter ZIP validation/import and MCP protocol behavior are covered by automated tests, and the Android release build is verified in this repository. This development environment has no Android device, emulator or display, so rendered UI, notifications, Keystore/JNI on-device behavior, battery use and real-device performance have **not** been visually or physically verified. Android/OEM battery policies can also stop the foreground service, so 24/7 uptime is not guaranteed. The current preview APK is signed with the Android debug key, not a production release key. See [docs/PERFORMANCE.md](docs/PERFORMANCE.md) for host measurements and verification limits, and [docs/ATTRIBUTIONS.md](docs/ATTRIBUTIONS.md) for bundled font/icon licenses.
