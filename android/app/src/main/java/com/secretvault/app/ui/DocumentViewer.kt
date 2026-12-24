package com.secretvault.app.ui

import android.content.Intent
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
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.core.content.FileProvider
import com.secretvault.app.data.ApiException
import com.secretvault.app.data.OperationProgress
import com.secretvault.app.data.VaultRepository
import com.secretvault.app.data.arr
import com.secretvault.app.data.objects
import com.secretvault.app.data.str
import kotlinx.coroutines.launch
import org.json.JSONObject

private val DOCUMENT_KINDS = setOf("document", "pdf", "image", "screenshot", "audio", "voice", "url")
private const val DOCUMENT_PAGE_SIZE = 100

/** Screen 10 of 17: Document viewer. Lists imported material and displays documents. */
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

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun DocumentLibrary(repo: VaultRepository, onBack: () -> Unit, onOpenDocument: (String) -> Unit) {
    val scope = rememberCoroutineScope()
    val runner = remember { ActionRunner(scope) }
    val moreRunner = remember { ActionRunner(scope) }
    var loading by remember { mutableStateOf(true) }
    var loadingMore by remember { mutableStateOf(false) }
    var hasMore by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var docs by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    var filter by remember { mutableStateOf("all") }

    fun load() {
        moreRunner.cancel()
        loadingMore = false
        runner.run({ loading = it }, { error = it }) {
            val page = repo.callArray(
                "documents.list",
                JSONObject().put("limit", DOCUMENT_PAGE_SIZE).put("offset", 0),
            ).objects()
            docs = page
            hasMore = page.size >= DOCUMENT_PAGE_SIZE
        }
    }

    fun loadMore() {
        if (loading || loadingMore || !hasMore) return
        moreRunner.run({ loadingMore = it }, { error = it }) {
            val page = repo.callArray(
                "documents.list",
                JSONObject().put("limit", DOCUMENT_PAGE_SIZE).put("offset", docs.size),
            ).objects()
            if (page.isEmpty()) {
                hasMore = false
            } else {
                docs = docs + page
                hasMore = page.size >= DOCUMENT_PAGE_SIZE
            }
        }
    }
    LaunchedEffect(Unit) { load() }

    val visible = docs.filter { d ->
        when (filter) {
            "files" -> d.optInt("attachment_count") > 0
            "docs" -> d.str("kind") in DOCUMENT_KINDS && d.str("kind") != "url"
            "links" -> d.str("kind") == "url"
            else -> true
        }
    }

    SvScaffold(
        title = "Document Viewer",
        subtitle = "${visible.size} shown · ${docs.size} loaded${if (hasMore) "+" else ""}",
        onBack = onBack,
        actions = {
            SvGlassIconButton(icon = SvIcons.refresh, contentDescription = "Refresh documents", onClick = { load() })
        },
    ) { padding ->
        Column(Modifier.fillMaxSize().padding(padding).padding(horizontal = 16.dp)) {
            ErrorBanner(error) { error = null }
            GlassCard(accent = Cyan, padding = 14.dp) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    IconTile(icon = SvIcons.document, tint = TileCyan, size = 44.dp, iconSize = 22.dp, corner = 14.dp)
                    Column(Modifier.weight(1f)) {
                        Text("A local reading view", style = MaterialTheme.typography.titleLarge)
                        Text(
                            "Markdown notes, imports and attachments. Files stay encrypted until you export them.",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
            }
            Spacer(Modifier.height(10.dp))
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                listOf("all" to "All", "docs" to "Documents", "files" to "With files", "links" to "Links").forEach { (key, label) ->
                    SvFilterChip(
                        text = label,
                        selected = filter == key,
                        color = Cyan,
                        onClick = { filter = key },
                    )
                }
            }
            Spacer(Modifier.height(8.dp))
            if (loading && docs.isEmpty()) {
                SkeletonList(4)
                LoadingRow("Indexing documents…")
            } else if (docs.isEmpty()) {
                EmptyState(
                    title = "No documents yet",
                    detail = "Open a memory's details to attach a file, or capture a note from Home.",
                    icon = SvIcons.document,
                )
            } else if (visible.isEmpty()) {
                Column(
                    modifier = Modifier.weight(1f).verticalScroll(rememberScrollState()),
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    EmptyState(
                        title = "Nothing in this filter",
                        detail = "Choose All or another filter to see local documents.",
                        icon = SvIcons.filter,
                    )
                    if (hasMore) {
                        LoadMoreButton("Load more documents", docs.size, loadingMore) { loadMore() }
                    }
                    Spacer(Modifier.height(20.dp))
                }
            } else {
                LazyColumn(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    items(visible, key = { it.str("id") }) { d ->
                        val kind = d.str("kind", "note")
                        val accent = if (d.optInt("attachment_count") > 0) TileBlue else kindColor(kind)
                        GlassCard(onClick = { onOpenDocument(d.str("id")) }, accent = accent, padding = 12.dp) {
                            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                                IconTile(icon = kindIcon(kind), tint = accent, size = 44.dp, iconSize = 22.dp, corner = 14.dp)
                                Column(Modifier.weight(1f)) {
                                    Text(
                                        privateTextOr(d.str("title"), "Untitled"),
                                        style = MaterialTheme.typography.titleMedium,
                                        maxLines = 2,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                    val summary = d.str("summary")
                                    if (summary.isNotBlank()) {
                                        Text(
                                            privateText(summary),
                                            style = MaterialTheme.typography.bodySmall,
                                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                                            maxLines = 2,
                                            overflow = TextOverflow.Ellipsis,
                                        )
                                    }
                                    Spacer(Modifier.height(5.dp))
                                    FlowRow(horizontalArrangement = Arrangement.spacedBy(5.dp), verticalArrangement = Arrangement.spacedBy(5.dp)) {
                                        Pill(kind, Violet)
                                        if (d.optInt("attachment_count") > 0) Pill("${d.optInt("attachment_count")} file", Cyan)
                                        if (d.str("folder").isNotBlank()) Pill(privateText(d.str("folder")), VioletBright)
                                    }
                                    Spacer(Modifier.height(3.dp))
                                    Text(
                                        relativeTime(d.optLong("updated_at")),
                                        style = MaterialTheme.typography.labelSmall,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    )
                                }
                                SvIcon(SvIcons.chevron_right, null, Modifier.size(20.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                            }
                        }
                    }
                    if (hasMore) {
                        item {
                            LoadMoreButton("Load more documents", docs.size, loadingMore) { loadMore() }
                        }
                    }
                    item { Spacer(Modifier.height(20.dp)) }
                }
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun DocumentDetail(repo: VaultRepository, memoryId: String, onBack: () -> Unit, onOpenMemory: (String) -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val runner = remember { ActionRunner(scope) }
    var loading by remember { mutableStateOf(true) }
    var error by remember { mutableStateOf<String?>(null) }
    var detail by remember { mutableStateOf<JSONObject?>(null) }
    var info by remember { mutableStateOf<String?>(null) }
    var attachmentProgress by remember { mutableStateOf<OperationProgress?>(null) }
    var attachmentOpId by remember { mutableStateOf<String?>(null) }
    var attachmentCancelling by remember { mutableStateOf(false) }

    fun load() {
        runner.run({ loading = it }, { error = it }) {
            detail = repo.call("memories.get", JSONObject().put("id", memoryId))
        }
    }
    LaunchedEffect(memoryId) { load() }

    SvScaffold(
        title = "Document Viewer",
        subtitle = if (detail == null) "Loading" else privateTextOr(detail!!.str("title"), "Untitled"),
        onBack = onBack,
        actions = {
            if (detail != null) {
                SvGlassIconButton(
                    icon = SvIcons.edit,
                    contentDescription = "Open editable memory details",
                    onClick = { onOpenMemory(memoryId) },
                )
            }
        },
    ) { padding ->
        Column(
            Modifier.fillMaxSize().padding(padding).verticalScroll(rememberScrollState()).padding(horizontal = 16.dp),
        ) {
            ErrorBanner(error) { error = null }
            if (info != null) {
                GlassCard(accent = Mint, padding = 12.dp) {
                    Text(info!!, style = MaterialTheme.typography.bodyMedium, color = Mint)
                }
                Spacer(Modifier.height(8.dp))
            }
            if (loading && detail == null) {
                SkeletonList(4)
                LoadingRow("Decrypting document…")
            }
            val d = detail
            if (d != null) {
                val kind = d.str("kind", "note")
                val layer = d.str("layer", "raw")
                GlassCard(accent = layerColor(layer), padding = 16.dp) {
                    Row(verticalAlignment = Alignment.Top, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        IconTile(icon = kindIcon(kind), tint = kindColor(kind), size = 48.dp, iconSize = 24.dp, corner = 15.dp)
                        Column(Modifier.weight(1f)) {
                            Text(privateTextOr(d.str("title"), "Untitled"), style = MaterialTheme.typography.headlineSmall)
                            Spacer(Modifier.height(6.dp))
                            FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                                Pill(kind, Violet)
                                Pill(layer.replace('_', ' '), layerColor(layer))
                                if (d.str("folder").isNotBlank()) Pill(privateText(d.str("folder")), Cyan)
                                if (d.optBoolean("locked")) Pill("locked", Amber)
                            }
                        }
                    }
                }
                Spacer(Modifier.height(10.dp))
                GlassCard(padding = 16.dp) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        SvIcon(SvIcons.book, null, Modifier.size(15.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                        Text("Document", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    Spacer(Modifier.height(7.dp))
                    SelectionContainer {
                        Text(
                            if (privacyHidden()) "••••••••••••••••••••••••••••••••"
                            else d.str("content").ifBlank { "This document has no extracted text. See its attachments below." },
                            style = MaterialTheme.typography.bodyLarge,
                        )
                    }
                }
                if (attachmentProgress != null) {
                    OperationProgressCard(
                        progress = attachmentProgress,
                        title = "Exporting encrypted attachment",
                        onCancel = {
                            if (!attachmentCancelling) {
                                attachmentCancelling = true
                                attachmentOpId?.let { id ->
                                    scope.launch { runCatching { repo.cancelOperation(id) } }
                                }
                            }
                        },
                        cancelling = attachmentCancelling,
                    )
                    Spacer(Modifier.height(8.dp))
                }
                val attachments = d.arr("attachments").objects()
                if (attachments.isNotEmpty()) {
                    SectionHeader("Attachments (${attachments.size})")
                    attachments.forEach { a ->
                        GlassCard(accent = Cyan, padding = 12.dp) {
                            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                                IconTile(icon = SvIcons.attach, tint = TileCyan, size = 38.dp, iconSize = 18.dp, corner = 12.dp)
                                Column(Modifier.weight(1f)) {
                                    Text(
                                        privateTextOr(a.str("filename", "attachment"), "attachment"),
                                        style = MaterialTheme.typography.titleMedium,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                    Text(
                                        "${a.str("mime", "application/octet-stream")} · ${formatBytes(a.optLong("size"))}",
                                        style = MaterialTheme.typography.labelSmall,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                }
                                SecondaryButton("Export") {
                                    if (attachmentProgress != null) return@SecondaryButton
                                    val opId = repo.newOperationId("attachment_export")
                                    attachmentOpId = opId
                                    attachmentProgress = null
                                    attachmentCancelling = false
                                    scope.launch {
                                        try {
                                            val file = repo.exportAttachment(a.str("id"), a.str("filename", "attachment"), opId) { p ->
                                                attachmentProgress = p
                                            }
                                            val uri = FileProvider.getUriForFile(context, "com.secretvault.app.fileprovider", file)
                                            val send = Intent(Intent.ACTION_SEND).apply {
                                                type = a.str("mime", "application/octet-stream")
                                                putExtra(Intent.EXTRA_STREAM, uri)
                                                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                                            }
                                            context.startActivity(Intent.createChooser(send, "Open or share attachment"))
                                        } catch (e: ApiException) {
                                            if (e.code == "cancelled") error = "Attachment export cancelled."
                                            else error = e.message ?: "Export failed"
                                        } catch (e: Exception) {
                                            error = e.message ?: "Export failed"
                                        } finally {
                                            attachmentProgress = null
                                            attachmentOpId = null
                                            attachmentCancelling = false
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
