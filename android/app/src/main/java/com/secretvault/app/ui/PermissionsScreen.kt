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
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.secretvault.app.data.VaultRepository
import com.secretvault.app.data.objects
import com.secretvault.app.data.str
import org.json.JSONArray
import org.json.JSONObject

private val SCOPE_DOCS = listOf(
    Triple("memory:read", "Read unlocked memories and search results", Violet),
    Triple("memory:write", "Capture and update memories", Cyan),
    Triple("memory:delete", "Soft-delete unlocked memories with explicit confirm=true", Rose),
    Triple("memory:read:sensitive", "Include sensitive (not locked) memories", Amber),
)

/**
 * Screen 13 of 17: Permissions. Explains and edits the capability scopes granted
 * to each MCP client. Authorization is enforced in Rust, not in this screen.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun PermissionsScreen(
    repo: VaultRepository,
    onBack: () -> Unit,
    onOpenClients: () -> Unit,
) {
    val scope = rememberCoroutineScope()
    val runner = remember { ActionRunner(scope) }
    var loading by remember { mutableStateOf(true) }
    var error by remember { mutableStateOf<String?>(null) }
    var clients by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    var editing by remember { mutableStateOf<JSONObject?>(null) }
    var editScopes by remember { mutableStateOf<Set<String>>(emptySet()) }
    var busy by remember { mutableStateOf(false) }

    fun load() {
        runner.run({ loading = it }, { error = it }) {
            clients = repo.callArray("clients.list").objects()
        }
    }
    LaunchedEffect(Unit) { load() }

    SvScaffold(
        title = "Permissions",
        subtitle = "Least-privilege MCP scopes enforced in Rust",
        onBack = onBack,
        actions = { androidx.compose.material3.TextButton(onClick = onOpenClients) { Text("Clients") } },
    ) { padding ->
        Column(
            modifier = Modifier.fillMaxSize().padding(padding).verticalScroll(rememberScrollState()).padding(horizontal = 16.dp),
        ) {
            ErrorBanner(error) { error = null }
            GlassCard(accent = Violet) {
                Text("How permissions work", style = MaterialTheme.typography.titleMedium)
                Spacer(Modifier.height(4.dp))
                Text(
                    "Every MCP request is authenticated with a bearer token and authorized per tool in the Rust core. UI toggles below only change server-side policy; an AI client cannot grant itself more access.",
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            Spacer(Modifier.height(8.dp))
            SectionTitle("Available scopes")
            SCOPE_DOCS.forEach { (name, detail, color) ->
                GlassCard(accent = color) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(name, style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f))
                        Pill("Rust-enforced", color)
                    }
                    Spacer(Modifier.height(3.dp))
                    Text(detail, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                Spacer(Modifier.height(6.dp))
            }
            SectionTitle("Global guarantees")
            GlassCard(accent = Mint) {
                Text("• Locked memories are never returned to any AI client, regardless of scopes.\n" +
                    "• Query text, memory contents and content hashes are never written to the audit log.\n" +
                    "• Server binds to 127.0.0.1 by default; LAN mode rejects non-private peers and requires matching Host/Origin plus a bearer token.\n" +
                    "• Revoked tokens fail immediately and cannot be listed or reused.",
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            SectionTitle("Client permissions (${clients.count { it.optBoolean("active") }} active)")
            if (clients.isEmpty() && !loading) {
                EmptyState("No clients to configure", "Create a client token first, then return here to adjust its scopes.")
            }
            clients.forEach { c ->
                val active = c.optBoolean("active")
                GlassCard(accent = if (active) Violet else MaterialTheme.colorScheme.outline) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Column(Modifier.weight(1f)) {
                            Text(c.str("name"), style = MaterialTheme.typography.titleMedium)
                            Text(if (active) "Active client" else "Revoked", style = MaterialTheme.typography.labelMedium, color = if (active) Mint else Rose)
                        }
                        if (active) {
                            SecondaryButton("Edit scopes") {
                                val set = mutableSetOf<String>()
                                c.optJSONArray("scopes")?.let { a -> for (i in 0 until a.length()) set.add(a.optString(i)) }
                                editScopes = set
                                editing = c
                            }
                        }
                    }
                    Spacer(Modifier.height(6.dp))
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        c.optJSONArray("scopes")?.let { arr ->
                            if (arr.length() == 0) Pill("no scopes", Amber)
                            for (i in 0 until arr.length()) Pill(arr.optString(i), VioletBright)
                        }
                    }
                }
                Spacer(Modifier.height(8.dp))
            }
            Spacer(Modifier.height(20.dp))
        }
    }

    val target = editing
    if (target != null) {
        androidx.compose.material3.AlertDialog(
            onDismissRequest = { if (!busy) editing = null },
            title = { Text("Scopes for ${target.str("name")}", style = MaterialTheme.typography.titleLarge) },
            text = {
                Column {
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        SCOPE_DOCS.forEach { (name, _, color) ->
                            SvFilterChip(
                                text = name,
                                selected = name in editScopes,
                                color = color,
                                onClick = { editScopes = if (name in editScopes) editScopes - name else editScopes + name },
                            )
                        }
                    }
                    Spacer(Modifier.height(8.dp))
                    Text(
                        "Saving updates the token policy immediately. Changes are recorded in the local audit log.",
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            },
            confirmButton = {
                androidx.compose.material3.TextButton(
                    enabled = !busy && editScopes.isNotEmpty(),
                    onClick = {
                        val id = target.str("id")
                        runner.run({ busy = it }, { error = it }) {
                            repo.call("clients.update_scopes", JSONObject().put("id", id).put("scopes", JSONArray(editScopes.toList())))
                            editing = null
                            load()
                        }
                    },
                ) { Text(if (busy) "Saving…" else "Save scopes") }
            },
            dismissButton = { androidx.compose.material3.TextButton(enabled = !busy, onClick = { editing = null }) { Text("Cancel") } },
            containerColor = MaterialTheme.colorScheme.surface,
        )
    }
}
