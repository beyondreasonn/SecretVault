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
import com.secretvault.app.data.ApiException
import com.secretvault.app.data.OperationProgress
import com.secretvault.app.data.VaultRepository
import com.secretvault.app.data.str
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import org.json.JSONObject
import java.io.File

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun BackupScreen(repo: VaultRepository, onBack: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var passphrase by remember { mutableStateOf("") }
    var includeAttachments by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var info by remember { mutableStateOf<String?>(null) }
    var summary by remember { mutableStateOf<JSONObject?>(null) }
    var progress by remember { mutableStateOf<OperationProgress?>(null) }
    var cancelling by remember { mutableStateOf(false) }
    var activeJob by remember { mutableStateOf<Job?>(null) }
    var activeOperationId by remember { mutableStateOf<String?>(null) }
    var importing by remember { mutableStateOf(false) }

    fun cancelActive() {
        if (!busy || cancelling) return
        cancelling = true
        val opId = activeOperationId
        if (opId != null && !opId.startsWith("copy_") && !opId.endsWith("_copy")) {
            scope.launch {
                val cancelled = runCatching { repo.cancelOperation(opId) }.isSuccess
                if (!cancelled) {
                    activeJob?.cancel()
                }
            }
        } else {
            activeJob?.cancel()
        }
    }

    fun doExport() {
        if (busy) return
        if (passphrase.length in 1..11) {
            error = "Use a passphrase of at least 12 characters for encrypted backups, or leave it blank for a plain export."
            return
        }
        error = null; info = null; summary = null; cancelling = false; progress = null
        busy = true
        val opId = repo.newOperationId("backup_export")
        activeOperationId = opId
        activeJob = scope.launch {
            var dest: File? = null
            try {
                val encrypted = passphrase.isNotEmpty()
                val dir = File(context.cacheDir, "exported").apply { mkdirs() }
                var file = File(dir, "secretvault-backup-${System.currentTimeMillis()}.${if (encrypted) "svbak" else "svk"}")
                var attempts = 0
                while (file.exists() && attempts < 20) {
                    attempts++
                    file = File(dir, "secretvault-backup-${System.currentTimeMillis()}_$attempts.${if (encrypted) "svbak" else "svk"}")
                }
                dest = file
                val res = repo.exportBackupFile(
                    dest = file,
                    passphrase = passphrase,
                    includeAttachments = includeAttachments,
                    overwrite = false,
                    operationId = opId,
                    onProgress = { p -> progress = p },
                )
                info = "Exported ${formatBytes(file.length())} to ${file.name} " +
                    "(${res.optInt("memories")} memories, ${res.optInt("attachments")} attachments, " +
                    "${if (encrypted) "Argon2id + XChaCha20-Poly1305 encrypted" else "UNENCRYPTED plain streaming format — store carefully"})."
                val uri = FileProvider.getUriForFile(context, "com.secretvault.app.fileprovider", file)
                val send = Intent(Intent.ACTION_SEND).apply {
                    type = "application/octet-stream"
                    putExtra(Intent.EXTRA_STREAM, uri)
                    addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                }
                context.startActivity(Intent.createChooser(send, "Save or share backup"))
            } catch (e: CancellationException) {
                dest?.delete()
                error = "Export cancelled. No file was saved."
            } catch (e: Exception) {
                if (e is ApiException && e.code == "cancelled") {
                    dest?.delete()
                    error = "Export cancelled. No file was saved."
                } else {
                    if (e !is ApiException || e.code != "conflict") dest?.delete()
                    error = e.message ?: "Export failed"
                }
            } finally {
                activeJob = null
                activeOperationId = null
                busy = false
                progress = null
                cancelling = false
            }
        }
    }

    fun doImport(uri: android.net.Uri) {
        if (busy) return
        error = null; info = null; summary = null; cancelling = false; progress = null
        busy = true
        importing = true
        activeOperationId = null
        activeJob = scope.launch {
            var staged: File? = null
            try {
                staged = repo.stageUriToCache(uri, "backup_import_stage", "Reading backup file") { p ->
                    progress = p
                    activeOperationId = p.id
                }
                val opId = repo.newOperationId("backup_import")
                activeOperationId = opId
                val res = repo.importBackupFile(
                    source = staged,
                    passphrase = passphrase,
                    operationId = opId,
                    onProgress = { p -> progress = p },
                )
                summary = res
                info = "Import complete: ${res.optInt("imported")} imported, ${res.optInt("skipped")} skipped, ${res.optInt("conflicts")} conflict(s)."
            } catch (e: CancellationException) {
                error = "Import cancelled. Nothing was changed."
            } catch (e: Exception) {
                error = if (e is ApiException && e.code == "cancelled") {
                    "Import cancelled. Nothing was changed."
                } else {
                    e.message ?: "Import failed"
                }
            } finally {
                staged?.delete()
                activeJob = null
                activeOperationId = null
                busy = false
                importing = false
                progress = null
                cancelling = false
            }
        }
    }

    val importer = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) doImport(uri)
    }

    SvScaffold(
        title = "Backup & restore",
        subtitle = "Portable streaming encrypted export",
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
            if (progress != null) {
                OperationProgressCard(
                    progress = progress,
                    title = if (importing) "Importing backup" else "Exporting backup",
                    onCancel = { cancelActive() },
                    cancelling = cancelling,
                )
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
                subtitle = "One streaming file you save and move yourself",
            ) {
                Text(
                    "Use a 12+ character passphrase to encrypt this export (chunked Argon2id + XChaCha20-Poly1305). Blank exports are unencrypted streaming files.",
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
                    enabled = !busy,
                )
                Spacer(Modifier.height(4.dp))
                ToggleRow("Include attachment bytes", "Streams each encrypted attachment into the backup and verifies size + SHA-256; supports large files", includeAttachments) { includeAttachments = it }
                Spacer(Modifier.height(8.dp))
                PrimaryButton(
                    text = when {
                        busy && !importing -> "Exporting…"
                        passphrase.isBlank() -> "Export plain backup"
                        else -> "Export encrypted backup"
                    },
                    modifier = Modifier.fillMaxWidth(),
                    enabled = !busy,
                    loading = busy && !importing,
                    onClick = { doExport() },
                )
                Spacer(Modifier.height(8.dp))
                SecondaryButton(
                    if (busy && importing) "Importing…" else "Import backup file",
                    modifier = Modifier.fillMaxWidth(),
                    enabled = !busy,
                ) { importer.launch(arrayOf("application/json", "application/octet-stream", "*/*")) }
                if (passphrase.isBlank()) {
                    Spacer(Modifier.height(8.dp))
                    Row(verticalAlignment = Alignment.Top, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        SvIcon(SvIcons.warning, null, Modifier.size(16.dp), tint = Amber)
                        Text(
                            "No passphrase set: the backup will be unencrypted.",
                            style = MaterialTheme.typography.labelSmall,
                            color = Amber,
                        )
                    }
                }
            }

            Spacer(Modifier.height(10.dp))
            CollapsibleCard(
                title = "Large backups & safe cancellation",
                subtitle = "Streamed files, rollback, legacy compatibility",
                icon = SvIcons.info,
                iconTint = Cyan,
                initiallyExpanded = false,
            ) {
                Text(
                    "Exports write to a temporary file and rename atomically; imports stage attachment bytes in encrypted chunks and roll back both database rows and files on error, checksum mismatch or cancellation. Memory use stays bounded per chunk. Older JSON-string backups are still accepted. Cancelling an export deletes its temporary file.",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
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
                    "Existing records are preserved. Newer unlocked edits merge, older changes are skipped, conflicts are reported, and locked memories are never overwritten.",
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
