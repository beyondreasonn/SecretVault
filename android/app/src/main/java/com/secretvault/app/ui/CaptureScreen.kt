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
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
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
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import com.secretvault.app.data.VaultRepository
import com.secretvault.app.data.str
import org.json.JSONArray
import org.json.JSONObject

private val KINDS = listOf("note", "text", "url", "document", "conversation", "decision", "concept", "person", "topic", "other")
private val LAYERS = listOf("raw", "processed", "long_term", "project_context", "decision")

/**
 * Quick capture composer. Content is handed to the Rust core, which encrypts
 * and indexes it before any bytes reach SQLite.
 */
@Composable
fun CaptureScreen(repo: VaultRepository, initialContent: String = "", onSaved: (String) -> Unit, onBack: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val runner = remember { ActionRunner(scope) }
    val settings = LocalAppSettings.current

    var title by remember { mutableStateOf("") }
    var content by remember { mutableStateOf(initialContent) }
    var kind by remember { mutableStateOf("note") }
    var layer by remember { mutableStateOf("raw") }
    var project by remember { mutableStateOf("") }
    var tags by remember { mutableStateOf("") }
    var sensitivity by remember { mutableStateOf("normal") }
    var locked by remember { mutableStateOf(false) }
    var pinned by remember { mutableStateOf(false) }
    var loading by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var savedId by remember { mutableStateOf<String?>(null) }

    SvScaffold(
        title = "Quick capture",
        subtitle = "Encrypted before it touches disk",
        onBack = onBack,
        actions = { Pill("LOCAL", Mint) },
    ) { padding ->
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding)
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 16.dp),
        ) {
            ErrorBanner(error) { error = null }
            if (savedId != null) {
                GlassCard(accent = Mint, padding = 14.dp) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        IconTile(icon = SvIcons.check_circle, tint = Mint, size = 40.dp, iconSize = 20.dp, corner = 13.dp)
                        Column(Modifier.weight(1f)) {
                            Text("Saved to your vault", style = MaterialTheme.typography.titleMedium, color = Mint)
                            Text(
                                "Memory ${savedId!!.take(8)}… is stored locally and queued for processing.",
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                }
                Spacer(Modifier.height(8.dp))
            }

            GlassCard(accent = Violet, padding = 16.dp) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    IconTile(icon = SvIcons.note_add, tint = TilePurple, size = 44.dp, iconSize = 22.dp, corner = 14.dp)
                    Column(Modifier.weight(1f)) {
                        Text("What do you want to keep?", style = MaterialTheme.typography.titleLarge)
                        Text(
                            "Notes, snippets, links and decisions — all sealed on this phone.",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
                Spacer(Modifier.height(12.dp))
                val mask = if (privacyHidden()) PasswordVisualTransformation() else VisualTransformation.None
                SvTextField(title, { title = it }, "Title (optional)", visualTransformation = mask)
                Spacer(Modifier.height(8.dp))
                SvTextField(
                    content, { content = it }, "Write a note, paste a link, record a thought…",
                    singleLine = false, minLines = 6, maxLines = 16,
                    visualTransformation = mask,
                )
            }

            SectionTitle("Type")
            ChoiceRow(options = KINDS, selected = kind, onSelect = { kind = it }, color = Violet)
            SectionTitle("Layer")
            ChoiceRow(options = LAYERS, selected = layer, onSelect = { layer = it }, color = Cyan)

            Spacer(Modifier.height(14.dp))
            CollapsibleCard(
                title = "Organize & privacy",
                subtitle = "Project, tags, sensitivity and AI lock",
                icon = SvIcons.tune,
                iconTint = Amber,
                accent = Amber,
                initiallyExpanded = project.isNotBlank() || tags.isNotBlank() || locked || pinned || sensitivity != "normal",
            ) {
                val mask = if (privacyHidden()) PasswordVisualTransformation() else VisualTransformation.None
                SvTextField(project, { project = it }, "Project (optional, created if new)", leadingIcon = SvIcons.folder_managed, visualTransformation = mask)
                Spacer(Modifier.height(8.dp))
                SvTextField(tags, { tags = it }, "Tags, comma separated", leadingIcon = SvIcons.tag, visualTransformation = mask)
                Spacer(Modifier.height(10.dp))
                Text("Sensitivity", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
                Spacer(Modifier.height(6.dp))
                ChoiceRow(
                    options = listOf("normal", "sensitive", "restricted"),
                    selected = sensitivity,
                    onSelect = { sensitivity = it },
                    color = Rose,
                )
                Spacer(Modifier.height(4.dp))
                ToggleRow("Lock from AI", "Hidden from MCP clients and graphs.", locked) { locked = it }
                ToggleRow("Pin", "Pinned memories rank higher on the dashboard", pinned) { pinned = it }
            }

            Spacer(Modifier.height(14.dp))
            PrimaryButton("Capture memory", modifier = Modifier.fillMaxWidth(), loading = loading, onClick = {
                if (content.isBlank()) {
                    error = "Write something to remember first."
                    return@PrimaryButton
                }
                runner.run({ loading = it }, { error = it }) {
                    val args = JSONObject()
                        .put("title", title)
                        .put("content", content)
                        .put("kind", kind)
                        .put("layer", layer)
                        .put("locked", locked)
                        .put("pinned", pinned)
                        .put("sensitivity", sensitivity)
                        .put("tags", JSONArray(tags.split(',').map { it.trim() }.filter { it.isNotEmpty() }))
                    if (project.isNotBlank()) args.put("project", project.trim())
                    val result = repo.call("memories.capture", args)
                    savedId = result.str("id")
                    if (settings.hapticsEnabled) haptic(context, 2)
                    title = ""; content = ""; tags = ""; locked = false; pinned = false
                }
            })
            if (savedId != null) {
                Spacer(Modifier.height(8.dp))
                SecondaryButton("Open saved memory", modifier = Modifier.fillMaxWidth(), onClick = { onSaved(savedId!!) })
            }
            Spacer(Modifier.height(10.dp))
            Row(verticalAlignment = Alignment.Top, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                SvIcon(SvIcons.lightbulb, null, Modifier.size(15.dp), tint = Amber)
                Text(
                    "Start a line with “Decision:” to extract a decision.",
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            Spacer(Modifier.height(24.dp))
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun ChoiceRow(options: List<String>, selected: String, onSelect: (String) -> Unit, color: androidx.compose.ui.graphics.Color = Violet) {
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        options.forEach { option ->
            SvFilterChip(
                text = option.replace('_', ' ').replaceFirstChar { it.uppercase() },
                selected = option == selected,
                color = color,
                onClick = { onSelect(option) },
            )
        }
    }
}
