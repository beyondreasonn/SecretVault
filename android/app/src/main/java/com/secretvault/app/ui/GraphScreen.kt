package com.secretvault.app.ui

import android.graphics.Paint
import android.graphics.Typeface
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
import com.secretvault.app.data.objects
import com.secretvault.app.data.str
import org.json.JSONObject
import kotlin.math.cos
import kotlin.math.min
import kotlin.math.sin

/**
 * Knowledge graph screen.
 *
 * - Project graphs are requested with an explicit `scope=project` and the
 *   project id. Rust validates the project exists and returns only records
 *   assigned to that project, plus `scope`/`project_name` metadata.
 * - The global graph is a clearly labelled, optional overview requested with
 *   `scope=global`.
 * - Locked and sensitive memories are excluded from the UI graph by default
 *   (`include_locked=false`, `include_sensitive=false`).
 * - Pan, pinch-zoom, tap-to-select and a memory list provide both touch and
 *   accessible ways to inspect nodes. Locked/sensitive data never appears.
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
    var graph by remember { mutableStateOf<JSONObject?>(null) }
    var selectedId by remember { mutableStateOf<String?>(null) }
    var zoom by remember { mutableStateOf(1f) }
    var pan by remember { mutableStateOf(Offset.Zero) }
    var canvasSize by remember { mutableStateOf(IntSize.Zero) }

    fun load() {
        runner.run({ loading = it }, { error = it }) {
            val args = JSONObject()
                .put("max_nodes", 90)
                .put("include_sensitive", false)
                .put("include_locked", false)
            if (!projectId.isNullOrBlank()) {
                args.put("scope", "project").put("project_id", projectId)
            } else {
                args.put("scope", "global")
            }
            graph = repo.call("graph", args)
        }
    }

    LaunchedEffect(projectId) {
        // Reset view state when switching between a project graph and global.
        selectedId = null
        zoom = 1f
        pan = Offset.Zero
        graph = null
        error = null
        load()
    }

    val g = graph
    val isProjectScope = !projectId.isNullOrBlank()
    val nodes = remember(g) { g?.arr("nodes")?.objects().orEmpty() }
    val edges = remember(g) { g?.arr("edges")?.objects().orEmpty() }
    val positions = remember(nodes) { layoutNodes(nodes) }
    val memoryNodes = remember(nodes) {
        nodes.filter {
            val type = it.str("type")
            (type == "memory" || type == "decision" || type == "document") &&
                !it.str("id").startsWith("entity:") &&
                !it.isNull("layer")
        }
    }
    val selectedNode = selectedId?.let { id -> nodes.firstOrNull { it.str("id") == id } }
    val projectName = g?.str("project_name").orEmpty().ifBlank { "Loading…" }
    val scopeLabel = if (isProjectScope) "Project graph" else "Global graph"
    val subtitle = if (isProjectScope) {
        if (g == null) "Isolated project knowledge graph" else "Isolated to $projectName"
    } else {
        "Opt-in overview across all projects"
    }

    val density = LocalDensity.current
    val hitRadius = with(density) { 24.dp.toPx() }
    val labelPaint = remember {
        Paint().apply {
            isAntiAlias = true
            typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
            color = Color(0xFFF7F3FF).toArgb()
        }
    }
    val canvasBrush = remember {
        Brush.radialGradient(
            listOf(Color(0xFF2A1760), Color(0xFF120B28), Color(0xFF090614)),
        )
    }

    fun resetView() {
        zoom = 1f
        pan = Offset.Zero
    }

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
                ErrorBanner(error) {
                    error = null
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
                        Pill(if (g.str("scope") == "project") "Project scope" else "Global scope", if (isProjectScope) Cyan else VioletBright)
                        Pill("${g.optInt("total_nodes")} nodes", Violet)
                        Pill("${g.optInt("total_edges")} edges", Cyan)
                        Pill("${(zoom * 100).toInt()}% zoom", Mint)
                        if (g.optBoolean("truncated")) Pill("more memories not shown", Amber)
                        Pill("locked & sensitive hidden", Amber)
                    }
                    Spacer(Modifier.height(10.dp))
                    GlassCard(accent = if (isProjectScope) Cyan else Violet, padding = 10.dp) {
                        BoxWithConstraints(modifier = Modifier.fillMaxWidth()) {
                            val canvasHeight = maxWidth.coerceIn(260.dp, 420.dp)
                            // The graph canvas is always deep violet, so labels use a fixed light ink
                            // that stays readable in both dark and light app themes.
                            Box(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .height(canvasHeight)
                                    .clip(RoundedCornerShape(20.dp))
                                    .background(canvasBrush)
                                    .onSizeChanged { canvasSize = it }
                                    .semantics {
                                        contentDescription =
                                            "Interactive knowledge graph with ${nodes.size} nodes and ${edges.size} edges. Drag to pan, pinch to zoom, and tap a node to select it."
                                    }
                                    .pointerInput(nodes, positions, hitRadius) {
                                        detectTapGestures { tap ->
                                            val w = canvasSize.width.toFloat()
                                            val h = canvasSize.height.toFloat()
                                            if (w > 0f && h > 0f) {
                                                val cx = w / 2f + pan.x
                                                val cy = h / 2f + pan.y
                                                val baseR = min(w, h) * 0.38f * zoom
                                                var bestId: String? = null
                                                var bestDist = hitRadius * hitRadius
                                                for (n in nodes) {
                                                    val p = positions[n.str("id")] ?: continue
                                                    val dx = tap.x - (cx + p.first * baseR)
                                                    val dy = tap.y - (cy + p.second * baseR)
                                                    val d2 = dx * dx + dy * dy
                                                    if (d2 <= bestDist) {
                                                        bestDist = d2
                                                        bestId = n.str("id")
                                                    }
                                                }
                                                selectedId = bestId
                                            }
                                        }
                                    }
                                    .pointerInput(positions) {
                                        detectTransformGestures { _, panChange, zoomChange, _ ->
                                            zoom = (zoom * zoomChange).coerceIn(0.55f, 3.2f)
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

                                    // Orbit rings.
                                    listOf(0.92f, 1.26f, 1.56f).forEach { r ->
                                        drawCircle(
                                            color = VioletBright.copy(alpha = 0.12f),
                                            radius = baseR * r,
                                            center = Offset(cx, cy),
                                            style = Stroke(width = 1.dp.toPx()),
                                        )
                                    }
                                    val stars = listOf(
                                        0.12f to 0.16f, 0.84f to 0.12f, 0.2f to 0.82f, 0.76f to 0.86f,
                                        0.5f to 0.08f, 0.92f to 0.5f, 0.08f to 0.55f,
                                    )
                                    stars.forEach { (x, y) ->
                                        drawCircle(
                                            Color.White.copy(alpha = 0.28f),
                                            radius = 1.1.dp.toPx(),
                                            center = Offset(w * x, h * y),
                                        )
                                    }

                                    fun point(id: String): Offset? {
                                        val p = positions[id] ?: return null
                                        return Offset(cx + p.first * baseR, cy + p.second * baseR)
                                    }

                                    val heavy = edges.size > 180
                                    val dense = nodes.size > 48
                                    edges.forEach { e ->
                                        val a = point(e.str("from")) ?: return@forEach
                                        val b = point(e.str("to")) ?: return@forEach
                                        val inferred = e.optBoolean("inferred")
                                        val color = if (inferred) Amber else VioletBright
                                        if (!heavy) {
                                            drawLine(
                                                color = color.copy(alpha = 0.14f),
                                                start = a,
                                                end = b,
                                                strokeWidth = 5.dp.toPx(),
                                                cap = StrokeCap.Round,
                                            )
                                        }
                                        drawLine(
                                            color = color.copy(alpha = if (heavy) 0.22f else if (inferred) 0.42f else 0.55f),
                                            start = a,
                                            end = b,
                                            strokeWidth = if (e.str("relation") == "belongs_to") 2.2.dp.toPx() else 1.2.dp.toPx(),
                                            cap = StrokeCap.Round,
                                        )
                                    }

                                    val textPaint = labelPaint
                                    textPaint.textSize = (if (dense) 10.dp else 11.dp).toPx()
                                    nodes.forEach { n ->
                                        val p = point(n.str("id")) ?: return@forEach
                                        val type = n.str("type")
                                        val color = nodeColor(type)
                                        val radius = (if (type == "project") 13f else 6.5f + (n.optDouble("weight").toFloat() * 3f)).dp.toPx()
                                        drawCircle(
                                            color = color.copy(alpha = 0.18f),
                                            radius = radius * 2.5f,
                                            center = p,
                                        )
                                        drawCircle(color = color, radius = radius, center = p)
                                        drawCircle(
                                            color = Color.White.copy(alpha = 0.62f),
                                            radius = radius * 0.34f,
                                            center = p,
                                        )
                                        if (n.optBoolean("inferred") && type != "concept") {
                                            drawCircle(
                                                color = Amber,
                                                radius = radius + 3.dp.toPx(),
                                                center = p,
                                                style = Stroke(width = 1.4.dp.toPx()),
                                            )
                                        }
                                        val isSelected = n.str("id") == selectedId
                                        if (isSelected) {
                                            drawCircle(
                                                color = Color.White,
                                                radius = radius + 5.dp.toPx(),
                                                center = p,
                                                style = Stroke(width = 2.2.dp.toPx()),
                                            )
                                        }
                                        val showLabel = isSelected ||
                                            (!dense && type != "memory" && type != "person") ||
                                            type == "project" ||
                                            type == "decision"
                                        if (showLabel) {
                                            val label = when {
                                                isSelected || type == "project" -> n.str("label").take(22)
                                                else -> n.str("label").take(16)
                                            }
                                            if (label.isNotBlank()) {
                                                val tw = textPaint.measureText(label)
                                                textPaint.alpha = if (isSelected) 255 else 220
                                                drawContext.canvas.nativeCanvas.drawText(
                                                    label,
                                                    p.x - tw / 2f,
                                                    p.y + radius + 15.dp.toPx(),
                                                    textPaint,
                                                )
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        Spacer(Modifier.height(12.dp))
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
                        Spacer(Modifier.height(8.dp))
                        Text(
                            "Drag to pan · pinch to zoom · tap a node to select. Locked and sensitive memories are not drawn.",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }

                if (selectedNode != null) {
                    item(key = "selected_node") {
                        SelectedNodeCard(
                            node = selectedNode,
                            onOpenMemory = onOpenMemory,
                            onClear = { selectedId = null },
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
                            zoom = (zoom / 1.25f).coerceIn(0.55f, 3.2f)
                        })
                        SecondaryButton("Reset view", onClick = { resetView() })
                        SecondaryButton("Zoom in", onClick = {
                            zoom = (zoom * 1.25f).coerceIn(0.55f, 3.2f)
                        })
                    }
                }

                item {
                    if (isProjectScope && onOpenGlobalGraph != null) {
                        Spacer(Modifier.height(2.dp))
                        SecondaryButton(
                            text = "Open optional global overview",
                            modifier = Modifier.fillMaxWidth(),
                            onClick = onOpenGlobalGraph,
                        )
                        Spacer(Modifier.height(4.dp))
                    }
                    SectionHeader(
                        if (isProjectScope) "Memories in this project" else "Memories in this overview",
                    )
                    if (memoryNodes.isEmpty()) {
                        EmptyState(
                            title = if (isProjectScope) "No memories in this project yet" else "Nothing to graph yet",
                            detail = if (isProjectScope) {
                                "Capture a memory and assign it to this project from the memory editor to see its nodes and relationships here."
                            } else {
                                "Capture a memory from Home to start building your knowledge graph."
                            },
                            icon = SvIcons.graph,
                        )
                    }
                }

                items(memoryNodes, key = { it.str("id") }) { n ->
                    val type = n.str("type")
                    val accent = nodeColor(type)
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
                        detail = "Refresh to reload the graph from the encrypted vault.",
                        icon = SvIcons.graph,
                        action = {
                            PrimaryButton("Reload graph", onClick = { load() })
                        },
                    )
                }
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun SelectedNodeCard(
    node: JSONObject,
    onOpenMemory: (String) -> Unit,
    onClear: () -> Unit,
) {
    val type = node.str("type")
    val accent = nodeColor(type)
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
                text = "Open memory details",
                modifier = Modifier.fillMaxWidth(),
                onClick = { onOpenMemory(id) },
            )
        } else if (type == "project") {
            Spacer(Modifier.height(8.dp))
            Text(
                "Project node. Memories assigned to this project appear inside this graph only.",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        } else if (type == "concept") {
            Spacer(Modifier.height(8.dp))
            Text(
                "Concept node extracted from text mentions. It can link memories that mention the same term.",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        Spacer(Modifier.height(6.dp))
        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            SmallActionLabel("Clear selection", color = VioletBright, onClick = onClear)
        }
    }
}

private fun nodeColor(type: String): Color = when (type) {
    "project" -> Cyan
    "decision" -> Mint
    "concept" -> Amber
    "document" -> VioletBright
    else -> VioletPink
}

@Composable
private fun LegendDot(label: String, color: Color) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
        Canvas(modifier = Modifier.size(10.dp)) { drawCircle(color) }
        Text(label, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

/** Deterministic radial layout: projects center, decisions/concepts inner, rest outer. */
private fun layoutNodes(nodes: List<JSONObject>): Map<String, Pair<Float, Float>> {
    val map = HashMap<String, Pair<Float, Float>>()
    val projects = nodes.filter { it.str("type") == "project" }
    val rest = nodes.filter { it.str("type") != "project" }
    projects.forEachIndexed { i, n ->
        val angle = (i.toDouble() / projects.size.coerceAtLeast(1)) * Math.PI * 2 - Math.PI / 2
        val r = if (projects.size <= 1) 0.0 else 0.34
        map[n.str("id")] = Pair((cos(angle) * r).toFloat(), (sin(angle) * r).toFloat())
    }
    val inner = rest.filter {
        it.str("layer") == "decision" ||
            it.str("layer") == "long_term" ||
            it.str("type") == "concept"
    }
    val outer = rest.filter { it !in inner }
    inner.forEachIndexed { i, n ->
        val angle = (i.toDouble() / inner.size.coerceAtLeast(1)) * Math.PI * 2 + 0.4
        val ring = if (projects.size <= 1) 0.5 else 0.62
        map[n.str("id")] = Pair((cos(angle) * ring).toFloat(), (sin(angle) * ring).toFloat())
    }
    outer.forEachIndexed { i, n ->
        val angle = (i.toDouble() / outer.size.coerceAtLeast(1)) * Math.PI * 2 - 0.2
        map[n.str("id")] = Pair((cos(angle) * 0.94).toFloat(), (sin(angle) * 0.94).toFloat())
    }
    return map
}
