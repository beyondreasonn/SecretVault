package com.secretvault.app.ui

import android.content.Context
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
import com.secretvault.app.data.objects
import com.secretvault.app.data.str
import kotlinx.coroutines.launch
import org.json.JSONObject

const val PREFS_SETTINGS = "secretvault_settings"

fun loadSettings(context: Context): AppSettings {
    val p = context.getSharedPreferences(PREFS_SETTINGS, Context.MODE_PRIVATE)
    val theme = when (p.getString("theme", "dark")) {
        "light" -> ThemeMode.LIGHT
        "system" -> ThemeMode.SYSTEM
        else -> ThemeMode.DARK
    }
    return AppSettings(
        themeMode = theme,
        soundsEnabled = p.getBoolean("sounds", true),
        hapticsEnabled = p.getBoolean("haptics", true),
        largeText = p.getBoolean("large_text", false),
    )
}

fun saveSettings(context: Context, settings: AppSettings) {
    context.getSharedPreferences(PREFS_SETTINGS, Context.MODE_PRIVATE).edit()
        .putString("theme", when (settings.themeMode) {
            ThemeMode.DARK -> "dark"
            ThemeMode.LIGHT -> "light"
            ThemeMode.SYSTEM -> "system"
        })
        .putBoolean("sounds", settings.soundsEnabled)
        .putBoolean("haptics", settings.hapticsEnabled)
        .putBoolean("large_text", settings.largeText)
        .apply()
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun SettingsScreen(
    repo: VaultRepository,
    settings: AppSettings,
    onSettingsChange: (AppSettings) -> Unit,
    onLock: () -> Unit,
    onOpenSecurity: () -> Unit,
    onOpenAbout: () -> Unit,
    onGoSync: () -> Unit,
    onGoBackup: () -> Unit,
    onGoMcp: () -> Unit,
    onGoFiles: () -> Unit,
) {
    val context = LocalContext.current
    val sound = LocalSound.current
    val scope = rememberCoroutineScope()
    fun update(next: AppSettings) {
        onSettingsChange(next)
        saveSettings(context, next)
    }

    SvScaffold(title = "Settings", subtitle = "Appearance, accessibility, privacy") { padding ->
        Column(
            modifier = Modifier.fillMaxSize().padding(padding).verticalScroll(rememberScrollState()).padding(horizontal = 16.dp),
        ) {
            SectionTitle("Appearance")
            GlassCard {
                Text("Theme", style = MaterialTheme.typography.titleMedium)
                Spacer(Modifier.height(8.dp))
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    listOf(
                        ThemeMode.DARK to "Dark",
                        ThemeMode.LIGHT to "Light",
                        ThemeMode.SYSTEM to "System",
                    ).forEach { (mode, label) ->
                        SvFilterChip(
                            text = label,
                            selected = settings.themeMode == mode,
                            color = Violet,
                            onClick = { update(settings.copy(themeMode = mode)) },
                        )
                    }
                }
            }
            Spacer(Modifier.height(8.dp))
            SectionTitle("Feedback & accessibility")
            GlassCard {
                ToggleRow("Sound cues", "Generated local tones for tap, save, unlock and error events", settings.soundsEnabled) {
                    update(settings.copy(soundsEnabled = it))
                    if (it) sound?.play("tap")
                }
                ToggleRow("Haptic feedback", "Short vibration on capture, unlock and save", settings.hapticsEnabled) {
                    update(settings.copy(hapticsEnabled = it))
                }
                ToggleRow("Large text", "Scales all interface text for readability", settings.largeText) {
                    update(settings.copy(largeText = it))
                }
                if (settings.hapticsEnabled) {
                    Spacer(Modifier.height(4.dp))
                    SecondaryButton("Test haptic", modifier = Modifier.fillMaxWidth()) {
                        haptic(context, 2)
                    }
                }
            }
            Spacer(Modifier.height(8.dp))
            SectionTitle("Security & data")
            GlassCard {
                Text("Vault", style = MaterialTheme.typography.titleMedium)
                Spacer(Modifier.height(4.dp))
                Text(
                    "The master key is wrapped by an Android Keystore AES-GCM key. Locking unloads the Rust core and clears in-memory key material; the next unlock re-wraps from Keystore.",
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Spacer(Modifier.height(8.dp))
                SecondaryButton("Lock vault now", modifier = Modifier.fillMaxWidth()) {
                    repo.lock()
                    onLock()
                }
            }
            Spacer(Modifier.height(8.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                SecondaryButton("Security & audit", Modifier.weight(1f)) { onOpenSecurity() }
                SecondaryButton("About", Modifier.weight(1f)) { onOpenAbout() }
            }
            Spacer(Modifier.height(8.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                SecondaryButton("Cloud sync", Modifier.weight(1f)) { onGoSync() }
                SecondaryButton("Backup", Modifier.weight(1f)) { onGoBackup() }
            }
            Spacer(Modifier.height(8.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                SecondaryButton("MCP & tokens", Modifier.weight(1f)) { onGoMcp() }
                SecondaryButton("Files", Modifier.weight(1f)) { onGoFiles() }
            }
            Spacer(Modifier.height(24.dp))
        }
    }
}

@Composable
fun SecurityScreen(repo: VaultRepository, onBack: () -> Unit, onWiped: () -> Unit) {
    val scope = rememberCoroutineScope()
    val runner = remember { ActionRunner(scope) }
    var loading by remember { mutableStateOf(true) }
    var error by remember { mutableStateOf<String?>(null) }
    var audit by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    var stats by remember { mutableStateOf<JSONObject?>(null) }
    var showWipe by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }

    fun load() {
        runner.run({ loading = it }, { error = it }) {
            audit = repo.callArray("audit.list", JSONObject().put("limit", 200)).objects()
            stats = repo.call("storage.stats")
        }
    }
    androidx.compose.runtime.LaunchedEffect(Unit) { load() }

    SvScaffold(title = "Security & audit", subtitle = "Local-only telemetry · no memory contents", onBack = onBack) { padding ->
        Column(
            modifier = Modifier.fillMaxSize().padding(padding).verticalScroll(rememberScrollState()).padding(horizontal = 16.dp),
        ) {
            ErrorBanner(error) { error = null }
            GlassCard(accent = Violet) {
                Text("Security model", style = MaterialTheme.typography.titleMedium)
                Spacer(Modifier.height(4.dp))
                Text(
                    "All memory fields are encrypted at rest with XChaCha20-Poly1305 using per-vault keys derived via HKDF-SHA256. Search uses keyed HMAC blind tokens and local hashed n-gram vectors; SQLite never sees plaintext memory content. Audit details are encrypted, and audit entries record actions and resource ids without query text or memory contents.",
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            Spacer(Modifier.height(8.dp))
            val s = stats
            if (s != null) {
                SectionTitle("Storage")
                GlassCard {
                    MetaRow("Database", formatBytes(s.optLong("db_bytes")))
                    MetaRow("Attachments", formatBytes(s.optLong("attachments_bytes")))
                    MetaRow("Total", formatBytes(s.optLong("total_bytes")))
                    MetaRow("Memories", s.optInt("memory_count").toString())
                    MetaRow("Attachments", s.optInt("attachment_count").toString())
                    MetaRow("Projects", s.optInt("project_count").toString())
                }
            }
            SectionTitle("Audit log (${audit.size})")
            if (loading && audit.isEmpty()) LoadingRow("Loading audit log…")
            if (!loading && audit.isEmpty()) EmptyState("No audit entries", "Actions appear here as you use the vault and AI clients.")
            audit.take(60).forEach { entry ->
                GlassCard(accent = if (entry.str("actor").startsWith("mcp:")) Amber else Violet) {
                    Row(verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
                        Column(Modifier.weight(1f)) {
                            Text(entry.str("action"), style = MaterialTheme.typography.titleMedium)
                            Text(
                                "${entry.str("actor")} · ${entry.str("resource_type")} ${entry.str("resource_id")}",
                                style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                            if (entry.str("detail").isNotBlank()) {
                                Text(entry.str("detail"), style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            }
                        }
                        Text(relativeTime(entry.optLong("created_at")), style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
                Spacer(Modifier.height(8.dp))
            }
            SectionTitle("Danger zone")
            GlassCard(accent = Rose) {
                Text("Delete account & wipe vault", style = MaterialTheme.typography.titleMedium, color = Rose)
                Spacer(Modifier.height(4.dp))
                Text(
                    "Deletes all local memories, projects, relationships, attachments, MCP tokens, audit logs and the Keystore-wrapped master key. Existing backups are not affected. This action cannot be undone.",
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Spacer(Modifier.height(8.dp))
                SecondaryButton("Wipe local vault", modifier = Modifier.fillMaxWidth()) { showWipe = true }
            }
            Spacer(Modifier.height(24.dp))
        }
    }

    if (showWipe) {
        ConfirmDialog(
            title = "Wipe this vault permanently?",
            message = "All encrypted records, attachments, tokens and keys on this device will be destroyed. Cloud copies (if any) must be deleted separately at the gateway.",
            confirmLabel = if (busy) "Wiping…" else "Delete everything",
            destructive = true,
            onConfirm = {
                showWipe = false
                scope.launch {
                    busy = true
                    try {
                        repo.destroyVault()
                        onWiped()
                    } catch (e: Exception) {
                        error = e.message ?: "Wipe failed"
                    } finally {
                        busy = false
                    }
                }
            },
            onDismiss = { showWipe = false },
        )
    }
}

@Composable
fun AboutScreen(repo: VaultRepository, onBack: () -> Unit) {
    val context = LocalContext.current
    var info by remember { mutableStateOf<JSONObject?>(null) }
    androidx.compose.runtime.LaunchedEffect(Unit) {
        try {
            info = repo.call("vault.info")
        } catch (_: Exception) {
        }
    }
    SvScaffold(title = "About SecretVault", subtitle = "Rust-first local AI memory", onBack = onBack) { padding ->
        Column(
            modifier = Modifier.fillMaxSize().padding(padding).verticalScroll(rememberScrollState()).padding(horizontal = 16.dp),
        ) {
            GlassCard(accent = Violet) {
                Text("SecretVault 0.1.0", style = MaterialTheme.typography.headlineSmall)
                Spacer(Modifier.height(4.dp))
                Text(
                    "A local-first second brain where you own the vault and external AI reaches it only through scoped MCP tools. Every AI access is authenticated, authorized and audit-logged; locked memories are invisible to AI and excluded from cloud sync.",
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            Spacer(Modifier.height(8.dp))
            SectionTitle("Architecture")
            GlassCard {
                MetaRow("Core", "Rust (secretvault-core)")
                MetaRow("Interface", "Kotlin + Jetpack Compose")
                MetaRow("Bridge", "JNI JSON dispatcher")
                MetaRow("Storage", "Encrypted SQLite + encrypted attachments")
                MetaRow("Crypto", "XChaCha20-Poly1305 · HKDF-SHA256 · HMAC blind index")
                MetaRow("Backups", "Argon2id + XChaCha20-Poly1305")
                MetaRow("MCP", "Streamable HTTP (loopback) + remote gateway (OAuth 2.1)")
                MetaRow("Core version", repo.version.value)
                val i = info
                if (i != null) {
                    MetaRow("Schema", i.optInt("schema_version").toString())
                }
            }
            Spacer(Modifier.height(8.dp))
            SectionTitle("What this build does not claim")
            GlassCard(accent = Amber) {
                Text(
                    "• Cloud sync is not end-to-end encrypted when using the hosted gateway: the gateway holds an application encryption key so it can index and serve MCP. Self-host it or keep sync off for full local control.\n" +
                        "• Semantic search is deterministic hashed character/word n-gram vector similarity, not a neural embedding model.\n" +
                        "• Local processing is heuristic (summaries, tags, entities, decision extraction, duplicate hashing). It does not call a cloud LLM by itself; richer synthesis is delegated to MCP clients.\n" +
                        "• No telemetry, analytics or crash reporting libraries are bundled.",
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            Spacer(Modifier.height(8.dp))
            GlassCard {
                MetaRow("Package", "com.secretvault.app")
                MetaRow("License", "Apache-2.0")
                MetaRow("Repository", "github.com/beyondreasonn/SecretVault")
            }
            Spacer(Modifier.height(24.dp))
        }
    }
}
