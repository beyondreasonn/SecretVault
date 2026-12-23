package com.secretvault.app.ui

import android.graphics.Paint
import android.graphics.Typeface
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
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
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import com.secretvault.app.data.VaultRepository
import com.secretvault.app.data.arr
import com.secretvault.app.data.obj
import com.secretvault.app.data.objects
import com.secretvault.app.data.str
import kotlinx.coroutines.delay
import org.json.JSONArray
import org.json.JSONObject
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.max
import kotlin.math.min
import kotlin.math.sin
import kotlin.math.sqrt

private val GRAPH_TYPES = listOf("project", "decision", "document", "concept", "person", "memory")
private val GRAPH_PALETTE = listOf("#8B5CF6", "#22D3EE", "#34D399", "#FBBF24", "#FB7185", "#C4A7FF")

private data class GraphPrefs(
    val layout: String = "force",
    val nodeSize: Float = 1f,
    val edgeThickness: Float = 1f,
    val edgeOpacity: Float = 0.62f,
    val edgeStyle: String = "curved",
    val showLabels: Boolean = true,
    val showEdgeLabels: Boolean = false,
    val animate: Boolean = true,
    val background: String = "aurora",
    val colorScheme: String = "violet",
    val accent: String = "#8B5CF6",
    val nodeColors: Map<String, String> = emptyMap(),
    val hiddenTypes: Set<String> = emptySet(),
) {
    fun toJson(): JSONObject {
        val colors = JSONObject()
        nodeColors.forEach { (k, v) -> colors.put(k, v) }
        return JSONObject()
            .put("layout", layout)
            .put("node_size", nodeSize.toDouble())
            .put("edge_thickness", edgeThickness.toDouble())
            .put("edge_opacity", edgeOpacity.toDouble())
            .put("edge_style", edgeStyle)
            .put("show_labels", showLabels)
            .put("show_edge_labels", showEdgeLabels)
            .put("animate", animate)
            .put("background", background)
            .put("color_scheme", colorScheme)
            .put("accent", accent)
            .put("node_colors", colors)
            .put("hidden_types", JSONArray(hiddenTypes.toList()))
    }

    companion object {
        fun fromJson(o: JSONObject?): GraphPrefs {
            if (o == null) return GraphPrefs()
            val colors = mutableMapOf<String, String>()
            val colorObj = o.optJSONObject("node_colors")
            colorObj?.keys()?.forEach { key ->
                val v = colorObj.optString(key)
                if (v.isNotBlank()) colors[key] = v
            }
            val hidden = mutableSetOf<String>()
            val hiddenArr = o.optJSONArray("hidden_types")
            if (hiddenArr != null) {
                for (i in 0 until hiddenArr.length()) {
                    val v = hiddenArr.optString(i)
                    if (v.isNotBlank()) hidden.add(v)
                }
            }
            return GraphPrefs(
                layout = o.optString("layout", "force").ifBlank { "force" },
                nodeSize = o.optDouble("node_size", 1.0).toFloat().coerceIn(0.5f, 2.2f),
                edgeThickness = o.optDouble("edge_thickness", 1.0).toFloat().coerceIn(0.4f, 3f),
                edgeOpacity = o.optDouble("edge_opacity", 0.62).toFloat().coerceIn(0.08f, 1f),
                edgeStyle = o.optString("edge_style", "curved").ifBlank { "curved" },
                showLabels = o.optBoolean("show_labels", true),
                showEdgeLabels = o.optBoolean("show_edge_labels", false),
                animate = o.optBoolean("animate", true),
                background = o.optString("background", "aurora").ifBlank { "aurora" },
                colorScheme = o.optString("color_scheme", "violet").ifBlank { "violet" },
                accent = o.optString("accent", "#8B5CF6").ifBlank { "#8B5CF6" },
                nodeColors = colors,
                hiddenTypes = hidden,
            )
        }
    }
}

/**
 * Knowledge graph screen with Rust-persisted per-project preferences.
 * Project and global scopes are explicit and never share state. Rust performs
 * graph queries, isolation and preference validation; Compose only draws and
 * edits presentation preferences. Locked and sensitive memories stay excluded.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun GraphScreen(
    repo: VaultRepository,
    projectId: String?,
    onBack: (() -> Unit)?,
    onOpenMemory: (String) -> Unit,
    onOpenGlobalGraph: (() -> Unit)? = null,
) {
    val scope = rememberCoroutineScope()
    val runner = remember { ActionRunner(scope) }
    var loading by remember { mutableStateOf(true) }
    var error by remember { mutableStateOf<String?>(null) }
    var prefError by remember { mutableStateOf<String?>(null) }
    var graph by remember { mutableStateOf<JSONObject?>(null) }
    var selectedId by remember { mutableStateOf<String?>(null) }
    var zoom by remember { mutableStateOf(1f) }
    var pan by remember { mutableStateOf(Offset.Zero) }
    var canvasSize by remember { mutableStateOf(IntSize.Zero) }
    var prefs by remember { mutableStateOf(GraphPrefs()) }
    var persistedPrefs by remember { mutableStateOf(GraphPrefs()) }
    var prefsReady by remember { mutableStateOf(false) }
    var query by remember { mutableStateOf("") }
    var focusSelected by remember { mutableStateOf(false) }
    var colorTarget by remember { mutableStateOf("memory") }

    val baseArgs = remember(projectId) {
        JSONObject().apply {
            if (!projectId.isNullOrBlank()) {
                put("scope", "project").put("project_id", projectId)
            } else {
                put("scope", "global")
            }
        }
    }

    fun load() {
        runner.run({ loading = it }, { error = it }) {
            prefsReady = false
            val graphArgs = JSONObject(baseArgs.toString())
                .put("max_nodes", 500)
                .put("include_sensitive", false)
                .put("include_locked", false)
            val loadedGraph = repo.call("graph", graphArgs)
            val prefRes = repo.call("graph.preferences.get", JSONObject(baseArgs.toString()))
            val loadedPrefs = GraphPrefs.fromJson(prefRes.obj("preferences"))
            persistedPrefs = loadedPrefs
            prefs = loadedPrefs
            graph = loadedGraph
            prefsReady = true
        }
    }

    LaunchedEffect(projectId) {
        selectedId = null
        query = ""
        focusSelected = false
        zoom = 1f
        pan = Offset.Zero
        graph = null
        error = null
        prefError = null
        prefs = GraphPrefs()
        persistedPrefs = GraphPrefs()
        load()
    }

    // Persist presentation preferences through Rust after brief debounce.
    LaunchedEffect(prefs, prefsReady, projectId) {
        if (!prefsReady || prefs == persistedPrefs) return@LaunchedEffect
        delay(350)
        try {
            val saveArgs = JSONObject(baseArgs.toString()).put("preferences", prefs.toJson())
            repo.call("graph.preferences.save", saveArgs)
            persistedPrefs = prefs
            prefError = null
        } catch (e: Exception) {
            prefError = e.message ?: "Could not save graph preferences"
        }
    }

    val g = graph
    val isProjectScope = !projectId.isNullOrBlank()
    val allNodes = remember(g) { g?.arr("nodes")?.objects().orEmpty() }
    val allEdges = remember(g) { g?.arr("edges")?.objects().orEmpty() }

    val typeFiltered = remember(allNodes, allEdges, prefs.hiddenTypes) {
        val nodes = allNodes.filter { it.str("type") !in prefs.hiddenTypes }
        val ids = nodes.map { it.str("id") }.toHashSet()
        nodes to allEdges.filter { it.str("from") in ids && it.str("to") in ids }
    }
    val relatedIds = remember(typeFiltered.second, selectedId) {
        val sel = selectedId
        if (sel == null) emptySet() else {
            val out = mutableSetOf(sel)
            typeFiltered.second.forEach { e ->
                if (e.str("from") == sel) out.add(e.str("to"))
                if (e.str("to") == sel) out.add(e.str("from"))
            }
            out
        }
    }
    val visibleNodes = remember(typeFiltered.first, typeFiltered.second, query, focusSelected, selectedId) {
        val q = query.trim().lowercase()
        typeFiltered.first.filter { n ->
            val matchesFocus = !focusSelected || selectedId == null || n.str("id") in relatedIds
            val matchesQuery = q.isEmpty() || n.str("label").lowercase().contains(q) ||
                n.str("type").lowercase().contains(q) || n.str("kind").lowercase().contains(q)
            matchesFocus && matchesQuery
        }
    }
    val visibleIds = remember(visibleNodes) { visibleNodes.map { it.str("id") }.toHashSet() }
    val visibleEdges = remember(typeFiltered.second, visibleIds, focusSelected, selectedId) {
        typeFiltered.second.filter { e ->
            val from = e.str("from")
            val to = e.str("to")
            from in visibleIds && to in visibleIds &&
                (!focusSelected || selectedId == null || from == selectedId || to == selectedId)
        }
    }
    val positions = remember(visibleNodes, visibleEdges, prefs.layout) {
        layoutNodes(visibleNodes, visibleEdges, prefs.layout)
    }
    val memoryNodes = remember(visibleNodes) { visibleNodes.filter { isMemoryNode(it) } }
    val selectedNode = selectedId?.let { id -> visibleNodes.firstOrNull { it.str("id") == id } }
    val projectName = g?.str("project_name").orEmpty().ifBlank { "Loading…" }
    val scopeLabel = if (isProjectScope) "Project graph" else "Global graph"
    val subtitle = if (isProjectScope) {
        if (g == null) "Isolated project graph" else projectName
    } else {
        "Optional overview across projects"
    }
    val density = LocalDensity.current
    val hitRadius = with(density) { 26.dp.toPx() }
    val labelPaint = remember {
        Paint().apply {
            isAntiAlias = true
            typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
            color = Color(0xFFF7F3FF).toArgb()
        }
    }
    val edgePaint = remember {
        Paint().apply {
            isAntiAlias = true
            typeface = Typeface.create(Typeface.DEFAULT, Typeface.NORMAL)
            color = Color(0xFFD9CCFF).toArgb()
            textAlign = Paint.Align.CENTER
        }
    }
    val effectiveAnimate = prefs.animate && !LocalAppSettings.current.reduceMotion && selectedId != null
    val pulseState = rememberPulseState(effectiveAnimate)

    fun applyPrefs(updated: GraphPrefs) { prefs = updated }
    fun resetView() { zoom = 1f; pan = Offset.Zero }

    SvScaffold(
        title = scopeLabel,
        subtitle = subtitle,
        onBack = onBack,
        actions = {
            SvGlassIconButton(icon = SvIcons.refresh, contentDescription = "Refresh graph", onClick = { load() })
        },
    ) { padding ->
        LazyColumn(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding)
                .padding(horizontal = 16.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            item {
                ErrorBanner(error ?: prefError) {
                    if (error != null) error = null
                    prefError = null
                }
                if (g == null && loading) {
                    SkeletonList(4)
                    LoadingRow("Building graph…")
                } else if (g == null && error != null) {
                    Spacer(Modifier.height(6.dp))
                    PrimaryButton("Try again", Modifier.fillMaxWidth(), onClick = { load() })
                }
            }

            if (g != null) {
                item {
                    FlowRow(
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Pill(if (isProjectScope) "Project scope" else "Global scope", if (isProjectScope) Cyan else VioletBright)
                        Pill("${visibleNodes.size} shown", Violet)
                        Pill("${visibleEdges.size} links", Cyan)
                        Pill("${(zoom * 100).toInt()}% zoom", Mint)
                        if (g.optBoolean("truncated")) Pill("showing ${allNodes.size} of ${g.optInt("total_nodes")}", Amber)
                        Pill("locked & sensitive hidden", Amber)
                    }
                    Spacer(Modifier.height(10.dp))

                    SvTextField(
                        value = query,
                        onValueChange = { query = it },
                        label = "Search graph",
                        leadingIcon = SvIcons.search,
                        trailingIcon = if (query.isNotBlank()) {
                            {
                                SmallActionLabel("Clear", color = VioletBright) { query = "" }
                            }
                        } else null,
                    )
                    Spacer(Modifier.height(8.dp))
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        GRAPH_TYPES.forEach { type ->
                            val shown = type !in prefs.hiddenTypes
                            SvFilterChip(
                                text = type.replaceFirstChar { it.uppercase() },
                                selected = shown,
                                color = nodeColor(type, prefs),
                                onClick = {
                                    val hidden = if (shown) prefs.hiddenTypes + type else prefs.hiddenTypes - type
                                    applyPrefs(prefs.copy(hiddenTypes = hidden))
                                },
                            )
                        }
                    }
                    Spacer(Modifier.height(10.dp))

                    GlassCard(accent = if (isProjectScope) Cyan else Violet, padding = 10.dp) {
                        BoxWithConstraints(modifier = Modifier.fillMaxWidth()) {
                            val canvasHeight = maxWidth.coerceIn(270.dp, 430.dp)
                            val canvasBrush = graphBackground(prefs)
                            Box(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .height(canvasHeight)
                                    .clip(RoundedCornerShape(20.dp))
                                    .background(canvasBrush)
                                    .onSizeChanged { canvasSize = it }
                                    .semantics {
                                        contentDescription =
                                            "Interactive knowledge graph with ${visibleNodes.size} visible nodes and ${visibleEdges.size} links. Drag to pan, pinch to zoom, and tap a node to select it."
                                    }
                                    .pointerInput(visibleNodes, positions, hitRadius, prefs.nodeSize) {
                                        detectTapGestures { tap ->
                                            val w = canvasSize.width.toFloat()
                                            val h = canvasSize.height.toFloat()
                                            if (w > 0f && h > 0f) {
                                                val cx = w / 2f + pan.x
                                                val cy = h / 2f + pan.y
                                                val baseR = min(w, h) * 0.38f * zoom
                                                var bestId: String? = null
                                                var bestDist = hitRadius * hitRadius
                                                for (n in visibleNodes) {
                                                    val p = positions[n.str("id")] ?: continue
                                                    val px = cx + p.first * baseR
                                                    val py = cy + p.second * baseR
                                                    val dx = tap.x - px
                                                    val dy = tap.y - py
                                                    val d2 = dx * dx + dy * dy
                                                    if (d2 <= bestDist) {
                                                        bestDist = d2
                                                        bestId = n.str("id")
                                                    }
                                                }
                                                selectedId = bestId
                                                if (bestId == null) focusSelected = false
                                            }
                                        }
                                    }
                                    .pointerInput(Unit) {
                                        detectTransformGestures { _, panChange, zoomChange, _ ->
                                            zoom = (zoom * zoomChange).coerceIn(0.55f, 3.6f)
                                            pan = Offset(pan.x + panChange.x, pan.y + panChange.y)
                                        }
                                    },
                            ) {
                                Canvas(modifier = Modifier.fillMaxSize()) {
                                    val w = size.width
                                    val h = size.height
                                    val cx = w / 2f + pan.x
                                    val cy = h / 2f + pan.y
                                    val baseR = min(w, h) * 0.38f * zoom
                                    val heavy = visibleEdges.size > 180
                                    val dense = visibleNodes.size > 55
                                    val pulse = pulseState.value

                                    // Subtle background detail tied to the chosen palette.
                                    if (prefs.background == "aurora") {
                                        listOf(0.92f, 1.26f, 1.56f).forEach { r ->
                                            drawCircle(
                                                color = VioletBright.copy(alpha = 0.10f),
                                                radius = baseR * r,
                                                center = Offset(cx, cy),
                                                style = Stroke(width = 1.dp.toPx()),
                                            )
                                        }
                                    }
                                    val starAlpha = when (prefs.background) {
                                        "graphite" -> 0.12f
                                        "obsidian" -> 0.20f
                                        else -> 0.28f
                                    }
                                    val stars = listOf(
                                        0.12f to 0.16f, 0.84f to 0.12f, 0.2f to 0.82f, 0.76f to 0.86f,
                                        0.5f to 0.08f, 0.92f to 0.5f, 0.08f to 0.55f,
                                    )
                                    stars.forEach { (x, y) ->
                                        drawCircle(
                                            Color.White.copy(alpha = starAlpha),
                                            radius = 1.1.dp.toPx(),
                                            center = Offset(w * x, h * y),
                                        )
                                    }

                                    fun point(id: String): Offset? {
                                        val p = positions[id] ?: return null
                                        return Offset(cx + p.first * baseR, cy + p.second * baseR)
                                    }

                                    val sel = selectedId
                                    visibleEdges.forEach { e ->
                                        val from = e.str("from")
                                        val to = e.str("to")
                                        val a = point(from) ?: return@forEach
                                        val b = point(to) ?: return@forEach
                                        val incident = sel != null && (from == sel || to == sel)
                                        val dim = sel != null && !incident
                                        val inferred = e.optBoolean("inferred")
                                        val color = if (inferred) Amber else edgeColor(prefs)
                                        val alpha = (if (dim) prefs.edgeOpacity * 0.24f else prefs.edgeOpacity) *
                                            (if (incident)
                                                (if (prefs.animate) 0.25f + 0.55f * pulse else 1f)
                                            else 1f).coerceIn(0.08f, 1f)
                                        val width = (if (e.str("relation") == "belongs_to") 1.8f else 1.05f)
                                            .dp.toPx() * prefs.edgeThickness * (if (incident) 1.25f else 1f)
                                        if (!heavy && incident) {
                                            drawLine(
                                                color = color.copy(alpha = alpha * 0.25f),
                                                start = a,
                                                end = b,
                                                strokeWidth = width * 3.4f,
                                                cap = StrokeCap.Round,
                                            )
                                        }
                                        if (prefs.edgeStyle == "straight" || heavy) {
                                            drawLine(
                                                color = color.copy(alpha = alpha),
                                                start = a,
                                                end = b,
                                                strokeWidth = width,
                                                cap = StrokeCap.Round,
                                            )
                                            if (prefs.showEdgeLabels && !heavy && !dense && e.str("relation").isNotBlank()) {
                                                val label = e.str("relation").replace('_', ' ').take(16)
                                                edgePaint.textSize = 8.5.dp.toPx()
                                                edgePaint.alpha = (if (dim) 70 else 190)
                                                drawContext.canvas.nativeCanvas.drawText(
                                                    label, (a.x + b.x) / 2f, (a.y + b.y) / 2f - 4.dp.toPx(), edgePaint
                                                )
                                            }
                                        } else {
                                            val dx = b.x - a.x
                                            val dy = b.y - a.y
                                            val len = sqrt(dx * dx + dy * dy).coerceAtLeast(1f)
                                            val mx = (a.x + b.x) / 2f - dy / len * len * 0.10f
                                            val my = (a.y + b.y) / 2f + dx / len * len * 0.10f
                                            val path = Path().apply {
                                                moveTo(a.x, a.y)
                                                quadraticTo(mx, my, b.x, b.y)
                                            }
                                            drawPath(
                                                path = path,
                                                color = color.copy(alpha = alpha),
                                                style = Stroke(width = width, cap = StrokeCap.Round),
                                            )
                                            if (prefs.showEdgeLabels && !heavy && !dense && e.str("relation").isNotBlank()) {
                                                val label = e.str("relation").replace('_', ' ').take(16)
                                                edgePaint.textSize = 8.5.dp.toPx()
                                                edgePaint.alpha = if (dim) 70 else 190
                                                val lx = 0.25f * a.x + 0.5f * mx + 0.25f * b.x
                                                val ly = 0.25f * a.y + 0.5f * my + 0.25f * b.y - 4.dp.toPx()
                                                drawContext.canvas.nativeCanvas.drawText(label, lx, ly, edgePaint)
                                            }
                                        }
                                    }

                                    val textPaint = labelPaint
                                    textPaint.textSize = (if (dense) 9.5.dp else 11.dp).toPx()
                                    visibleNodes.forEach { n ->
                                        val id = n.str("id")
                                        val p = point(id) ?: return@forEach
                                        val type = n.str("type")
                                        val color = nodeColor(type, prefs)
                                        val weight = n.optDouble("weight", 0.0).toFloat().coerceIn(0f, 2f)
                                        val radius = (if (type == "project") 12f else 5.8f + weight * 2.7f)
                                            .dp.toPx() * prefs.nodeSize
                                        val isSelected = id == sel
                                        val related = sel == null || id in relatedIds
                                        val nodeAlpha = if (related) 1f else 0.32f
                                        if (!dense || isSelected || related) {
                                            drawCircle(
                                                color = color.copy(alpha = 0.16f * nodeAlpha),
                                                radius = radius * 2.5f,
                                                center = p,
                                            )
                                        }
                                        drawCircle(color = color.copy(alpha = nodeAlpha), radius = radius, center = p)
                                        drawCircle(
                                            color = Color.White.copy(alpha = 0.62f * nodeAlpha),
                                            radius = radius * 0.34f,
                                            center = p,
                                        )
                                        if (n.optBoolean("inferred") && type != "concept") {
                                            drawCircle(
                                                color = Amber.copy(alpha = nodeAlpha),
                                                radius = radius + 3.dp.toPx(),
                                                center = p,
                                                style = Stroke(width = 1.4.dp.toPx()),
                                            )
                                        }
                                        if (isSelected) {
                                            val ringAlpha = if (prefs.animate) 0.35f + 0.65f * pulse else 1f
                                            drawCircle(
                                                color = Color.White.copy(alpha = ringAlpha),
                                                radius = radius + 5.dp.toPx() + (if (prefs.animate) pulse * 2.dp.toPx() else 0f),
                                                center = p,
                                                style = Stroke(width = 2.1.dp.toPx()),
                                            )
                                        }
                                        val showLabel = isSelected || (prefs.showLabels && type == "project") ||
                                            (prefs.showLabels && !dense && type == "decision") ||
                                            (prefs.showLabels && !dense && visibleNodes.size <= 26)
                                        if (showLabel) {
                                            val label = n.str("label").take(if (isSelected) 24 else 16)
                                            if (label.isNotBlank()) {
                                                val tw = textPaint.measureText(label)
                                                textPaint.alpha = ((if (related) 235 else 95) * (if (isSelected) 1f else 0.94f)).toInt()
                                                drawContext.canvas.nativeCanvas.drawText(
                                                    label,
                                                    p.x - tw / 2f,
                                                    p.y + radius + 14.dp.toPx(),
                                                    textPaint,
                                                )
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        Spacer(Modifier.height(10.dp))
                        FlowRow(
                            modifier = Modifier.padding(horizontal = 4.dp, vertical = 2.dp),
                            horizontalArrangement = Arrangement.spacedBy(10.dp),
                            verticalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            LegendDot("Project", nodeColor("project", prefs))
                            LegendDot("Decision", nodeColor("decision", prefs))
                            LegendDot("Concept", nodeColor("concept", prefs))
                            LegendDot("Document", nodeColor("document", prefs))
                            LegendDot("Memory", nodeColor("memory", prefs))
                        }
                        Spacer(Modifier.height(6.dp))
                        Text(
                            "Drag to pan · pinch to zoom · tap a node. Locked and sensitive memories are never drawn.",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }

                if (selectedNode != null) {
                    item(key = "selected_node") {
                        SelectedNodeCard(
                            node = selectedNode,
                            accent = nodeColor(selectedNode.str("type"), prefs),
                            onOpenMemory = onOpenMemory,
                            onClear = {
                                selectedId = null
                                focusSelected = false
                            },
                            focusSelected = focusSelected,
                            onToggleFocus = { focusSelected = !focusSelected },
                        )
                    }
                }

                item {
                    FlowRow(
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        SecondaryButton("Zoom out", onClick = {
                            zoom = (zoom / 1.25f).coerceIn(0.55f, 3.6f)
                        })
                        SecondaryButton("Reset view", onClick = { resetView() })
                        SecondaryButton("Zoom in", onClick = {
                            zoom = (zoom * 1.25f).coerceIn(0.55f, 3.6f)
                        })
                    }
                }

                item {
                    CollapsibleCard(
                        title = "Layout & appearance",
                        subtitle = "${prefs.layout.replaceFirstChar { it.uppercase() }} · ${prefs.background} background · saved per project",
                        icon = SvIcons.tune,
                        iconTint = Violet,
                        accent = Violet,
                        initiallyExpanded = false,
                    ) {
                        Text("Layout", style = MaterialTheme.typography.labelLarge, color = VioletBright)
                        Spacer(Modifier.height(5.dp))
                        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                            listOf("force" to "Force", "hierarchical" to "Hierarchy", "radial" to "Radial", "cluster" to "Clusters").forEach { (id, label) ->
                                SvFilterChip(label, prefs.layout == id, Violet) { applyPrefs(prefs.copy(layout = id)) }
                            }
                        }
                        Spacer(Modifier.height(10.dp))
                        Text("Node size", style = MaterialTheme.typography.labelLarge, color = VioletBright)
                        Spacer(Modifier.height(5.dp))
                        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                            listOf(0.75f to "Compact", 1f to "Default", 1.35f to "Large", 1.7f to "XL").forEach { (v, label) ->
                                SvFilterChip(label, prefs.nodeSize == v, Cyan) { applyPrefs(prefs.copy(nodeSize = v)) }
                            }
                        }
                        Spacer(Modifier.height(10.dp))
                        Text("Links", style = MaterialTheme.typography.labelLarge, color = VioletBright)
                        Spacer(Modifier.height(5.dp))
                        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                            listOf(0.6f to "Thin", 1f to "Normal", 1.6f to "Bold").forEach { (v, label) ->
                                SvFilterChip(label, prefs.edgeThickness == v, Cyan) { applyPrefs(prefs.copy(edgeThickness = v)) }
                            }
                            listOf(0.35f to "Faint", 0.62f to "Balanced", 0.9f to "Strong").forEach { (v, label) ->
                                SvFilterChip(label, prefs.edgeOpacity == v, VioletBright) { applyPrefs(prefs.copy(edgeOpacity = v)) }
                            }
                            SvFilterChip("Curved", prefs.edgeStyle == "curved", Mint) { applyPrefs(prefs.copy(edgeStyle = "curved")) }
                            SvFilterChip("Straight", prefs.edgeStyle == "straight", Mint) { applyPrefs(prefs.copy(edgeStyle = "straight")) }
                        }
                        Spacer(Modifier.height(10.dp))
                        Text("Background", style = MaterialTheme.typography.labelLarge, color = VioletBright)
                        Spacer(Modifier.height(5.dp))
                        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                            listOf("aurora", "midnight", "obsidian", "graphite").forEach { bg ->
                                SvFilterChip(bg.replaceFirstChar { it.uppercase() }, prefs.background == bg, Cyan) {
                                    applyPrefs(prefs.copy(background = bg))
                                }
                            }
                        }
                        Spacer(Modifier.height(10.dp))
                        Text("Colour scheme", style = MaterialTheme.typography.labelLarge, color = VioletBright)
                        Spacer(Modifier.height(5.dp))
                        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                            listOf("violet", "ocean", "ember", "monochrome").forEach { scheme ->
                                SvFilterChip(scheme.replaceFirstChar { it.uppercase() }, prefs.colorScheme == scheme, Violet) {
                                    applyPrefs(prefs.copy(colorScheme = scheme))
                                }
                            }
                        }
                        Spacer(Modifier.height(6.dp))
                        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                            GRAPH_PALETTE.forEach { hex ->
                                SvFilterChip(hex, prefs.accent.equals(hex, ignoreCase = true), parseHexColor(hex)) {
                                    applyPrefs(prefs.copy(accent = hex))
                                }
                            }
                        }
                        Spacer(Modifier.height(10.dp))
                        Text("Labels & motion", style = MaterialTheme.typography.labelLarge, color = VioletBright)
                        Spacer(Modifier.height(5.dp))
                        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                            SvFilterChip("Node labels", prefs.showLabels, Mint) { applyPrefs(prefs.copy(showLabels = !prefs.showLabels)) }
                            SvFilterChip("Edge labels", prefs.showEdgeLabels, Mint) { applyPrefs(prefs.copy(showEdgeLabels = !prefs.showEdgeLabels)) }
                            SvFilterChip("Animation", prefs.animate, Amber) { applyPrefs(prefs.copy(animate = !prefs.animate)) }
                        }
                        Spacer(Modifier.height(10.dp))
                        Text("Per-type node colour", style = MaterialTheme.typography.labelLarge, color = VioletBright)
                        Spacer(Modifier.height(5.dp))
                        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                            GRAPH_TYPES.forEach { type ->
                                SvFilterChip(type.replaceFirstChar { it.uppercase() }, colorTarget == type, nodeColor(type, prefs)) {
                                    colorTarget = type
                                }
                            }
                        }
                        Spacer(Modifier.height(5.dp))
                        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                            GRAPH_PALETTE.forEach { hex ->
                                SvFilterChip(hex, prefs.nodeColors[colorTarget].equals(hex, ignoreCase = true), parseHexColor(hex)) {
                                    applyPrefs(prefs.copy(nodeColors = prefs.nodeColors + (colorTarget to hex)))
                                }
                            }
                            if (prefs.nodeColors.containsKey(colorTarget)) {
                                SmallActionLabel("Clear ${colorTarget}", color = Amber) {
                                    applyPrefs(prefs.copy(nodeColors = prefs.nodeColors - colorTarget))
                                }
                            }
                            SmallActionLabel("Reset all", color = Rose) {
                                val saved = GraphPrefs()
                                applyPrefs(saved)
                            }
                        }
                    }
                    Spacer(Modifier.height(8.dp))
                    if (isProjectScope && onOpenGlobalGraph != null) {
                        SecondaryButton(
                            text = "Open optional global overview",
                            modifier = Modifier.fillMaxWidth(),
                            onClick = onOpenGlobalGraph,
                        )
                        Spacer(Modifier.height(8.dp))
                    }
                    SectionHeader(
                        if (isProjectScope) "Memories in this project" else "Memories in this overview",
                    )
                    if (memoryNodes.isEmpty()) {
                        EmptyState(
                            title = if (query.isNotBlank() || focusSelected) "No matching graph nodes" else if (isProjectScope) "No memories in this project yet" else "Nothing to graph yet",
                            detail = if (query.isNotBlank() || focusSelected) "Clear the search, filters, or focus to see more nodes."
                            else if (isProjectScope) "Assign a memory to this project to populate its isolated graph."
                            else "Capture a memory from Home to start the graph.",
                            icon = SvIcons.graph,
                        )
                    }
                }

                items(memoryNodes, key = { it.str("id") }) { n ->
                    val type = n.str("type")
                    val accent = nodeColor(type, prefs)
                    val layer = if (n.isNull("layer")) "" else n.str("layer").replace('_', ' ')
                    val kind = if (n.isNull("kind")) "" else n.str("kind")
                    val meta = listOf(type, layer, kind).filter { it.isNotBlank() }.joinToString(" · ")
                    GlassCard(onClick = { onOpenMemory(n.str("id")) }, accent = accent, padding = 12.dp) {
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            IconTile(
                                icon = when (type) {
                                    "decision" -> SvIcons.verified
                                    "document" -> SvIcons.document
                                    else -> kindIcon(kind)
                                },
                                tint = accent,
                                size = 42.dp,
                                iconSize = 21.dp,
                                corner = 13.dp,
                            )
                            Column(Modifier.weight(1f)) {
                                Text(
                                    n.str("label"),
                                    style = MaterialTheme.typography.titleMedium,
                                    maxLines = 2,
                                    overflow = TextOverflow.Ellipsis,
                                )
                                Text(
                                    meta,
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    maxLines = 2,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                            SvIcon(
                                SvIcons.chevron_right,
                                null,
                                Modifier.size(20.dp),
                                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                }
                item { Spacer(Modifier.height(22.dp)) }
            } else if (!loading && error == null) {
                item {
                    EmptyState(
                        title = if (isProjectScope) "Project graph unavailable" else "Graph unavailable",
                        detail = "Refresh to reload from the encrypted vault.",
                        icon = SvIcons.graph,
                        action = { PrimaryButton("Reload graph", onClick = { load() }) },
                    )
                }
            }
        }
    }
}

@Composable
private fun rememberPulseState(enabled: Boolean): State<Float> {
    if (!enabled) return remember { mutableStateOf(0.7f) }
    val transition = rememberInfiniteTransition(label = "graphPulse")
    return transition.animateFloat(
        initialValue = 0.35f,
        targetValue = 0.9f,
        animationSpec = infiniteRepeatable(animation = tween(1500), repeatMode = RepeatMode.Reverse),
        label = "graphPulseValue",
    )
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun SelectedNodeCard(
    node: JSONObject,
    accent: Color,
    onOpenMemory: (String) -> Unit,
    onClear: () -> Unit,
    focusSelected: Boolean,
    onToggleFocus: () -> Unit,
) {
    val type = node.str("type")
    val id = node.str("id")
    val layer = if (node.isNull("layer")) "" else node.str("layer").replace('_', ' ')
    val kind = if (node.isNull("kind")) "" else node.str("kind")
    val openable = (type == "memory" || type == "decision" || type == "document") &&
        layer.isNotBlank() && !id.startsWith("entity:")
    val meta = buildList {
        add(type)
        if (layer.isNotBlank()) add(layer)
        if (kind.isNotBlank()) add(kind)
        if (node.optBoolean("locked")) add("locked")
    }.joinToString(" · ")
    GlassCard(accent = accent, padding = 14.dp) {
        Row(
            verticalAlignment = Alignment.Top,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            modifier = Modifier.fillMaxWidth(),
        ) {
            IconTile(
                icon = when (type) {
                    "project" -> SvIcons.folder_managed
                    "decision" -> SvIcons.verified
                    "document" -> SvIcons.document
                    "concept" -> SvIcons.lightbulb
                    else -> kindIcon(kind)
                },
                tint = accent,
                size = 42.dp,
                iconSize = 21.dp,
                corner = 13.dp,
            )
            Column(Modifier.weight(1f)) {
                Text(
                    "Selected node",
                    style = MaterialTheme.typography.labelMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Text(
                    node.str("label", "Untitled"),
                    style = MaterialTheme.typography.titleMedium,
                    maxLines = 3,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    meta,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        if (openable) {
            Spacer(Modifier.height(10.dp))
            PrimaryButton(
                text = "Open memory",
                modifier = Modifier.fillMaxWidth(),
                onClick = { onOpenMemory(id) },
            )
        }
        Spacer(Modifier.height(8.dp))
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            SvFilterChip("Focus & hide unrelated", focusSelected, Cyan) { onToggleFocus() }
            SmallActionLabel("Clear selection", color = VioletBright, onClick = onClear)
        }
    }
}

private fun isMemoryNode(node: JSONObject): Boolean {
    val type = node.str("type")
    return (type == "memory" || type == "decision" || type == "document") &&
        !node.str("id").startsWith("entity:") &&
        !node.isNull("layer")
}

private fun edgeColor(prefs: GraphPrefs): Color = when (prefs.colorScheme) {
    "ocean" -> Color(0xFF67D7F5)
    "ember" -> Color(0xFFF7B955)
    "monochrome" -> Color(0xFFD8D4E6)
    else -> Color(0xFFC4A7FF)
}

private fun nodeColor(type: String, prefs: GraphPrefs): Color {
    prefs.nodeColors[type]?.let { return parseHexColor(it) }
    return when (prefs.colorScheme) {
        "ocean" -> when (type) {
            "project" -> parseHexColor(prefs.accent)
            "decision" -> Color(0xFF4ADEA0)
            "concept" -> Color(0xFF9BCBFF)
            "document" -> Color(0xFF5AD8F5)
            else -> Color(0xFF6FA8FF)
        }
        "ember" -> when (type) {
            "project" -> parseHexColor(prefs.accent)
            "decision" -> Color(0xFFF7B955)
            "concept" -> Color(0xFFFF8A65)
            "document" -> Color(0xFFFFC46B)
            else -> Color(0xFFFB7185)
        }
        "monochrome" -> when (type) {
            "project" -> parseHexColor(prefs.accent)
            "decision" -> Color(0xFFE8E7EF)
            "concept" -> Color(0xFFB9B4C9)
            "document" -> Color(0xFFD4D0E0)
            else -> Color(0xFF9E98B3)
        }
        else -> when (type) {
            "project" -> parseHexColor(prefs.accent)
            "decision" -> Mint
            "concept" -> Amber
            "document" -> VioletBright
            else -> VioletPink
        }
    }
}

private fun graphBackground(prefs: GraphPrefs): Brush {
    val colors = when (prefs.background) {
        "midnight" -> listOf(Color(0xFF12244A), Color(0xFF0B1530), Color(0xFF060A18))
        "obsidian" -> listOf(Color(0xFF1A1226), Color(0xFF0B0812), Color(0xFF040307))
        "graphite" -> listOf(Color(0xFF2A2A30), Color(0xFF17171C), Color(0xFF0B0B0E))
        else -> listOf(Color(0xFF2A1760), Color(0xFF120B28), Color(0xFF090614))
    }
    return Brush.radialGradient(colors)
}

@Composable
private fun LegendDot(label: String, color: Color) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
        Canvas(modifier = Modifier.size(10.dp)) { drawCircle(color) }
        Text(label, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

private class LayoutNode(val id: String, val type: String, val layer: String, val kind: String, val index: Int)

/**
 * Deterministic layouts for the four supported modes. Coordinates are
 * normalized roughly to [-1, 1] so the Compose canvas can map them directly.
 */
private fun layoutNodes(nodes: List<JSONObject>, edges: List<JSONObject>, layout: String): Map<String, Pair<Float, Float>> {
    if (nodes.isEmpty()) return emptyMap()
    val items = nodes.mapIndexed { i, n ->
        LayoutNode(
            id = n.str("id"),
            type = n.str("type"),
            layer = if (n.isNull("layer")) "" else n.str("layer"),
            kind = if (n.isNull("kind")) "" else n.str("kind"),
            index = i,
        )
    }
    return when (layout) {
        "hierarchical" -> hierarchicalLayout(items)
        "radial" -> radialLayout(items)
        "cluster" -> clusterLayout(items)
        else -> forceLayout(items, edges)
    }
}

private fun radialLayout(items: List<LayoutNode>): Map<String, Pair<Float, Float>> {
    val map = HashMap<String, Pair<Float, Float>>()
    val projects = items.filter { it.type == "project" }
    val rest = items.filter { it.type != "project" }
    projects.forEachIndexed { i, n ->
        val angle = (i.toDouble() / projects.size.coerceAtLeast(1)) * PI * 2 - PI / 2
        val r = if (projects.size <= 1) 0.0 else 0.34
        map[n.id] = Pair((cos(angle) * r).toFloat(), (sin(angle) * r).toFloat())
    }
    val inner = rest.filter {
        it.layer == "decision" || it.layer == "long_term" || it.type == "concept"
    }
    val outer = rest.filter { it !in inner }
    inner.forEachIndexed { i, n ->
        val angle = (i.toDouble() / inner.size.coerceAtLeast(1)) * PI * 2 + 0.4
        val ring = if (projects.size <= 1) 0.5 else 0.62
        map[n.id] = Pair((cos(angle) * ring).toFloat(), (sin(angle) * ring).toFloat())
    }
    outer.forEachIndexed { i, n ->
        val angle = (i.toDouble() / outer.size.coerceAtLeast(1)) * PI * 2 - 0.2
        val ring = if (outer.size > 12) 0.94 else 0.92
        map[n.id] = Pair((cos(angle) * ring).toFloat(), (sin(angle) * ring).toFloat())
    }
    return map
}

private fun hierarchicalLayout(items: List<LayoutNode>): Map<String, Pair<Float, Float>> {
    val map = HashMap<String, Pair<Float, Float>>()
    fun levelOf(n: LayoutNode): Int = when {
        n.type == "project" -> 0
        n.type == "decision" -> 1
        n.type == "document" || n.layer == "long_term" -> 2
        n.type == "concept" || n.type == "person" -> 3
        else -> 2
    }
    val groups = items.groupBy { levelOf(it) }
    levels@ for (level in 0..3) {
        val group = groups[level] ?: continue
        val columns = max(1, min(group.size, if (group.size <= 8) group.size else 6))
        val rows = (group.size + columns - 1) / columns
        group.forEachIndexed { i, n ->
            val col = i % columns
            val row = i / columns
            val x = if (columns == 1) 0f else -0.90f + 1.80f * (col.toFloat() / (columns - 1))
            val spread = if (rows == 1) 0f else 0.36f * (row.toFloat() / (rows - 1) - 0.5f)
            val y = -0.78f + level * 0.50f + spread
            map[n.id] = Pair(x, y.coerceIn(-0.96f, 0.96f))
        }
        if (level == 3 && groups.size > 4) break@levels
    }
    return map
}

private fun clusterLayout(items: List<LayoutNode>): Map<String, Pair<Float, Float>> {
    val map = HashMap<String, Pair<Float, Float>>()
    val groups = items.groupBy { it.type }.toList().sortedBy { it.first }
    val centers = groups.mapIndexed { i, (type, _) ->
        val angle = (i.toDouble() / groups.size.coerceAtLeast(1)) * PI * 2 - PI / 2
        val centerRadius = if (groups.size <= 1) 0.0 else 0.54
        type to Pair((cos(angle) * centerRadius).toFloat(), (sin(angle) * centerRadius).toFloat())
    }.toMap()
    groups.forEach { (type, group) ->
        val center = centers[type] ?: Pair(0f, 0f)
        if (group.size == 1) {
            map[group[0].id] = center
        } else {
            val ring = min(0.35f, 0.12f + group.size * 0.028f)
            group.forEachIndexed { i, n ->
                val angle = (i.toDouble() / group.size) * PI * 2
                map[n.id] = Pair(
                    (center.first + cos(angle).toFloat() * ring),
                    (center.second + sin(angle).toFloat() * ring),
                )
            }
        }
    }
    return map
}

private fun forceLayout(items: List<LayoutNode>, edges: List<JSONObject>): Map<String, Pair<Float, Float>> {
    val n = items.size
    val base = radialLayout(items)
    val xs = FloatArray(n)
    val ys = FloatArray(n)
    items.forEachIndexed { i, node ->
        val p = base[node.id] ?: Pair(0f, 0f)
        xs[i] = p.first + ((i * 37 % 13) / 13f - 0.5f) * 0.08f
        ys[i] = p.second + ((i * 53 % 17) / 17f - 0.5f) * 0.08f
    }
    val indexById = items.withIndex().associate { it.value.id to it.index }
    val edgePairs = edges.mapNotNull { e ->
        val from = indexById[e.str("from")]
        val to = indexById[e.str("to")]
        if (from != null && to != null && from != to) from to to else null
    }.distinct()
    val iterations = when {
        n <= 60 -> 42
        n <= 120 -> 24
        n <= 220 -> 10
        n <= 340 -> 5
        else -> 3
    }
    val repulsion = 0.016f
    val spring = 0.026f
    val gravity = 0.012f
    repeat(iterations) {
        val fx = FloatArray(n)
        val fy = FloatArray(n)
        for (i in 0 until n) {
            for (j in i + 1 until n) {
                var dx = xs[i] - xs[j]
                var dy = ys[i] - ys[j]
                var d2 = dx * dx + dy * dy
                if (d2 < 0.0004f) {
                    dx += ((i + j) % 7 - 3) * 0.01f
                    dy += ((i * 3 + j) % 7 - 3) * 0.01f
                    d2 = dx * dx + dy * dy + 0.0004f
                }
                val inv = repulsion / d2
                val d = sqrt(d2)
                fx[i] += dx / d * inv
                fy[i] += dy / d * inv
                fx[j] -= dx / d * inv
                fy[j] -= dy / d * inv
            }
        }
        for ((a, b) in edgePairs) {
            val dx = xs[b] - xs[a]
            val dy = ys[b] - ys[a]
            val dist = sqrt(dx * dx + dy * dy).coerceAtLeast(0.001f)
            val pull = (dist - 0.42f) * spring
            val ux = dx / dist
            val uy = dy / dist
            fx[a] += ux * pull
            fy[a] += uy * pull
            fx[b] -= ux * pull
            fy[b] -= uy * pull
        }
        for (i in 0 until n) {
            fx[i] -= xs[i] * gravity
            fy[i] -= ys[i] * gravity
            xs[i] = (xs[i] + fx[i].coerceIn(-0.08f, 0.08f)).coerceIn(-0.96f, 0.96f)
            ys[i] = (ys[i] + fy[i].coerceIn(-0.08f, 0.08f)).coerceIn(-0.96f, 0.96f)
        }
    }
    val map = HashMap<String, Pair<Float, Float>>()
    items.forEachIndexed { i, node -> map[node.id] = Pair(xs[i], ys[i]) }
    return map
}
