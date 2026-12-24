# SecretVault

**Your private second brain, running on your phone.**

SecretVault is a free, local-first Android app for capturing notes, projects and documents in an encrypted vault you own. It is built around a Rust core with an on-device MCP server, so compatible AI clients on the same phone or private Wi-Fi can read and write your vault through scoped, audited tools — without an account, subscription, cloud gateway or public internet listener.

**Website & downloads:** https://beyondreasonn.github.io/SecretVault/


## What it does

- **Capture and organize** notes, ideas, projects, research notes, decisions, reviews and large documents in encrypted folders. There are no arbitrary app-level caps on upload size, file count, memory count or vault size; storage is limited by your device and the streaming formats.
- **Keep projects separate** with isolated per-project knowledge graphs, plus an explicitly opt-in **Global graph** overview when you want to see everything together. **Rust owns graph generation, layout and bounded scene packets**: a compact cached snapshot serves viewport/LOD-bounded `graph.scene` packets and paged `graph.nodes` lists to Android (default 700 nodes/1,400 edges, lazy 50-row pages) while the uncapped legacy `graph` remains for CLI/MCP/export; deterministic golden-spiral starting positions with organic jitter, spatial-grid Force, Hierarchy, Radial and Clusters layouts, degree-based level-of-detail metadata, and per-scope/per-layout coordinates persisted in SQLite schema v6 so pan/zoom and navigation do not recompute or jump. Locked and sensitive memories are excluded by default.
- **Work comfortably at scale** — search, memories, documents, review, audit, storage and project context use Rust offset pagination with explicit **Load more** controls and `LazyColumn` lists instead of arbitrary caps. Large searches, graph snapshot/scene loading, deletions, attachment copies, package import/export and backup export/import report staged progress and can be cancelled promptly; superseded graph reloads request Rust cancellation immediately and duplicate running operations are rejected.
- **Delete safely** — deleting a project asks for explicit acknowledgement and explains that its graph links and saved graph settings are removed while its memories and attachments stay in the vault as unassigned items. **Storage** separates temporary cache cleanup from permanent deletion, lets you page through stored files, restore or permanently remove trashed memories, and has a separately confirmed destructive option to delete all app data.
- **Import and export projects as portable ZIPs** owned by Rust: pick a ZIP, validate it as untrusted input, preview counts, rename/change accent, and import as a new independent project (Markdown/TXT/PDF/DOCX/images preserved, unsupported files kept as encrypted attachments, folders and links turned into a navigable graph). Export streams records and attachments directly into a verified, checksummed package; import/preview streams JSON and validates archive structure, CRC, sizes and checksums without materialising whole arrays. Conflicts import as a separate copy or can be cancelled, never silently overwritten.
- **Search locally** with keyword, semantic-style and hybrid retrieval — fast, offline and deterministic.
- **Protect private MCP connection details on screen** — **Hide MCP connection details** is on by default and masks the MCP endpoint, port, setup snippets, flow diagram and connection-test output with `[HIDDEN]`. A dedicated **Reveal endpoint** control reveals them for the current session only; reveal resets when you leave the screen or app or lock the vault. Ordinary vault content, filenames, previews, search fields and graph labels are not masked. Screenshots and screen recordings are allowed; sensitive copies use Android's sensitive-clipboard flag, and the MCP foreground notification never shows the endpoint, host, port or tokens. Masking complements encryption at rest; it is not a substitute for it.
- **Stream encrypted backups**: exports use a sequential length-prefixed `SVK2` stream (optionally wrapped as an `SVB2` encrypted chunked stream with Argon2id + XChaCha20-Poly1305) and import streams records/attachments transactionally with rollback and progress/cancel. Legacy JSON and JSON-string backups remain importable. Blank-passphrase exports are clearly labelled unencrypted.
- **Host MCP on the phone** in an Android foreground service. Loopback `127.0.0.1` is the default; optional private-Wi-Fi LAN mode is explicitly gated and still requires a bearer token. The endpoint is hidden by default with dedicated **Reveal endpoint** and **Copy endpoint** controls, and setup snippets/flow diagrams are masked until revealed.
- **Control AI access** with per-client bearer tokens (one-time secrets hashed at rest), least-privilege scopes, optional expiry, rotation, individual revoke, revoke-all, permanent deletion with confirmation, rate limits and an audit log that never records memory contents. Locked memories are hidden from AI, search and graphs by default.
- **No hidden cloud**: no automatic cloud sync, no remote MCP gateway, no analytics or tracking. Official Claude/ChatGPT consumer mobile apps cannot connect directly to a phone-local MCP server; [docs/AI_AGENT_SETUP.md](docs/AI_AGENT_SETUP.md) documents the verified limits, local/private-Wi-Fi clients that do work, and free offline copy/share/backup alternatives.
- **17-screen cosmic-violet interface**: one unified three-facet gem/keyhole mark on the launcher, notification and in-app brand spots; Outfit typography; Material Symbols Rounded icons; minimalist spacing/typography-led layouts for small screens and large font scales; visual feedback with optional haptics and **no app sound effects**; responsive layouts; reduced-motion support; a central Capture FAB and real Rust-backed counts/storage data.

## Why SecretVault

Most "AI memory" products are cloud services first. SecretVault keeps the vault, keys, retrieval, graph layout and persistence, streaming crypto, backup/package processing, pagination, progress/cancel registry and MCP runtime on your phone. Rust owns security-sensitive and substantive logic — encryption, SQLite/schema v6, validation, search, graph generation/layout/indexing, attachments, streaming backups and packages, MCP protocol/authorization, HTTP and background service handles. Kotlin/Jetpack Compose handles only UI, navigation, lifecycle, Android APIs (Keystore, notifications, file picker/share) and a thin JNI bridge.

## Quick start (beginner friendly)

No account, email or cloud sign-in is needed. SecretVault works fully offline; AI setup is optional.

1. Download `SecretVault-0.1.0-arm64-release.apk` from the [v0.1.0 GitHub release](https://github.com/beyondreasonn/SecretVault/releases/tag/v0.1.0) and install it on an arm64 Android phone (Android 8.0 / API 26 or newer). This engineering preview is signed with the Android debug key, so Android will show an unknown/development signer warning.
2. Open **SecretVault** and tap **Create encrypted vault**. A random 256-bit master key is generated on the phone and wrapped by Android Keystore. On later launches tap **Unlock vault**.
3. On **Home**, tap the central **+** button to open **Quick capture**, write your note, pick a **Type** and **Layer** if you want, then tap **Capture memory**.
4. Open the **Vault** tab to see **Knowledge Vault**, real folder labels and **All memories**. Use **Search** to try **Keyword**, **Semantic** or **Hybrid** search. Lists page in with **Load more** buttons.
5. Open the **Projects** tab and tap **New project** to create a project, or **Import ZIP** to preview and import a project ZIP. Open the project and tap **View graph** to see its isolated **Project graph**; open **Layout & appearance** to customize it; pan/zoom loads bounded Rust scenes and the memory list loads in 50-row pages. Tap the **Graph** tab (or **Global graph** in **Knowledge Vault**) for the optional **Global graph** overview across all projects. Open a project and tap **Export ZIP** to save a portable copy after reviewing the privacy warning.
6. Make a backup from **Account settings → Backup & transfer → Backup & restore**. Type a **Backup passphrase** of 12+ characters so the primary button changes to **Export encrypted backup** (blank shows **Export plain backup** and an unencrypted warning), then save the streaming file somewhere safe. Progress and **Cancel** are shown while exporting/importing large vaults and attachments.
7. Optional AI setup: open **Home → Connect a local AI** (or **MCP Connections**), tap **Start service**, then **Connected clients → Generate new token**. Choose scopes and optional expiry, copy the token immediately (it is shown once), and follow [docs/AI_AGENT_SETUP.md](docs/AI_AGENT_SETUP.md). The endpoint is masked as `[HIDDEN]` by default; tap **Reveal endpoint** or **Copy endpoint** when configuring a local client. Existing tokens show prefix, scopes, creation, expiry and last use; rotate, revoke, revoke all or delete permanently when needed.

The complete step-by-step guide with explanations of every term, actual screen/button names and troubleshooting is in [docs/USER_GUIDE.md](docs/USER_GUIDE.md).

## Download in this release

- **APK:** `SecretVault-0.1.0-arm64-release.apk` (arm64-v8a; signed with the Android debug key as an engineering preview, not a production key)
- **Source archive:** `SecretVault-0.1.0-source.tar.gz`
- **Checksums:** `SHA256SUMS.txt`

All release files live on the [v0.1.0 release page](https://github.com/beyondreasonn/SecretVault/releases/tag/v0.1.0) and the [download website](https://beyondreasonn.github.io/SecretVault/). Only artifacts verified by the build and tests are published. The old Starter Vault ZIP is no longer part of the app, repository or release.

## Documentation

- [User guide (beginner to advanced)](docs/USER_GUIDE.md)
- [Architecture](docs/ARCHITECTURE.md)
- [Portable project package format](docs/PACKAGE_FORMAT.md)
- [AI agent / MCP setup guide](docs/AI_AGENT_SETUP.md)
- [MCP setup quick reference](docs/MCP_SETUP.md)
- [Android background service](docs/ANDROID_BACKGROUND_SERVICE.md)
- [Security & threat model](docs/SECURITY.md)
- [Performance](docs/PERFORMANCE.md)
- [Design system](docs/DESIGN_SYSTEM.md)
- [Third-party references, assets & licenses](docs/ATTRIBUTIONS.md)
- [Release guide](docs/RELEASE_GUIDE.md)
- [Changelog](CHANGELOG.md)

## Support

- Community and support: **https://discord.gg/csnXKkxdt**
- Issues: [github.com/beyondreasonn/SecretVault/issues](https://github.com/beyondreasonn/SecretVault/issues)

## License

Apache License 2.0 — see [LICENSE](LICENSE).

## Status and honest limits

Version `0.1.0` (versionCode `1`), package `com.secretvault.app`. Automated Rust unit/integration tests (**15 core unit + 41 integration + 1 JNI unit**), formatting/clippy checks, a host benchmark and the Android Kotlin compile/release APK build are the verification performed in this repository. Rust schema v6 adds persisted graph layout coordinates on top of the sqlite-enforced project/graph boundaries and backs project deletion, storage inventory, individual file deletion, trash purge, paged lists, streaming attachments/backups/packages, operation progress/cancellation and full app-data wipe. The private repository history was rewritten to remove legacy/private files and the history was force-pushed before this release. This development environment has no Android device, emulator or display, so rendered UI/touch interaction, gestures, notifications, Keystore/JNI on-device behavior, system document picker/save flows, share sheet, screen-size/low-RAM behavior, battery use and real-device performance have **not** been visually or physically verified. Android/OEM battery policies can also stop the foreground service, so 24/7 uptime is not guaranteed. The current preview APK is signed with the Android debug key, not a production release key. Official Claude/ChatGPT Android/iOS consumer apps are cloud-brokered and do not directly support a phone-local MCP endpoint; no public MCP endpoint or mandatory cloud is offered. See [docs/PACKAGE_FORMAT.md](docs/PACKAGE_FORMAT.md) for the package format, [docs/PERFORMANCE.md](docs/PERFORMANCE.md) for host-only measurements and verification limits, [docs/AI_AGENT_SETUP.md](docs/AI_AGENT_SETUP.md) for verified mobile AI limits/sources, and [docs/ATTRIBUTIONS.md](docs/ATTRIBUTIONS.md) for bundled font/icon licenses.
