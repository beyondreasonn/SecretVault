# Privacy & Data Flow

SecretVault is designed around data minimization and local ownership.

## Local-only mode (default)

- Vault database and attachments live in app-private storage (CLI default `~/.secretvault/`).
- Content fields, tags, entities, project names, relationship evidence and attachment bytes are encrypted at rest with XChaCha20-Poly1305 using keys derived from the vault master key.
- The master key is wrapped with an AndroidKeyStore AES-GCM key on Android; the CLI uses a key file or `SECRETVAULT_KEY` env var (file permissions are the operator's responsibility).
- No analytics, telemetry, crash reporting or third-party SDKs are included.
- Android manifest requests only `INTERNET` (for optional sync/loopback) and `VIBRATE` (haptic feedback). `allowBackup=false`, data-extraction rules exclude vault data from cloud backup/device transfer, and a FileProvider is scoped to export/share files.
- Share-sheet capture reads only text/URIs the user explicitly shares into the app.
- Audit log stores actor, action, resource type/id, and detail/status metadata — never memory contents.

## Optional cloud sync and remote MCP

Sync is opt-in and explicitly initiated; there is no background upload daemon in v0.1.0. When enabled:

- **What leaves the device:** non-locked memory/project/relationship records (including title, content, summary, tags, entities, source refs, attachment metadata) and the account sync token, over HTTPS. Attachment binaries are not uploaded by the v0.1.0 sync protocol (only metadata is part of the memory record).
- **What stays local:** locked memories (excluded by clients and dropped again by the gateway), the local master key, local-only audit entries, and local backups.
- **Gateway storage:** D1 stores account id, optional email, token hash/prefix, record metadata (collection/id/revision/timestamps/sequence/size/R2 key/tombstone), OAuth client names/redirect URIs, hashed tokens/codes, rate-limit counters, usage counters and content-free audit rows. R2 stores AES-256-GCM ciphertext of synced records plus a random IV, encrypted under `DATA_ENCRYPTION_KEY`.
- **Encryption model:** server-side application encryption, **not end-to-end encryption**. The Worker decrypts records in memory to answer remote MCP tools; Cloudflare and anyone holding the Worker secret + D1/R2 access could decrypt synced records. This is disclosed in the README, `/health`, registration response, account info, consent page and UI.
- **Sensitive memories:** gateway tools hide `sensitive`/`restricted` memories unless the OAuth token has `memory:read:sensitive`. This is an authorization control, not encryption; sensitive records in sync are encrypted under the gateway key like others.
- **Account token:** shown once at registration; storing SHA-256 only means a lost token cannot be recovered, only replaced by creating a new account.
- **Deletion:** `DELETE /v1/account` deletes D1 rows (records, tokens, auth codes, usage, audit), deletes R2 objects, clears email and marks the account deleted. R2/D1 infrastructure backups may retain copies for the provider's backup retention window; this is not a certified cryptographic erase. Local data and local backups must be wiped separately on-device (`account.wipe` / settings wipe).
- **Retention:** active accounts keep synced data until deletion. Audit rows are deleted on account deletion. No third-party sharing beyond Cloudflare as infrastructure processor.

## AI clients (MCP)

- External AI clients receive only what they request through scoped tools/resources/prompts, subject to locked-memory exclusion and sensitivity scope gating.
- AI-created or AI-updated memories default to `needs_review` (saves) and are auditable; users review/confirm them on-device.
- AI cannot create, modify, read or delete locked memories.
- Server instructions explicitly forbid requesting locked memories and ask clients to cite memory ids/sources and distinguish confirmed from inferred items.
- Prompt content is generated locally in the Worker or Rust core from stored records; no external model API is called by SecretVault.

## Device loss and backups

- Encrypted local backups use Argon2id + AEAD; passphrase strength and safekeeping are the user's responsibility.
- Wrapped master keys rely on AndroidKeyStore; on devices without hardware-backed keystore, software-backed Keystore protections apply.
- No recovery mechanism exists for a lost master key or forgotten backup passphrase.

## What is not claimed

- No end-to-end encrypted cloud sync.
- No runtime Android privacy verification (no device/emulator available here).
- No GDPR/CCPA compliance certification; the account-deletion and data-minimization primitives are provided, but legal review is the operator's responsibility.
- The Cloudflare Worker is not deployed in this release; no user data has been sent to it from this environment.
