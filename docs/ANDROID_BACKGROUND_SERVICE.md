# Android Background MCP Service

## Purpose

`McpService` keeps SecretVault's Rust MCP server and encrypted SQLite vault usable while the Compose UI is backgrounded or locked. It is an Android **foreground service** with a persistent notification, not a hidden daemon and not a cloud service. The notification and MCP UI hide connection details by default when **Hide MCP connection details** is on; ordinary vault content and filenames are not masked.

## Components

| File | Role |
|---|---|
| `McpService.kt` | Foreground service; starts/stops Rust via `NativeBridge.nativeServiceStart/Status/Stop`; silent low-importance private-notification channel and actions; never includes endpoint/host/port/tokens in notification text; updates `McpServiceController` state and `last_error` |
| `McpServiceController.kt` | SharedPreferences-backed state (enabled, running, port, LAN, boot recovery, last error) and helpers to start/stop/query/reset status |
| `BootReceiver.kt` | Handles `BOOT_COMPLETED` only when **Resume after restart** and enabled state were explicitly set and the Keystore key is ready |
| `core/NativeBridge.kt` | Eight JNI methods: UI handle (`nativeOpen`, `nativeCall`, `nativeClose`, `nativeIsOpen`, `nativeVersion`) and service handle (`nativeServiceStart`, `nativeServiceStatus`, `nativeServiceStop`) |
| `core/VaultKeys.kt` | Keystore-only unwrap; `isInitialized` gates boot recovery and teardown preference writes after wipe |
| `rust/crates/secretvault-jni/src/lib.rs` | `SERVICE_HANDLE: Mutex<Option<Arc<Vault>>>` separate from UI `HANDLE`; starts `mcp.start`, reports status via `mcp.status`, stops via `mcp.stop`; `nativeIsOpen` exposes the UI handle state |
| `ui/McpScreen.kt` | MCP endpoint masked (`[HIDDEN]`) when privacy is on, with dedicated **Reveal endpoint**/**Hide endpoint** and **Copy endpoint**; masked flow diagram/setup snippets/port/test details; endpoint reveal is session-only and resets on stop |
| `ui/Privacy.kt` | MCP connection masking (`[HIDDEN]`), sensitive clipboard (`IS_SENSITIVE`) and clear helpers; notification/service startup text holds no secret details |

## Lifecycle

1. User taps **Start service** on the **MCP Connections** screen (or boot recovery runs with explicit opt-in).
2. `ContextCompat.startForegroundService` launches `McpService` with `ACTION_START`, port and LAN flag.
3. `onStartCommand` immediately calls `startForeground` with a low-importance, silent, no-badge, private-visibility notification (**SecretVault MCP is running** / **Preparing encrypted vault…** / **Starting local MCP service** — no endpoint, host, port or token), then a single background executor starts the Rust server.
4. On success the notification updates to **SecretVault MCP is running** with text **Endpoint hidden · loopback only** or **Endpoint hidden · private LAN mode** and **Open SecretVault** / **Stop service** actions. The title/text contain no endpoint, host, port or tokens. The UI status card shows **AI bridge running** with the **LIVE** pill and endpoint masked as `[HIDDEN]` by default; use **Reveal endpoint** to view it for the current session or **Copy endpoint** to copy it sensibly.
5. On failure `last_error` is stored, the foreground notification is removed, the service stops, and the UI shows an honest error (**AI bridge stopped** / **OFF**) instead of claiming the server is running.
6. `onDestroy` stops the Rust server handle and marks state stopped (only if a wrapped key still exists, so a completed vault wipe is never repopulated with service preferences). `ACTION_STOP` marks stopping and calls `stopSelf()`.

The notification tap opens `MainActivity` with `open_route=mcp`, navigating to the **MCP Connections** screen. Changing **Port (1024–65535)** or **Allow same-Wi-Fi LAN access** while the service is running prompts the user to stop and restart the service to apply the network change.

## Manifest declarations

- Permissions: `INTERNET`, `VIBRATE`, `POST_NOTIFICATIONS`, `FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_SPECIAL_USE`, `RECEIVE_BOOT_COMPLETED`.
- Service: `.McpService`, `exported=false`, `foregroundServiceType="specialUse"` with a `PROPERTY_SPECIAL_USE_FGS_SUBTYPE` description explaining the on-device local MCP server.
- Receiver: `.BootReceiver` listens for `BOOT_COMPLETED`.
- Storage: `allowBackup=false`, `fullBackupContent=false` and `data_extraction_rules.xml` exclude all domains from cloud backup/device transfer. `FileProvider` exposes only `cache/exported/`.

## Notification permission and privacy

On Android 13+ the **MCP Connections** screen requests `POST_NOTIFICATIONS` before starting the service. Denial is surfaced honestly: Android may hide the notification and the service may be less reliable; the UI does not pretend permission was granted. The notification channel uses `IMPORTANCE_LOW`, `setShowBadge(false)`, vibration/sound disabled, `setSilent(true)` and `VISIBILITY_PRIVATE`; it deliberately omits the endpoint/host/port and all credentials. MainActivity does not set `FLAG_SECURE`, so screenshots and screen recordings are allowed; MCP endpoint reveal resets on app stop/screen disposal. Masking hides private MCP connection details on screen by default but complements, not replaces, encryption at rest; normal vault content and filenames are not masked.

## Boot recovery

**Resume after restart** is **off by default**. If the user turns it on and had the service enabled, `BootReceiver` starts the service after reboot once `VaultKeys.isInitialized` confirms the Keystore-wrapped key exists. SecretVault never auto-starts the service on a fresh install or after a manual stop.

## Wipe interaction

Wiping the vault stops the service, stops the native service handle, deletes vault storage/cache, clears service and settings preferences, resets Keystore-wrapped keys and legacy prefs synchronously, and returns the UI to onboarding. Because `VaultKeys.isInitialized` is false after reset, a late `McpService.onDestroy` does not recreate cleared service prefs.

## Native-backed lock state

`VaultRepository` initializes its `_locked` state from `!NativeBridge.nativeIsOpen()` on startup, so the UI cannot drift from the actual Rust handle state after process/lifecycle changes. Locking the vault closes the UI `HANDLE` and clears UI key/cache material and any MCP endpoint reveal state; the separate `SERVICE_HANDLE` remains until **Stop service**, as designed.

## Honest limitations

- Android can stop the foreground service on low memory, force-stop, or OEM battery restrictions (some OEMs are aggressive even for foreground services).
- Notification permission denial can affect reliability and notification visibility.
- No 24/7 uptime guarantee is made. Users should check **MCP Connections** if a client disconnects.
- Boot recovery requires the user to have unlocked the app at least once so the wrapped key exists.
- Official Claude/ChatGPT consumer mobile apps cannot connect directly to the phone-local endpoint; see [AI_AGENT_SETUP.md](AI_AGENT_SETUP.md).
- Runtime verification of service lifecycle, notification actions/content, boot receiver and JNI on a physical device was **not possible in this environment** (no device/emulator/adb/display); these paths are implemented and compile into the release APK but require device testing before production claims.

## Verification checklist for a real device

1. Install release APK, unlock vault, create a client token.
2. Start service → confirm notification appears with **Open SecretVault**/**Stop service** actions, contains **Endpoint hidden · loopback only** (no endpoint/host/port/token), status card shows **AI bridge running** / **LIVE**, endpoint shows `[HIDDEN]` by default, and **Reveal endpoint** then **Copy endpoint** work without exposing tokens.
3. Confirm screenshots and screen recordings are allowed (no `FLAG_SECURE` blocking) and recent-app previews work; confirm **Reveal endpoint** masks/unmasks only MCP connection details and resets on leaving the screen/app or locking; confirm normal titles/filenames remain visible; confirm sensitive clipboard entries carry the Android sensitive flag via supported UI/log disclosure.
4. Lock/close UI → confirm server still answers; tap **Stop service** → confirm client fails and notification is removed.
5. Kill app / reboot with **Resume after restart** on → confirm recovery; repeat with it off → confirm no auto-start.
6. Deny notification permission on Android 13+ → confirm honest warning and behavior.
7. Enable **Allow same-Wi-Fi LAN access** → restart service, confirm private peer works, public IP/host mismatch or wrong Host port is rejected, token still required.
8. Run **MCP Connections → Test connection → Test now** with and without a valid token → confirm **Health OK** results.
9. Wipe the vault → confirm service stops, cache and preferences are cleared, and onboarding returns without auto-restarting the service.
10. Repeat key flows on small/large screens and a low-RAM profile, and exercise large backup/package/attachment operations with progress/cancel to verify behavior under pressure.
