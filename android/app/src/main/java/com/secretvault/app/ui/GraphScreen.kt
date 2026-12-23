package com.secretvault.app.ui

import android.graphics.Paint
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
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
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.unit.dp
import com.secretvault.app.data.VaultRepository
import com.secretvault.app.data.arr
import com.secretvault.app.data.objects
import com.secretvault.app.data.str
import org.json.JSONObject
import kotlin.math.cos
import kotlin.math.min
import kotlin.math.sin

@Composable
fun GraphScreen(repo: VaultRepository, projectId: String?, onBack: () -> Unit, onOpenMemory: (String) -> Unit) {
    val scope = rememberCoroutineScope()
    val runner = remember { ActionRunner(scope) }
    var loading by remember { mutableStateOf(true) }
    var error by remember { mutableStateOf<String?>(null) }
    var graph by remember { mutableStateOf<JSONObject?>(null) }

    fun load() {
        runner.run({ loading = it }, { error = it }) {
            val args = JSONObject().put("max_nodes", 120).put("include_sensitive", true)
            if (!projectId.isNullOrBlank()) args.put("project_id", projectId)
            graph = repo.call("graph", args)
        }
    }
    LaunchedEffect(projectId) { load() }

    SvScaffold(title = "Knowledge graph", subtitle = "Projects · memories · decisions · concepts", onBack = onBack) { padding ->
        Column(
            modifier = Modifier.fillMaxSize().padding(padding).verticalScroll(rememberScrollState()).padding(horizontal = 16.dp),
        ) {
            ErrorBanner(error) { error = null }
            val g = graph
            if (g == null && loading) {
                SkeletonList(4)
                LoadingRow("Building graph…")
            }
            if (g != null) {
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Pill("${g.optInt("total_nodes")} nodes", Violet)
                    Pill("${g.optInt("total_edges")} edges", Cyan)
                    if (g.optBoolean("truncated")) Pill("truncated", Amber)
                    Pill("dashed = inferred", Amber)
                }
                Spacer(Modifier.height(10.dp))
                val labelArgb = MaterialTheme.colorScheme.onSurface.toArgb()
                GlassCard(accent = Violet) {
                    val nodes = g.arr("nodes").objects()
                    val edges = g.arr("edges").objects()
                    val positions = remember(nodes, edges) { layoutNodes(nodes) }
                    Canvas(modifier = Modifier.fillMaxWidth().height(360.dp)) {
                        val maxR = min(size.width, size.height) * 0.42f
                        val cx = size.width / 2f
                        val cy = size.height / 2f
                        fun point(nid: String): Offset? {
                            val p = positions[nid] ?: return null
                            return Offset(cx + p.first * maxR, cy + p.second * maxR)
                        }
                        val paint = Paint().apply {
                            isAntiAlias = true
                            textSize = 22f
                            color = labelArgb
                        }
                        edges.forEach { e ->
                            val a = point(e.str("from")) ?: return@forEach
                            val b = point(e.str("to")) ?: return@forEach
                            val inferred = e.optBoolean("inferred")
                            drawLine(
                                color = if (inferred) Amber.copy(alpha = 0.45f) else VioletBright.copy(alpha = 0.55f),
                                start = a, end = b,
                                strokeWidth = if (e.str("relation") == "belongs_to") 2.5f else 1.4f,
                            )
                        }
                        nodes.forEach { n ->
                            val p = point(n.str("id")) ?: return@forEach
                            val color = when (n.str("type")) {
                                "project" -> Cyan
                                "decision" -> Mint
                                "concept" -> Amber
                                "document" -> VioletBright
                                else -> Violet
                            }
                            val radius = if (n.str("type") == "project") 15f else 9f + (n.optDouble("weight").toFloat() * 3f)
                            drawCircle(color = color.copy(alpha = 0.9f), radius = radius, center = p)
                            if (n.optBoolean("inferred")) {
                                drawCircle(color = Amber, radius = radius + 3f, center = p, style = Stroke(width = 1.5f))
                            }
                            val label = n.str("label").take(18)
                            val tw = paint.measureText(label)
                            paint.alpha = 230
                            drawContext.canvas.nativeCanvas.drawText(label, p.x - tw / 2f, p.y + radius + 18f, paint)
                        }
                    }
                }
                Spacer(Modifier.height(10.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    LegendDot("Project", Cyan)
                    LegendDot("Decision", Mint)
                    LegendDot("Concept", Amber)
                    LegendDot("Memory", Violet)
                }
                SectionTitle("Nodes")
                val memories = g.arr("nodes").objects().filter { it.str("type") == "memory" || it.str("type") == "decision" || it.str("type") == "document" }
                if (memories.isEmpty()) EmptyState("Empty graph", "Capture memories in projects to see the graph.")
                memories.forEach { n ->
                    GlassCard(onClick = { onOpenMemory(n.str("id")) }, accent = when (n.str("type")) { "decision" -> Mint; "document" -> VioletBright; else -> Violet }) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Column(Modifier.weight(1f)) {
                                Text(n.str("label"), style = MaterialTheme.typography.titleMedium)
                                Text("${n.str("type")} · ${n.str("layer").replace('_', ' ')} · ${n.str("kind")}", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            }
                            if (n.optBoolean("locked")) Pill("locked", Amber)
                        }
                    }
                    Spacer(Modifier.height(8.dp))
                }
                Spacer(Modifier.height(20.dp))
            }
        }
    }
}

@Composable
private fun LegendDot(label: String, color: Color) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        Canvas(modifier = Modifier.size(10.dp)) { drawCircle(color) }
        Text(label, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

/** Deterministic radial layout: projects center, decisions/long-term inner ring, rest outer. */
private fun layoutNodes(nodes: List<JSONObject>): Map<String, Pair<Float, Float>> {
    val map = HashMap<String, Pair<Float, Float>>()
    val projects = nodes.filter { it.str("type") == "project" }
    val rest = nodes.filter { it.str("type") != "project" }
    projects.forEachIndexed { i, n ->
        val angle = (i.toDouble() / projects.size.coerceAtLeast(1)) * Math.PI * 2 - Math.PI / 2
        val r = if (projects.size <= 1) 0.0 else 0.28
        map[n.str("id")] = Pair((cos(angle) * r).toFloat(), (sin(angle) * r).toFloat())
    }
    val inner = rest.filter { it.str("layer") == "decision" || it.str("layer") == "long_term" || it.str("type") == "concept" }
    val outer = rest.filter { it !in inner }
    inner.forEachIndexed { i, n ->
        val angle = (i.toDouble() / inner.size.coerceAtLeast(1)) * Math.PI * 2 + 0.4
        map[n.str("id")] = Pair((cos(angle) * 0.55).toFloat(), (sin(angle) * 0.55).toFloat())
    }
    outer.forEachIndexed { i, n ->
        val angle = (i.toDouble() / outer.size.coerceAtLeast(1)) * Math.PI * 2 - 0.2
        map[n.str("id")] = Pair((cos(angle) * 0.94).toFloat(), (sin(angle) * 0.94).toFloat())
    }
    return map
}
