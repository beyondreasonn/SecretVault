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
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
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
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import com.secretvault.app.data.VaultRepository
import com.secretvault.app.data.arr
import com.secretvault.app.data.obj
import com.secretvault.app.data.objects
import com.secretvault.app.data.str
import kotlinx.coroutines.delay
import org.json.JSONArray
import org.json.JSONObject
import kotlin.math.PI
import kotlin.math.ceil
import kotlin.math.cos
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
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

/** Immutable graph model decoded once so pointer and draw loops never parse JSON. */
private data class GNode(
    val id: String,
    val label: String,
    val labelShort: String,
    val labelLong: String,
    val type: String,
    val kind: String,
    val layer: String?,
    val weight: Float,
    val inferred: Boolean,
    val locked: Boolean,
    val openable: Boolean,
    val memory: Boolean,
    val search: String,
)

private data class GEdge(
    val from: String,
    val to: String,
    val relationLabel: String,
    val inferred: Boolean,
    val belongsTo: Boolean,
)

private data class GGraph(
    val projectName: String,
    val nodes: List<GNode>,
    val edges: List<GEdge>,
    val truncated: Boolean,
    val totalNodes: Int,
)

private fun parseGraph(g: JSONObject): GGraph {
    val nodes = ArrayList<GNode>()
    val rawNodes = g.arr("nodes").objects()
    nodes.ensureCapacity(rawNodes.size)
    for (o in rawNodes) {
        val id = o.str("id")
        if (id.isBlank()) continue
        val type = o.str("type", "memory")
        val layer = if (o.isNull("layer")) null else o.str("layer")
        val kind = if (o.isNull("kind")) "" else o.str("kind")
        val label = o.str("label", "Untitled").ifBlank { "Untitled" }
        val isMemory = (type == "memory" || type == "decision" || type == "document") &&
            !id.startsWith("entity:") && layer != null
        nodes.add(
            GNode(
                id = id,
                label = label,
                labelShort = label.take(16),
                labelLong = label.take(24),
                type = type,
                kind = kind,
                layer = layer,
                weight = o.optDouble("weight", 0.0).toFloat().coerceIn(0f, 2f),
                inferred = o.optBoolean("inferred", false),
                locked = o.optBoolean("locked", false),
                openable = isMemory && !layer.isNullOrBlank(),
                memory = isMemory,
                search = "$label $type $kind".lowercase(),
            ),
        )
    }
    val idSet = HashSet<String>(nodes.size * 2)
    nodes.forEach { idSet.add(it.id) }
    val edges = ArrayList<GEdge>()
    for (o in g.arr("edges").objects()) {
        val from = o.str("from")
        val to = o.str("to")
        if (from !in idSet || to !in idSet || from == to) continue
        val relation = o.str("relation")
        edges.add(
            GEdge(
                from = from,
                to = to,
                relationLabel = relation.replace('_', ' ').take(16),
                inferred = o.optBoolean("inferred", false),
                belongsTo = relation == "belongs_to",
            ),
        )
    }
    return GGraph(
        projectName = if (g.isNull("project_name")) "" else g.str("project_name"),
        nodes = nodes,
        edges = edges,
        truncated = g.optBoolean("truncated", false),
        totalNodes = g.optInt("total_nodes", nodes.size),
    )
}

/** View transform kept in one observable holder, read only in draw/pointer scopes. */
private class GraphViewState {
    var zoom by mutableStateOf(1f)
    var pan by mutableStateOf(Offset.Zero)
    var canvasSize by mutableStateOf(IntSize.Zero)

    fun reset() {
        zoom = 1f
        pan = Offset.Zero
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
    var prefs by remember { mutableStateOf(GraphPrefs()) }
    var persistedPrefs by remember { mutableStateOf(GraphPrefs()) }
    var prefsReady by remember { mutableStateOf(false) }
    var query by remember { mutableStateOf("") }
    var showSearch by remember { mutableStateOf(false) }
    var showAppearance by remember { mutableStateOf(false) }
    var focusSelected by remember { mutableStateOf(false) }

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
        showSearch = false
        showAppearance = false
        focusSelected = false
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

    val parsed = remember(graph) { graph?.let { parseGraph(it) } }
    val isProjectScope = !projectId.isNullOrBlank()

    val typeFiltered = remember(parsed, prefs.hiddenTypes) {
        val source = parsed ?: GGraph("", emptyList(), emptyList(), false, 0)
        val nodes = source.nodes.filter { it.type !in prefs.hiddenTypes }
        val ids = HashSet<String>(nodes.size * 2)
        nodes.forEach { ids.add(it.id) }
        val edges = source.edges.filter { it.from in ids && it.to in ids }
        nodes to edges
    }
    val typeNodes = typeFiltered.first
    val typeEdges = typeFiltered.second

    val relatedIds = remember(typeEdges, selectedId) {
        val sel = selectedId
        if (sel == null) {
            emptySet()
        } else {
            val out = HashSet<String>()
            out.add(sel)
            typeEdges.forEach { e ->
                if (e.from == sel) out.add(e.to)
                if (e.to == sel) out.add(e.from)
            }
            out
        }
    }

    val visibleNodes = remember(typeNodes, query, focusSelected, selectedId, relatedIds) {
        val q = query.trim().lowercase()
        val focus = focusSelected && selectedId != null
        typeNodes.filter { n ->
            (!focus || n.id in relatedIds) && (q.isEmpty() || n.search.contains(q))
        }
    }
    val visibleIds = remember(visibleNodes) {
        val ids = HashSet<String>(visibleNodes.size * 2)
        visibleNodes.forEach { ids.add(it.id) }
        ids
    }
    val visibleEdges = remember(typeEdges, visibleIds, focusSelected, selectedId) {
        val sel = selectedId
        val focus = focusSelected && sel != null
        typeEdges.filter { e ->
            e.from in visibleIds && e.to in visibleIds &&
                (!focus || e.from == sel || e.to == sel)
        }
    }
    val positions = remember(visibleNodes, visibleEdges, prefs.layout) {
        layoutNodes(visibleNodes, visibleEdges, prefs.layout)
    }
    val typeColors = remember(parsed, prefs) {
        val types = LinkedHashSet<String>()
        types.addAll(GRAPH_TYPES)
        parsed?.nodes?.forEach { types.add(it.type) }
        types.associateWith { nodeColor(it, prefs) }
    }
    val memoryNodes = remember(visibleNodes) { visibleNodes.filter { it.memory } }
    val selectedNode = remember(visibleNodes, selectedId) {
        selectedId?.let { id -> visibleNodes.firstOrNull { it.id == id } }
    }

    val title = if (isProjectScope) {
        parsed?.projectName?.ifBlank { "Project graph" } ?: "Project graph"
    } else {
        "Knowledge graph"
    }
    val subtitle = if (isProjectScope) "Isolated project graph" else "All projects overview"

    LaunchedEffect(selectedId, visibleNodes) {
        if (selectedId != null && visibleNodes.none { it.id == selectedId }) {
            selectedId = null
            focusSelected = false
        }
    }

    fun applyPrefs(updated: GraphPrefs) { prefs = updated }

    SvScaffold(
        title = title,
        subtitle = subtitle,
        onBack = onBack,
        actions = {
            SvGlassIconButton(
                icon = if (showSearch) SvIcons.close else SvIcons.search,
                contentDescription = if (showSearch) "Close graph search" else "Search graph",
                onClick = {
                    showSearch = !showSearch
                    if (!showSearch) query = ""
                },
            )
            SvGlassIconButton(
                icon = SvIcons.refresh,
                contentDescription = "Refresh graph",
                onClick = { load() },
            )
        },
    ) { padding ->
        LazyColumn(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding)
                .padding(horizontal = 14.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            item {
                ErrorBanner(error ?: prefError) {
                    if (error != null) error = null
                    prefError = null
                }
                if (parsed == null && loading) {
                    SkeletonList(3)
                    LoadingRow("Building graph…")
                } else if (parsed == null && error != null) {
                    Spacer(Modifier.height(4.dp))
                    PrimaryButton("Try again", Modifier.fillMaxWidth(), onClick = { load() })
                }
            }

            if (parsed != null) {
                if (parsed.nodes.isEmpty()) {
                    item {
                        EmptyState(
                            title = if (isProjectScope) "No memories in this project yet" else "Nothing to graph yet",
                            detail = if (isProjectScope) "Assign a memory to this project to populate its isolated graph."
                            else "Capture a memory from Home to start the graph.",
                            icon = SvIcons.graph,
                        )
                    }
                } else {
                    item {
                        if (showSearch) {
                            SvTextField(
                                value = query,
                                onValueChange = { query = it },
                                label = "Search graph",
                                leadingIcon = SvIcons.search,
                                trailingIcon = if (query.isNotBlank()) {
                                    { SmallActionLabel("Clear", color = VioletBright) { query = "" } }
                                } else null,
                            )
                            Spacer(Modifier.height(6.dp))
                        }
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .horizontalScroll(rememberScrollState()),
                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            GRAPH_TYPES.forEach { type ->
                                val shown = type !in prefs.hiddenTypes
                                SvFilterChip(
                                    text = type.replaceFirstChar { it.uppercase() },
                                    selected = shown,
                                    color = typeColors[type] ?: Violet,
                                    onClick = {
                                        val hidden = if (shown) prefs.hiddenTypes + type else prefs.hiddenTypes - type
                                        applyPrefs(prefs.copy(hiddenTypes = hidden))
                                    },
                                )
                            }
                        }
                    }

                    if (visibleNodes.isEmpty()) {
                        item {
                            EmptyState(
                                title = "No matching nodes",
                                detail = "Adjust the search or type filters to see nodes.",
                                icon = SvIcons.graph,
                                action = {
                                    SecondaryButton("Clear filters") {
                                        query = ""
                                        focusSelected = false
                                        applyPrefs(prefs.copy(hiddenTypes = emptySet()))
                                    }
                                },
                            )
                        }
                    } else {
                        item(key = "graph_canvas") {
                            BoxWithConstraints(modifier = Modifier.fillMaxWidth()) {
                                val canvasHeight = maxWidth.coerceIn(280.dp, 440.dp)
                                GraphCanvas(
                                    nodes = visibleNodes,
                                    edges = visibleEdges,
                                    positions = positions,
                                    prefs = prefs,
                                    typeColors = typeColors,
                                    selectedId = selectedId,
                                    relatedIds = relatedIds,
                                    onSelect = { id ->
                                        selectedId = id
                                        if (id == null) focusSelected = false
                                    },
                                    onOpenAppearance = { showAppearance = true },
                                    truncated = parsed.truncated,
                                    totalNodes = parsed.totalNodes,
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .height(canvasHeight)
                                        .clip(RoundedCornerShape(22.dp))
                                        .background(graphBackground(prefs))
                                        .border(1.dp, Color.White.copy(alpha = 0.07f), RoundedCornerShape(22.dp)),
                                )
                            }
                        }

                        if (selectedNode != null) {
                            item(key = "selected_node") {
                                SelectedNodeCard(
                                    node = selectedNode,
                                    accent = typeColors[selectedNode.type] ?: Violet,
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
                    }

                    if (memoryNodes.isNotEmpty()) {
                        item {
                            SectionHeader("Memories · ${memoryNodes.size}")
                        }
                        items(memoryNodes, key = { it.id }) { n ->
                            MemoryNodeRow(
                                node = n,
                                accent = typeColors[n.type] ?: Violet,
                                onClick = { onOpenMemory(n.id) },
                            )
                        }
                    }
                }

                if (isProjectScope && onOpenGlobalGraph != null) {
                    item {
                        SecondaryButton(
                            text = "Open global overview",
                            modifier = Modifier.fillMaxWidth(),
                            onClick = onOpenGlobalGraph,
                        )
                    }
                }
                item { Spacer(Modifier.height(18.dp)) }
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

    if (showAppearance) {
        GraphAppearanceDialog(
            prefs = prefs,
            onApply = { applyPrefs(it) },
            onDismiss = { showAppearance = false },
        )
    }
}

@Composable
private fun GraphCanvas(
    nodes: List<GNode>,
    edges: List<GEdge>,
    positions: Map<String, Offset>,
    prefs: GraphPrefs,
    typeColors: Map<String, Color>,
    selectedId: String?,
    relatedIds: Set<String>,
    onSelect: (String?) -> Unit,
    onOpenAppearance: () -> Unit,
    truncated: Boolean,
    totalNodes: Int,
    modifier: Modifier = Modifier,
) {
    val view = remember { GraphViewState() }
    val density = LocalDensity.current
    val hitSlop = with(density) { 20.dp.toPx() }
    val currentOnSelect by rememberUpdatedState(onSelect)
    val effectiveAnimate = prefs.animate && !LocalAppSettings.current.reduceMotion && selectedId != null
    val pulseState = rememberPulseState(effectiveAnimate)
    val edgeBaseColor = edgeColor(prefs)
    val labelPaint = remember {
        Paint().apply {
            isAntiAlias = true
            typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
            color = Color(0xFFF7F3FF).toArgb()
            setShadowLayer(4f, 0f, 1.5f, Color(0xCC07050E).toArgb())
        }
    }
    val edgeLabelPaint = remember {
        Paint().apply {
            isAntiAlias = true
            typeface = Typeface.create(Typeface.DEFAULT, Typeface.NORMAL)
            color = Color(0xFFF0E9FF).toArgb()
            textAlign = Paint.Align.CENTER
            setShadowLayer(3f, 0f, 1f, Color(0xCC07050E).toArgb())
        }
    }
    val labelColor = Color(0xFFF7F3FF)
    val graphBaseColor = when (prefs.background) {
        "graphite" -> Color(0xFF4A4A55)
        "obsidian" -> Color(0xFF6A5B8C)
        "midnight" -> Color(0xFF2A4A7A)
        else -> Color(0xFF8B5CF6)
    }
    val surfaceDark = Color(0xCC0A0715)

    Box(
        modifier = modifier
            .onSizeChanged { view.canvasSize = it }
            .semantics {
                contentDescription =
                    "Interactive knowledge graph with ${nodes.size} visible nodes and ${edges.size} links. " +
                        "Drag to pan, pinch to zoom, and tap a node to select it."
            },
    ) {
        Canvas(
            modifier = Modifier
                .fillMaxSize()
                .pointerInput(nodes, positions, prefs.nodeSize) {
                    detectTapGestures { tap ->
                        val size = view.canvasSize
                        val w = size.width.toFloat()
                        val h = size.height.toFloat()
                        if (w > 0f && h > 0f) {
                            val baseR = min(w, h) * 0.38f * view.zoom
                            val cx = w / 2f + view.pan.x
                            val cy = h / 2f + view.pan.y
                            var bestId: String? = null
                            var bestDist = Float.MAX_VALUE
                            for (n in nodes) {
                                val p = positions[n.id] ?: continue
                                val px = cx + p.x * baseR
                                val py = cy + p.y * baseR
                                val nodeR = with(density) {
                                    ((if (n.type == "project") 10.5f else 5.2f + n.weight * 2.4f).dp * prefs.nodeSize).toPx()
                                }
                                val dx = tap.x - px
                                val dy = tap.y - py
                                val d2 = dx * dx + dy * dy
                                val threshold = (hitSlop + nodeR) * (hitSlop + nodeR)
                                if (d2 <= threshold && d2 < bestDist) {
                                    bestDist = d2
                                    bestId = n.id
                                }
                            }
                            currentOnSelect(bestId)
                        }
                    }
                }
                .pointerInput(Unit) {
                    detectTransformGestures { centroid, panChange, zoomChange, _ ->
                        val size = view.canvasSize
                        val w = size.width.toFloat()
                        val h = size.height.toFloat()
                        if (w > 0f && h > 0f) {
                            val oldZoom = view.zoom
                            val newZoom = (oldZoom * zoomChange).coerceIn(0.5f, 4f)
                            if (newZoom != oldZoom) {
                                val baseR = min(w, h) * 0.38f
                                val center = Offset(w / 2f, h / 2f)
                                val norm = (centroid - (center + view.pan)) / (baseR * oldZoom)
                                view.pan = centroid - center - norm * (baseR * newZoom)
                                view.zoom = newZoom
                            }
                            view.pan += panChange
                        } else {
                            view.pan += panChange
                            view.zoom = (view.zoom * zoomChange).coerceIn(0.5f, 4f)
                        }
                    }
                },
        ) {
            val w = size.width
            val h = size.height
            val zoom = view.zoom
            val center = Offset(w / 2f + view.pan.x, h / 2f + view.pan.y)
            val baseR = min(w, h) * 0.38f * zoom
            val dense = nodes.size > 65
            val heavy = edges.size > 200
            val sel = selectedId
            val pulse = pulseState.value

            // Subtle depth details tied to the chosen graph background.
            if (prefs.background == "aurora") {
                drawCircle(
                    color = graphBaseColor.copy(alpha = 0.10f),
                    radius = baseR * 1.04f,
                    center = center,
                    style = Stroke(width = 1.dp.toPx()),
                )
                drawCircle(
                    color = graphBaseColor.copy(alpha = 0.06f),
                    radius = baseR * 1.34f,
                    center = center,
                    style = Stroke(width = 1.dp.toPx()),
                )
            } else if (!heavy) {
                val grid = 6
                val cellW = w / grid
                val cellH = h / grid
                val dotColor = Color.White.copy(alpha = 0.07f)
                for (gx in 0..grid) {
                    for (gy in 0..grid) {
                        drawCircle(dotColor, radius = 1.dp.toPx(), center = Offset(gx * cellW, gy * cellH))
                    }
                }
            }

            fun point(id: String): Offset? {
                val p = positions[id] ?: return null
                return Offset(center.x + p.x * baseR, center.y + p.y * baseR)
            }

            // Edges first so nodes stay crisp above them.
            val curved = prefs.edgeStyle != "straight" && !heavy
            val curvePath = if (curved) Path() else null
            for (e in edges) {
                val a = point(e.from) ?: continue
                val b = point(e.to) ?: continue
                val incident = sel != null && (e.from == sel || e.to == sel)
                val dim = sel != null && !incident
                val color = if (e.inferred) Amber else edgeBaseColor
                val pulseFactor = if (incident && prefs.animate) 0.35f + 0.55f * pulse else 1f
                val alpha = (prefs.edgeOpacity * (if (dim) 0.20f else 1f) * pulseFactor).coerceIn(0.05f, 1f)
                val width = (if (e.belongsTo) 1.7f else 1.05f).dp.toPx() * prefs.edgeThickness *
                    (if (incident) 1.3f else 1f)
                val dx = b.x - a.x
                val dy = b.y - a.y
                if (incident && !heavy) {
                    drawLine(
                        color = color.copy(alpha = (alpha * 0.22f).coerceIn(0.04f, 0.5f)),
                        start = a,
                        end = b,
                        strokeWidth = width * 3.2f,
                        cap = StrokeCap.Round,
                    )
                }
                if (curved && curvePath != null) {
                    val len = sqrt(dx * dx + dy * dy).coerceAtLeast(1f)
                    val bend = if (e.from < e.to) 0.10f else -0.10f
                    val mx = (a.x + b.x) / 2f - dy / len * len * bend
                    val my = (a.y + b.y) / 2f + dx / len * len * bend
                    curvePath.reset()
                    curvePath.moveTo(a.x, a.y)
                    curvePath.quadraticTo(mx, my, b.x, b.y)
                    drawPath(
                        path = curvePath,
                        color = color.copy(alpha = alpha),
                        style = Stroke(width = width, cap = StrokeCap.Round),
                    )
                    if (prefs.showEdgeLabels && !dense && !dim && e.relationLabel.isNotBlank()) {
                        edgeLabelPaint.textSize = 8.5.dp.toPx()
                        edgeLabelPaint.alpha = 170
                        val lx = 0.25f * a.x + 0.5f * mx + 0.25f * b.x
                        val ly = 0.25f * a.y + 0.5f * my + 0.25f * b.y - 4.dp.toPx()
                        drawContext.canvas.nativeCanvas.drawText(e.relationLabel, lx, ly, edgeLabelPaint)
                    }
                } else {
                    drawLine(
                        color = color.copy(alpha = alpha),
                        start = a,
                        end = b,
                        strokeWidth = width,
                        cap = StrokeCap.Round,
                    )
                    if (prefs.showEdgeLabels && !heavy && !dense && !dim && e.relationLabel.isNotBlank()) {
                        edgeLabelPaint.textSize = 8.5.dp.toPx()
                        edgeLabelPaint.alpha = 170
                        drawContext.canvas.nativeCanvas.drawText(
                            e.relationLabel,
                            (a.x + b.x) / 2f,
                            (a.y + b.y) / 2f - 4.dp.toPx(),
                            edgeLabelPaint,
                        )
                    }
                }
            }

            // Nodes with soft halos, type accents and clear selection rings.
            val baseTextPx = (if (dense) 9.5.dp else 11.dp).toPx()
            val selectedTextPx = 12.5.dp.toPx()
            val nodeTextPaint = labelPaint
            for (n in nodes) {
                val p = point(n.id) ?: continue
                val color = typeColors[n.type] ?: VioletBright
                val radius = (if (n.type == "project") 10.5f else 5.2f + n.weight * 2.4f).dp.toPx() * prefs.nodeSize
                val isSelected = n.id == sel
                val related = sel == null || n.id in relatedIds
                val nodeAlpha = if (related) 1f else 0.25f
                if (!dense || isSelected) {
                    drawCircle(
                        color = color.copy(alpha = 0.14f * nodeAlpha),
                        radius = radius * 2.35f,
                        center = p,
                    )
                }
                if (n.type == "project") {
                    drawCircle(
                        color = color.copy(alpha = 0.55f * nodeAlpha),
                        radius = radius + 3.5.dp.toPx(),
                        center = p,
                        style = Stroke(width = 1.4.dp.toPx()),
                    )
                }
                drawCircle(color = Color(0x9907050E), radius = radius + 1.5.dp.toPx(), center = p)
                drawCircle(color = color.copy(alpha = nodeAlpha), radius = radius, center = p)
                drawCircle(
                    color = Color.White.copy(alpha = 0.55f * nodeAlpha),
                    radius = radius * 0.32f,
                    center = p,
                    style = Stroke(width = 1.dp.toPx()),
                )
                if (n.inferred && n.type != "concept") {
                    drawCircle(
                        color = Amber.copy(alpha = 0.9f * nodeAlpha),
                        radius = radius + 3.5.dp.toPx(),
                        center = p,
                        style = Stroke(width = 1.3.dp.toPx()),
                    )
                }
                if (isSelected) {
                    val pulseRadius = radius + 5.dp.toPx() + (if (prefs.animate) pulse * 1.8.dp.toPx() else 0f)
                    drawCircle(
                        color = Color.White.copy(alpha = 0.16f),
                        radius = pulseRadius + 3.dp.toPx(),
                        center = p,
                    )
                    drawCircle(
                        color = Color.White.copy(alpha = 0.95f),
                        radius = pulseRadius,
                        center = p,
                        style = Stroke(width = 2.dp.toPx()),
                    )
                }
                val showLabel = isSelected ||
                    (prefs.showLabels && n.type == "project") ||
                    (prefs.showLabels && !dense && n.type == "decision") ||
                    (prefs.showLabels && !dense && nodes.size <= 28)
                if (showLabel) {
                    val label = if (isSelected) n.labelLong else n.labelShort
                    if (label.isNotBlank()) {
                        nodeTextPaint.textSize = if (isSelected) selectedTextPx else baseTextPx
                        val tw = nodeTextPaint.measureText(label)
                        nodeTextPaint.alpha = (if (related) 240 else 90)
                        drawContext.canvas.nativeCanvas.drawText(
                            label,
                            p.x - tw / 2f,
                            p.y + radius + 13.dp.toPx(),
                            nodeTextPaint,
                        )
                    }
                }
            }
        }

        // Compact graph metadata pill.
        Row(
            modifier = Modifier
                .align(Alignment.TopStart)
                .padding(10.dp)
                .clip(RoundedCornerShape(50))
                .background(surfaceDark)
                .padding(horizontal = 10.dp, vertical = 5.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Text(
                "${nodes.size} nodes · ${edges.size} links",
                style = MaterialTheme.typography.labelSmall,
                color = labelColor,
            )
            if (truncated && totalNodes > nodes.size) {
                Text(
                    "capped",
                    style = MaterialTheme.typography.labelSmall,
                    color = Amber,
                )
            }
        }

        // Appearance button floats over the canvas so the top bar stays minimal.
        GraphOverlayIconButton(
            icon = SvIcons.tune,
            contentDescription = "Graph appearance",
            onClick = onOpenAppearance,
            modifier = Modifier
                .align(Alignment.TopEnd)
                .padding(10.dp),
        )

        // Zoom controls in the corner. Reading zoom lives in its own composable
        // so panning and zooming never recompose the graph screen.
        GraphZoomControls(
            view = view,
            modifier = Modifier
                .align(Alignment.BottomEnd)
                .padding(10.dp),
        )
    }
}

@Composable
private fun GraphZoomControls(view: GraphViewState, modifier: Modifier = Modifier) {
    val zoom = view.zoom
    Column(
        modifier = modifier,
        horizontalAlignment = Alignment.End,
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        GraphZoomButton("+", "Zoom in") {
            view.zoom = (view.zoom * 1.3f).coerceIn(0.5f, 4f)
        }
        GraphZoomButton("${(zoom * 100).roundToInt()}%", "Reset view") {
            view.reset()
        }
        GraphZoomButton("−", "Zoom out") {
            view.zoom = (view.zoom / 1.3f).coerceIn(0.5f, 4f)
        }
    }
}

@Composable
private fun GraphOverlayIconButton(
    icon: Int,
    contentDescription: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Box(
        modifier = modifier
            .size(36.dp)
            .clip(CircleShape)
            .background(Color(0xCC0A0715))
            .border(1.dp, Color.White.copy(alpha = 0.16f), CircleShape)
            .clickable(role = Role.Button, onClick = onClick)
            .semantics { this.contentDescription = contentDescription },
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            painter = painterResource(icon),
            contentDescription = null,
            tint = Color(0xFFF7F3FF),
            modifier = Modifier.size(18.dp),
        )
    }
}

@Composable
private fun GraphZoomButton(label: String, description: String, onClick: () -> Unit) {
    Box(
        modifier = Modifier
            .heightIn(min = 34.dp)
            .clip(RoundedCornerShape(50))
            .background(Color(0xCC0A0715))
            .border(1.dp, Color.White.copy(alpha = 0.16f), RoundedCornerShape(50))
            .clickable(role = Role.Button, onClick = onClick)
            .semantics { contentDescription = description }
            .padding(horizontal = 10.dp, vertical = 6.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(label, style = MaterialTheme.typography.labelSmall, color = Color(0xFFF7F3FF))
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
    node: GNode,
    accent: Color,
    onOpenMemory: (String) -> Unit,
    onClear: () -> Unit,
    focusSelected: Boolean,
    onToggleFocus: () -> Unit,
) {
    val layer = node.layer?.replace('_', ' ').orEmpty()
    val meta = buildList {
        add(node.type)
        if (layer.isNotBlank()) add(layer)
        if (node.kind.isNotBlank()) add(node.kind)
        if (node.locked) add("locked")
    }.joinToString(" · ")
    GlassCard(accent = accent, padding = 12.dp) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            modifier = Modifier.fillMaxWidth(),
        ) {
            IconTile(
                icon = when (node.type) {
                    "project" -> SvIcons.folder_managed
                    "decision" -> SvIcons.verified
                    "document" -> SvIcons.document
                    "concept" -> SvIcons.lightbulb
                    else -> kindIcon(node.kind)
                },
                tint = accent,
                size = 38.dp,
                iconSize = 19.dp,
                corner = 12.dp,
            )
            Column(Modifier.weight(1f)) {
                Text(
                    node.label,
                    style = MaterialTheme.typography.titleMedium,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    meta,
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        if (node.openable) {
            Spacer(Modifier.height(8.dp))
            PrimaryButton(
                text = "Open memory",
                modifier = Modifier.fillMaxWidth(),
                onClick = { onOpenMemory(node.id) },
            )
        }
        Spacer(Modifier.height(6.dp))
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            SvFilterChip("Focus", focusSelected, Cyan) { onToggleFocus() }
            SmallActionLabel("Clear", color = VioletBright, onClick = onClear)
        }
    }
}

@Composable
private fun MemoryNodeRow(
    node: GNode,
    accent: Color,
    onClick: () -> Unit,
) {
    val layer = node.layer?.replace('_', ' ')
    val meta = listOf(node.type, layer.orEmpty(), node.kind).filter { it.isNotBlank() }.joinToString(" · ")
    GlassCard(onClick = onClick, accent = accent, padding = 11.dp) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            IconTile(
                icon = when (node.type) {
                    "decision" -> SvIcons.verified
                    "document" -> SvIcons.document
                    else -> kindIcon(node.kind)
                },
                tint = accent,
                size = 36.dp,
                iconSize = 18.dp,
                corner = 11.dp,
            )
            Column(Modifier.weight(1f)) {
                Text(
                    node.label,
                    style = MaterialTheme.typography.titleMedium,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                if (meta.isNotBlank()) {
                    Text(
                        meta,
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
            SvIcon(
                SvIcons.chevron_right,
                null,
                Modifier.size(18.dp),
                tint = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun GraphAppearanceDialog(
    prefs: GraphPrefs,
    onApply: (GraphPrefs) -> Unit,
    onDismiss: () -> Unit,
) {
    var colorTarget by remember { mutableStateOf("memory") }
    val colors = MaterialTheme.colorScheme
    Dialog(
        onDismissRequest = onDismiss,
        properties = DialogProperties(usePlatformDefaultWidth = false),
    ) {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .padding(horizontal = 16.dp, vertical = 24.dp),
            contentAlignment = Alignment.Center,
        ) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .fillMaxHeight(0.9f)
                    .clip(RoundedCornerShape(SvRadius.sheet))
                    .background(colors.surfaceVariant)
                    .border(1.dp, colors.outline.copy(alpha = 0.6f), RoundedCornerShape(SvRadius.sheet))
                    .padding(horizontal = 16.dp, vertical = 12.dp),
            ) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        "Graph appearance",
                        style = MaterialTheme.typography.titleLarge,
                        modifier = Modifier.weight(1f),
                    )
                    SvGlassIconButton(
                        icon = SvIcons.close,
                        contentDescription = "Close graph appearance",
                        onClick = onDismiss,
                    )
                }
                Column(
                    modifier = Modifier
                        .weight(1f)
                        .verticalScroll(rememberScrollState())
                        .padding(top = 4.dp, bottom = 8.dp),
                ) {
                    AppearanceGroup("Layout") {
                        listOf("force" to "Force", "hierarchical" to "Hierarchy", "radial" to "Radial", "cluster" to "Clusters").forEach { (id, label) ->
                            SvFilterChip(label, prefs.layout == id, Violet) { onApply(prefs.copy(layout = id)) }
                        }
                    }
                    AppearanceGroup("Nodes") {
                        listOf(0.75f to "Compact", 1f to "Default", 1.35f to "Large", 1.7f to "XL").forEach { (v, label) ->
                            SvFilterChip(label, prefs.nodeSize == v, Cyan) { onApply(prefs.copy(nodeSize = v)) }
                        }
                    }
                    AppearanceGroup("Links") {
                        listOf(0.6f to "Thin", 1f to "Normal", 1.6f to "Bold").forEach { (v, label) ->
                            SvFilterChip(label, prefs.edgeThickness == v, Cyan) { onApply(prefs.copy(edgeThickness = v)) }
                        }
                        listOf(0.35f to "Faint", 0.62f to "Balanced", 0.9f to "Strong").forEach { (v, label) ->
                            SvFilterChip(label, prefs.edgeOpacity == v, VioletBright) { onApply(prefs.copy(edgeOpacity = v)) }
                        }
                        SvFilterChip("Curved", prefs.edgeStyle == "curved", Mint) { onApply(prefs.copy(edgeStyle = "curved")) }
                        SvFilterChip("Straight", prefs.edgeStyle == "straight", Mint) { onApply(prefs.copy(edgeStyle = "straight")) }
                    }
                    AppearanceGroup("Background") {
                        listOf("aurora", "midnight", "obsidian", "graphite").forEach { bg ->
                            SvFilterChip(bg.replaceFirstChar { it.uppercase() }, prefs.background == bg, Cyan) {
                                onApply(prefs.copy(background = bg))
                            }
                        }
                    }
                    AppearanceGroup("Colour") {
                        listOf("violet", "ocean", "ember", "monochrome").forEach { scheme ->
                            SvFilterChip(
                                when (scheme) {
                                    "monochrome" -> "Mono"
                                    else -> scheme.replaceFirstChar { it.uppercase() }
                                },
                                prefs.colorScheme == scheme,
                                Violet,
                            ) { onApply(prefs.copy(colorScheme = scheme)) }
                        }
                        GRAPH_PALETTE.forEach { hex ->
                            SvFilterChip(hex, prefs.accent.equals(hex, ignoreCase = true), parseHexColor(hex)) {
                                onApply(prefs.copy(accent = hex))
                            }
                        }
                    }
                    AppearanceGroup("Labels & motion") {
                        SvFilterChip("Node labels", prefs.showLabels, Mint) { onApply(prefs.copy(showLabels = !prefs.showLabels)) }
                        SvFilterChip("Edge labels", prefs.showEdgeLabels, Mint) { onApply(prefs.copy(showEdgeLabels = !prefs.showEdgeLabels)) }
                        SvFilterChip("Animation", prefs.animate, Amber) { onApply(prefs.copy(animate = !prefs.animate)) }
                    }
                    AppearanceGroup("Type colours") {
                        GRAPH_TYPES.forEach { type ->
                            SvFilterChip(type.replaceFirstChar { it.uppercase() }, colorTarget == type, nodeColor(type, prefs)) {
                                colorTarget = type
                            }
                        }
                        GRAPH_PALETTE.forEach { hex ->
                            SvFilterChip(
                                hex,
                                prefs.nodeColors[colorTarget].equals(hex, ignoreCase = true),
                                parseHexColor(hex),
                            ) {
                                onApply(prefs.copy(nodeColors = prefs.nodeColors + (colorTarget to hex)))
                            }
                        }
                        if (prefs.nodeColors.containsKey(colorTarget)) {
                            SmallActionLabel("Clear ${colorTarget}", color = Amber) {
                                onApply(prefs.copy(nodeColors = prefs.nodeColors - colorTarget))
                            }
                        }
                    }
                }
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    SmallActionLabel("Reset", color = Rose) { onApply(GraphPrefs()) }
                    SecondaryButton("Done", Modifier.weight(1f), onClick = onDismiss)
                }
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun AppearanceGroup(title: String, content: @Composable () -> Unit) {
    Text(title, style = MaterialTheme.typography.labelLarge, color = VioletBright)
    Spacer(Modifier.height(4.dp))
    FlowRow(
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) { content() }
    Spacer(Modifier.height(10.dp))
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

/**
 * Deterministic layouts for the four supported modes. Coordinates are
 * normalized roughly to [-1, 1] so the Compose canvas can map them directly.
 */
private fun layoutNodes(nodes: List<GNode>, edges: List<GEdge>, layout: String): Map<String, Offset> {
    if (nodes.isEmpty()) return emptyMap()
    return when (layout) {
        "hierarchical" -> hierarchicalLayout(nodes)
        "radial" -> radialLayout(nodes)
        "cluster" -> clusterLayout(nodes)
        else -> forceLayout(nodes, edges)
    }
}

private fun radialLayout(items: List<GNode>): Map<String, Offset> {
    val map = HashMap<String, Offset>(items.size * 2)
    val projects = items.filter { it.type == "project" }
    val rest = items.filter { it.type != "project" }
    projects.forEachIndexed { i, n ->
        val angle = (i.toDouble() / projects.size.coerceAtLeast(1)) * PI * 2 - PI / 2
        val r = if (projects.size <= 1) 0.0 else 0.34
        map[n.id] = Offset((cos(angle) * r).toFloat(), (sin(angle) * r).toFloat())
    }
    val inner = ArrayList<GNode>()
    val outer = ArrayList<GNode>()
    for (n in rest) {
        if (n.layer == "decision" || n.layer == "long_term" || n.type == "concept") inner.add(n) else outer.add(n)
    }
    inner.forEachIndexed { i, n ->
        val angle = (i.toDouble() / inner.size.coerceAtLeast(1)) * PI * 2 + 0.4
        val ring = if (projects.size <= 1) 0.5 else 0.62
        map[n.id] = Offset((cos(angle) * ring).toFloat(), (sin(angle) * ring).toFloat())
    }
    val outerRings = ((outer.size + 21) / 22).coerceIn(1, 3)
    if (outer.isNotEmpty()) {
        val counts = IntArray(outerRings) { ring ->
            outer.size / outerRings + if (ring < outer.size % outerRings) 1 else 0
        }
        val positionsInRing = IntArray(outerRings)
        outer.forEachIndexed { i, n ->
            val ring = i % outerRings
            val indexInRing = positionsInRing[ring]++
            val count = counts[ring].coerceAtLeast(1)
            val angle = (indexInRing.toDouble() / count) * PI * 2 - 0.2 + ring * 0.35
            val radius = if (outerRings == 1) 0.92 else 0.70 + ring * (0.25 / (outerRings - 1))
            map[n.id] = Offset((cos(angle) * radius).toFloat(), (sin(angle) * radius).toFloat())
        }
    }
    return map
}

private fun hierarchicalLayout(items: List<GNode>): Map<String, Offset> {
    val map = HashMap<String, Offset>(items.size * 2)
    fun levelOf(n: GNode): Int = when {
        n.type == "project" -> 0
        n.type == "decision" -> 1
        n.type == "document" || n.layer == "long_term" -> 2
        n.type == "concept" || n.type == "person" -> 3
        else -> 2
    }
    val groups = items.groupBy { levelOf(it) }
    for (level in 0..3) {
        val group = groups[level] ?: continue
        val columns = ceil(sqrt(group.size.toDouble() * 1.3)).toInt().coerceIn(1, 9)
        val rows = (group.size + columns - 1) / columns
        val rowGap = if (rows <= 1) 0f else (0.40f / (rows - 1)).coerceAtMost(0.34f)
        group.forEachIndexed { i, n ->
            val col = i % columns
            val row = i / columns
            val x = if (columns == 1) 0f else -0.90f + 1.80f * (col.toFloat() / (columns - 1))
            val y = -0.78f + level * 0.52f + (row.toFloat() - (rows - 1) / 2f) * rowGap
            map[n.id] = Offset(x, y.coerceIn(-0.96f, 0.96f))
        }
    }
    return map
}

private fun clusterLayout(items: List<GNode>): Map<String, Offset> {
    val map = HashMap<String, Offset>(items.size * 2)
    val groups = items.groupBy { it.type }.toList().sortedBy { it.first }
    val centers = groups.mapIndexed { i, (type, _) ->
        val angle = (i.toDouble() / groups.size.coerceAtLeast(1)) * PI * 2 - PI / 2
        val centerRadius = if (groups.size <= 1) 0.0 else 0.54
        type to Offset((cos(angle) * centerRadius).toFloat(), (sin(angle) * centerRadius).toFloat())
    }.toMap()
    for ((type, group) in groups) {
        val center = centers[type] ?: Offset.Zero
        if (group.size == 1) {
            map[group[0].id] = center
        } else {
            val maxR = min(0.38f, 0.10f + sqrt(group.size.toFloat()) * 0.035f)
            group.forEachIndexed { i, n ->
                val angle = i * 2.3999632f
                val r = maxR * sqrt((i + 0.5f) / group.size)
                map[n.id] = Offset(
                    center.x + cos(angle) * r,
                    center.y + sin(angle) * r,
                )
            }
        }
    }
    return map
}

/**
 * Scalable force layout. Repulsion between cells uses a spatial-grid
 * approximation while exact pairwise repulsion is kept inside each small
 * cell, avoiding an O(n^2) all-pairs pass for large graphs.
 */
private fun forceLayout(items: List<GNode>, edges: List<GEdge>): Map<String, Offset> {
    val n = items.size
    if (n == 0) return emptyMap()
    val base = radialLayout(items)
    val xs = FloatArray(n)
    val ys = FloatArray(n)
    items.forEachIndexed { i, node ->
        val p = base[node.id] ?: Offset.Zero
        xs[i] = (p.x + ((i * 37 % 13) / 13f - 0.5f) * 0.08f).coerceIn(-0.96f, 0.96f)
        ys[i] = (p.y + ((i * 53 % 17) / 17f - 0.5f) * 0.08f).coerceIn(-0.96f, 0.96f)
    }
    val indexById = HashMap<String, Int>(n * 2)
    items.forEachIndexed { i, node -> indexById[node.id] = i }
    val edgePairs = ArrayList<Pair<Int, Int>>()
    val seenPairs = HashSet<Long>()
    for (e in edges) {
        val a = indexById[e.from] ?: continue
        val b = indexById[e.to] ?: continue
        if (a == b) continue
        val lo = min(a, b)
        val hi = max(a, b)
        val key = (lo.toLong() shl 32) or hi.toLong()
        if (seenPairs.add(key)) edgePairs.add(lo to hi)
    }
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

    val gridN = 13
    val cellSize = 0.18f
    val cellCountTotal = gridN * gridN
    val cellOf = IntArray(n)
    val cellCount = IntArray(cellCountTotal)
    val cellSumX = FloatArray(cellCountTotal)
    val cellSumY = FloatArray(cellCountTotal)
    val cellHead = IntArray(cellCountTotal)
    val cellNext = IntArray(n)
    val fx = FloatArray(n)
    val fy = FloatArray(n)

    repeat(iterations) {
        java.util.Arrays.fill(cellCount, 0)
        java.util.Arrays.fill(cellSumX, 0f)
        java.util.Arrays.fill(cellSumY, 0f)
        java.util.Arrays.fill(cellHead, -1)
        for (i in 0 until n) {
            val gx = ((xs[i] + 1.1f) / cellSize).toInt().coerceIn(0, gridN - 1)
            val gy = ((ys[i] + 1.1f) / cellSize).toInt().coerceIn(0, gridN - 1)
            val c = gx * gridN + gy
            cellOf[i] = c
            cellCount[c]++
            cellSumX[c] += xs[i]
            cellSumY[c] += ys[i]
            cellNext[i] = cellHead[c]
            cellHead[c] = i
        }
        for (i in 0 until n) {
            var axisX = 0f
            var axisY = 0f
            val own = cellOf[i]
            // Exact repulsion for the few nodes sharing this grid cell.
            var j = cellHead[own]
            while (j != -1) {
                if (j != i) {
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
                    axisX += dx / d * inv
                    axisY += dy / d * inv
                }
                j = cellNext[j]
            }
            // Approximate every other cell by its centroid and node count.
            for (c in 0 until cellCountTotal) {
                val cnt = cellCount[c]
                if (c == own || cnt == 0) continue
                val cx = cellSumX[c] / cnt
                val cy = cellSumY[c] / cnt
                var dx = xs[i] - cx
                var dy = ys[i] - cy
                var d2 = dx * dx + dy * dy
                if (d2 < 0.0016f) {
                    dx += ((i + c) % 7 - 3) * 0.008f
                    dy += ((i * 3 + c) % 7 - 3) * 0.008f
                    d2 = dx * dx + dy * dy + 0.0016f
                }
                val inv = repulsion * cnt / d2
                val d = sqrt(d2)
                axisX += dx / d * inv
                axisY += dy / d * inv
            }
            fx[i] = axisX
            fy[i] = axisY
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
    val map = HashMap<String, Offset>(n * 2)
    items.forEachIndexed { i, node -> map[node.id] = Offset(xs[i], ys[i]) }
    return map
}
