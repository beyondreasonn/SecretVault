package com.secretvault.app.ui

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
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
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.secretvault.app.data.VaultRepository
import com.secretvault.app.data.str
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.json.JSONObject

/**
 * AI Connections hub (MCP setup). Controls the phone-hosted Rust MCP server
 * through the Android foreground service and keeps setup details in compact
 * collapsible sections.
 */
@Composable
fun McpScreen(
    repo: VaultRepository,
    onOpenClients: () -> Unit,
    onOpenPermissions: () -> Unit,
    onBack: (() -> Unit)? = null,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val lifecycleOwner = LocalLifecycleOwner.current
    var status by remember { mutableStateOf<JSONObject?>(null) }
    var port by remember { mutableStateOf("8765") }
    var allowLan by remember { mutableStateOf(false) }
    var bootRecovery by remember { mutableStateOf(repo.bootRecoveryEnabled()) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var info by remember { mutableStateOf<String?>(null) }
    var testPort by remember { mutableStateOf("8765") }
    var testToken by remember { mutableStateOf("") }
    var testing by remember { mutableStateOf(false) }
    var testResult by remember { mutableStateOf<JSONObject?>(null) }
    // Endpoint is masked by default so it never appears in screenshots or
    // recordings; the dedicated reveal is session-only and resets on stop.
    var endpointRevealed by remember { mutableStateOf(false) }
    val hideMcpDetails = privacyHidden() && !endpointRevealed

    suspend fun refresh() {
        try {
            val s = repo.serviceStatus()
            status = s
            if (!s.optBoolean("running", false)) {
                allowLan = s.optBoolean("lan_enabled", false) || allowLan
                bootRecovery = s.optBoolean("boot_recovery", bootRecovery)
            }
            if (s.optInt("port", 0) > 0) {
                testPort = s.optInt("port").toString()
            }
            error = null
        } catch (e: Exception) {
            error = e.message
        }
    }

    fun waitForStart() {
        scope.launch {
            repeat(8) {
                delay(350)
                refresh()
                if (status?.optBoolean("running") == true) {
                    busy = false
                    return@launch
                }
            }
            busy = false
        }
    }

    LaunchedEffect(Unit) { refresh() }
    DisposableEffect(lifecycleOwner) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_RESUME) {
                scope.launch { refresh() }
            }
            if (event == Lifecycle.Event.ON_STOP) {
                endpointRevealed = false
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose { lifecycleOwner.lifecycle.removeObserver(observer) }
    }

    val notifPermission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        info = if (granted) "Notification permission granted. The foreground service shows a stop action." else
            "Notification permission denied. Android may hide the running-service notification; the service still needs a visible notification to stay reliable."
        busy = true
        repo.startMcpService(port.toIntOrNull()?.coerceIn(1024, 65535) ?: 8765, allowLan)
        waitForStart()
    }

    fun startWithPermissionCheck() {
        error = null
        info = null
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) {
            notifPermission.launch(Manifest.permission.POST_NOTIFICATIONS)
        } else {
            busy = true
            repo.startMcpService(port.toIntOrNull()?.coerceIn(1024, 65535) ?: 8765, allowLan)
            waitForStart()
        }
    }

    fun copy(text: String, label: String) {
        copySensitiveClipboard(context, label, text)
        info = "$label copied to clipboard."
    }

    val running = status?.optBoolean("running", false) == true
    val endpoint = status?.str("endpoint")?.ifBlank { null }
        ?: "http://127.0.0.1:${port.toIntOrNull()?.coerceIn(1024, 65535) ?: 8765}/mcp"
    val activePort = (status?.optInt("port")?.takeIf { it > 0 }
        ?: port.toIntOrNull()?.coerceIn(1024, 65535)
        ?: 8765).toString()
    val claudeCommand = "claude mcp add --transport http secretvault $endpoint --header \"Authorization: Bearer sv_YOUR_TOKEN\""
    val jsonSnippet = """
        {
          "mcpServers": {
            "secretvault": {
              "type": "http",
              "url": "$endpoint",
              "headers": { "Authorization": "Bearer sv_YOUR_TOKEN" }
            }
          }
        }
    """.trimIndent()
    val codexSnippet = """
        [mcp_servers.secretvault]
        url = "$endpoint"
        bearer_token_env_var = "SECRETVAULT_MCP_TOKEN"
    """.trimIndent()

    SvScaffold(
        title = "MCP Connections",
        subtitle = "Phone-hosted AI bridge",
        onBack = onBack,
        actions = {
            SvGlassIconButton(icon = SvIcons.refresh, contentDescription = "Refresh MCP status", onClick = { scope.launch { refresh() } })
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
                        IconTile(icon = SvIcons.terminal, tint = if (running) Mint else TilePurple, size = 46.dp, iconSize = 23.dp, corner = 14.dp)
                        Column(Modifier.weight(1f)) {
                            Text(
                                if (running) "AI bridge running" else "AI bridge stopped",
                                style = MaterialTheme.typography.titleLarge,
                            )
                            Text(
                                if (running) maskedConnection(endpoint, !hideMcpDetails, "Endpoint unavailable")
                                else "Not listening yet · loops back to this phone",
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                maxLines = 2,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                        Pill(if (running) "LIVE" else "OFF", if (running) Mint else MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    Spacer(Modifier.height(10.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        Pill(status?.str("mode")?.ifBlank { "loopback" } ?: "loopback", VioletBright)
                        Pill("${status?.optInt("active_clients") ?: 0} active tokens", Cyan)
                        if (running) Pill("foreground service", Mint)
                    }
                    if (running) {
                        Spacer(Modifier.height(8.dp))
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                            SecondaryButton(
                                text = if (endpointRevealed) "Hide endpoint" else "Reveal endpoint",
                                modifier = Modifier.weight(1f),
                            ) { endpointRevealed = !endpointRevealed }
                            SecondaryButton(
                                text = "Copy endpoint",
                                modifier = Modifier.weight(1f),
                            ) { copy(endpoint, "Endpoint") }
                        }
                    }
                    Spacer(Modifier.height(8.dp))
                    Text(
                        status?.str("note")?.ifBlank { null } ?: if (running)
                            "Runs in an Android foreground service, independent of the UI."
                        else "Start the service, then connect a local MCP client or a private Wi-Fi device.",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    Spacer(Modifier.height(10.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                        if (running) {
                            SecondaryButton("Stop service", Modifier.weight(1f), enabled = !busy) {
                                repo.stopMcpService()
                                scope.launch {
                                    busy = true
                                    delay(300)
                                    refresh()
                                    busy = false
                                }
                            }
                        } else {
                            PrimaryButton("Start service", Modifier.weight(1f), enabled = !busy, loading = busy) {
                                startWithPermissionCheck()
                            }
                        }
                        SecondaryButton("Refresh", Modifier.weight(1f)) {
                            scope.launch { refresh() }
                        }
                    }
                    if (info != null) {
                        Spacer(Modifier.height(8.dp))
                        Text(info!!, style = MaterialTheme.typography.bodySmall, color = Mint)
                    }
                }
                Spacer(Modifier.height(8.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                    SecondaryButton("Connected clients", Modifier.weight(1f), onClick = onOpenClients)
                    SecondaryButton("Permissions", Modifier.weight(1f), onClick = onOpenPermissions)
                }
            }

            item {
                GlassCard(padding = 14.dp) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        SvIcon(SvIcons.swap, null, Modifier.size(18.dp), tint = VioletBright)
                        Text("How your data flows", style = MaterialTheme.typography.titleMedium)
                    }
                    Spacer(Modifier.height(10.dp))
                    FlowDiagram(
                        left = "AI client",
                        right = "Rust MCP",
                        leftDetail = "same phone / private LAN",
                        rightDetail = if (hideMcpDetails) "[HIDDEN]"
                        else if (status?.str("mode") == "lan") "0.0.0.0:$activePort (LAN)"
                        else "127.0.0.1:$activePort",
                    )
                    Spacer(Modifier.height(8.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp), modifier = Modifier.fillMaxWidth()) {
                        Pill("scoped bearer token", VioletBright)
                        Pill("encrypted SQLite", Mint)
                        Pill("audit log", Cyan)
                    }
                    Spacer(Modifier.height(8.dp))
                    Text(
                        "Cloud-brokered apps cannot reach 127.0.0.1 on your phone. Use an on-device or private-Wi-Fi client.",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }

            item {
                CollapsibleCard(
                    title = "Server settings",
                    subtitle = "Port, private LAN mode, boot recovery",
                    icon = SvIcons.tune,
                    iconTint = Cyan,
                    initiallyExpanded = !running,
                ) {
                    SvTextField(port, { port = it.filter { ch -> ch.isDigit() }.take(5) }, "Port (1024–65535)", visualTransformation = if (hideMcpDetails) PasswordVisualTransformation() else androidx.compose.ui.text.input.VisualTransformation.None)
                    Spacer(Modifier.height(6.dp))
                    ToggleRow(
                        "Allow same-Wi-Fi LAN access",
                        "Private Wi-Fi only, still token-protected. Off: loopback only.",
                        allowLan,
                    ) { allowLan = it; if (running) info = "Restart the running service to apply a network change." }
                    ToggleRow(
                        "Resume after restart",
                        "Optional boot recovery. Starts the foreground service after reboot only when it was enabled and the Keystore-wrapped key is available. Android/OEM battery policies can still stop it.",
                        bootRecovery,
                    ) { bootRecovery = it; repo.setBootRecovery(it) }
                }
            }

            item {
                CollapsibleCard(
                    title = "Authorize a client",
                    subtitle = "One scoped bearer token per AI client",
                    icon = SvIcons.key,
                    iconTint = Amber,
                    initiallyExpanded = false,
                ) {
                    Text(
                        "Tokens are shown once and stored hashed. Grant only needed scopes.",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    Spacer(Modifier.height(6.dp))
                    Bullet("memory:read", "Search and read unlocked normal memories; needed for tools, resources and prompts.")
                    Bullet("memory:write", "Capture new memories and update existing unlocked ones.")
                    Bullet("memory:delete", "Soft-delete unlocked memories, only with explicit confirm=true.")
                    Bullet("memory:read:sensitive", "Also read and manage sensitive memories. Keep this scope rare.")
                    Bullet("Locked memories", "Never readable, editable, deletable, mergeable or restorable by MCP clients.")
                    Spacer(Modifier.height(8.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                        PrimaryButton("Connected clients", Modifier.weight(1f), onClick = onOpenClients)
                        SecondaryButton("Token permissions", Modifier.weight(1f), onClick = onOpenPermissions)
                    }
                }
            }

            item {
                CollapsibleCard(
                    title = "Supported clients",
                    subtitle = "Direct local clients vs cloud-brokered limits",
                    icon = SvIcons.devices,
                    iconTint = VioletBright,
                    initiallyExpanded = false,
                ) {
                    ClientRow("Claude Code (CLI / IDE)", "Direct Streamable HTTP + Bearer; same phone via loopback or laptop over private LAN", Mint)
                    ClientRow("OpenAI Codex CLI / ChatGPT desktop", "Direct Streamable HTTP + Bearer via shared Codex config; laptop over private LAN", Mint)
                    ClientRow("On-device terminal MCP clients", "Direct · http://127.0.0.1:<port>/mcp if your terminal can run the client", Mint)
                    ClientRow("Other desktop MCP clients", "Only with LAN mode on; HTTP + token, trusted private Wi-Fi", Amber)
                    ClientRow("ChatGPT web / mobile", "Not direct · official mobile app is web-only for custom MCP; cloud connectors need public HTTPS or a vendor tunnel", Rose)
                    ClientRow("Claude web / mobile / cloud connectors", "Not direct · Anthropic cloud connects over public HTTPS port 443 or Enterprise MCP tunnels, not phone loopback", Rose)
                    Spacer(Modifier.height(6.dp))
                    Text(
                        "Practical phone-only path today: share/copy text or files into SecretVault, then share results back; or use a local/private-Wi-Fi MCP client. Encrypted backup export/import moves data manually. Never expose this server publicly.",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    Spacer(Modifier.height(4.dp))
                    Text(
                        "Verified limits and source links: docs/AI_AGENT_SETUP.md.",
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }

            item {
                CollapsibleCard(
                    title = "Setup snippets",
                    subtitle = "Claude Code · Codex · generic HTTP",
                    icon = SvIcons.terminal,
                    iconTint = Violet,
                    initiallyExpanded = false,
                ) {
                    Text(
                        "Replace sv_YOUR_TOKEN with a newly created token. Endpoint is hidden by default; reveal it here or copy it directly. Never place a real token in a screenshot or shared config.",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    Spacer(Modifier.height(6.dp))
                    Snippet("Claude Code CLI", maskedEndpointText(claudeCommand, endpoint, !hideMcpDetails)) { copy(claudeCommand, "Claude Code command") }
                    Snippet("Claude Code .mcp.json / generic Streamable HTTP JSON", maskedEndpointText(jsonSnippet, endpoint, !hideMcpDetails)) { copy(jsonSnippet, "JSON config") }
                    Snippet("Codex config.toml", maskedEndpointText(codexSnippet, endpoint, !hideMcpDetails)) { copy(codexSnippet, "Codex config") }
                    Text(
                        "Codex reads the token from SECRETVAULT_MCP_TOKEN so it does not sit in config.toml.",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    Spacer(Modifier.height(6.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                        SecondaryButton(
                            text = if (endpointRevealed) "Hide endpoint" else "Reveal endpoint",
                            modifier = Modifier.weight(1f),
                        ) { endpointRevealed = !endpointRevealed }
                        SecondaryButton("Copy endpoint", Modifier.weight(1f)) { copy(endpoint, "Endpoint") }
                    }
                }
            }

            item {
                CollapsibleCard(
                    title = "Test connection",
                    subtitle = "Rust loopback health + token probe",
                    icon = SvIcons.bolt,
                    iconTint = Mint,
                    accent = Mint,
                    initiallyExpanded = false,
                ) {
                    Text(
                        "Tests /health and MCP initialize in Rust. The token is not stored.",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    Spacer(Modifier.height(6.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                        SvTextField(
                            value = testPort,
                            onValueChange = { testPort = it.filter { ch -> ch.isDigit() }.take(5) },
                            label = "Port",
                            leadingIcon = SvIcons.tune,
                            modifier = Modifier.weight(1f),
                            visualTransformation = if (hideMcpDetails) PasswordVisualTransformation() else androidx.compose.ui.text.input.VisualTransformation.None,
                        )
                    }
                    Spacer(Modifier.height(4.dp))
                    SvTextField(
                        value = testToken,
                        onValueChange = { testToken = it.trim() },
                        label = "Client token (optional)",
                        leadingIcon = SvIcons.key,
                        visualTransformation = PasswordVisualTransformation(),
                    )
                    Spacer(Modifier.height(8.dp))
                    PrimaryButton("Test now", Modifier.fillMaxWidth(), loading = testing) {
                        error = null
                        testResult = null
                        testing = true
                        scope.launch {
                            try {
                                val p = testPort.toIntOrNull()
                                    ?: throw IllegalArgumentException("Enter a port between 1024 and 65535")
                                testResult = repo.probeMcp(p, testToken.ifBlank { null })
                            } catch (e: Exception) {
                                error = e.message ?: "Connection test failed"
                            } finally {
                                testing = false
                            }
                        }
                    }
                    val r = testResult
                    if (r != null) {
                        Spacer(Modifier.height(8.dp))
                        val ok = r.optBoolean("health_ok")
                        val authOk = r.optBoolean("auth_ok")
                        val tokenTested = r.optBoolean("token_tested")
                        GlassCard(accent = if (ok && (!tokenTested || authOk)) Mint else Rose, padding = 12.dp) {
                            Text(
                                when {
                                    !ok -> "Reachable but health check failed"
                                    tokenTested && authOk -> "Health OK · token accepted"
                                    tokenTested -> "Health OK · token rejected"
                                    else -> "Health OK · type a token to test auth"
                                },
                                style = MaterialTheme.typography.titleMedium,
                                color = if (ok && (!tokenTested || authOk)) Mint else Rose,
                            )
                            Spacer(Modifier.height(3.dp))
                            Text(
                                maskedEndpointText(r.str("message"), endpoint, !hideMcpDetails),
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                }
            }

            item {
                CollapsibleCard(
                    title = "Security warnings",
                    subtitle = "Never expose publicly · tokens are passwords",
                    icon = SvIcons.shield,
                    iconTint = Amber,
                    accent = Amber,
                    initiallyExpanded = false,
                ) {
                    Bullet("No public exposure", "Never tunnel or reverse-proxy this server. It has no TLS.")
                    Bullet("Tokens are passwords", "One per client; store securely and revoke when unused.")
                    Bullet("LAN mode risk", "Private-Wi-Fi peers with a token can connect. Turn LAN mode off when done.")
                    Bullet("Prompt injection", "Clients can use their granted write/delete scopes. Review approvals.")
                    Bullet("Sensitive memories", "memory:read:sensitive exposes sensitive records. Locked records stay blocked.")
                }
            }

            item {
                CollapsibleCard(
                    title = "Troubleshooting",
                    subtitle = "Common errors and fixes",
                    icon = SvIcons.help,
                    iconTint = Cyan,
                    initiallyExpanded = false,
                ) {
                    Bullet("Service stops", "Android battery optimization or low memory can stop the foreground service. Open SecretVault, start it again, then refresh this screen.")
                    Bullet("401 / invalid token", "Token was mistyped, revoked or belongs to a different vault. Create a fresh token and copy it immediately (shown only once).")
                    Bullet("403 / invalid host or origin", "The client sent a Host/Origin that is not loopback or the phone's exact LAN IP and port. Use the endpoint shown above.")
                    Bullet("415 / 411", "The client must POST JSON with Content-Type: application/json and Content-Length. Streamable HTTP is required; SSE-only clients need a compatible transport setting.")
                    Bullet("Timed out / refused", "Service may be stopped or port changed. Confirm status is LIVE and the test port matches the endpoint.")
                    Bullet("429", "Rate limit: 60 failed auth attempts or 120 requests per client per minute. Wait and retry; check for a misconfigured retry loop.")
                    Bullet("Token works locally but not from PC", "The server is bound to 127.0.0.1. Enable LAN mode on trusted private Wi-Fi, restart the service, then use the phone's Wi-Fi IP URL.")
                }
            }

            item {
                GlassCard(accent = Amber) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        SvIcon(SvIcons.warning, null, Modifier.size(18.dp), tint = Amber)
                        Text("Honest background limits", style = MaterialTheme.typography.titleMedium, color = Amber)
                    }
                    Spacer(Modifier.height(4.dp))
                    Text(
                        "Android can still stop the service under low-memory conditions, force-stop, or aggressive OEM battery management. SecretVault uses a foreground notification and optional boot recovery, but cannot guarantee uninterrupted 24/7 uptime. Open the app and check this screen if a client disconnects.",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
            item { Spacer(Modifier.height(20.dp)) }
        }
    }
}

@Composable
private fun Bullet(title: String, detail: String) {
    Row(
        modifier = Modifier.fillMaxWidth().padding(vertical = 3.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.Top,
    ) {
        Box(
            modifier = Modifier
                .padding(top = 6.dp)
                .size(6.dp)
                .clip(RoundedCornerShape(3.dp))
                .background(Violet),
        )
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.titleSmall)
            Text(detail, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

@Composable
private fun ClientRow(name: String, status: String, color: Color) {
    Row(
        modifier = Modifier.fillMaxWidth().padding(vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Column(Modifier.weight(1f)) {
            Text(name, style = MaterialTheme.typography.titleSmall)
            Text(status, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        Pill(if (color == Mint) "DIRECT" else if (color == Amber) "LAN" else "NO", color)
    }
}

@Composable
private fun FlowDiagram(left: String, leftDetail: String, right: String, rightDetail: String) {
    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Column(
            modifier = Modifier
                .weight(1f)
                .clip(RoundedCornerShape(14.dp))
                .background(Violet.copy(alpha = 0.16f))
                .border(1.dp, Violet.copy(alpha = 0.38f), RoundedCornerShape(14.dp))
                .padding(8.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Text(left, style = MaterialTheme.typography.labelLarge, color = VioletBright, textAlign = TextAlign.Center)
            Text(leftDetail, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center)
        }
        Text("→", style = MaterialTheme.typography.titleLarge, color = Violet)
        Column(
            modifier = Modifier
                .weight(1f)
                .clip(RoundedCornerShape(14.dp))
                .background(MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.7f))
                .border(1.dp, MaterialTheme.colorScheme.outline.copy(alpha = 0.5f), RoundedCornerShape(14.dp))
                .padding(8.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Text(right, style = MaterialTheme.typography.labelLarge, textAlign = TextAlign.Center)
            Text(rightDetail, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center)
        }
        Text("→", style = MaterialTheme.typography.titleLarge, color = Violet)
        Column(
            modifier = Modifier
                .weight(1f)
                .clip(RoundedCornerShape(14.dp))
                .background(Mint.copy(alpha = 0.12f))
                .border(1.dp, Mint.copy(alpha = 0.35f), RoundedCornerShape(14.dp))
                .padding(8.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Text("Vault", style = MaterialTheme.typography.labelLarge, textAlign = TextAlign.Center)
            Text("encrypted SQLite", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center)
        }
    }
}

@Composable
private fun Snippet(label: String, code: String, onCopy: () -> Unit) {
    Column(modifier = Modifier.fillMaxWidth().padding(bottom = 8.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                label,
                style = MaterialTheme.typography.labelMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.weight(1f),
            )
            SmallActionLabel("Copy", color = VioletBright, onClick = onCopy)
        }
        Spacer(Modifier.height(2.dp))
        SelectionContainer {
            Text(
                code,
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(14.dp))
                    .background(MaterialTheme.colorScheme.background)
                    .border(1.dp, MaterialTheme.colorScheme.outline.copy(alpha = 0.5f), RoundedCornerShape(14.dp))
                    .padding(10.dp),
                style = MaterialTheme.typography.bodySmall.copy(fontFamily = FontFamily.Monospace),
                fontWeight = FontWeight.Normal,
            )
        }
    }
}
