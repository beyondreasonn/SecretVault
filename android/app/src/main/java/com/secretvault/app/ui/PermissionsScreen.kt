package com.secretvault.app.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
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
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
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
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.secretvault.app.data.VaultRepository
import com.secretvault.app.data.objects
import com.secretvault.app.data.str
import org.json.JSONArray
import org.json.JSONObject

private data class ScopeDoc(val name: String, val detail: String, val icon: Int, val color: androidx.compose.ui.graphics.Color)

private val SCOPE_DOCS = listOf(
    ScopeDoc("memory:read", "Read unlocked memories and search results", SvIcons.eye, Violet),
    ScopeDoc("memory:write", "Capture and update memories", SvIcons.edit, Cyan),
    ScopeDoc("memory:delete", "Soft-delete unlocked memories with explicit confirm=true", SvIcons.delete, Rose),
    ScopeDoc("memory:read:sensitive", "Include sensitive (not locked) memories", SvIcons.eye_off, Amber),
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
        subtitle = "Least-privilege MCP scopes",
        onBack = onBack,
        actions = {
            SvGlassIconButton(icon = SvIcons.devices, contentDescription = "Connected clients", onClick = onOpenClients)
        },
    ) { padding ->
        Column(
            modifier = Modifier.fillMaxSize().padding(padding).verticalScroll(rememberScrollState()).padding(horizontal = 16.dp),
        ) {
            ErrorBanner(error) { error = null }
            Box(modifier = Modifier.fillMaxWidth()) {
                HeroGlow(modifier = Modifier.size(160.dp).align(Alignment.TopEnd), color = Violet)
                GlassCard(accent = Violet, padding = 16.dp) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        ShieldIllustration(modifier = Modifier.size(72.dp))
                        Column(Modifier.weight(1f)) {
                            Text("How permissions work", style = MaterialTheme.typography.titleLarge)
                            Text(
                                "Every MCP request is authenticated with a bearer token and authorized per tool in Rust. This screen only changes server-side policy; an AI client cannot grant itself more access.",
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                }
            }

            SectionTitle("Available scopes")
            SCOPE_DOCS.forEach { doc ->
                GlassCard(accent = doc.color, padding = 12.dp) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        IconTile(icon = doc.icon, tint = doc.color, size = 40.dp, iconSize = 20.dp, corner = 13.dp)
                        Column(Modifier.weight(1f)) {
                            Text(doc.name, style = MaterialTheme.typography.titleMedium)
                            Text(
                                doc.detail,
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        Pill("Rust-enforced", doc.color)
                    }
                }
                Spacer(Modifier.height(8.dp))
            }

            CollapsibleCard(
                title = "Global guarantees",
                subtitle = "Always enforced, regardless of granted scopes",
                icon = SvIcons.gpp_good,
                iconTint = Mint,
                accent = Mint,
                initiallyExpanded = false,
            ) {
                GuaranteeRow("Locked memories stay invisible", "Never returned to any AI client, whatever scopes it has.")
                GuaranteeRow("Private audit log", "Query text, memory contents and content hashes are never written to the log.")
                GuaranteeRow("Loopback by default", "LAN mode rejects non-private peers and requires matching Host/Origin plus a bearer token.")
                GuaranteeRow("Instant revocation", "Revoked tokens fail immediately and cannot be listed or reused.")
            }

            SectionHeader(
                "Client permissions (${clients.count { it.optBoolean("active") }} active)",
                actionLabel = "Clients",
                onAction = onOpenClients,
            )
            if (loading && clients.isEmpty()) {
                SkeletonList(2)
                LoadingRow("Loading client policies…")
            } else if (clients.isEmpty()) {
                EmptyState(
                    "No clients to configure",
                    "Create a client token first, then return here to adjust its scopes.",
                    icon = SvIcons.key,
                )
            }
            clients.forEach { c ->
                val active = c.optBoolean("active")
                GlassCard(accent = if (active) Violet else MaterialTheme.colorScheme.outline, padding = 14.dp) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        IconTile(
                            icon = if (active) SvIcons.devices else SvIcons.lock,
                            tint = if (active) VioletBright else MaterialTheme.colorScheme.outline,
                            size = 42.dp,
                            iconSize = 21.dp,
                            corner = 13.dp,
                        )
                        Column(Modifier.weight(1f)) {
                            Text(c.str("name"), style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            Text(
                                if (active) "Active client · Rust-enforced" else "Revoked",
                                style = MaterialTheme.typography.labelMedium,
                                color = if (active) Mint else Rose,
                            )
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
                    Spacer(Modifier.height(8.dp))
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
        AlertDialog(
            onDismissRequest = { if (!busy) editing = null },
            shape = RoundedCornerShape(SvRadius.sheet),
            containerColor = MaterialTheme.colorScheme.surfaceVariant,
            titleContentColor = MaterialTheme.colorScheme.onSurface,
            textContentColor = MaterialTheme.colorScheme.onSurfaceVariant,
            title = { Text("Scopes for ${target.str("name")}", style = MaterialTheme.typography.titleLarge) },
            text = {
                Column {
                    ErrorBanner(error) { error = null }
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        SCOPE_DOCS.forEach { doc ->
                            SvFilterChip(
                                text = doc.name,
                                selected = doc.name in editScopes,
                                color = doc.color,
                                onClick = { editScopes = if (doc.name in editScopes) editScopes - doc.name else editScopes + doc.name },
                            )
                        }
                    }
                    Spacer(Modifier.height(8.dp))
                    Text(
                        "Saving updates the token policy immediately. Changes are recorded in the local audit log.",
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            },
            confirmButton = {
                TextButton(
                    enabled = !busy && editScopes.isNotEmpty(),
                    onClick = {
                        val id = target.str("id")
                        runner.run({ busy = it }, { error = it }) {
                            repo.call("clients.update_scopes", JSONObject().put("id", id).put("scopes", JSONArray(editScopes.toList())))
                            editing = null
                            load()
                        }
                    },
                ) { Text(if (busy) "Saving…" else "Save scopes", color = MaterialTheme.colorScheme.primary) }
            },
            dismissButton = {
                TextButton(enabled = !busy, onClick = { editing = null }) {
                    Text("Cancel", color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            },
        )
    }
}

@Composable
private fun GuaranteeRow(title: String, detail: String) {
    Row(
        modifier = Modifier.fillMaxWidth().padding(vertical = 5.dp),
        verticalAlignment = Alignment.Top,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        SvIcon(SvIcons.check_circle, null, Modifier.size(18.dp), tint = Mint)
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.titleSmall)
            Text(detail, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}
