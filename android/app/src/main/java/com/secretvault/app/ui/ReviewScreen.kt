package com.secretvault.app.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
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
import androidx.compose.ui.unit.dp
import com.secretvault.app.data.VaultRepository
import com.secretvault.app.data.objects
import com.secretvault.app.data.str
import kotlinx.coroutines.launch
import org.json.JSONObject

@Composable
fun ReviewScreen(repo: VaultRepository, onOpenMemory: (String) -> Unit) {
    val scope = rememberCoroutineScope()
    val runner = remember { ActionRunner(scope) }
    var tab by remember { mutableStateOf("review") }
    var loading by remember { mutableStateOf(true) }
    var error by remember { mutableStateOf<String?>(null) }
    var memories by remember { mutableStateOf<List<JSONObject>>(emptyList()) }

    fun load() {
        runner.run({ loading = it }, { error = it }) {
            memories = if (tab == "review") {
                repo.callArray("memories.list", JSONObject().put("status", "needs_review").put("limit", 100)).objects()
            } else {
                val decisions = repo.callArray("memories.list", JSONObject().put("layer", "decision").put("limit", 100)).objects()
                val historical = repo.callArray("memories.list", JSONObject().put("layer", "historical_decision").put("limit", 100)).objects()
                (decisions + historical).sortedByDescending { it.optLong("updated_at") }
            }
        }
    }
    LaunchedEffect(tab) { load() }

    fun setStatus(id: String, status: String) {
        runner.run({ loading = it }, { error = it }) {
            val patch = JSONObject().put("status", status).put("change_reason", "review:$status")
            repo.call("memories.update", JSONObject().put("id", id).put("patch", patch))
            load()
        }
    }

    SvScaffold(title = "Review", subtitle = "Confirm AI-created and extracted knowledge") { padding ->
        Column(modifier = Modifier.fillMaxSize().padding(padding).padding(horizontal = 16.dp)) {
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Pill(
                    "Needs review",
                    if (tab == "review") Amber else MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.clickable { tab = "review" },
                )
                Pill(
                    "Decisions",
                    if (tab == "decisions") Mint else MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.clickable { tab = "decisions" },
                )
                Spacer(Modifier.weight(1f))
                Pill("${memories.size} items", Violet)
            }
            Spacer(Modifier.height(10.dp))
            ErrorBanner(error) { error = null }
            if (loading && memories.isEmpty()) {
                SkeletonList(3)
                LoadingRow("Loading review queue…")
            } else if (memories.isEmpty()) {
                EmptyState(
                    if (tab == "review") "Review queue is clear" else "No decisions yet",
                    if (tab == "review") "AI-saved memories and extracted decisions appear here for confirmation."
                    else "Write “Decision: …” on its own line and it will be extracted into a reviewable decision memory."
                )
            } else {
                LazyColumn(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    items(memories, key = { it.str("id") + tab }) { m ->
                        GlassCard(onClick = { onOpenMemory(m.str("id")) }, accent = if (tab == "decisions") Mint else Amber) {
                            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                                Pill(m.str("layer").replace('_', ' '), layerColor(m.str("layer")))
                                Pill(m.str("status").replace('_', ' '), if (m.str("status") == "confirmed") Mint else Amber)
                                if (m.str("source_type") == "derived") Pill("derived", VioletBright)
                                if (m.optBoolean("locked")) Pill("locked", Amber)
                            }
                            Spacer(Modifier.height(6.dp))
                            Text(m.str("title"), style = MaterialTheme.typography.titleMedium)
                            Spacer(Modifier.height(2.dp))
                            Text(m.str("summary"), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 4)
                            Spacer(Modifier.height(6.dp))
                            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                                TextButton(onClick = { setStatus(m.str("id"), "confirmed") }) { Text("Confirm", color = Mint) }
                                TextButton(onClick = { setStatus(m.str("id"), "archived") }) { Text("Archive", color = MaterialTheme.colorScheme.onSurfaceVariant) }
                                if (m.str("layer").contains("decision")) {
                                    TextButton(onClick = { setStatus(m.str("id"), "superseded") }) { Text("Supersede", color = Amber) }
                                }
                                Spacer(Modifier.weight(1f))
                                TextButton(onClick = { onOpenMemory(m.str("id")) }) { Text("Open") }
                            }
                        }
                    }
                    item { Spacer(Modifier.height(20.dp)) }
                }
            }
        }
    }
}
