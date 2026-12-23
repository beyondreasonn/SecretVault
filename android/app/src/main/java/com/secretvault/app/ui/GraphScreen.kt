package com.secretvault.app.ui

import android.graphics.Paint
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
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
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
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
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.secretvault.app.data.VaultRepository
import com.secretvault.app.data.arr
import com.secretvault.app.data.objects
import com.secretvault.app.data.str
import org.json.JSONObject
import kotlin.math.cos
import kotlin.math.min
import kotlin.math.sin

/** Screen 9 of 17: Knowledge Graph. Glowing orbital graph from real Rust data. */
@OptIn(ExperimentalLayoutApi::class)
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

    SvScaffold(
        title = "Knowledge Graph",
        subtitle = "Projects · memories · decisions · concepts",
        onBack = onBack,
        actions = {
            SvGlassIconButton(icon = SvIcons.refresh, contentDescription = "Refresh graph", onClick = { load() })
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
            val g = graph
            if (g == null && loading) {
                SkeletonList(4)
                LoadingRow("Building graph…")
            }
            if (g != null) {
                val nodes = g.arr("nodes").objects()
                val edges = g.arr("edges").objects()
                FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Pill("${g.optInt("total_nodes")} nodes", Violet)
                    Pill("${g.optInt("total_edges")} edges", Cyan)
                    if (g.optBoolean("truncated")) Pill("truncated", Amber)
                    Pill("inferred = amber", Amber)
                }
                Spacer(Modifier.height(10.dp))
                GlassCard(accent = Violet, padding = 10.dp) {
                    // The graph canvas is always deep violet, so labels use a fixed light ink
                    // that stays readable in both dark and light app themes.
                    val labelArgb = Color(0xFFF7F3FF).toArgb()
                    val positions = remember(nodes, edges) { layoutNodes(nodes) }
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(360.dp)
                            .clip(RoundedCornerShape(20.dp))
                            .background(
                                Brush.radialGradient(
                                    listOf(Color(0xFF2A1760), Color(0xFF120B28), Color(0xFF090614)),
                                )
                            ),
                    ) {
                        Canvas(modifier = Modifier.fillMaxSize()) {
                            val maxR = min(size.width, size.height) * 0.40f
                            val cx = size.width / 2f
                            val cy = size.height / 2f
                            // Orbit rings and central glow.
                            drawCircle(
                                brush = Brush.radialGradient(
                                    listOf(Violet.copy(alpha = 0.28f), Violet.copy(alpha = 0.07f), Color.Transparent),
                                    center = Offset(cx, cy),
                                    radius = maxR * 1.45f,
                                ),
                                radius = maxR * 1.45f,
                                center = Offset(cx, cy),
                            )
                            listOf(0.55f, 0.94f, 1.22f).forEach { r ->
                                drawCircle(
                                    color = VioletBright.copy(alpha = 0.15f),
                                    radius = maxR * r,
                                    center = Offset(cx, cy),
                                    style = Stroke(width = 1.2.dp.toPx()),
                                )
                            }
                            val stars = listOf(0.12f to 0.16f, 0.84f to 0.12f, 0.2f to 0.82f, 0.76f to 0.86f, 0.5f to 0.08f, 0.92f to 0.5f, 0.08f to 0.55f)
                            stars.forEach { (x, y) ->
                                drawCircle(Color.White.copy(alpha = 0.35f), radius = 1.2.dp.toPx(), center = Offset(size.width * x, size.height * y))
                            }
                            fun point(nid: String): Offset? {
                                val p = positions[nid] ?: return null
                                return Offset(cx + p.first * maxR, cy + p.second * maxR)
                            }
                            val paint = Paint().apply {
                                isAntiAlias = true
                                textSize = 11.dp.toPx()
                                typeface = android.graphics.Typeface.create(android.graphics.Typeface.DEFAULT, android.graphics.Typeface.BOLD)
                                color = labelArgb
                            }
                            edges.forEach { e ->
                                val a = point(e.str("from")) ?: return@forEach
                                val b = point(e.str("to")) ?: return@forEach
                                val inferred = e.optBoolean("inferred")
                                val color = if (inferred) Amber else VioletBright
                                // Soft glow under the edge, then crisp core stroke.
                                drawLine(
                                    color = color.copy(alpha = 0.16f),
                                    start = a,
                                    end = b,
                                    strokeWidth = 6.dp.toPx(),
                                    cap = StrokeCap.Round,
                                )
                                drawLine(
                                    color = color.copy(alpha = if (inferred) 0.45f else 0.58f),
                                    start = a,
                                    end = b,
                                    strokeWidth = if (e.str("relation") == "belongs_to") 2.4.dp.toPx() else 1.3.dp.toPx(),
                                    cap = StrokeCap.Round,
                                )
                            }
                            nodes.forEach { n ->
                                val p = point(n.str("id")) ?: return@forEach
                                val type = n.str("type")
                                val color = when (type) {
                                    "project" -> Cyan
                                    "decision" -> Mint
                                    "concept" -> Amber
                                    "document" -> VioletBright
                                    else -> VioletPink
                                }
                                val radius = (if (type == "project") 14f else 7f + (n.optDouble("weight").toFloat() * 3f)).dp.toPx()
                                drawCircle(
                                    brush = Brush.radialGradient(
                                        listOf(color.copy(alpha = 0.42f), Color.Transparent),
                                        center = p,
                                        radius = radius * 3.1f,
                                    ),
                                    radius = radius * 3.1f,
                                    center = p,
                                )
                                drawCircle(color = color, radius = radius, center = p)
                                drawCircle(color = Color.White.copy(alpha = 0.65f), radius = radius * 0.36f, center = p)
                                if (n.optBoolean("inferred")) {
                                    drawCircle(color = Amber, radius = radius + 3.5.dp.toPx(), center = p, style = Stroke(width = 1.5.dp.toPx()))
                                }
                                val typeLabel = when (type) {
                                    "project" -> n.str("label").take(14)
                                    "decision", "concept", "document" -> n.str("label").take(16)
                                    else -> ""
                                }
                                if (typeLabel.isNotEmpty()) {
                                    val tw = paint.measureText(typeLabel)
                                    paint.alpha = 225
                                    drawContext.canvas.nativeCanvas.drawText(
                                        typeLabel,
                                        p.x - tw / 2f,
                                        p.y + radius + 16.dp.toPx(),
                                        paint,
                                    )
                                }
                            }
                        }
                    }
                    Spacer(Modifier.height(10.dp))
                    FlowRow(
                        modifier = Modifier.padding(horizontal = 4.dp, vertical = 2.dp),
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        LegendDot("Project", Cyan)
                        LegendDot("Decision", Mint)
                        LegendDot("Concept", Amber)
                        LegendDot("Document", VioletBright)
                        LegendDot("Memory", VioletPink)
                    }
                }
                Spacer(Modifier.height(10.dp))
                SectionHeader("Memories & documents")
                val memories = nodes.filter { it.str("type") == "memory" || it.str("type") == "decision" || it.str("type") == "document" }
                if (memories.isEmpty()) {
                    EmptyState("Empty graph", "Capture memories in projects to see the graph.", icon = SvIcons.graph)
                }
                memories.forEach { n ->
                    val type = n.str("type")
                    val accent = when (type) {
                        "decision" -> Mint
                        "document" -> TileBlue
                        else -> kindColor(n.str("kind"))
                    }
                    GlassCard(onClick = { onOpenMemory(n.str("id")) }, accent = accent, padding = 12.dp) {
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            IconTile(
                                icon = when (type) {
                                    "decision" -> SvIcons.verified
                                    "document" -> SvIcons.document
                                    else -> kindIcon(n.str("kind"))
                                },
                                tint = accent,
                                size = 42.dp,
                                iconSize = 21.dp,
                                corner = 13.dp,
                            )
                            Column(Modifier.weight(1f)) {
                                Text(n.str("label"), style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                Text(
                                    "$type · ${n.str("layer").replace('_', ' ')} · ${n.str("kind")}",
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                            if (n.optBoolean("locked")) Pill("locked", Amber)
                            SvIcon(SvIcons.chevron_right, null, Modifier.size(20.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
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
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
        Canvas(modifier = Modifier.size(10.dp)) { drawCircle(color) }
        Text(label, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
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
