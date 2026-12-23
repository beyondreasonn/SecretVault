# Changelog

All notable changes to SecretVault. Version stays **0.1.0** (`versionCode 1`) for this overhaul.

## v0.1.0 — phone-only overhaul

### Changed

- **Phone-only architecture:** removed the Cloudflare Worker, remote MCP gateway, cloud sync engine, sync scopes, outbox and remote auth surface. Data moves only through manual encrypted backups or validated Starter Vault ZIP import.
- **Rust-dominant core:** folder paths are persisted as encrypted `folder_enc` (schema version 2), with validation, filtering and export/import support.
- **Background MCP service:** added an Android foreground service (`McpService`) with notification Open/Stop actions, optional boot recovery, notification permission flow and a dedicated JNI service handle independent of the UI handle. Loopback remains the default; optional private-LAN mode rejects non-private peers and mismatched Host/Origin.
- **MCP HTTP hardening:** bounded 4-worker queue with capacity 16, bearer authentication, body limits and private-LAN gating.
- **Secure Starter Vault import:** added a deterministic generator (33 notes: 11 categories + 12 templates), bundled ZIP, strict Rust inspector and atomic Rust importer with checksum/manifest validation, path traversal/symlink/duplicate/encryption/bomb/oversize rejection and duplicate-content skipping.
- **17-screen UI:** Onboarding, Home dashboard, Knowledge vault, Memory browser, Memory details, Search, Projects, Project details, Knowledge graph, Document viewer, MCP connections, Connected clients, Permissions, Synchronization, Security settings, Storage management, Account settings.
- **Design system:** deep near-black + violet palette tokens, spacing/radius scale, reduced-motion support, spring press feedback, consistent cards/pills/chips and 48 dp touch targets.
- **Project-local skills:** installed Magic UI, shadcn/ui, UI/UX Pro Max and an adapted Motion-for-Compose skill with licenses; excluded from the APK.
- **Documentation:** rewrote README and required docs; preserved `docs/RESEARCH_PAPER.pdf` unchanged (SHA-256 `42c21a2c36db9e7e52b4a96a669ba08ef9881aaabce534e6139b6a50c46501c0`).
- **Cleanup:** removed obsolete `cloudflare/` code, old sync UI and stale reports from the repository.

### Fixed

- MCP resources advertise readable `secretvault://collections/decision` (legacy plural accepted on read).
- Search scans beyond the previous recent-window caps and invalidates cached derived documents on update.
- Removed stale sync/cloud copy and obsolete screens from the Android app.

### Verification notes

- Rust tests, starter ZIP adversarial tests, benchmark runs and Android release build passed in this environment.
- No Android device/emulator/display is available here: rendered screenshots, notifications, Keystore/JNI on-device flows, file picker/share, battery and device performance were not physically verified. See `docs/TECHNICAL_REPORT.md`.
