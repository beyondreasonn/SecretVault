# MCP Integration

SecretVault speaks the Model Context Protocol (MCP) over Streamable HTTP and stdio, and is the **only** external AI integration. The same 11 tools, resources and prompts are available from the local Rust server and the Cloudflare remote gateway.

## Local MCP

### stdio

```bash
cd rust
export PATH="$HOME/.cargo/bin:$PATH"
cargo run -p secretvault-cli -- mcp-stdio
```

Newline-delimited JSON-RPC 2.0 on stdin/stdout. Set `SECRETVAULT_KEY` (or `--key-file`) and optionally `SECRETVAULT_DB` / `--db`.

### Loopback Streamable HTTP

```bash
cargo run -p secretvault-cli -- mcp-http --port 8765
# endpoint: http://127.0.0.1:8765/mcp
```

Binds `127.0.0.1` only. Requires a local client bearer token created with:

```bash
cargo run -p secretvault-cli -- token create --name "My MCP client" --scopes memory:read,memory:write
```

The token is shown once; only its hash is stored. Local server enforces Host/Origin checks, body limits, auth, scopes, locked/sensitive rules and audit logging. `GET`/`DELETE` on `/mcp` return `405` (no standalone SSE stream/session management in v0.1.0).

## Remote MCP gateway (Cloudflare)

`POST https://<worker-host>/mcp` with `Authorization: Bearer sv_at_...`. Unauthenticated calls return `401` with:

```http
WWW-Authenticate: Bearer realm="secretvault", resource_metadata="https://<worker-host>/.well-known/oauth-protected-resource"
```

OAuth 2.1 flow:

1. Client discovers `/.well-known/oauth-protected-resource` and `/.well-known/oauth-authorization-server`.
2. Client registers via `POST /oauth/register` (public clients, `token_endpoint_auth_method: none`, redirect URIs must be https or loopback http without fragments).
3. `GET /oauth/authorize?...&code_challenge=...&code_challenge_method=S256&scope=...` shows a consent page. User pastes their `sv_sync_...` account token (created via `POST /v1/account/register`).
4. `POST /oauth/authorize` verifies the account token, creates a 10-minute single-use auth code, redirects to the exact registered redirect URI with `code` and `state`.
5. `POST /oauth/token` exchanges `authorization_code` + `code_verifier` (PKCE S256) for a short-lived access token (default 15 min) and rotating refresh token (default 30 days).
6. Refresh with `grant_type=refresh_token`. Reuse of an already-rotated refresh token revokes the whole token family.
7. `POST /oauth/revoke` revokes a token.

Scopes: `memory:read`, `memory:write`, `memory:delete`, `memory:read:sensitive`. `sync` is not available via OAuth.

Before using remote MCP, the account must sync at least some memories. Sync is opt-in; clients should exclude locked memories, and the gateway drops any record with `locked=true`.

## Tools (11)

| Tool | Required scope | Summary |
|---|---|---|
| `search_memory` | `memory:read` | Search with `mode` = `keyword` \| `semantic` \| `hybrid`, optional `project`, `tag`, `kind`, `layer`, `limit` (1–50). Returns hits with `memory` summary, `snippet`, `score`, `lexical_score`, `vector_score`, `source` (`memory_id`, `source_type`, `source_ref`, project). |
| `save_memory` | `memory:write` | Create memory (`content` required; optional `title`, `kind`, `layer`, `project`, `tags`, `sensitivity`). Defaults: `status: needs_review`, `source_type: mcp`, `source_ref: mcp:<client_id>`. Cannot create locked memories. Sensitive/restricted creation requires `memory:read:sensitive`. |
| `update_memory` | `memory:write` | Update unlocked memory fields (`id` required; `title`, `content`, `summary`, `status`, `tags`, `project`, `sensitivity`, `change_reason`). Increments `revision`; preserves previous revision metadata; cannot change `locked`. |
| `delete_memory` | `memory:delete` | Soft-delete unlocked memory; `confirm: true` required. Locked memories cannot be deleted by AI. |
| `get_memory` | `memory:read` | Full memory detail (content, entities, attachments metadata, relationships). Locked denied; sensitive needs scope. |
| `get_project_context` | `memory:read` | Assemble project context: decisions, long-term/project-context layer memories, recent material, plus `context_text` markdown with source ids. Accepts `project` name or `project_id`, `limit`. |
| `list_projects` | `memory:read` | Projects with description, color, archived flag, `memory_count`, `decision_count` (counts only visible memories). |
| `find_relationships` | `memory:read` | By `memory_id` or `entity`: memories and confirmed/inferred relationships; hides endpoints that are locked/sensitive-to-scope. |
| `search_documents` | `memory:read` | Search document-like memories (attachments or document/pdf/image/screenshot/audio/voice/url kinds, or import source). Optional `project`, `limit`. |
| `get_knowledge_graph` | `memory:read` | Nodes/edges for visible memories, projects, decisions, entities and relationships; optional `project`/`project_id`, `max_nodes` (10–300). Inferred edges flagged; truncated flag. |
| `get_memory_sources` | `memory:read` | Source attribution (`source_type`, `source_ref`, project, attachments metadata, relationships, entities, `source_memory` when `source_ref` is `secretvault://memories/<id>`). |

Locked memories are never exposed to AI. In the remote gateway they are dropped during sync ingress, so tools see them as not found; locally they return explicit `locked` errors where applicable. Sensitive (`sensitive` / `restricted`) memories are invisible without `memory:read:sensitive`.

## Resources

- `secretvault://projects` — project list with visible memory counts.
- `secretvault://projects/{id}` — project context JSON.
- `secretvault://memories/{id}` — memory detail JSON (locked/sensitive rules apply).
- `secretvault://collections/{layer}` — visible memories in a layer (max 100).

`resources/templates/list` advertises the three templates. Unknown/inaccessible resources return JSON-RPC `-32002`.

## Prompts

- `retrieve_project_context` (`project`) — load source-attributed project context before answering/editing; instructs citation and needs_review flagging.
- `understand_existing_decisions` (optional `project`) — review decisions, status, trade-offs, possible conflicts.
- `research_stored_knowledge` (`topic`) — search stored memories/documents first, cite memory ids/sources, separate confirmed vs needs_review/inferred.
- `update_project_documentation` (`project`, optional `goal`) — draft/update docs from stored context; propose changes via tools.
- `summarize_related_memories` (`memory_id`) — summarize a memory and its relationships, distinguishing confirmed from inferred.

## Protocol details

- Transport: Streamable HTTP, `POST` with `Content-Type: application/json`, single or batch JSON-RPC 2.0 messages. Notifications (no `id`, e.g. `notifications/initialized`) return `202` with empty body.
- Protocol versions negotiated: `2025-06-18` (default), `2025-03-26`, `2024-11-05`.
- Capabilities: tools, resources, prompts; no list-change subscriptions.
- `tools/call` returns `content: [{type:"text", text: JSON}]`, `structuredContent`, `isError`. Tool errors are returned as `isError: true` with code/message and audited.
- Request body limit remote: 256 KiB. Unknown tool arguments are rejected (`additionalProperties: false`).
- Audit logs record `mcp.tool.<name>` with status and resource id, never memory content.

## Client configuration examples

Most MCP clients supporting remote HTTP servers accept a URL plus OAuth discovery. For local stdio:

```json
{
  "mcpServers": {
    "secretvault": {
      "command": "secretvault",
      "args": ["mcp-stdio"],
      "env": { "SECRETVAULT_DB": "/path/to/vault.db", "SECRETVAULT_KEY": "<64 hex chars>" }
    }
  }
}
```

For a local HTTP MCP client:

```json
{
  "mcpServers": {
    "secretvault": {
      "url": "http://127.0.0.1:8765/mcp",
      "headers": { "Authorization": "Bearer sv_local_..." }
    }
  }
}
```

For the remote gateway, point the client at `https://<worker-host>/mcp` and let it use OAuth discovery + dynamic client registration; a human completes consent by pasting the account sync token.
