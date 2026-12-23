package com.secretvault.app.ui

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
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
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.AnnotatedString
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
 * Screen 11 of 17: MCP connections. Controls the phone-hosted Rust MCP server
 * through the Android foreground service (separate JNI handle from the UI).
 */
@Composable
fun McpScreen(
    repo: VaultRepository,
    onOpenClients: () -> Unit,
    onOpenPermissions: () -> Unit,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val clipboard = LocalClipboardManager.current
    val lifecycleOwner = LocalLifecycleOwner.current
    var status by remember { mutableStateOf<JSONObject?>(null) }
    var port by remember { mutableStateOf("8765") }
    var allowLan by remember { mutableStateOf(false) }
    var bootRecovery by remember { mutableStateOf(repo.bootRecoveryEnabled()) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var info by remember { mutableStateOf<String?>(null) }

    suspend fun refresh() {
        try {
            val s = repo.serviceStatus()
            status = s
            if (!s.optBoolean("running", false)) {
                allowLan = s.optBoolean("lan_enabled", false) || allowLan
                bootRecovery = s.optBoolean("boot_recovery", bootRecovery)
            }
            error = null
        } catch (e: Exception) {
            error = e.message
        }
    }

    LaunchedEffect(Unit) { refresh() }
    DisposableEffect(lifecycleOwner) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_RESUME) {
                scope.launch { refresh() }
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose { lifecycleOwner.lifecycle.removeObserver(observer) }
    }

    val notifPermission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        info = if (granted) "Notification permission granted. The foreground service shows a stop action." else
            "Notification permission denied. Android may hide the running-service notification; the service still needs a visible notification to stay reliable."
        repo.startMcpService(port.toIntOrNull()?.coerceIn(1024, 65535) ?: 8765, allowLan)
        scope.launch {
            busy = true
            repeat(8) {
                delay(350)
                refresh()
                if (status?.optBoolean("running") == true) return@repeat
            }
            busy = false
        }
    }

    fun startWithPermissionCheck() {
        error = null
        info = null
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) {
            notifPermission.launch(Manifest.permission.POST_NOTIFICATIONS)
        } else {
            repo.startMcpService(port.toIntOrNull()?.coerceIn(1024, 65535) ?: 8765, allowLan)
            scope.launch {
                busy = true
                repeat(8) {
                    delay(350)
                    refresh()
                }
                busy = false
            }
        }
    }

    SvScaffold(
        title = "MCP connections",
        subtitle = "Phone-hosted · never exposed to the public internet",
    ) { padding ->
        LazyColumn(
            modifier = Modifier.fillMaxSize().padding(padding).padding(horizontal = 16.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            item {
                ErrorBanner(error) { error = null }
                val s = status
                val running = s?.optBoolean("running", false) == true
                GlassCard(accent = if (running) Mint else Violet) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Column(Modifier.weight(1f)) {
                            Text(
                                if (running) "Background MCP service running" else "Background MCP service stopped",
                                style = MaterialTheme.typography.titleLarge,
                            )
                            Text(
                                s?.str("endpoint")?.ifBlank { "Not listening" } ?: "Checking service state…",
                                style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        Pill(if (running) "LIVE" else "OFF", if (running) Mint else MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    Spacer(Modifier.height(8.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        Pill(s?.str("mode")?.ifBlank { "loopback" } ?: "loopback", VioletBright)
                        Pill("${s?.optInt("active_clients") ?: 0} connected", Cyan)
                        if (running) Pill("foreground service", Mint)
                    }
                    Spacer(Modifier.height(8.dp))
                    Text(
                        s?.str("note")?.ifBlank { null } ?: if (running)
                            "The Rust server runs in an Android foreground service. Locking or leaving the UI does not stop it."
                        else "Start the service to let MCP clients on this phone connect with a scoped bearer token.",
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                Spacer(Modifier.height(8.dp))
                GlassCard {
                    Text("Server settings", style = MaterialTheme.typography.titleMedium)
                    Spacer(Modifier.height(6.dp))
                    SvTextField(port, { port = it.filter { ch -> ch.isDigit() }.take(5) }, "Port (1024–65535)")
                    Spacer(Modifier.height(4.dp))
                    ToggleRow(
                        "Allow same-Wi-Fi LAN access",
                        "Binds 0.0.0.0 for devices on your private Wi-Fi only. Rejects non-private peers and non-matching Host/Origin; still requires a bearer token. Off = loopback 127.0.0.1 only.",
                        allowLan,
                    ) { allowLan = it; if (status?.optBoolean("running") == true) info = "Restart the running service to apply a network change." }
                    ToggleRow(
                        "Resume after restart",
                        "Optional boot recovery. Starts the foreground service after a reboot only when the service was enabled and the Keystore-wrapped key is available. Android/OEM battery policies can still stop it.",
                        bootRecovery,
                    ) { bootRecovery = it; repo.setBootRecovery(it) }
                    Spacer(Modifier.height(8.dp))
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
                }
                if (info != null) {
                    Spacer(Modifier.height(6.dp))
                    Text(info!!, style = MaterialTheme.typography.bodyMedium, color = Mint)
                }
                Spacer(Modifier.height(8.dp))
                GlassCard(accent = Amber) {
                    Text("Honest background limits", style = MaterialTheme.typography.titleMedium, color = Amber)
                    Spacer(Modifier.height(4.dp))
                    Text(
                        "Android can still stop the service under low-memory conditions, force-stop, or aggressive OEM battery management. SecretVault uses a foreground notification and optional boot recovery, but cannot guarantee uninterrupted 24/7 uptime. Open the app and check this screen if a client disconnects.",
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                Spacer(Modifier.height(8.dp))
                GlassCard(accent = Cyan) {
                    Text("Connect an AI client", style = MaterialTheme.typography.titleMedium)
                    Spacer(Modifier.height(4.dp))
                    Text(
                        "1. Create a scoped client token on the Connected clients screen.\n" +
                            "2. Point your local MCP client at the Streamable HTTP endpoint shown above with “Authorization: Bearer <token>”.\n" +
                            "3. Locked memories are never exposed. Sensitive memories need the memory:read:sensitive scope.\n" +
                            "4. There is no cloud gateway and no remote MCP hosting.",
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    Spacer(Modifier.height(8.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                        PrimaryButton("Connected clients", Modifier.weight(1f), onClick = onOpenClients)
                        SecondaryButton("Permissions", Modifier.weight(1f), onClick = onOpenPermissions)
                    }
                    Spacer(Modifier.height(6.dp))
                    SecondaryButton(
                        "Copy endpoint",
                        modifier = Modifier.fillMaxWidth(),
                        enabled = !status?.str("endpoint").isNullOrBlank(),
                    ) {
                        clipboard.setText(AnnotatedString(status?.str("endpoint").orEmpty()))
                        info = "Endpoint copied."
                    }
                }
                Spacer(Modifier.height(20.dp))
            }
        }
    }
}
