# AI Agent Setup (MCP) — Beginner to Advanced

SecretVault runs a private **Model Context Protocol (MCP)** server on your Android phone. An AI client can use it to search, capture and manage your encrypted notes without any cloud service or public internet listener. **This is optional:** SecretVault works fully offline without any AI client.

> **Last checked against official vendor documentation: 2026-12-24.** AI products change quickly. If a menu or config key differs, check the linked official documentation and the client's current MCP/HTTP transport support. No vendor affiliation is implied.

> **Privacy defaults:** **Privacy mode** is on by default. On **MCP Connections**, the endpoint, port, flow diagram and setup snippets are masked (`[HIDDEN]`) until you tap **Reveal endpoint** (session-only, resets when you leave the screen). **Copy endpoint** and snippet copy buttons still copy the real values to a clipboard marked sensitive. The foreground notification says **SecretVault MCP is running** / **Endpoint hidden · loopback only** (or **private LAN mode**) and never shows the host, port or tokens. Tokens/recovery keys use dedicated one-time reveal controls. Ordinary vault content, filenames and search fields are not masked.

---

## Part A — Beginner guide (plain language, 5 minutes)

### A1. Terms explained

| Term | What it means |
|---|---|
| **MCP (Model Context Protocol)** | A standard way for an AI app to ask a tool (here, SecretVault) to list capabilities and call tools like search or capture. |
| **AI client** | The app or CLI that connects to SecretVault (for example Claude Code or Codex CLI). |
| **MCP Connections** | The SecretVault screen that starts/stops the local server, creates tokens and shows setup snippets. Open it from **Home → Connect a local AI**. |
| **AI bridge running / LIVE** | The local server is running in an Android foreground service. **AI bridge stopped / OFF** means no client can connect. |
| **Loopback (`127.0.0.1`)** | The phone talking to itself. The default server listens only here, so other devices cannot reach it. |
| **LAN mode** | The opt-in **Allow same-Wi-Fi LAN access** setting that lets a computer on your trusted private Wi-Fi connect to your phone. Plain HTTP, still requires a token. Never expose it to the internet. |
| **Client token / bearer token** | A password-like secret created for one client. It is shown once, stored only as a hash, and can be rotated, revoked, revoked in bulk or permanently deleted. It never unlocks the vault. |
| **Scope** | Permission granted to a token: `memory:read`, `memory:write`, `memory:delete`, `memory:read:sensitive`. |
| **Foreground service** | The Android service that keeps the MCP server alive with a visible notification. Android battery management can still stop it. |

### A2. Which apps can connect? (one-minute truth table)

| Client / surface | Can it connect directly to SecretVault on your phone? | How / limits |
|---|---|---|
| **Claude Code** (CLI / IDE) on the same Android phone via a local terminal environment | **Yes, if it can run there** | Streamable HTTP + `Authorization: Bearer`; use `http://127.0.0.1:<port>/mcp` |
| **Claude Code** (CLI / IDE) on a laptop/desktop | **Yes, with private-LAN mode** | Enable **Allow same-Wi-Fi LAN access**, then use `http://<phone-private-IP>:<port>/mcp` on trusted Wi-Fi; plain HTTP, keep the token secret |
| **OpenAI Codex CLI** on the same phone via a terminal environment, or **ChatGPT desktop app / Codex CLI / IDE extension** on a computer | **Yes, with the right host + LAN mode** | These clients share Codex host MCP configuration (`~/.codex/config.toml` or `.codex/config.toml`); Streamable HTTP + bearer token. A computer reaches the phone only with LAN mode on. **ChatGPT desktop is not an Android app.** |
| **Other on-device terminal MCP clients** | **Yes, if your terminal can run the client and reach loopback** | `http://127.0.0.1:<port>/mcp` on the phone itself |
| **Other desktop MCP clients** with documented Streamable HTTP + static header support | **Yes, with private-LAN mode** | Add URL + `Authorization: Bearer` header; verify exact field names in that client's official docs |
| **Claude Desktop cloud/custom connectors** | **No, not directly** | Anthropic's cloud connects to the remote server from Anthropic infrastructure across Claude web, Claude Desktop, Cowork and mobile apps. Requires public HTTPS on port 443 (or an Enterprise MCP tunnel). It cannot reach your phone's loopback or private LAN |
| **Claude Desktop local MCP configuration** (`claude_desktop_config.json` / desktop extensions) | **Not a documented direct path for SecretVault** | Anthropic documents this as a separate local mechanism on the computer and documents desktop extensions for local MCP server packages. The official pages checked here do not document adding a custom-header Streamable HTTP server like SecretVault's; do not assume it works. Use Claude Code, Codex CLI or another documented HTTP client instead |
| **Claude web / Claude mobile / Cowork cloud sessions** | **No, not directly** | Same cloud-brokered connector rule: public HTTPS port 443, not `127.0.0.1` on your phone |
| **ChatGPT web (`chatgpt.com`) / ChatGPT mobile** | **No, not directly** | ChatGPT custom MCP servers and plugins use remote/cloud-connected endpoints. OpenAI's help FAQ explicitly answers **"Can I connect custom MCP servers on mobile?"** with **"No - web only"** and **"Can I connect to a local MCP server?"** with **"Not directly."** ChatGPT plugins that include local MCP apps run only on ChatGPT Desktop, not on web or mobile. Availability varies by app, plan, region, workspace, role, model and interface |
| **OpenAI API MCP tool** | **No direct phone-local path** | Requires a remote server URL reachable by OpenAI, or OpenAI's separate Secure MCP Tunnel product. Not needed for local Codex/desktop use and not provided by SecretVault |
| **Public tunnel / port-forwarding workaround** | **Unsupported and unsafe** | SecretVault has no cloud gateway, OAuth server, TLS or public HTTPS endpoint. Do not expose your vault to the internet to make cloud apps work. Vendor/beta tunnel options (for example Tailscale Funnel's beta ports, Cloudflare Quick Tunnels with limitations/SSE gaps, or vendor-hosted MCP tunnels) remain cloud-brokered, add third-party exposure/availability/security tradeoffs, and are not supported or required by SecretVault |

#### Why ChatGPT/Claude web and mobile cannot connect to your phone

There are two different MCP connection models:

1. **Local MCP client** — the AI client software runs on the same device or private network as the server and opens an HTTP connection to `127.0.0.1` or a private LAN IP. Claude Code, Codex CLI and similar developer clients work this way.
2. **Remote / cloud-brokered MCP connector** — you paste a URL into a web or mobile app, and the vendor's **cloud servers** connect to that URL from outside your phone. Anthropic states that custom connectors connect from Anthropic's cloud infrastructure across *all* Claude clients (including Claude web, Claude Desktop, Cowork and mobile) and that the server must be reachable over public HTTPS on port 443 unless using an Enterprise MCP tunnel. OpenAI's ChatGPT web/mobile plugins and API MCP tools likewise use remote servers/connectors; the API also offers the separate Secure MCP Tunnel product.

A phone-local server at `http://127.0.0.1:8765/mcp` is reachable only from inside the phone. A cloud server cannot route to that loopback address, and Android apps generally cannot reach another app's loopback port unless the client runs in the same device network context. SecretVault deliberately does **not** provide a public bridge, tunnel, port-forwarding helper or cloud gateway.

**Therefore:**

- **Pure phone-only use requires a client that can run on the phone itself** (for example a terminal/Linux environment capable of running Claude Code, Codex CLI or another Streamable HTTP MCP client). This is not the same as installing the ChatGPT or Claude Android consumer apps; those are cloud clients and cannot attach to SecretVault's loopback HTTP port.
- **For ChatGPT desktop / Codex CLI / Claude Code on a computer**, join the same trusted private Wi-Fi, enable SecretVault's explicit **Allow same-Wi-Fi LAN access**, and use the phone's private IP URL. Plain HTTP is used because this is a local-network feature; do not use it on untrusted Wi-Fi.
- **Do not** use ngrok, Cloudflare Tunnel/Quick Tunnels, Tailscale Funnel, router port-forwarding or a public reverse proxy/tunnel helper for SecretVault. That is unsupported and unsafe; practical mobile/cloud alternatives that keep data private and need no public MCP endpoint or mandatory cloud are below.
- **ChatGPT mobile and Claude mobile cannot connect directly to SecretVault's HTTP port**, and there is no official on-device workaround in this build. Anthropic's documented **MCP tunnels** and OpenAI's **Secure MCP Tunnel** connect vendor-supported products to private servers, but they are vendor/cloud-assisted infrastructure features subject to plan/org constraints (for example Anthropic notes MCP tunnels are unavailable to HIPAA-ready organizations) and are not implemented or offered by SecretVault. Local MCP apps inside Claude/OpenAI desktop plugins are desktop-only.

#### Practical secure, free alternatives (no public MCP endpoint, no mandatory cloud)

1. **Manual share/copy/import-export (works with every official mobile AI app today):** capture or export the specific note/text from SecretVault and paste/share it into the Claude or ChatGPT app; import relevant AI output back as a new memory. Project ZIP and encrypted full backups transfer between installations/devices without MCP. This is the most reliable path for official mobile apps and requires no network listener.
2. **Local/private-Wi-Fi MCP clients when you need live tool calls:** Claude Code or Codex CLI running in a terminal on the phone can use `http://127.0.0.1:<port>/mcp`; a laptop/desktop on trusted private Wi-Fi can use **Allow same-Wi-Fi LAN access** with the phone's private IP and a bearer token. Plain HTTP is intentional for local/private networks; never expose it publicly.
3. **Custom on-phone MCP client:** an open-source/local Android MCP client that supports Streamable HTTP + static `Authorization` header could connect to loopback on the phone itself. This is **not** official Claude or ChatGPT integration; no such client is bundled or verified here, and listing this option is not a compatibility claim.
4. **Rejected alternatives:** public HTTPS tunnels/reverse proxies, opening router ports, and hosting the vault elsewhere would expose SecretVault's unencrypted-HTTP, token-only server and/or route vault data through third-party cloud infrastructure, contrary to the phone-only/no-mandatory-cloud design. Tailscale Funnel (beta limited ports), Cloudflare Quick Tunnels (temporary URLs and SSE limitations) and vendor MCP tunnels remain cloud/vendor-brokered and are not supported by this app.

#### Plan / subscription and workspace notes (as documented)

- **Anthropic custom connectors (remote MCP):** official docs list availability on Claude, Cowork and Claude Desktop for Free, Pro, Max, Ultra, Team and Enterprise plans; Free users are limited to one custom connector; Team/Enterprise connector management requires owner roles. These are still cloud-brokered remote connectors, so this does not create a direct phone-local path.
- **Claude Code / Codex CLI / ChatGPT desktop:** availability and usage limits follow each vendor's app/plan/account terms. The MCP configuration and Streamable HTTP support described below are documented client capabilities; this guide does not claim a particular free/paid tier is sufficient for all usage. Check the vendor's current plan and client documentation.
- **ChatGPT web/mobile connected apps/plugins:** OpenAI's Help Center states that app availability depends on the app, ChatGPT plan, region, workspace, role, model and interface. Being able to install an app/plugin does not let it reach your phone's localhost.
- **OpenAI API MCP/Secure MCP Tunnel:** this is a separate developer/API product with its own account and billing; it does not make a phone-local SecretVault endpoint reachable without hosting/tunneling infrastructure, which SecretVault does not provide.

### A3. Start the server (numbered steps)

1. Unlock SecretVault.
2. On **Home**, tap **Connect a local AI** (this opens **MCP Connections**).
3. Leave the default **Port (1024–65535)** as `8765` unless you need another.
4. Leave **Allow same-Wi-Fi LAN access** **off** if the AI client runs on this same phone. Turn it on only when a trusted computer on your private Wi-Fi needs to connect; turn it off again when finished.
5. Tap **Start service**. On Android 13+ allow notifications so the required foreground notification is visible; it says **SecretVault MCP is running** and **Endpoint hidden · loopback only** (or **private LAN mode**) with **Stop service** and **Open SecretVault** actions — the notification never shows the host, port or tokens.
6. Confirm the status card says **AI bridge running** and shows a **LIVE** pill. The endpoint (`http://127.0.0.1:8765/mcp` by default) is masked as `[HIDDEN]`; tap **Reveal endpoint** to view it for this session or **Copy endpoint** to copy it. Setup snippets and the flow diagram stay `[HIDDEN]` until revealed; their copy buttons copy the real values to a sensitive-flagged clipboard.

The server runs in an Android foreground service with its own Rust handle. Locking or leaving the app UI does **not** stop it; tapping **Stop service** or force-stopping the app does. Android/OEM battery management can still stop it; see Part D.

### A4. Create a token (numbered steps)

1. On **MCP Connections**, tap **Connected clients**.
2. Tap **Generate new token** (the **New MCP token** dialog opens).
3. In **Client name (e.g. Claude Code)**, give it a clear name (for example `Laptop Claude Code`).
4. Pick only the scopes it needs under **Scopes**:
   - `memory:read` — search/read unlocked normal memories and project context; required for MCP resources and prompts too.
   - `memory:write` — capture memories and update unlocked memories.
   - `memory:delete` — soft-delete unlocked memories only with explicit `confirm=true`.
   - `memory:read:sensitive` — also read and manage sensitive memories (never locked ones).
5. Optionally choose expiry (**No expiry**, **7 days** or **30 days**), then tap **Generate token**. Copy it immediately with **Copy token**. It is shown **once**; only a SHA-256 hash and non-secret prefix are stored. Tap **Dismiss & clear** when done (this clears the one-time secret and copied clipboard content).

Use a separate token for each client so you can revoke one without disrupting others. Existing rows show status (active/expired/revoked), prefix, scopes, creation, last use and expiry. Manage them on **Connected clients** (**Rotate token**, **Revoke**, **Revoke all**, **Delete permanently**) or edit scopes from **Permissions**. Rotation and revocation take effect immediately; rotation returns a new one-time secret.

### A5. Test before configuring the client (numbered steps)

1. On **MCP Connections**, expand **Test connection**.
2. Enter **Port** (default `8765`) and, optionally, paste the token you just created in **Client token (optional)**.
3. Tap **Test now**. SecretVault's Rust core performs a loopback probe:
   - `/health` must return HTTP 200.
   - If a token was entered, an MCP `initialize` request must return HTTP 200 with a JSON-RPC result.
4. A green result (**Health OK · token accepted** or **Health OK · type a token to test auth**) confirms the listener works; **Health OK · token rejected** means the token is wrong/revoked. Tokens containing control characters are rejected as invalid input.

### A6. What the AI sees: projects and graphs

SecretVault's graph tool accepts an explicit scope. A **project graph** returns only memories assigned to that project (`scope=project` + the project ID) and validates that the project exists, so an empty project returns an empty graph and a deleted/unknown project returns a not-found error. A **global graph** (`scope=global`) is an explicit overview across projects and is never returned silently when a project scope was requested. Rust `graph`, `project.context` and `relationships.find` APIs default `include_locked=false`, and graph requests default `include_sensitive=false`; locked and sensitive memories are excluded unless the request explicitly allows them and the token has the required scope (`memory:read:sensitive` for sensitive). Graphs have no default node cap (optional caller `max_nodes` is honoured when positive), and Rust generates organic layouts (golden-spiral start + jitter, spatial-grid Force/Hierarchy/Radial/Clusters) with LOD/degree metadata and persisted coordinates in SQLite schema v6. The Android **Project graph** and optional **Global graph** screens send no `max_nodes`, `include_sensitive=false`, `include_locked=false`. See [USER_GUIDE.md](USER_GUIDE.md#project-graph-vs-global-graph) for the UI difference.

---

## Part B — Advanced guide: client setup

The pieces every compatible local HTTP client needs are:

- **URL:** `http://<PHONE_PRIVATE_IP>:<port>/mcp` when the client is on a computer (LAN mode on in SecretVault), or `http://127.0.0.1:<port>/mcp` only if the client is truly on the same phone.
- **Header:** `Authorization: Bearer <token>`
- **Transport:** Streamable HTTP `POST` JSON-RPC to `/mcp`. SecretVault does not offer an SSE stream (`GET /mcp` returns 405), OAuth, stdio or stdio-to-HTTP bridging.
- **Content-Type:** `application/json` on POST; also send `Content-Length` (SDK/HTTP client does this automatically).

### B1. Claude Code (same phone via terminal, or computer on private LAN)

Claude Code officially supports Streamable HTTP MCP servers with static headers. From the official docs:

```bash
claude mcp add --transport http <name> <url> --header "Authorization: Bearer <token>"
```

If Claude Code runs **on the same Android phone** in a terminal environment that can reach loopback (only when such an environment is available to you):

```bash
claude mcp add --transport http secretvault http://127.0.0.1:8765/mcp \
  --header "Authorization: Bearer sv_YOUR_TOKEN"
```

For Claude Code running on a **laptop/desktop**, first enable **Allow same-Wi-Fi LAN access** in SecretVault, tap **Stop service** then **Start service** to apply the network change, and use the phone's private Wi-Fi IP address:

```bash
claude mcp add --transport http secretvault http://192.168.1.50:8765/mcp \
  --header "Authorization: Bearer sv_YOUR_TOKEN"
```

> **Important:** `127.0.0.1` means "this device". On a laptop, it points to the laptop itself, not your phone. Use the phone's exact private LAN IP in LAN mode, and keep the client on the same private Wi-Fi network.

Verify with:

```bash
claude mcp list
claude mcp get secretvault
```

Or create a project or user `.mcp.json` entry. The `type` field is required when `url` is present; Claude Code accepts `http` and `streamable-http` as aliases:

```json
{
  "mcpServers": {
    "secretvault": {
      "type": "http",
      "url": "http://127.0.0.1:8765/mcp",
      "headers": {
        "Authorization": "Bearer sv_YOUR_TOKEN"
      }
    }
  }
}
```

Official reference: <https://code.claude.com/docs/en/mcp>.

### B2. OpenAI Codex CLI / ChatGPT desktop app (computer on private LAN)

OpenAI's Codex MCP docs state that the **ChatGPT desktop app, Codex CLI and IDE extension share MCP configuration** for the same Codex host, and support Streamable HTTP servers with bearer token authentication. Configure MCP entries in `~/.codex/config.toml` (or a trusted project's `.codex/config.toml`):

```toml
[mcp_servers.secretvault]
url = "http://<PHONE_PRIVATE_IP>:8765/mcp"
bearer_token_env_var = "SECRETVAULT_MCP_TOKEN"
```

`bearer_token_env_var` is the documented way to pass a bearer token via an environment variable instead of writing it into `config.toml`. Launch the client from a shell that sets it:

```bash
export SECRETVAULT_MCP_TOKEN="sv_YOUR_TOKEN"
```

Alternatively, the docs list `http_headers` for static headers if your client version does not use the environment-variable option:

```toml
[mcp_servers.secretvault]
url = "http://<PHONE_PRIVATE_IP>:8765/mcp"
http_headers = { Authorization = "Bearer sv_YOUR_TOKEN" }
```

Notes:

- **ChatGPT desktop is not an Android app.** It runs on a computer and can reach SecretVault only over private Wi-Fi with LAN mode enabled on the phone.
- OpenAI's docs show the basic CLI `codex mcp add` examples for stdio servers and separate HTTP/OAuth options; editing `config.toml` as above is the clearest documented configuration for a static bearer-token Streamable HTTP server. Use `codex mcp list` / `/mcp` to check status.
- Do not use ChatGPT web plugins/workarounds: ChatGPT web uses remote MCP plugins via cloud-hosted servers, not a phone-local HTTP endpoint.
- The OpenAI API MCP tool expects a remote public server URL or the separate OpenAI Secure MCP Tunnel product. Neither is needed for this local Codex/desktop path, and SecretVault does not provide a public tunnel.

Official references:
- <https://developers.openai.com/codex/mcp/> (shared config, Streamable HTTP, bearer auth, `bearer_token_env_var`, `http_headers`)
- <https://help.openai.com/en/articles/11487775-connected-apps-in-chatgpt> (connected apps/plugins availability)
- <https://platform.openai.com/docs/guides/tools-connectors-mcp> (API MCP remote server / Secure MCP Tunnel context)

### B3. Claude Desktop and other desktop MCP clients

#### Claude Desktop

Anthropic's docs distinguish two mechanisms:

1. **Custom cloud connectors** are brokered through Anthropic's cloud and require a public HTTPS server on port 443 (or Enterprise MCP tunnel). They cannot connect to SecretVault on your phone.
2. **Local MCP servers / desktop extensions on Claude Desktop** are separate from cloud connectors and run on the local computer; they are not available in claude.ai or cloud Cowork sessions. The official local-MCP page checked here documents desktop extensions and local server packages. It does **not** document configuring a custom-header Streamable HTTP server like SecretVault's, so SecretVault does not claim a direct Claude Desktop configuration path. Use a client with documented HTTP transport (Claude Code, Codex CLI) or another client below.

References:
- Remote custom connectors (cloud bridge, HTTPS 443): <https://support.claude.com/en/articles/11175166-get-started-with-custom-connectors-using-remote-mcp>
- Local MCP servers on Claude Desktop (desktop extensions/local mechanism): <https://support.claude.com/en/articles/10949351-getting-started-with-local-mcp-servers-on-claude-desktop>

#### Other desktop clients / generic Streamable HTTP setup

Clients such as Cursor, Zed, Continue, Gemini CLI or other MCP-capable tools may support Streamable HTTP with custom headers. SecretVault cannot verify every client or version; check the client's current official docs for the exact field names.

Example JSON shape (field names vary by client; Claude Code uses this shape, and other clients may differ):

```json
{
  "mcpServers": {
    "secretvault": {
      "type": "http",
      "url": "http://127.0.0.1:8765/mcp",
      "headers": {
        "Authorization": "Bearer sv_YOUR_TOKEN"
      }
    }
  }
}
```

For a Gemini CLI example, its official docs list `httpUrl` and `headers` under `mcpServers`; check its current docs before copying:

```json
{
  "mcpServers": {
    "secretvault": {
      "httpUrl": "http://<PHONE_PRIVATE_IP>:8765/mcp",
      "headers": {
        "Authorization": "Bearer sv_YOUR_TOKEN"
      }
    }
  }
}
```

Do not guess a config format a client does not document.

---

## Part C — What the AI can do, and how it is constrained

SecretVault exposes MCP tools, resources and prompts over the same Rust handler. The exact tool list is available in `tools/list`; common tools include:

- `search_memories`, `get_memory`, `get_project_context`, `list_recent_memories`
- `capture_memory`, `update_memory`, `delete_memory` (requires explicit `confirm=true`)
- `get_memory_sources`, `find_relationships`, `summarize_related_memories`
- `get_knowledge_graph` (explicit `project_id` for project scope or global overview)

Rules enforced in Rust:

- **Locked memories** are never readable, searchable, editable, deletable, mergeable, restorable, or leaked through relationships, tags, summaries, resources, prompts or project context — regardless of token scopes.
- **Sensitive memories** require `memory:read:sensitive` to read, update or delete. A client without that scope cannot modify or downgrade them.
- **AI-created memories** default to `needs_review`; AI cannot create locked memories.
- Unknown/extra arguments are rejected by strict schemas.
- Audit entries record actor/action/resource but never memory contents or query text.
- MCP `resources/templates/list` and `prompts/list` require `memory:read`.
- Per-token rate limit: 120 requests/minute; failed auth: 60/minute per peer with `429` + `Retry-After`.

Rust enforces all authorization; Kotlin/Compose only displays state and calls JNI.

Protocol details: `POST /mcp` requires `Content-Type: application/json` and `Content-Length`; `GET /mcp` is rejected (SSE-only clients are not supported). `Host` is mandatory and must name loopback (or, with LAN mode, the exact phone private address reached), with an explicit port equal to the listener port if present. `Origin` (if sent) must be exactly the matching `http://` loopback/local authority on the listen port. Duplicate `Host`, `Content-Length`, `Authorization`, `Content-Type`, `Origin`, `Accept` or `Transfer-Encoding` headers are rejected. Bearer scheme matching is case-insensitive; token values are exact.

---

## Part D — Troubleshooting

| Symptom | What to check |
|---|---|
| Service stops immediately or says stopped | Unlock SecretVault once so the Keystore-wrapped key exists; check the port is free; check any error on **MCP Connections**. |
| **Test now** cannot reach the listener | Tap **Start service**, confirm **AI bridge running** and **LIVE**, and verify the test **Port** matches the endpoint. |
| Client gets `401` / invalid token | Check whether the token expired or was revoked on **Connected clients**, rotate it or create a fresh one. Tokens are shown once; a revoked/rotated/deleted/expired token fails immediately. Check the `Authorization: Bearer ...` header exactly (the scheme is case-insensitive; the token is not). |
| Client gets `403` invalid host/origin | Use `127.0.0.1`/`localhost`/`::1` for loopback, or the phone's exact private Wi-Fi IP with LAN mode on and the same port. Client `Origin` headers, if sent, must be exactly `http://<host-or-ip>:<port>` on that listen port. |
| Client gets `411` / `415` / `406` | Client must send `Content-Type: application/json` and `Content-Length` via Streamable HTTP POST; `Accept`, if present, must allow `application/json` (or `*/*`). GET/SSE-only clients will not work. |
| Client gets `429` | Rate limit: 60 failed auth attempts per minute per peer (with `Retry-After`), or 120 requests per client token per minute. Wait and retry; fix retry loops. |
| Works in **Test now** but not from laptop | The service binds `127.0.0.1` unless **Allow same-Wi-Fi LAN access** is enabled. Turn it on, tap **Stop service** then **Start service**, confirm both devices are on the same private Wi-Fi, and use `http://<phone-private-IP>:<port>/mcp`. |
| Works, then disconnects later | Android battery optimization/OEM policy may stop the foreground service. Open SecretVault, tap **Start service**, and allow background operation for SecretVault if you accept the tradeoff. |
| ChatGPT / Claude web or mobile won't connect | Expected: they cannot reach your phone's local server. See Part A2. Do not expose the server publicly. |
| Claude Desktop won't accept the URL | Expected for the documented cloud connector/local extension paths. Use Claude Code, Codex CLI or another documented Streamable HTTP client. |
| Graph tool returns not found | For project scope, pass the current `project_id`; deleted projects intentionally return not found rather than global data. Use global scope explicitly for an overview. |

More protocol details are in [MCP_SETUP.md](MCP_SETUP.md); day-to-day usage is in [USER_GUIDE.md](USER_GUIDE.md).

---

## Part E — Security rules (read this)

- **Never expose the port to the public internet** — no router port forwarding, no public tunnels, no reverse proxy. The server is plain HTTP (no TLS) and designed for loopback or trusted private Wi-Fi only.
- **Tokens are passwords.** Create one per client, grant the minimum scopes, set an expiry for temporary clients, and rotate/revoke/delete tokens you no longer use on **Connected clients**. Dismissing the one-time secret clears it from the screen. These are MCP bearer credentials only and never unlock the vault.
- **Sensitive scope is powerful.** `memory:read:sensitive` lets a client read, update and delete sensitive memories (not locked ones). Use it only when necessary.
- **LAN mode is a risk tradeoff.** Any device on the same private network that knows a valid token can connect. Use it only on trusted Wi-Fi and turn it off when done.
- **Review AI tool approvals.** A connected AI can write/delete within its scopes; prompt injection from other content remains possible. Avoid granting `memory:delete` unless needed.
- **Check the audit log** in SecretVault if you want to see which client performed actions. Audit entries never store note contents or query text.
- **Privacy mode is on by default.** The endpoint/port/setup snippets are `[HIDDEN]` until you use **Reveal endpoint**; **Copy endpoint** and snippet copy buttons copy real values to an Android sensitive-flagged clipboard. The foreground notification never shows host, port or tokens. Reveal state is session-only and resets on leaving the screen/app or locking; masking complements encryption at rest.
- **No cloud requirement.** SecretVault contains no telemetry, no pricing/subscription API, no remote sync and no public MCP endpoint.

---

## Part F — Background service limits and official sources

SecretVault uses an Android foreground service with a persistent notification and optional explicit boot recovery (**Resume after restart**). Android can still stop the process under low memory, force-stop, or aggressive OEM battery management. No 24/7 uptime guarantee is made. If a client disconnects, open SecretVault and check **MCP Connections**. See [ANDROID_BACKGROUND_SERVICE.md](ANDROID_BACKGROUND_SERVICE.md).

### Official sources checked (2026-12-24)

- Anthropic Help Center — Get started with custom connectors using remote MCP (cloud-brokered from Anthropic cloud across claude.ai, Claude Desktop, Cowork and mobile; public internet/HTTPS port 443 required unless org uses an MCP tunnel; plan availability incl. Free limit of one custom connector): <https://support.claude.com/en/articles/11175166-get-started-with-custom-connectors-using-remote-mcp>
- Anthropic Help Center — Use connectors to extend Claude's capabilities (cloud connectors vs local mechanisms; local connectors/plugins with local MCP servers run through desktop app only): <https://support.claude.com/en/articles/11176164-use-connectors-to-extend-claude-s-capabilities>
- Anthropic Help Center — Local MCP servers on Claude Desktop (desktop extensions/local mechanism, desktop-only): <https://support.claude.com/en/articles/10949351-getting-started-with-local-mcp-servers-on-claude-desktop>
- Anthropic Help Center — MCP tunnels (vendor cloud tunnel for private servers; plan/org constraints): <https://support.claude.com/en/articles/14290952-mcp-tunnels>
- Anthropic Help Center — Use Claude Cowork on web, desktop, and mobile (local MCP connectors/plugins work through the desktop app only): <https://support.claude.com/en/articles/15520349-use-claude-cowork-on-web-desktop-and-mobile>
- Anthropic Help Center — Use Claude with Android apps: <https://support.claude.com/en/articles/11869629-use-claude-with-android-apps>
- Anthropic Help Center — Use Claude with iOS apps: <https://support.claude.com/en/articles/11869619-use-claude-with-ios-apps>
- Anthropic Help Center — Use Claude app intents, shortcuts, and widgets on iOS: <https://support.claude.com/en/articles/10263469-use-claude-app-intents-shortcuts-and-widgets-on-ios>
- OpenAI Help Center — Connecting custom MCP servers in ChatGPT (custom MCP servers/remote endpoints; FAQ states mobile **"No - web only"** and local MCP server **"Not directly"**, directing private servers to Secure MCP Tunnel): <https://help.openai.com/en/articles/12584461-connecting-custom-mcp-servers-in-chatgpt>
- OpenAI Help Center — Plugins in ChatGPT (local MCP apps run on ChatGPT Desktop only; not available on web or mobile): <https://help.openai.com/en/articles/20001256-plugins-in-chatgpt>
- OpenAI Help Center — Connected apps in ChatGPT (availability varies by app/plan/region/workspace/role/model/interface): <https://help.openai.com/en/articles/11487775-connected-apps-in-chatgpt>
- OpenAI Codex docs — Model Context Protocol (ChatGPT desktop / Codex CLI / IDE share Codex host config; Streamable HTTP + Bearer auth; `~/.codex/config.toml`, `bearer_token_env_var`, `http_headers`; local Codex clients): <https://developers.openai.com/codex/mcp/>
- OpenAI API docs — MCP servers and Secure MCP Tunnel (remote server URL/tunnel context): <https://platform.openai.com/docs/guides/tools-connectors-mcp>
- Claude Code docs — Connect Claude Code to tools via MCP (Streamable HTTP transport, `claude mcp add --transport http`, `--header`, `.mcp.json` `type: "http"` / `"streamable-http"`): <https://code.claude.com/docs/en/mcp>
- Gemini CLI docs — MCP servers (`httpUrl`, `headers`): <https://geminicli.com/docs/tools/mcp-server/>
- Model Context Protocol specification (transports, including Streamable HTTP; current spec draft checked for HTTP/SSE behavior): <https://modelcontextprotocol.io/>

### Limits of this verification

- The repository maintainers are not affiliated with OpenAI, Anthropic, Google or other MCP client vendors.
- Vendor plans, menus and client features can change; links above are the source of truth. Mobile/cloud connector availability and transport rules can change faster than local clients; re-check official docs before relying on a specific app.
- No official Claude or ChatGPT Android/iOS app path to a phone-local MCP server was found in the official documentation checked. Claude mobile/cloud and ChatGPT web/mobile are cloud-brokered/remote; Claude Desktop/OpenAI desktop local plugin mechanisms are desktop-only. SecretVault therefore makes no claim of official mobile-app MCP compatibility.
- No physical Android device/emulator was available in this environment, so the in-app buttons, MCP endpoint reveal/copy behavior, foreground notification actions/content and real-client connections were compiled and Rust-tested but not exercised on-device here. The Rust HTTP/MCP protocol, scope enforcement, Host/Origin/port checks, header rules, rate limits, streaming/rollback, graph scale/persistence/collision-safe imported IDs, JNI panic containment and probe were tested with automated tests (14 core unit + 39 integration + 1 JNI unit tests overall); see [PERFORMANCE.md](PERFORMANCE.md) and [USER_GUIDE.md](USER_GUIDE.md) for host-only measurements and verification gaps.
