package com.secretvault.app.ui

import android.content.Intent
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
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
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.core.content.FileProvider
import com.secretvault.app.data.VaultRepository
import com.secretvault.app.data.str
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.File
import java.io.InputStream

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun BackupScreen(repo: VaultRepository, onBack: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var passphrase by remember { mutableStateOf("") }
    var includeAttachments by remember { mutableStateOf(false) }
    var loading by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var info by remember { mutableStateOf<String?>(null) }
    var summary by remember { mutableStateOf<JSONObject?>(null) }

    fun doExport() {
        if (passphrase.length in 1..11) {
            error = "Use a passphrase of at least 12 characters for encrypted backups, or leave it blank for a plain JSON export."
            return
        }
        scope.launch {
            loading = true; error = null; info = null
            try {
                val res = repo.call("backup.export", JSONObject().put("passphrase", passphrase).put("include_attachments", includeAttachments))
                val text = res.str("data")
                val encrypted = res.optBoolean("encrypted")
                val file = withContext(Dispatchers.IO) {
                    val dir = File(context.cacheDir, "exported").apply { mkdirs() }
                    val f = File(dir, "secretvault-backup-${System.currentTimeMillis()}.${if (encrypted) "svbak" else "json"}")
                    f.writeText(text)
                    f
                }
                info = "Exported ${formatBytes(file.length())} to ${file.name} (${if (encrypted) "Argon2id + XChaCha20-Poly1305 encrypted" else "UNENCRYPTED plain JSON — store carefully"})."
                val uri = FileProvider.getUriForFile(context, "com.secretvault.app.fileprovider", file)
                val send = Intent(Intent.ACTION_SEND).apply {
                    type = "application/octet-stream"
                    putExtra(Intent.EXTRA_STREAM, uri)
                    addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                }
                context.startActivity(Intent.createChooser(send, "Save or share backup"))
            } catch (e: Exception) {
                error = e.message ?: "Export failed"
            } finally {
                loading = false
            }
        }
    }

    val importer = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) {
            scope.launch {
                loading = true; error = null; info = null; summary = null
                try {
                    val text = withContext(Dispatchers.IO) {
                        context.contentResolver.openInputStream(uri)?.use { input ->
                            val bytes = readBounded(input, 120 * 1024 * 1024, "Backup file exceeds the 120 MiB import limit")
                            String(bytes, Charsets.UTF_8)
                        } ?: throw RuntimeException("Unable to read selected file")
                    }
                    val res = repo.call("backup.import", JSONObject().put("data", text).put("passphrase", passphrase))
                    summary = res
                    info = "Import complete: ${res.optInt("imported")} imported, ${res.optInt("skipped")} skipped, ${res.optInt("conflicts")} conflict(s)."
                } catch (e: Exception) {
                    error = e.message ?: "Import failed"
                } finally {
                    loading = false
                }
            }
        }
    }

    SvScaffold(
        title = "Backup & restore",
        subtitle = "Portable encrypted export",
        onBack = onBack,
    ) { padding ->
        Column(
            modifier = Modifier.fillMaxSize().padding(padding).verticalScroll(rememberScrollState()).padding(horizontal = 16.dp),
        ) {
            ErrorBanner(error) { error = null }
            if (info != null) {
                GlassCard(accent = Mint, padding = 14.dp) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        IconTile(icon = SvIcons.check_circle, tint = Mint, size = 38.dp, iconSize = 19.dp, corner = 12.dp)
                        Text(info!!, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.weight(1f))
                    }
                }
                Spacer(Modifier.height(10.dp))
            }

            val sum = summary
            if (sum != null) {
                GlassCard(accent = Mint, padding = 14.dp) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        IconTile(icon = SvIcons.restore, tint = Mint, size = 40.dp, iconSize = 20.dp, corner = 13.dp)
                        Column(Modifier.weight(1f)) {
                            Text("Import summary", style = MaterialTheme.typography.titleMedium)
                            Text(
                                "${sum.optInt("imported")} imported · ${sum.optInt("skipped")} skipped · ${sum.optInt("conflicts")} conflicts",
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                    Spacer(Modifier.height(8.dp))
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        Pill("${sum.optInt("memories")} memories", Violet)
                        Pill("${sum.optInt("projects")} projects", Cyan)
                        Pill("${sum.optInt("relationships")} links", VioletBright)
                    }
                    Spacer(Modifier.height(6.dp))
                    MetaRow("Imported", sum.optInt("imported").toString())
                    MetaRow("Skipped", sum.optInt("skipped").toString())
                    MetaRow("Conflicts", sum.optInt("conflicts").toString())
                }
                Spacer(Modifier.height(10.dp))
            }

            CardWithHeader(
                icon = SvIcons.lock,
                tint = Violet,
                accent = Violet,
                title = "Sealed export",
                subtitle = "One file you save and move yourself",
            ) {
                Text(
                    "Set a passphrase (12+ characters) to seal the export with Argon2id + XChaCha20-Poly1305. Leaving it blank produces plain JSON containing decrypted memory text — only for local debugging.",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Spacer(Modifier.height(10.dp))
                SvTextField(
                    value = passphrase,
                    onValueChange = { passphrase = it },
                    label = "Backup passphrase (optional for plain export)",
                    leadingIcon = SvIcons.key,
                    visualTransformation = PasswordVisualTransformation(),
                )
                Spacer(Modifier.height(4.dp))
                ToggleRow("Include attachment bytes", "Base64-encodes decrypted attachments into the backup; larger files", includeAttachments) { includeAttachments = it }
                Spacer(Modifier.height(8.dp))
                PrimaryButton(
                    text = when {
                        loading -> "Working…"
                        passphrase.isBlank() -> "Export plain JSON backup"
                        else -> "Export encrypted backup"
                    },
                    modifier = Modifier.fillMaxWidth(),
                    loading = loading,
                    onClick = { doExport() },
                )
                Spacer(Modifier.height(8.dp))
                SecondaryButton(
                    "Import backup file",
                    modifier = Modifier.fillMaxWidth(),
                    enabled = !loading,
                ) { importer.launch(arrayOf("application/json", "application/octet-stream", "*/*")) }
                if (passphrase.isBlank()) {
                    Spacer(Modifier.height(8.dp))
                    Row(verticalAlignment = Alignment.Top, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        SvIcon(SvIcons.warning, null, Modifier.size(16.dp), tint = Amber)
                        Text(
                            "No passphrase set: the exported JSON will be unencrypted.",
                            style = MaterialTheme.typography.labelSmall,
                            color = Amber,
                        )
                    }
                }
            }

            Spacer(Modifier.height(10.dp))
            CollapsibleCard(
                title = "How import handles conflicts",
                subtitle = "Preserves newer work and locked records",
                icon = SvIcons.info,
                iconTint = Cyan,
                initiallyExpanded = false,
            ) {
                Text(
                    "Imports preserve existing records, merge newer unlocked updates using updated_at/revision, skip older changes and record conflicts. Locked local memories are never overwritten. Previous versions are stored in history before an import overwrites a memory.",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            Spacer(Modifier.height(24.dp))
        }
    }
}

@Composable
private fun CardWithHeader(
    icon: Int,
    tint: androidx.compose.ui.graphics.Color,
    accent: androidx.compose.ui.graphics.Color,
    title: String,
    subtitle: String,
    content: @Composable () -> Unit,
) {
    GlassCard(accent = accent, padding = 16.dp) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            IconTile(icon = icon, tint = tint, size = 44.dp, iconSize = 22.dp, corner = 14.dp)
            Column(Modifier.weight(1f)) {
                Text(title, style = MaterialTheme.typography.titleLarge)
                Text(subtitle, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
        Spacer(Modifier.height(12.dp))
        content()
    }
}

private fun readBounded(input: InputStream, maxBytes: Int, message: String): ByteArray {
    val out = java.io.ByteArrayOutputStream()
    val buf = ByteArray(32 * 1024)
    var total = 0
    while (true) {
        val n = input.read(buf)
        if (n < 0) break
        total += n
        if (total > maxBytes) throw IllegalStateException(message)
        out.write(buf, 0, n)
    }
    return out.toByteArray()
}
