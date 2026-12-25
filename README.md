# SecretVault

**Your private second brain, running on your phone.**

SecretVault is a free, local-first Android vault for notes, projects and documents. Everything is encrypted on your device, substantive logic runs in Rust, and an optional on-device MCP server lets compatible local AI clients use your vault with scoped, revocable access — no account, subscription, cloud gateway or public internet listener.

**Website & downloads:** [beyondreasonn.github.io/SecretVault](https://beyondreasonn.github.io/SecretVault/)

**Release:** [v0.2.0](https://github.com/beyondreasonn/SecretVault/releases/tag/v0.2.0)

## Highlights

- **Encrypted at rest:** XChaCha20-Poly1305 fields and streaming `SVC1` attachments; the master key is wrapped by Android Keystore.
- **Rust core:** encryption, SQLite schema v6, search, graph layout, backups/packages, MCP/HTTP, progress and cancellation live in Rust. Kotlin/Compose is a thin Android shell.
- **Scalable knowledge graphs:** isolated project graphs plus an optional global overview, served as bounded Rust scene packets with level-of-detail and paged memory lists.
- **Offline search and lists:** keyword, semantic-style and hybrid search with mode-specific scoring, batched page fetches and a 12 MiB bounded LRU cache (1.4×–3.9× faster median p50 on the v0.2.0 host benchmark); paginated lists with explicit **Load more** controls.
- **Check for updates:** Account settings → Updates → **Check for Updates** queries public GitHub releases over HTTPS and compares semantic versions in Rust. No vault data is sent and updates are never downloaded or installed automatically.
- **Streaming backups & packages:** import/export portable project ZIPs and stream `SVK2`/encrypted `SVB2` backups with progress and cancel; file exports use verified atomic non-overwriting writes.
- **Local MCP server:** loopback `127.0.0.1` by default, optional private-Wi-Fi LAN mode, per-client scoped tokens, expiry, rotation, revocation, rate limits and content-free audit logs. MCP connection details are hidden on screen by default.
- **No hidden cloud:** no automatic cloud sync, analytics, tracking or remote gateway. Screenshots and screen recordings are allowed.

## Download

- **APK:** [SecretVault-0.2.0-arm64-release.apk](https://github.com/beyondreasonn/SecretVault/releases/download/v0.2.0/SecretVault-0.2.0-arm64-release.apk) — Android 8.0+ (API 26+), arm64-v8a, 5,239,100 bytes
- **Source archive:** [SecretVault-0.2.0-source.tar.gz](https://github.com/beyondreasonn/SecretVault/releases/download/v0.2.0/SecretVault-0.2.0-source.tar.gz)
- **Checksums:** [SHA256SUMS.txt](https://github.com/beyondreasonn/SecretVault/releases/download/v0.2.0/SHA256SUMS.txt)

This preview APK is signed with the Android debug key, so Android shows a development signer warning. Verify the checksum before installing.

SHA-256 of the APK: `706eb22fa2c22bdcf27cf38072ac14d3e775925465cf2b8eff3b59700927cec5`

v0.2.0 keeps schema v6 compatibility and preserves existing vault data when upgrading from v0.1.0. The previous v0.1.0 release remains available on GitHub.

## Quick start

1. Install the APK and open SecretVault, then tap **Create encrypted vault**.
2. Tap **+** on Home to capture a note, or open **Vault** to search and organize memories.
3. Open **Projects** to create or import a project and view its isolated graph.
4. Optional: open **MCP Connections**, start the local service and generate a scoped token for a compatible local AI client.

## Documentation

[User guide](docs/USER_GUIDE.md) · [AI/MCP setup](docs/AI_AGENT_SETUP.md) · [Architecture](docs/ARCHITECTURE.md) · [Security & threat model](docs/SECURITY.md) · [Performance](docs/PERFORMANCE.md) · [Package format](docs/PACKAGE_FORMAT.md) · [Changelog](CHANGELOG.md)

## Support

- Discord: https://discord.gg/csnXKkxdt
- Issues: https://github.com/beyondreasonn/SecretVault/issues

## License

Apache License 2.0 — see [LICENSE](LICENSE).
