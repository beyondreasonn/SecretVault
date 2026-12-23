package com.secretvault.app.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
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
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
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
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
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
    var copied by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }

    fun load() {
        runner.run({ loading = it }, { error = it }) {
            status = repo.serviceStatus()
            clients = repo.callArray("clients.list").objects()
        }
    }
    LaunchedEffect(Unit) { load() }

    val running = status?.optBoolean("running") == true

    SvScaffold(
        title = "Connected clients",
        subtitle = "Scoped bearer tokens · hashed at rest",
        onBack = onBack,
        actions = {
            SvGlassIconButton(icon = SvIcons.shield, contentDescription = "Permissions", onClick = onOpenPermissions)
        },
    ) { padding ->
        LazyColumn(
            modifier = Modifier.fillMaxSize().padding(padding).padding(horizontal = 16.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            item {
                ErrorBanner(error) { error = null }
                GlassCard(accent = if (running) Mint else Violet, padding = 16.dp) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        IconTile(
                            icon = SvIcons.terminal,
                            tint = if (running) Mint else TilePurple,
                            size = 44.dp,
                            iconSize = 22.dp,
                            corner = 14.dp,
                        )
                        Column(Modifier.weight(1f)) {
                            Text("Local MCP service", style = MaterialTheme.typography.titleLarge)
                            Text(
                                if (running) "${status?.optInt("active_clients") ?: 0} active client(s) · ${status?.str("endpoint").orEmpty()}"
                                else "Stopped — tokens are kept, but no AI client can connect until the service starts.",
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                maxLines = 2,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                        Pill(if (running) "LIVE" else "OFF", if (running) Mint else MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    Spacer(Modifier.height(12.dp))
                    PrimaryButton("New client token", modifier = Modifier.fillMaxWidth()) {
                        showCreate = true; createdToken = null; copied = false; error = null
                    }
                    Spacer(Modifier.height(8.dp))
                    SecondaryButton("Review permissions", modifier = Modifier.fillMaxWidth(), onClick = onOpenPermissions)
                }

                val token = createdToken
                if (token != null) {
                    Spacer(Modifier.height(10.dp))
                    GlassCard(accent = Amber, padding = 16.dp) {
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                            IconTile(icon = SvIcons.key, tint = Amber, size = 40.dp, iconSize = 20.dp, corner = 13.dp)
                            Column(Modifier.weight(1f)) {
                                Text(
                                    "Token for ${createdName.ifBlank { "client" }}",
                                    style = MaterialTheme.typography.titleMedium,
                                    color = Amber,
                                )
                                Text(
                                    "Shown once. Only a SHA-256 hash is stored in the encrypted vault.",
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                        }
                        Spacer(Modifier.height(10.dp))
                        SelectionContainer {
                            Text(
                                token,
                                style = MaterialTheme.typography.bodySmall.copy(fontFamily = FontFamily.Monospace),
                                fontWeight = FontWeight.Medium,
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .clip(RoundedCornerShape(14.dp))
                                    .background(MaterialTheme.colorScheme.background)
                                    .border(1.dp, Amber.copy(alpha = 0.35f), RoundedCornerShape(14.dp))
                                    .padding(12.dp),
                            )
                        }
                        Spacer(Modifier.height(10.dp))
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                            PrimaryButton(if (copied) "Copied" else "Copy token", Modifier.weight(1f)) {
                                clipboard.setText(AnnotatedString(token))
                                copied = true
                            }
                            SecondaryButton("Dismiss", Modifier.weight(1f)) { createdToken = null }
                        }
                    }
                }
                SectionHeader("Clients", actionLabel = "Refresh", onAction = { load() })
            }

            if (loading && clients.isEmpty()) {
                item {
                    SkeletonList(3)
                    LoadingRow("Opening client registry…")
                }
            } else if (clients.isEmpty()) {
                item {
                    EmptyState(
                        title = "No AI clients yet",
                        detail = "Create a scoped bearer token for an MCP-compatible AI running locally or on your private Wi-Fi.",
                        icon = SvIcons.devices,
                    )
                }
            }

            items(clients, key = { it.str("id") }) { c ->
                val active = c.optBoolean("active")
                GlassCard(accent = if (active) Mint else MaterialTheme.colorScheme.outline, padding = 14.dp) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        IconTile(
                            icon = if (active) SvIcons.devices else SvIcons.lock,
                            tint = if (active) Mint else MaterialTheme.colorScheme.outline,
                            size = 42.dp,
                            iconSize = 21.dp,
                            corner = 13.dp,
                        )
                        Column(Modifier.weight(1f)) {
                            Text(
                                c.str("name"),
                                style = MaterialTheme.typography.titleMedium,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Text(
                                "Prefix ${c.str("token_prefix")} · created ${relativeTime(c.optLong("created_at"))}" +
                                    (c.optLong("last_used_at").takeIf { it > 0 }?.let { " · used ${relativeTime(it)}" } ?: ""),
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                maxLines = 2,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                        Pill(if (active) "active" else "revoked", if (active) Mint else Rose)
                    }
                    Spacer(Modifier.height(8.dp))
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        val scopes = c.optJSONArray("scopes")
                        if (scopes == null || scopes.length() == 0) {
                            Pill("no scopes", Amber)
                        } else {
                            for (i in 0 until scopes.length()) Pill(scopes.optString(i), VioletBright)
                        }
                    }
                    if (active) {
                        Spacer(Modifier.height(10.dp))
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
            onDismissRequest = { if (!busy) showCreate = false },
            shape = RoundedCornerShape(SvRadius.sheet),
            containerColor = MaterialTheme.colorScheme.surfaceVariant,
            titleContentColor = MaterialTheme.colorScheme.onSurface,
            textContentColor = MaterialTheme.colorScheme.onSurfaceVariant,
            title = { Text("New MCP client", style = MaterialTheme.typography.titleLarge) },
            text = {
                Column {
                    ErrorBanner(error) { error = null }
                    SvTextField(newName, { newName = it }, "Client name (e.g. Claude Code)", leadingIcon = SvIcons.devices)
                    Spacer(Modifier.height(10.dp))
                    Text("Scopes", style = MaterialTheme.typography.labelLarge, color = VioletBright)
                    Spacer(Modifier.height(4.dp))
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        ALL_SCOPES.forEach { sc ->
                            val enabled = sc in selectedScopes
                            SvFilterChip(
                                text = sc,
                                selected = enabled,
                                color = if (sc == "memory:read:sensitive") Amber else if (sc == "memory:delete") Rose else Violet,
                                onClick = { selectedScopes = if (enabled) selectedScopes - sc else selectedScopes + sc },
                            )
                        }
                    }
                    Spacer(Modifier.height(8.dp))
                    Text(
                        "memory:read is usually required. memory:delete lets the AI soft-delete unlocked memories with explicit confirm=true. Locked memories are never visible.",
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            },
            confirmButton = {
                TextButton(
                    enabled = selectedScopes.isNotEmpty() && !busy,
                    onClick = {
                        val scopes = selectedScopes.toList()
                        runner.run({ busy = it }, { error = it }) {
                            val res = repo.call(
                                "clients.create",
                                JSONObject().put("name", newName.ifBlank { "MCP client" }).put("scopes", JSONArray(scopes)),
                            )
                            createdToken = res.str("token")
                            createdName = res.obj("client").str("name")
                            copied = false
                            showCreate = false
                            newName = ""
                            selectedScopes = setOf("memory:read")
                            load()
                        }
                    },
                ) { Text(if (busy) "Creating…" else "Create token", color = MaterialTheme.colorScheme.primary) }
            },
            dismissButton = {
                TextButton(enabled = !busy, onClick = { showCreate = false }) {
                    Text("Cancel", color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            },
        )
    }
}
