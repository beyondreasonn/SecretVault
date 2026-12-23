package com.secretvault.app.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.unit.dp
import com.secretvault.app.data.VaultRepository
import com.secretvault.app.data.obj
import com.secretvault.app.data.objects
import com.secretvault.app.data.str
import org.json.JSONArray
import org.json.JSONObject

private val ALL_SCOPES = listOf("memory:read", "memory:write", "memory:delete", "memory:read:sensitive", "sync")

@Composable
fun McpScreen(repo: VaultRepository) {
    val scope = rememberCoroutineScope()
    val runner = remember { ActionRunner(scope) }
    val clipboard = LocalClipboardManager.current
    var loading by remember { mutableStateOf(true) }
    var error by remember { mutableStateOf<String?>(null) }
    var status by remember { mutableStateOf<JSONObject?>(null) }
    var clients by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    var port by remember { mutableStateOf("8765") }
    var showCreate by remember { mutableStateOf(false) }
    var newName by remember { mutableStateOf("") }
    var selectedScopes by remember { mutableStateOf(setOf("memory:read")) }
    var createdToken by remember { mutableStateOf<String?>(null) }
    var createdName by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }

    fun loadStatus() {
        runner.run({ loading = it }, { error = it }) {
            status = repo.call("mcp.status")
        }
    }
    fun loadClients() {
        runner.run({ }, { error = it }) {
            clients = repo.callArray("clients.list").objects()
        }
    }
    LaunchedEffect(Unit) { loadStatus(); loadClients() }

    SvScaffold(title = "MCP server", subtitle = "Exclusive AI integration · local + remote") { padding ->
        LazyColumn(modifier = Modifier.fillMaxSize().padding(padding).padding(horizontal = 16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            item {
                ErrorBanner(error) { error = null }
                val s = status
                GlassCard(accent = if (s?.optBoolean("running") == true) Mint else Violet) {
                    Row(verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
                        Column(Modifier.weight(1f)) {
                            Text(if (s?.optBoolean("running") == true) "Loopback server running" else "Local server stopped", style = MaterialTheme.typography.titleLarge)
                            Text(
                                s?.str("endpoint")?.ifBlank { "http://127.0.0.1:<port>/mcp" } ?: "http://127.0.0.1:<port>/mcp",
                                style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        Pill(if (s?.optBoolean("running") == true) "LIVE" else "OFF", if (s?.optBoolean("running") == true) Mint else MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    Spacer(Modifier.height(8.dp))
                    Text(s?.str("note") ?: "Starting…", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    Spacer(Modifier.height(10.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                        if (s?.optBoolean("running") == true) {
                            SecondaryButton("Stop server", Modifier.weight(1f)) {
                                runner.run({ busy = it }, { error = it }) {
                                    status = repo.call("mcp.stop")
                                    loadStatus()
                                }
                            }
                        } else {
                            PrimaryButton("Start on 127.0.0.1:${port.ifBlank { "8765" }}", Modifier.weight(1f), loading = busy) {
                                runner.run({ busy = it }, { error = it }) {
                                    status = repo.call("mcp.start", JSONObject().put("port", port.toIntOrNull() ?: 8765))
                                }
                            }
                        }
                        SecondaryButton("Refresh", Modifier.weight(1f)) { loadStatus(); loadClients() }
                    }
                }
                Spacer(Modifier.height(4.dp))
                SvTextField(port, { port = it.filter { ch -> ch.isDigit() } }, "Local loopback port")
                Spacer(Modifier.height(6.dp))
                GlassCard {
                    Text("How to connect an AI client", style = MaterialTheme.typography.titleMedium)
                    Spacer(Modifier.height(4.dp))
                    Text(
                        "1. Create a client token below (scopes limit what the AI can do).\n" +
                            "2. Local MCP clients use the loopback Streamable HTTP endpoint shown above with “Authorization: Bearer <token>”.\n" +
                            "3. Remote clients connect through the opt-in Cloudflare gateway (OAuth 2.1 + PKCE), never by exposing this local port.\n" +
                            "4. Locked memories are never sent to any AI client. Sensitive memories require the memory:read:sensitive scope.",
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                Spacer(Modifier.height(8.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                    PrimaryButton("New client token", Modifier.weight(1f)) { showCreate = true; createdToken = null }
                }
                if (createdToken != null) {
                    GlassCard(accent = Amber) {
                        Text("Token for ${createdName.ifBlank { "client" }}", style = MaterialTheme.typography.titleMedium, color = Amber)
                        Spacer(Modifier.height(4.dp))
                        Text("Shown once. Only a SHA-256 hash is stored in the vault.", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        Spacer(Modifier.height(6.dp))
                        Text(createdToken!!, style = MaterialTheme.typography.bodyMedium)
                        Spacer(Modifier.height(6.dp))
                        SecondaryButton("Copy token", modifier = Modifier.fillMaxWidth()) {
                            clipboard.setText(AnnotatedString(createdToken!!))
                        }
                        Spacer(Modifier.height(4.dp))
                        SecondaryButton("Dismiss token", modifier = Modifier.fillMaxWidth()) { createdToken = null }
                    }
                }
                SectionTitle("MCP clients (${clients.size})")
            }
            if (clients.isEmpty() && !loading) {
                item { EmptyState("No AI clients", "Create a scoped bearer token to let an MCP-compatible AI read or write memories.") }
            }
            items(clients, key = { it.str("id") }) { c ->
                val active = c.optBoolean("active")
                GlassCard(accent = if (active) Mint else MaterialTheme.colorScheme.outline) {
                    Row(verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
                        Column(Modifier.weight(1f)) {
                            Text(c.str("name"), style = MaterialTheme.typography.titleMedium)
                            Text(
                                "Prefix ${c.str("token_prefix")} · created ${relativeTime(c.optLong("created_at"))}" +
                                    (c.optLong("last_used_at").takeIf { it > 0 }?.let { " · used ${relativeTime(it)}" } ?: ""),
                                style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        Pill(if (active) "active" else "revoked", if (active) Mint else Rose)
                    }
                    Spacer(Modifier.height(6.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        c.optJSONArray("scopes")?.let { arr ->
                            for (i in 0 until arr.length()) Pill(arr.optString(i), VioletBright)
                        }
                    }
                    if (active) {
                        Spacer(Modifier.height(4.dp))
                        TextButton(onClick = {
                            runner.run({ }, { error = it }) {
                                repo.call("clients.revoke", JSONObject().put("id", c.str("id")))
                                loadClients()
                            }
                        }) { Text("Revoke token", color = Rose) }
                    }
                }
            }
            item { Spacer(Modifier.height(24.dp)) }
        }
    }

    if (showCreate) {
        androidx.compose.material3.AlertDialog(
            onDismissRequest = { showCreate = false },
            title = { Text("New MCP client", style = MaterialTheme.typography.titleLarge) },
            text = {
                Column {
                    SvTextField(newName, { newName = it }, "Client name (e.g. Claude Desktop)")
                    Spacer(Modifier.height(8.dp))
                    Text("Scopes", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.primary)
                    Spacer(Modifier.height(6.dp))
                    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        ALL_SCOPES.chunked(2).forEach { row ->
                            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                                row.forEach { sc ->
                                    val enabled = sc in selectedScopes
                                    Pill(
                                        sc.replace("memory:", ""),
                                        if (enabled) Violet else MaterialTheme.colorScheme.onSurfaceVariant,
                                        modifier = Modifier.clickable {
                                            selectedScopes = if (enabled) selectedScopes - sc else selectedScopes + sc
                                        },
                                    )
                                }
                            }
                        }
                    }
                    Spacer(Modifier.height(6.dp))
                    Text("memory:read is usually required. memory:delete lets the AI soft-delete unlocked memories with explicit confirm=true.", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            },
            confirmButton = {
                TextButton(
                    enabled = selectedScopes.isNotEmpty(),
                    onClick = {
                        val scopes = selectedScopes.toList()
                        runner.run({ busy = it }, { error = it }) {
                            val res = repo.call("clients.create", JSONObject().put("name", newName.ifBlank { "MCP client" }).put("scopes", JSONArray(scopes)))
                            createdToken = res.str("token")
                            createdName = res.obj("client").str("name")
                            showCreate = false
                            newName = ""
                            selectedScopes = setOf("memory:read")
                            loadClients()
                            loadStatus()
                        }
                    },
                ) { Text(if (busy) "Creating…" else "Create token") }
            },
            dismissButton = { TextButton(onClick = { showCreate = false }) { Text("Cancel") } },
            containerColor = MaterialTheme.colorScheme.surface,
        )
    }
}
