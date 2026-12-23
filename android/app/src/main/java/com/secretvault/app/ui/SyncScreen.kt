package com.secretvault.app.ui

import android.content.Context
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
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
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import com.secretvault.app.core.VaultKeys
import com.secretvault.app.data.VaultRepository
import com.secretvault.app.data.str
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.BufferedReader
import java.net.HttpURLConnection
import java.net.URL

@Composable
fun SyncScreen(repo: VaultRepository) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val runner = remember { ActionRunner(scope) }
    val prefs = remember { context.getSharedPreferences("secretvault_sync", Context.MODE_PRIVATE) }
    var gatewayUrl by remember { mutableStateOf(prefs.getString("gateway_url", "") ?: "") }
    // The sync token is a bearer credential: keep it wrapped by Android Keystore,
    // never in plain SharedPreferences. Drop any legacy plaintext value.
    var syncToken by remember {
        val legacy = prefs.getString("sync_token", null)
        if (!legacy.isNullOrBlank()) {
            VaultKeys.saveSyncToken(context, legacy)
            prefs.edit().remove("sync_token").apply()
        }
        mutableStateOf(VaultKeys.loadSyncToken(context))
    }
    var state by remember { mutableStateOf<JSONObject?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var info by remember { mutableStateOf<String?>(null) }
    var loading by remember { mutableStateOf(false) }
    var working by remember { mutableStateOf(false) }

    fun refresh() {
        runner.run({ loading = it }, { error = it }) {
            state = repo.call("sync.state")
        }
    }
    LaunchedEffect(Unit) { refresh() }

    fun saveConfig() {
        prefs.edit().putString("gateway_url", gatewayUrl.trim().trimEnd('/')).remove("sync_token").apply()
        VaultKeys.saveSyncToken(context, syncToken.trim())
        info = "Sync configuration saved on this device (token wrapped by Android Keystore)."
    }

    fun syncNow() {
        val base = gatewayUrl.trim().trimEnd('/')
        if (gatewayUrl.isBlank() || syncToken.isBlank()) {
            error = "Enter your gateway URL and sync token first, or leave cloud sync off."
            return
        }
        if (!base.startsWith("https://")) {
            error = "Gateway URL must use https:// (cleartext network traffic is disabled)."
            return
        }
        scope.launch {
            working = true
            error = null
            info = null
            try {
                val current = repo.call("sync.state")
                val payload = repo.call("sync.export", JSONObject().put("since_seq", current.optLong("server_seq")))
                val outboxSeq = payload.optLong("client_outbox_seq")
                val responseText = withContext(Dispatchers.IO) { postSync(base, syncToken.trim(), payload) }
                val applied = repo.call("sync.apply", JSONObject().put("response", JSONObject(responseText)))
                val serverSeq = applied.optLong("server_seq")
                repo.call("sync.ack", JSONObject().put("outbox_seq", outboxSeq).put("server_seq", serverSeq))
                info = "Sync complete: ${payload.optJSONArray("records")?.length() ?: 0} record(s) sent, ${applied.optInt("records_received")} received, ${applied.optInt("applied")} applied, ${applied.optInt("conflicts")} conflict(s) kept local."
                state = repo.call("sync.state")
            } catch (e: Exception) {
                error = e.message ?: "Sync failed"
            } finally {
                working = false
            }
        }
    }

    SvScaffold(title = "Cloud sync", subtitle = "Opt-in · transparent encryption model") { padding ->
        Column(
            modifier = Modifier.fillMaxSize().padding(padding).verticalScroll(rememberScrollState()).padding(horizontal = 16.dp),
        ) {
            ErrorBanner(error) { error = null }
            if (info != null) {
                GlassCard(accent = Mint) { Text(info!!, style = MaterialTheme.typography.bodyMedium) }
                Spacer(Modifier.height(8.dp))
            }
            GlassCard(accent = Amber) {
                Text("How cloud sync protects data — honestly", style = MaterialTheme.typography.titleMedium, color = Amber)
                Spacer(Modifier.height(6.dp))
                Text(
                    "Cloud sync is OFF by default. If you enable it, the SecretVault gateway encrypts stored records with AES-256-GCM under a Worker secret before writing to D1/R2. " +
                        "Because that key is held by the gateway process to serve MCP search and sync, this is server-side application encryption, NOT end-to-end encryption: the operator of the gateway (you, if self-hosted) can decrypt stored records. " +
                        "Your device still encrypts everything locally under your Android Keystore-wrapped master key. Locked memories are never included in sync payloads, temporarily or permanently.",
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            Spacer(Modifier.height(8.dp))
            val s = state
            if (s != null) {
                GlassCard {
                    MetaRow("Device ID", s.str("device_id").take(13) + "…")
                    MetaRow("Pending changes", s.optInt("pending_changes").toString())
                    MetaRow("Outbox seq", s.optLong("outbox_seq").toString())
                    MetaRow("Server seq", s.optLong("server_seq").toString())
                    MetaRow("Last sync", s.optLong("last_sync_at").takeIf { it > 0 }?.let { relativeTime(it) } ?: "never")
                }
            } else if (loading) {
                LoadingRow("Reading sync state…")
            }
            SectionTitle("Gateway")
            SvTextField(gatewayUrl, { gatewayUrl = it }, "Gateway URL (https://…workers.dev)")
            Spacer(Modifier.height(8.dp))
            SvTextField(syncToken, { syncToken = it }, "Sync token (sv_sync_… issued by gateway)")
            Spacer(Modifier.height(8.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                SecondaryButton("Save config", Modifier.weight(1f)) { saveConfig() }
                SecondaryButton("Refresh", Modifier.weight(1f)) { refresh() }
            }
            Spacer(Modifier.height(8.dp))
            PrimaryButton(if (working) "Syncing…" else "Sync now", loading = working) { syncNow() }
            Spacer(Modifier.height(8.dp))
            SecondaryButton("Disconnect cloud sync", modifier = Modifier.fillMaxWidth()) {
                gatewayUrl = ""; syncToken = ""
                prefs.edit().clear().apply()
                VaultKeys.saveSyncToken(context, "")
                info = "Cloud sync configuration removed from this device. Server-side records remain until deleted at the gateway."
            }
            Spacer(Modifier.height(10.dp))
            Text(
                "Conflict policy: last-write-wins per record using updated_at and revision; local locked memories are never overwritten. Every overwritten local version is preserved in local history. " +
                    "Import/export backups encrypted with Argon2id + XChaCha20-Poly1305 remain available offline.",
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Spacer(Modifier.height(22.dp))
        }
    }
}

private fun postSync(baseUrl: String, token: String, payload: JSONObject): String {
    val url = URL("$baseUrl/v1/sync")
    val conn = url.openConnection() as HttpURLConnection
    conn.requestMethod = "POST"
    conn.connectTimeout = 15000
    conn.readTimeout = 30000
    conn.doOutput = true
    conn.setRequestProperty("Content-Type", "application/json")
    conn.setRequestProperty("Authorization", "Bearer $token")
    conn.outputStream.use { it.write(payload.toString().toByteArray(Charsets.UTF_8)) }
    val code = conn.responseCode
    val stream = if (code in 200..299) conn.inputStream else conn.errorStream
    val body = stream?.bufferedReader()?.use(BufferedReader::readText) ?: ""
    if (code !in 200..299) {
        throw RuntimeException("Gateway returned HTTP $code: ${body.take(240)}")
    }
    return body
}
