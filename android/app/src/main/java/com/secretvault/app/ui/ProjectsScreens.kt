package com.secretvault.app.ui

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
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
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.secretvault.app.data.ApiException
import com.secretvault.app.data.OperationProgress
import com.secretvault.app.data.PackageInspection
import com.secretvault.app.data.VaultRepository
import com.secretvault.app.data.arr
import com.secretvault.app.data.obj
import com.secretvault.app.data.objects
import com.secretvault.app.data.str
import com.secretvault.app.data.strings
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

/** Screen 7 of 17: Projects. Scoped knowledge spaces with real counts. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun ProjectsScreen(repo: VaultRepository, onOpenProject: (String) -> Unit, onBack: (() -> Unit)? = null) {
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
    var createError by remember { mutableStateOf<String?>(null) }
    var importError by remember { mutableStateOf<String?>(null) }
    var inspecting by remember { mutableStateOf(false) }
    var importing by remember { mutableStateOf(false) }
    var inspection by remember { mutableStateOf<PackageInspection?>(null) }
    var preview by remember { mutableStateOf<JSONObject?>(null) }
    var showImport by remember { mutableStateOf(false) }
    var importName by remember { mutableStateOf("") }
    var importDescription by remember { mutableStateOf("") }
    var importColor by remember { mutableStateOf("#8B5CF6") }
    var importSummary by remember { mutableStateOf<String?>(null) }
    var importMarker by remember { mutableStateOf<File?>(null) }
    var importCancelling by remember { mutableStateOf(false) }
    var importProgress by remember { mutableStateOf<OperationProgress?>(null) }
    var importOpId by remember { mutableStateOf<String?>(null) }
    var inspectProgress by remember { mutableStateOf<OperationProgress?>(null) }
    val currentInspection = rememberUpdatedState(inspection)
    val currentImportMarker = rememberUpdatedState(importMarker)

    DisposableEffect(Unit) {
        onDispose {
            val marker = currentImportMarker.value
            if (marker != null) repo.requestCancel(marker)
            repo.discardPackageInspection(currentInspection.value)
        }
    }

    fun load() {
        runner.run({ loading = it }, { error = it }) {
            projects = repo.callArray("projects.list").objects()
        }
    }
    LaunchedEffect(Unit) { load() }

    fun closeImportDialog() {
        if (importing) return
        showImport = false
        importError = null
        importCancelling = false
        repo.clearCancelMarker(importMarker)
        importMarker = null
        importProgress = null
        importOpId = null
        repo.discardPackageInspection(inspection)
        inspection = null
        preview = null
    }

    val importLauncher = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) {
            runner.run({ inspecting = it }, { importError = it; inspectProgress = null }) {
                repo.discardPackageInspection(inspection)
                inspectProgress = null
                val result = repo.inspectProjectPackageUri(uri) { p -> inspectProgress = p }
                inspectProgress = null
                inspection = result
                val p = result.preview
                preview = p
                importName = p.str("name")
                importDescription = p.str("description")
                importColor = p.str("color", "#8B5CF6")
                showImport = true
            }
        }
    }

    SvScaffold(
        title = "Projects",
        subtitle = "${projects.size} project${if (projects.size == 1) "" else "s"} · isolated graphs",
        onBack = onBack,
        actions = {
            SvGlassIconButton(
                icon = SvIcons.folder_zip,
                contentDescription = "Import ZIP",
                onClick = {
                    importError = null
                    importLauncher.launch(arrayOf("application/zip", "application/x-zip-compressed", "application/octet-stream"))
                },
            )
            SvGlassIconButton(
                icon = SvIcons.add,
                contentDescription = "New project",
                onClick = {
                    createError = null
                    showCreate = true
                },
            )
        },
    ) { padding ->
        Column(modifier = Modifier.fillMaxSize().padding(padding).padding(horizontal = 16.dp)) {
            ErrorBanner(error ?: importError) { error = null; importError = null }
            if (inspecting) {
                OperationProgressCard(progress = inspectProgress, title = "Reading & validating archive")
                    ?: LoadingRow("Validating archive…")
            }
            Spacer(Modifier.height(8.dp))
            if (loading && projects.isEmpty()) {
                SkeletonList(3)
                LoadingRow("Opening projects…")
            } else if (projects.isEmpty()) {
                EmptyState(
                    title = "No projects yet",
                    detail = "Group memories by project for context assembly, decisions and graph views.",
                    icon = SvIcons.rocket,
                    action = {
                        PrimaryButton("Create first project", onClick = { showCreate = true })
                    },
                )
            } else {
                LazyColumn(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    items(projects, key = { it.str("id") }) { p ->
                        val accent = parseHexColor(p.str("color", "#8B5CF6"))
                        GlassCard(onClick = { onOpenProject(p.str("id")) }, accent = accent, padding = 12.dp) {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(12.dp),
                            ) {
                                IconTile(icon = SvIcons.folder_managed, tint = accent, size = 46.dp, iconSize = 23.dp, corner = 14.dp)
                                Column(Modifier.weight(1f)) {
                                    Text(
                                        privateTextOr(p.str("name"), "Untitled project"),
                                        style = MaterialTheme.typography.titleLarge,
                                        maxLines = 2,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                    if (p.str("description").isNotBlank()) {
                                        Text(
                                            privateText(p.str("description")),
                                            style = MaterialTheme.typography.bodySmall,
                                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                                            maxLines = 2,
                                            overflow = TextOverflow.Ellipsis,
                                        )
                                    }
                                    Spacer(Modifier.height(5.dp))
                                    Row(
                                        verticalAlignment = Alignment.CenterVertically,
                                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                                    ) {
                                        Box(
                                            modifier = Modifier
                                                .size(7.dp)
                                                .clip(RoundedCornerShape(50))
                                                .background(accent),
                                        )
                                        Text(
                                            "${p.optInt("memory_count")} memories · ${p.optInt("decision_count")} decisions · ${relativeTime(p.optLong("updated_at"))}",
                                            style = MaterialTheme.typography.labelSmall,
                                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
                                            modifier = Modifier.weight(1f),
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
    }

    if (showCreate) {
        AlertDialog(
            onDismissRequest = { if (!saving) showCreate = false },
            shape = RoundedCornerShape(SvRadius.sheet),
            containerColor = MaterialTheme.colorScheme.surfaceVariant,
            title = { Text("New project", style = MaterialTheme.typography.headlineSmall) },
            text = {
                Column {
                    ErrorBanner(createError) { createError = null }
                    val mask = if (privacyHidden()) PasswordVisualTransformation() else VisualTransformation.None
                    SvTextField(name, { name = it }, "Name", leadingIcon = SvIcons.folder_managed, visualTransformation = mask)
                    Spacer(Modifier.height(8.dp))
                    SvTextField(description, { description = it }, "Description", singleLine = false, minLines = 2, maxLines = 4, visualTransformation = mask)
                    Spacer(Modifier.height(10.dp))
                    Text("Accent", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    Spacer(Modifier.height(6.dp))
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
                TextButton(
                    enabled = !saving,
                    onClick = {
                        if (name.isBlank()) {
                            createError = "Project name is required"
                            return@TextButton
                        }
                        runner.run({ saving = it }, { createError = it }) {
                            repo.call(
                                "projects.create",
                                JSONObject().put("name", name.trim()).put("description", description).put("color", color.trim()),
                            )
                            showCreate = false
                            name = ""
                            description = ""
                            color = "#8B5CF6"
                            load()
                        }
                    },
                ) {
                    Text(
                        if (saving) "Creating…" else "Create",
                        color = MaterialTheme.colorScheme.primary,
                        fontWeight = FontWeight.SemiBold,
                    )
                }
            },
            dismissButton = {
                TextButton(enabled = !saving, onClick = { showCreate = false }) {
                    Text("Cancel", color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            },
        )
    }

    val pv = preview
    if (showImport && pv != null) {
        val supported = pv.optBoolean("supported")
        val idConflict = pv.optBoolean("id_conflict")
        val nameConflict = pv.optBoolean("name_conflict")
        val counts = pv.obj("counts")
        val unsupported = pv.arr("unsupported_files").strings()
        val warnings = pv.arr("warnings").strings()
        val isPackage = pv.optBoolean("is_secretvault_package")
        AlertDialog(
            onDismissRequest = { closeImportDialog() },
            shape = RoundedCornerShape(SvRadius.sheet),
            containerColor = MaterialTheme.colorScheme.surfaceVariant,
            title = { Text(if (isPackage) "Import project package" else "Import ZIP archive", style = MaterialTheme.typography.titleLarge) },
            text = {
                Column(modifier = Modifier.verticalScroll(rememberScrollState())) {
                    ErrorBanner(importError) { importError = null }
                    if (importing) {
                        OperationProgressCard(
                            progress = importProgress,
                            title = "Importing project package",
                            onCancel = {
                                if (!importCancelling) {
                                    importCancelling = true
                                    repo.requestCancel(importMarker)
                                    importOpId?.let { id ->
                                        scope.launch { runCatching { repo.cancelOperation(id) } }
                                    }
                                }
                            },
                            cancelling = importCancelling,
                        )
                        Spacer(Modifier.height(8.dp))
                    }
                    Text(
                        if (isPackage) "Verified SecretVault package · format v${pv.optInt("format_version")} · app ${pv.str("app_version").ifBlank { "unknown" }}"
                        else "Generic ZIP · files become memories, folders are preserved",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    Spacer(Modifier.height(8.dp))
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        Pill("${counts.optInt("memories")} memories", Violet)
                        Pill("${counts.optInt("attachments")} attachments", Cyan)
                        if (isPackage) {
                            Pill("${counts.optInt("relationships")} links", Mint)
                            Pill("${counts.optInt("folders")} folders", Amber)
                        }
                    }
                    if (!supported) {
                        Spacer(Modifier.height(8.dp))
                        Text(
                            "This package uses a newer format version than this app supports. Update SecretVault to import it.",
                            style = MaterialTheme.typography.bodyMedium,
                            color = Amber,
                        )
                    }
                    if (supported && (idConflict || nameConflict)) {
                        Spacer(Modifier.height(8.dp))
                        Text(
                            "This " + listOfNotNull(
                                "id".takeIf { idConflict },
                                "name".takeIf { nameConflict },
                            ).joinToString(" and ") + " already exists. Import creates a separate copy; nothing is overwritten.",
                            style = MaterialTheme.typography.bodySmall,
                            color = Amber,
                        )
                    }
                    if (supported) {
                        Spacer(Modifier.height(10.dp))
                        val mask = if (privacyHidden()) PasswordVisualTransformation() else VisualTransformation.None
                        SvTextField(importName, { importName = it }, "Project name", leadingIcon = SvIcons.folder_managed, enabled = !importing, visualTransformation = mask)
                        Spacer(Modifier.height(8.dp))
                        SvTextField(importDescription, { importDescription = it }, "Description", singleLine = false, minLines = 2, maxLines = 3, enabled = !importing, visualTransformation = mask)
                        Spacer(Modifier.height(8.dp))
                        Text("Accent", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        Spacer(Modifier.height(6.dp))
                        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                            listOf("#8B5CF6", "#22D3EE", "#34D399", "#FBBF24", "#FB7185").forEach { c ->
                                SvFilterChip(
                                    text = c,
                                    selected = importColor.equals(c, ignoreCase = true),
                                    color = parseHexColor(c),
                                    onClick = { importColor = c },
                                )
                            }
                        }
                    }
                    if (unsupported.isNotEmpty()) {
                        Spacer(Modifier.height(8.dp))
                        Text(
                            "${unsupported.size} unsupported file(s) kept as encrypted attachments: " +
                                privateText(unsupported.take(3).joinToString(", ")) + if (unsupported.size > 3) " +${unsupported.size - 3} more" else "",
                            style = MaterialTheme.typography.bodySmall,
                            color = Amber,
                        )
                    }
                    if (warnings.isNotEmpty()) {
                        Spacer(Modifier.height(6.dp))
                        warnings.take(4).forEach { w ->
                            Text("• ${privateText(w)}", style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                        if (warnings.size > 4) {
                            Text("+${warnings.size - 4} more notice(s)", style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                    }
                }
            },
            confirmButton = {
                TextButton(
                    enabled = supported && !importing && importName.isNotBlank(),
                    onClick = {
                        val current = inspection ?: return@TextButton
                        val marker = repo.newCancelMarker()
                        val opId = repo.newOperationId("package_import")
                        importMarker = marker
                        importOpId = opId
                        importCancelling = false
                        importProgress = null
                        runner.run(
                            { importing = it },
                            { err ->
                                importError = err
                                importCancelling = false
                                importMarker = null
                                importOpId = null
                                importProgress = null
                            },
                        ) {
                            val res = repo.importProjectPackage(
                                current,
                                importName,
                                importDescription,
                                importColor,
                                "copy",
                                cancelMarker = marker,
                                operationId = opId,
                                onProgress = { p -> importProgress = p },
                            )
                            importMarker = null
                            importOpId = null
                            importProgress = null
                            importCancelling = false
                            inspection = null
                            preview = null
                            showImport = false
                            val warningsList = res.arr("warnings").strings()
                            importSummary = buildString {
                                append("Imported ${res.optInt("memories_imported")} memories and ${res.optInt("attachments_imported")} attachments.")
                                if (res.optBoolean("remapped_ids")) append(" Separate copy with new ids.")
                                val skipped = res.arr("unsupported_files").strings()
                                if (skipped.isNotEmpty()) append(" ${skipped.size} unsupported file(s) preserved as attachments.")
                                if (warningsList.isNotEmpty()) append(" " + warningsList.take(2).joinToString(" "))
                            }
                            load()
                        }
                    },
                ) {
                    Text(
                        when {
                            importing && importCancelling -> "Cancelling…"
                            importing -> "Importing…"
                            !supported -> "Unsupported"
                            else -> "Import as project"
                        },
                        color = if (supported) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
                        fontWeight = FontWeight.SemiBold,
                    )
                }
            },
            dismissButton = {
                if (importing) {
                    TextButton(
                        enabled = !importCancelling,
                        onClick = {
                            if (!importCancelling) {
                                importCancelling = true
                                repo.requestCancel(importMarker)
                                importOpId?.let { id ->
                                    scope.launch { runCatching { repo.cancelOperation(id) } }
                                }
                            }
                        },
                    ) {
                        Text(if (importCancelling) "Cancelling…" else "Cancel import", color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                } else {
                    TextButton(onClick = { closeImportDialog() }) {
                        Text(if (supported) "Cancel" else "Close", color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
            },
        )
    }

    val summary = importSummary
    if (summary != null) {
        AlertDialog(
            onDismissRequest = { importSummary = null },
            shape = RoundedCornerShape(SvRadius.sheet),
            containerColor = MaterialTheme.colorScheme.surfaceVariant,
            title = { Text("Import complete", style = MaterialTheme.typography.headlineSmall) },
            text = { Text(summary, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant) },
            confirmButton = {
                TextButton(onClick = { importSummary = null }) {
                    Text("Done", color = MaterialTheme.colorScheme.primary, fontWeight = FontWeight.SemiBold)
                }
            },
        )
    }

}

@Composable
private fun ContextSectionHeader(
    title: String,
    subtitle: String,
    icon: Int,
    iconTint: Color,
    accent: Color?,
    expanded: Boolean,
    onToggle: () -> Unit,
) {
    GlassCard(accent = accent, padding = 14.dp, onClick = onToggle) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            IconTile(icon = icon, tint = iconTint, size = 38.dp, iconSize = 19.dp, corner = 12.dp)
            Column(Modifier.weight(1f)) {
                Text(title, style = MaterialTheme.typography.titleMedium)
                Text(
                    subtitle,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            SvIcon(
                if (expanded) SvIcons.expand_less else SvIcons.expand_more,
                if (expanded) "Collapse" else "Expand",
                Modifier.size(20.dp),
                tint = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

fun parseHexColor(hex: String, fallback: Color = Violet): Color {
    return try {
        val clean = hex.trim().removePrefix("#")
        if (clean.length == 6) Color(android.graphics.Color.parseColor("#$clean")) else fallback
    } catch (_: Exception) {
        fallback
    }
}

private const val PROJECT_CONTEXT_PAGE_SIZE = 50

/** Screen 8 of 17: Project details. Context assembled from real project data. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun ProjectDetailScreen(
    repo: VaultRepository,
    projectId: String,
    onBack: () -> Unit,
    onOpenMemory: (String) -> Unit,
    onOpenGraph: (String) -> Unit,
) {
    val scope = rememberCoroutineScope()
    val runner = remember { ActionRunner(scope) }
    var loading by remember { mutableStateOf(true) }
    var loadingMoreContext by remember { mutableStateOf(false) }
    var contextOffset by remember { mutableStateOf(0) }
    var contextHasMore by remember { mutableStateOf(false) }
    var decisionsExpanded by rememberSaveable { mutableStateOf<Boolean?>(null) }
    var longTermExpanded by rememberSaveable { mutableStateOf<Boolean?>(null) }
    var recentExpanded by rememberSaveable { mutableStateOf<Boolean?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var context by remember { mutableStateOf<JSONObject?>(null) }
    var busy by remember { mutableStateOf(false) }
    var showDelete by remember { mutableStateOf(false) }
    var showExportWarning by remember { mutableStateOf(false) }
    var exporting by remember { mutableStateOf(false) }
    var exportError by remember { mutableStateOf<String?>(null) }
    var exportSuccess by remember { mutableStateOf<String?>(null) }
    var pendingExport by remember { mutableStateOf<File?>(null) }
    var exportMarker by remember { mutableStateOf<File?>(null) }
    var exportCancelling by remember { mutableStateOf(false) }
    var exportProgress by remember { mutableStateOf<OperationProgress?>(null) }
    var exportOpId by remember { mutableStateOf<String?>(null) }
    var saveProgress by remember { mutableStateOf<OperationProgress?>(null) }
    var deleteProgress by remember { mutableStateOf<OperationProgress?>(null) }
    var deleteOpId by remember { mutableStateOf<String?>(null) }
    var deleteCancelling by remember { mutableStateOf(false) }
    val currentPendingExport = rememberUpdatedState(pendingExport)
    val currentExportMarker = rememberUpdatedState(exportMarker)

    fun contextHasNextPage(page: JSONObject): Boolean =
        page.arr("decisions").length() >= PROJECT_CONTEXT_PAGE_SIZE ||
            page.arr("long_term").length() >= PROJECT_CONTEXT_PAGE_SIZE ||
            page.arr("memories").length() >= PROJECT_CONTEXT_PAGE_SIZE

    fun load() {
        runner.run({ loading = it }, { error = it }) {
            val res = repo.call(
                "project.context",
                JSONObject()
                    .put("project_id", projectId)
                    .put("limit", PROJECT_CONTEXT_PAGE_SIZE)
                    .put("offset", 0)
                    .put("include_sensitive", false)
                    .put("include_locked", false),
            )
            context = res
            contextOffset = PROJECT_CONTEXT_PAGE_SIZE
            contextHasMore = contextHasNextPage(res)
        }
    }
    LaunchedEffect(projectId) { load() }

    fun loadMoreContext() {
        if (loading || loadingMoreContext || !contextHasMore) return
        loadingMoreContext = true
        scope.launch {
            try {
                val page = repo.call(
                    "project.context",
                    JSONObject()
                        .put("project_id", projectId)
                        .put("limit", PROJECT_CONTEXT_PAGE_SIZE)
                        .put("offset", contextOffset)
                        .put("include_sensitive", false)
                        .put("include_locked", false),
                )
                val current = context
                if (current != null) {
                    val merged = JSONObject(current.toString())
                    listOf("decisions", "long_term", "memories").forEach { key ->
                        val combined = JSONArray()
                        val old = current.optJSONArray(key)
                        if (old != null) {
                            for (i in 0 until old.length()) combined.put(old.opt(i))
                        }
                        page.arr(key).objects().forEach { combined.put(it) }
                        merged.put(key, combined)
                    }
                    context = merged
                } else {
                    context = page
                }
                contextOffset += PROJECT_CONTEXT_PAGE_SIZE
                contextHasMore = contextHasNextPage(page)
            } catch (e: Exception) {
                error = e.message ?: "Could not load more context"
            } finally {
                loadingMoreContext = false
            }
        }
    }

    DisposableEffect(Unit) {
        onDispose {
            currentPendingExport.value?.delete()
            currentExportMarker.value?.let { repo.requestCancel(it) }
        }
    }

    val exportLauncher = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/zip")) { uri ->
        val file = pendingExport
        pendingExport = null
        if (uri == null || file == null) {
            file?.delete()
        } else {
            runner.run(
                { exporting = it },
                { exportError = it; saveProgress = null; file.delete() },
            ) {
                val bytes = repo.writeCacheFileToUri(file, uri) { p -> saveProgress = p }
                saveProgress = null
                exportSuccess = "Saved ${bytes} byte portable package."
            }
        }
    }

    SvScaffold(
        title = if (context == null) "Project" else privateTextOr(context!!.obj("project").str("name"), "Project"),
        subtitle = "Project context",
        onBack = onBack,
        actions = {
            SvGlassIconButton(icon = SvIcons.refresh, contentDescription = "Refresh", onClick = { load() })
        },
    ) { padding ->
        val ctx = context
        LazyColumn(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding)
                .padding(horizontal = 16.dp),
        ) {
            item {
                ErrorBanner(error ?: exportError) { error = null; exportError = null }
                val success = exportSuccess
                if (success != null) {
                    GlassCard(accent = Mint, padding = 12.dp) {
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            Text(success, modifier = Modifier.weight(1f), style = MaterialTheme.typography.bodySmall, color = Mint)
                            SmallActionLabel("Dismiss", color = VioletBright) { exportSuccess = null }
                        }
                    }
                    Spacer(Modifier.height(8.dp))
                }
            }
            if (ctx != null) {
                val p = ctx.optJSONObject("project") ?: JSONObject()
                val accent = parseHexColor(p.str("color", "#8B5CF6"))
                val decisions = ctx.arr("decisions").objects()
                val longTerm = ctx.arr("long_term").objects()
                val recent = ctx.arr("memories").objects()
                val tags = ctx.arr("tags").objects()
                val decisionsOpen = decisionsExpanded ?: decisions.isNotEmpty()
                val longTermOpen = longTermExpanded ?: false
                val recentOpen = recentExpanded ?: false

                item {
                    GlassCard(accent = accent, padding = 16.dp) {
                        Row(verticalAlignment = Alignment.Top, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                            IconTile(icon = SvIcons.folder_managed, tint = accent, size = 46.dp, iconSize = 23.dp, corner = 14.dp)
                            Column(Modifier.weight(1f)) {
                                Text(privateTextOr(p.str("name"), "Project"), style = MaterialTheme.typography.headlineSmall)
                                if (p.str("description").isNotBlank()) {
                                    Spacer(Modifier.height(3.dp))
                                    Text(
                                        privateText(p.str("description")),
                                        style = MaterialTheme.typography.bodyMedium,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    )
                                }
                                Spacer(Modifier.height(8.dp))
                                FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                                    Pill("${p.optInt("memory_count")} memories", accent)
                                    Pill("${p.optInt("decision_count")} decisions", Mint)
                                }
                            }
                        }
                    }
                    Spacer(Modifier.height(10.dp))
                    PrimaryButton("View graph", Modifier.fillMaxWidth(), onClick = { onOpenGraph(projectId) })
                    Spacer(Modifier.height(8.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                        SecondaryButton(if (exporting) "Exporting…" else "Export ZIP", Modifier.weight(1f), enabled = !exporting) {
                            exportSuccess = null
                            exportError = null
                            showExportWarning = true
                        }
                        SecondaryButton("Delete", Modifier.weight(1f), enabled = !busy && !exporting, onClick = { showDelete = true })
                    }
                    if (exporting || saveProgress != null) {
                        Spacer(Modifier.height(8.dp))
                        OperationProgressCard(
                            progress = saveProgress ?: exportProgress,
                            title = if (saveProgress != null) "Saving package" else "Exporting project package",
                            onCancel = if (saveProgress == null) {
                                {
                                    if (!exportCancelling) {
                                        exportCancelling = true
                                        repo.requestCancel(exportMarker)
                                        exportOpId?.let { id ->
                                            scope.launch { runCatching { repo.cancelOperation(id) } }
                                        }
                                    }
                                }
                            } else null,
                            cancelling = exportCancelling,
                        )
                        if (exportProgress == null && saveProgress == null && !exportCancelling) {
                            LoadingRow("Building and verifying package…")
                        }
                    }
                    Spacer(Modifier.height(10.dp))
                    CollapsibleCard(
                        title = "Assembled context",
                        subtitle = "Summary text handed to AI clients for this project",
                        icon = SvIcons.library,
                        iconTint = Violet,
                        accent = Violet,
                        initiallyExpanded = false,
                    ) {
                        Text(
                            if (privacyHidden()) "••••••••••••••••••••••••••••••••"
                            else ctx.str("context_text").ifBlank { "No context text yet." },
                            style = MaterialTheme.typography.bodyMedium,
                        )
                    }
                    Spacer(Modifier.height(8.dp))
                }

                item {
                    ContextSectionHeader(
                        title = "Decisions (${decisions.size})",
                        subtitle = if (decisions.isEmpty()) "No decisions extracted yet" else "Confirmed and extracted project decisions",
                        icon = SvIcons.verified,
                        iconTint = Mint,
                        accent = if (decisions.isEmpty()) null else Mint,
                        expanded = decisionsOpen,
                        onToggle = { decisionsExpanded = !decisionsOpen },
                    )
                    Spacer(Modifier.height(8.dp))
                }
                if (decisionsOpen) {
                    if (decisions.isEmpty()) {
                        item {
                            Text(
                                "No decisions extracted for this project yet.",
                                style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                modifier = Modifier.padding(bottom = 8.dp),
                            )
                        }
                    }
                    items(decisions, key = { "ctx-decision-${it.str("id")}" }) { m ->
                        MemoryCard(m) { onOpenMemory(m.str("id")) }
                        Spacer(Modifier.height(8.dp))
                    }
                }

                item {
                    ContextSectionHeader(
                        title = "Long-term knowledge (${longTerm.size})",
                        subtitle = if (longTerm.isEmpty()) "Nothing promoted yet" else "Durable project knowledge",
                        icon = SvIcons.lightbulb,
                        iconTint = Cyan,
                        accent = if (longTerm.isEmpty()) null else Cyan,
                        expanded = longTermOpen,
                        onToggle = { longTermExpanded = !longTermOpen },
                    )
                    Spacer(Modifier.height(8.dp))
                }
                if (longTermOpen) {
                    if (longTerm.isEmpty()) {
                        item {
                            Text(
                                "No long-term memories yet.",
                                style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                modifier = Modifier.padding(bottom = 8.dp),
                            )
                        }
                    }
                    items(longTerm, key = { "ctx-long-${it.str("id")}" }) { m ->
                        MemoryCard(m) { onOpenMemory(m.str("id")) }
                        Spacer(Modifier.height(8.dp))
                    }
                }

                item {
                    ContextSectionHeader(
                        title = "Recent material (${recent.size})",
                        subtitle = if (recent.isEmpty()) "No memories in this project" else "Latest captures and updates",
                        icon = SvIcons.history,
                        iconTint = Amber,
                        accent = if (recent.isEmpty()) null else Amber,
                        expanded = recentOpen,
                        onToggle = { recentExpanded = !recentOpen },
                    )
                    Spacer(Modifier.height(8.dp))
                }
                if (recentOpen) {
                    if (recent.isEmpty()) {
                        item {
                            Text(
                                "No memories in this project yet.",
                                style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                modifier = Modifier.padding(bottom = 8.dp),
                            )
                        }
                    }
                    items(recent, key = { "ctx-recent-${it.str("id")}" }) { m ->
                        MemoryCard(m) { onOpenMemory(m.str("id")) }
                        Spacer(Modifier.height(8.dp))
                    }
                }

                if (tags.isNotEmpty()) {
                    item {
                        GlassCard(padding = 12.dp) {
                            Text("Vault tags", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            Spacer(Modifier.height(6.dp))
                            FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                                tags.forEach { t -> Pill("${privateText(t.str("name"))} · ${t.optInt("count")}", Cyan) }
                            }
                        }
                    }
                }
                if (contextHasMore) {
                    item {
                        Spacer(Modifier.height(10.dp))
                        LoadMoreButton("Load more context", recent.size, loadingMoreContext) { loadMoreContext() }
                    }
                }
                item { Spacer(Modifier.height(24.dp)) }
            } else if (loading) {
                item {
                    SkeletonList(4)
                    LoadingRow("Assembling project context…")
                }
            }
        }
    }

    if (showExportWarning) {
        val rawProjectName = context?.obj("project")?.str("name").orEmpty().ifBlank { "project" }
        val exportBaseName = if (privacyHidden()) "secretvault-project"
        else rawProjectName.replace(Regex("[^A-Za-z0-9._-]"), "_").ifBlank { "project" }
        ConfirmDialog(
            title = "Export portable ZIP?",
            message = "This ZIP is not encrypted and is readable by anyone who has it. It includes this project's memories (including locked, sensitive and soft-deleted ones), attachments, folders, graph and view preferences. Tokens, keys and other projects are excluded.",
            confirmLabel = "Choose save location",
            onConfirm = {
                showExportWarning = false
                val safe = exportBaseName
                val marker = repo.newCancelMarker()
                val opId = repo.newOperationId("package_export")
                exportMarker = marker
                exportOpId = opId
                exportProgress = null
                saveProgress = null
                exportCancelling = false
                runner.run(
                    { exporting = it },
                    { err ->
                        exportError = err
                        exportCancelling = false
                        exportMarker = null
                        exportOpId = null
                        exportProgress = null
                        saveProgress = null
                    },
                ) {
                    val file = repo.exportProjectPackage(
                        projectId = projectId,
                        suggestedName = safe,
                        cancelMarker = marker,
                        operationId = opId,
                        onProgress = { p -> exportProgress = p },
                    )
                    exportMarker = null
                    exportOpId = null
                    exportProgress = null
                    exportCancelling = false
                    pendingExport = file
                    exportLauncher.launch("$safe.zip")
                }
            },
            onDismiss = { showExportWarning = false },
        )
    }

    if (showDelete) {
        val p = context?.obj("project")
        val name = p?.str("name").orEmpty().ifBlank { "This project" }
        val memories = p?.optInt("memory_count") ?: 0
        val decisions = p?.optInt("decision_count") ?: 0
        DestructiveConfirmDialog(
            title = "Delete “${privateText(name)}”?",
            message = "Permanently deletes the project, its isolated graph links and its saved graph view settings. " +
                "Its $memories memories and $decisions decisions (with any attachments) stay in your vault but become unassigned from this project. " +
                "Other projects are unchanged. This cannot be undone.",
            confirmLabel = if (busy) "Deleting…" else "Delete project",
            ackLabel = "I understand its graph will be deleted and its memories become unassigned.",
            busy = busy,
            progress = deleteProgress,
            onCancelProgress = {
                if (!deleteCancelling) {
                    deleteCancelling = true
                    deleteOpId?.let { id ->
                        scope.launch { runCatching { repo.cancelOperation(id) } }
                    }
                }
            },
            cancelling = deleteCancelling,
            onConfirm = {
                if (busy) return@DestructiveConfirmDialog
                val opId = repo.newOperationId("project_delete")
                deleteOpId = opId
                deleteProgress = null
                deleteCancelling = false
                runner.run(
                    { busy = it },
                    { err ->
                        error = err
                        deleteProgress = null
                        deleteOpId = null
                        deleteCancelling = false
                    },
                ) {
                    try {
                        repo.callTracked("projects.delete", JSONObject().put("id", projectId), opId) { p ->
                            deleteProgress = p
                        }
                        deleteProgress = null
                        showDelete = false
                        onBack()
                    } catch (e: ApiException) {
                        if (e.code == "cancelled") {
                            deleteProgress = null
                            showDelete = false
                            error = "Project deletion cancelled. Nothing was removed."
                        } else {
                            throw e
                        }
                    } finally {
                        deleteProgress = null
                        deleteOpId = null
                        deleteCancelling = false
                    }
                }
            },
            onDismiss = { if (!busy) showDelete = false },
        )
    }
}
