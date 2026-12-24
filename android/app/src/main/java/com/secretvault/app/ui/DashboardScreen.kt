package com.secretvault.app.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.shape.RoundedCornerShape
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
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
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
    onGoSearch: () -> Unit,
    onGoProjects: () -> Unit,
    onGoReview: () -> Unit,
    onGoMcp: () -> Unit,
    onGoGraph: () -> Unit,
    onOpenProject: (String) -> Unit,
    onGoMemories: () -> Unit = {},
    onGoStorage: () -> Unit = {},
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
        subtitle = "Everything stays on this phone",
        actions = {
            SvGlassIconButton(
                icon = SvIcons.refresh,
                contentDescription = "Refresh home",
                onClick = { refresh() },
            )
            SvGlassIconButton(
                icon = SvIcons.lock,
                contentDescription = "Lock vault",
                onClick = {
                    repo.lock()
                    onLock()
                },
            )
        },
    ) { padding ->
        LazyColumn(
            modifier = Modifier.fillMaxSize().padding(padding).padding(horizontal = 16.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            item {
                val d = data
                if (d == null && loading) {
                    Spacer(Modifier.height(4.dp))
                    SkeletonList(3)
                    LoadingRow("Opening encrypted vault…")
                }
                ErrorBanner(error) { error = null }
                if (d != null) {
                    VaultPulseCard(d)
                    Spacer(Modifier.height(11.dp))
                    // Two rows of two tiles stay legible on narrow phones and
                    // with large accessibility font scales instead of cramming
                    // four equal columns into one row.
                    Row(horizontalArrangement = Arrangement.spacedBy(10.dp), modifier = Modifier.fillMaxWidth()) {
                        QuickActionTile(
                            icon = SvIcons.search,
                            label = "Search",
                            tint = Cyan,
                            onClick = onGoSearch,
                            modifier = Modifier.weight(1f),
                        )
                        QuickActionTile(
                            icon = SvIcons.rocket,
                            label = "Projects",
                            tint = TileOrange,
                            onClick = onGoProjects,
                            modifier = Modifier.weight(1f),
                        )
                    }
                    Spacer(Modifier.height(10.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(10.dp), modifier = Modifier.fillMaxWidth()) {
                        QuickActionTile(
                            icon = SvIcons.graph,
                            label = "Graph",
                            tint = TilePurple,
                            onClick = onGoGraph,
                            modifier = Modifier.weight(1f),
                        )
                        QuickActionTile(
                            icon = SvIcons.task,
                            label = "Review",
                            tint = Mint,
                            badge = d.optInt("needs_review_count").takeIf { it > 0 }?.toString(),
                            onClick = onGoReview,
                            modifier = Modifier.weight(1f),
                        )
                    }
                    Spacer(Modifier.height(4.dp))
                    val m = mcp
                    val running = m?.optBoolean("running", false) == true
                    GlassCard(onClick = onGoMcp, accent = if (running) Mint else Violet) {
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                            IconTile(
                                icon = SvIcons.terminal,
                                tint = if (running) Mint else TilePurple,
                                size = 42.dp,
                                iconSize = 21.dp,
                                corner = 13.dp,
                            )
                            Column(Modifier.weight(1f)) {
                                Text(
                                    if (running) "Local AI connection is live" else "Connect a local AI",
                                    style = MaterialTheme.typography.titleMedium,
                                )
                                Text(
                                    if (running) "Endpoint [HIDDEN] · ${m?.str("mode", "loopback")}"
                                    else "Phone-hosted MCP · scoped tokens · loopback by default",
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    maxLines = 2,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                            Pill(if (running) "LIVE" else "SETUP", if (running) Mint else VioletBright)
                            SvIcon(SvIcons.chevron_right, null, Modifier.size(20.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                    }
                    val projects = d.arr("active_projects").objects()
                    if (projects.isNotEmpty()) {
                        SectionHeader("Active projects", actionLabel = "See all", onAction = onGoProjects)
                    }
                } else if (!loading) {
                    Spacer(Modifier.height(20.dp))
                }
            }
            if (data != null) {
                val d = data!!
                val projects = d.arr("active_projects").objects()
                if (projects.isNotEmpty()) {
                    items(projects.take(3).size) { index ->
                        val p = projects[index]
                        val accent = parseHexColor(p.str("color", "#8B5CF6"))
                        GlassCard(onClick = { onOpenProject(p.str("id")) }, accent = accent, padding = 12.dp) {
                            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                                IconTile(icon = SvIcons.folder_managed, tint = accent, size = 42.dp, iconSize = 21.dp, corner = 13.dp)
                                Column(Modifier.weight(1f)) {
                                    Text(privateTextOr(p.str("name", "Project"), "Project"), style = MaterialTheme.typography.titleMedium, maxLines = 2, overflow = TextOverflow.Ellipsis)
                                    Text(
                                        "${p.optInt("memory_count")} memories · ${p.optInt("decision_count")} decisions",
                                        style = MaterialTheme.typography.bodySmall,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                        maxLines = 2,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                }
                                SvIcon(SvIcons.chevron_right, null, Modifier.size(20.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                            }
                        }
                    }
                }
                item {
                    SectionHeader("Recent memories", actionLabel = "View all", onAction = onGoMemories)
                }
                val recent = d.arr("recent_memories").objects()
                if (recent.isEmpty()) {
                    item { EmptyState("No memories yet", "Capture your first thought, link or file.", icon = SvIcons.note_add) }
                }
                items(recent.size) { index ->
                    val m = recent[index]
                    MemoryCard(m, onClick = { onOpenMemory(m.str("id")) })
                }
                item {
                    val storage = d.obj("storage")
                    SectionHeader("Storage", actionLabel = "Manage", onAction = onGoStorage)
                    StorageOverviewCard(storage)
                    Spacer(Modifier.height(12.dp))
                }
            }
        }
    }
}

@Composable
private fun VaultPulseCard(d: JSONObject) {
    val total = d.optInt("total_memories")
    val raw = d.optInt("raw_count")
    val processed = d.optInt("processed_count")
    val longTerm = d.optInt("long_term_count")
    val decisions = d.optInt("decision_count")
    val layers = listOf(
        Triple("Raw", raw, Violet),
        Triple("Processed", processed, Cyan),
        Triple("Long-term", longTerm, Mint),
        Triple("Decisions", decisions, Amber),
    )
    GlassCard(accent = Violet, padding = 16.dp) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Box(
                modifier = Modifier
                    .size(38.dp)
                    .clip(RoundedCornerShape(12.dp))
                    .background(Brush.linearGradient(listOf(Color(0xFF2A1B55), Color(0xFF120B26)))),
                contentAlignment = Alignment.Center,
            ) {
                GemLogo(modifier = Modifier.size(28.dp))
            }
            Text(
                "Encrypted on this phone · ${d.optInt("total_projects")} project${if (d.optInt("total_projects") == 1) "" else "s"}",
                style = MaterialTheme.typography.labelMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.weight(1f),
            )
        }
        Spacer(Modifier.height(12.dp))
        Row(verticalAlignment = Alignment.Bottom) {
            Text(
                total.toString(),
                style = MaterialTheme.typography.displaySmall,
                color = MaterialTheme.colorScheme.onSurface,
            )
            Spacer(Modifier.width(8.dp))
            Text(
                if (total == 1) "memory" else "memories",
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(bottom = 5.dp),
            )
            Spacer(Modifier.weight(1f))
            Column(horizontalAlignment = Alignment.End) {
                Text(
                    if (d.optInt("needs_review_count") > 0) "${d.optInt("needs_review_count")} to review" else "All caught up",
                    style = MaterialTheme.typography.labelLarge,
                    color = if (d.optInt("needs_review_count") > 0) Amber else Mint,
                )
                Text(
                    "${d.optInt("active_clients")} active AI token${if (d.optInt("active_clients") == 1) "" else "s"}",
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        Spacer(Modifier.height(12.dp))
        // Truthful layer distribution derived from real Rust counts. No target or quota.
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .height(8.dp)
                .clip(RoundedCornerShape(50))
                .background(MaterialTheme.colorScheme.surfaceVariant),
        ) {
            if (total > 0) {
                layers.forEach { (_, count, color) ->
                    if (count > 0) {
                        Box(
                            modifier = Modifier
                                .weight(count.toFloat())
                                .fillMaxHeight()
                                .background(color),
                        )
                    }
                }
            }
        }
        Spacer(Modifier.height(10.dp))
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp), modifier = Modifier.fillMaxWidth()) {
            layers.filter { it.second > 0 }.take(4).forEach { (name, count, color) ->
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                    Box(
                        modifier = Modifier
                            .size(7.dp)
                            .clip(RoundedCornerShape(50))
                            .background(color),
                    )
                    Text("$name $count", style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
            if (total == 0) {
                Text("Capture a note to begin", style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
    }
}

@Composable
private fun QuickActionTile(
    icon: Int,
    label: String,
    tint: Color,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    badge: String? = null,
) {
    val interaction = remember { MutableInteractionSource() }
    Column(
        modifier = modifier
            .clip(RoundedCornerShape(18.dp))
            .background(MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.62f))
            .svPressScale(interactionSource = interaction)
            .clickable(interactionSource = interaction, indication = null, onClick = onClick)
            .padding(vertical = 12.dp, horizontal = 6.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(7.dp),
    ) {
        Box {
            IconTile(icon = icon, tint = tint, size = 40.dp, iconSize = 20.dp, corner = 13.dp)
            if (badge != null) {
                Text(
                    badge,
                    style = MaterialTheme.typography.labelSmall.copy(fontWeight = FontWeight.Bold),
                    color = Color(0xFF1A1033),
                    modifier = Modifier
                        .align(Alignment.TopEnd)
                        .clip(RoundedCornerShape(50))
                        .background(Amber)
                        .padding(horizontal = 5.dp, vertical = 1.dp),
                )
            }
        }
        Text(
            label,
            style = MaterialTheme.typography.labelMedium,
            color = MaterialTheme.colorScheme.onSurface,
            maxLines = 2,
            textAlign = androidx.compose.ui.text.style.TextAlign.Center,
        )
    }
}

@Composable
private fun StorageOverviewCard(storage: JSONObject) {
    val db = storage.optLong("db_bytes").coerceAtLeast(0)
    val attachments = storage.optLong("attachments_bytes").coerceAtLeast(0)
    val total = (db + attachments).coerceAtLeast(1)
    GlassCard(padding = 14.dp) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            IconTile(icon = SvIcons.storage, tint = Cyan, size = 40.dp, iconSize = 20.dp, corner = 13.dp)
            Column(Modifier.weight(1f)) {
                Text(formatBytes(storage.optLong("total_bytes")), style = MaterialTheme.typography.titleLarge)
                Text(
                    "${storage.optInt("memory_count")} memories · ${storage.optInt("attachment_count")} files",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            Column(horizontalAlignment = Alignment.End) {
                Text(formatBytes(db), style = MaterialTheme.typography.labelMedium, color = VioletBright)
                Text(formatBytes(attachments), style = MaterialTheme.typography.labelMedium, color = Cyan)
            }
        }
        Spacer(Modifier.height(10.dp))
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .height(8.dp)
                .clip(RoundedCornerShape(50))
                .background(MaterialTheme.colorScheme.surfaceVariant),
        ) {
            if (db > 0) Box(Modifier.weight(db.toFloat() / total).fillMaxHeight().background(Violet))
            if (attachments > 0) Box(Modifier.weight(attachments.toFloat() / total).fillMaxHeight().background(Cyan))
        }
        Spacer(Modifier.height(6.dp))
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Text("Database", style = MaterialTheme.typography.labelSmall, color = VioletBright)
            Text("Attachments", style = MaterialTheme.typography.labelSmall, color = Cyan)
        }
    }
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

fun layerColor(layer: String): Color = when (layer) {
    "decision", "historical_decision" -> Mint
    "long_term" -> Cyan
    "project_context" -> VioletBright
    "processed" -> Amber
    else -> Violet
}

fun kindColor(kind: String): Color = when (kind) {
    "document", "pdf" -> TileBlue
    "image", "screenshot" -> TilePink
    "audio", "voice" -> TileOrange
    "url" -> TileCyan
    "conversation" -> TileIndigo
    "decision" -> TileMint
    "project" -> TilePurple
    "concept" -> TileYellow
    "person", "entity" -> TileCyan
    "topic" -> TileOrange
    else -> TilePurple
}

fun kindIcon(kind: String): Int = when (kind) {
    "document", "pdf" -> SvIcons.document
    "image", "screenshot" -> SvIcons.library
    "audio", "voice" -> SvIcons.volume
    "url" -> SvIcons.link
    "conversation" -> SvIcons.forum
    "decision" -> SvIcons.verified
    "project" -> SvIcons.task
    "concept" -> SvIcons.lightbulb
    "person", "entity" -> SvIcons.account
    "topic" -> SvIcons.tag
    else -> SvIcons.notes
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun MemoryCard(m: JSONObject, onClick: () -> Unit) {
    val layer = m.str("layer", "raw")
    val kind = m.str("kind", "note")
    val accent = kindColor(kind)
    GlassCard(onClick = onClick, accent = layerColor(layer), padding = 12.dp) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            IconTile(icon = kindIcon(kind), tint = accent, size = 44.dp, iconSize = 22.dp, corner = 14.dp)
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    privateTextOr(m.str("title"), "Untitled"),
                    style = MaterialTheme.typography.titleMedium,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
                val summary = m.str("summary")
                if (summary.isNotBlank()) {
                    Spacer(Modifier.height(2.dp))
                    Text(
                        privateText(summary),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                Spacer(Modifier.height(7.dp))
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Box(
                        modifier = Modifier
                            .size(7.dp)
                            .clip(RoundedCornerShape(50))
                            .background(layerColor(layer)),
                    )
                    Text(
                        layer.replace('_', ' '),
                        style = MaterialTheme.typography.labelSmall,
                        color = layerColor(layer),
                        maxLines = 1,
                    )
                    val extra = buildList {
                        if (m.optBoolean("locked")) add("locked")
                        if (m.optBoolean("pinned")) add("pinned")
                        if (m.str("sensitivity", "normal") != "normal") add(m.str("sensitivity"))
                        if (m.optInt("attachment_count") > 0) add("${m.optInt("attachment_count")} files")
                    }.joinToString(" · ")
                    Text(
                        if (extra.isBlank()) "· ${relativeTime(m.optLong("updated_at"))}"
                        else "· $extra · ${relativeTime(m.optLong("updated_at"))}",
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                }
            }
            SvIcon(SvIcons.chevron_right, null, Modifier.size(20.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}
