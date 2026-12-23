package com.secretvault.app.ui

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
import androidx.compose.ui.unit.dp
import com.secretvault.app.data.VaultRepository
import com.secretvault.app.data.objects
import com.secretvault.app.data.str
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

/** Screen 3 of 17: Knowledge vault. Folder overview + starter vault import. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun KnowledgeVaultScreen(
    repo: VaultRepository,
    onOpenFolder: (String?) -> Unit,
    onGoGraph: () -> Unit,
    onOpenDocuments: () -> Unit,
) {
    val scope = rememberCoroutineScope()
    val runner = remember { ActionRunner(scope) }
    var loading by remember { mutableStateOf(true) }
    var error by remember { mutableStateOf<String?>(null) }
    var memories by remember { mutableStateOf<List<JSONObject>>(emptyList()) }

    fun load() {
        runner.run({ loading = it }, { error = it }) {
            memories = repo.callArray("memories.list", JSONObject().put("limit", 500)).objects()
        }
    }
    LaunchedEffect(Unit) { load() }

    val counts = memories.groupingBy { it.str("folder").ifBlank { "Unfiled" } }.eachCount()
    val extraFolders = counts.keys.filter { it !in STARTER_CATEGORIES && it != "_Templates" }.sorted()
    val folders = STARTER_CATEGORIES + "_Templates" + extraFolders

    SvScaffold(
        title = "Knowledge vault",
        subtitle = "${memories.size} memories · encrypted folders",
        actions = {
            Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                SecondaryButton("Documents", onClick = onOpenDocuments)
                SecondaryButton("Graph", onClick = onGoGraph)
            }
        },
    ) { padding ->
        LazyColumn(
            modifier = Modifier.fillMaxSize().padding(padding).padding(horizontal = 16.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            item {
                ErrorBanner(error) { error = null }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                    StatTile("Memories", memories.size.toString(), Violet, Modifier.weight(1f))
                    StatTile("Folders in use", counts.size.toString(), Cyan, Modifier.weight(1f))
                    StatTile("Imported", memories.count { it.str("source_type") == "starter" }.toString(), Mint, Modifier.weight(1f))
                }
                Spacer(Modifier.height(6.dp))
                GlassCard(onClick = { onOpenFolder(null) }, accent = Violet) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Column(Modifier.weight(1f)) {
                            Text("All memories", style = MaterialTheme.typography.titleLarge)
                            Text("Browse every note, template and document", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                        Pill("${memories.size}", VioletBright)
                    }
                }
                StarterImportPanel(repo = repo, onImported = { load() }, onOpenBrowser = { onOpenFolder(null) })
                SectionTitle("Folders")
            }
            if (loading && memories.isEmpty()) {
                item { SkeletonList(4); LoadingRow("Opening encrypted folders…") }
            }
            items(folders, key = { it }) { folder ->
                val display = if (folder == "_Templates") "Templates" else folder
                val count = counts[folder] ?: 0
                val accent = if (folder == "_Templates") Amber else if (count == 0) MaterialTheme.colorScheme.outline else Violet
                GlassCard(
                    onClick = { onOpenFolder(if (folder == "_Templates") "_Templates" else folder) },
                    accent = accent,
                ) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Column(Modifier.weight(1f)) {
                            Text(display, style = MaterialTheme.typography.titleMedium)
                            Text(
                                when {
                                    folder == "_Templates" && count > 0 -> "Reusable note, project, research and decision templates"
                                    count > 0 -> "$count ${if (count == 1) "note" else "notes"} in this folder"
                                    else -> "Empty — import the Starter Vault or capture a note here"
                                },
                                style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        Pill(count.toString(), if (count > 0) accent else MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
            }
            item {
                Spacer(Modifier.height(8.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                    SecondaryButton("Document viewer", Modifier.weight(1f), onClick = onOpenDocuments)
                    SecondaryButton("Knowledge graph", Modifier.weight(1f), onClick = onGoGraph)
                }
                Spacer(Modifier.height(20.dp))
            }
        }
    }
}
