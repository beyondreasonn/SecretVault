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
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.secretvault.app.data.VaultRepository
import com.secretvault.app.data.objects
import com.secretvault.app.data.str
import org.json.JSONObject

private const val REVIEW_PAGE_SIZE = 100

/**
 * Review queue for AI-created and extracted knowledge. Confirming changes only
 * the local status; nothing is sent anywhere.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun ReviewScreen(repo: VaultRepository, onBack: () -> Unit, onOpenMemory: (String) -> Unit) {
    val scope = rememberCoroutineScope()
    val runner = remember { ActionRunner(scope) }
    val moreRunner = remember { ActionRunner(scope) }
    var tab by remember { mutableStateOf("review") }
    var loading by remember { mutableStateOf(true) }
    var loadingMore by remember { mutableStateOf(false) }
    var hasMore by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var memories by remember { mutableStateOf<List<JSONObject>>(emptyList()) }

    fun load() {
        moreRunner.cancel()
        loadingMore = false
        runner.run({ loading = it }, { error = it }) {
            memories = if (tab == "review") {
                val page = repo.callArray(
                    "memories.list",
                    JSONObject().put("status", "needs_review").put("limit", REVIEW_PAGE_SIZE).put("offset", 0),
                ).objects()
                hasMore = page.size >= REVIEW_PAGE_SIZE
                page
            } else {
                val decisions = repo.callArray(
                    "memories.list",
                    JSONObject().put("layer", "decision").put("limit", REVIEW_PAGE_SIZE).put("offset", 0),
                ).objects()
                val historical = repo.callArray(
                    "memories.list",
                    JSONObject().put("layer", "historical_decision").put("limit", REVIEW_PAGE_SIZE).put("offset", 0),
                ).objects()
                hasMore = decisions.size >= REVIEW_PAGE_SIZE || historical.size >= REVIEW_PAGE_SIZE
                (decisions + historical).sortedByDescending { it.optLong("updated_at") }
            }
        }
    }

    fun loadMore() {
        if (loading || loadingMore || !hasMore) return
        moreRunner.run({ loadingMore = it }, { error = it }) {
            if (tab == "review") {
                val page = repo.callArray(
                    "memories.list",
                    JSONObject()
                        .put("status", "needs_review")
                        .put("limit", REVIEW_PAGE_SIZE)
                        .put("offset", memories.size),
                ).objects()
                if (page.isEmpty()) {
                    hasMore = false
                } else {
                    memories = memories + page
                    hasMore = page.size >= REVIEW_PAGE_SIZE
                }
            } else {
                val decisionOffset = memories.count { it.str("layer") == "decision" }
                val historicalOffset = memories.count { it.str("layer") == "historical_decision" }
                val decisions = repo.callArray(
                    "memories.list",
                    JSONObject()
                        .put("layer", "decision")
                        .put("limit", REVIEW_PAGE_SIZE)
                        .put("offset", decisionOffset),
                ).objects()
                val historical = repo.callArray(
                    "memories.list",
                    JSONObject()
                        .put("layer", "historical_decision")
                        .put("limit", REVIEW_PAGE_SIZE)
                        .put("offset", historicalOffset),
                ).objects()
                val merged = memories + decisions + historical
                memories = merged.sortedByDescending { it.optLong("updated_at") }
                hasMore = decisions.size >= REVIEW_PAGE_SIZE || historical.size >= REVIEW_PAGE_SIZE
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

    SvScaffold(
        title = "Review",
        subtitle = "Confirm extracted knowledge locally",
        onBack = onBack,
    ) { padding ->
        LazyColumn(
            modifier = Modifier.fillMaxSize().padding(padding).padding(horizontal = 16.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            item {
                ErrorBanner(error) { error = null }
                Box(modifier = Modifier.fillMaxWidth()) {
                    HeroGlow(modifier = Modifier.size(150.dp).align(Alignment.TopEnd), color = Amber)
                    GlassCard(accent = if (tab == "decisions") Mint else Amber, padding = 16.dp) {
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                            IconTile(
                                icon = if (tab == "decisions") SvIcons.verified else SvIcons.task,
                                tint = if (tab == "decisions") Mint else Amber,
                                size = 44.dp,
                                iconSize = 22.dp,
                                corner = 14.dp,
                            )
                            Column(Modifier.weight(1f)) {
                                Text(
                                    if (tab == "review") "Review queue" else "Project decisions",
                                    style = MaterialTheme.typography.titleLarge,
                                )
                                Text(
                                    if (tab == "review") "AI-saved and extracted memories waiting for your confirmation."
                                    else "Extracted decisions, newest first.",
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                            Pill("${memories.size}", if (tab == "decisions") Mint else Amber)
                        }
                    }
                }
                Spacer(Modifier.height(10.dp))
                Row(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    SvFilterChip("Needs review", tab == "review", Amber) { tab = "review" }
                    SvFilterChip("Decisions", tab == "decisions", Mint) { tab = "decisions" }
                    Spacer(Modifier.weight(1f))
                    SmallActionLabel("Refresh", color = VioletBright) { load() }
                }
            }

            if (loading && memories.isEmpty()) {
                item {
                    SkeletonList(3)
                    LoadingRow("Loading review queue…")
                }
            } else if (memories.isEmpty()) {
                item {
                    EmptyState(
                        title = if (tab == "review") "Queue is clear" else "No decisions yet",
                        detail = if (tab == "review") {
                            "AI-saved memories and extracted decisions appear here for confirmation."
                        } else {
                            "Write “Decision: …” on its own line and it is extracted into a reviewable decision memory."
                        },
                        icon = if (tab == "review") SvIcons.check_circle else SvIcons.verified,
                    )
                }
            }

            items(memories, key = { it.str("id") + tab }) { m ->
                val layer = m.str("layer", "raw")
                val status = m.str("status", "needs_review")
                val kind = m.str("kind", "note")
                val accent = if (tab == "decisions") Mint else Amber
                GlassCard(onClick = { onOpenMemory(m.str("id")) }, accent = accent, padding = 14.dp) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.Top,
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        IconTile(
                            icon = if (layer.contains("decision")) SvIcons.verified else kindIcon(kind),
                            tint = accent,
                            size = 42.dp,
                            iconSize = 21.dp,
                            corner = 13.dp,
                        )
                        Column(Modifier.weight(1f)) {
                            Text(
                                privateTextOr(m.str("title", ""), "Untitled"),
                                style = MaterialTheme.typography.titleMedium,
                                maxLines = 2,
                                overflow = TextOverflow.Ellipsis,
                            )
                            val summary = m.str("summary")
                            if (summary.isNotBlank()) {
                                Spacer(Modifier.height(3.dp))
                                Text(
                                    privateText(summary),
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    maxLines = 4,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                            Spacer(Modifier.height(8.dp))
                            FlowRow(horizontalArrangement = Arrangement.spacedBy(5.dp), verticalArrangement = Arrangement.spacedBy(5.dp)) {
                                Pill(layer.replace('_', ' '), layerColor(layer))
                                Pill(status.replace('_', ' '), if (status == "confirmed") Mint else Amber)
                                if (m.str("source_type") == "derived") Pill("derived", VioletBright)
                                if (m.optBoolean("locked")) Pill("locked", Amber)
                            }
                            Spacer(Modifier.height(8.dp))
                            Row(
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(2.dp),
                                modifier = Modifier.fillMaxWidth(),
                            ) {
                                SecondaryButton("Confirm", Modifier.weight(1f)) { setStatus(m.str("id"), "confirmed") }
                                Spacer(Modifier.size(6.dp))
                                SecondaryButton("Archive", Modifier.weight(1f)) { setStatus(m.str("id"), "archived") }
                                if (layer.contains("decision")) {
                                    Spacer(Modifier.size(6.dp))
                                    SecondaryButton("Supersede", Modifier.weight(1f)) { setStatus(m.str("id"), "superseded") }
                                }
                            }
                        }
                        SvIcon(SvIcons.chevron_right, null, Modifier.size(20.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
            }
            if (hasMore) {
                item {
                    LoadMoreButton("Load more", memories.size, loadingMore) { loadMore() }
                }
            }
            item { Spacer(Modifier.height(20.dp)) }
        }
    }
}
