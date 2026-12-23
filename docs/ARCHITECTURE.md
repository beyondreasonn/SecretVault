# Architecture

## Goals

1. **Local-first:** the phone is the source of truth; network is optional.
2. **Rust-first:** storage, crypto, search, processing, graph, MCP execution, sync, backups, validation and HTTP live in Rust. Android is a thin Compose UI over a single JNI JSON dispatcher.
3. **Exclusive AI boundary:** MCP is the only external AI integration. No proprietary AI SDK inside the app.
4. **Defense in depth:** field-level encryption at rest, blind indexes, scoped short-lived tokens, rate limits, audit logs without content, locked-memory exclusion at every boundary.

## Rust workspace

`rust/crates/secretvault-core`:

| Module | Responsibility |
|---|---|
| `crypto.rs` | Master key parsing, HKDF-SHA256 subkey split (encryption, blind index, dedup), XChaCha20-Poly1305 field encrypt/decrypt, HMAC blind tokens, Argon2id backup wrapping, random IDs, constant-time compare |
| `db.rs` | SQLite schema/migrations, connection pragmas, ciphertext columns, blind-token tables, FTS-free deterministic retrieval support |
| `models.rs` | `Memory`, `MemoryDetail`, `Project`, `Relationship`, `Attachment`, `SyncRecord`, audit and MCP types |
| `vault.rs` | Vault open/init, background-like command entry points, dashboard/stats, tags, attachments export, account wipe, audit writes, API dispatch bridge |
| `vault_memories.rs` | Capture, list/get, update with revisions/version history, soft delete/restore, restore version, lock/unlock, processing hook, merge |
| `vault_search.rs` | Keyword (blind tokens), semantic (hashed char/word n-gram cosine), hybrid rank fusion, filters (project/tag/kind/layer/sensitivity), snippets and source attribution. Full eligible set is scanned (no recency caps); a bounded 64 MiB per-vault derived-doc cache keyed by revision/content fingerprint avoids re-decrypting and re-tokenizing candidate memories across queries. |
| `processing.rs` | Deterministic local processing: `Decision:` extraction into derived `decision` layer with `source_ref=secretvault://memories/<source>` and `derived_from` relationship, duplicate HMAC content hash, entity extraction, inferred relationships (`confirmed=false`) |
| `tokenize.rs` | Unicode-aware lowercase tokenizer, sorted unique blind tokens, FNV-based word/character-trigram feature vectors, snippets |
| `graph.rs` | Knowledge graph nodes/edges (projects, memories, decisions, entities, relationships), project context assembly, memory sources, relationship lookup |
| `mcp.rs` | MCP JSON-RPC handler: initialize, tools/list, tools/call, resources/list/templates/read, prompts/list/get; 11 tools; scope checks; locked denial; sensitive gating; input validation; audit |
| `auth.rs` | Local MCP client tokens (prefix, hashed at rest, scopes, expiry), revocation, rate limiting, scope parsing |
| `attachments.rs` | Attachment validation (size, MIME normalization including parameters, path safety), encrypted storage, export; capture of files/URIs into memories |
| `sync.rs` / `vault_sync.rs` | Opt-in sync export/apply/ack, conflicts by `(updated_at, revision)`, tombstones, locked-memory exclusion, per-account sequence |
| `api.rs` | `dispatch(&Arc<Vault>, op, &args)` → `{ok:true,data}` / `{ok:false,error:{code,message}}`; single facade used by CLI, JNI and tests |
| `http.rs` | Loopback Streamable HTTP MCP (`127.0.0.1` only), bearer token auth, Host/Origin checks, body limits, CORS off by default, graceful handling |

`rust/crates/secretvault-cli` exposes the vault through a CLI (`init`, `capture`, `search`, `mcp-stdio`, `mcp-http`, `export`/`import`, `sync-export`, `benchmark`, …). `rust/crates/secretvault-jni` exposes only four JNI symbols to Kotlin: `nativeOpen`, `nativeCall`, `nativeClose`, `nativeVersion`. `nativeCall(op, argsJson)` calls `api::dispatch`.

## Android layer

- `MainActivity.kt`: 17 navigation destinations, share-sheet intent handling for text and URIs, large-text density scaling.
- `core/NativeBridge.kt`: JNI bindings and JSON bridge.
- `core/VaultKeys.kt`: generates a random 256-bit master key, wraps/unwraps it with an AndroidKeyStore AES-GCM key, stores only wrapped key material in app-private storage.
- `data/VaultRepository.kt`: typed helpers around `api::dispatch` (`call`, `callArray`, import/export, files, sync, MCP client management, backup).
- `ui/`: flat near-black theme with restrained violet accent and light option, reusable components (14 dp cards, metadata pills, 48 dp filter chips/buttons, pulsing skeletons, empty/error states), sentence-case section labels, selectable memory content, haptics, one app-scoped `SoundCues` player for generated local WAV cues, and large-text support via density fontScale.
- `core/VaultKeys.kt` also wraps the optional cloud-sync bearer token with a dedicated AndroidKeyStore AES-GCM key (`secretvault_sync_wrap_v1`); no sync token is stored in plaintext preferences. Reset/wipe clears both wrapping keys and sync preferences.

### Kotlin vs Rust boundary

Substantive logic stays in Rust: crypto, schema/storage, blind indexes, retrieval scoring/cache, local processing, graph/context, MCP protocol/tool validation, auth/rate limits, sync export/apply, backups, attachment validation and the loopback HTTP server. Kotlin is intentionally limited to Compose rendering/navigation, lifecycle/coroutines, JNI string bridging, AndroidKeyStore wrapping, share intents/file picker, `FileProvider` and haptic/sound platform calls. Moving any of those platform integrations into Rust would require extra FFI surface without improving the security or logic boundary.

### 17 screens

Lock, Dashboard, Capture, Search, Memories list, Memory detail, Projects list, Project detail, Knowledge Graph, Review queue, Files/documents, MCP clients & local server, Sync, Backup/restore, Settings, Security & audit, About.

### Runtime state and locking

`Vault` owns the SQLite connection, crypto keys and the bounded derived-doc cache. `nativeClose`/lock drops the `Vault` (and cache/key material); the next unlock recreates it from the Keystore-unwrapped master key. Multi-statement writes (capture, update, restore, process) execute inside SQLite transactions so partial history/outbox/audit state cannot be left behind on error.

## Data model (local SQLite)

- `memories`: id, encrypted title/summary/content/entities/source metadata, kind, layer, status, sensitivity, locked flag, project reference, timestamps, revision, importance/confidence, pinned.
- Blind index tables: HMAC tokens per memory for normalized words/tags (no plaintext search index). Tokenization and ranking happen in Rust.
- `memory_versions`: immutable revision snapshots for restore.
- `relationships`: from/to, relation, confidence, confirmed, origin, encrypted evidence.
- `projects`: encrypted name/description, color, archived flag.
- `attachments`: encrypted blob metadata and ciphertext blobs on disk (per-vault attachments directory), with validation.
- `mcp_clients`: token hash, prefix, scopes, expiry, revoked-at, last-used.
- `sync_outbox` / sync state: dirty records, last acked server sequence, tombstones.
- `audit_log`: actor, action, resource type/id, detail — never memory contents.
- `kv`: schema version and settings.

All free-text fields are ciphertext at rest. Metadata required for indexing/filtering (timestamps, flags, revision, IDs) is plaintext; titles/contents/tags/entities/project names/relationship labels/evidence are encrypted.

## Retrieval pipeline

1. **Keyword:** query is normalized and tokenized; tokens are HMACed with the vault blind-index key and matched against the blind-token table as a prefilter; candidate features (tokens/text/vector) are served from the derived-doc cache after first decryption. No recency row cap is applied.
2. **Semantic:** deterministic hashed character trigrams and word tokens produce sparse feature vectors; cosine similarity approximates fuzzy/partial matching without a model. This is documented as non-neural. Every eligible memory is scored.
3. **Hybrid:** normalized score fusion with recency and importance boosts over the full eligible set.
4. Every hit carries a snippet, source type/ref, project attribution and scores. Locked/sensitive filtering happens before candidate selection and before returning to an MCP caller.
5. Cache entries are keyed by memory id + fingerprint (`updated_at`, `revision`, `content_hash`, encrypted lengths), bounded to 64 MiB, invalidated on update/process and dropped with the locked Vault.

## MCP boundary

- Local: stdio or loopback Streamable HTTP server using local client tokens. Remote: Cloudflare Worker at `/mcp` using OAuth 2.1 access tokens.
- Both use the same 11 tool names and contracts: `search_memory`, `save_memory`, `update_memory`, `delete_memory`, `get_memory`, `get_project_context`, `list_projects`, `find_relationships`, `search_documents`, `get_knowledge_graph`, `get_memory_sources`.
- Resources: `secretvault://projects`, `secretvault://projects/{id}`, `secretvault://memories/{id}`, `secretvault://collections/{layer}`. `resources/list` advertises the valid singular `secretvault://collections/decision`; the legacy plural `decisions` alias remains accepted on read.
- Prompts: `retrieve_project_context`, `understand_existing_decisions`, `research_stored_knowledge`, `update_project_documentation`, `summarize_related_memories`.
- Server instructions tell clients to search before answering, cite memory ids/sources, flag `needs_review`/inferred items, and never request locked memories.

## Cloudflare gateway

- `cloudflare/src/index.ts`: routing, security headers.
- `src/lib.ts`: types, HTTP helpers, base64/base64url, WebCrypto AES-256-GCM at-rest encryption, rate limits, audit, scope parsing.
- `src/auth.ts`: DCR, consent page, authorization code + PKCE S256, token endpoint with short-lived access tokens and rotating refresh tokens, reuse detection revoking the token family, revocation endpoint, MCP bearer auth, daily MCP quota.
- `src/records.ts`: account registration/token hashing, encrypted record storage in D1 metadata + R2 ciphertext, sync push/pull with conflict handling, locked-memory ingress drop, account deletion.
- `src/mcp_data.ts`: remote tool/resource implementations over decrypted synced records.
- `src/mcp.ts`: MCP JSON-RPC, tool schemas/validation, scope enforcement, prompts, resources, audit.
- `migrations/0001_init.sql`: D1 schema.

### Why Workers + D1 + R2 (not Durable Objects)?

The gateway is request/response with modest per-account state. D1 provides strongly consistent SQL metadata (accounts, token hashes, record index, audit, usage); R2 stores encrypted record blobs without SQL size limits; Workers terminates HTTPS and runs WebCrypto. Rate limits use a D1 atomic-ish bucket counter, adequate for an early single-region preview but not globally exact under heavy concurrency. Durable Objects would add per-account serialization/strong rate limiting, but at the cost of another binding, migration and cost surface; they are not required for v0.1.0 semantics. Turnstile is not wired because account creation is currently token-based and rate-limited; for a public multi-user deployment, add Turnstile on `/v1/account/register` and `/oauth/authorize` to stop automated token farming.

### Encryption model (remote)

The Worker holds a 32-byte `DATA_ENCRYPTION_KEY` secret. Each record is serialized, sealed with AES-256-GCM using a fresh 96-bit IV, and stored base64 in R2; D1 stores metadata (collection, id, revision, timestamps, sequence, size, R2 key, tombstone flag). This is **server-side application encryption**, not E2EE. Tokens and auth codes are stored only as SHA-256 hashes. Locked memories are dropped at ingress and never written to R2; tools also treat any locked flag as invisible/denied.
