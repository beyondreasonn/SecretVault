package com.secretvault.app.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.secretvault.app.data.VaultRepository
import com.secretvault.app.data.obj
import com.secretvault.app.data.objects
import com.secretvault.app.data.str
import kotlinx.coroutines.launch
import org.json.JSONObject

private val STARTER_CATEGORIES = listOf(
    "Inbox",
    "Personal Knowledge",
    "Projects",
    "Goals and Planning",
    "Notes and Ideas",
    "Research",
    "Learning and Education",
    "Work and Productivity",
    "Reference Library",
    "Daily and Weekly Reviews",
    "Archive",
)

/** Screen 3 of 17: Knowledge vault. Real Rust folder counts + starter import. */
@Composable
fun KnowledgeVaultScreen(
    repo: VaultRepository,
    onOpenFolder: (String?) -> Unit,
    onGoGraph: () -> Unit,
    onOpenDocuments: () -> Unit,
    onGoSearch: () -> Unit = {},
) {
    val scope = rememberCoroutineScope()
    val runner = remember { ActionRunner(scope) }
    var loading by remember { mutableStateOf(true) }
    var error by remember { mutableStateOf<String?>(null) }
    var totalMemories by remember { mutableStateOf(0) }
    var starterCount by remember { mutableStateOf(0) }
    var counts by remember { mutableStateOf<Map<String, Int>>(emptyMap()) }

    fun load() {
        runner.run({ loading = it }, { error = it }) {
            val overview = repo.call("folders.list")
            totalMemories = overview.optInt("total_memories")
            starterCount = overview.optInt("starter_count")
            val map = linkedMapOf<String, Int>()
            overview.optJSONArray("folders")?.objects()?.forEach { f ->
                map[f.str("name")] = f.optInt("count")
            }
            counts = map
        }
    }
    LaunchedEffect(Unit) { load() }

    val extraFolders = counts.keys.filter { it !in STARTER_CATEGORIES && it != "_Templates" && it != "Unfiled" }.sorted()
    val folders = buildList {
        addAll(STARTER_CATEGORIES)
        add("_Templates")
        if ((counts["Unfiled"] ?: 0) > 0) add("Unfiled")
        addAll(extraFolders)
    }
    val usedFolders = counts.count { it.value > 0 }

    SvScaffold(
        title = "Knowledge Vault",
        subtitle = "$totalMemories memories · encrypted folders",
        actions = {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                SvGlassIconButton(icon = SvIcons.search, contentDescription = "Search", onClick = onGoSearch)
                SvGlassIconButton(icon = SvIcons.document, contentDescription = "Documents", onClick = onOpenDocuments)
                SvGlassIconButton(icon = SvIcons.graph, contentDescription = "Knowledge graph", onClick = onGoGraph)
            }
        },
    ) { padding ->
        LazyColumn(
            modifier = Modifier.fillMaxSize().padding(padding).padding(horizontal = 16.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            item {
                ErrorBanner(error) { error = null }
                Row(horizontalArrangement = Arrangement.spacedBy(10.dp), modifier = Modifier.fillMaxWidth()) {
                    StatTile("Memories", totalMemories.toString(), Violet, Modifier.weight(1f), icon = SvIcons.notes)
                    StatTile("In use", usedFolders.toString(), Cyan, Modifier.weight(1f), icon = SvIcons.folder_open)
                    StatTile("Starter", starterCount.toString(), Amber, Modifier.weight(1f), icon = SvIcons.folder_zip)
                }
                Spacer(Modifier.height(4.dp))
                GlassCard(onClick = { onOpenFolder(null) }, accent = Violet, padding = 14.dp) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        IconTile(icon = SvIcons.library, tint = TilePurple, size = 44.dp, iconSize = 22.dp, corner = 14.dp)
                        Column(Modifier.weight(1f)) {
                            Text("All memories", style = MaterialTheme.typography.titleLarge)
                            Text(
                                "Browse every note, template and document",
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        Pill(totalMemories.toString(), VioletBright)
                        SvIcon(SvIcons.chevron_right, null, Modifier.size(20.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
                StarterImportPanel(repo = repo, onImported = { load() }, onOpenBrowser = { onOpenFolder(null) })
                SectionHeader("Folders", actionLabel = "Graph", onAction = onGoGraph)
            }
            if (loading && counts.isEmpty()) {
                item {
                    SkeletonList(4)
                    LoadingRow("Opening encrypted folders…")
                }
            }
            items(folders, key = { it }) { folder ->
                val display = when (folder) {
                    "_Templates" -> "Templates"
                    "Unfiled" -> "Unfiled"
                    else -> folder
                }
                val count = counts[folder] ?: 0
                val tone = if (folder == "_Templates") TileAmber else if (count == 0) MaterialTheme.colorScheme.outline else folderTone(folder, folder == "_Templates")
                val accent = if (count == 0) MaterialTheme.colorScheme.outline.copy(alpha = 0.6f) else tone
                GlassCard(
                    onClick = { onOpenFolder(folder) },
                    accent = if (count > 0) accent else null,
                    padding = 12.dp,
                ) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        IconTile(
                            icon = when (folder) {
                                "_Templates" -> SvIcons.book
                                "Inbox" -> SvIcons.archive
                                "Projects" -> SvIcons.folder_managed
                                else -> if (count > 0) SvIcons.folder_open else SvIcons.folder
                            },
                            tint = if (count > 0) tone else MaterialTheme.colorScheme.outline,
                            size = 44.dp,
                            iconSize = 22.dp,
                            corner = 14.dp,
                        )
                        Column(Modifier.weight(1f)) {
                            Text(display, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            Text(
                                when {
                                    folder == "_Templates" && count > 0 -> "$count reusable templates"
                                    folder == "Unfiled" -> "$count notes without a folder"
                                    count > 0 -> "$count ${if (count == 1) "note" else "notes"}"
                                    else -> "Empty · capture or import here"
                                },
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                        if (count > 0) {
                            Pill(count.toString(), accent)
                        } else {
                            SvIcon(SvIcons.chevron_right, null, Modifier.size(20.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                    }
                }
            }
            item {
                Spacer(Modifier.height(6.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                    SecondaryButton("Document viewer", Modifier.weight(1f), onClick = onOpenDocuments)
                    SecondaryButton("Knowledge graph", Modifier.weight(1f), onClick = onGoGraph)
                }
                Spacer(Modifier.height(20.dp))
            }
        }
    }
}

private val TileAmber = Amber

private fun folderTone(name: String, template: Boolean): Color {
    if (template) return TileYellow
    val index = (name.hashCode() and 0x7fffffff) % SvPalette.folderTones.size
    return SvPalette.folderTones[index]
}
