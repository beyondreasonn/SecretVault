package com.secretvault.app.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.AlertDialog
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
import androidx.compose.ui.Alignment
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

private val ALL_SCOPES = listOf(
    "memory:read",
    "memory:write",
    "memory:delete",
    "memory:read:sensitive",
)

/** Screen 12 of 17: Connected clients. Creates, inspects and revokes scoped MCP tokens. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun ConnectedClientsScreen(
    repo: VaultRepository,
    onBack: () -> Unit,
    onOpenPermissions: () -> Unit,
) {
    val scope = rememberCoroutineScope()
    val runner = remember { ActionRunner(scope) }
    val clipboard = LocalClipboardManager.current
    var loading by remember { mutableStateOf(true) }
    var error by remember { mutableStateOf<String?>(null) }
    var status by remember { mutableStateOf<JSONObject?>(null) }
    var clients by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    var showCreate by remember { mutableStateOf(false) }
    var newName by remember { mutableStateOf("") }
    var selectedScopes by remember { mutableStateOf(setOf("memory:read")) }
    var createdToken by remember { mutableStateOf<String?>(null) }
    var createdName by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }

    fun load() {
        runner.run({ loading = it }, { error = it }) {
            status = repo.serviceStatus()
            clients = repo.callArray("clients.list").objects()
        }
    }
    LaunchedEffect(Unit) { load() }

    SvScaffold(
        title = "Connected clients",
        subtitle = "Scoped bearer tokens · hashed at rest",
        onBack = onBack,
        actions = {
            TextButton(onClick = onOpenPermissions) { Text("Permissions") }
        },
    ) { padding ->
        LazyColumn(
            modifier = Modifier.fillMaxSize().padding(padding).padding(horizontal = 16.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            item {
                ErrorBanner(error) { error = null }
                val s = status
                GlassCard(accent = if (s?.optBoolean("running") == true) Mint else Violet) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Column(Modifier.weight(1f)) {
                            Text("Local MCP service", style = MaterialTheme.typography.titleMedium)
                            Text(
                                if (s?.optBoolean("running") == true) "${s.optInt("active_clients")} active client(s) · ${s.str("endpoint")}"
                                else "Stopped — tokens are kept, but no AI client can connect until the service starts.",
                                style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        Pill(if (s?.optBoolean("running") == true) "LIVE" else "OFF", if (s?.optBoolean("running") == true) Mint else MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
                Spacer(Modifier.height(6.dp))
                PrimaryButton("New client token", Modifier.fillMaxWidth()) {
                    showCreate = true; createdToken = null; error = null
                }
                val token = createdToken
                if (token != null) {
                    GlassCard(accent = Amber) {
                        Text("Token for ${createdName.ifBlank { "client" }}", style = MaterialTheme.typography.titleMedium, color = Amber)
                        Spacer(Modifier.height(4.dp))
                        Text(
                            "Shown once. Only a SHA-256 hash is stored in the encrypted vault.",
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        Spacer(Modifier.height(6.dp))
                        Text(token, style = MaterialTheme.typography.bodyMedium)
                        Spacer(Modifier.height(6.dp))
                        SecondaryButton("Copy token", modifier = Modifier.fillMaxWidth()) {
                            clipboard.setText(AnnotatedString(token))
                        }
                        Spacer(Modifier.height(4.dp))
                        SecondaryButton("Dismiss token", modifier = Modifier.fillMaxWidth()) { createdToken = null }
                    }
                }
                SectionTitle("Clients (${clients.size})")
            }
            if (clients.isEmpty() && !loading) {
                item { EmptyState("No AI clients yet", "Create a scoped bearer token for an MCP-compatible AI on this phone.") }
            }
            items(clients, key = { it.str("id") }) { c ->
                val active = c.optBoolean("active")
                GlassCard(accent = if (active) Mint else MaterialTheme.colorScheme.outline) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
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
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        c.optJSONArray("scopes")?.let { arr ->
                            for (i in 0 until arr.length()) Pill(arr.optString(i), VioletBright)
                        }
                    }
                    if (active) {
                        Spacer(Modifier.height(4.dp))
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                            SecondaryButton("Revoke", Modifier.weight(1f)) {
                                runner.run({ }, { error = it }) {
                                    repo.call("clients.revoke", JSONObject().put("id", c.str("id")))
                                    load()
                                }
                            }
                            SecondaryButton("Edit scopes", Modifier.weight(1f)) {
                                onOpenPermissions()
                            }
                        }
                    }
                }
            }
            item { Spacer(Modifier.height(20.dp)) }
        }
    }

    if (showCreate) {
        AlertDialog(
            onDismissRequest = { showCreate = false },
            title = { Text("New MCP client", style = MaterialTheme.typography.titleLarge) },
            text = {
                Column {
                    SvTextField(newName, { newName = it }, "Client name (e.g. Claude Desktop)")
                    Spacer(Modifier.height(8.dp))
                    Text("Scopes", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.primary)
                    Spacer(Modifier.height(6.dp))
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        ALL_SCOPES.forEach { sc ->
                            val enabled = sc in selectedScopes
                            SvFilterChip(
                                text = sc,
                                selected = enabled,
                                color = Violet,
                                onClick = { selectedScopes = if (enabled) selectedScopes - sc else selectedScopes + sc },
                            )
                        }
                    }
                    Spacer(Modifier.height(6.dp))
                    Text(
                        "memory:read is usually required. memory:delete lets the AI soft-delete unlocked memories with explicit confirm=true. Locked memories are never visible.",
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            },
            confirmButton = {
                TextButton(
                    enabled = selectedScopes.isNotEmpty(),
                    onClick = {
                        val scopes = selectedScopes.toList()
                        runner.run({ busy = it }, { error = it }) {
                            val res = repo.call(
                                "clients.create",
                                JSONObject().put("name", newName.ifBlank { "MCP client" }).put("scopes", JSONArray(scopes)),
                            )
                            createdToken = res.str("token")
                            createdName = res.obj("client").str("name")
                            showCreate = false
                            newName = ""
                            selectedScopes = setOf("memory:read")
                            load()
                        }
                    },
                ) { Text(if (busy) "Creating…" else "Create token") }
            },
            dismissButton = { TextButton(onClick = { showCreate = false }) { Text("Cancel") } },
            containerColor = MaterialTheme.colorScheme.surface,
        )
    }
}
