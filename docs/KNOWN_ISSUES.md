# Known issues and untestable gaps

## Environment / verification gaps (cannot be claimed as passed)

1. **No Android device or emulator was available** in this environment (no `/dev/kvm`, no
   emulator binary/system images, `adb` cannot run against a device, no display). Therefore:
   - Compose UI rendering, before/after screenshots, navigation, scrolling, touch-target
     behavior, large-text layout, TalkBack/accessibility, light theme, share-sheet capture,
     file picker, clipboard, SoundPool playback and haptic feedback were **not run on Android**.
   - AndroidKeyStore key generation/wrap/unwrap, AES-GCM sync-token wrapping, JNI
     `nativeOpen/nativeCall/nativeClose` inside the app, and `FileProvider` attachment export
     were **not runtime-tested**.
   - No device-side benchmark was performed; all performance figures are host aarch64 numbers.
   - The rebuilt APK is compile/lint/artifact verified only.
2. **No JVM screenshot runner was available:** Paparazzi/Roborazzi/Robolectric were not in the
   offline Gradle cache and desktop layoutlib natives are not available for this aarch64 host.
   No synthetic screenshots were substituted. Actual visual evidence must be captured on a
   device/emulator when hardware is available.
3. **Cloudflare Worker is not deployed:** no account/API token/zone. Real Workers runtime, D1/R2
   limits, DNS/TLS, live OAuth/MCP client flows, Durable Objects, Turnstile, WAF/edge rate
   limits and logging/alerting were not configured or tested. Local D1/R2 shims passed 63
   assertions.
4. **No dependency vulnerability scan:** `cargo audit` is not installed and no registry CVE
   audit was run; no fuzzing/penetration test or independent security review.
5. **Externally managed app-server on 127.0.0.1:8765** still runs the previously installed
   binary; the source fix for MCP resource URIs and search is verified with the rebuilt release
   CLI server on 127.0.0.1:8766 and automated tests, but the live app server was not replaced.
6. **Discord/Henka notification:** the environment did not expose a current
   `HENKA_REPORT_WEBHOOK_URL`; see `DELIVERY.md`/`FINAL_REPORT.md` for what delivery was and
   was not possible without exposing secrets.

## Product limitations (documented, not regressions)

- **Cloud sync is not end-to-end encrypted.** The gateway holds an application key to serve
  remote MCP; data at rest is AES-256-GCM under a Worker secret. Locked memories are excluded
  client-side and dropped at ingress.
- **Retrieval quality:** "semantic" is deterministic hashed word/character n-gram cosine, not a
  neural embedding model. Recall/precision against labelled relevance was not evaluated.
- **Local processing is heuristic:** summaries, tags, entities, decision extraction and
  duplicate hashing; richer reasoning is delegated to MCP clients. No OCR for images/PDFs.
- **Capture/indexing cost grows with vault size:** 9.7 ms mean at 250 memories → 47.1 ms mean
  at 10,000 on the host (p95 85 ms), with occasional ~1.5 s outliers. Large imports would
  benefit from batching/incremental indexing (future work).
- **Global keyword search tail latency:** host p95 ~392 ms at 10,000 memories (mean 235 ms);
  semantic/hybrid global ~117-121 ms mean. Device latency may be higher under memory pressure.
- **In-memory derived-doc cache:** holds decrypted text/vectors (bounded 64 MiB) while the vault
  is unlocked; dropped on lock/close. Same trust boundary as the open vault key, but worth
  knowing on shared/rooted devices.
- **Keystore wrapping is not biometric-bound:** unlock is app-level; AndroidKeyStore key is
  non-exportable but does not require user authentication per unwrap.
- **Debug-signed APK:** v2 signature verified with `CN=Android Debug`; evaluation/sideload only.
- **Backup export with blank passphrase** is plain JSON; the UI warns clearly, but a user can
  still share unencrypted data.
- **No background sync daemon / WorkManager job:** sync and processing are explicit/API-driven.
- **Single-user local vault per database;** no multi-user profiles.
- **Master key display:** the locked screen can show the raw 64-hex master key (explicit user
  action, warned, selectable). Anyone observing the screen can copy it; treat as recovery
  material under physical control.
- **Token clipboard:** copying an MCP token uses the system clipboard (not marked sensitive
  for Android 13+ clipboard previews yet).
- **Local sync token field is a normal text field:** the token is Keystore-wrapped at rest but
  visible while typing in the Sync screen.
- **No migration of v0.1.0 vault DB schema needed:** schema version unchanged in this pass.
