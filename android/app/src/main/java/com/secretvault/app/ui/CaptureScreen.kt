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
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import com.secretvault.app.data.VaultRepository
import com.secretvault.app.data.arr
import com.secretvault.app.data.str
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject

private val KINDS = listOf("note", "text", "url", "document", "conversation", "decision", "concept", "person", "topic", "other")
private val LAYERS = listOf("raw", "processed", "long_term", "project_context", "decision")

@Composable
fun CaptureScreen(repo: VaultRepository, initialContent: String = "", onSaved: (String) -> Unit, onBack: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val runner = remember { ActionRunner(scope) }
    val settings = LocalAppSettings.current
    val sound = LocalSound.current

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

    SvScaffold(title = "Quick capture", subtitle = "Encrypted before it touches disk", onBack = onBack) { padding ->
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding)
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 16.dp),
        ) {
            ErrorBanner(error) { error = null }
            if (savedId != null) {
                GlassCard(accent = Mint) {
                    Text("Saved", style = MaterialTheme.typography.titleMedium, color = Mint)
                    Text("Memory ${savedId!!.take(8)}… stored locally and queued for processing.", style = MaterialTheme.typography.bodyMedium)
                }
                Spacer(Modifier.height(8.dp))
            }
            SvTextField(title, { title = it }, "Title (optional)")
            Spacer(Modifier.height(10.dp))
            SvTextField(
                content, { content = it }, "What do you want to remember?",
                singleLine = false, minLines = 6, maxLines = 14,
            )
            Spacer(Modifier.height(12.dp))
            SectionTitle("Type")
            ChoiceRow(options = KINDS, selected = kind, onSelect = { kind = it }, color = Violet)
            SectionTitle("Layer")
            ChoiceRow(options = LAYERS, selected = layer, onSelect = { layer = it }, color = Cyan)
            Spacer(Modifier.height(10.dp))
            SvTextField(project, { project = it }, "Project (optional, created if new)")
            Spacer(Modifier.height(10.dp))
            SvTextField(tags, { tags = it }, "Tags, comma separated")
            Spacer(Modifier.height(12.dp))
            SectionTitle("Sensitivity")
            ChoiceRow(options = listOf("normal", "sensitive", "restricted"), selected = sensitivity, onSelect = { sensitivity = it }, color = Rose)
            Spacer(Modifier.height(6.dp))
            ToggleRow("Lock from AI", "Locked memories never appear in MCP responses or cloud sync", locked) { locked = it }
            ToggleRow("Pin", "Pinned memories rank higher on the dashboard", pinned) { pinned = it }
            Spacer(Modifier.height(10.dp))
            PrimaryButton("Capture memory", loading = loading, onClick = {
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
                    if (settings.soundsEnabled) sound?.play("save")
                    title = ""; content = ""; tags = ""; locked = false; pinned = false
                }
            })
            Spacer(Modifier.height(8.dp))
            if (savedId != null) {
                SecondaryButton("Open saved memory", modifier = Modifier.fillMaxWidth(), onClick = { onSaved(savedId!!) })
                Spacer(Modifier.height(8.dp))
            }
            Text(
                "Decision lines like “Decision: …” are extracted into reviewable decision memories. Duplicate content is detected locally via a keyed hash.",
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Spacer(Modifier.height(24.dp))
        }
    }
}

@Composable
fun ChoiceRow(options: List<String>, selected: String, onSelect: (String) -> Unit, color: androidx.compose.ui.graphics.Color = Violet) {
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        options.chunked(3).forEach { row ->
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                row.forEach { option ->
                    val isSelected = option == selected
                    Pill(
                        text = option.replace('_', ' '),
                        color = if (isSelected) color else MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.clickable { onSelect(option) }
                    )
                }
            }
        }
    }
}

