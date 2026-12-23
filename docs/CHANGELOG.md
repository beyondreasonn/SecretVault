# Changelog

All notable changes to SecretVault. Version remains **0.1.0** (`versionCode 1`) as required
for this polish pass; no product rename or phase restart.

## v0.1.0 — polish on `improvement/v0.1.0-polish` (unreleased, supersedes baseline artifacts)

### Fixed

- **MCP resources:** advertise `secretvault://collections/decision` (previously advertised the
  unreadable plural `decisions`); keep accepting `decisions` as a legacy alias. Added integration
  test `mcp_resources_list_advertises_readable_uris`.
- **Search completeness:** removed recent-window candidate caps (400/350/300+100) that silently
  hid older memories. Added regression test with 430 newer filler records across keyword,
  semantic and hybrid modes, plus stale-cache invalidation after update.
- **Android navigation:** outer `Scaffold` padding is now applied to `NavHost`, preventing content
  from sitting under the bottom navigation bar.
- **Backup screen:** import button no longer uses `fillMaxSize()` inside a scroll column.
- **Touch targets:** clickable pill chips replaced with 48 dp `SvFilterChip` (wrapping rows);
  banner dismiss target enlarged; buttons/toggles enforce 48 dp minimum height.
- **Sound cues:** `feedback()` no longer creates a new `SoundPool` per interaction; app-scoped
  singleton `SoundCues.get(context)` is reused.
- **Skeleton loading:** replaced index-parity alpha with a real infinite pulse transition.
- **Search screen:** removed dead no-op `LaunchedEffect`.
- **Graph screen:** labels use theme `onSurface` color, readable in light theme.
- **Settings:** "Violet black" theme label renamed "Dark".
- **Lock screen:** gradient logo replaced with flat tile; master-key wording corrected to
  describe the raw 256-bit key and its risk accurately.
- **Cloud sync:** bearer token now wrapped by AndroidKeyStore AES-GCM (`secretvault_sync_secure`)
  instead of plaintext SharedPreferences; legacy plaintext removed on load; cleared on wipe/reset.
- **Rust write paths:** capture, update, restore-deleted, restore-version and reprocess run in
  SQLite transactions.
- **Rust lints/dependencies:** removed unused `chrono` and `thiserror`; workspace is clean under
  `cargo clippy --workspace --all-targets -- -D warnings`; `cargo fmt --all` applied.

### Changed

- **Visual system:** flat near-black surfaces with subtle 1 dp outlines, restrained violet
  accent, sentence-case section labels, 14 dp cards, no decorative gradients/glow/glass/`✦`.
- **Components:** selectable memory content and master key; theme-aware colors; flat `StatTile`,
  `GlassCard`, `GradientBackground`; wrapping `FlowRow` chip layouts across screens.
- **Rust search/performance:** bounded 64 MiB derived-doc cache keyed by content fingerprint,
  removed duplicate decryption of top hits, sorted unique tokens for binary-search lexical scoring,
  optimized Unicode tokenizer and byte-level FNV feature hashing; processing similarity reuses cache.
- **CLI benchmark:** reports capture mean/p50/p95/max, indexing total time, cold query, warm
  search mean/p50/p95/max, unfiltered global search, storage totals, peak RSS and environment note;
  runs at 250/1,000/5,000/10,000 memories.
- **Documentation:** added `DEVELOPMENT_SKILLS.md`, `BUG_REPORT.md`, `UI_UX_REDESIGN.md`,
  `SECURITY_REVIEW.md`, `TESTING_REPORT.md`, `PERFORMANCE_REPORT.md`, `CHANGELOG.md`,
  `POST_PAPER_IMPROVEMENTS.md`, `KNOWN_ISSUES.md`, `FINAL_REPORT.md`; updated README and
  architecture notes. Original research paper and HTML source remain unchanged.

### Added (development tooling, not shipped)

- `.opencode/skills/` with adapted `superpowers`, `unslop`, `i-have-adhd`, `design-taste-frontend`
  and `taste-copywriting` skills plus upstream license files. Not included in the APK.

### Verification artifacts

- `docs/evidence/bench-{250,1000,5000,10000}.json` — host release benchmarks.
- `docs/evidence/mcp-compatibility-after.json` — 31/31 MCP checks against a fresh CLI server.
- Updated release APK built from the branch (see `FINAL_REPORT.md` for size/hash).

### Unchanged / preserved

- Package `com.secretvault.app`, versionName `0.1.0`, versionCode `1`.
- Cryptography and permission architecture: XChaCha20-Poly1305, HKDF-SHA256, HMAC blind indexes,
  AndroidKeyStore wrapping, Argon2id backups, scoped MCP, locked exclusion, sensitive scope,
  AI review default, content-free audit logs, opt-in non-E2EE cloud sync.
- Original `docs/RESEARCH_PAPER.pdf`, `docs/paper/research-paper.html`, and historical delivery
  receipt files.
