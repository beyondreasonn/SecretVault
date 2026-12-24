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
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextAlign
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

private val FILTER_LAYERS = listOf("all", "raw", "processed", "long_term", "decision")
private const val MEMORY_PAGE_SIZE = 100

/** Screen 4 of 17: Memories. Calm filterable list of encrypted records. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun MemoriesScreen(
    repo: VaultRepository,
    onOpenMemory: (String) -> Unit,
    onGoCapture: () -> Unit,
    initialFolder: String = "",
    onBack: (() -> Unit)? = null,
) {
    val scope = rememberCoroutineScope()
    val runner = remember { ActionRunner(scope) }
    val moreRunner = remember { ActionRunner(scope) }
    var layer by remember { mutableStateOf("all") }
    var folder by remember { mutableStateOf(initialFolder) }
    var queryText by remember { mutableStateOf("") }
    var showFilters by remember { mutableStateOf(initialFolder.isNotBlank()) }
    var loading by remember { mutableStateOf(true) }
    var loadingMore by remember { mutableStateOf(false) }
    var hasMore by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var items by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    var activeFilter by remember { mutableStateOf<JSONObject?>(null) }

    fun load() {
        moreRunner.cancel()
        loadingMore = false
        runner.run({ loading = it }, { error = it }) {
            val filter = JSONObject()
            if (layer != "all") filter.put("layer", layer)
            if (folder.isNotBlank()) filter.put("folder", folder.trim())
            if (queryText.isNotBlank()) filter.put("query", queryText.trim())
            activeFilter = filter
            val page = repo.callArray(
                "memories.list",
                JSONObject(filter.toString()).put("limit", MEMORY_PAGE_SIZE).put("offset", 0),
            ).objects()
            items = page
            hasMore = page.size >= MEMORY_PAGE_SIZE
        }
    }

    fun loadMore() {
        val filter = activeFilter ?: return
        if (loading || loadingMore || !hasMore) return
        moreRunner.run({ loadingMore = it }, { error = it }) {
            val page = repo.callArray(
                "memories.list",
                JSONObject(filter.toString()).put("limit", MEMORY_PAGE_SIZE).put("offset", items.size),
            ).objects()
            if (page.isEmpty()) {
                hasMore = false
            } else {
                items = items + page
                hasMore = page.size >= MEMORY_PAGE_SIZE
            }
        }
    }
    var appliedFolder by remember { mutableStateOf(initialFolder) }
    LaunchedEffect(layer, initialFolder) {
        if (appliedFolder != initialFolder) {
            appliedFolder = initialFolder
            folder = initialFolder
            if (initialFolder.isNotBlank()) showFilters = true
        }
        load()
    }

    SvScaffold(
        title = "Memories",
        subtitle = "${items.size} loaded${if (hasMore) " · more available" else ""}${if (folder.isNotBlank()) " · ${privateText(folder)}" else ""}",
        onBack = onBack,
        actions = {
            SvGlassIconButton(icon = SvIcons.note_add, contentDescription = "Capture memory", onClick = onGoCapture)
        },
    ) { padding ->
        Column(modifier = Modifier.fillMaxSize().padding(padding).padding(horizontal = 16.dp)) {
            SvSearchField(
                value = queryText,
                onValueChange = { queryText = it },
                placeholder = "Filter this list",
                onSearch = { load() },
                visualTransformation = if (privacyHidden()) PasswordVisualTransformation() else VisualTransformation.None,
            )
            Spacer(Modifier.height(8.dp))
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                FILTER_LAYERS.forEach { l ->
                    SvFilterChip(
                        text = if (l == "all") "All" else l.replace('_', ' ').replaceFirstChar { it.uppercase() },
                        selected = layer == l,
                        color = layerColor(l),
                        onClick = { layer = l },
                    )
                }
            }
            Spacer(Modifier.height(8.dp))
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                SvFilterChip(
                    text = if (folder.isBlank()) "All folders" else "Folder · ${privateText(folder).take(18)}",
                    selected = showFilters || folder.isNotBlank(),
                    color = Cyan,
                    onClick = { showFilters = !showFilters },
                )
                Spacer(Modifier.weight(1f))
                SmallActionLabel("Refresh", color = VioletBright) { load() }
            }
            if (showFilters) {
                Spacer(Modifier.height(8.dp))
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    val mask = if (privacyHidden()) PasswordVisualTransformation() else VisualTransformation.None
                    SvTextField(folder, { folder = it }, "Folder path", modifier = Modifier.weight(1f), visualTransformation = mask)
                    SecondaryButton("Apply", onClick = { load() })
                }
            }
            Spacer(Modifier.height(8.dp))
            ErrorBanner(error) { error = null }
            if (loading && items.isEmpty()) {
                SkeletonList(4)
                LoadingRow("Decrypting memories…")
            } else if (items.isEmpty()) {
                EmptyState(
                    title = "Nothing here yet",
                    detail = "Capture a note or adjust the filters above.",
                    icon = SvIcons.notes,
                    action = {
                        PrimaryButton("Capture memory", onClick = onGoCapture)
                    },
                )
            } else {
                LazyColumn(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    items(items, key = { it.str("id") }) { m ->
                        MemoryCard(m, onClick = { onOpenMemory(m.str("id")) })
                    }
                    if (hasMore) {
                        item {
                            LoadMoreButton("Load more memories", items.size, loadingMore) { loadMore() }
                        }
                    }
                    item { Spacer(Modifier.height(20.dp)) }
                }
            }
        }
    }
}

/** Screen 5 of 17: Memory details. Read, edit, lock, attach, inspect history. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun MemoryDetailScreen(repo: VaultRepository, memoryId: String, onBack: () -> Unit, onDeleted: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val runner = remember { ActionRunner(scope) }
    val settings = LocalAppSettings.current
    var loading by remember { mutableStateOf(true) }
    var error by remember { mutableStateOf<String?>(null) }
    var detail by remember { mutableStateOf<JSONObject?>(null) }
    var editing by remember { mutableStateOf(false) }
    var editTitle by remember { mutableStateOf("") }
    var editContent by remember { mutableStateOf("") }
    var editTags by remember { mutableStateOf("") }
    var editFolder by remember { mutableStateOf("") }
    var showDelete by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    var attachmentProgress by remember { mutableStateOf<OperationProgress?>(null) }
    var attachmentOpId by remember { mutableStateOf<String?>(null) }
    var attachmentCancelling by remember { mutableStateOf(false) }

    fun cancelAttachment() {
        if (attachmentCancelling) return
        attachmentCancelling = true
        attachmentOpId?.let { id ->
            scope.launch { runCatching { repo.cancelOperation(id) } }
        }
    }

    fun load() {
        runner.run({ loading = it }, { error = it }) {
            detail = repo.call("memories.get", JSONObject().put("id", memoryId))
        }
    }
    LaunchedEffect(memoryId) { load() }

    val attachLauncher = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null && !busy) {
            val opId = repo.newOperationId("attachment_add")
            attachmentOpId = opId
            attachmentProgress = null
            attachmentCancelling = false
            runner.run(
                { busy = it },
                { err ->
                    error = err
                    attachmentProgress = null
                    attachmentOpId = null
                    attachmentCancelling = false
                },
            ) {
                try {
                    repo.importUriAsAttachment(memoryId, uri, opId) { p -> attachmentProgress = p }
                    load()
                } catch (e: ApiException) {
                    if (e.code == "cancelled") {
                        error = "Attachment import cancelled. Nothing was added."
                    } else {
                        throw e
                    }
                } finally {
                    attachmentProgress = null
                    attachmentOpId = null
                    attachmentCancelling = false
                }
            }
        }
    }

    SvScaffold(
        title = "Memory",
        subtitle = "Decrypted locally",
        onBack = onBack,
        actions = {
            val d = detail
            if (d != null) {
                SvGlassIconButton(
                    icon = if (editing) SvIcons.close else SvIcons.edit,
                    contentDescription = if (editing) "Close edit" else "Edit",
                    onClick = {
                        if (!editing) {
                            editTitle = d.str("title")
                            editContent = d.str("content")
                            editTags = d.arr("tags").let { a ->
                                (0 until a.length()).mapNotNull { a.optString(it).ifBlank { null } }.joinToString(", ")
                            }
                            editFolder = d.str("folder")
                        }
                        editing = !editing
                    },
                )
            }
        },
    ) { padding ->
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding)
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 16.dp),
        ) {
            ErrorBanner(error) { error = null }
            if (loading && detail == null) {
                SkeletonList(4)
                LoadingRow("Decrypting memory…")
            }
            val d = detail
            if (d != null) {
                val layer = d.str("layer", "raw")
                val kind = d.str("kind", "note")
                GlassCard(accent = layerColor(layer), padding = 16.dp) {
                    Row(verticalAlignment = Alignment.Top, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        IconTile(icon = kindIcon(kind), tint = kindColor(kind), size = 48.dp, iconSize = 24.dp, corner = 15.dp)
                        Column(Modifier.weight(1f)) {
                            if (!editing) {
                                Text(privateTextOr(d.str("title"), "Untitled"), style = MaterialTheme.typography.headlineSmall)
                            } else {
                                Text("Editing memory", style = MaterialTheme.typography.headlineSmall)
                            }
                            Spacer(Modifier.height(4.dp))
                            FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(5.dp)) {
                                Pill(layer.replace('_', ' '), layerColor(layer))
                                Pill(d.str("status", "active").replace('_', ' '), if (d.str("status") == "needs_review") Amber else Mint)
                                if (d.optBoolean("locked")) Pill("locked from AI", Amber)
                                if (d.optBoolean("pinned")) Pill("pinned", VioletBright)
                                if (d.str("sensitivity", "normal") != "normal") Pill(d.str("sensitivity"), Rose)
                            }
                            if (d.str("folder").isNotBlank()) {
                                Spacer(Modifier.height(6.dp))
                                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                                    SvIcon(SvIcons.folder, null, Modifier.size(14.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                                    Text(
                                        privateText(d.str("folder")),
                                        style = MaterialTheme.typography.labelMedium,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                }
                            }
                        }
                    }
                    val tags = d.arr("tags")
                    val entities = d.arr("entities")
                    if (tags.length() > 0 || entities.length() > 0) {
                        Spacer(Modifier.height(10.dp))
                        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                            for (i in 0 until minOf(tags.length(), 8)) Pill(privateText(tags.optString(i)), Cyan)
                            for (i in 0 until minOf(entities.length(), 6)) Pill(privateText(entities.optString(i)), Mint)
                        }
                    }
                }
                Spacer(Modifier.height(10.dp))

                if (!editing) {
                    if (d.str("summary").isNotBlank()) {
                        GlassCard(accent = VioletBright, padding = 14.dp) {
                            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                                SvIcon(SvIcons.sparkle, null, Modifier.size(15.dp), tint = VioletBright)
                                Text("Summary", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            }
                            Spacer(Modifier.height(5.dp))
                            SelectionContainer {
                                Text(privateText(d.str("summary")), style = MaterialTheme.typography.bodyLarge)
                            }
                        }
                        Spacer(Modifier.height(10.dp))
                    }
                    GlassCard(padding = 16.dp) {
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            SvIcon(SvIcons.notes, null, Modifier.size(15.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                            Text("Content", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                        Spacer(Modifier.height(7.dp))
                        SelectionContainer {
                            Text(
                                if (privacyHidden()) "••••••••••••••••••••••••••••••••"
                                else d.str("content").ifBlank { "(no text content — see attachments)" },
                                style = MaterialTheme.typography.bodyLarge,
                            )
                        }
                    }
                } else {
                    GlassCard(accent = Violet, padding = 14.dp) {
                        val mask = if (privacyHidden()) PasswordVisualTransformation() else VisualTransformation.None
                        SvTextField(editTitle, { editTitle = it }, "Title", visualTransformation = mask)
                        Spacer(Modifier.height(8.dp))
                        SvTextField(editContent, { editContent = it }, "Content", singleLine = false, minLines = 6, maxLines = 16, visualTransformation = mask)
                        Spacer(Modifier.height(8.dp))
                        SvTextField(editTags, { editTags = it }, "Tags, comma separated", visualTransformation = mask)
                        Spacer(Modifier.height(8.dp))
                        SvTextField(editFolder, { editFolder = it }, "Folder path", visualTransformation = mask)
                        Spacer(Modifier.height(10.dp))
                        PrimaryButton("Save changes", modifier = Modifier.fillMaxWidth(), loading = busy, onClick = {
                            runner.run({ busy = it }, { error = it }) {
                                val patch = JSONObject()
                                    .put("title", editTitle)
                                    .put("content", editContent)
                                    .put("tags", org.json.JSONArray(editTags.split(',').map { it.trim() }.filter { it.isNotEmpty() }))
                                    .put("folder", editFolder.trim())
                                    .put("change_reason", "mobile edit")
                                repo.call("memories.update", JSONObject().put("id", memoryId).put("patch", patch))
                                editing = false
                                if (settings.hapticsEnabled) haptic(context, 2)
                                load()
                            }
                        })
                    }
                }
                Spacer(Modifier.height(10.dp))

                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                    SecondaryButton(
                        text = if (d.optBoolean("locked")) "Unlock from AI" else "Lock from AI",
                        modifier = Modifier.weight(1f),
                        onClick = {
                            runner.run({ busy = it }, { error = it }) {
                                repo.call("memories.lock", JSONObject().put("id", memoryId).put("locked", !d.optBoolean("locked")))
                                load()
                            }
                        },
                    )
                    SecondaryButton(
                        text = if (d.str("status") == "confirmed") "Needs review" else "Confirm",
                        modifier = Modifier.weight(1f),
                        onClick = {
                            runner.run({ busy = it }, { error = it }) {
                                val patch = JSONObject().put("status", if (d.str("status") == "confirmed") "needs_review" else "confirmed")
                                repo.call("memories.update", JSONObject().put("id", memoryId).put("patch", patch))
                                load()
                            }
                        },
                    )
                }
                Spacer(Modifier.height(8.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                    SecondaryButton("Attach file", modifier = Modifier.weight(1f), enabled = !busy, onClick = { attachLauncher.launch(arrayOf("*/*")) })
                    SecondaryButton("Process again", modifier = Modifier.weight(1f), enabled = !busy, onClick = {
                        runner.run({ busy = it }, { error = it }) {
                            repo.call("memories.process", JSONObject().put("id", memoryId))
                            load()
                        }
                    })
                }
                if (attachmentProgress != null) {
                    Spacer(Modifier.height(8.dp))
                    OperationProgressCard(
                        progress = attachmentProgress,
                        title = "Encrypting attachment",
                        onCancel = { cancelAttachment() },
                        cancelling = attachmentCancelling,
                    )
                }
                Spacer(Modifier.height(8.dp))
                SecondaryButton("Delete memory", modifier = Modifier.fillMaxWidth(), onClick = { showDelete = true })
                Spacer(Modifier.height(8.dp))

                val attachments = d.arr("attachments").objects()
                if (attachments.isNotEmpty()) {
                    CollapsibleCard(
                        title = "Attachments (${attachments.size})",
                        subtitle = "Encrypted files stored on this phone",
                        icon = SvIcons.attach,
                        iconTint = Cyan,
                        accent = Cyan,
                        initiallyExpanded = false,
                    ) {
                        attachments.forEach { att ->
                            GlassCard(accent = Cyan, padding = 12.dp) {
                                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                                    IconTile(icon = SvIcons.document, tint = TileCyan, size = 38.dp, iconSize = 18.dp, corner = 12.dp)
                                    Column(Modifier.weight(1f)) {
                                        Text(privateTextOr(att.str("filename"), "attachment"), style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                        Text(
                                            "${att.str("mime")} · ${formatBytes(att.optLong("size"))}",
                                            style = MaterialTheme.typography.labelSmall,
                                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
                                        )
                                    }
                                }
                                Spacer(Modifier.height(8.dp))
                                SecondaryButton("Decrypt & open", modifier = Modifier.fillMaxWidth(), enabled = !busy, onClick = {
                                    val opId = repo.newOperationId("attachment_export")
                                    attachmentOpId = opId
                                    attachmentProgress = null
                                    attachmentCancelling = false
                                    runner.run(
                                        { busy = it },
                                        { err ->
                                            error = err
                                            attachmentProgress = null
                                            attachmentOpId = null
                                            attachmentCancelling = false
                                        },
                                    ) {
                                        try {
                                            val file = repo.exportAttachment(att.str("id"), att.str("filename"), opId) { p ->
                                                attachmentProgress = p
                                            }
                                            val uri = FileProvider.getUriForFile(context, "com.secretvault.app.fileprovider", file)
                                            val intent = Intent(Intent.ACTION_VIEW).apply {
                                                setDataAndType(uri, att.str("mime", "application/octet-stream"))
                                                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                                            }
                                            context.startActivity(Intent.createChooser(intent, "Open decrypted attachment"))
                                        } catch (e: ApiException) {
                                            if (e.code == "cancelled") {
                                                error = "Attachment export cancelled."
                                            } else {
                                                throw e
                                            }
                                        } finally {
                                            attachmentProgress = null
                                            attachmentOpId = null
                                            attachmentCancelling = false
                                        }
                                    }
                                })
                            }
                            Spacer(Modifier.height(8.dp))
                        }
                    }
                    Spacer(Modifier.height(8.dp))
                }

                val rels = d.arr("relationships").objects()
                CollapsibleCard(
                    title = "Relationships (${rels.size})",
                    subtitle = if (rels.isEmpty()) "No links yet" else "Inferred and confirmed links",
                    icon = SvIcons.graph,
                    iconTint = Violet,
                    accent = if (rels.isEmpty()) null else Violet,
                    initiallyExpanded = false,
                ) {
                    if (rels.isEmpty()) {
                        Text(
                            "No relationships yet.",
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    rels.forEach { rel ->
                        val confirmed = rel.optBoolean("confirmed")
                        GlassCard(accent = if (confirmed) Mint else Amber, padding = 12.dp) {
                            FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(5.dp)) {
                                Pill(rel.str("relation").replace('_', ' '), if (confirmed) Mint else Amber)
                                Pill(if (confirmed) "confirmed" else "inferred", if (confirmed) Mint else Amber)
                                Pill("%.2f".format(rel.optDouble("confidence")), Violet)
                            }
                            Spacer(Modifier.height(6.dp))
                            val other = if (rel.str("from_id") == memoryId) rel.str("to_label") else rel.str("from_label")
                            Text(privateText(other.ifBlank { rel.str("to_id") }), style = MaterialTheme.typography.titleMedium)
                            if (rel.str("evidence").isNotBlank()) {
                                Text(
                                    privateText(rel.str("evidence")),
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                        }
                        Spacer(Modifier.height(8.dp))
                    }
                }
                Spacer(Modifier.height(8.dp))

                val versions = d.arr("versions").objects()
                CollapsibleCard(
                    title = "History (${versions.size})",
                    subtitle = "Earlier revisions and restore",
                    icon = SvIcons.history,
                    iconTint = Amber,
                    initiallyExpanded = false,
                ) {
                    if (versions.isEmpty()) {
                        Text(
                            "No earlier revisions.",
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    versions.forEach { v ->
                        GlassCard(padding = 12.dp) {
                            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                IconTile(icon = SvIcons.timeline, tint = TileYellow, size = 34.dp, iconSize = 17.dp, corner = 11.dp)
                                Column(Modifier.weight(1f)) {
                                    Text("Rev ${v.optInt("revision")} · ${privateText(v.str("change_reason", "update"))}", style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                    Text(
                                        "${v.str("changed_by")} · ${relativeTime(v.optLong("created_at"))}",
                                        style = MaterialTheme.typography.labelSmall,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    )
                                    if (v.str("summary").isNotBlank()) {
                                        Text(
                                            privateText(v.str("summary").take(120)),
                                            style = MaterialTheme.typography.bodySmall,
                                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                                            maxLines = 2,
                                        )
                                    }
                                }
                                SmallActionLabel("Restore", color = VioletBright) {
                                    runner.run({ busy = it }, { error = it }) {
                                        repo.call("memories.restore_version", JSONObject().put("memory_id", memoryId).put("version_id", v.optLong("id")))
                                        load()
                                    }
                                }
                            }
                        }
                        Spacer(Modifier.height(8.dp))
                    }
                }
                Spacer(Modifier.height(8.dp))

                CollapsibleCard(
                    title = "Provenance",
                    subtitle = "Source, timestamps and confidence",
                    icon = SvIcons.info,
                    iconTint = VioletBright,
                    initiallyExpanded = false,
                ) {
                    MetaRow("Source type", d.str("source_type"))
                    MetaRow("Source ref", privateTextOr(d.str("source_ref"), "—"))
                    MetaRow("Project", privateTextOr(d.str("project_name"), "—"))
                    MetaRow("Created", relativeTime(d.optLong("created_at")))
                    MetaRow("Updated", relativeTime(d.optLong("updated_at")))
                    MetaRow("Importance", "%.2f".format(d.optDouble("importance")))
                    MetaRow("Confidence", "%.2f".format(d.optDouble("confidence")))
                    MetaRow("Revision", d.optInt("revision").toString())
                    if (d.arr("duplicate_ids").length() > 0) {
                        MetaRow("Duplicates", "${d.arr("duplicate_ids").length()} possible")
                    }
                }
                Spacer(Modifier.height(24.dp))
            }
        }
    }

    if (showDelete) {
        ConfirmDialog(
            title = "Delete this memory?",
            message = "It is removed locally. Locked memories cannot be deleted by AI clients.",
            confirmLabel = "Delete",
            destructive = true,
            onConfirm = {
                showDelete = false
                runner.run({ busy = it }, { error = it }) {
                    repo.call("memories.delete", JSONObject().put("id", memoryId))
                    onDeleted()
                }
            },
            onDismiss = { showDelete = false },
        )
    }
}
