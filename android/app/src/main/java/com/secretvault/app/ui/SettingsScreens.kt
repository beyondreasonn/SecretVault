package com.secretvault.app.ui

import android.content.Context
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
        reduceMotion = p.getBoolean("reduce_motion", false),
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
        .putBoolean("reduce_motion", settings.reduceMotion)
        .apply()
}

/**
 * Screen 17 of 17: Account settings. SecretVault has no online account; this
 * screen holds device-local appearance, accessibility, lock and info links.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun AccountSettingsScreen(
    repo: VaultRepository,
    settings: AppSettings,
    onSettingsChange: (AppSettings) -> Unit,
    onLock: () -> Unit,
    onOpenSecurity: () -> Unit,
    onOpenStorage: () -> Unit,
    onOpenSync: () -> Unit,
    onOpenAbout: () -> Unit,
) {
    val context = LocalContext.current
    val sound = LocalSound.current
    fun update(next: AppSettings) {
        onSettingsChange(next)
        saveSettings(context, next)
    }

    SvScaffold(title = "Account settings", subtitle = "Device-local · no online account") { padding ->
        Column(
            modifier = Modifier.fillMaxSize().padding(padding).verticalScroll(rememberScrollState()).padding(horizontal = 16.dp),
        ) {
            GlassCard(accent = Violet) {
                Text("Local profile", style = MaterialTheme.typography.titleMedium)
                Spacer(Modifier.height(4.dp))
                Text(
                    "There is no sign-up, email, subscription or SecretVault server account. This vault is bound to this phone through an Android Keystore-wrapped master key. Export an encrypted backup if you want portability or recovery.",
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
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
                ToggleRow("Reduce motion", "Disables spring press feedback and respects Android animator scale", settings.reduceMotion) {
                    update(settings.copy(reduceMotion = it))
                }
                if (settings.hapticsEnabled) {
                    Spacer(Modifier.height(4.dp))
                    SecondaryButton("Test haptic", modifier = Modifier.fillMaxWidth()) {
                        haptic(context, 2)
                    }
                }
            }
            Spacer(Modifier.height(8.dp))
            SectionTitle("Vault & device")
            GlassCard {
                Text("Lock vault", style = MaterialTheme.typography.titleMedium)
                Spacer(Modifier.height(4.dp))
                Text(
                    "Locking clears the Rust UI handle and in-memory key material. A running background MCP service keeps its own separate handle until you stop it on the AI connections screen.",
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
                SecondaryButton("Security settings", Modifier.weight(1f)) { onOpenSecurity() }
                SecondaryButton("Storage", Modifier.weight(1f)) { onOpenStorage() }
            }
            Spacer(Modifier.height(8.dp))
            SecondaryButton("Synchronization & transfer", modifier = Modifier.fillMaxWidth()) { onOpenSync() }
            Spacer(Modifier.height(8.dp))
            SecondaryButton("About SecretVault", modifier = Modifier.fillMaxWidth()) { onOpenAbout() }
            Spacer(Modifier.height(24.dp))
        }
    }
}

/** Screen 15 of 17: Security settings. Encryption model, audit log and wipe. */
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
    LaunchedEffect(Unit) { load() }

    SvScaffold(title = "Security settings", subtitle = "Local-only audit · no memory contents", onBack = onBack) { padding ->
        Column(
            modifier = Modifier.fillMaxSize().padding(padding).verticalScroll(rememberScrollState()).padding(horizontal = 16.dp),
        ) {
            ErrorBanner(error) { error = null }
            GlassCard(accent = Violet) {
                Text("Security model", style = MaterialTheme.typography.titleMedium)
                Spacer(Modifier.height(4.dp))
                Text(
                    "Memory fields are encrypted at rest with XChaCha20-Poly1305 using per-vault keys derived via HKDF-SHA256. Search uses keyed HMAC blind tokens and local hashed n-gram vectors; SQLite never sees plaintext memory content. The vault key is wrapped by an Android Keystore AES-GCM key. Audit entries record actions and resource ids without query text or memory contents.",
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            Spacer(Modifier.height(8.dp))
            val s = stats
            if (s != null) {
                SectionTitle("At a glance")
                GlassCard {
                    MetaRow("Database", formatBytes(s.optLong("db_bytes")))
                    MetaRow("Attachments", formatBytes(s.optLong("attachments_bytes")))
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
                Text("Delete local vault & key", style = MaterialTheme.typography.titleMedium, color = Rose)
                Spacer(Modifier.height(4.dp))
                Text(
                    "Deletes all local memories, projects, relationships, attachments, MCP tokens, audit logs and the Keystore-wrapped master key, and stops the background MCP service. Exported backups already saved elsewhere are not affected. This action cannot be undone.",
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
            message = "All encrypted records, attachments, tokens and keys on this device will be destroyed, and the background MCP service will stop. Exported backups are unaffected.",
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

/** Screen 16 of 17: Storage management. Local storage stats and cache cleanup. */
@Composable
fun StorageScreen(repo: VaultRepository, onBack: () -> Unit, onOpenBackup: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val runner = remember { ActionRunner(scope) }
    var loading by remember { mutableStateOf(true) }
    var error by remember { mutableStateOf<String?>(null) }
    var stats by remember { mutableStateOf<JSONObject?>(null) }
    var info by remember { mutableStateOf<String?>(null) }

    fun load() {
        runner.run({ loading = it }, { error = it }) {
            stats = repo.call("storage.stats")
        }
    }
    LaunchedEffect(Unit) { load() }

    fun cacheBytes(): Long = context.cacheDir.walkTopDown().filter { it.isFile }.sumOf { it.length() }

    SvScaffold(title = "Storage management", subtitle = "Encrypted SQLite + attachments on this phone", onBack = onBack) { padding ->
        Column(
            modifier = Modifier.fillMaxSize().padding(padding).verticalScroll(rememberScrollState()).padding(horizontal = 16.dp),
        ) {
            ErrorBanner(error) { error = null }
            if (info != null) {
                GlassCard(accent = Mint) { Text(info!!, style = MaterialTheme.typography.bodyMedium) }
                Spacer(Modifier.height(8.dp))
            }
            val s = stats
            if (s != null) {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                    StatTile("Total", formatBytes(s.optLong("total_bytes")), Violet, Modifier.weight(1f))
                    StatTile("Memories", s.optInt("memory_count").toString(), Cyan, Modifier.weight(1f))
                    StatTile("Files", s.optInt("attachment_count").toString(), Mint, Modifier.weight(1f))
                }
                Spacer(Modifier.height(8.dp))
                GlassCard(accent = Violet) {
                    Text("Vault storage", style = MaterialTheme.typography.titleMedium)
                    Spacer(Modifier.height(4.dp))
                    MetaRow("Database", formatBytes(s.optLong("db_bytes")))
                    MetaRow("Attachments", formatBytes(s.optLong("attachments_bytes")))
                    MetaRow("Cached exports", formatBytes(cacheBytes()))
                }
                Spacer(Modifier.height(8.dp))
                GlassCard {
                    Text("By kind", style = MaterialTheme.typography.titleMedium)
                    Spacer(Modifier.height(4.dp))
                    s.optJSONArray("by_kind")?.let { arr ->
                        for (i in 0 until arr.length()) {
                            val c = arr.optJSONObject(i) ?: continue
                            MetaRow(c.str("name", "note"), c.optInt("count").toString())
                        }
                    }
                }
                Spacer(Modifier.height(8.dp))
                GlassCard {
                    Text("By layer", style = MaterialTheme.typography.titleMedium)
                    Spacer(Modifier.height(4.dp))
                    s.optJSONArray("by_layer")?.let { arr ->
                        for (i in 0 until arr.length()) {
                            val c = arr.optJSONObject(i) ?: continue
                            MetaRow(c.str("name", "raw").replace('_', ' '), c.optInt("count").toString())
                        }
                    }
                }
            } else if (loading) {
                SkeletonList(3); LoadingRow("Measuring encrypted storage…")
            }
            Spacer(Modifier.height(10.dp))
            GlassCard(accent = Amber) {
                Text("No hidden cloud storage", style = MaterialTheme.typography.titleMedium, color = Amber)
                Spacer(Modifier.height(4.dp))
                Text(
                    "Everything counted here is stored in SecretVault's app-private directory on this phone. Clearing cache removes temporary export/starter files only; your encrypted vault, notes and attachments are kept until you wipe the vault in Security settings.",
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Spacer(Modifier.height(8.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                    SecondaryButton("Clear temp cache", Modifier.weight(1f)) {
                        val freed = cacheBytes()
                        context.cacheDir.listFiles()?.forEach { it.deleteRecursively() }
                        info = "Cleared ${formatBytes(freed)} of temporary files."
                        load()
                    }
                    PrimaryButton("Backup & restore", Modifier.weight(1f), onClick = onOpenBackup)
                }
            }
            Spacer(Modifier.height(24.dp))
        }
    }
}

@Composable
fun AboutScreen(repo: VaultRepository, onBack: () -> Unit) {
    var info by remember { mutableStateOf<JSONObject?>(null) }
    LaunchedEffect(Unit) {
        try { info = repo.call("vault.info") } catch (_: Exception) {}
    }
    SvScaffold(title = "About SecretVault", subtitle = "Rust-first local AI memory", onBack = onBack) { padding ->
        Column(
            modifier = Modifier.fillMaxSize().padding(padding).verticalScroll(rememberScrollState()).padding(horizontal = 16.dp),
        ) {
            GlassCard(accent = Violet) {
                Text("SecretVault 0.1.0", style = MaterialTheme.typography.headlineSmall)
                Spacer(Modifier.height(4.dp))
                Text(
                    "A free, local-first second brain where you own the vault and external AI reaches it only through scoped MCP tools running on your phone. Every AI access is authenticated, authorized and audit-logged; locked memories are invisible to AI. No cloud gateway, no account, no subscription.",
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            Spacer(Modifier.height(8.dp))
            SectionTitle("Architecture")
            GlassCard {
                MetaRow("Core", "Rust (secretvault-core)")
                MetaRow("Interface", "Kotlin + Jetpack Compose")
                MetaRow("Bridge", "JNI JSON dispatcher + service handle")
                MetaRow("Storage", "Encrypted SQLite + encrypted attachments")
                MetaRow("Crypto", "XChaCha20-Poly1305 · HKDF-SHA256 · HMAC blind index")
                MetaRow("Backups", "Argon2id + XChaCha20-Poly1305")
                MetaRow("MCP", "Phone-hosted Streamable HTTP · loopback or gated private LAN")
                MetaRow("Core version", repo.version.value)
                info?.let { MetaRow("Schema", it.optInt("schema_version").toString()) }
            }
            Spacer(Modifier.height(8.dp))
            SectionTitle("What this build does not claim")
            GlassCard(accent = Amber) {
                Text(
                    "• There is no automatic cloud sync and no remote MCP gateway. Transfers are manual and encrypted.\n" +
                        "• Semantic search is deterministic hashed character/word n-gram vector similarity, not a neural embedding model.\n" +
                        "• Local processing is heuristic (summaries, tags, entities, decision extraction, duplicate hashing). Richer synthesis is delegated to your local MCP client.\n" +
                        "• The foreground service cannot guarantee 24/7 uptime against Android/OEM battery management.\n" +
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
                MetaRow("Community", "discord.gg/csnXKkxdt")
            }
            Spacer(Modifier.height(24.dp))
        }
    }
}
