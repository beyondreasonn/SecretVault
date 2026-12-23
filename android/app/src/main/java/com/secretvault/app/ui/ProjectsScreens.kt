package com.secretvault.app.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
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
import androidx.compose.ui.unit.dp
import com.secretvault.app.data.VaultRepository
import com.secretvault.app.data.arr
import com.secretvault.app.data.obj
import com.secretvault.app.data.objects
import com.secretvault.app.data.str
import kotlinx.coroutines.launch
import org.json.JSONObject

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

    fun load() {
        runner.run({ loading = it }, { error = it }) {
            projects = repo.callArray("projects.list").objects()
        }
    }
    LaunchedEffect(Unit) { load() }

    SvScaffold(title = "Projects", subtitle = "Scoped knowledge spaces") { padding ->
        Column(modifier = Modifier.fillMaxSize().padding(padding).padding(horizontal = 16.dp)) {
            ErrorBanner(error) { error = null }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                PrimaryButton("New project", Modifier.weight(1f), onClick = { showCreate = true })
                SecondaryButton("Refresh", Modifier.weight(1f), onClick = { load() })
            }
            Spacer(Modifier.height(8.dp))
            if (loading && projects.isEmpty()) {
                SkeletonList(3)
            } else if (projects.isEmpty()) {
                EmptyState("No projects", "Group memories by project for context assembly and graph views.")
            } else {
                LazyColumn(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    items(projects, key = { it.str("id") }) { p ->
                        val accent = parseHexColor(p.str("color", "#8B5CF6"))
                        GlassCard(onClick = { onOpenProject(p.str("id")) }, accent = accent) {
                            Row(modifier = Modifier.fillMaxWidth(), verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
                                Column(Modifier.weight(1f)) {
                                    Text(p.str("name"), style = MaterialTheme.typography.titleLarge)
                                    if (p.str("description").isNotBlank()) {
                                        Text(p.str("description"), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                                    }
                                }
                                Column(horizontalAlignment = androidx.compose.ui.Alignment.End) {
                                    Pill("${p.optInt("memory_count")} memories", accent)
                                    Spacer(Modifier.height(3.dp))
                                    Pill("${p.optInt("decision_count")} decisions", Mint)
                                }
                            }
                            Spacer(Modifier.height(6.dp))
                            Text(relativeTime(p.optLong("updated_at")), style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                    }
                    item { Spacer(Modifier.height(20.dp)) }
                }
            }
        }
    }

    if (showCreate) {
        androidx.compose.material3.AlertDialog(
            onDismissRequest = { showCreate = false },
            title = { Text("New project", style = MaterialTheme.typography.titleLarge) },
            text = {
                Column {
                    SvTextField(name, { name = it }, "Name")
                    Spacer(Modifier.height(8.dp))
                    SvTextField(description, { description = it }, "Description", singleLine = false, minLines = 2, maxLines = 4)
                    Spacer(Modifier.height(8.dp))
                    SvTextField(color, { color = it }, "Accent color (#RRGGBB)")
                    Spacer(Modifier.height(8.dp))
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
                TextButton(onClick = {
                    if (name.isBlank()) { error = "Project name is required"; showCreate = false; return@TextButton }
                    runner.run({ saving = it }, { error = it }) {
                        repo.call("projects.create", JSONObject().put("name", name.trim()).put("description", description).put("color", color.trim()))
                        showCreate = false
                        name = ""; description = ""; color = "#8B5CF6"
                        load()
                    }
                }) { Text(if (saving) "Creating…" else "Create") }
            },
            dismissButton = { TextButton(onClick = { showCreate = false }) { Text("Cancel") } },
            containerColor = MaterialTheme.colorScheme.surface,
        )
    }
}

fun parseHexColor(hex: String, fallback: androidx.compose.ui.graphics.Color = Violet): androidx.compose.ui.graphics.Color {
    return try {
        val clean = hex.trim().removePrefix("#")
        if (clean.length == 6) androidx.compose.ui.graphics.Color(android.graphics.Color.parseColor("#$clean")) else fallback
    } catch (_: Exception) {
        fallback
    }
}

@Composable
fun ProjectDetailScreen(repo: VaultRepository, projectId: String, onBack: () -> Unit, onOpenMemory: (String) -> Unit, onOpenGraph: (String) -> Unit) {
    val scope = rememberCoroutineScope()
    val runner = remember { ActionRunner(scope) }
    var loading by remember { mutableStateOf(true) }
    var error by remember { mutableStateOf<String?>(null) }
    var context by remember { mutableStateOf<JSONObject?>(null) }
    var busy by remember { mutableStateOf(false) }
    var showDelete by remember { mutableStateOf(false) }

    fun load() {
        runner.run({ loading = it }, { error = it }) {
            context = repo.call("project.context", JSONObject().put("project_id", projectId).put("limit", 20).put("include_sensitive", true))
        }
    }
    LaunchedEffect(projectId) { load() }

    SvScaffold(title = context?.obj("project")?.str("name") ?: "Project", subtitle = "Project context", onBack = onBack) { padding ->
        Column(
            modifier = Modifier.fillMaxSize().padding(padding).verticalScroll(rememberScrollState()).padding(horizontal = 16.dp),
        ) {
            ErrorBanner(error) { error = null }
            val ctx = context
            if (ctx != null) {
                val p = ctx.optJSONObject("project") ?: JSONObject()
                run {
                    Text(p.str("name"), style = MaterialTheme.typography.headlineMedium)
                    if (p.str("description").isNotBlank()) {
                        Text(p.str("description"), style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    Spacer(Modifier.height(8.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        Pill("${p.optInt("memory_count")} memories", parseHexColor(p.str("color", "#8B5CF6")))
                        Pill("${p.optInt("decision_count")} decisions", Mint)
                    }
                }
                Spacer(Modifier.height(10.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                    PrimaryButton("View graph", Modifier.weight(1f), onClick = { onOpenGraph(projectId) })
                    SecondaryButton("Refresh", Modifier.weight(1f), onClick = { load() })
                }
                Spacer(Modifier.height(6.dp))
                SecondaryButton("Delete project (memories kept)", modifier = Modifier.fillMaxWidth(), onClick = { showDelete = true })

                SectionTitle("Assembled context")
                GlassCard(accent = Violet) {
                    Text(ctx.str("context_text"), style = MaterialTheme.typography.bodyMedium)
                }

                val decisions = ctx.arr("decisions").objects()
                SectionTitle("Decisions (${decisions.size})")
                if (decisions.isEmpty()) Text("No decisions extracted for this project yet.", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                decisions.forEach { m -> MemoryCard(m) { onOpenMemory(m.str("id")) }; Spacer(Modifier.height(8.dp)) }

                val longTerm = ctx.arr("long_term").objects()
                SectionTitle("Long-term knowledge (${longTerm.size})")
                if (longTerm.isEmpty()) Text("No long-term memories yet.", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                longTerm.forEach { m -> MemoryCard(m) { onOpenMemory(m.str("id")) }; Spacer(Modifier.height(8.dp)) }

                val recent = ctx.arr("memories").objects()
                SectionTitle("Recent material (${recent.size})")
                if (recent.isEmpty()) Text("No memories in this project yet.", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                recent.forEach { m -> MemoryCard(m) { onOpenMemory(m.str("id")) }; Spacer(Modifier.height(8.dp)) }

                val tags = ctx.arr("tags").objects()
                if (tags.isNotEmpty()) {
                    SectionTitle("Vault tags")
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        tags.take(6).forEach { t -> Pill("${t.str("name")} · ${t.optInt("count")}", Cyan) }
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
