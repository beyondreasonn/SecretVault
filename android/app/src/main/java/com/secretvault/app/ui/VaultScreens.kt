package com.secretvault.app.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.BoxWithConstraints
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
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.dp
import com.secretvault.app.data.VaultRepository
import com.secretvault.app.data.arr
import com.secretvault.app.data.objects
import com.secretvault.app.data.str
import org.json.JSONObject

/** Screen 3 of 17: Knowledge vault. Real Rust folder counts from your memories. */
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
    var folders by remember { mutableStateOf<List<JSONObject>>(emptyList()) }

    fun load() {
        runner.run({ loading = it }, { error = it }) {
            val overview = repo.call("folders.list")
            totalMemories = overview.optInt("total_memories")
            folders = overview.arr("folders").objects()
                .sortedWith(compareBy<JSONObject> { it.str("name", "Unfiled") == "Unfiled" }.thenBy { it.str("name") })
        }
    }
    LaunchedEffect(Unit) { load() }
    val usedFolders = folders.count { it.optInt("count") > 0 }

    SvScaffold(
        title = "Knowledge Vault",
        subtitle = "$totalMemories memories · encrypted folders",
        actions = {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                SvGlassIconButton(icon = SvIcons.search, contentDescription = "Search", onClick = onGoSearch)
                SvGlassIconButton(icon = SvIcons.document, contentDescription = "Documents", onClick = onOpenDocuments)
                SvGlassIconButton(icon = SvIcons.graph, contentDescription = "Global knowledge graph", onClick = onGoGraph)
            }
        },
    ) { padding ->
        LazyColumn(
            modifier = Modifier.fillMaxSize().padding(padding).padding(horizontal = 16.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            item {
                ErrorBanner(error) { error = null }
                Spacer(Modifier.height(2.dp))
                GlassCard(onClick = { onOpenFolder(null) }, accent = Violet, padding = 14.dp) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        IconTile(icon = SvIcons.library, tint = TilePurple, size = 42.dp, iconSize = 21.dp, corner = 13.dp)
                        Column(Modifier.weight(1f)) {
                            Text("All memories", style = MaterialTheme.typography.titleLarge)
                            Text(
                                "$totalMemories ${if (totalMemories == 1) "memory" else "memories"} · $usedFolders folders in use",
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        SvIcon(SvIcons.chevron_right, null, Modifier.size(20.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
                SectionHeader("Folders")
            }
            if (loading && folders.isEmpty()) {
                item {
                    SkeletonList(4)
                    LoadingRow("Opening encrypted folders…")
                }
            } else if (folders.isEmpty()) {
                item {
                    EmptyState(
                        title = "No memories yet",
                        detail = "Capture a note from Home. Set a folder path on the memory to group it here.",
                        icon = SvIcons.folder_open,
                    )
                }
            } else {
                items(folders, key = { it.str("name", "Unfiled") }) { f ->
                    val folder = f.str("name", "Unfiled")
                    val count = f.optInt("count")
                    val tone = folderTone(folder)
                    val accent = if (count == 0) MaterialTheme.colorScheme.outline.copy(alpha = 0.6f) else tone
                    GlassCard(
                        onClick = { onOpenFolder(folder) },
                        accent = if (count > 0) accent else null,
                        padding = 12.dp,
                    ) {
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                            IconTile(
                                icon = if (folder == "Unfiled") SvIcons.notes else if (count > 0) SvIcons.folder_open else SvIcons.folder,
                                tint = if (count > 0) tone else MaterialTheme.colorScheme.outline,
                                size = 44.dp,
                                iconSize = 22.dp,
                                corner = 14.dp,
                            )
                            Column(Modifier.weight(1f)) {
                                Text(
                                    if (folder == "Unfiled") folder else privateTextOr(folder, "Folder"),
                                    style = MaterialTheme.typography.titleMedium,
                                    maxLines = 2,
                                )
                                Text(
                                    when {
                                        folder == "Unfiled" -> "$count notes without a folder"
                                        count == 0 -> "Empty folder"
                                        count == 1 -> "1 memory"
                                        else -> "$count memories"
                                    },
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                            if (f.optLong("last_updated_at") > 0) {
                                Text(
                                    relativeTime(f.optLong("last_updated_at")),
                                    style = MaterialTheme.typography.labelSmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                            SvIcon(SvIcons.chevron_right, null, Modifier.size(20.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                    }
                }
            }
            item { Spacer(Modifier.height(14.dp)) }
        }
    }
}

private fun folderTone(name: String): Color {
    val index = (name.hashCode() and 0x7fffffff) % SvPalette.folderTones.size
    return SvPalette.folderTones[index]
}
