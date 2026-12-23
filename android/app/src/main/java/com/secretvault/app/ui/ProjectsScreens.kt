package com.secretvault.app.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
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
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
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
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.secretvault.app.data.VaultRepository
import com.secretvault.app.data.arr
import com.secretvault.app.data.obj
import com.secretvault.app.data.objects
import com.secretvault.app.data.str
import org.json.JSONObject

/** Screen 7 of 17: Projects. Scoped knowledge spaces with real counts. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun ProjectsScreen(repo: VaultRepository, onOpenProject: (String) -> Unit) {
    val scope = rememberCoroutineScope()
    val runner = remember { ActionRunner(scope) }
    var loading by remember { mutableStateOf(true) }
    var error by remember { mutableStateOf<String?>(null) }
    var projects by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    var showCreate by remember { mutableStateOf(false) }
    var name by remember { mutableStateOf("") }
    var description by remember { mutableStateOf("") }
    var color by remember { mutableStateOf("#8B5CF6") }
    var saving by remember { mutableStateOf(false) }
    var createError by remember { mutableStateOf<String?>(null) }

    fun load() {
        runner.run({ loading = it }, { error = it }) {
            projects = repo.callArray("projects.list").objects()
        }
    }
    LaunchedEffect(Unit) { load() }

    SvScaffold(
        title = "Projects",
        subtitle = "Scoped knowledge spaces",
        actions = {
            SvGlassIconButton(
                icon = SvIcons.add,
                contentDescription = "New project",
                onClick = {
                    createError = null
                    showCreate = true
                },
            )
        },
    ) { padding ->
        Column(modifier = Modifier.fillMaxSize().padding(padding).padding(horizontal = 16.dp)) {
            ErrorBanner(error) { error = null }
            Box(modifier = Modifier.fillMaxWidth()) {
                RocketHero(modifier = Modifier.fillMaxWidth().height(168.dp))
                Row(
                    modifier = Modifier.align(Alignment.BottomStart).padding(14.dp),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Pill("${projects.size} project${if (projects.size == 1) "" else "s"}", Cyan)
                    Pill("Local & encrypted", VioletBright)
                }
            }
            Spacer(Modifier.height(12.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                PrimaryButton("New project", Modifier.weight(1f), onClick = {
                    createError = null
                    showCreate = true
                })
                SecondaryButton("Refresh", Modifier.weight(1f), onClick = { load() })
            }
            Spacer(Modifier.height(8.dp))
            if (loading && projects.isEmpty()) {
                SkeletonList(3)
                LoadingRow("Opening projects…")
            } else if (projects.isEmpty()) {
                EmptyState(
                    title = "No projects yet",
                    detail = "Group memories by project for context assembly, decisions and graph views.",
                    icon = SvIcons.rocket,
                    action = {
                        PrimaryButton("Create first project", onClick = { showCreate = true })
                    },
                )
            } else {
                LazyColumn(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    items(projects, key = { it.str("id") }) { p ->
                        val accent = parseHexColor(p.str("color", "#8B5CF6"))
                        GlassCard(onClick = { onOpenProject(p.str("id")) }, accent = accent, padding = 12.dp) {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(12.dp),
                            ) {
                                IconTile(icon = SvIcons.folder_managed, tint = accent, size = 46.dp, iconSize = 23.dp, corner = 14.dp)
                                Column(Modifier.weight(1f)) {
                                    Text(
                                        p.str("name"),
                                        style = MaterialTheme.typography.titleLarge,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                    if (p.str("description").isNotBlank()) {
                                        Text(
                                            p.str("description"),
                                            style = MaterialTheme.typography.bodySmall,
                                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                                            maxLines = 2,
                                            overflow = TextOverflow.Ellipsis,
                                        )
                                    }
                                    Spacer(Modifier.height(6.dp))
                                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                                        Pill("${p.optInt("memory_count")} memories", accent)
                                        Pill("${p.optInt("decision_count")} decisions", Mint)
                                    }
                                    Spacer(Modifier.height(4.dp))
                                    Text(
                                        relativeTime(p.optLong("updated_at")),
                                        style = MaterialTheme.typography.labelSmall,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    )
                                }
                                SvIcon(SvIcons.chevron_right, null, Modifier.size(20.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                            }
                        }
                    }
                    item { Spacer(Modifier.height(20.dp)) }
                }
            }
        }
    }

    if (showCreate) {
        AlertDialog(
            onDismissRequest = { if (!saving) showCreate = false },
            shape = RoundedCornerShape(SvRadius.sheet),
            containerColor = MaterialTheme.colorScheme.surfaceVariant,
            title = { Text("New project", style = MaterialTheme.typography.headlineSmall) },
            text = {
                Column {
                    ErrorBanner(createError) { createError = null }
                    SvTextField(name, { name = it }, "Name", leadingIcon = SvIcons.folder_managed)
                    Spacer(Modifier.height(8.dp))
                    SvTextField(description, { description = it }, "Description", singleLine = false, minLines = 2, maxLines = 4)
                    Spacer(Modifier.height(10.dp))
                    Text("Accent", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    Spacer(Modifier.height(6.dp))
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        listOf("#8B5CF6", "#22D3EE", "#34D399", "#FBBF24", "#FB7185").forEach { c ->
                            SvFilterChip(
                                text = c,
                                selected = color.equals(c, ignoreCase = true),
                                color = parseHexColor(c),
                                onClick = { color = c },
                            )
                        }
                    }
                }
            },
            confirmButton = {
                TextButton(
                    enabled = !saving,
                    onClick = {
                        if (name.isBlank()) {
                            createError = "Project name is required"
                            return@TextButton
                        }
                        runner.run({ saving = it }, { createError = it }) {
                            repo.call(
                                "projects.create",
                                JSONObject().put("name", name.trim()).put("description", description).put("color", color.trim()),
                            )
                            showCreate = false
                            name = ""
                            description = ""
                            color = "#8B5CF6"
                            load()
                        }
                    },
                ) {
                    Text(
                        if (saving) "Creating…" else "Create",
                        color = MaterialTheme.colorScheme.primary,
                        fontWeight = FontWeight.SemiBold,
                    )
                }
            },
            dismissButton = {
                TextButton(enabled = !saving, onClick = { showCreate = false }) {
                    Text("Cancel", color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            },
        )
    }
}

fun parseHexColor(hex: String, fallback: Color = Violet): Color {
    return try {
        val clean = hex.trim().removePrefix("#")
        if (clean.length == 6) Color(android.graphics.Color.parseColor("#$clean")) else fallback
    } catch (_: Exception) {
        fallback
    }
}

/** Screen 8 of 17: Project details. Context assembled from real project data. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun ProjectDetailScreen(
    repo: VaultRepository,
    projectId: String,
    onBack: () -> Unit,
    onOpenMemory: (String) -> Unit,
    onOpenGraph: (String) -> Unit,
) {
    val scope = rememberCoroutineScope()
    val runner = remember { ActionRunner(scope) }
    var loading by remember { mutableStateOf(true) }
    var error by remember { mutableStateOf<String?>(null) }
    var context by remember { mutableStateOf<JSONObject?>(null) }
    var busy by remember { mutableStateOf(false) }
    var showDelete by remember { mutableStateOf(false) }

    fun load() {
        runner.run({ loading = it }, { error = it }) {
            context = repo.call(
                "project.context",
                JSONObject().put("project_id", projectId).put("limit", 20).put("include_sensitive", true),
            )
        }
    }
    LaunchedEffect(projectId) { load() }

    SvScaffold(
        title = context?.obj("project")?.str("name") ?: "Project",
        subtitle = "Project context",
        onBack = onBack,
        actions = {
            SvGlassIconButton(icon = SvIcons.refresh, contentDescription = "Refresh", onClick = { load() })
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
            val ctx = context
            if (ctx != null) {
                val p = ctx.optJSONObject("project") ?: JSONObject()
                val accent = parseHexColor(p.str("color", "#8B5CF6"))
                Box(modifier = Modifier.fillMaxWidth()) {
                    RocketHero(modifier = Modifier.fillMaxWidth().height(168.dp))
                    Pill(
                        text = "${p.optInt("memory_count")} memories",
                        color = accent,
                        modifier = Modifier.align(Alignment.BottomStart).padding(14.dp),
                    )
                }
                Spacer(Modifier.height(10.dp))
                GlassCard(accent = accent, padding = 16.dp) {
                    Row(verticalAlignment = Alignment.Top, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        IconTile(icon = SvIcons.folder_managed, tint = accent, size = 46.dp, iconSize = 23.dp, corner = 14.dp)
                        Column(Modifier.weight(1f)) {
                            Text(p.str("name"), style = MaterialTheme.typography.headlineSmall)
                            if (p.str("description").isNotBlank()) {
                                Spacer(Modifier.height(3.dp))
                                Text(
                                    p.str("description"),
                                    style = MaterialTheme.typography.bodyMedium,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                            Spacer(Modifier.height(8.dp))
                            FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                                Pill("${p.optInt("memory_count")} memories", accent)
                                Pill("${p.optInt("decision_count")} decisions", Mint)
                            }
                        }
                    }
                }
                Spacer(Modifier.height(10.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                    PrimaryButton("View graph", Modifier.weight(1f), onClick = { onOpenGraph(projectId) })
                    SecondaryButton("Delete", Modifier.weight(1f), onClick = { showDelete = true })
                }
                Spacer(Modifier.height(10.dp))

                val decisions = ctx.arr("decisions").objects()
                val longTerm = ctx.arr("long_term").objects()
                val recent = ctx.arr("memories").objects()
                val tags = ctx.arr("tags").objects()

                CollapsibleCard(
                    title = "Assembled context",
                    subtitle = "Summary text handed to AI clients for this project",
                    icon = SvIcons.library,
                    iconTint = Violet,
                    accent = Violet,
                    initiallyExpanded = false,
                ) {
                    Text(
                        ctx.str("context_text").ifBlank { "No context text yet." },
                        style = MaterialTheme.typography.bodyMedium,
                    )
                }
                Spacer(Modifier.height(8.dp))
                CollapsibleCard(
                    title = "Decisions (${decisions.size})",
                    subtitle = if (decisions.isEmpty()) "No decisions extracted yet" else "Confirmed and extracted project decisions",
                    icon = SvIcons.verified,
                    iconTint = Mint,
                    accent = if (decisions.isEmpty()) null else Mint,
                    initiallyExpanded = decisions.isNotEmpty(),
                ) {
                    if (decisions.isEmpty()) {
                        Text("No decisions extracted for this project yet.", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    decisions.forEach { m ->
                        MemoryCard(m) { onOpenMemory(m.str("id")) }
                        Spacer(Modifier.height(8.dp))
                    }
                }
                Spacer(Modifier.height(8.dp))
                CollapsibleCard(
                    title = "Long-term knowledge (${longTerm.size})",
                    subtitle = if (longTerm.isEmpty()) "Nothing promoted yet" else "Durable project knowledge",
                    icon = SvIcons.lightbulb,
                    iconTint = Cyan,
                    accent = if (longTerm.isEmpty()) null else Cyan,
                    initiallyExpanded = false,
                ) {
                    if (longTerm.isEmpty()) {
                        Text("No long-term memories yet.", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    longTerm.forEach { m ->
                        MemoryCard(m) { onOpenMemory(m.str("id")) }
                        Spacer(Modifier.height(8.dp))
                    }
                }
                Spacer(Modifier.height(8.dp))
                CollapsibleCard(
                    title = "Recent material (${recent.size})",
                    subtitle = if (recent.isEmpty()) "No memories in this project" else "Latest captures and updates",
                    icon = SvIcons.history,
                    iconTint = Amber,
                    initiallyExpanded = false,
                ) {
                    if (recent.isEmpty()) {
                        Text("No memories in this project yet.", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    recent.forEach { m ->
                        MemoryCard(m) { onOpenMemory(m.str("id")) }
                        Spacer(Modifier.height(8.dp))
                    }
                }
                if (tags.isNotEmpty()) {
                    Spacer(Modifier.height(8.dp))
                    GlassCard(padding = 12.dp) {
                        Text("Vault tags", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        Spacer(Modifier.height(6.dp))
                        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                            tags.take(8).forEach { t -> Pill("${t.str("name")} · ${t.optInt("count")}", Cyan) }
                        }
                    }
                }
                Spacer(Modifier.height(24.dp))
            } else if (loading) {
                SkeletonList(4)
                LoadingRow("Assembling project context…")
            }
        }
    }

    if (showDelete) {
        ConfirmDialog(
            title = "Delete project?",
            message = "Memories keep their content but lose this project association.",
            confirmLabel = "Delete project",
            destructive = true,
            onConfirm = {
                showDelete = false
                runner.run({ busy = it }, { error = it }) {
                    repo.call("projects.delete", JSONObject().put("id", projectId))
                    onBack()
                }
            },
            onDismiss = { showDelete = false },
        )
    }
}
