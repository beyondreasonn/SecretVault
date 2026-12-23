package com.secretvault.app.ui

import android.content.Intent
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.selection.SelectionContainer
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
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.core.content.FileProvider
import com.secretvault.app.data.VaultRepository
import com.secretvault.app.data.arr
import com.secretvault.app.data.objects
import com.secretvault.app.data.str
import kotlinx.coroutines.launch
import org.json.JSONObject

private val DOCUMENT_KINDS = setOf("document", "pdf", "image", "screenshot", "audio", "voice", "url")

/** Screen 10 of 17: Document viewer. Lists imported material and displays a memory/document with attachments. */
@Composable
fun DocumentViewerScreen(
    repo: VaultRepository,
    memoryId: String?,
    onBack: () -> Unit,
    onOpenDocument: (String) -> Unit,
    onOpenMemory: (String) -> Unit,
) {
    if (memoryId.isNullOrBlank()) {
        DocumentLibrary(repo, onBack = onBack, onOpenDocument = onOpenDocument)
    } else {
        DocumentDetail(repo, memoryId, onBack = onBack, onOpenMemory = onOpenMemory)
    }
}

@Composable
private fun DocumentLibrary(repo: VaultRepository, onBack: () -> Unit, onOpenDocument: (String) -> Unit) {
    val scope = rememberCoroutineScope()
    val runner = remember { ActionRunner(scope) }
    var loading by remember { mutableStateOf(true) }
    var error by remember { mutableStateOf<String?>(null) }
    var docs by remember { mutableStateOf<List<JSONObject>>(emptyList()) }

    LaunchedEffect(Unit) {
        runner.run({ loading = it }, { error = it }) {
            val all = repo.callArray("memories.list", JSONObject().put("limit", 500)).objects()
            docs = all.filter {
                it.str("kind") in DOCUMENT_KINDS || it.str("source_type") == "import" ||
                    it.str("source_type") == "starter" || it.optInt("attachment_count") > 0
            }.sortedByDescending { it.optLong("updated_at") }
        }
    }
    SvScaffold(title = "Document viewer", subtitle = "Read imported notes, files and references", onBack = onBack) { padding ->
        Column(Modifier.fillMaxSize().padding(padding).padding(horizontal = 16.dp)) {
            ErrorBanner(error) { error = null }
            GlassCard(accent = Cyan) {
                Text("A local reading view", style = MaterialTheme.typography.titleMedium)
                Text(
                    "Open Markdown notes, imported documents, URLs and attachments. Attachment bytes are encrypted at rest and can be exported to another app with your explicit action.",
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            Spacer(Modifier.height(10.dp))
            if (loading && docs.isEmpty()) {
                SkeletonList(4); LoadingRow("Indexing documents…")
            } else if (docs.isEmpty()) {
                EmptyState("No documents yet", "Import a file from Memory details or import the Starter Vault to read sample notes.")
            } else {
                androidx.compose.foundation.lazy.LazyColumn(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    items(docs, key = { it.str("id") }) { d ->
                        GlassCard(onClick = { onOpenDocument(d.str("id")) }, accent = if (d.optInt("attachment_count") > 0) Cyan else Violet) {
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                Column(Modifier.weight(1f)) {
                                    Text(d.str("title"), style = MaterialTheme.typography.titleMedium, maxLines = 2)
                                    Text(d.str("summary"), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 2)
                                }
                                Column(horizontalAlignment = Alignment.End) {
                                    Pill(d.str("kind", "note"), Violet)
                                    if (d.optInt("attachment_count") > 0) {
                                        Spacer(Modifier.height(4.dp))
                                        Pill("${d.optInt("attachment_count")} file", Cyan)
                                    }
                                }
                            }
                            if (d.str("folder").isNotBlank()) {
                                Spacer(Modifier.height(4.dp))
                                Text(d.str("folder"), style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            }
                        }
                    }
                    item { Spacer(Modifier.height(20.dp)) }
                }
            }
        }
    }
}

@Composable
private fun DocumentDetail(repo: VaultRepository, memoryId: String, onBack: () -> Unit, onOpenMemory: (String) -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val runner = remember { ActionRunner(scope) }
    var loading by remember { mutableStateOf(true) }
    var error by remember { mutableStateOf<String?>(null) }
    var detail by remember { mutableStateOf<JSONObject?>(null) }
    var info by remember { mutableStateOf<String?>(null) }

    fun load() {
        runner.run({ loading = it }, { error = it }) {
            detail = repo.call("memories.get", JSONObject().put("id", memoryId))
        }
    }
    LaunchedEffect(memoryId) { load() }

    SvScaffold(
        title = "Document viewer",
        subtitle = detail?.str("title")?.take(40) ?: "Loading",
        onBack = onBack,
        actions = {
            if (detail != null) {
                androidx.compose.material3.TextButton(onClick = { onOpenMemory(memoryId) }) { Text("Edit") }
            }
        },
    ) { padding ->
        Column(
            Modifier.fillMaxSize().padding(padding).verticalScroll(rememberScrollState()).padding(horizontal = 16.dp),
        ) {
            ErrorBanner(error) { error = null }
            if (info != null) {
                Text(info!!, style = MaterialTheme.typography.bodyMedium, color = Mint)
                Spacer(Modifier.height(6.dp))
            }
            if (loading && detail == null) {
                SkeletonList(4); LoadingRow("Decrypting document…")
            }
            val d = detail
            if (d != null) {
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Pill(d.str("kind"), Violet)
                    Pill(d.str("layer").replace('_', ' '), layerColor(d.str("layer")))
                    if (d.str("folder").isNotBlank()) Pill(d.str("folder"), Cyan)
                    if (d.optBoolean("locked")) Pill("locked", Amber)
                }
                Spacer(Modifier.height(10.dp))
                Text(d.str("title"), style = MaterialTheme.typography.headlineSmall)
                Spacer(Modifier.height(8.dp))
                GlassCard {
                    SelectionContainer {
                        Text(
                            d.str("content").ifBlank { "This document has no extracted text. See its attachments below." },
                            style = MaterialTheme.typography.bodyLarge,
                        )
                    }
                }
                val attachments = d.arr("attachments").objects()
                if (attachments.isNotEmpty()) {
                    SectionTitle("Attachments (${attachments.size})")
                    attachments.forEach { a ->
                        GlassCard(accent = Cyan) {
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                Column(Modifier.weight(1f)) {
                                    Text(a.str("filename", "attachment"), style = MaterialTheme.typography.titleMedium)
                                    Text(
                                        "${a.str("mime", "application/octet-stream")} · ${formatBytes(a.optLong("size"))}",
                                        style = MaterialTheme.typography.labelMedium,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    )
                                }
                                SecondaryButton("Export") {
                                    scope.launch {
                                        try {
                                            val file = repo.exportAttachment(a.str("id"), a.str("filename", "attachment"))
                                            val uri = FileProvider.getUriForFile(context, "com.secretvault.app.fileprovider", file)
                                            val send = Intent(Intent.ACTION_SEND).apply {
                                                type = a.str("mime", "application/octet-stream")
                                                putExtra(Intent.EXTRA_STREAM, uri)
                                                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                                            }
                                            context.startActivity(Intent.createChooser(send, "Open or share attachment"))
                                        } catch (e: Exception) {
                                            error = e.message ?: "Export failed"
                                        }
                                    }
                                }
                            }
                        }
                        Spacer(Modifier.height(8.dp))
                    }
                }
                Spacer(Modifier.height(6.dp))
                SecondaryButton("Open editable memory details", modifier = Modifier.fillMaxWidth()) { onOpenMemory(memoryId) }
                Spacer(Modifier.height(20.dp))
            }
        }
    }
}
