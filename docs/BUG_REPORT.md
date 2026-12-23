# Bug report and fixes

Audit performed on the v0.1.0 codebase at commit `3bc9c46` and the published release APK.
Each finding below was reproduced or traced in source, then fixed with a regression test
where the bug was in testable Rust/Worker logic. Android runtime verification remains
blocked by the absence of a device/emulator (see `KNOWN_ISSUES.md`).

## Summary

| # | Area | Severity | Finding | Status |
|---|---|---|---|---|
| 1 | Rust / MCP | High (client-visible correctness) | `resources/list` advertised `secretvault://collections/decisions`, but `resources/read` only accepted the singular `decision`, returning `unknown collection`. | Fixed + regression test |
| 2 | Rust / search | High (silent data omission) | Keyword/semantic/hybrid search capped candidates (400 / 350 / 300+100 rows ordered by recency), silently hiding older memories in larger vaults. | Fixed + regression test |
| 3 | Rust / search | Medium (performance) | Every query re-decrypted every candidate and re-queried tags per candidate; hybrid ranking could decrypt the same retained hits again. | Fixed with bounded derived-doc cache |
| 4 | Rust / write paths | Medium (atomicity) | Multi-statement capture/update/restore/process operations were not wrapped in a transaction, so a failure could leave partial state/outbox/audit rows. | Fixed |
| 5 | Rust / tokenizer | Low (allocation) | `vectorize`/`unique_tokens` repeatedly lowercased the entire text and allocated transient token/vector inputs. | Optimized |
| 6 | Android / navigation | High (layout) | `MainActivity` ignored the outer `Scaffold` content padding in `NavHost`, letting screen content sit under the bottom navigation/snackbar. | Fixed |
| 7 | Android / backup | Medium (layout) | Import button used `Modifier.fillMaxSize()` inside a vertically scrollable column, consuming viewport height and distorting layout. | Fixed |
| 8 | Android / accessibility | Medium | Clickable filter/tab/scope/theme pills had tiny (~24-28 dp) touch targets. | Replaced with 48 dp `SvFilterChip` |
| 9 | Android / performance | Medium | `feedback()` constructed a new `SoundCues`/`SoundPool` per interaction. | Fixed with app-scoped singleton |
| 10 | Android / loading state | Low | `SkeletonList` alpha animation never moved (target depended only on row index parity). | Fixed with infinite transition |
| 11 | Android / search | Low | Dead no-op `LaunchedEffect(Unit) { }` in `SearchScreen`. | Removed |
| 12 | Android / graph | Medium (contrast) | Graph labels were hardcoded white, unreadable in the light theme. | Fixed to theme onSurface color |
| 13 | Android / settings | Low | Dark theme was labelled "Violet black", which no longer described the theme. | Renamed to "Dark" |
| 14 | Android / lock screen | Medium (security wording) | UI called the raw 32-byte vault master key a "recovery key" and said "cannot be recovered if lost", which contradicted showing it from Keystore; copy did not state that the hex key decrypts database/backup copies. | Reworded honestly; gradient logo removed |
| 15 | Android / sync credentials | Medium (secret storage) | Sync bearer token was stored in plaintext `SharedPreferences`. | Wrapped with Android Keystore AES-GCM; legacy plaintext migrated/migrated out; cleared on reset |
| 16 | Android / theme | Low | Decorative gradient background, gradient lock logo, `✦` empty-state glyph, tracked uppercase section labels, glass-card borders and heavy accent borders conflicted with the requested visual direction. | Replaced with flat near-black surface system and restrained violet accent |
| 17 | Rust / dependencies & lint | Low | `chrono` and `thiserror` were declared but unused; clippy emitted many warnings/lints across existing code. | Removed unused dependencies; workspace clean under `clippy -D warnings` |
| 18 | Cloudflare / abuse controls | Medium (documented gap) | Rate limits are D1 read-then-write buckets (not strictly atomic), no Turnstile/email verification, no Cloudflare WAF/bot rules, Worker not deployed. | Documented in `SECURITY_REVIEW.md`; not claimed fixed |

## Details and evidence

### 1. MCP resource URI mismatch

- **Source:** `rust/crates/secretvault-core/src/mcp.rs` advertised `secretvault://collections/decisions`,
  while `resources/read` validated against `MEMORY_LAYERS` (`decision` singular). A real
  MCP client run at baseline passed 27/28 checks and failed only on the advertised decisions URI.
- **Fix:** advertise the valid singular URI `secretvault://collections/decision`, and continue
  accepting the legacy plural alias on read for older clients.
- **Test:** `mcp_resources_list_advertises_readable_uris` in
  `rust/crates/secretvault-core/tests/integration.rs` seeds data, lists resources, reads every
  advertised URI and checks the legacy alias. A fresh release CLI server plus the external MCP
  harness then passed **31/31 checks** (`docs/evidence/mcp-compatibility-after.json`).

### 2. Search candidate caps

- **Source:** `vault_search.rs` used `LIMIT 400` (keyword), `LIMIT 350` (semantic) and
  `LIMIT 300`/`LIMIT 100` (hybrid) ordered by `updated_at DESC`; anything older was invisible.
- **Fix:** removed the recency caps. Keyword mode still uses the HMAC blind-token index as a
  prefilter (correct because keyword scoring requires a lexical match). Semantic and hybrid
  iterate every eligible memory allowed by filters, with no recency window. The derived-doc
  cache amortizes decryption/tokenization across queries.
- **Test:** `search_scans_beyond_recent_window_and_cache_invalidates_on_update` creates one
  target memory, 430 newer fillers, and asserts the old memory is found in keyword, semantic
  and hybrid modes. It then updates the target and verifies stale content/tokens are not
  served from cache.

### 3. Derived-doc cache and invalidation

- **Design:** `Vault.search_cache` stores `Arc<CachedDoc>` (title/summary/content, lowercased
  text, sorted unique tokens, vector, tags, estimated bytes) keyed by memory id with a
  fingerprint over `updated_at`, `revision`, `content_hash` and encrypted lengths. The cache
  is bounded at 64 MiB; an entry is not stored if it would exceed the cap. It lives inside
  `Vault`, so `nativeClose`/lock drops it along with the decrypted key material.
- **Invalidation:** content updates change the fingerprint; `process_memory_conn` also removes
  the specific id entry. Deleted/locked/sensitive rows are filtered out at query time before
  the cache is consulted.
- **Security note:** this intentionally keeps decrypted text in process memory only while the
  vault is open; this is the same trust boundary as the open SQLite key and is documented in
  `ARCHITECTURE.md`/`SECURITY_REVIEW.md`.

### 4. Write atomicity

Capture, update, restore-deleted, restore-version and reprocess now execute inside SQLite
transactions (`unchecked_transaction` over the held connection). Existing CRUD/version/backup
tests continue to pass, and capture latency dropped after batching statements (see
`PERFORMANCE_REPORT.md`).

### 6-8. Android layout/touch fixes

- `MainActivity.kt`: `NavHost` now uses `Modifier.fillMaxSize().padding(padding)`.
- `BackupScreen.kt`: import button uses `fillMaxWidth()` and the file gained the missing import.
- All clickable chip rows (memory layer filters, search modes, capture kinds/layers/sensitivity,
  project color picker, review tabs, file type filters, MCP scopes, theme selection) use a
  new `SvFilterChip` with a 48 dp minimum height, visible selected border/fill, and wrapping
  `FlowRow` so they do not overflow narrow screens. The MCP create-token dialog now shows
  full scope names instead of ambiguous suffixes.

### 9-14. Android runtime quality fixes

- Sound: `SoundCues.get(context)` singleton (lazy, double-checked), `SoundPool` reused.
- Skeleton: `rememberInfiniteTransition` pulsing alpha 0.35↔0.7 rather than index parity.
- Graph: label paint uses `MaterialTheme.colorScheme.onSurface.toArgb()` and alpha 230;
  works in both dark and light themes.
- Memory content/summary and the master-key display are wrapped in `SelectionContainer` so
  users can copy text.
- Master key copy now says: raw 256-bit key, normally Keystore-wrapped, anyone with key plus
  database/backup copy can decrypt, and it is the only way to decrypt an exported database
  copy if the Keystore key is lost. The button is "Show master key (recovery)".
- Removed the vertical violet gradient background, lock-logo gradient, decorative `✦`
  empty-state glyph, uppercase tracked section labels, and heavy glass/accent border styling.
  Section labels are sentence-case, surfaces are flat with subtle 1 dp outlines, and cards use
  14 dp radii.

### 15. Sync token storage

`VaultKeys.saveSyncToken` / `loadSyncToken` wrap the bearer token with a dedicated
AndroidKeyStore AES-GCM key (`secretvault_sync_wrap_v1`) and store only ciphertext + IV in
`secretvault_sync_secure`. `SyncScreen` migrates any legacy plaintext `sync_token` out of
`secretvault_sync` on first composition, and `VaultKeys.reset` / account wipe delete both
wrapping keys and the sync preferences.

### 17. Rust hygiene

- Removed unused `chrono` and `thiserror` from the workspace and core crate manifests
  (`Cargo.lock` updated).
- Fixed clippy lints without weakening behavior: collapsible `if`s, needless borrows, manual
  char comparison, bool `assert_eq!`, unused helpers/imports/fields, type-complexity alias,
  and explicit `#[allow(clippy::too_many_arguments)]` where the public signatures are stable.
- Installed `rustfmt`/`clippy` components; the workspace builds clean with
  `cargo clippy --workspace --all-targets -- -D warnings`.

## Not fixed / still open

See `KNOWN_ISSUES.md` for environment gaps (no device/emulator, no Cloudflare credentials,
no live Telegram/Henka webhook value) and non-blocking product limitations (debug signing,
no background sync daemon, heuristic processing, hashed n-gram "semantic" retrieval).
