# Post-paper improvements (v0.1.0 polish pass)

The original research paper (`docs/RESEARCH_PAPER.pdf`, HTML in `docs/paper/`) describes the
design, threat model and baseline measurements of SecretVault v0.1.0. It is preserved
unchanged as historical context. This document records what changed after the paper in the
`improvement/v0.1.0-polish` pass without bumping the version.

## 1. Correctness fixes beyond the paper

- **MCP resource advertisement fixed:** every URI listed by `resources/list` is now readable;
  the decision collection is advertised as `secretvault://collections/decision` while the old
  plural alias is accepted. Verified by a new integration test and a 31/31 external MCP
  harness (baseline live run: 27/28).
- **Search no longer truncates older memories:** removed 400/350/300+100 recent-window caps so
  keyword, semantic and hybrid retrieval consider all eligible memories. Verified with 430
  newer filler records.
- **Cache coherence:** derived-document cache keys include revision/updated_at/content_hash;
  updates invalidate the specific entry, and visibility filters (locked/sensitive/deleted) are
  applied before cache access.
- **Write atomicity:** capture/update/restore/process operations are transactional.

## 2. Performance and Rust ownership

Substantive retrieval and write logic stayed in Rust (Kotlin remains Compose/lifecycle/JNI/
Keystore/file-picker/share glue):

- Added a bounded (64 MiB) in-memory derived-doc cache storing decrypted text, sorted unique
  tokens, vectors and tags per memory fingerprint; avoids repeated decryption/tag loads across
  queries and drops with `Vault` on lock.
- Optimized the Unicode tokenizer (single lowercase pass) and replaced formatted-string FNV
  hashing with direct byte hashing over tokens and trigram windows; `unique_tokens` and lexical
  matching use sorted unique tokens.
- Reused cached features in local processing similarity checks instead of re-decrypting.
- Removed duplicate decryption of retained search hits.
- Batched writes into transactions and removed unused dependencies (`chrono`, `thiserror`).
- Workspace lint/format clean (`clippy -D warnings`, `fmt --check`).

Measured host improvements at 250 memories: capture average 62.8 → 9.7 ms, keyword 10.37 →
1.58 ms, semantic 9.80 → 1.38 ms, hybrid 11.19 → 1.29 ms. New scaling runs cover 250, 1,000,
5,000 and 10,000 memories with latency percentiles, indexing time, storage and peak RSS
(`PERFORMANCE_REPORT.md`). These are host numbers, not phone numbers.

## 3. Security hardening

- Sync bearer token is now Keystore-wrapped (AES-GCM) instead of plaintext SharedPreferences;
  legacy plaintext is migrated out and all sync keys/prefs are cleared on reset.
- Lock-screen copy now accurately describes the exposed raw master key and risk instead of
  calling it a recoverable key with contradictory wording.
- Added `SECURITY_REVIEW.md` covering local boundary and Cloudflare traffic-control gaps
  (D1 rate-limit atomicity, missing Turnstile/email verification/WAF, undeployed status).

## 4. UI/UX redesign

All 17 screens were restyled through a new flat near-black surface system with restrained
violet accent, sentence-case section labels, 48 dp interactive targets, wrapping chip rows,
theme-aware graph labels, selectable memory content, corrected loading/empty/error states and
honest copy removal of gradient/glass/`✦` decoration. Layout bugs (ignored NavHost padding,
`fillMaxSize` backup button) and runtime quality issues (per-call SoundPool, non-animating
skeleton, dead LaunchedEffect) were fixed. Full details: `UI_UX_REDESIGN.md`.

## 5. Documentation and development skills

- Added `DEVELOPMENT_SKILLS.md` documenting the four installed/adapted skill collections and
  their licenses; the skills live under `.opencode/skills/` and are not packaged.
- Added bug, testing, security, performance, UI/UX, known-issues and final reports; updated
  README/architecture; added changelog. Original paper untouched.

## 6. What the paper still gets right / what remains out of scope

The paper's core architecture claims remain true: Rust-first core, field-level
XChaCha20-Poly1305 + HKDF + HMAC blind indexes, AndroidKeyStore wrapping, Argon2id backups,
scoped MCP with locked exclusion and content-free audit logs, opt-in non-E2EE cloud sync.
The paper's limitations also remain: hashed n-grams are not neural embeddings, processing is
heuristic, the Worker is undeployed and real-device evaluation is still required. No new major
phase, rename or version bump was introduced.
