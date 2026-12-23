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
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.secretvault.app.data.VaultRepository
import com.secretvault.app.data.arr
import com.secretvault.app.data.obj
import com.secretvault.app.data.objects
import com.secretvault.app.data.str
import org.json.JSONObject

/** Screen 6 of 17: Search. Hybrid encrypted retrieval with clear result scores. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun SearchScreen(repo: VaultRepository, onOpenMemory: (String) -> Unit, onBack: (() -> Unit)? = null) {
    val scope = rememberCoroutineScope()
    val runner = remember { ActionRunner(scope) }
    var query by remember { mutableStateOf("") }
    var mode by remember { mutableStateOf("hybrid") }
    var includeSensitive by remember { mutableStateOf(false) }
    var project by remember { mutableStateOf("") }
    var showProject by remember { mutableStateOf(false) }
    var loading by remember { mutableStateOf(false) }
    var searched by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var result by remember { mutableStateOf<JSONObject?>(null) }

    fun doSearch() {
        if (query.isBlank()) return
        runner.run({ loading = it }, { error = it }) {
            val args = JSONObject()
                .put("query", query)
                .put("mode", mode)
                .put("limit", 20)
                .put("include_sensitive", includeSensitive)
            if (project.isNotBlank()) args.put("project", project.trim())
            result = repo.call("search", args)
            searched = true
        }
    }

    SvScaffold(title = "Search", subtitle = "Hybrid encrypted retrieval", onBack = onBack) { padding ->
        LazyColumn(
            modifier = Modifier.fillMaxSize().padding(padding).padding(horizontal = 16.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            item {
                SvSearchField(
                    value = query,
                    onValueChange = { query = it },
                    placeholder = "Search memories and source references",
                    onSearch = { doSearch() },
                )
                Spacer(Modifier.height(10.dp))
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    listOf("hybrid", "keyword", "semantic").forEach { m ->
                        SvFilterChip(
                            text = m.replaceFirstChar { it.uppercase() },
                            selected = mode == m,
                            color = Violet,
                            onClick = { mode = m },
                        )
                    }
                    SvFilterChip(
                        text = "Sensitive",
                        selected = includeSensitive,
                        color = Rose,
                        onClick = { includeSensitive = !includeSensitive },
                    )
                    SvFilterChip(
                        text = if (project.isBlank()) "Project" else "Project · ${project.take(12)}",
                        selected = project.isNotBlank(),
                        color = Cyan,
                        onClick = { showProject = !showProject },
                    )
                }
                if (includeSensitive) {
                    Spacer(Modifier.height(4.dp))
                    Text(
                        "Sensitive records are included in this local search only. MCP clients also need memory:read:sensitive.",
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                if (showProject) {
                    Spacer(Modifier.height(8.dp))
                    SvTextField(project, { project = it }, "Project name (optional)")
                }
                Spacer(Modifier.height(10.dp))
                PrimaryButton("Search", modifier = Modifier.fillMaxWidth(), loading = loading, onClick = { doSearch() })
                ErrorBanner(error) { error = null }
                val r = result
                if (r != null && searched) {
                    Spacer(Modifier.height(6.dp))
                    GlassCard(padding = 12.dp) {
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                            IconTile(icon = SvIcons.search, tint = TilePurple, size = 34.dp, iconSize = 17.dp, corner = 11.dp)
                            Column(Modifier.weight(1f)) {
                                Text(
                                    "${r.arr("hits").length()} hit${if (r.arr("hits").length() == 1) "" else "s"}",
                                    style = MaterialTheme.typography.titleMedium,
                                )
                                Text(
                                    "${r.optLong("took_ms")} ms · ${r.str("mode")} · ${r.optInt("total_candidates")} candidates",
                                    style = MaterialTheme.typography.labelSmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                            Pill("LOCAL", Mint)
                        }
                    }
                }
                if (loading && result == null) {
                    Spacer(Modifier.height(4.dp))
                    SkeletonList(3)
                }
            }
            val hits = result?.arr("hits")?.objects().orEmpty()
            if (searched && hits.isEmpty() && !loading) {
                item {
                    EmptyState(
                        title = "No matches",
                        detail = "Try different keywords or another retrieval mode.",
                        icon = SvIcons.search,
                    )
                }
            }
            if (!searched && !loading) {
                item {
                    EmptyState(
                        title = "Find anything in your vault",
                        detail = "Keyword uses blind tokens; semantic uses local hashed n-gram vectors; hybrid blends both with recency and importance.",
                        icon = SvIcons.lightbulb,
                    )
                }
            }
            items(hits, key = { it.obj("memory").str("id") + it.optDouble("score") }) { hit ->
                val m = hit.obj("memory")
                val kind = m.str("kind", "note")
                GlassCard(onClick = { onOpenMemory(m.str("id")) }, accent = layerColor(m.str("layer")), padding = 12.dp) {
                    Row(verticalAlignment = Alignment.Top, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        IconTile(icon = kindIcon(kind), tint = kindColor(kind), size = 42.dp, iconSize = 21.dp, corner = 13.dp)
                        Column(Modifier.weight(1f)) {
                            Text(
                                m.str("title"),
                                style = MaterialTheme.typography.titleMedium,
                                maxLines = 2,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Spacer(Modifier.height(2.dp))
                            Text(
                                hit.str("snippet"),
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                maxLines = 3,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Spacer(Modifier.height(7.dp))
                            FlowRow(horizontalArrangement = Arrangement.spacedBy(5.dp), verticalArrangement = Arrangement.spacedBy(5.dp)) {
                                Pill("%.2f".format(hit.optDouble("score")), Violet)
                                Pill("lex %.2f".format(hit.optDouble("lexical_score")), Cyan)
                                Pill("vec %.2f".format(hit.optDouble("vector_score")), Mint)
                                Pill(m.str("layer").replace('_', ' '), layerColor(m.str("layer")))
                            }
                            val src = hit.obj("source")
                            val label = "Source: ${src.str("source_type")} ${src.str("source_ref")}".trim()
                            if (label != "Source:") {
                                Spacer(Modifier.height(5.dp))
                                Text(
                                    label,
                                    style = MaterialTheme.typography.labelSmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                        }
                        SvIcon(SvIcons.chevron_right, null, Modifier.size(20.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
            }
            item { Spacer(Modifier.height(20.dp)) }
        }
    }
}
