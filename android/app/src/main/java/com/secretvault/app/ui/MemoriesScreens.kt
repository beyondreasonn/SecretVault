package com.secretvault.app.ui

import android.content.Intent
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.core.content.FileProvider
import com.secretvault.app.data.VaultRepository
import com.secretvault.app.data.arr
import com.secretvault.app.data.objects
import com.secretvault.app.data.str
import kotlinx.coroutines.launch
import org.json.JSONObject

private val FILTER_LAYERS = listOf("all", "raw", "processed", "long_term", "decision", "historical_decision", "project_context")

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun MemoriesScreen(
    repo: VaultRepository,
    onOpenMemory: (String) -> Unit,
    onGoCapture: () -> Unit,
    initialFolder: String = "",
) {
    val scope = rememberCoroutineScope()
    val runner = remember { ActionRunner(scope) }
    var layer by remember { mutableStateOf("all") }
    var folder by remember { mutableStateOf(initialFolder) }
    var queryText by remember { mutableStateOf("") }
    var loading by remember { mutableStateOf(true) }
    var error by remember { mutableStateOf<String?>(null) }
    var items by remember { mutableStateOf<List<JSONObject>>(emptyList()) }

    fun load() {
        runner.run({ loading = it }, { error = it }) {
            val args = JSONObject().put("limit", 200)
            if (layer != "all") args.put("layer", layer)
            if (folder.isNotBlank()) args.put("folder", folder.trim())
            if (queryText.isNotBlank()) args.put("query", queryText.trim())
            items = repo.callArray("memories.list", args).objects()
        }
    }
    LaunchedEffect(layer, initialFolder) {
        folder = initialFolder
        load()
    }

    SvScaffold(title = "Memory browser", subtitle = "${items.size} shown${if (folder.isNotBlank()) " · $folder" else ""}") { padding ->
        Column(modifier = Modifier.fillMaxSize().padding(padding).padding(horizontal = 16.dp)) {
            SvTextField(queryText, { queryText = it }, "Filter within list")
            Spacer(Modifier.height(6.dp))
            SvTextField(folder, { folder = it }, "Folder path (empty = all folders)")
            Spacer(Modifier.height(8.dp))
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                listOf("all", "raw", "long_term", "decision", "processed").forEach { l ->
                    SvFilterChip(
                        text = l.replace('_', ' ').replaceFirstChar { it.uppercase() },
                        selected = layer == l,
                        color = layerColor(l),
                        onClick = { layer = l },
                    )
                }
            }
            Spacer(Modifier.height(8.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                PrimaryButton("Capture", Modifier.weight(1f), onClick = onGoCapture)
                SecondaryButton("Apply filter", Modifier.weight(1f), onClick = { load() })
            }
            Spacer(Modifier.height(6.dp))
            ErrorBanner(error) { error = null }
            if (loading && items.isEmpty()) {
                SkeletonList(4)
                LoadingRow("Decrypting memories…")
            } else if (items.isEmpty()) {
                EmptyState("Nothing here yet", "Capture a note or import a document to get started.")
            } else {
                LazyColumn(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    items(items, key = { it.str("id") }) { m ->
                        MemoryCard(m, onClick = { onOpenMemory(m.str("id")) })
                    }
                    item { Spacer(Modifier.height(20.dp)) }
                }
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun MemoryDetailScreen(repo: VaultRepository, memoryId: String, onBack: () -> Unit, onDeleted: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val runner = remember { ActionRunner(scope) }
    val settings = LocalAppSettings.current
    val sound = LocalSound.current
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

    fun load() {
        runner.run({ loading = it }, { error = it }) {
            detail = repo.call("memories.get", JSONObject().put("id", memoryId))
        }
    }
    LaunchedEffect(memoryId) { load() }

    val attachLauncher = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) {
            runner.run({ busy = it }, { error = it }) {
                repo.importUriAsAttachment(memoryId, uri)
                load()
            }
        }
    }

    SvScaffold(
        title = "Memory details",
        subtitle = detail?.str("title")?.take(42)?.ifBlank { "Loading" } ?: "Loading",
        onBack = onBack,
        actions = {
            val d = detail
            if (d != null) {
                TextButton(onClick = {
                    editTitle = d.str("title")
                    editContent = d.str("content")
                    editTags = d.arr("tags").let { a -> (0 until a.length()).mapNotNull { a.optString(it).ifBlank { null } }.joinToString(", ") }
                    editFolder = d.str("folder")
                    editing = !editing
                }) { Text(if (editing) "Close edit" else "Edit") }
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
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp), modifier = Modifier.fillMaxWidth()) {
                    Pill(d.str("layer").replace('_', ' '), layerColor(d.str("layer")))
                    Pill(d.str("kind"), Violet)
                    Pill(d.str("status"), if (d.str("status") == "needs_review") Amber else Mint)
                    if (d.optBoolean("locked")) Pill("locked", Amber)
                    if (d.str("sensitivity") != "normal") Pill(d.str("sensitivity"), Rose)
                }
                if (d.str("folder").isNotBlank()) {
                    Spacer(Modifier.height(6.dp))
                    Text("Folder · ${d.str("folder")}", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                Spacer(Modifier.height(12.dp))
                if (!editing) {
                    Text(d.str("title"), style = MaterialTheme.typography.headlineSmall)
                    Spacer(Modifier.height(10.dp))
                    if (d.str("summary").isNotBlank()) {
                        GlassCard(accent = VioletBright) {
                            Text("Summary", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            Spacer(Modifier.height(4.dp))
                            SelectionContainer {
                                Text(d.str("summary"), style = MaterialTheme.typography.bodyLarge)
                            }
                        }
                        Spacer(Modifier.height(10.dp))
                    }
                    GlassCard {
                        Text("Content", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        Spacer(Modifier.height(6.dp))
                        SelectionContainer {
                            Text(
                                d.str("content").ifBlank { "(no text content — see attachments)" },
                                style = MaterialTheme.typography.bodyLarge,
                            )
                        }
                    }
                } else {
                    GlassCard(accent = Violet) {
                        SvTextField(editTitle, { editTitle = it }, "Title")
                        Spacer(Modifier.height(8.dp))
                        SvTextField(editContent, { editContent = it }, "Content", singleLine = false, minLines = 6, maxLines = 16)
                        Spacer(Modifier.height(8.dp))
                        SvTextField(editTags, { editTags = it }, "Tags, comma separated")
                        Spacer(Modifier.height(8.dp))
                        SvTextField(editFolder, { editFolder = it }, "Folder path")
                        Spacer(Modifier.height(10.dp))
                        PrimaryButton("Save changes", loading = busy, onClick = {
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
                                if (settings.soundsEnabled) sound?.play("save")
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
                        text = if (d.str("status") == "confirmed") "Mark needs review" else "Confirm",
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
                    SecondaryButton("Attach file", modifier = Modifier.weight(1f), onClick = { attachLauncher.launch(arrayOf("*/*")) })
                    SecondaryButton("Process again", modifier = Modifier.weight(1f), onClick = {
                        runner.run({ busy = it }, { error = it }) {
                            repo.call("memories.process", JSONObject().put("id", memoryId))
                            load()
                        }
                    })
                }
                Spacer(Modifier.height(6.dp))
                SecondaryButton("Delete memory", modifier = Modifier.fillMaxWidth(), onClick = { showDelete = true })

                SectionTitle("Provenance")
                GlassCard {
                    MetaRow("Source type", d.str("source_type"))
                    MetaRow("Source ref", d.str("source_ref").ifBlank { "—" })
                    MetaRow("Project", d.str("project_name", "—"))
                    MetaRow("Created", relativeTime(d.optLong("created_at")))
                    MetaRow("Updated", relativeTime(d.optLong("updated_at")))
                    MetaRow("Importance", "%.2f".format(d.optDouble("importance")))
                    MetaRow("Confidence", "%.2f".format(d.optDouble("confidence")))
                    MetaRow("Revision", d.optInt("revision").toString())
                    if (d.arr("duplicate_ids").length() > 0) MetaRow("Duplicates", "${d.arr("duplicate_ids").length()} possible")
                }

                val tags = d.arr("tags")
                if (tags.length() > 0) {
                    SectionTitle("Tags")
                    androidx.compose.foundation.layout.FlowRow(
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        for (i in 0 until minOf(tags.length(), 8)) {
                            Pill(tags.optString(i), Cyan)
                        }
                    }
                }
                val entities = d.arr("entities")
                if (entities.length() > 0) {
                    SectionTitle("Entities")
                    androidx.compose.foundation.layout.FlowRow(
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        for (i in 0 until minOf(entities.length(), 6)) {
                            Pill(entities.optString(i), Mint)
                        }
                    }
                }

                val attachments = d.arr("attachments").objects()
                if (attachments.isNotEmpty()) {
                    SectionTitle("Attachments")
                    attachments.forEach { att ->
                        GlassCard(accent = Cyan) {
                            Text(att.str("filename"), style = MaterialTheme.typography.titleMedium)
                            Text(
                                "${att.str("mime")} · ${formatBytes(att.optLong("size"))} · sha256 ${att.str("sha256").take(12)}…",
                                style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                            Spacer(Modifier.height(6.dp))
                            SecondaryButton("Decrypt & open", onClick = {
                                runner.run({ busy = it }, { error = it }) {
                                    val file = repo.exportAttachment(att.str("id"), att.str("filename"))
                                    val uri = FileProvider.getUriForFile(context, "com.secretvault.app.fileprovider", file)
                                    val intent = Intent(Intent.ACTION_VIEW).apply {
                                        setDataAndType(uri, att.str("mime", "application/octet-stream"))
                                        addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                                    }
                                    context.startActivity(Intent.createChooser(intent, "Open decrypted attachment"))
                                }
                            })
                        }
                        Spacer(Modifier.height(8.dp))
                    }
                }

                val rels = d.arr("relationships").objects()
                SectionTitle("Relationships (${rels.size})")
                if (rels.isEmpty()) {
                    Text("No relationships yet.", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                rels.forEach { rel ->
                    GlassCard(accent = if (rel.optBoolean("confirmed")) Mint else Amber) {
                        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            Pill(rel.str("relation").replace('_', ' '), if (rel.optBoolean("confirmed")) Mint else Amber)
                            Pill(if (rel.optBoolean("confirmed")) "confirmed" else "inferred", if (rel.optBoolean("confirmed")) Mint else Amber)
                            Pill("%.2f".format(rel.optDouble("confidence")), Violet)
                        }
                        Spacer(Modifier.height(6.dp))
                        val other = if (rel.str("from_id") == memoryId) rel.str("to_label") else rel.str("from_label")
                        Text(other.ifBlank { rel.str("to_id") }, style = MaterialTheme.typography.titleMedium)
                        if (rel.str("evidence").isNotBlank()) {
                            Text(rel.str("evidence"), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                    }
                    Spacer(Modifier.height(8.dp))
                }

                val versions = d.arr("versions").objects()
                SectionTitle("History (${versions.size})")
                if (versions.isEmpty()) {
                    Text("No earlier revisions.", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                versions.forEach { v ->
                    GlassCard {
                        Row(verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
                            Column(Modifier.weight(1f)) {
                                Text("Revision ${v.optInt("revision")} · ${v.str("change_reason", "update")}", style = MaterialTheme.typography.titleMedium)
                                Text("${v.str("changed_by")} · ${relativeTime(v.optLong("created_at"))}", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                                Text(v.str("summary").take(120), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            }
                            TextButton(onClick = {
                                runner.run({ busy = it }, { error = it }) {
                                    repo.call("memories.restore_version", JSONObject().put("memory_id", memoryId).put("version_id", v.optLong("id")))
                                    load()
                                }
                            }) { Text("Restore") }
                        }
                    }
                    Spacer(Modifier.height(8.dp))
                }
                Spacer(Modifier.height(24.dp))
            }
        }
    }

    if (showDelete) {
        ConfirmDialog(
            title = "Delete this memory?",
            message = "It is soft-deleted locally and can be recovered from the database with `memories.restore`. Locked memories cannot be deleted by AI clients.",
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
