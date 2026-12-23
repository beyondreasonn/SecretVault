# MCP Setup

SecretVault hosts an MCP server **on the phone itself**. No cloud gateway, remote hosting or public internet listener is part of this build. For the beginner-friendly compatibility guide (ChatGPT/Claude web & mobile, Claude Code, Codex, other clients, official source links), see [AI_AGENT_SETUP.md](AI_AGENT_SETUP.md).

## 1. Start the local server

1. Unlock SecretVault.
2. Open Home's local AI/MCP card to open **MCP Connections**.
3. Choose a port (default `8765`) and keep **Allow same-Wi-Fi LAN access** off unless you specifically need another device on your private Wi-Fi to connect.
4. Tap **Start service**. On Android 13+ grant notification permission when prompted; the foreground notification is required for reliable background operation and includes **Stop service** and **Open SecretVault** actions.
5. Verify the status card says **MCP service running** with `http://127.0.0.1:8765/mcp` (or your chosen port).

The server runs in an Android foreground service with its own Rust handle. Locking or closing the UI does not stop it; stopping the service or force-stopping the app does.

## 2. Create a client token

1. On **MCP Connections**, tap **Connected clients**.
2. Tap **New client token** (the **New MCP client** dialog), name the client and choose only the scopes it needs:
   - `memory:read` — search/read unlocked memories and project context; required for MCP resources and prompts.
   - `memory:write` — capture/update unlocked memories.
   - `memory:delete` — soft-delete unlocked memories with explicit `confirm=true`.
   - `memory:read:sensitive` — include/update/delete sensitive (never locked) memories.
3. Copy the token immediately; it is shown once. Only a SHA-256 hash is stored in the encrypted vault.
4. Manage capabilities later on **Permissions** (from MCP Connections → **Token permissions**). Revoking a token invalidates it immediately.

Use **Test connection** on **MCP Connections** to run the Rust probe: it checks `/health` and, if you paste the token, sends an MCP `initialize` request with `Authorization: Bearer <token>`.

## 3. Configure a local MCP client

Use the Streamable HTTP MCP endpoint shown on **MCP Connections**:

```json
{
  "mcpServers": {
    "secretvault": {
      "type": "http",
      "url": "http://127.0.0.1:8765/mcp",
      "headers": {
        "Authorization": "Bearer <YOUR_TOKEN>"
      }
    }
  }
}
```

Claude Code equivalent:

```bash
claude mcp add --transport http secretvault http://127.0.0.1:8765/mcp \
  --header "Authorization: Bearer <YOUR_TOKEN>"
```

OpenAI Codex `~/.codex/config.toml` equivalent:

```toml
[mcp_servers.secretvault]
url = "http://127.0.0.1:8765/mcp"
bearer_token_env_var = "SECRETVAULT_MCP_TOKEN"
```

Field names vary by client; the required pieces are the Streamable HTTP URL and `Authorization: Bearer <token>`. A client running in another Android app/terminal environment must be able to reach loopback on the same device; a client on a laptop uses **LAN mode** below. ChatGPT and Claude web/mobile cloud connectors cannot reach `127.0.0.1` on your phone — see [AI_AGENT_SETUP.md](AI_AGENT_SETUP.md).

The endpoint is JSON-RPC 2.0 MCP over Streamable HTTP and supports:
- `initialize`, `ping`, `notifications/initialized`
- `tools/list`, `tools/call`
- `resources/list`, `resources/templates/list`, `resources/read`
- `prompts/list`, `prompts/get`

Requirements enforced by the Rust listener:
- POST `/mcp` requires `Content-Type: application/json` and `Content-Length`; GET `/mcp` is rejected (SSE-only clients are not supported).
- `Host` is mandatory and must name loopback (or, with LAN mode, the exact phone private address reached), with an explicit port equal to the listener port if present.
- If `Origin` is present it must be exactly the matching `http://` loopback/local authority on the listen port.
- Duplicate `Host`, `Content-Length`, `Authorization`, `Content-Type`, `Origin`, `Accept` or `Transfer-Encoding` headers are rejected.
- Bearer scheme matching is case-insensitive; token values are still exact.

## 4. Optional: private same-Wi-Fi LAN mode

Enable **Allow same-Wi-Fi LAN access**, restart the service and use `http://<phone-lan-ip>:<port>/mcp`. Safeguards:

- Binds `0.0.0.0` only after explicit opt-in.
- Rejects non-private/non-loopback peer addresses.
- Requires the `Host` header to match the phone's local address reached by the socket and the exact listen port.
- Rejects mismatched browser `Origin` headers.
- Still requires a bearer token with the same scopes and rate limits.
- Never port-forward or expose this port to the public internet. Prefer loopback mode when the MCP client runs on the same phone; a laptop/desktop client can use trusted private Wi-Fi with LAN mode on.
- SecretVault does not provide a public gateway, tunnel, or public HTTPS endpoint.

## 5. Background behavior and recovery

- Notification actions: **Open SecretVault** opens **MCP Connections**; **Stop service** stops the Rust server and foreground service.
- Optional **Resume after restart** enables `BOOT_COMPLETED` recovery only when the service was enabled and the AndroidKeystore-wrapped key is available.
- Android/OEM battery management can still stop the service under memory pressure or force-stop. There is **no guaranteed 24/7 uptime**. If a client disconnects, open the app and check **MCP Connections**.

## 6. Scopes and security rules

- Locked memories are never returned to AI, regardless of scopes, and cannot be updated, deleted, merged or restored through MCP.
- Sensitive memories require `memory:read:sensitive` to read, update or delete; clients without it cannot downgrade them.
- Unknown or extra arguments are rejected by strict tool schemas.
- AI-created memories default to `needs_review`; AI cannot create locked memories.
- Audit entries record action/resource/actor but never memory content or query text.
- The legacy `sync` scope is rejected; cloud sync no longer exists.
- Rate limits: 60 failed auth attempts/minute per peer with `429` + `Retry-After`; 120 requests/minute per client token.

## 7. Troubleshooting

| Symptom | Check |
|---|---|
| Service says stopped right after start | Keystore-wrapped key unavailable (unlock app once), port already in use, or Android blocked the foreground service. Read the error/note on **MCP Connections**. |
| Client gets 401 | Token revoked/wrong, missing `Authorization: Bearer`, or server restarted on another port. |
| Client gets 403 | LAN mode peer not private, Host/Origin mismatch including port, or scope missing for the requested tool. |
| Client gets 411 / 415 | Client must send `Content-Length` and `Content-Type: application/json` on POST. |
| Client gets 429 | Rate limit; wait and retry, check for retry loops. |
| Client disconnects later | Android/OEM battery policy may have stopped the service. Disable battery optimization for SecretVault where you accept the tradeoff and check the notification. |
| ChatGPT / Claude web or mobile cannot connect | Expected: SecretVault has no public gateway and those clients connect from vendor cloud servers. Use a local client or private-LAN desktop/CLI client; never expose the port publicly. |
| `cargo`/CLI MCP | `secretvault mcp-stdio` and `secretvault mcp-http` use the same Rust handler for local testing. |

See [AI_AGENT_SETUP.md](AI_AGENT_SETUP.md) for full client compatibility, official references and step-by-step instructions.
