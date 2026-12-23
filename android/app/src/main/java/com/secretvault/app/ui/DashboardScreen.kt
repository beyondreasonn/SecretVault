package com.secretvault.app.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Lock
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.Search
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.secretvault.app.data.VaultRepository
import com.secretvault.app.data.arr
import com.secretvault.app.data.obj
import com.secretvault.app.data.objects
import com.secretvault.app.data.str
import org.json.JSONObject

@Composable
fun DashboardScreen(
    repo: VaultRepository,
    onLock: () -> Unit,
    onOpenMemory: (String) -> Unit,
    onGoCapture: () -> Unit,
    onGoSearch: () -> Unit,
    onGoProjects: () -> Unit,
    onGoReview: () -> Unit,
    onGoMcp: () -> Unit,
    onGoGraph: () -> Unit,
    onOpenProject: (String) -> Unit,
) {
    val scope = rememberCoroutineScope()
    val runner = remember { ActionRunner(scope) }
    var loading by remember { mutableStateOf(true) }
    var error by remember { mutableStateOf<String?>(null) }
    var data by remember { mutableStateOf<JSONObject?>(null) }
    var mcp by remember { mutableStateOf<JSONObject?>(null) }

    fun refresh() {
        runner.run({ loading = it }, { error = it }) {
            data = repo.call("dashboard")
            mcp = repo.serviceStatus()
        }
    }
    LaunchedEffect(Unit) { refresh() }

    SvScaffold(
        title = "Home",
        subtitle = "Your local second brain · encrypted on this phone",
        actions = {
            IconButton(onClick = {
                refinishLock(repo, onLock)
            }) {
                Icon(Icons.Default.Lock, contentDescription = "Lock vault")
            }
        },
    ) { padding ->
        LazyColumn(
            modifier = Modifier.fillMaxSize().padding(padding).padding(horizontal = 16.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            item {
                val d = data
                if (d == null && loading) {
                    Spacer(Modifier.height(8.dp))
                    SkeletonList(3)
                    LoadingRow("Opening vault statistics…")
                }
                ErrorBanner(error) { error = null }
                if (d != null) {
                    Spacer(Modifier.height(4.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(10.dp), modifier = Modifier.fillMaxWidth()) {
                        StatTile("Memories", d.optInt("total_memories").toString(), Violet, Modifier.weight(1f))
                        StatTile("Projects", d.optInt("total_projects").toString(), Cyan, Modifier.weight(1f))
                        StatTile("Locked", d.optInt("locked_count").toString(), Amber, Modifier.weight(1f))
                    }
                    Spacer(Modifier.height(10.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(10.dp), modifier = Modifier.fillMaxWidth()) {
                        StatTile("Review", d.optInt("needs_review_count").toString(), Rose, Modifier.weight(1f))
                        StatTile("Decisions", d.optInt("decision_count").toString(), Mint, Modifier.weight(1f))
                        StatTile("Clients", d.optInt("active_clients").toString(), VioletBright, Modifier.weight(1f))
                    }
                    Spacer(Modifier.height(8.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                        PrimaryButton("Quick capture", Modifier.weight(1f), onClick = onGoCapture)
                        SecondaryButton("Search", Modifier.weight(1f), onClick = onGoSearch)
                    }
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                        SecondaryButton("Projects", Modifier.weight(1f), onClick = onGoProjects)
                        SecondaryButton("Review queue", Modifier.weight(1f), onClick = onGoReview)
                    }
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                        SecondaryButton("MCP connections", Modifier.weight(1f), onClick = onGoMcp)
                        SecondaryButton("Knowledge graph", Modifier.weight(1f), onClick = onGoGraph)
                    }
                    Spacer(Modifier.height(10.dp))
                    val m = mcp
                    val running = m?.optBoolean("running", false) == true
                    GlassCard(onClick = onGoMcp, accent = if (running) Mint else Amber) {
                        Row(verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
                            Column(Modifier.weight(1f)) {
                                Text(
                                    if (running) "Local MCP service running" else "Local MCP service stopped",
                                    style = MaterialTheme.typography.titleMedium,
                                )
                                Text(
                                    if (running) "${m?.str("endpoint").orEmpty()} · ${m?.str("mode", "loopback")}"
                                    else "Tap to start the phone-hosted server or create a client token.",
                                    style = MaterialTheme.typography.bodyMedium,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                            Pill(if (running) "LIVE" else "OFF", if (running) Mint else Amber)
                        }
                    }
                    val projects = d.arr("active_projects").objects()
                    if (projects.isNotEmpty()) {
                        SectionTitle("Important projects")
                        projects.take(3).forEach { p ->
                            GlassCard(onClick = { onOpenProject(p.str("id")) }, accent = Cyan) {
                                Row(verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
                                    Column(Modifier.weight(1f)) {
                                        Text(p.str("name", "Project"), style = MaterialTheme.typography.titleMedium)
                                        Text(
                                            p.str("description").ifBlank { "Active project" },
                                            style = MaterialTheme.typography.bodyMedium,
                                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                                            maxLines = 2,
                                        )
                                    }
                                    Pill(p.str("status", "active"), Cyan)
                                }
                            }
                            Spacer(Modifier.height(8.dp))
                        }
                    }
                    SectionTitle("Recent memories")
                }
            }
            if (data != null) {
                val recent = data!!.arr("recent_memories").objects()
                if (recent.isEmpty()) {
                    item { EmptyState("No memories yet", "Capture your first thought, link, or file.") }
                }
                items(recent.size) { index ->
                    val m = recent[index]
                    MemoryCard(m, onClick = { onOpenMemory(m.str("id")) })
                }
                item {
                    val storage = data!!.obj("storage")
                    SectionTitle("Storage")
                    GlassCard {
                        MetaRow("Database", formatBytes(storage.optLong("db_bytes")))
                        MetaRow("Attachments", formatBytes(storage.optLong("attachments_bytes")))
                        MetaRow("Total", formatBytes(storage.optLong("total_bytes")))
                        MetaRow("Memories", storage.optInt("memory_count").toString())
                        MetaRow("Files", storage.optInt("attachment_count").toString())
                    }
                    Spacer(Modifier.height(16.dp))
                    Text(
                        "Local-first · field-encrypted at rest · no analytics",
                        style = MaterialTheme.typography.labelMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    Spacer(Modifier.height(18.dp))
                }
            }
            item {
                if (data != null && !loading) {
                    Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                        SecondaryButton("Refresh", onClick = { refresh() })
                    }
                }
            }
        }
    }
}

private fun refinishLock(repo: VaultRepository, onLock: () -> Unit) {
    repo.lock()
    onLock()
}

fun formatBytes(bytes: Long): String {
    if (bytes < 1024) return "$bytes B"
    val kb = bytes / 1024.0
    if (kb < 1024) return String.format("%.1f KB", kb)
    val mb = kb / 1024.0
    if (mb < 1024) return String.format("%.2f MB", mb)
    return String.format("%.2f GB", mb / 1024.0)
}

fun relativeTime(ms: Long): String {
    val diff = (System.currentTimeMillis() - ms).coerceAtLeast(0)
    val mins = diff / 60000
    return when {
        mins < 1 -> "just now"
        mins < 60 -> "$mins min ago"
        mins < 1440 -> "${mins / 60} h ago"
        else -> "${mins / 1440} d ago"
    }
}

fun layerColor(layer: String): androidx.compose.ui.graphics.Color = when (layer) {
    "decision", "historical_decision" -> Mint
    "long_term" -> Cyan
    "project_context" -> VioletBright
    "processed" -> Amber
    else -> Violet
}

@Composable
fun MemoryCard(m: JSONObject, onClick: () -> Unit) {
    val layer = m.str("layer", "raw")
    GlassCard(onClick = onClick, accent = layerColor(layer)) {
        Row(modifier = Modifier.fillMaxWidth()) {
            Column(modifier = Modifier.weight(1f)) {
                Text(m.str("title", "Untitled"), style = MaterialTheme.typography.titleMedium, maxLines = 2)
                Spacer(Modifier.height(3.dp))
                Text(
                    m.str("summary"),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 2,
                )
            }
            Spacer(Modifier.height(1.dp))
        }
        Spacer(Modifier.height(8.dp))
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
            Pill(layer.replace('_', ' '), layerColor(layer))
            Pill(m.str("kind", "note"), MaterialTheme.colorScheme.primary)
            if (m.optBoolean("locked")) Pill("locked", Amber)
            if (m.str("sensitivity", "normal") != "normal") Pill(m.str("sensitivity"), Rose)
            if (m.optInt("attachment_count") > 0) Pill("${m.optInt("attachment_count")} files", Cyan)
            Spacer(Modifier.weight(1f))
            Text(relativeTime(m.optLong("updated_at")), style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}
