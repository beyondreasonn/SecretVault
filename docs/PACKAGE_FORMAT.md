# Portable Project Package Format

SecretVault project packages are **unencrypted ZIP archives** with a documented logical JSON layout. They are independent of the live SQLite schema, so a package can be imported on another SecretVault installation without copying a database file or any device-specific state.

| Field | Value |
|---|---|
| Format identifier | `secretvault-project-package` |
| Current format version | `1` |
| Application version | `0.2.0` (informational; stored in the manifest) |
| Archive type | Standard ZIP (`deflate` or stored), no encryption or ZIP64-specific extensions required |
| Owner / implementation | Rust `secretvault-core::packages` |
| Live vault schema | SQLite schema **v6** (independent of package format version) |

## 1. What a package contains — and what it does not

A package is a snapshot of **one project**:

- Project metadata: logical ID, name, description, accent color, timestamps, archived flag and revision.
- Every memory currently assigned to the project, **including locked, sensitive and soft-deleted records**, with decrypted title, summary, content, source fields, folder, tags, entities, status, flags, timestamps, revision, version history and attachment metadata.
- All attachment bytes belonging to those memories (each file is SHA-256 checked against its metadata).
- Relationships whose two endpoints are both in the project.
- The project's graph visualization preferences.
- A point-in-time graph snapshot in `data/graph.json` for inspection/tooling. It is validated as JSON on import, but the live graph is rebuilt from the imported memories, folders, entities, relationships and preferences rather than trusting the snapshot as authoritative state.

A package deliberately **excludes**:

- MCP client tokens, token hashes or token prefixes.
- Vault master keys, recovery keys, Android Keystore material, wrapped keys or signing keys.
- Other projects, global graph preferences, the vault database, audit log, rate-limit counters, service settings, app settings and caches.
- Attachments that do not belong to a memory in this project.

> **Privacy warning:** the ZIP itself is **not encrypted**. Anyone who obtains the file can read the project's text and attachments, including records that were locked, marked sensitive or soft-deleted in the vault. A project package is a transfer/archive format, not a substitute for a passphrase-protected full vault backup. Delete transferred copies when no longer needed.

## 2. Archive layout

```text
manifest.json
data/
  project.json
  memories.json
  relationships.json
  graph-preferences.json
  graph.json
attachments/
  <attachment-id>
```

- `manifest.json` is required and is not listed in its own `files` array.
- `data/project.json` and `data/memories.json` are required.
- `data/relationships.json`, `data/graph-preferences.json` and `data/graph.json` are optional for v1 readers; when absent, relationships default to empty and graph preferences default to `GraphPreferences::default()` (force layout, aurora background, violet scheme, labels on, animation on).
- Every attachment referenced by a memory must exist at `attachments/<attachment-id>` and be listed in the manifest.
- No other top-level paths and no unlisted files are permitted in a SecretVault package.

## 3. Manifest (`manifest.json`)

Example (matching the current serializer):

```json
{
  "format": "secretvault-project-package",
  "format_version": 1,
  "package_id": "pkg_6f0e...",
  "project_id": "proj_01...",
  "app_version": "0.2.0",
  "exported_at": 1798000000000,
  "counts": {
    "memories": 12,
    "attachments": 3,
    "relationships": 7,
    "folders": 2,
    "versions": 18
  },
  "files": [
    {
      "path": "data/project.json",
      "size": 412,
      "sha256": "…64 lowercase hex characters…"
    },
    {
      "path": "attachments/att_...",
      "size": 20480,
      "sha256": "…"
    }
  ]
}
```

| Field | Meaning |
|---|---|
| `format` | Must equal `secretvault-project-package`. A different format string is not a SecretVault package; a generic ZIP with an unrelated `manifest.json` treats that file as ordinary user content. |
| `format_version` | Positive integer describing the logical package layout. `1` is current. `<= 0` is invalid; values greater than the installed reader's supported version are rejected with `unsupported_version` and shown as unsupported in the Android import preview. |
| `package_id` | Identifier for this specific export, generated fresh for each export. It is **not** the project identity and is never used as a database primary key. Required and non-empty; no arbitrary length cap is imposed. |
| `project_id` | Logical project identity carried across installations. Must match `data/project.json.id`. On a non-conflicting import this ID is preserved; on a conflict copy a new ID is generated. |
| `app_version` | Informational SecretVault app version that wrote the package. It does not control compatibility; use `format_version` for that. |
| `exported_at` | Unix epoch milliseconds. |
| `counts` | Advisory summary for preview/display. The importer validates actual payloads and does not trust counts in place of payload validation; there are no arbitrary count caps. |
| `files` | Complete list of every non-manifest file. Each entry has a relative `path` under `data/` or `attachments/`, exact byte `size`, and 64-character hexadecimal SHA-256. Duplicate entries, paths outside those two folders, unlisted files and missing listed files are rejected. |

## 4. Logical data files

All text in `data/*.json` is plain UTF-8 JSON. Secrets are encrypted again with the destination vault key when imported into the local SQLite database. Logical IDs (project, memory, attachment, relationship) are non-empty ASCII alphanumeric characters plus `-` and `_` (`valid_logical_id` in `packages.rs`); there is no arbitrary length cap and no further character restriction. Export streams JSON records directly from SQLite and attachment bytes directly into the ZIP (`PackageZip::entry`); import/preview streams JSON arrays through a custom `DeserializeSeed`/`Visitor` (`stream_zip_json_array`) and keeps only ID sets/counts/folders rather than materialising full package arrays.

### `data/project.json`

```json
{
  "id": "proj_...",
  "name": "Alpha",
  "description": "Optional description",
  "color": "#8B5CF6",
  "created_at": 0,
  "updated_at": 0,
  "archived": false,
  "revision": 1
}
```

Missing optional fields take documented defaults (`color` `#8B5CF6`, timestamps `0`, `archived` `false`, `revision` `1`) for forward/backward tolerance within v1. Import validates the accent color and sanitizes name/description text; timestamps are clamped to the valid range. Field lengths are not arbitrarily truncated.

### `data/memories.json`

An array of memory objects. Fields:

| Group | Fields and defaults |
|---|---|
| Identity | `id` (required logical ID), `kind` (`note`; valid kinds normalized, invalid falls back to `note`), `layer` (`raw`; invalid falls back to `raw`), `title` (required non-empty after sanitization), `content` (sanitized, not length-capped), `summary` (derived from content when absent/empty) |
| Organization | `source_type` (`import` when empty), `source_ref`, `folder` (validated folder path), `project_id` (optional; if present must equal the package project), `status` (`active`), `sensitivity` (`normal`), `locked`, `pinned`, `importance` (`0.5`, clamped `0..1`), `confidence` (`1.0`, clamped `0..1`) |
| Timestamps/revision | `created_at`, `updated_at`, `revision` (`1`), `deleted_at` (preserves soft-deletion state) |
| Derived/user metadata | `tags`, `entities` |
| History | `versions`: array of `{ revision, title, content, summary, changed_by, change_reason, created_at }`; imported into encrypted version history |
| Attachments | `attachments`: array of `{ id, filename, mime, size, sha256, created_at, path }`; `path` must be exactly `attachments/<id>` and `size`/`sha256` must equal the manifest entry for that path |

Duplicate memory IDs, duplicate attachment IDs, attachment paths not matching IDs, and manifest/attachment size or SHA-256 mismatches are rejected. There are no arbitrary attachment byte-size, count, version-count or memory-count caps; large attachments and packages are limited by device storage/memory and ZIP format constraints. Memory content is sanitized and processed again on import for search tokens/entities; imported text is treated as untrusted data and is never executed.

### `data/relationships.json`

An array of project-scoped links between imported memories:

```json
[
  {
    "id": "rel_...",
    "from_id": "mem_...",
    "to_id": "mem_...",
    "relation": "relates_to",
    "confidence": 0.9,
    "confirmed": true,
    "origin": "user",
    "evidence": "Why these are related",
    "created_at": 0
  }
]
```

Both endpoints must exist in the package, both must be distinct, and the relation name must normalize to at least two identifier characters. Unknown origins fall back to `import`. On conflict-copy import, relationship IDs are remapped. Relation names, evidence and counts are not arbitrarily truncated or capped.

### `data/graph-preferences.json`

A validated object matching `GraphPreferences` (persisted encrypted per project in the destination vault):

```json
{
  "layout": "force",
  "node_size": 1.0,
  "edge_thickness": 1.0,
  "edge_opacity": 0.62,
  "edge_style": "curved",
  "show_labels": true,
  "show_edge_labels": false,
  "animate": true,
  "background": "aurora",
  "color_scheme": "violet",
  "accent": "#8B5CF6",
  "node_colors": { "decision": "#4ADEA0" },
  "hidden_types": []
}
```

Allowed values and ranges (also enforced by the live graph preference API, not only by import):

| Field | Allowed |
|---|---|
| `layout` | `force`, `hierarchical`, `radial`, `cluster` |
| `node_size` | `0.5`–`2.2` |
| `edge_thickness` | `0.4`–`3.0` |
| `edge_opacity` | `0.08`–`1.0` |
| `edge_style` | `curved`, `straight` |
| `background` | `aurora`, `midnight`, `obsidian`, `graphite` |
| `color_scheme` | `violet`, `ocean`, `ember`, `monochrome` |
| `accent`, `node_colors` values | `#RRGGBB` colors validated in Rust |
| `node_colors` keys | Valid node types (`project`, `decision`, `document`, `concept`, `person`, `memory`); no arbitrary override-count cap |
| `hidden_types` | Valid node types, deduplicated; no arbitrary length cap |

Invalid preference values are rejected during import validation, and the whole import transaction rolls back. Missing optional values in older/minimal v1 packages fall back to defaults via serde defaults on the Rust struct. Graph layout coordinates are **not** part of package preferences; they are generated/persisted by the destination vault per scope/layout in SQLite schema v6 `graph_layout`. Because an untrusted package may reuse the same logical ID for its project and a memory/entity, graph generation reserves a unique node namespace and remaps `belongs_to` targets instead of trusting IDs to be globally unique across types.

### `data/graph.json`

Optional point-in-time `KnowledgeGraph` JSON snapshot for human inspection or external tooling. The importer verifies it parses as JSON, but **does not** write it into the database or trust node/edge IDs from it. The destination graph is derived from imported memories, extracted entities, relationships and per-project preferences. This keeps packages schema-independent and prevents a crafted snapshot from introducing cross-project nodes/edges.

## 5. Validation and limits for untrusted archives

ZIPs are treated as hostile input. Rust validates the complete central directory (including duplicate names from the raw central directory) **before** reading payloads, streams every entry to verify sizes/CRC, and **never extracts entries to disk**. There are **no arbitrary app-level limits** on archive file size, total extracted size, single entry size, entry/file count, path/segment length, memory/attachment/relationship/version count, note/same-folder links, or field lengths. Practical limits are device storage, free RAM, battery/time and the ZIP format's own constraints (for example 32-bit sizes, entry encoding and non-ZIP64 format bounds). Preview extraction of text/PDF/DOCX/generic content keeps intentional preview-only bounds (8 MiB per preview part/file) so a huge file cannot exhaust memory just to show a preview; the complete original is always preserved as an encrypted attachment.

Rejected entry forms:

- Path traversal (`..`), empty segments, absolute paths, Windows drive prefixes, backslashes, NUL/control characters, empty names (no arbitrary path/segment length caps).
- Symlink or special-file Unix modes, encrypted ZIP entries, directory entries with non-zero size, non-file archives, and duplicate names (checked both case-insensitively and from the raw central directory before name-indexed access).
- Malformed ZIP structures, bad CRC/decompression errors, directory size/mode mismatches, or declared/extracted size mismatches. No fixed compression-ratio ceiling is imposed; every entry is streamed and CRC/size-verified against the central directory, and device storage/time remain the practical bounds.

For SecretVault packages, manifest checksums and byte sizes are verified for every listed file; a checksum mismatch, missing file, unlisted file or unexpected top-level path rejects the whole package. Export verifies the finished archive with the same scan/checksum path before it is exposed to the user.

## 6. Import behaviour

### SecretVault packages

1. Android streams the picked URI into an app-private temp file (`package_inspect_...`) with 64 KiB buffered copying, progress and cancellation (no arbitrary byte cap), then asks Rust to inspect it. Inspection streams/validates the ZIP and manifest and returns a preview: logical project ID, name, description, color, counts, format/app versions, conflict flags, unsupported files and warnings. Only ID sets/counts/folders are retained. A future-version package is previewed as unsupported so the UI can explain that an update is needed.
2. The user can edit the project name, description and accent before importing. Import streams records/chunks in a single SQLite transaction with progress stages and cancellation; duplicate running operation IDs are rejected.
3. **Conflict policy:** conflicts include an existing project ID, an existing project name, or lower-level collisions for imported memory/attachment/relationship IDs.
   - `copy` (UI default; aliases `separate`): creates a separate independent copy with a fresh project ID, a unique name (`Name (imported)`, `Name (imported 2)`, …; suffix loop is unbounded), and remapped memory/attachment/relationship IDs. Nothing existing is overwritten or merged.
   - `cancel` (alias `reject`): returns `conflict` with details (`id_conflict`, `name_conflict`, `project_id`, `name`) and writes nothing. The UI also offers a plain close/cancel action before import.
4. Attachment bytes are streamed from the ZIP, verified against metadata/manifest SHA-256, encrypted with the destination vault key into app-private storage, and recorded in SQLite with fresh storage names. Memory fields, versions, project graph preferences and relationships are written encrypted/scoped to the new project. Existing attachment bytes already in memory are never whole-buffered.
5. On error or cancellation before commit, the transaction rolls back and any newly written encrypted attachment files are removed. Cancellation is checked before the atomic commit; after commit a late cancel returns a conflict message explaining changes committed and cleanup is completing. On success the staged temp file is deleted by the Android gateway. On app restart, `Vault::open` removes unreferenced orphan `.sv` attachment blobs left by an interrupted process.
6. A pre-existing project is never silently replaced or merged. There is no automatic cross-project relationship: imported relationships are enforced within the imported project boundary.

### Generic ZIP archives

An archive without a SecretVault manifest is imported as a **new project** (always new ID; unique name if the name conflicts). It is not a package restore, so default graph preferences are stored.

- Text-like formats `.md/.markdown/.mdown/.mkd/.txt/.text/.rst/.csv/.tsv/.json/.jsonl/.yaml/.yml/.xml/.html/.htm/.log/.ini/.toml/.org` become memories with decoded text content (UTF-8 BOM stripped; invalid UTF-8 replaced lossily and then sanitized). Text preview extraction is bounded to 8 MiB with a truncation note; originals remain encrypted attachments when applicable.
- `.pdf` entries read at most the first 8 MiB for preview extraction and attempt local text extraction from uncompressed/zlib PDF content streams (zlib-inflated stream data is preview-limited to 4 MiB and extracted text to 1,000,000 characters). The original PDF is also preserved as an encrypted attachment; extraction failures emit a warning rather than dropping the file.
- `.docx` entries read at most 8 MiB per extracted XML part (preview output capped at 1,000,000 characters) for `word/document.xml` and headers/footers. The original DOCX is also preserved as an encrypted attachment; extraction failures emit a warning.
- Image extensions (`.png/.jpg/.jpeg/.webp/.gif/.bmp/.heic/.heif/.svg/.avif`) become image memories and the original bytes are stored as encrypted attachments.
- All other formats are reported in `unsupported_files` and preserved as encrypted attachments on an `other` memory; they are not rendered or executed. The preview/result lists them so the user knows they are saved as files.
- Relative archive folders are preserved as secretvault folder paths; filename/folder display sanitization does not impose an arbitrary length truncation, while original archive paths are recorded in `source_ref`.
- Markdown relative links and `[[wiki links]]` are resolved against imported paths/titles/stems into confirmed `links_to` relationships; files in the same folder are linked with inferred `same_folder` relationships. There are **no arbitrary note-link count caps**.
- `__MACOSX/` entries and `.DS_Store` files are ignored with a warning.
- Imported content is **not** executed. Text is sanitized/processed for search as data; prompt-injection text inside imported notes is not interpreted by SecretVault and should be treated cautiously by any AI client that reads it.

## 7. Export behaviour and cancellation

Rust builds the export under a read snapshot of the project:

1. Validate destination and overwrite approval (`overwrite=false` refuses to replace an existing file).
2. Stream `data/*.json` records and decrypted/verified attachments into a temporary `.svtmp-<id>` ZIP file next to the destination with restrictive permissions (`0600` on Unix), writing records through `PackageZip::entry` and checking each attachment's stored SHA-256/size against decrypted bytes while streaming. Attachments are processed one at a time.
3. Write `manifest.json` last, finish the ZIP, then run the same ZIP safety scan and manifest checksum verification used on import. Progress stages/counts/bytes are reported and cancellation is checked between steps.
4. Re-check cancellation and overwrite approval, then atomically rename the verified temp archive to the destination. Temporary files are deleted on any error or cancellation before rename; a late cancel after rename/commit reports that changes committed rather than falsely claiming rollback.
5. Return archive path, byte size, SHA-256, `package_id`, project ID, counts and file list. The Android UI hands the verified cache file to the system `CreateDocument` picker so the user chooses the destination; the OS handles any overwrite confirmation. No implicit overwrite occurs in Rust or Kotlin.
6. On Android, the import/export flow exposes tracked progress with **Cancel** controls and unique operation IDs. Cancellation uses the Rust operation registry and legacy marker files (`cancel_...`) between steps; cancellation before commit/rename rolls back or deletes the temporary output and reports `cancelled`. Markers and stale temp files are cleaned on startup and when screens are disposed. Duplicate starts are rejected while an operation runs.

## 8. Versioning and compatibility

- `format_version` is the compatibility contract. A reader accepts positive versions up to its compiled `PACKAGE_FORMAT_VERSION` (currently `1`).
- Adding optional fields with serde defaults is a backward-compatible v1 change. Removing/renaming required fields, changing meaning, or changing path/validation rules requires a new `format_version`.
- Unknown future versions (`format_version > 1`) are rejected with `unsupported_version`; the preview shows the package as unsupported with an update message. They are never partially imported.
- Malformed manifests, unsupported `format` values prefixed with `secretvault-project-package`, invalid project IDs, duplicate IDs and extra files are rejected.
- The format is intentionally independent of SQLite schema versions (current live schema is **v6**). A future app database migration must not require changing this package format unless the logical contract itself changes.
- `app_version` is diagnostic only. It is recorded for support/debugging and shown in preview; it is not used for accept/reject decisions.

## 9. Backups vs packages

| | Project package (`.zip`) | Vault backup (streaming `.svbak`/`.svk`, legacy JSON) |
|---|---|---|
| Scope | One project | Whole vault |
| Encrypted by SecretVault | No (plain ZIP) | Optional: `SVB2` Argon2id + chunked XChaCha20-Poly1305 stream, or plain `SVK2` stream when blank passphrase |
| Attachments | Included for the project | Optional **Include attachment bytes**, streamed |
| Graph preferences | Included per project (`data/graph-preferences.json`); layout coordinates are regenerated by the destination vault | Not included in streaming/legacy backup files; defaults/recomputed on restore |
| Version history | Included per project in `memories[].versions` | Not included in streaming/legacy backup files (current memory revision is preserved) |
| Tokens/keys | Excluded | Excluded |
| Import conflict behaviour | Separate copy / cancel | Merge with conflict reporting and locked-record protection; legacy `secretvault-export-v1` and `secretvault-backup-v1` still accepted |
| Cancellation | Tracked Rust operation/cancel; rollback/remove temp | Staged progress/cancel; rollback/remove temp |
| Use case | Move/share one project between installations | Preserve/restore the whole vault |

## 10. Practical limits and verification

The package format is covered by Rust integration tests in `rust/crates/secretvault-core/tests/integration.rs` (27 core unit + 43 integration + 1 JNI unit tests overall): full project roundtrip (memories, folders, attachments, relationships, graph preferences, isolation, edit/re-export), empty projects, minimal older/minimal v1 packages with missing optional fields, generic ZIP import (Markdown/wiki links/images/unsupported files/OS metadata), malicious archives (traversal, absolute path, symlink, duplicate entry), future format rejection, tampered checksum rejection, imported packages with colliding project/memory/entity IDs opening a unique-node graph, large streaming attachments/backup/package rollback and cancellation, long fields without arbitrary truncation, and dense graph totals. The Android import/export UI compiles in the release build; real-device document-picker/save interactions, large-file staging, cancellation UX and low-RAM behavior have not been physically exercised in this environment (see [PERFORMANCE.md](PERFORMANCE.md) and [RELEASE_GUIDE.md](RELEASE_GUIDE.md)).
