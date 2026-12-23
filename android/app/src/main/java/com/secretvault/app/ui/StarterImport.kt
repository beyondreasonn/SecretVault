package com.secretvault.app.ui

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import com.secretvault.app.data.VaultRepository
import com.secretvault.app.data.arr
import com.secretvault.app.data.objects
import com.secretvault.app.data.str
import kotlinx.coroutines.launch
import org.json.JSONObject

/**
 * Reusable flow for screen 3 (Knowledge vault) and screen 14 (Synchronization):
 * pick a ZIP, inspect + verify in Rust before any write, show a content preview,
 * then import atomically in Rust. Identical existing notes are skipped, never
 * overwritten; imported notes are immediately visible/editable in the browser.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun StarterImportPanel(
    repo: VaultRepository,
    onImported: () -> Unit,
    onOpenBrowser: () -> Unit,
) {
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    var staging by remember { mutableStateOf<VaultRepository.StarterStaging?>(null) }
    var preview by remember { mutableStateOf<JSONObject?>(null) }
    var summary by remember { mutableStateOf<JSONObject?>(null) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var info by remember { mutableStateOf<String?>(null) }

    fun replaceStaging(next: VaultRepository.StarterStaging?) {
        staging?.tempFile?.delete()
        staging = next
        preview = next?.preview
        summary = null
    }

    fun stage(uri: android.net.Uri) {
        scope.launch {
            busy = true; error = null; info = null; summary = null
            try {
                replaceStaging(repo.stageStarter(uri))
            } catch (e: Exception) {
                error = e.message ?: "Could not validate starter ZIP"
            } finally { busy = false }
        }
    }

    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) stage(uri)
    }

    GlassCard(accent = Amber) {
        Row(modifier = Modifier.fillMaxWidth()) {
            Column(Modifier.weight(1f)) {
                Text("Starter Vault", style = MaterialTheme.typography.titleLarge)
                Text(
                    "An organized fictional Second Brain with 11 categories and 12 templates. The ZIP is verified before extraction; unsuitable entries are rejected.",
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            Pill("v1.0.0", Amber)
        }
        Spacer(Modifier.height(10.dp))
        ErrorBanner(error) { error = null }
        if (info != null) {
            Text(info!!, style = MaterialTheme.typography.bodyMedium, color = Mint)
            Spacer(Modifier.height(6.dp))
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
            PrimaryButton("Choose starter ZIP", Modifier.weight(1f), enabled = !busy, loading = busy) {
                error = null
                picker.launch(arrayOf("application/zip", "application/octet-stream", "*/*"))
            }
            SecondaryButton("Use bundled copy", Modifier.weight(1f), enabled = !busy) {
                scope.launch {
                    busy = true; error = null; info = null
                    try {
                        replaceStaging(repo.stageBundledStarter())
                    } catch (e: Exception) {
                        error = e.message ?: "Bundled starter unavailable"
                    } finally { busy = false }
                }
            }
        }
        Spacer(Modifier.height(4.dp))
        Text(
            "Preview happens in Rust. Path traversal, duplicate entries, symlinks, oversized/compressed bombs, unsupported files and checksum mismatches are rejected before import.",
            style = MaterialTheme.typography.labelMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }

    val p = preview
    if (p != null) {
        Spacer(Modifier.height(10.dp))
        GlassCard(accent = Mint) {
            Text(p.str("title", "Starter Vault"), style = MaterialTheme.typography.titleLarge)
            Text(p.str("description"), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            Spacer(Modifier.height(8.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Pill("v${p.str("version")}", Violet)
                Pill("${p.optInt("file_count")} files", Cyan)
                Pill(formatBytes(p.optLong("total_bytes")), VioletBright)
                if (p.optBoolean("manifest_verified")) Pill("manifest OK", Mint)
                if (p.optBoolean("checksum_verified")) Pill("checksums OK", Mint)
            }
            Spacer(Modifier.height(8.dp))
            Text("Categories", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
            Spacer(Modifier.height(4.dp))
            FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                p.arr("categories").objects().forEach { c -> Pill("${c.str("name")} · ${c.optInt("count")}", VioletBright) }
            }
            Spacer(Modifier.height(8.dp))
            Text("Templates (${p.arr("templates").length()})", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
            Spacer(Modifier.height(4.dp))
            Text(p.arr("templates").let { a -> (0 until a.length()).mapNotNull { a.optString(it).ifBlank { null } }.joinToString(" · ") }, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            Spacer(Modifier.height(8.dp))
            Text("Preview (${p.arr("files").length()} files)", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
            Spacer(Modifier.height(4.dp))
            p.arr("files").objects().take(14).forEach { f ->
                Row(modifier = Modifier.fillMaxWidth().padding(vertical = 2.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text("${f.str("folder")}/", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    Text(f.str("title"), style = MaterialTheme.typography.bodySmall, modifier = Modifier.weight(1f))
                    if (f.optBoolean("template")) Pill("template", Amber)
                }
            }
            if (p.arr("files").length() > 14) {
                Text("+ ${p.arr("files").length() - 14} more files", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            val warnings = p.arr("warnings")
            if (warnings.length() > 0) {
                Spacer(Modifier.height(6.dp))
                Text(warnings.toString(), style = MaterialTheme.typography.bodySmall, color = Amber)
            }
            Spacer(Modifier.height(10.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                PrimaryButton("Import ${p.optInt("file_count")} notes", Modifier.weight(1f), enabled = !busy, loading = busy) {
                    val current = staging ?: return@PrimaryButton
                    scope.launch {
                        busy = true; error = null
                        try {
                            val result = repo.importStarter(current)
                            summary = result
                            staging = null
                            preview = null
                            onImported()
                        } catch (e: Exception) {
                            error = e.message ?: "Import failed — nothing was written"
                        } finally { busy = false }
                    }
                }
                SecondaryButton("Cancel", Modifier.weight(1f), enabled = !busy) {
                    replaceStaging(null)
                    error = null
                }
            }
            Spacer(Modifier.height(4.dp))
            Text("Import is a single SQLite transaction. Existing identical notes are skipped; nothing already in your vault is overwritten.", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }

    val s = summary
    if (s != null) {
        Spacer(Modifier.height(10.dp))
        GlassCard(accent = Mint) {
            Text("Starter vault imported", style = MaterialTheme.typography.titleLarge, color = Mint)
            Spacer(Modifier.height(4.dp))
            Text(
                "${s.optInt("imported")} notes imported, ${s.optInt("skipped_duplicates")} identical duplicate(s) skipped, ${s.optInt("total_files")} files validated.",
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Spacer(Modifier.height(8.dp))
            FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                s.arr("categories").objects().forEach { c -> Pill("${c.str("name")} · ${c.optInt("count")}", VioletBright) }
            }
            Spacer(Modifier.height(10.dp))
            PrimaryButton("Open in Memory browser", Modifier.fillMaxWidth(), onClick = onOpenBrowser)
        }
    }
}
