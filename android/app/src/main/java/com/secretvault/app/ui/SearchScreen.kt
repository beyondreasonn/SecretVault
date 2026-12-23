package com.secretvault.app.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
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
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.secretvault.app.data.VaultRepository
import com.secretvault.app.data.arr
import com.secretvault.app.data.obj
import com.secretvault.app.data.objects
import com.secretvault.app.data.str
import org.json.JSONObject

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun SearchScreen(repo: VaultRepository, onOpenMemory: (String) -> Unit) {
    val scope = rememberCoroutineScope()
    val runner = remember { ActionRunner(scope) }
    var query by remember { mutableStateOf("") }
    var mode by remember { mutableStateOf("hybrid") }
    var includeSensitive by remember { mutableStateOf(false) }
    var project by remember { mutableStateOf("") }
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

    SvScaffold(title = "Search", subtitle = "Hybrid encrypted retrieval") { padding ->
        LazyColumn(
            modifier = Modifier.fillMaxSize().padding(padding).padding(horizontal = 16.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            item {
                SvTextField(query, { query = it }, "Search memories and source references")
                Spacer(Modifier.height(8.dp))
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    listOf("keyword", "semantic", "hybrid").forEach { m ->
                        SvFilterChip(
                            text = m.replaceFirstChar { it.uppercase() },
                            selected = mode == m,
                            color = Violet,
                            onClick = { mode = m },
                        )
                    }
                }
                Spacer(Modifier.height(8.dp))
                SvTextField(project, { project = it }, "Project filter (optional)")
                Spacer(Modifier.height(4.dp))
                ToggleRow("Include sensitive", "Only applies to local searches; MCP clients need the sensitive scope", includeSensitive) { includeSensitive = it }
                PrimaryButton("Search", loading = loading, onClick = { doSearch() })
                ErrorBanner(error) { error = null }
                if (loading && result == null) SkeletonList(3)
                val r = result
                if (r != null && searched) {
                    Spacer(Modifier.height(4.dp))
                    Text(
                        "${r.arr("hits").length()} hit(s) · ${r.optLong("took_ms")} ms · ${r.str("mode")} · ${r.optInt("total_candidates")} candidates",
                        style = MaterialTheme.typography.labelMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    Spacer(Modifier.height(4.dp))
                }
            }
            val hits = result?.arr("hits")?.objects().orEmpty()
            if (searched && hits.isEmpty() && !loading) {
                item { EmptyState("No matches", "Try different keywords or a different retrieval mode.") }
            }
            items(hits, key = { it.obj("memory").str("id") + it.optDouble("score") }) { hit ->
                GlassCard(onClick = { onOpenMemory(hit.obj("memory").str("id")) }, accent = Violet) {
                    Row(modifier = Modifier.fillMaxWidth()) {
                        Column(modifier = Modifier.weight(1f)) {
                            Text(hit.obj("memory").str("title"), style = MaterialTheme.typography.titleMedium, maxLines = 2)
                            Spacer(Modifier.height(3.dp))
                            Text(hit.str("snippet"), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                    }
                    Spacer(Modifier.height(8.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        Pill("score %.2f".format(hit.optDouble("score")), Violet)
                        Pill("lex %.2f".format(hit.optDouble("lexical_score")), Cyan)
                        Pill("vec %.2f".format(hit.optDouble("vector_score")), Mint)
                        Pill(hit.obj("memory").str("layer"), layerColor(hit.obj("memory").str("layer")))
                    }
                    Spacer(Modifier.height(6.dp))
                    val src = hit.obj("source")
                    Text(
                        "Source: ${src.str("source_type")} ${src.str("source_ref")}".trim(),
                        style = MaterialTheme.typography.labelMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                    )
                }
            }
            item { Spacer(Modifier.height(20.dp)) }
        }
    }
}

