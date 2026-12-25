# SecretVault User Guide

This guide is written for everyday use first, then explains the more technical parts. Every button and setting name in **bold** matches the text shown in the app (`v0.2.0`).

> **What was verified:** Rust unit/integration tests (27 core unit + 43 integration + 1 JNI unit), formatting/clippy, controlled host search benchmarks and the Android compile/release build passed in the development environment. There is no Android device, emulator or display there, so no in-app screenshots were captured and on-device taps/install-upgrade, update-check networking, MCP endpoint reveal/screen capture/clipboard, notifications, Keystore wrapping, share-sheet handling, large-file pickers, screen-size/low-RAM behavior and battery behavior were not physically exercised. Screenshots should be added from a real device before a store release.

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
| **Hide MCP connection details** (privacy mode) | A default-on visual shield for private MCP-side connection data: the MCP endpoint, port, setup snippets, flow diagram and connection-test details render as `[HIDDEN]` until **Reveal endpoint** is used. Ordinary vault content, filenames, search fields, documents and graph labels are not masked. It complements encryption at rest; it does not replace encryption. |
| **Backup passphrase** | A phrase of 12+ characters that encrypts your exported streaming backup with Argon2id and chunked XChaCha20-Poly1305. Leaving it blank exports an unencrypted streaming backup with readable content. |

**No arbitrary app limits:** SecretVault does not impose a fixed upload/file size, file count, memory count, vault size or graph-node cap. Attachments, backups and project ZIPs stream in chunks. Practical limits are your phone's storage, free RAM and battery; huge files and vaults take longer. Text/PDF/DOCX preview extraction keeps a preview-only 8 MiB bound while the complete original is always saved encrypted.

---

## 2. Beginner quick start (10 minutes)

### Step 1 — Install the preview APK
1. Download `SecretVault-0.2.0-arm64-release.apk` from the [v0.2.0 release](https://github.com/beyondreasonn/SecretVault/releases/tag/v0.2.0). Upgrading over v0.1.0 keeps your vault data and schema v6 compatibility.
2. It is an arm64 Android build (Android 8.0 / API 26 or newer). It is signed with the Android debug key as an engineering preview, so Android will warn about an unknown/development signer. Install only if you accept that this is a preview, not a production-signed store app.
3. Open **SecretVault**.

### Step 2 — Create your vault
1. On the welcome screen, tap **Create encrypted vault**.
2. A random 256-bit master key is generated on the phone and wrapped by an Android Keystore key. There is no account, email or cloud sign-in.
3. On later launches, the welcome screen changes to **Welcome back** with the **Unlock vault** button. The **Show recovery key** button reveals the raw vault master key for emergency recovery of an exported database copy; keep it offline and never share it.
4. After unlocking you land on **Home**.

> **Locked screen reminder:** locking SecretVault hides the UI and clears the in-memory UI key/cache and screen-level MCP endpoint reveal, but a running background MCP service keeps its own separate handle until you tap **Stop service**. Tap the lock icon on **Home** or **Account settings → Lock vault**.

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
3. Lists fill in pages. When more results exist, tap **Load more memories**, **Load more results**, **Load more documents**, etc. — nothing is arbitrarily cut off.
4. Open the **Projects** tab (or **Home → Projects**): tap **New project**, enter **Name**, **Description** and choose an **Accent**, then tap **Create**.

### Step 5 — Hiding MCP connection details
1. **Hide MCP connection details** is on by default. It hides only private MCP-side data: the MCP endpoint, port, setup snippets, flow diagram and connection-test output show `[HIDDEN]` on **MCP Connections**, and **Connected clients** masks the endpoint in its status card. Ordinary memory titles, content, previews, search queries/results, documents, filenames, graph labels and edit fields stay readable.
2. On **MCP Connections**, tap **Reveal endpoint** to view the endpoint, port, snippets and flow diagram for the current session. Reveal resets when you leave the screen or app, background the app, or lock the vault. Tap **Hide endpoint** to hide them again immediately.
3. **Copy endpoint** and snippet copy buttons still copy the real value to a clipboard marked sensitive. Token and recovery-key reveals are separate, dedicated controls.
4. Toggle this privacy setting at **Account settings → Feedback & accessibility → Hide MCP connection details** (`Hides the MCP endpoint, port, flow diagram and setup snippets by default. Use Reveal endpoint on MCP Connections; reveal resets when you leave the app.`).
5. Masking is a visual privacy layer for MCP connection data; the vault remains encrypted at rest with or without it. Screenshots and screen recordings are allowed (the app does not set `FLAG_SECURE`), so revealed details or visible vault content can be captured.

### Step 5b — Check for app updates (optional)
1. Open **Account settings → Updates** and tap **Check for Updates**. The app asks the public GitHub releases API over HTTPS for the latest release and compares its version with the installed version in Rust. No vault content is sent, and nothing is downloaded or installed automatically.
2. The card shows **Update available** with an **Open release page** button, **You're up to date**, **Newer local build**, **No public release yet**, or a clear error (for example timeout, network unavailable or GitHub API rate limit). Tap **Open release page** to download a newer APK in your browser, then install it manually; existing vault data is preserved.

### Step 6 — See the two kinds of graphs
1. **Isolated project graph:** open **Projects**, tap a project, then tap **View graph**.
   - The screen title is the project name (or **Project graph** if unnamed) and the subtitle says **Isolated project graph**.
   - It shows only memories assigned to that project. Locked and sensitive memories are excluded by default.
   - With an empty project you see **No memories in this project yet**.
2. **Global overview:** tap the **Graph** tab in the bottom bar, or the **Global graph** button in **Knowledge Vault**.
   - The title is **Knowledge graph** and the subtitle says **All projects overview**.
   - From a project graph you can tap **Open global overview** to jump to the separate global view.
3. Rust generates and lays out graphs. Layouts use organic golden-spiral starting placement with jitter and spatial-grid Force, Hierarchy, Radial or Clusters modes. Coordinates are saved in the encrypted vault per scope/layout, so existing nodes stay put when you navigate or regenerate.
4. In either graph: drag to pan or pinch to zoom. The corner overlay has **+**, a percentage button to reset the view, and **−**. Tap a node to open the selected-node card; tap **Open memory** to open it, **Focus** to dim unrelated nodes, or **Clear** to deselect.
5. Tap the search icon to filter nodes by text, use the type chips to show/hide node types, and tap the floating appearance button to open **Graph appearance**. There you can choose **Force**, **Hierarchy**, **Radial** or **Clusters**; node size (**Compact**, **Default**, **Large**, **XL**); link thickness/opacity/style; **Aurora**, **Midnight**, **Obsidian** or **Graphite** background; **Violet**, **Ocean**, **Ember** or **Mono** scheme and accent; node/edge labels and animation; and per-type colours. Preferences and coordinates are stored in Rust per project and remembered when you return.
6. A scrollable lazy memory list below the canvas offers the same entries without using the canvas. Graph generation shows progress and can be cancelled; the UI requests no arbitrary node cap, and labels thin by level-of-detail on dense graphs.

### Step 7 — Make a safe backup
1. Open **Account settings → Backup & transfer → Backup & restore** (or from **Storage**).
2. Type a **Backup passphrase (optional for plain export)** of 12 or more characters. The primary button changes to **Export encrypted backup**; if you leave the passphrase blank it changes to **Export plain backup** and the app warns `No passphrase set: the backup will be unencrypted.` Prefer the encrypted option.
3. Optionally enable **Include attachment bytes** (`Streams each encrypted attachment into the backup and verifies size + SHA-256; supports large files`).
4. Tap the export button. Large backups show a real progress card with stage/bytes/percent and **Cancel**; cancelling before completion removes the temporary output. Encrypted exports use the streaming `SVB2` format (`.svbak`), plain exports use streaming `SVK2` (`.svk`).
5. Choose where to save/share the file.
6. To restore, tap **Import backup file**, pick the file and enter its passphrase if encrypted. Large imports show staged progress (**Deriving key**, restoring counts/bytes) and **Cancel**; cancellation/error rolls back and cleans temporary blobs. Review the **Import summary** (Imported / Skipped / Conflicts). Existing newer updates and locked local records are preserved. Older JSON and JSON-string backups remain importable.

> **Backups vs project ZIPs:** a full-vault backup is restored into the same vault and can be encrypted, preserving projects, current memories, relationships and optional attachment bytes. Graph view preferences/layout and per-memory version history are not included in streaming/legacy backup files. A project ZIP is a portable transfer/archive of **one project** (including its version history and graph view preferences) and is **not encrypted**; it excludes tokens, keys and other projects. Use backups to preserve the whole vault, and project ZIPs to move or archive a single project between installations. Format details are in [PACKAGE_FORMAT.md](PACKAGE_FORMAT.md).

### Step 8 — Optional: connect an AI client
This is optional. SecretVault works fully offline without any AI client. If you want one:
1. Open **Home → Connect a local AI** (or **MCP Connections**).
2. Leave **Allow same-Wi-Fi LAN access** off for a client running on the same phone. Tap **Start service**; allow notifications on Android 13+ if prompted. The foreground notification says **SecretVault MCP is running** and **Endpoint hidden · loopback only** (or **private LAN mode**) — it never shows the host, port or tokens.
3. Confirm the status card says **AI bridge running** and shows a **LIVE** pill. The endpoint is masked as `[HIDDEN]` by default; tap **Reveal endpoint** to see it for this session or **Copy endpoint** to copy it. Setup snippets and the flow diagram are also masked until revealed.
4. Tap **Connected clients → Generate new token**, choose a name, scopes and optional expiry (`No expiry`, `7 days` or `30 days`), then tap **Generate token** and copy it immediately (shown once). The token list shows status, prefix, scopes, creation, expiry and last use; rotate, revoke, revoke all or delete tokens from the same screen.
5. Open **Test connection** on **MCP Connections**, enter the port (default `8765`) and paste the token, then tap **Test now**.
6. Official Claude and ChatGPT Android/iOS apps cannot connect directly to this phone-local endpoint; they use vendor cloud connectors. Local/private-Wi-Fi clients such as Claude Code or Codex CLI can connect. For client-specific setup, beginner compatibility notes and official references, read [AI_AGENT_SETUP.md](AI_AGENT_SETUP.md).

---

## 3. Using each screen

### Home
- **Vault pulse** card: real totals from the encrypted vault (active/all memories, decisions, locked count, storage split).
- Quick actions are a 2×2 grid: **Search**, **Projects**, **Graph**, **Review**.
- Local AI card shows **Connect a local AI** when stopped or **Local AI connection is live** when the foreground service is running.
- **Active projects**, **Recent memories** and compact storage summary follow below. Use the refresh icon in the top bar to reload; the lock icon locks the vault immediately.

### Knowledge Vault
- **All memories** opens the complete paged list and folder rows open memories filtered to that folder. Folder labels are encrypted per memory; examples are `Work` and `Projects/Alpha`, and **Unfiled** collects memories without a folder.
- **Document viewer** lists document-type memories and imported documents; **Global graph** opens the global view. Actions sit in the top bar to keep the list uncluttered.
- Empty folders appear because folder labels are known from existing records; a zero-count folder may exist as a label.

### Memories list and Memory details
- Filter by layer, folder and text, then tap **Apply**. Tap **Load more memories** to fetch the next 100.
- **Memory details** shows decrypted title/content on this unlocked phone, tags, source, confidence, history and relationships.
- Edit the title, summary or content and tap **Save changes**.
- **Attach file** streams a picked file of any size (no fixed upload cap) into encrypted app-private storage in 1 MiB encrypted chunks, with progress and **Cancel**. Attachment actions are **Decrypt & open** and **Export**; exports go only to the app cache's `exported/` folder through `FileProvider`.
- **Process again** reruns deterministic local extraction (entities, decisions, relationships).
- **Delete memory** asks **Delete this memory?**; confirm with **Delete**. The operation reports progress and can be cancelled before the atomic commit. It moves the memory to the local trash, where it can be restored or permanently purged from **Storage** (AI clients cannot delete locked memories).
- History revisions can be restored from the **History** section; **Provenance** records source and timestamps.

### Search
- Enter a query and tap **Search** (the keyboard search action also works).
- **Hybrid** combines keyword and semantic-style scores; **Keyword** uses blind-token matching; **Semantic** uses deterministic local character/word n-gram similarity (it is not a neural embedding model).
- **Sensitive** includes sensitive records in this local search only. **Project** opens a project-name field to narrow results.
- Results show **hits**, measured **ms**, mode and candidate count, plus per-hit score and source labels. Results page in 50 at a time with **Load more results**. Large searches show progress and can be cancelled.
- Locked memories are excluded from search by default.

### Projects and project details
- **New project** opens the **New project** dialog: **Name** (required), **Description**, **Accent** color, then **Create**.
- **Import ZIP** opens the system file picker, streams the file privately with progress/validation, and shows a preview dialog. SecretVault packages show **Import project package**, format/app version and counts; generic archives show **Import ZIP archive**. You can edit **Project name**, **Description** and **Accent**, review warnings and unsupported files (preserved as encrypted attachments), then tap **Import as project**. If the project ID or name already exists, the preview explains that a separate copy with new IDs will be created; nothing existing is overwritten. Future format versions show an unsupported message instead of importing. While importing, progress is shown and **Cancel** requests cancellation and rolls back partial data.
- **Import complete** summarizes imported memories, attachments, remapping and warnings. Imported projects are normal editable projects, including their restored graph relationships/preferences (for SecretVault packages) or generated folder/link graph (for generic archives).
- Project details show assigned **memories**, **decisions**, **long_term** knowledge, tags, **Assembled context** (the summary text handed to AI clients for this project), and collapsible sections. Context pages in 50 entries with **Load more context**.
- **View graph** opens the isolated **Project graph**.
- **Export ZIP** first asks **Export portable ZIP?** and warns that the ZIP is unencrypted and includes this project's memories (including locked, sensitive and soft-deleted ones), attachments, folders, graph and view preferences, while tokens, keys and other projects are excluded. Tap **Choose save location** to stream/verify the package; a progress row shows stages with **Cancel** (cancelling before rename removes the temp file), then pick the destination in the system save dialog (the OS confirms overwriting an existing file).
- **Delete** opens a destructive confirmation naming the project and explaining consequences: the project itself, its isolated graph links and its saved graph view settings/layout are permanently deleted; its memories and decisions (plus attachments) remain in your vault but become unassigned from this project; other projects are unchanged. You must tick the acknowledgement checkbox before **Delete project** becomes enabled. Deletion shows progress and can be cancelled before commit. Deleting a project never deletes its memories or attachments.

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
| Large graphs | No default node cap; Rust layout persists stable coordinates and returns LOD metadata; labels thin and force iterations adapt on dense graphs | Same |

Other graph facts:
- Four layouts are available: **Force**, **Hierarchy**, **Radial** and **Clusters**. Force uses a spatial-grid nearby-pair pass instead of all-pairs repulsion and adapts its iteration count for larger graphs; the others are near-linear.
- Rust starts nodes on a deterministic organic golden spiral with hash jitter (not a grid), then applies the selected layout. Coordinates are normalized and persisted per scope/layout in the encrypted SQLite schema v6 `graph_layout` table. Existing saved nodes are pinned during recomputation; if every node has saved coordinates, force layout is skipped.
- Default node colors: project = cyan, decision = mint, concept = amber, document = violet, other memories = pink; you can override per-type colors and the accent in **Graph appearance**. Inferred relationships ring inferred nodes and use amber edges.
- Search is toggled from the top bar; type chips show/hide node types. Selecting a node highlights related nodes with **Focus** to dim unrelated nodes.
- The Android UI sends no `max_nodes`, `include_sensitive=false`, `include_locked=false`. Rust supports an optional positive `max_nodes` for API callers, and reports truncation honestly if a caller requests one; the app itself does not impose a node cap. Use search/type filters or the memory list if a huge graph feels heavy on a low-RAM device.
- Preferences (layout, node size, links, background, colour scheme, colors, labels, animation, hidden types) persist encrypted per project through `graph.preferences.save/get`. Defaults are Force layout, Aurora background, Violet scheme, labels on, animation on.
- The accessible lazy list beneath the canvas lets you open memory nodes with normal taps, with **Load more** paging where needed.
- A project graph is distinct in navigation (`project_graph/<id>`); the global graph is a top-level tab, so switching cannot reuse stale graph arguments or state. The **Open global overview** action is only shown on project graphs.

### Review
- **Review** opens the local review queue (`needs_review`) and decisions, paged with **Load more**.
- Tap **Confirm**, **Archive** or **Supersede** to set a decision/memory status. Nothing is sent anywhere.

### Document Viewer
- Lists document-type memories from Rust paged `documents.list` with local filtering, a **Search documents** field and **Load more documents** (100/page). Preview text is bounded to 8 MiB with a truncation note; the complete original remains stored encrypted.
- Open a document to read content, see **Attachments**, tap **Export** for an attachment, or **Open editable memory details**. Attachment actions show progress/cancel.

### MCP Connections (optional AI bridge)
- Status card: **AI bridge running / AI bridge stopped**, endpoint masked as `[HIDDEN]` by default (use **Reveal endpoint** / **Hide endpoint** and **Copy endpoint**), **LIVE / OFF** pill, active token count, foreground-service pill and buttons **Start service / Stop service** and **Refresh**. Endpoint reveal is session-only and resets when you leave the screen.
- **Connected clients** lists client tokens and lets you create, inspect, copy once, revoke and edit scopes. **Permissions** (also labelled **Token permissions** in the Authorize a client card) explains the four scopes: `memory:read`, `memory:write`, `memory:delete`, `memory:read:sensitive`.
- **Server settings** holds **Port (1024–65535)** (masked while MCP connection details are hidden; reveal endpoint to edit/view it), **Allow same-Wi-Fi LAN access** and **Resume after restart**.
- **Supported clients**, **Setup snippets**, **Test connection** and **How your data flows** are collapsible cards. Flow diagrams and snippets are masked with `[HIDDEN]` until endpoint reveal; copy buttons copy the real commands/configs. The supported-clients card explicitly says official ChatGPT web/mobile and Claude web/mobile/cloud connectors are not direct connections and points to `docs/AI_AGENT_SETUP.md`. **Test now** runs a Rust loopback probe and reports **Health OK · token accepted**, **Health OK · token rejected**, **Health OK · type a token to test auth** or **Reachable but health check failed**.

### Connected clients and Permissions
- The screen states **MCP bearer tokens only. They never unlock the vault.** It lists tokens with status (**active**, **expired**, **revoked**), prefix, created time, last used, expiry, scope chips and one-line scope purposes.
- **Generate new token** opens **New MCP token**: enter a client name, toggle scope chips, choose expiry (`No expiry`, `7 days` or `30 days`), then **Generate token**. The secret appears once in a card with **Copy token** and **Dismiss & clear** (token placeholder is `sv_YOUR_TOKEN`); dismissing clears the secret from screen state and, if copied, clears the clipboard. Copies use Android's sensitive clipboard flag.
- Each token row offers **Rotate token** (or **Rotate & reactivate** for revoked/expired tokens), **Revoke** while active, and **Delete permanently** (always available for inactive tokens and via the destructive link for active ones). **Revoke all** is on the service card. Each action opens a confirmation explaining consequences: revoke blocks immediately; rotate atomically issues a new secret shown once and invalidates the old one; delete permanently removes the credential hash, related rate-limit records and cannot be undone.
- **Permissions** shows global guarantees, the scope catalog and per-client **Edit scopes** dialog.

### Synchronization & transfer and Backup & restore
- Synchronization explains there is no cloud sync or background upload; data moves only through manual files.
- Backup & restore: see Step 7 above. The screen title is **Backup & restore**; **How import handles conflicts** is collapsible and explains that imports preserve existing/newer unlocked records and never overwrite locked local memories. A **Large backups & safe cancellation** card explains streaming: large exports/imports show real progress and cancellable stages; cancellation before commit/rename rolls back and deletes temp files.

### Storage
- Shows measured app-private storage from `storage.stats`: encrypted SQLite database, encrypted attachment files, temp cache, **StorageRing** proportions (no quota gauge), and counts for memories, files and trash.
- **Temporary cache** is visually separated from permanent deletion. **Clear temporary cache** asks for confirmation and deletes only temporary export/import/preview/staging files; the vault database, memories, attachments, keys and settings are untouched.
- **Stored files** lists encrypted attachments in lazy paged rows (50/page, **Load more files**), not a fixed top-30 list. The delete button asks **Delete stored file?** and permanently removes that attachment and its encrypted blob; the memory it belongs to stays in the vault. Deletion reports progress and can be cancelled before commit.
- **Trash** lists soft-deleted memories with attachment counts (50/page, **Load more trash**). **Restore** brings a memory back; **Delete forever** asks **Delete memory forever?** and permanently deletes the memory and any attached files; **Empty trash** requires acknowledging that all trashed memories and their files will be gone forever. Active memories are untouched. Purge/empty operations report progress and can be cancelled before commit.
- **Vault data breakdown** is collapsed by default and shows kind counts.
- **Delete all app data** is a separate red destructive section: **Delete all app data permanently?** explains that it destroys the encrypted vault, every memory, attachment, project, graph, AI token, Keystore-wrapped key, setting and cached file on this phone; it is not cache cleanup and requires an acknowledgement checkbox. Previously exported backups elsewhere are unaffected.

### Security settings
- Shows the security model (XChaCha20-Poly1305 fields, HKDF-SHA256 subkeys, Android Keystore wrapping), real stats, the content-free audit log (action, actor, resource; never memory text or search query text) paged 50 entries at a time with **Load more audit entries**, and the destructive wipe section in a lazy list.
- **Wipe local vault** asks **Wipe this vault permanently?** in an acknowledged destructive dialog; **Delete everything** destroys local records, attachments, tokens, keys, cache and service/settings preferences, stops the background service and returns to onboarding. Previously exported backup files are unaffected.

### Account settings
- **Appearance**: **Dark**, **Light** or **System** theme; Outfit typography.
- **Feedback & accessibility**: **Haptic feedback** (with **Test haptic**), **Large text**, **Reduce motion**, and **Hide MCP connection details** (`Hides the MCP endpoint, port, flow diagram and setup snippets by default. Use Reveal endpoint on MCP Connections; reveal resets when you leave the app.`). App sound effects were removed completely; feedback is visual and optional haptics. Large text multiplies on top of Android's system font scale; **Reduce motion** and Android's animator duration scale disable spring feedback and skeleton animation.
- **Updates**: shows the installed version, **Check for Updates** (manual HTTPS check of public GitHub releases, parsed/compared in Rust), status/error blocks and **Open release page** when an update is available. Updates are never downloaded or installed automatically.
- **Vault & device**: **Security** (encryption, audit log and wipe), **Storage** (usage, files, trash and cache), **Backup & transfer** (encrypted backup and restore), **About**.
- **Lock vault** locks now and clears screen-level endpoint reveals; explanation notes the background MCP service keeps its separate handle until stopped.
- Community card links to **Join Our Discord** (`discord.gg/csnXKkxdt`).

### About SecretVault
- Shows version/architecture info, links and honest local-only limitations.

---

## 4. Advanced section

### Data protection in one paragraph
Each field is encrypted with XChaCha20-Poly1305 using subkeys derived with HKDF-SHA256 from a random 256-bit vault master key. On Android the master key is wrapped by a non-exportable Android Keystore AES-GCM key. Blind indexes are HMAC-SHA256 tokens, and duplicate detection uses a keyed content hash. Attachments use the streaming `SVC1` chunked XChaCha20-Poly1305 format (1 MiB chunks; AAD binds domain, chunk size, index, final flag and plain length), and backups stream `SVK2` or encrypted `SVB2`. The SQLite file, attachments and backups are never uploaded. Locking clears the UI Rust handle, in-memory derived-document cache and screen-level MCP endpoint reveal; a running foreground MCP service has its own Rust handle so AI clients can keep working until you stop the service. Exported backups are local files you control; without a passphrase they are unencrypted streaming files. Locked and sensitive memories are included in full exports so a backup is complete; protect exports with a passphrase. **Hide MCP connection details** (privacy mode) masks only private MCP endpoint/port/setup-snippet/flow/test data by default with a screen-session **Reveal endpoint**; ordinary vault content and filenames are not masked. Screenshots and screen recordings are allowed, notifications omit endpoint/port/token, and sensitive clipboard copies carry Android's `IS_SENSITIVE` flag. Masking does not replace encryption at rest.

### MCP transport and privacy details
- Endpoint: `POST /mcp` with `Content-Type: application/json`, `Content-Length` and `Authorization: Bearer <token>`. `GET /mcp` returns 405 (no SSE stream).
- Default bind: `127.0.0.1` only. With **Allow same-Wi-Fi LAN access**, binds `0.0.0.0`, rejects non-private peers, checks `Host` matches the phone's local address and listener port, validates exact `Origin` authority/port if sent, and still requires a bearer token.
- Limits: 4 HTTP workers, queue capacity 16, protocol/header/runtime bounds, request bodies over 16 MiB rejected with `413`, local probe responses capped at 64 KiB, 60 failed auth attempts/minute per peer (`429` + `Retry-After`) and 120 requests/minute per token.
- MCP endpoint/port/host/snippets/flow/test details are hidden by default (`[HIDDEN]`) with a dedicated session-only reveal and **Copy endpoint**; **Connected clients** masks the endpoint while privacy is on. Ordinary vault content/filenames are not masked. The foreground notification is silent/low-importance/private/no-badge and shows **Endpoint hidden · loopback only** or **private LAN mode**, never host/port/tokens.
- Never port-forward this server or put it behind a public tunnel. ChatGPT/Claude web and mobile apps use vendor cloud-brokered connectors and cannot reach your phone's local server; local/private-Wi-Fi terminal clients can.
- Full setup and client limits: [AI_AGENT_SETUP.md](AI_AGENT_SETUP.md) and [MCP_SETUP.md](MCP_SETUP.md).

### Performance and progress notes
- Search uses a lean candidate metadata scan, mode-specific scoring, batched page-body fetch, throttled progress updates and a 12 MiB byte-bounded LRU cache; the controlled host A/B (not a phone benchmark) measured 1.4×–3.9× faster median p50 across keyword, semantic and hybrid modes. Folder and document lists are paginated in Rust (`folders.list`, `documents.list`, search `offset`, audit, storage, project context) instead of shipping entire lists or truncating.
- Graph queries are scoped and bulk-loaded in SQL with no default node cap. Rust owns organic spiral initialization, spatial-grid Force/Hierarchy/Radial/Clusters layouts, LOD/degree metadata and persisted coordinates in schema v6 (`graph_layout`), so navigation does not jump or recompute saved layouts. Graph generation exposes progress/cancel.
- Storage stats/inventory, individual file deletion, trash purge and project deletion execute in Rust/SQLite with schema v5 boundary triggers and v6 layout persistence. Deletions register in the Rust `OperationRegistry`, report progress and reject duplicate running operation IDs; cancellation is checked before commit, with a late cancel after commit returning an honest conflict.
- Project ZIP import/export, archive safety validation, checksum verification, PDF/DOCX preview extraction and graph-preference/token lifecycle persistence all run in Rust. ZIPs are streamed and never extracted to disk; there are no arbitrary archive/entry/count/path/ID caps, only disk capacity, ZIP constraints and 8 MiB preview extraction bounds. See [PACKAGE_FORMAT.md](PACKAGE_FORMAT.md).
- Lists use keyed `LazyColumn` rendering, explicit **Load more** paging and `ActionRunner`/tracked-operation lifecycle handling; large operations show `OperationProgressCard` with **Cancel**.
- Host benchmark numbers and limits (host container, not a phone) are in [PERFORMANCE.md](PERFORMANCE.md).

### Verification limits
- Automated: Rust unit/integration tests (**27 core unit + 43 integration + 1 JNI unit**, including streaming large files/backups/packages and rollback, atomic non-overwriting exports, update-check semver evaluation/URL validation, stateless utility dispatch, malicious ZIP rejection, graph scale to thousands of nodes with persisted layouts and low overlap, imported packages with colliding project/memory/entity IDs opening a unique-node graph, JNI panic containment, transactional schema v5/v6 migration, operation progress/cancel/duplicate/commit conflict, long fields/offset paging without truncation, deletion progress/cancel, locked/sensitive read defaults and wipe cleanup), formatting, clippy, controlled host search A/B and snapshot benchmarks (1,200 memories, 26 MiB streaming roundtrip), Android Kotlin compile and release APK assembly were run in this environment.
- Not verified here: physical Android rendering/touch/gestures, on-device install/upgrade, update-check network behavior, multiple screen sizes/low-RAM behavior, device rotation/insets, MCP endpoint reveal/screen capture/clipboard/notifications, Keystore/JNI runtime, notifications/foreground-service lifecycle, system document picker/save flows, share sheet, battery/OEM behavior, real client connections and device performance. No Android device, emulator or display is available in this environment. Host benchmark numbers are container measurements, not phone results.

---

## 5. Troubleshooting

| Problem | What to try |
|---|---|
| Welcome screen says **Unlock vault** but I forgot what to do | The vault is local to this phone. Unlock with the Keystore-wrapped key; there is no password reset or account recovery. If the Android Keystore key is lost, an exported database copy can only be recovered with the raw vault master key shown under **Show recovery key** before the key was lost. |
| **Create encrypted vault** or **Unlock vault** fails | Make sure you are on the same Android user/profile and the app data was not cleared or restored without the Keystore key. Clearing app data destroys the wrapped key by design. |
| MCP endpoint, port, snippets, flow diagram or test details show `[HIDDEN]` | **Hide MCP connection details** is on. Tap **Reveal endpoint** for the current session, or turn off **Hide MCP connection details** in **Account settings → Feedback & accessibility**. Reveal resets when you leave the screen/app or lock the vault. Normal vault content and filenames are intentionally not masked. |
| Search can't find a locked memory | Locked memories are hidden from search, graphs and AI by default. Open them from **Vault → All memories** or check whether they were locked. |
| Project graph is empty | The project has no non-locked, non-sensitive memories yet. Assign memories to it from **Quick capture → Organize & privacy → Project** or edit a memory's project. |
| Graph looks crowded | Use the zoom controls, pan, tap a node to select it, search or hide node types, or rely on the lazy memory list below the canvas. The appearance button can switch to Hierarchy/Radial/Clusters and adjust node size/labels. There is no built-in node cap; use project scope or filters if a huge graph feels heavy on low RAM. |
| Project ZIP import says unsupported | The package was made by a newer app with a higher package `format_version`. Update SecretVault before importing; nothing is partially imported. |
| Project ZIP import finds an existing project | The preview warns that IDs or names conflict. Import creates a separate copy with a unique name and fresh IDs; nothing is overwritten. Press **Cancel** to stop. |
| Project ZIP export is huge or slow | The ZIP streams the project's records and attachment bytes with no fixed app size cap; time and temp disk use grow with your data. Close other apps, free storage or split a very large project. Progress and **Cancel** are available; cancelling removes temp output before rename. |
| Token expired or revoked | Create a new token or **Rotate & reactivate** it on **Connected clients**; the old secret stops working immediately and the new one is shown once. |
| AI bridge stops immediately or cannot start | Unlock the vault once (the wrapped key must exist), check the port is free (default `8765`), check **Server settings**, and read any error/note on **MCP Connections**. Android may need notification permission to show the foreground notification. |
| **Test now** says token rejected | Copy/paste the token exactly (no spaces), confirm it was not revoked on **Connected clients**, and recreate one if unsure — tokens are shown once. |
| Laptop/desktop client cannot connect | Turn on **Allow same-Wi-Fi LAN access**, restart the service, reveal endpoint or use the phone's private Wi-Fi IP and port (for example `http://192.168.1.50:8765/mcp`), not `127.0.0.1`. Both devices must be on the same trusted private Wi-Fi. |
| ChatGPT / Claude web or mobile can't connect | Expected: official Claude/ChatGPT web/mobile apps use cloud-brokered connectors and cannot reach a phone-local server. Use a client that runs on the phone or on a computer on the same private Wi-Fi. Never expose the server publicly. |
| Notification disappears / client disconnects later | Android/OEM battery management can stop foreground services. Reopen SecretVault and **Start service**; optionally enable **Resume after restart** and allow background operation where you accept the tradeoff. No 24/7 uptime is guaranteed. |
| Backup import asks for a passphrase or fails | Use the exact passphrase from export. If the backup was exported blank, it is plain streaming `SVK2` and needs no passphrase. Corrupted or wrong-passphrase files fail authentication and nothing is written; legacy JSON backups also import. |
| Large operation seems stuck | Check the progress card (**OperationProgressCard**) for stage/bytes/percent and tap **Cancel** if needed; duplicate starts are blocked until the running operation finishes or is cancelled. |
| **Check for Updates** fails or shows a rate limit | Check the phone's connection and try again later. GitHub's unauthenticated API allows limited requests per hour; a timeout/network/HTTP/rate-limit error is shown in the Updates card and never affects vault data. |
| **Check for Updates** says an update is available | Tap **Open release page**, download the newer APK in your browser and install it manually over the existing app. Vault data is preserved; nothing installs automatically. |
| Text or buttons look too big/small | Use **Account settings → Large text** and Android system font size. Layouts wrap and stack key rows at narrow widths and large font scales. |
| Screen feels too animated | Enable **Account settings → Reduce motion** or Android's remove-animations setting. |
| Wipe did not remove an exported backup | Wipe removes local vault data and keys only; exported files are ordinary files you saved and must be deleted separately. |
| I deleted a project by mistake | Project deletion is immediate and cannot be undone; its graph links/preferences/layout are gone, but its memories and attachments were preserved unassigned. Recreate the project and reassign the memories if needed. |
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
