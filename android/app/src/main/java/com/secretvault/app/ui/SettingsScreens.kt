package com.secretvault.app.ui

import android.content.Context
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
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
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.secretvault.app.data.VaultRepository
import com.secretvault.app.data.objects
import com.secretvault.app.data.str
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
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
    val uriHandler = LocalUriHandler.current
    fun update(next: AppSettings) {
        onSettingsChange(next)
        saveSettings(context, next)
    }

    SvScaffold(title = "Account settings", subtitle = "Device-local · no online account") { padding ->
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding)
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 16.dp),
        ) {
            GlassCard(accent = Violet, padding = 18.dp) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                    Box(
                        modifier = Modifier
                            .size(66.dp)
                            .clip(CircleShape)
                            .background(Brush.radialGradient(listOf(Color(0xFF6D3DF5), Color(0xFF1D1438))))
                            .border(1.dp, VioletBright.copy(alpha = 0.45f), CircleShape),
                        contentAlignment = Alignment.Center,
                    ) {
                        GemLogo(modifier = Modifier.size(46.dp))
                    }
                    Column(Modifier.weight(1f)) {
                        Text("Local vault", style = MaterialTheme.typography.titleLarge)
                        Text(
                            "Bound to this phone by an Android Keystore-wrapped key.",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        Spacer(Modifier.height(7.dp))
                        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            Pill("No account", Mint)
                            Pill("No sign-up", Cyan)
                        }
                    }
                }
            }

            SectionTitle("Appearance")
            GlassCard(padding = 14.dp) {
                SegmentedToggle(
                    options = listOf("Dark", "Light", "System"),
                    selected = when (settings.themeMode) {
                        ThemeMode.DARK -> "Dark"
                        ThemeMode.LIGHT -> "Light"
                        ThemeMode.SYSTEM -> "System"
                    },
                    onSelect = { label ->
                        val mode = when (label) {
                            "Light" -> ThemeMode.LIGHT
                            "System" -> ThemeMode.SYSTEM
                            else -> ThemeMode.DARK
                        }
                        update(settings.copy(themeMode = mode))
                    },
                    modifier = Modifier.fillMaxWidth(),
                )
                Spacer(Modifier.height(8.dp))
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    SvIcon(SvIcons.palette, null, Modifier.size(15.dp), tint = VioletBright)
                    Text(
                        "Dark cosmic theme by default · Outfit typography",
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }

            SectionTitle("Feedback & accessibility")
            GlassCard(padding = 14.dp) {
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
                    Spacer(Modifier.height(8.dp))
                    SecondaryButton("Test haptic", modifier = Modifier.fillMaxWidth()) {
                        haptic(context, 2)
                    }
                }
            }

            SectionTitle("Vault & device")
            GlassCard(padding = 10.dp) {
                SettingsRow(
                    icon = SvIcons.shield,
                    iconTint = TilePurple,
                    title = "Security settings",
                    subtitle = "Encryption model, audit log and vault wipe",
                    onClick = onOpenSecurity,
                )
                SettingsRow(
                    icon = SvIcons.storage,
                    iconTint = TileCyan,
                    title = "Storage management",
                    subtitle = "Real local size, cache cleanup and backup",
                    onClick = onOpenStorage,
                )
                SettingsRow(
                    icon = SvIcons.transfer,
                    iconTint = TileMint,
                    title = "Synchronization & transfer",
                    subtitle = "Manual encrypted backup and restore",
                    onClick = onOpenSync,
                )
                SettingsRow(
                    icon = SvIcons.info,
                    iconTint = TileBlue,
                    title = "About SecretVault",
                    subtitle = "Version, architecture and local-only limits",
                    onClick = onOpenAbout,
                )
            }

            Spacer(Modifier.height(14.dp))
            GlassCard(accent = Amber, padding = 14.dp) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    IconTile(icon = SvIcons.lock, tint = TileYellow, size = 42.dp, iconSize = 21.dp, corner = 13.dp)
                    Column(Modifier.weight(1f)) {
                        Text("Lock vault now", style = MaterialTheme.typography.titleMedium)
                        Text(
                            "Clears the Rust UI handle and in-memory key material. A running background MCP service keeps its own separate handle until stopped.",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
                Spacer(Modifier.height(10.dp))
                SecondaryButton("Lock vault", modifier = Modifier.fillMaxWidth()) {
                    repo.lock()
                    onLock()
                }
            }

            Spacer(Modifier.height(14.dp))
            GlassCard(accent = VioletPink, padding = 16.dp) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    CrownIllustration(modifier = Modifier.size(74.dp))
                    Column(Modifier.weight(1f)) {
                        Text("Join the community", style = MaterialTheme.typography.titleLarge)
                        Text(
                            "Setup help, release notes and local-first chat for SecretVault.",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
                Spacer(Modifier.height(12.dp))
                GradientPillSurface(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(50))
                        .clickable { runCatching { uriHandler.openUri("https://discord.gg/csnXKkxdt") } },
                ) {
                    Row(
                        modifier = Modifier.padding(horizontal = 18.dp, vertical = 14.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.Center,
                    ) {
                        SvIcon(SvIcons.forum, null, Modifier.size(19.dp), tint = Color.White)
                        Spacer(Modifier.width(8.dp))
                        Text("Join Our Discord", style = MaterialTheme.typography.labelLarge, color = Color.White, fontWeight = FontWeight.Bold)
                    }
                }
                Spacer(Modifier.height(8.dp))
                Text(
                    "discord.gg/csnXKkxdt",
                    modifier = Modifier.fillMaxWidth(),
                    style = MaterialTheme.typography.labelMedium,
                    color = VioletBright,
                    textAlign = TextAlign.Center,
                )
            }

            Spacer(Modifier.height(14.dp))
            BrandPromiseStrip()
            Spacer(Modifier.height(18.dp))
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
    var showAllAudit by remember { mutableStateOf(false) }

    fun load() {
        runner.run({ loading = it }, { error = it }) {
            audit = repo.callArray("audit.list", JSONObject().put("limit", 200)).objects()
            stats = repo.call("storage.stats")
        }
    }
    LaunchedEffect(Unit) { load() }

    SvScaffold(
        title = "Security settings",
        subtitle = "Local-only audit · no memory contents",
        onBack = onBack,
        actions = { SvGlassIconButton(icon = SvIcons.refresh, contentDescription = "Refresh security data", onClick = { load() }) },
    ) { padding ->
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding)
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 16.dp),
        ) {
            ErrorBanner(error) { error = null }
            Box(modifier = Modifier.fillMaxWidth()) {
                HeroGlow(modifier = Modifier.size(170.dp).align(Alignment.TopEnd), color = Violet)
                GlassCard(accent = Violet, padding = 16.dp) {
                    BoxWithConstraints(modifier = Modifier.fillMaxWidth()) {
                        val compact = maxWidth < 320.dp || LocalDensity.current.fontScale > 1.35f
                        if (compact) {
                            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                                ShieldIllustration(modifier = Modifier.size(84.dp))
                                SecurityHeroCopy()
                            }
                        } else {
                            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                                ShieldIllustration(modifier = Modifier.size(104.dp))
                                SecurityHeroCopy(Modifier.weight(1f))
                            }
                        }
                    }
                }
            }

            val s = stats
            if (s != null) {
                Spacer(Modifier.height(12.dp))
                SecurityStatTiles(
                    listOf(
                        SecurityStat("Encrypted files", s.optInt("attachment_count").toString(), Cyan, SvIcons.attach),
                        SecurityStat("Memories", s.optInt("memory_count").toString(), VioletBright, SvIcons.notes),
                        SecurityStat("Projects", s.optInt("project_count").toString(), Mint, SvIcons.folder_managed),
                    ),
                )
                Spacer(Modifier.height(10.dp))
                GlassCard(padding = 12.dp) {
                    MetaRow("Database", formatBytes(s.optLong("db_bytes")))
                    MetaRow("Attachments", formatBytes(s.optLong("attachments_bytes")))
                }
            }

            Spacer(Modifier.height(10.dp))
            CollapsibleCard(
                title = "Security model",
                subtitle = "XChaCha20-Poly1305 · HKDF-SHA256 · Android Keystore",
                icon = SvIcons.encrypted,
                iconTint = Violet,
                accent = Violet,
                initiallyExpanded = false,
            ) {
                Text(
                    "Memory fields are encrypted at rest with XChaCha20-Poly1305 using per-vault keys derived via HKDF-SHA256. Search uses keyed HMAC blind tokens and local hashed n-gram vectors; SQLite never sees plaintext memory content. The vault key is wrapped by an Android Keystore AES-GCM key. Audit entries record actions and resource ids without query text or memory contents.",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }

            SectionHeader(
                "Audit log (${audit.size})",
                actionLabel = if (audit.size > 5) (if (showAllAudit) "Show less" else "Show all") else null,
                onAction = if (audit.size > 5) ({ showAllAudit = !showAllAudit }) else null,
            )
            if (loading && audit.isEmpty()) {
                SkeletonList(2)
                LoadingRow("Loading audit log…")
            }
            if (!loading && audit.isEmpty()) {
                EmptyState("No audit entries", "Actions appear here as you use the vault and AI clients.", icon = SvIcons.receipt)
            }
            val visibleAudit = if (showAllAudit) audit.take(60) else audit.take(5)
            visibleAudit.forEach { entry ->
                val fromAi = entry.str("actor").startsWith("mcp:")
                GlassCard(accent = if (fromAi) Amber else Violet, padding = 12.dp) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        IconTile(
                            icon = if (fromAi) SvIcons.terminal else SvIcons.verified,
                            tint = if (fromAi) Amber else VioletBright,
                            size = 36.dp,
                            iconSize = 18.dp,
                            corner = 12.dp,
                        )
                        Column(Modifier.weight(1f)) {
                            Text(entry.str("action"), style = MaterialTheme.typography.titleMedium, maxLines = 2, overflow = TextOverflow.Ellipsis)
                            Text(
                                "${entry.str("actor")} · ${entry.str("resource_type")} ${entry.str("resource_id")}",
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                maxLines = 2,
                                overflow = TextOverflow.Ellipsis,
                            )
                            if (entry.str("detail").isNotBlank()) {
                                Text(
                                    entry.str("detail"),
                                    style = MaterialTheme.typography.labelSmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    maxLines = 2,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                        }
                        Text(
                            relativeTime(entry.optLong("created_at")),
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
                Spacer(Modifier.height(8.dp))
            }
            if (!showAllAudit && audit.size > 5) {
                Text(
                    "+ ${audit.size - 5} more entries in the local log",
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(bottom = 4.dp),
                )
            }

            SectionHeader("Danger zone")
            GlassCard(accent = Rose, padding = 16.dp) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    IconTile(icon = SvIcons.delete_forever, tint = Rose, size = 42.dp, iconSize = 21.dp, corner = 13.dp)
                    Column(Modifier.weight(1f)) {
                        Text("Delete local vault & key", style = MaterialTheme.typography.titleMedium, color = Rose)
                        Text(
                            "Wipes all local data, tokens and the Keystore-wrapped key. Exported backups are not affected. This cannot be undone.",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
                Spacer(Modifier.height(10.dp))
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

/** Screen 16 of 17: Storage management. Real local storage stats and cache cleanup. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun StorageScreen(repo: VaultRepository, onBack: () -> Unit, onOpenBackup: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val runner = remember { ActionRunner(scope) }
    var loading by remember { mutableStateOf(true) }
    var error by remember { mutableStateOf<String?>(null) }
    var stats by remember { mutableStateOf<JSONObject?>(null) }
    var info by remember { mutableStateOf<String?>(null) }
    var cacheBytes by remember { mutableLongStateOf(0L) }
    var clearing by remember { mutableStateOf(false) }

    fun measureCache(): Long = context.cacheDir.walkTopDown().filter { it.isFile }.sumOf { it.length() }

    fun load() {
        runner.run({ loading = it }, { error = it }) {
            stats = repo.call("storage.stats")
            cacheBytes = withContext(Dispatchers.IO) { measureCache() }
        }
    }
    LaunchedEffect(Unit) { load() }

    SvScaffold(
        title = "Storage management",
        subtitle = "Encrypted SQLite + attachments on this phone",
        onBack = onBack,
        actions = { SvGlassIconButton(icon = SvIcons.refresh, contentDescription = "Refresh storage", onClick = { load() }) },
    ) { padding ->
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding)
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 16.dp),
        ) {
            ErrorBanner(error) { error = null }
            if (info != null) {
                GlassCard(accent = Mint, padding = 14.dp) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        IconTile(icon = SvIcons.clean, tint = Mint, size = 38.dp, iconSize = 19.dp, corner = 12.dp)
                        Text(info!!, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.weight(1f))
                    }
                }
                Spacer(Modifier.height(10.dp))
            }
            val s = stats
            if (s != null) {
                val dbBytes = s.optLong("db_bytes").coerceAtLeast(0)
                val attachmentBytes = s.optLong("attachments_bytes").coerceAtLeast(0)
                val totalBytes = s.optLong("total_bytes").coerceAtLeast(dbBytes + attachmentBytes)
                GlassCard(accent = Cyan, padding = 18.dp) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                        StorageRing(
                            segments = listOf(
                                dbBytes.toFloat() to Violet,
                                attachmentBytes.toFloat() to Cyan,
                            ),
                            centerTitle = formatBytes(totalBytes),
                            centerSubtitle = "on this phone",
                            modifier = Modifier.size(136.dp),
                        )
                        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            RingLegend("Database", formatBytes(dbBytes), Violet)
                            RingLegend("Attachments", formatBytes(attachmentBytes), Cyan)
                            RingLegend("Temp cache", formatBytes(cacheBytes), Amber)
                        }
                    }
                    Spacer(Modifier.height(10.dp))
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        SvIcon(SvIcons.info, null, Modifier.size(14.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                        Text(
                            "Measured from your encrypted vault and app-private files. No quota or cloud allowance is implied.",
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
                Spacer(Modifier.height(10.dp))
                SecurityStatTiles(
                    listOf(
                        SecurityStat("Memories", s.optInt("memory_count").toString(), VioletBright, SvIcons.notes),
                        SecurityStat("Attachments", s.optInt("attachment_count").toString(), Cyan, SvIcons.attach),
                        SecurityStat("Projects", s.optInt("project_count").toString(), Mint, SvIcons.folder_managed),
                    ),
                )

                val kindRows = s.optJSONArray("by_kind")?.let { arr ->
                    (0 until arr.length()).mapNotNull { arr.optJSONObject(it) }
                }.orEmpty()
                if (kindRows.isNotEmpty()) {
                    Spacer(Modifier.height(10.dp))
                    GlassCard(padding = 14.dp) {
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            SvIcon(SvIcons.widgets, null, Modifier.size(16.dp), tint = VioletBright)
                            Text("By kind", style = MaterialTheme.typography.titleMedium)
                        }
                        Spacer(Modifier.height(8.dp))
                        val maxCount = kindRows.maxOfOrNull { it.optInt("count") }?.coerceAtLeast(1) ?: 1
                        kindRows.take(8).forEachIndexed { index, c ->
                            val count = c.optInt("count")
                            val color = SvPalette.allTones[index % SvPalette.allTones.size]
                            StorageBarRow(c.str("name", "note"), count, count.toFloat() / maxCount, color)
                        }
                    }
                }

                val layerRows = s.optJSONArray("by_layer")?.let { arr ->
                    (0 until arr.length()).mapNotNull { arr.optJSONObject(it) }
                }.orEmpty()
                if (layerRows.isNotEmpty()) {
                    Spacer(Modifier.height(10.dp))
                    CollapsibleCard(
                        title = "By layer",
                        subtitle = "${layerRows.size} processing layers in use",
                        icon = SvIcons.storage,
                        iconTint = Cyan,
                        initiallyExpanded = false,
                    ) {
                        val maxCount = layerRows.maxOfOrNull { it.optInt("count") }?.coerceAtLeast(1) ?: 1
                        layerRows.forEachIndexed { index, c ->
                            val name = c.str("name", "raw")
                            val count = c.optInt("count")
                            StorageBarRow(
                                name.replace('_', ' '),
                                count,
                                count.toFloat() / maxCount,
                                if (name.contains("decision")) Mint else if (name == "raw") Violet else SvPalette.allTones[index % SvPalette.allTones.size],
                            )
                        }
                    }
                }
            } else if (loading) {
                SkeletonList(3)
                LoadingRow("Measuring encrypted storage…")
            }

            Spacer(Modifier.height(12.dp))
            GlassCard(accent = Amber, padding = 16.dp) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    IconTile(icon = SvIcons.cloud_off, tint = Amber, size = 42.dp, iconSize = 21.dp, corner = 13.dp)
                    Column(Modifier.weight(1f)) {
                        Text("No hidden cloud storage", style = MaterialTheme.typography.titleMedium, color = Amber)
                        Text(
                            "Everything counted here is in SecretVault's app-private directory. Clearing cache removes temporary export/import files only; your encrypted vault is kept until you wipe it in Security settings.",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
                Spacer(Modifier.height(10.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                    SecondaryButton("Clear temp cache", Modifier.weight(1f), enabled = !clearing && !loading) {
                        scope.launch {
                            clearing = true
                            error = null
                            try {
                                val freed = withContext(Dispatchers.IO) {
                                    val before = measureCache()
                                    context.cacheDir.listFiles()?.forEach { it.deleteRecursively() }
                                    (before - measureCache()).coerceAtLeast(0L)
                                }
                                cacheBytes = withContext(Dispatchers.IO) { measureCache() }
                                info = "Cleared ${formatBytes(freed)} of temporary files."
                            } catch (e: Exception) {
                                error = e.message ?: "Could not clear cache"
                            } finally {
                                clearing = false
                            }
                        }
                    }
                    PrimaryButton("Backup & restore", Modifier.weight(1f), enabled = !clearing, onClick = onOpenBackup)
                }
            }
            Spacer(Modifier.height(24.dp))
        }
    }
}

@Composable
private fun SecurityHeroCopy(modifier: Modifier = Modifier) {
    Column(modifier = modifier) {
        Pill("Bank-grade encryption", Mint)
        Spacer(Modifier.height(8.dp))
        Text("Sealed on this phone", style = MaterialTheme.typography.headlineSmall)
        Text(
            "Per-vault keys, encrypted fields and local-only audit. Nothing is sent to a server.",
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

private data class SecurityStat(val label: String, val value: String, val color: Color, val icon: Int)

@Composable
private fun SecurityStatTiles(stats: List<SecurityStat>) {
    BoxWithConstraints(modifier = Modifier.fillMaxWidth()) {
        val compact = maxWidth < 340.dp || LocalDensity.current.fontScale > 1.5f
        if (compact) {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                stats.forEach { item ->
                    StatTile(item.label, item.value, item.color, Modifier.fillMaxWidth(), icon = item.icon)
                }
            }
        } else {
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp), modifier = Modifier.fillMaxWidth()) {
                stats.forEach { item ->
                    StatTile(item.label, item.value, item.color, Modifier.weight(1f), icon = item.icon)
                }
            }
        }
    }
}

@Composable
private fun StorageBarRow(label: String, count: Int, fraction: Float, color: Color) {
    Column(modifier = Modifier.fillMaxWidth().padding(vertical = 5.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                label.replaceFirstChar { it.uppercase() },
                style = MaterialTheme.typography.labelMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.weight(1f),
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
            Text(count.toString(), style = MaterialTheme.typography.labelLarge, color = color)
        }
        Spacer(Modifier.height(4.dp))
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .height(6.dp)
                .clip(RoundedCornerShape(50))
                .background(MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.7f)),
        ) {
            if (count > 0) {
                Box(
                    modifier = Modifier
                        .weight(fraction.coerceIn(0.02f, 1f))
                        .fillMaxHeight()
                        .background(color),
                )
                if (fraction < 1f) Spacer(Modifier.weight(1f - fraction.coerceIn(0.02f, 1f)))
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun AboutScreen(repo: VaultRepository, onBack: () -> Unit) {
    val uriHandler = LocalUriHandler.current
    var info by remember { mutableStateOf<JSONObject?>(null) }
    LaunchedEffect(Unit) {
        try { info = repo.call("vault.info") } catch (_: Exception) {}
    }
    SvScaffold(title = "About SecretVault", subtitle = "Rust-first local AI memory", onBack = onBack) { padding ->
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding)
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 16.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Spacer(Modifier.height(4.dp))
            GemLogo(modifier = Modifier.size(76.dp))
            SecretVaultWordmark(fontSize = 32.sp)
            Spacer(Modifier.height(4.dp))
            Text(
                "Version 0.1.0 · Free · Local-first",
                style = MaterialTheme.typography.labelMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Spacer(Modifier.height(14.dp))
            AuroraMountains(modifier = Modifier.fillMaxWidth().height(154.dp), showFigure = false)
            Spacer(Modifier.height(14.dp))

            GlassCard(accent = Violet, padding = 16.dp) {
                Text("Your second brain, sealed on your phone", style = MaterialTheme.typography.titleLarge)
                Spacer(Modifier.height(4.dp))
                Text(
                    "SecretVault is a free, local-first memory vault where external AI reaches your knowledge only through scoped MCP tools running on your phone. Every AI access is authenticated, authorized and audit-logged; locked memories stay invisible to AI. No cloud gateway, no account, no subscription.",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Spacer(Modifier.height(10.dp))
                FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Pill("Rust core", VioletBright)
                    Pill("Compose UI", Cyan)
                    Pill("Offline-first", Mint)
                    Pill("Phone MCP", Amber)
                }
            }

            Spacer(Modifier.height(12.dp))
            GlassCard(padding = 10.dp) {
                SectionTitle("Architecture")
                ArchitectureRow(SvIcons.bolt, TileOrange, "Core", repo.version.value)
                ArchitectureRow(SvIcons.palette, TilePurple, "Interface", "Kotlin + Jetpack Compose")
                ArchitectureRow(SvIcons.swap, TileCyan, "Bridge", "JNI JSON dispatcher + service handle")
                ArchitectureRow(SvIcons.database, TileBlue, "Storage", "Encrypted SQLite + encrypted attachments")
                ArchitectureRow(SvIcons.lock, TileMint, "Crypto", "XChaCha20-Poly1305 · HKDF-SHA256")
                ArchitectureRow(SvIcons.shield, TileYellow, "Backups", "Argon2id + XChaCha20-Poly1305")
                ArchitectureRow(SvIcons.terminal, TilePink, "MCP", "Streamable HTTP · loopback / private LAN")
                info?.let { ArchitectureRow(SvIcons.receipt, TileIndigo, "Schema", "v${it.optInt("schema_version")}") }
            }

            Spacer(Modifier.height(12.dp))
            CollapsibleCard(
                title = "What this build does not claim",
                subtitle = "Honest local-first limits",
                icon = SvIcons.info,
                iconTint = Amber,
                accent = Amber,
                initiallyExpanded = false,
            ) {
                AboutLimit("No cloud sync or remote gateway. Transfers are manual and encrypted.")
                AboutLimit("Semantic search is deterministic hashed character/word n-gram similarity, not a neural embedding model.")
                AboutLimit("Local processing is heuristic (summaries, tags, entities, decision extraction, duplicate hashing). Richer synthesis is delegated to your local MCP client.")
                AboutLimit("The foreground service cannot guarantee 24/7 uptime against Android/OEM battery management.")
                AboutLimit("No telemetry, analytics or crash reporting libraries are bundled.")
            }

            Spacer(Modifier.height(12.dp))
            GlassCard(padding = 14.dp) {
                Text("Attribution & license", style = MaterialTheme.typography.titleMedium)
                Spacer(Modifier.height(4.dp))
                Text(
                    "App code: Apache-2.0. Typeface: Outfit (SIL OFL 1.1). Icons: Material Symbols Rounded (Apache-2.0). All illustrations are original and fictional.",
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Spacer(Modifier.height(10.dp))
                GradientPillSurface(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(50))
                        .clickable { runCatching { uriHandler.openUri("https://discord.gg/csnXKkxdt") } },
                ) {
                    Row(
                        modifier = Modifier.padding(horizontal = 16.dp, vertical = 12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.Center,
                    ) {
                        SvIcon(SvIcons.forum, null, Modifier.size(18.dp), tint = Color.White)
                        Spacer(Modifier.width(8.dp))
                        Text("Join Our Discord · discord.gg/csnXKkxdt", style = MaterialTheme.typography.labelMedium, color = Color.White, fontWeight = FontWeight.Bold)
                    }
                }
            }

            Spacer(Modifier.height(8.dp))
            BrandPromiseStrip()
            Spacer(Modifier.height(18.dp))
        }
    }
}

@Composable
private fun ArchitectureRow(icon: Int, tint: Color, title: String, value: String) {
    Row(
        modifier = Modifier.fillMaxWidth().padding(vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        IconTile(icon = icon, tint = tint, size = 34.dp, iconSize = 17.dp, corner = 11.dp)
        Text(title, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.weight(0.34f))
        Text(value, style = MaterialTheme.typography.bodySmall, modifier = Modifier.weight(0.66f), maxLines = 4, overflow = TextOverflow.Ellipsis)
    }
}

@Composable
private fun AboutLimit(text: String) {
    Row(
        modifier = Modifier.fillMaxWidth().padding(vertical = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.Top,
    ) {
        Box(
            modifier = Modifier
                .padding(top = 6.dp)
                .size(6.dp)
                .clip(CircleShape)
                .background(Amber),
        )
        Text(text, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.weight(1f))
    }
}
