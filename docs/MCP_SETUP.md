# MCP Setup

SecretVault hosts an MCP server **on the phone itself**. No cloud gateway, remote hosting or public internet listener is part of this build.

## 1. Start the local server

1. Unlock SecretVault.
2. Open **Home → MCP connections** (or **MCP connections** from navigation).
3. Choose a port (default `8765`) and keep **Allow same-Wi-Fi LAN access** off unless you specifically need another device on your private Wi-Fi to connect.
4. Tap **Start service**. On Android 13+ grant notification permission when prompted; the foreground notification is required for reliable background operation and includes **Stop service** and **Open SecretVault** actions.
5. Verify the screen shows `Background MCP service running` with `http://127.0.0.1:8765/mcp` (or your chosen port).

The server runs in an Android foreground service with its own Rust handle. Locking or closing the UI does not stop it; stopping the service or force-stopping the app does.

## 2. Create a client token

1. Open **Connected clients**.
2. Tap **New client token**, name the client and choose only the scopes it needs:
   - `memory:read` — search/read unlocked memories and project context.
   - `memory:write` — capture/update memories.
   - `memory:delete` — soft-delete unlocked memories with explicit `confirm=true`.
   - `memory:read:sensitive` — include sensitive (not locked) memories.
3. Copy the token immediately; it is shown once. Only a SHA-256 hash is stored in the encrypted vault.
4. Manage capabilities later on **Permissions**. Revoking a token invalidates it immediately.

## 3. Configure a local MCP client

Use the Streamable HTTP MCP endpoint shown on the MCP connections screen:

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

Field names vary by client; the required pieces are the URL and `Authorization: Bearer <token>`. A client running in another Android app must be able to reach loopback on the same device; a client on a laptop uses **LAN mode** below.

The endpoint is JSON-RPC 2.0 MCP over HTTP and supports:
- `initialize`, `ping`, `notifications/initialized`
- `tools/list`, `tools/call`
- `resources/list`, `resources/templates/list`, `resources/read`
- `prompts/list`, `prompts/get`

## 4. Optional: private same-Wi-Fi LAN mode

Enable **Allow same-Wi-Fi LAN access**, restart the service and use `http://<phone-lan-ip>:<port>/mcp`. Safeguards:

- Binds `0.0.0.0` only after explicit opt-in.
- Rejects non-private/non-loopback peer addresses.
- Requires the `Host` header to match the phone's local address reached by the socket.
- Rejects mismatched browser `Origin` headers.
- Still requires a bearer token with the same scopes and rate limits.
- Never port-forward or expose this port to the public internet.

Prefer loopback mode when the MCP client runs on the same phone. Use HTTPS/VPN tunnels only if you understand the risk; SecretVault does not provide or recommend a public gateway.

## 5. Background behavior and recovery

- Notification actions: **Open SecretVault** opens MCP connections; **Stop service** stops the Rust server and foreground service.
- Optional **Resume after restart** enables `BOOT_COMPLETED` recovery only when the service was enabled and the AndroidKeystore-wrapped key is available.
- Android/OEM battery management can still stop the service under memory pressure or force-stop. There is **no guaranteed 24/7 uptime**. If a client disconnects, open the app and check MCP connections.

## 6. Scopes and security rules

- Locked memories are never returned to AI, regardless of scopes.
- Sensitive memories require `memory:read:sensitive`.
- Unknown or extra arguments are rejected by strict tool schemas.
- AI-created memories default to `needs_review`; AI cannot create locked memories.
- Audit entries record action/resource/actor but never memory content or query text.
- The legacy `sync` scope is rejected; cloud sync no longer exists.

## 7. Troubleshooting

| Symptom | Check |
|---|---|
| Service says stopped right after start | Keystore-wrapped key unavailable (unlock app once), port already in use, or Android blocked the foreground service. Read the error/note on MCP connections. |
| Client gets 401 | Token revoked/wrong, missing `Authorization: Bearer`, or server restarted on another port. |
| Client gets 403 | LAN mode peer not private, Host/Origin mismatch, or scope missing for the requested tool. |
| Client disconnects later | Android/OEM battery policy may have stopped the service. Disable battery optimization for SecretVault where you accept the tradeoff and check the notification. |
| `cargo`/CLI MCP | `secretvault mcp-stdio` and `secretvault mcp-http` use the same Rust handler for local testing. |
