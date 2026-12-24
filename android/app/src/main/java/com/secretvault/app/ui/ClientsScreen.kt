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
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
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

private fun scopePurpose(scope: String): String = when (scope) {
    "memory:read" -> "Search and read normal memories"
    "memory:write" -> "Create and update memories and links"
    "memory:delete" -> "Soft-delete unlocked memories with confirmation"
    "memory:read:sensitive" -> "Read memories marked sensitive"
    else -> "Scoped operation"
}

private fun clientStatus(client: JSONObject): Pair<String, Color> {
    val revokedAt = if (client.isNull("revoked_at")) 0L else client.optLong("revoked_at")
    val expiresAt = if (client.isNull("expires_at")) 0L else client.optLong("expires_at")
    val expired = expiresAt > 0 && expiresAt <= System.currentTimeMillis()
    return when {
        revokedAt > 0 -> "revoked" to Rose
        expired -> "expired" to Amber
        client.optBoolean("active") -> "active" to Mint
        else -> "inactive" to InkMuted
    }
}

private fun expiryLabel(ms: Long): String {
    val diff = ms - System.currentTimeMillis()
    if (diff <= 0) return "expired ${relativeTime(ms)}"
    val mins = diff / 60000
    val hours = diff / 3600000
    val days = diff / 86400000
    return when {
        mins < 1 -> "in under a minute"
        mins < 60 -> "in $mins min"
        hours < 48 -> "in $hours h"
        else -> "in $days d"
    }
}

private data class TokenDialog(val kind: String, val client: JSONObject? = null)

/** Screen 12 of 17: Connected clients. Manages scoped MCP bearer tokens. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun ConnectedClientsScreen(
    repo: VaultRepository,
    onBack: () -> Unit,
    onOpenPermissions: () -> Unit,
) {
    val scope = rememberCoroutineScope()
    val runner = remember { ActionRunner(scope) }
    val context = androidx.compose.ui.platform.LocalContext.current
    var loading by remember { mutableStateOf(true) }
    var error by remember { mutableStateOf<String?>(null) }
    var status by remember { mutableStateOf<JSONObject?>(null) }
    var clients by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    var showCreate by remember { mutableStateOf(false) }
    var newName by remember { mutableStateOf("") }
    var selectedScopes by remember { mutableStateOf(setOf("memory:read")) }
    var expiryDays by remember { mutableStateOf(0) }
    var issuedToken by remember { mutableStateOf<String?>(null) }
    var issuedName by remember { mutableStateOf("") }
    var issuedReason by remember { mutableStateOf("New token") }
    var copied by remember { mutableStateOf(false) }
    var tokenRevealed by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    var dialog by remember { mutableStateOf<TokenDialog?>(null) }

    fun clearIssuedSecret(clearClipboard: Boolean = false) {
        issuedToken = null
        issuedName = ""
        issuedReason = "New token"
        copied = false
        tokenRevealed = false
        if (clearClipboard) {
            clearSensitiveClipboard(context)
        }
    }

    val lifecycleOwner = LocalLifecycleOwner.current
    DisposableEffect(lifecycleOwner) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_STOP) {
                tokenRevealed = false
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose {
            lifecycleOwner.lifecycle.removeObserver(observer)
            clearIssuedSecret(clearClipboard = false)
        }
    }

    fun load() {
        runner.run({ loading = it }, { error = it }) {
            status = repo.serviceStatus()
            clients = repo.callArray("clients.list").objects()
        }
    }
    LaunchedEffect(Unit) { load() }

    val running = status?.optBoolean("running") == true
    val activeCount = clients.count { it.optBoolean("active") }

    SvScaffold(
        title = "Connected clients",
        subtitle = "MCP bearer tokens",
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
                                if (running) "${status?.optInt("active_clients") ?: 0} active · endpoint ${maskedConnection(status?.str("endpoint").orEmpty(), false)}"
                                else "Stopped — tokens stay stored, but clients cannot connect.",
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                maxLines = 2,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                        Pill(if (running) "LIVE" else "OFF", if (running) Mint else MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    Spacer(Modifier.height(10.dp))
                    Text(
                        "MCP bearer tokens only. They never unlock the vault.",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    Spacer(Modifier.height(12.dp))
                    PrimaryButton("Generate new token", modifier = Modifier.fillMaxWidth()) {
                        showCreate = true
                        clearIssuedSecret(clearClipboard = copied)
                        error = null
                        newName = ""
                        selectedScopes = setOf("memory:read")
                        expiryDays = 0
                    }
                    Spacer(Modifier.height(8.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                        SecondaryButton("Permissions", Modifier.weight(1f), onClick = onOpenPermissions)
                        SecondaryButton("Revoke all", Modifier.weight(1f), enabled = activeCount > 0) {
                            dialog = TokenDialog("revoke_all")
                        }
                    }
                }

                val token = issuedToken
                if (token != null) {
                    Spacer(Modifier.height(10.dp))
                    GlassCard(accent = Amber, padding = 16.dp) {
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                            IconTile(icon = SvIcons.key, tint = Amber, size = 40.dp, iconSize = 20.dp, corner = 13.dp)
                            Column(Modifier.weight(1f)) {
                                Text(
                                    "$issuedReason for ${privateTextOr(issuedName, "client")}",
                                    style = MaterialTheme.typography.titleMedium,
                                    color = Amber,
                                )
                                Text(
                                    "Copy now. Shown once; only a hash is stored.",
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                        }
                        Spacer(Modifier.height(10.dp))
                        SelectionContainer {
                            Text(
                                if (tokenRevealed) token else "••••••••••••••••••••••••••••••••",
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
                            SecondaryButton(
                                text = if (tokenRevealed) "Hide token" else "Reveal token",
                                modifier = Modifier.weight(1f),
                            ) { tokenRevealed = !tokenRevealed }
                            PrimaryButton(if (copied) "Copied" else "Copy token", Modifier.weight(1f)) {
                                copySensitiveClipboard(context, "SecretVault MCP token", token)
                                copied = true
                            }
                        }
                        Spacer(Modifier.height(8.dp))
                        SecondaryButton("Dismiss & clear", Modifier.fillMaxWidth()) {
                            clearIssuedSecret(clearClipboard = copied)
                        }
                    }
                }
                SectionHeader("Tokens (${clients.size})", actionLabel = "Refresh", onAction = { load() })
            }

            if (loading && clients.isEmpty()) {
                item {
                    SkeletonList(3)
                    LoadingRow("Opening token registry…")
                }
            } else if (clients.isEmpty()) {
                item {
                    EmptyState(
                        title = "No MCP tokens yet",
                        detail = "Create a scoped token for a local AI client.",
                        icon = SvIcons.key,
                    )
                }
            }

            items(clients, key = { it.str("id") }) { c ->
                val (statusLabel, statusColor) = clientStatus(c)
                val active = c.optBoolean("active")
                val scopes = c.optJSONArray("scopes")
                val created = c.optLong("created_at")
                val lastUsed = c.optLong("last_used_at")
                val expires = c.optLong("expires_at")
                GlassCard(accent = statusColor, padding = 14.dp) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        IconTile(
                            icon = when (statusLabel) {
                                "active" -> SvIcons.devices
                                "expired" -> SvIcons.history
                                "revoked" -> SvIcons.lock
                                else -> SvIcons.key
                            },
                            tint = statusColor,
                            size = 42.dp,
                            iconSize = 21.dp,
                            corner = 13.dp,
                        )
                        Column(Modifier.weight(1f)) {
                            Text(
                                privateTextOr(c.str("name"), "MCP client"),
                                style = MaterialTheme.typography.titleMedium,
                                maxLines = 2,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Text(
                                buildString {
                                    append("Prefix ${privateText(c.str("token_prefix"))}")
                                    append(" · created ${if (created > 0) relativeTime(created) else "unknown"}")
                                },
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                maxLines = 2,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Text(
                                buildString {
                                    append("Last used: ${if (lastUsed > 0) relativeTime(lastUsed) else "never"}")
                                    append(if (expires > 0) " · ${expiryLabel(expires)}" else " · no expiry")
                                },
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                maxLines = 2,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                        Pill(statusLabel, statusColor)
                    }
                    Spacer(Modifier.height(8.dp))
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        if (scopes == null || scopes.length() == 0) {
                            Pill("no scopes", Amber)
                        } else {
                            for (i in 0 until scopes.length()) {
                                val sc = scopes.optString(i)
                                Pill(sc, if (sc == "memory:read:sensitive") Amber else if (sc == "memory:delete") Rose else VioletBright)
                            }
                        }
                    }
                    if (scopes != null && scopes.length() > 0) {
                        Spacer(Modifier.height(6.dp))
                        val summary = (0 until scopes.length())
                            .map { scopePurpose(scopes.optString(it)) }
                            .joinToString(" · ")
                        Text(
                            summary,
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    Spacer(Modifier.height(10.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                        SecondaryButton(
                            if (statusLabel == "revoked" || statusLabel == "expired") "Rotate & reactivate" else "Rotate token",
                            Modifier.weight(1f),
                        ) { dialog = TokenDialog("rotate", c) }
                        if (active) {
                            SecondaryButton("Revoke", Modifier.weight(1f)) { dialog = TokenDialog("revoke", c) }
                        } else {
                            SecondaryButton("Delete permanently", Modifier.weight(1f)) { dialog = TokenDialog("delete", c) }
                        }
                    }
                    if (active) {
                        Spacer(Modifier.height(6.dp))
                        SmallActionLabel("Delete permanently", color = Rose) { dialog = TokenDialog("delete", c) }
                    }
                }
            }
            item {
                Spacer(Modifier.height(8.dp))
                Text(
                    "Revoke blocks now · Rotate issues a new secret · Delete removes the record permanently.",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Spacer(Modifier.height(20.dp))
            }
        }
    }

    if (showCreate) {
        AlertDialog(
            onDismissRequest = { if (!busy) showCreate = false },
            shape = RoundedCornerShape(SvRadius.sheet),
            containerColor = MaterialTheme.colorScheme.surfaceVariant,
            titleContentColor = MaterialTheme.colorScheme.onSurface,
            textContentColor = MaterialTheme.colorScheme.onSurfaceVariant,
            title = { Text("New MCP token", style = MaterialTheme.typography.titleLarge) },
            text = {
                Column {
                    ErrorBanner(error) { error = null }
                    val mask = if (privacyHidden()) PasswordVisualTransformation() else VisualTransformation.None
                    SvTextField(newName, { newName = it }, "Client name (e.g. Claude Code)", leadingIcon = SvIcons.devices, visualTransformation = mask)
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
                    ALL_SCOPES.forEach { sc ->
                        Text(
                            "$sc — ${scopePurpose(sc)}",
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    Spacer(Modifier.height(8.dp))
                    Text("Expiry", style = MaterialTheme.typography.labelLarge, color = VioletBright)
                    Spacer(Modifier.height(4.dp))
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        listOf(0 to "No expiry", 7 to "7 days", 30 to "30 days").forEach { (days, label) ->
                            SvFilterChip(label, expiryDays == days, Cyan) { expiryDays = days }
                        }
                    }
                    Spacer(Modifier.height(6.dp))
                    Text(
                        "Locked memories are never exposed. Deletion requires explicit confirmation.",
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
                            val args = JSONObject().put("name", newName.ifBlank { "MCP client" }).put("scopes", JSONArray(scopes))
                            if (expiryDays > 0) {
                                args.put("expires_at", System.currentTimeMillis() + expiryDays * 86_400_000L)
                            }
                            val res = repo.call("clients.create", args)
                            clearIssuedSecret(clearClipboard = copied)
                            issuedToken = res.str("token")
                            issuedName = res.obj("client").str("name")
                            issuedReason = "New token"
                            copied = false
                            showCreate = false
                            newName = ""
                            selectedScopes = setOf("memory:read")
                            expiryDays = 0
                            load()
                        }
                    },
                ) { Text(if (busy) "Generating…" else "Generate token", color = MaterialTheme.colorScheme.primary, fontWeight = FontWeight.SemiBold) }
            },
            dismissButton = {
                TextButton(enabled = !busy, onClick = { showCreate = false }) {
                    Text("Cancel", color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            },
        )
    }

    val pending = dialog
    if (pending != null) {
        val c = pending.client
        val title: String
        val message: String
        val confirmLabel: String
        when (pending.kind) {
            "revoke" -> {
                title = "Revoke token?"
                message = "The token for ${privateTextOr(c?.str("name").orEmpty(), "this client")} stops authenticating immediately. The client row remains for audit and can be rotated later."
                confirmLabel = "Revoke"
            }
            "delete" -> {
                title = "Delete token permanently?"
                message = "This removes the stored credential hash for ${privateTextOr(c?.str("name").orEmpty(), "this client")} and its rate-limit records. The token is invalid immediately and deletion cannot be undone."
                confirmLabel = "Delete permanently"
            }
            "revoke_all" -> {
                title = "Revoke all tokens?"
                message = "Every active MCP token stops working immediately. You can rotate individual clients later to issue new secrets."
                confirmLabel = "Revoke all"
            }
            else -> {
                title = "Rotate token?"
                message = "A new secret is generated for ${privateTextOr(c?.str("name").orEmpty(), "this client")}. The old token stops working immediately, the client is reactivated, and the new secret is shown only once."
                confirmLabel = "Rotate token"
            }
        }
        ConfirmDialog(
            title = title,
            message = message,
            confirmLabel = confirmLabel,
            destructive = pending.kind == "revoke" || pending.kind == "delete" || pending.kind == "revoke_all",
            onConfirm = {
                dialog = null
                if (pending.kind == "revoke_all") {
                    runner.run({ busy = it }, { error = it }) {
                        repo.call("clients.revoke_all", JSONObject())
                        clearIssuedSecret(clearClipboard = copied)
                        load()
                    }
                } else {
                    val id = c?.str("id").orEmpty()
                    runner.run({ busy = it }, { error = it }) {
                        when (pending.kind) {
                            "revoke" -> {
                                repo.call("clients.revoke", JSONObject().put("id", id))
                                if (issuedToken != null) clearIssuedSecret(clearClipboard = copied)
                            }
                            "delete" -> {
                                repo.call("clients.delete", JSONObject().put("id", id))
                                if (issuedToken != null) clearIssuedSecret(clearClipboard = copied)
                            }
                            "rotate" -> {
                                val res = repo.call("clients.rotate", JSONObject().put("id", id))
                                clearIssuedSecret(clearClipboard = copied)
                                issuedToken = res.str("token")
                                issuedName = res.obj("client").str("name")
                                issuedReason = "Rotated token"
                                copied = false
                            }
                        }
                        load()
                    }
                }
            },
            onDismiss = { dialog = null },
        )
    }
}
