package com.secretvault.app.ui

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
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
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.secretvault.app.data.VaultRepository
import com.secretvault.app.data.objects
import com.secretvault.app.data.str
import org.json.JSONObject

private val DOC_KINDS = setOf("document", "pdf", "image", "screenshot", "audio", "voice", "url")

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun FilesScreen(repo: VaultRepository, onOpenMemory: (String) -> Unit) {
    val scope = rememberCoroutineScope()
    val runner = remember { ActionRunner(scope) }
    var loading by remember { mutableStateOf(true) }
    var error by remember { mutableStateOf<String?>(null) }
    var items by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    var importing by remember { mutableStateOf(false) }
    var filter by remember { mutableStateOf("all") }
    var info by remember { mutableStateOf<String?>(null) }

    fun load() {
        runner.run({ loading = it }, { error = it }) {
            val all = repo.callArray("memories.list", JSONObject().put("limit", 300)).objects()
            items = all.filter { it.optInt("attachment_count") > 0 || it.str("kind") in DOC_KINDS || it.str("source_type") == "import" }
        }
    }
    LaunchedEffect(Unit) { load() }

    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) {
            runner.run({ importing = it }, { error = it; info = null }) {
                val res = repo.importUri(uri)
                info = "Imported “${res.str("title")}”. Text was extracted for plain-text formats; binary files are encrypted and stored as attachments."
                load()
            }
        }
    }

    SvScaffold(title = "Files & documents", subtitle = "Encrypted attachments · 25 MB limit") { padding ->
        Column(modifier = Modifier.fillMaxSize().padding(padding).padding(horizontal = 16.dp)) {
            ErrorBanner(error) { error = null }
            if (info != null) {
                GlassCard(accent = Mint) {
                    Text(info!!, style = MaterialTheme.typography.bodyMedium)
                }
                Spacer(Modifier.height(8.dp))
            }
            PrimaryButton(
                text = if (importing) "Importing…" else "Import file (PDF, image, text, audio…)",
                loading = importing,
                onClick = { picker.launch(arrayOf("text/*", "application/pdf", "image/*", "audio/*", "application/json", "application/octet-stream")) },
            )
            Spacer(Modifier.height(8.dp))
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                listOf("all", "pdf", "image", "document", "audio").forEach { f ->
                    SvFilterChip(
                        text = f.replaceFirstChar { it.uppercase() },
                        selected = filter == f,
                        color = Cyan,
                        onClick = { filter = f },
                    )
                }
            }
            Spacer(Modifier.height(8.dp))
            Text(
                "Imported files are validated locally: unsafe filenames and MIME values are sanitized, size is capped at 25 MB, and attachment bytes are encrypted with XChaCha20-Poly1305 before storage. No OCR runs in this build; plain-text extraction is local and deterministic.",
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Spacer(Modifier.height(8.dp))
            val shown = items.filter { filter == "all" || it.str("kind") == filter || (filter == "document" && it.str("kind") in setOf("document", "url", "screenshot")) }
            if (loading && items.isEmpty()) {
                SkeletonList(3)
            } else if (shown.isEmpty()) {
                EmptyState("No files yet", "Import a PDF, image, text or audio file to capture it into your vault.")
            } else {
                LazyColumn(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    items(shown, key = { it.str("id") }) { m ->
                        MemoryCard(m) { onOpenMemory(m.str("id")) }
                    }
                    item { Spacer(Modifier.height(20.dp)) }
                }
            }
        }
    }
}
