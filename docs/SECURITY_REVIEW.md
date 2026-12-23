# Security and Cloudflare traffic-control review

Scope: local Rust core + JNI boundary + Android client + Cloudflare Worker source and
configuration in this repository. No live Cloudflare account, DNS zone, WAF or deployment
exists in this environment, so account-level controls could only be specified, not configured
or verified.

## Local core and Android client

### Preserved controls (verified by source/tests)

- **Field encryption:** XChaCha20-Poly1305 with per-field random nonces; HKDF-SHA256 domain-separated
  subkeys for encryption, blind index and dedup; HMAC-SHA256 blind tokens; no plaintext fields in SQLite.
- **Key wrapping:** random 256-bit master key wrapped by an AndroidKeyStore AES-GCM key; only wrapped
  blob + IV stored in app-private preferences. Lock calls `nativeClose`, dropping the Rust core,
  keys and the search cache.
- **Backups:** Argon2id + XChaCha20-Poly1305 when a passphrase (>= 12 chars) is supplied; plain JSON
  export is explicitly warned as unencrypted in the UI.
- **MCP boundary:** loopback-only HTTP server, bearer token auth, Host/Origin checks, body limits,
  strict tool argument validation, scope checks, locked-memory denial, sensitive-memory scope gating,
  default `needs_review` for AI writes, content-free audit entries.
- **Cloud sync:** opt-in, HTTPS-only gateway URL, locked memories excluded client-side and dropped by
  Worker ingress; explicitly documented as server-side application encryption, not E2EE.

### Findings addressed in this pass

1. **Sync bearer token stored in plaintext `SharedPreferences` (fixed).** `VaultKeys.saveSyncToken` /
   `loadSyncToken` now wrap the token with a dedicated non-exportable AndroidKeyStore AES-GCM key
   and persist only ciphertext + IV in `secretvault_sync_secure`. `SyncScreen` migrates/removes any
   legacy plaintext `sync_token`; account wipe/reset deletes the wrapping key and both sync prefs.
2. **Master-key wording overstated recovery (fixed).** The locked screen now labels the revealed
   value as the raw 256-bit vault master key, warns that anyone with the key and a database/backup
   copy can decrypt it, and explains when it is needed. It is selectable, not auto-copied.
3. **Search feature cache stores plaintext in RAM (accepted, documented).** The bounded (64 MiB)
   `search_cache` holds decrypted titles/summaries/content/vectors only while the `Vault` is open,
   equivalent to the already-open SQLite key; `nativeClose`/lock drops it. It is never written to disk
   and never exposed over JNI directly.
4. **Token clipboard exposure (accepted, UI-limited).** One-time MCP tokens can be copied to the
   system clipboard via an explicit user action and are shown only until dismissed/left. A future
   hardening option is Android 13+ `ClipDescription.EXTRA_IS_SENSITIVE` to suppress clipboard previews.

### Remaining local risks / recommendations

- Release APK is signed with the debug keystore (evaluation only). Rotate to a private release key
  before distribution.
- Keystore wrapping is not biometric-bound (`setUserAuthenticationRequired(false)`); app-open lock
  is logical, not hardware-gated per unlock. Biometric/device-credential gating is a future option.
- No root/compromised-device protection while unlocked; no runtime memory zeroization guarantee in
  managed Kotlin/Compose strings.
- Share/import temporary files are deleted in `finally`, but plaintext OS caches (e.g. backup chooser
  cache dir) may persist until cleared by the OS. Encrypted backup export is the recommended path.
- No dependency CVE scan was run (`cargo audit` unavailable offline; no `npm audit` deps in Worker).
  `chrono` and `thiserror` unused dependencies were removed, reducing attack surface.

## Cloudflare Worker and traffic-control review

### Implemented and locally tested (63 assertions)

- OAuth 2.1 authorization-code flow with mandatory PKCE S256, exact redirect URI matching, DCR limited
  to HTTPS/loopback without fragments, 10-minute single-use auth codes, short-lived access tokens,
  refresh-token rotation with reuse detection revoking the token family, revocation endpoint.
- Token/code hashes only at rest; bearer lookup by SHA-256; per-account scoping on every query and R2 key.
- Per-IP/per-token D1 rate-limit buckets, daily MCP quota, 2 MiB sync body limit, 500-record request cap,
  512 KiB record cap, 5,000-record account quota.
- Locked-memory ingress drop and MCP locked/sensitive gating; generic error bodies; no-cache headers;
  security headers; AES-256-GCM at-rest encryption under `DATA_ENCRYPTION_KEY`; account deletion wipes
  D1 rows and R2 objects.

### Gaps that require Cloudflare account access or future work

| Control | Current state | Recommended before public exposure |
|---|---|---|
| Rate limiting atomicity | D1 read-then-write buckets can over-admit under concurrent bursts. | Move auth/registration/MCP limits to Durable Objects or Cloudflare edge rate-limit rules. |
| Bot / abuse protection | No Turnstile on registration, consent or token endpoints; no email verification. | Add Turnstile + verified email or invite codes; monitor registration spikes. |
| WAF / traffic rules | None configured; only Worker-level checks exist. | Cloudflare WAF managed rules, custom rules for `/oauth/*`, `/v1/account/register`, `/mcp`; bot-fight mode; per-IP connection limits. |
| DDoS / caching | Default Cloudflare proxy protection assumed but not verified; `/mcp` responses must not be cached. | Verify cache bypass for all API/MCP routes; set appropriate timeout/body limits at edge; consider API Shield. |
| Secrets management | `DATA_ENCRYPTION_KEY` intended as Wrangler secret; not deployed. | Use `wrangler secret put`, rotate on schedule, restrict deploy tokens, separate preview/prod environments. |
| OAuth hardening | PKCE + exact redirects + rotation implemented; no client authentication for public DCR clients (by design). | Add per-account consent audit, refresh-token binding/device metadata, optional client allowlist for private deployments. |
| Logging / alerting | Worker avoids content logging; errors only log message. | Add Cloudflare Logpush/analytics alerts for `oauth.refresh_reuse`, `rate_limited`, 5xx, delete bursts; never log request bodies or tokens. |
| D1 / R2 limits | Local shim tests only; real D1/R2 latency/limits untested. | Load-test in staging; monitor D1 row size, R2 request counts, and Worker CPU limits. |

### Deployment status

The Worker was **not deployed** and no live traffic, TLS, OAuth or MCP flow was run against
Cloudflare. All API-level tests ran locally with Node 24, `node:sqlite` D1 shim and in-memory R2 shim.
No webhook URLs, API tokens, OAuth tokens, master keys or vault contents are stored in this repository.
