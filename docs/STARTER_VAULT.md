# Starter Vault & Secure ZIP Import

## Contents

`dist/SecretVault-Starter-Vault-v1.0.0.zip` (also bundled at `android/app/src/main/assets/SecretVault-Starter-Vault-v1.0.0.zip`) is a deterministic, fictional Second Brain starter pack:

- **33 Markdown files total**
- **11 content categories** (21 sample notes):
  `Inbox`, `Personal Knowledge`, `Projects`, `Goals and Planning`, `Notes and Ideas`, `Research`, `Learning and Education`, `Work and Productivity`, `Reference Library`, `Daily and Weekly Reviews`, `Archive`
- **12 reusable templates** under `_Templates/`: general notes, daily notes, weekly reviews, project planning, meeting notes, research notes, learning notes, book summaries, idea capture, goals/tracking, decision records, personal knowledge
- `manifest.json` (format `secretvault-starter`, version `1.0.0`, vault id `secretvault-starter-v1`, categories, file metadata, templates)
- `SHA256SUMS.txt` covering `manifest.json` and every Markdown file

All people, organizations, projects and examples are clearly fictional. No real private data, credentials, API keys or personal information are included. ZIP timestamps are fixed to 2026-01-01 for reproducibility.

- ZIP SHA-256: `0a9349445b939026dda9e89aed273fc2e2a9d5eb9f33570cccc31020ae0e9b9f`
- Generator: `scripts/build-starter-vault.py`

## Reproducible generation

```bash
python3 scripts/build-starter-vault.py
```

The script rewrites `starter-vault/`, `manifest.json`, `SHA256SUMS.txt` and `dist/SecretVault-Starter-Vault-v1.0.0.zip` deterministically. Copy the ZIP to `android/app/src/main/assets/` before building the APK so the bundled copy matches.

## Import flow (Android)

1. Open **Vault** (screen 3) or **Synchronization** (screen 14).
2. Tap **Use bundled copy** or **Choose starter ZIP** (system document picker).
3. `VaultRepository` copies the selected content URI into a private cache temp file while enforcing a 16 MiB transport bound.
4. Rust `starter.inspect` validates the archive and returns a preview: title, version, categories/counts, templates, file list, manifest/checksum verification.
5. The UI shows the preview. Nothing is written to the vault yet.
6. Tap **Import N notes**. Rust `starter.import` re-validates the ZIP, checks `expected_vault_id` still matches the preview, and imports everything in one SQLite transaction.
7. Imported notes appear immediately in the Memory browser and Document viewer and can be edited; folder paths are preserved.
8. Identical existing content (matching vault-keyed content hash) is skipped and counted; user data is never overwritten.

## Rust validation rules (`starter.rs`)

Rejected before any database write:

- Not a ZIP, empty file, >16 MiB ZIP, >300 entries, >12 MiB total uncompressed, >1.5 MiB per file
- Compressed ratio >120:1 (zip-bomb guard), mismatched declared/expanded size
- Absolute paths, backslashes, NUL/control/forbidden characters, hidden/padded/`.`/`..` path segments, path depth >5, path length >240
- Duplicate ZIP entries (case-insensitive), directory entries with unsafe names
- Encrypted ZIP entries, symlinks, unsupported compression methods (only Stored/Deflated)
- Missing/invalid `manifest.json` or `SHA256SUMS.txt`, unsupported format/version/vault_id/title
- Checksums not covering exactly manifest + Markdown files, missing checksum entries, self-checksum
- Undeclared extra files in ZIP, missing manifest-listed files, non-`.md` files, duplicate manifest entries
- Manifest byte/hash mismatch, SHA256SUMS mismatch, non-UTF-8 files, empty Markdown, control-character abuse
- Invalid title mismatch against Markdown heading, unsupported memory kind, folder mismatch/traversal, invalid category, too many files

Import is atomic: any failure rolls back the entire transaction, so an interrupted or rejected import leaves no partial starter data. Existing notes with identical content hashes are skipped rather than duplicated.

## Verification coverage

Rust integration tests (`cargo test -p secretvault-core`) verify:
- Real generated ZIP preview (33 files, 11 categories, 12 templates) and clean-vault import
- Immediate searchability/editing, preserved folder paths, 12 templates in `_Templates`
- Duplicate re-import skips all 33, mismatched preview vault id rejected
- Traversal, absolute path, undeclared file, checksum mismatch, non-ZIP and empty input rejected
- Failed validation leaves vault empty; valid synthetic ZIP imports atomically
- Folder validation/filtering and schema v2 migration surface

Limitation: the Android file picker/UI flow itself was compiled into the release APK but not exercised on a physical device here (no device available).
