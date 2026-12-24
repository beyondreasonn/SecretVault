# SecretVault User Guide

This guide is written for everyday use first, then explains the more technical parts. Every button and setting name in **bold** matches the text shown in the app (`v0.1.0`).

> **What was verified:** Rust unit/integration tests, the host benchmark and the Android compile/release build passed in the development environment. There is no Android device, emulator or display there, so no in-app screenshots were captured and on-device taps, notifications, Keystore wrapping, share-sheet handling and battery behavior were not physically exercised. Screenshots should be added from a real device before a store release.


---

## 1. Plain-language glossary

| Word in the app | What it means here |
|---|---|
| **Vault** | Your encrypted database and attachments stored only in this app's private storage on this phone. |
| **Memory** | One saved item: a note, link, document, decision, conversation, concept, person or topic. |
| **Project** | An optional named workspace that groups memories, decisions and a dedicated knowledge graph. |
| **Project ZIP / package** | An unencrypted portable ZIP export of one project (memories, attachments, folders, links, graph view preferences). Import it on another SecretVault installation as a new independent project. Separate from full-vault encrypted backups. |
| **Folder** | An optional encrypted text label on a memory (for example `Projects/Alpha`). Folders are labels, not separate vaults. |
| **Layer** | The processing stage shown for a memory: `raw`, `processed`, `long_term`, `project_context` or `decision`. |
| **Sensitive / restricted** | A sensitivity label. AI clients need the extra `memory:read:sensitive` scope to read or change sensitive records. |
| **Lock from AI** | A per-memory lock. Locked memories are hidden from local search, AI/MCP responses and graphs. They are still stored locally and are still included in a full backup export, so use a passphrase on backups. |
| **Project graph** | An isolated graph showing only one project's memories, decisions, concepts and relationships. |
| **Global graph** | An optional overview graph across all projects. You open it explicitly from the **Graph** tab or **Global graph** buttons; it is never mixed into a project graph. |
| **MCP** | Model Context Protocol: the local JSON-RPC service that lets a compatible AI client ask SecretVault to search, capture or update memories within granted scopes. |
| **Bearer token / client token** | A password-like token created for one AI client. It is shown once and stored only as a hash; you can rotate it, set an expiry, revoke it, revoke all active tokens or delete a token record permanently. It never unlocks the vault. |
| **Loopback** | The phone talking to itself (`127.0.0.1`). The default MCP server only listens there. |
| **LAN mode** | The opt-in **Allow same-Wi-Fi LAN access** setting that lets a computer on your trusted private Wi-Fi reach the phone's MCP server. Plain HTTP, bearer token still required. |
| **Foreground service** | The Android service that keeps the local MCP server alive with a visible notification. Android/OEM battery management can still stop it. |
| **Backup passphrase** | A phrase of 12+ characters that encrypts your exported backup with Argon2id and XChaCha20-Poly1305. Leaving it blank exports plain JSON with decrypted content. |

---

## 2. Beginner quick start (10 minutes)

### Step 1 — Install the preview APK
1. Download `SecretVault-0.1.0-arm64-release.apk` from the [v0.1.0 release](https://github.com/beyondreasonn/SecretVault/releases/tag/v0.1.0).
2. It is an arm64 Android build (Android 8.0 / API 26 or newer). It is signed with the Android debug key as an engineering preview, so Android will warn about an unknown/development signer. Install only if you accept that this is a preview, not a production-signed store app.
3. Open **SecretVault**.

### Step 2 — Create your vault
1. On the welcome screen, tap **Create encrypted vault**.
2. A random 256-bit master key is generated on the phone and wrapped by an Android Keystore key. There is no account, email or cloud sign-in.
3. On later launches, the welcome screen changes to **Welcome back** with the **Unlock vault** button. The **Show recovery key** button reveals the raw vault master key for emergency recovery of an exported database copy; keep it offline and never share it.
4. After unlocking you land on **Home**.

> **Locked screen reminder:** locking SecretVault hides the UI and clears the in-memory UI key/cache, but a running background MCP service keeps its own separate handle until you tap **Stop service**. Tap the lock icon on **Home** or **Account settings → Lock vault**.

### Step 3 — Capture your first memory
1. From **Home**, tap the glowing **+** button in the middle of the bottom bar (or any Capture shortcut). The **Quick capture** screen opens.
2. Optionally type a **Title (optional)**.
3. In the large field with placeholder **Write a note, paste a link, record a thought…**, type or paste your content.
4. Pick a **Type** chip (`note`, `text`, `url`, `document`, `conversation`, `decision`, `concept`, `person`, `topic`, `other`) and a **Layer** chip (`raw`, `processed`, `long_term`, `project_context`, `decision`). The defaults are fine for a first note.
5. Optional: open the **Organize & privacy** card to set **Project (optional, created if new)**, **Tags, comma separated**, **Sensitivity** (`normal`, `sensitive`, `restricted`), **Lock from AI** or **Pin**.
6. Tap **Capture memory**. When you see **Saved to your vault**, tap **Open saved memory** or go back.

### Step 4 — Find and organize
1. Open the **Vault** tab to see **Knowledge Vault**, real folder labels and counts, and **All memories**.
2. Use **Search** on **Home** to try **Keyword**, **Semantic** or **Hybrid** search, with optional **Sensitive** and **Project** chips.
3. Open the **Projects** tab (or **Home → Projects**): tap **New project**, enter **Name**, **Description** and choose an **Accent**, then tap **Create**.

### Step 5 — See the two kinds of graphs
1. **Isolated project graph:** open **Projects**, tap a project, then tap **View graph**.
   - The screen title is the project name (or **Project graph** if unnamed) and the subtitle says **Isolated project graph**.
   - It shows only memories assigned to that project. Locked and sensitive memories are excluded by default.
   - With an empty project you see **No memories in this project yet**.
2. **Global overview:** tap the **Graph** tab in the bottom bar, or the **Global graph** button in **Knowledge Vault**.
   - The title is **Knowledge graph** and the subtitle says **All projects overview**.
   - From a project graph you can tap **Open global overview** to jump to the separate global view.
3. In either graph: drag to pan or pinch to zoom. The corner overlay has **+**, a percentage button to reset the view, and **−**. Tap a node to open the selected-node card; tap **Open memory** to open it, **Focus** to dim unrelated nodes, or **Clear** to deselect.
4. Tap the search icon to filter nodes by text, use the type chips to show/hide node types, and tap the floating appearance button to open **Graph appearance**. There you can choose **Force**, **Hierarchy**, **Radial** or **Clusters**; node size (**Compact**, **Default**, **Large**, **XL**); link thickness/opacity/style; **Aurora**, **Midnight**, **Obsidian** or **Graphite** background; **Violet**, **Ocean**, **Ember** or **Mono** scheme and accent; node/edge labels and animation; and per-type colours. Preferences are stored in Rust per project and remembered when you return.
5. A scrollable memory list below the canvas offers the same entries without using the canvas.

### Step 6 — Make a safe backup
1. Open **Account settings → Backup & transfer → Backup & restore** (or from **Storage**).
2. Type a **Backup passphrase** of 12 or more characters. The primary button changes to **Export encrypted backup**; if you leave the passphrase blank it changes to **Export plain JSON backup** and the app warns that the file will be unencrypted. Prefer the encrypted option.
3. Optionally enable **Include attachment bytes** if you also want encrypted files inside the backup.
4. Tap the export button, then choose where to save/share the file.
5. To restore, tap **Import backup file**, pick the file and enter its passphrase if encrypted. Review the **Import summary** (Imported / Skipped / Conflicts). Existing newer updates and locked local records are preserved.

> **Backups vs project ZIPs:** a full-vault backup is restored into the same vault and can be encrypted. A project ZIP is a portable transfer/archive of **one project** and is **not encrypted**; it excludes tokens, keys and other projects. Use backups to preserve the whole vault, and project ZIPs to move or archive a single project between installations. Format details are in [PACKAGE_FORMAT.md](PACKAGE_FORMAT.md).

### Step 7 — Optional: connect an AI client
This is optional. SecretVault works fully offline without any AI client. If you want one:
1. Open **Home → Connect a local AI** (or **MCP Connections**).
2. Leave **Allow same-Wi-Fi LAN access** off for a client running on the same phone. Tap **Start service**; allow notifications on Android 13+ if prompted.
3. Confirm the status card says **AI bridge running** and shows a **LIVE** pill.
4. Tap **Connected clients → Generate new token**, choose a name, scopes and optional expiry (`No expiry`, `7 days` or `30 days`), then tap **Generate token** and copy it immediately (shown once). The token list shows status, prefix, scopes, creation, expiry and last use; rotate, revoke, revoke all or delete tokens from the same screen.
5. Open **Test connection** on **MCP Connections**, enter the port (default `8765`) and paste the token, then tap **Test now**.
6. For client-specific setup, beginner compatibility notes and official references, read [AI_AGENT_SETUP.md](AI_AGENT_SETUP.md).

---

## 3. Using each screen

### Home
- **Vault pulse** card: real totals from the encrypted vault (active/all memories, decisions, locked count, storage split).
- Quick actions are a 2×2 grid: **Search**, **Projects**, **Graph**, **Review**.
- Local AI card shows **Connect a local AI** when stopped or **Local AI connection is live** when the foreground service is running.
- **Active projects**, **Recent memories** and compact storage summary follow below. Use the refresh icon in the top bar to reload; the lock icon locks the vault immediately.

### Knowledge Vault
- **All memories** opens the complete list and folder rows open memories filtered to that folder. Folder labels are encrypted per memory; examples are `Work` and `Projects/Alpha`, and **Unfiled** collects memories without a folder.
- **Document viewer** lists document-type memories and imported documents; **Global graph** opens the global view. Actions sit in the top bar to keep the list uncluttered.
- Empty folders appear because folder labels are known from existing records; a zero-count folder may exist as a label.

### Memories list and Memory details
- Filter by layer, folder and text, then tap **Apply**.
- **Memory details** shows decrypted title/content on this unlocked phone, tags, source, confidence, history and relationships.
- Edit the title, summary or content and tap **Save changes**.
- **Attach file** copies a picked file (25 MB per file limit) into encrypted app-private storage. Attachment actions are **Decrypt & open** and **Export**; exports go only to the app cache's `exported/` folder through `FileProvider`.
- **Process again** reruns deterministic local extraction (entities, decisions, relationships).
- **Delete memory** asks **Delete this memory?**; confirm with **Delete**. It moves the memory to the local trash, where it can be restored or permanently purged from **Storage** (AI clients cannot delete locked memories).
- History revisions can be restored from the **History** section; **Provenance** records source and timestamps.

### Search
- Enter a query and tap **Search** (the keyboard search action also works).
- **Hybrid** combines keyword and semantic-style scores; **Keyword** uses blind-token matching; **Semantic** uses deterministic local character/word n-gram similarity (it is not a neural embedding model).
- **Sensitive** includes sensitive records in this local search only. **Project** opens a project-name field to narrow results.
- Results show **hits**, measured **ms**, mode and candidate count, plus per-hit score and source labels.
- Locked memories are excluded from search by default.

### Projects and project details
- **New project** opens the **New project** dialog: **Name** (required), **Description**, **Accent** color, then **Create**.
- **Import ZIP** opens the system file picker, stages the file privately, validates it in Rust and shows a preview dialog. SecretVault packages show **Import project package**, format/app version and counts; generic archives show **Import ZIP archive**. You can edit **Project name**, **Description** and **Accent**, review warnings and unsupported files (preserved as encrypted attachments), then tap **Import as project**. If the project ID or name already exists, the preview explains that a separate copy with new IDs will be created; nothing existing is overwritten. Future format versions show an unsupported message instead of importing. While importing, **Cancel import** requests cancellation and rolls back partial data.
- **Import complete** summarizes imported memories, attachments, remapping and warnings. Imported projects are normal editable projects, including their restored graph relationships/preferences (for SecretVault packages) or generated folder/link graph (for generic archives).
- Project details show assigned **memories**, **decisions**, **long_term** knowledge, tags, **Assembled context** (the summary text handed to AI clients for this project), and collapsible sections.
- **View graph** opens the isolated **Project graph**.
- **Export ZIP** first asks **Export portable ZIP?** and warns that the ZIP is unencrypted and includes this project's memories (including locked, sensitive and soft-deleted ones), attachments, folders, graph and view preferences, while tokens, keys and other projects are excluded. Tap **Choose save location** to build and verify the package, then pick the destination in the system save dialog (the OS confirms overwriting an existing file). A progress row shows **Building and verifying package…** with **Cancel export**.
- **Delete** opens a destructive confirmation naming the project and explaining consequences: the project itself, its isolated graph links and its saved graph view settings are permanently deleted; its memories and decisions (plus attachments) remain in your vault but become unassigned from this project; other projects are unchanged. You must tick the acknowledgement checkbox before **Delete project** becomes enabled. Deleting a project never deletes its memories or attachments.

### Project graph vs Global graph
| | Project graph | Global graph |
|---|---|---|
| How to open | **Projects → project → View graph** | **Graph** tab or **Global graph** in **Knowledge Vault** |
| Screen title | Project name (or **Project graph**) | **Knowledge graph** |
| Subtitle | **Isolated project graph** | **All projects overview** |
| Rust request | `scope=project` + `project_id` | `scope=global` |
| Contains | Only that project's memories/decisions/concepts and their relationships | Eligible memories from every project; project nodes link them |
| Empty state | **No memories in this project yet** | **Nothing to graph yet** |
| Missing/deleted project | Returns a safe not-found error, never another project's data | n/a |
| Locked/sensitive | Hidden by default (`include_locked=false`, `include_sensitive=false`) | Hidden by default |
| Large graphs | UI asks for up to 500 nodes; the metadata pill shows **capped** when truncated; labels thin out and force iterations drop on dense graphs | Same cap/throttling |

Other graph facts:
- Four layouts are available: **Force**, **Hierarchy**, **Radial** and **Clusters**. Force uses a spatial-grid nearby-pair pass instead of all-pairs repulsion and adapts its iteration count for larger graphs; the others are near-linear and cheaper for hundreds of nodes.
- Default node colors: project = cyan, decision = mint, concept = amber, document = violet, other memories = pink; you can override per-type colors and the accent in **Graph appearance**. Inferred relationships ring inferred nodes and use amber edges.
- Search is toggled from the top bar; type chips show/hide node types. Selecting a node highlights related nodes with **Focus** to dim unrelated nodes.
- Up to 500 nodes are requested from Rust. When a project has more eligible memories, the graph metadata pill shows **capped** and Rust reports the total eligible count; use search/type filters or the memory list to narrow what you need.
- Preferences (layout, node size, links, background, colour scheme, colors, labels, animation, hidden types) persist encrypted per project through `graph.preferences.save/get`. Defaults are Force layout, Aurora background, Violet scheme, labels on, animation on.
- The accessible list beneath the canvas lets you open memory nodes with normal taps.
- A project graph is distinct in navigation (`project_graph/<id>`); the global graph is a top-level tab, so switching cannot reuse stale graph arguments or state. The **Open global overview** action is only shown on project graphs.

### Review
- **Review** opens the local review queue (`needs_review`) and decisions.
- Tap **Confirm**, **Archive** or **Supersede** to set a decision/memory status. Nothing is sent anywhere.

### Document Viewer
- Lists document-type memories from Rust `documents.list` (up to 500 most recent) with local filtering and a **Search documents** field.
- Open a document to read content, see **Attachments**, tap **Export** for an attachment, or **Open editable memory details**.

### MCP Connections (optional AI bridge)
- Status card: **AI bridge running / AI bridge stopped**, endpoint (`http://127.0.0.1:8765/mcp` by default), **LIVE / OFF** pill, active token count, foreground-service pill and buttons **Start service / Stop service** and **Refresh**.
- **Connected clients** lists client tokens and lets you create, inspect, copy once, revoke and edit scopes. **Permissions** (also labelled **Token permissions** in the Authorize a client card) explains the four scopes: `memory:read`, `memory:write`, `memory:delete`, `memory:read:sensitive`.
- **Server settings** holds **Port (1024–65535)**, **Allow same-Wi-Fi LAN access** and **Resume after restart**.
- **Supported clients**, **Setup snippets**, **Test connection** and **How your data flows** are collapsible cards. **Test now** runs a Rust loopback probe and reports **Health OK · token accepted**, **Health OK · token rejected**, **Health OK · type a token to test auth** or **Reachable but health check failed**.

### Connected clients and Permissions
- The screen states **MCP bearer tokens only. They never unlock the vault.** It lists tokens with status (**active**, **expired**, **revoked**), prefix, created time, last used, expiry, scope chips and one-line scope purposes.
- **Generate new token** opens **New MCP token**: enter a client name, toggle scope chips, choose expiry (`No expiry`, `7 days` or `30 days`), then **Generate token**. The secret appears once in a card with **Copy token** and **Dismiss & clear**; dismissing clears the secret from screen state and, if copied, clears the clipboard.
- Each token row offers **Rotate token** (or **Rotate & reactivate** for revoked/expired tokens), **Revoke** while active, and **Delete permanently** (always available for inactive tokens and via the destructive link for active ones). **Revoke all** is on the service card. Each action opens a confirmation explaining consequences: revoke blocks immediately; rotate atomically issues a new secret shown once and invalidates the old one; delete permanently removes the credential hash, related rate-limit records and cannot be undone.
- **Permissions** shows global guarantees (always enforced regardless of scopes), the scope catalog and per-client **Edit scopes** dialog.

### Synchronization & transfer and Backup & restore
- Synchronization explains there is no cloud sync or background upload; data moves only through manual files.
- Backup & restore: see Step 6 above. **How import handles conflicts** is collapsible and explains that imports preserve existing/newer unlocked records and never overwrite locked local memories.

### Storage
- Shows measured app-private storage from `storage.stats`: encrypted SQLite database, encrypted attachment files, temp cache, **StorageRing** proportions (no quota gauge), and counts for memories, files and trash.
- **Temporary cache** is visually separated from permanent deletion. **Clear temporary cache** asks for confirmation and deletes only temporary export/import/preview/staging files; the vault database, memories, attachments, keys and settings are untouched.
- **Stored files** lists encrypted attachments (up to 30 largest). The delete button asks **Delete stored file?** and permanently removes that attachment and its encrypted blob; the memory it belongs to stays in the vault.
- **Trash** lists soft-deleted memories with attachment counts. **Restore** brings a memory back; **Delete forever** asks **Delete memory forever?** and permanently deletes the memory and any attached files; **Empty trash** requires acknowledging that all trashed memories and their files will be gone forever. Active memories are untouched.
- **Vault data breakdown** is collapsed by default and shows kind counts.
- **Delete all app data** is a separate red destructive section: **Delete all app data permanently?** explains that it destroys the encrypted vault, every memory, attachment, project, graph, AI token, Keystore-wrapped key, setting and cached file on this phone; it is not cache cleanup and requires an acknowledgement checkbox. Previously exported backups elsewhere are unaffected.

### Security settings
- Shows the security model (XChaCha20-Poly1305 fields, HKDF-SHA256 subkeys, Android Keystore wrapping), real stats, the content-free audit log (action, actor, resource; never memory text or search query text), and the destructive wipe section.
- **Wipe local vault** asks **Wipe this vault permanently?** in an acknowledged destructive dialog; **Delete everything** destroys local records, attachments, tokens, keys, cache and service/settings preferences, stops the background service and returns to onboarding. Previously exported backup files are unaffected.

### Account settings
- **Appearance**: **Dark**, **Light** or **System** theme; Outfit typography.
- **Feedback & accessibility**: **Haptic feedback** (with **Test haptic**), **Large text**, **Reduce motion**. App sound effects were removed completely; feedback is visual and optional haptics. Large text multiplies on top of Android's system font scale; `Reduce motion` and Android's animator duration scale disable spring feedback and skeleton animation.
- **Vault & device**: **Security** (encryption, audit log and wipe), **Storage** (usage, files, trash and cache), **Backup & transfer** (encrypted backup and restore), **About**.
- **Lock vault** locks now; explanation notes the background MCP service keeps its separate handle until stopped.
- Community card links to **Join Our Discord** (`discord.gg/csnXKkxdt`).

### About SecretVault
- Shows version/architecture info, links and honest local-only limitations.

---

## 4. Advanced section

### Data protection in one paragraph
Each field is encrypted with XChaCha20-Poly1305 using subkeys derived with HKDF-SHA256 from a random 256-bit vault master key. On Android the master key is wrapped by a non-exportable Android Keystore AES-GCM key. Blind indexes are HMAC-SHA256 tokens, and duplicate detection uses a keyed content hash. The SQLite file, attachments and backups are never uploaded. Locking clears the UI Rust handle and in-memory derived-document cache; a running foreground MCP service has its own Rust handle so AI clients can keep working until you stop the service. Exported backups are local files you control; without a passphrase they are plain JSON. Locked and sensitive memories are included in full exports so a backup is complete; protect exports with a passphrase.

### MCP transport details
- Endpoint: `POST /mcp` with `Content-Type: application/json`, `Content-Length` and `Authorization: Bearer <token>`. `GET /mcp` returns 405 (no SSE stream).
- Default bind: `127.0.0.1` only. With **Allow same-Wi-Fi LAN access**, binds `0.0.0.0`, rejects non-private peers, checks `Host` matches the phone's local address and listener port, validates exact `Origin` authority/port if sent, and still requires a bearer token.
- Limits: 4 HTTP workers, queue capacity 16, request body/header bounds, 60 failed auth attempts/minute per peer (`429` + `Retry-After`) and 120 requests/minute per token.
- Never port-forward this server or put it behind a public tunnel. ChatGPT/Claude web and mobile use cloud-brokered connectors and cannot reach your phone's local server.
- Full setup and client limits: [AI_AGENT_SETUP.md](AI_AGENT_SETUP.md) and [MCP_SETUP.md](MCP_SETUP.md).

### Performance notes
- Folder and document lists are aggregated in Rust (`folders.list`, `documents.list`) instead of shipping hundreds of full records over JNI.
- Graph queries are scoped and bulk-loaded in SQL: project existence is validated, project metadata is loaded only for projects in scope, entities/relationships are fetched with bounded `IN` queries and edges are capped at `limit * 8` (the UI asks for at most 500 nodes). Truncation totals report all eligible in-scope memories plus loaded project/entity nodes.
- The graph screen parses graph JSON once, uses a spatial-grid Force layout and isolated pan/zoom state/composables, and persists preferences via Rust. Storage stats/inventory, individual file deletion, trash purge and project deletion execute in Rust/SQLite with schema v5 triggers enforcing graph boundaries.
- Project ZIP import/export, archive safety validation, checksum verification, PDF/DOCX text extraction and graph-preference/token lifecycle persistence all run in Rust. ZIP input is bounded by archive/extracted/entry/file-count/compression-ratio limits and is never extracted to disk. See [PACKAGE_FORMAT.md](PACKAGE_FORMAT.md).
- List actions use `ActionRunner`, which cancels a superseded action, clears the previous loading state and ignores stale results/errors.
- Host benchmark numbers and limits are in [PERFORMANCE.md](PERFORMANCE.md).

### Verification limits
- Automated: Rust unit/integration tests (13 unit + 30 integration, including portability roundtrips, malicious archives, cancellation/recovery, dense graphs, schema v5 boundary triggers, storage stats/file deletion/trash purge, project deletion summary and wipe cleanup), formatting, clippy, host benchmark, Android Kotlin compile and release APK assembly were run in this environment.
- Not verified here: physical Android rendering/touch/gestures, device rotation/insets, Keystore/JNI runtime, notifications/foreground-service lifecycle, system document picker/save flows, share sheet, battery/OEM behavior, real client connections and device performance. No Android device, emulator or display is available in this environment.

---

## 5. Troubleshooting

| Problem | What to try |
|---|---|
| Welcome screen says **Unlock vault** but I forgot what to do | The vault is local to this phone. Unlock with the Keystore-wrapped key; there is no password reset or account recovery. If the Android Keystore key is lost, an exported database copy can only be recovered with the raw vault master key shown under **Show recovery key** before the key was lost. |
| **Create encrypted vault** or **Unlock vault** fails | Make sure you are on the same Android user/profile and the app data was not cleared or restored without the Keystore key. Clearing app data destroys the wrapped key by design. |
| Search can't find a locked memory | Locked memories are hidden from search, graphs and AI by default. Open them from **Vault → All memories** or check whether they were locked. |
| Project graph is empty | The project has no non-locked, non-sensitive memories yet. Assign memories to it from **Quick capture → Organize & privacy → Project** or edit a memory's project. |
| Graph looks crowded | Use the zoom controls, pan, tap a node to select it, search or hide node types, or rely on the memory list below the canvas. The appearance button can switch to Hierarchy/Radial/Clusters and adjust node size/labels. Only up to 500 nodes are requested; extra records show **capped** in the metadata pill. |
| Project ZIP import says unsupported | The package was made by a newer app with a higher package `format_version`. Update SecretVault before importing; nothing is partially imported. |
| Project ZIP import finds an existing project | The preview warns that IDs or names conflict. Import creates a separate copy with a unique name and fresh IDs; nothing is overwritten. Press **Cancel** to stop. |
| Project ZIP export is huge or slow | The ZIP includes the project's attachment bytes and is bounded by archive/file/count limits. Close other apps, free storage, or split a very large project. Use **Cancel export** if needed; temporary output is removed. |
| Token expired or revoked | Create a new token or **Rotate & reactivate** it on **Connected clients**; the old secret stops working immediately and the new one is shown once. |
| AI bridge stops immediately or cannot start | Unlock the vault once (the wrapped key must exist), check the port is free (default `8765`), check **Server settings**, and read any error/note on **MCP Connections**. Android may need notification permission to show the foreground notification. |
| **Test now** says token rejected | Copy/paste the token exactly (no spaces), confirm it was not revoked on **Connected clients**, and recreate one if unsure — tokens are shown once. |
| Laptop/desktop client cannot connect | Turn on **Allow same-Wi-Fi LAN access**, restart the service, use the phone's private Wi-Fi IP and port (for example `http://192.168.1.50:8765/mcp`), not `127.0.0.1`. Both devices must be on the same trusted private Wi-Fi. |
| ChatGPT / Claude web or mobile can't connect | Expected: they use cloud-brokered connectors and cannot reach a phone-local server. Use a client that runs on the phone or on a computer on the same private Wi-Fi. Never expose the server publicly. |
| Notification disappears / client disconnects later | Android/OEM battery management can stop foreground services. Reopen SecretVault and **Start service**; optionally enable **Resume after restart** and allow background operation where you accept the tradeoff. No 24/7 uptime is guaranteed. |
| Backup import asks for a passphrase or fails | Use the exact passphrase from export. If the backup was exported blank, it is plain JSON and needs no passphrase. Corrupted or wrong-passphrase files fail authentication and nothing is written. |
| Text or buttons look too big/small | Use **Account settings → Large text** and Android system font size. Layouts wrap and stack key rows at narrow widths and large font scales. |
| Screen feels too animated | Enable **Account settings → Reduce motion** or Android's remove-animations setting. |
| Wipe did not remove an exported backup | Wipe removes local vault data and keys only; exported files are ordinary files you saved and must be deleted separately. |
| I deleted a project by mistake | Project deletion is immediate and cannot be undone; its graph links/preferences are gone, but its memories and attachments were preserved unassigned. Recreate the project and reassign the memories if needed. |
| I deleted a memory by mistake | Soft-deleted memories sit in **Storage → Trash** and can be restored with **Restore** until permanently deleted or the trash is emptied. |
| Storage cleanup did not free space | **Clear temporary cache** only removes cache staging. Delete stored files, empty trash or (only after an acknowledged destructive dialog) **Delete all app data** for permanent removal. |

---

## 6. Related guides

- [AI agent / MCP setup (beginner and advanced)](AI_AGENT_SETUP.md)
- [MCP setup quick reference](MCP_SETUP.md)
- [Android background service](ANDROID_BACKGROUND_SERVICE.md)
- [Security & threat model](SECURITY.md)
- [Portable project package format](PACKAGE_FORMAT.md)
- [Architecture](ARCHITECTURE.md)
- [Performance](PERFORMANCE.md)
- [Design system](DESIGN_SYSTEM.md)
- [Release guide](RELEASE_GUIDE.md)
