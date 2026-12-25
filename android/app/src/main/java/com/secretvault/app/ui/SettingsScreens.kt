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
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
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
import com.secretvault.app.BuildConfig
import com.secretvault.app.data.ApiException
import com.secretvault.app.data.NativeUtil
import com.secretvault.app.data.OperationProgress
import com.secretvault.app.data.VaultRepository
import com.secretvault.app.data.objects
import com.secretvault.app.data.str
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject

const val PREFS_SETTINGS = "secretvault_settings"

private fun normalizeSettings(input: JSONObject): JSONObject =
    NativeUtil.call("settings.normalize", JSONObject().put("settings", input))

fun loadSettings(context: Context): AppSettings {
    val p = context.getSharedPreferences(PREFS_SETTINGS, Context.MODE_PRIVATE)
    val raw = JSONObject()
        .put("theme", p.getString("theme", "dark") ?: "dark")
        .put("haptics", p.getBoolean("haptics", true))
        .put("large_text", p.getBoolean("large_text", false))
        .put("reduce_motion", p.getBoolean("reduce_motion", false))
        .put("privacy_mode", p.getBoolean("privacy_mode", true))
    val normalized = try {
        normalizeSettings(raw)
    } catch (_: Exception) {
        raw
    }
    val theme = when (normalized.optString("theme", "dark")) {
        "light" -> ThemeMode.LIGHT
        "system" -> ThemeMode.SYSTEM
        else -> ThemeMode.DARK
    }
    return AppSettings(
        themeMode = theme,
        hapticsEnabled = normalized.optBoolean("haptics", true),
        largeText = normalized.optBoolean("large_text", false),
        reduceMotion = normalized.optBoolean("reduce_motion", false),
        privacyMode = normalized.optBoolean("privacy_mode", true),
    )
}

fun saveSettings(context: Context, settings: AppSettings) {
    val raw = JSONObject()
        .put("theme", when (settings.themeMode) {
            ThemeMode.DARK -> "dark"
            ThemeMode.LIGHT -> "light"
            ThemeMode.SYSTEM -> "system"
        })
        .put("haptics", settings.hapticsEnabled)
        .put("large_text", settings.largeText)
        .put("reduce_motion", settings.reduceMotion)
        .put("privacy_mode", settings.privacyMode)
    val normalized = try {
        normalizeSettings(raw)
    } catch (_: Exception) {
        raw
    }
    context.getSharedPreferences(PREFS_SETTINGS, Context.MODE_PRIVATE).edit()
        .remove("sounds")
        .putString("theme", normalized.optString("theme", "dark"))
        .putBoolean("haptics", normalized.optBoolean("haptics", true))
        .putBoolean("large_text", normalized.optBoolean("large_text", false))
        .putBoolean("reduce_motion", normalized.optBoolean("reduce_motion", false))
        .putBoolean("privacy_mode", normalized.optBoolean("privacy_mode", true))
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
    val uriHandler = LocalUriHandler.current
    val scope = rememberCoroutineScope()
    val updateRunner = remember { ActionRunner(scope) }
    var updateChecking by remember { mutableStateOf(false) }
    var updateResult by remember { mutableStateOf<JSONObject?>(null) }
    var updateError by remember { mutableStateOf<String?>(null) }
    fun update(next: AppSettings) {
        onSettingsChange(next)
        saveSettings(context, next)
    }
    fun checkForUpdates() {
        if (updateChecking) return
        updateResult = null
        updateRunner.run({ updateChecking = it }, { updateError = it }) {
            updateResult = repo.checkForUpdates()
        }
    }

    SvScaffold(title = "Account settings", subtitle = "Device-local · no online account") { padding ->
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding)
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 16.dp),
        ) {
            GlassCard(accent = Violet, padding = 16.dp) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    Box(
                        modifier = Modifier
                            .size(54.dp)
                            .clip(CircleShape)
                            .background(Violet.copy(alpha = 0.14f))
                            .border(1.dp, Violet.copy(alpha = 0.32f), CircleShape),
                        contentAlignment = Alignment.Center,
                    ) {
                        GemLogo(modifier = Modifier.size(38.dp))
                    }
                    Column(Modifier.weight(1f)) {
                        Text("Local vault", style = MaterialTheme.typography.titleLarge)
                        Text(
                            "No account · key wrapped by Android Keystore on this phone",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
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
            }

            SectionTitle("Feedback & accessibility")
            GlassCard(padding = 14.dp) {
                ToggleRow("Haptic feedback", "Short vibration on capture, unlock and save", settings.hapticsEnabled) {
                    update(settings.copy(hapticsEnabled = it))
                }
                ToggleRow("Large text", "Scale interface text", settings.largeText) {
                    update(settings.copy(largeText = it))
                }
                ToggleRow("Reduce motion", "Minimize animations", settings.reduceMotion) {
                    update(settings.copy(reduceMotion = it))
                }
                ToggleRow(
                    "Hide MCP connection details",
                    "Hides the MCP endpoint, port, flow diagram and setup snippets by default. Use Reveal endpoint on MCP Connections; reveal resets when you leave the app.",
                    settings.privacyMode,
                ) { update(settings.copy(privacyMode = it)) }
                if (settings.hapticsEnabled) {
                    Spacer(Modifier.height(8.dp))
                    SecondaryButton("Test haptic", modifier = Modifier.fillMaxWidth()) {
                        haptic(context, 2)
                    }
                }
            }

            SectionTitle("Updates")
            GlassCard(padding = 14.dp) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    IconTile(icon = SvIcons.refresh, tint = TilePurple, size = 40.dp, iconSize = 20.dp, corner = 13.dp)
                    Column(Modifier.weight(1f)) {
                        Text("App updates", style = MaterialTheme.typography.titleMedium)
                        Text(
                            "Installed version ${BuildConfig.VERSION_NAME} · checks public GitHub releases",
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
                Spacer(Modifier.height(10.dp))
                SecondaryButton(
                    text = if (updateChecking) "Checking for updates…" else "Check for Updates",
                    modifier = Modifier.fillMaxWidth(),
                    enabled = !updateChecking,
                    onClick = { checkForUpdates() },
                )
                updateError?.let { message ->
                    Spacer(Modifier.height(10.dp))
                    UpdateStatusBlock(
                        title = "Could not check for updates",
                        message = message,
                        accent = Rose,
                        icon = SvIcons.error,
                    )
                }
                updateResult?.let { result ->
                    Spacer(Modifier.height(10.dp))
                    val status = result.str("status")
                    val releaseUrl = result.str("release_url")
                    val title = when (status) {
                        "update_available" -> "Update available"
                        "up_to_date" -> "You're up to date"
                        "ahead" -> "Newer local build"
                        else -> "No public release yet"
                    }
                    val accent = when (status) {
                        "update_available" -> VioletBright
                        "up_to_date" -> Mint
                        "ahead" -> Cyan
                        else -> Amber
                    }
                    val icon = when (status) {
                        "update_available" -> SvIcons.download
                        "up_to_date" -> SvIcons.check_circle
                        else -> SvIcons.info
                    }
                    UpdateStatusBlock(
                        title = title,
                        message = result.str("message"),
                        accent = accent,
                        icon = icon,
                    )
                    if (status == "update_available" && releaseUrl.isNotBlank()) {
                        Spacer(Modifier.height(8.dp))
                        SecondaryButton(
                            text = "Open release page",
                            modifier = Modifier.fillMaxWidth(),
                            onClick = { runCatching { uriHandler.openUri(releaseUrl) } },
                        )
                    }
                }
            }

            SectionTitle("Vault & device")
            GlassCard(padding = 10.dp) {
                SettingsRow(
                    icon = SvIcons.shield,
                    iconTint = TilePurple,
                    title = "Security",
                    subtitle = "Encryption, audit log and wipe",
                    onClick = onOpenSecurity,
                )
                SettingsRow(
                    icon = SvIcons.storage,
                    iconTint = TileCyan,
                    title = "Storage",
                    subtitle = "Usage, files, trash and cache",
                    onClick = onOpenStorage,
                )
                SettingsRow(
                    icon = SvIcons.transfer,
                    iconTint = TileMint,
                    title = "Backup & transfer",
                    subtitle = "Encrypted backup and restore",
                    onClick = onOpenSync,
                )
                SettingsRow(
                    icon = SvIcons.info,
                    iconTint = TileBlue,
                    title = "About",
                    subtitle = "Version, architecture and limits",
                    onClick = onOpenAbout,
                )
            }

            Spacer(Modifier.height(14.dp))
            GlassCard(onClick = {
                repo.lock()
                onLock()
            }, accent = Amber, padding = 14.dp) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    IconTile(icon = SvIcons.lock, tint = TileYellow, size = 40.dp, iconSize = 20.dp, corner = 12.dp)
                    Column(Modifier.weight(1f)) {
                        Text("Lock vault", style = MaterialTheme.typography.titleMedium)
                        Text(
                            "Clears keys from memory. Running MCP service stays active until stopped.",
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    SvIcon(SvIcons.chevron_right, null, Modifier.size(20.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }

            Spacer(Modifier.height(10.dp))
            GlassCard(
                onClick = { runCatching { uriHandler.openUri("https://discord.gg/csnXKkxdt") } },
                padding = 14.dp,
            ) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    IconTile(icon = SvIcons.forum, tint = TilePurple, size = 40.dp, iconSize = 20.dp, corner = 12.dp)
                    Column(Modifier.weight(1f)) {
                        Text("Community", style = MaterialTheme.typography.titleMedium)
                        Text(
                            "discord.gg/csnXKkxdt",
                            style = MaterialTheme.typography.labelSmall,
                            color = VioletBright,
                        )
                    }
                    SvIcon(SvIcons.chevron_right, null, Modifier.size(20.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
            Spacer(Modifier.height(18.dp))
        }
    }
}

@Composable
private fun UpdateStatusBlock(
    title: String,
    message: String,
    accent: Color,
    icon: Int,
) {
    val shape = RoundedCornerShape(SvRadius.control)
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(shape)
            .background(accent.copy(alpha = 0.08f))
            .border(1.dp, accent.copy(alpha = 0.28f), shape)
            .padding(12.dp),
        verticalAlignment = Alignment.Top,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        SvIcon(icon, null, Modifier.padding(top = 1.dp).size(20.dp), tint = accent)
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.titleSmall, color = accent)
            if (message.isNotBlank()) {
                Spacer(Modifier.height(2.dp))
                Text(
                    message,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }
}

private const val AUDIT_PAGE_SIZE = 50
private const val STORAGE_PAGE_SIZE = 50

/** Screen 15 of 17: Security settings. Encryption model, audit log and wipe. */
@Composable
fun SecurityScreen(repo: VaultRepository, onBack: () -> Unit, onWiped: () -> Unit) {
    val scope = rememberCoroutineScope()
    val runner = remember { ActionRunner(scope) }
    val moreRunner = remember { ActionRunner(scope) }
    var loading by remember { mutableStateOf(true) }
    var loadingMore by remember { mutableStateOf(false) }
    var auditHasMore by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var audit by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    var stats by remember { mutableStateOf<JSONObject?>(null) }
    var showWipe by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    var showAllAudit by remember { mutableStateOf(false) }

    fun load() {
        moreRunner.cancel()
        loadingMore = false
        runner.run({ loading = it }, { error = it }) {
            val page = repo.callArray(
                "audit.list",
                JSONObject().put("limit", AUDIT_PAGE_SIZE).put("offset", 0),
            ).objects()
            audit = page
            auditHasMore = page.size >= AUDIT_PAGE_SIZE
            stats = repo.call("storage.stats")
        }
    }

    fun loadMoreAudit() {
        if (loading || loadingMore || !auditHasMore) return
        moreRunner.run({ loadingMore = it }, { error = it }) {
            val page = repo.callArray(
                "audit.list",
                JSONObject().put("limit", AUDIT_PAGE_SIZE).put("offset", audit.size),
            ).objects()
            if (page.isEmpty()) {
                auditHasMore = false
            } else {
                audit = audit + page
                auditHasMore = page.size >= AUDIT_PAGE_SIZE
            }
        }
    }
    LaunchedEffect(Unit) { load() }

    SvScaffold(
        title = "Security settings",
        subtitle = "Local-only audit · no memory contents",
        onBack = onBack,
        actions = { SvGlassIconButton(icon = SvIcons.refresh, contentDescription = "Refresh security data", onClick = { load() }) },
    ) { padding ->
        val s = stats
        val visibleAudit = if (showAllAudit) audit else audit.take(5)
        LazyColumn(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding)
                .padding(horizontal = 16.dp),
        ) {
            item {
                ErrorBanner(error) { error = null }
                Box(modifier = Modifier.fillMaxWidth()) {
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
            }

            if (s != null) {
                item {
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
            }

            item {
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
                        "Fields are encrypted at rest with XChaCha20-Poly1305 and HKDF-SHA256 keys. Android Keystore wraps the vault key. Audit entries omit memory content and query text.",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }

            item {
                val canExpandAudit = audit.size > 5 || auditHasMore
                SectionHeader(
                    "Audit log (${audit.size}${if (auditHasMore) "+" else ""})",
                    actionLabel = if (canExpandAudit) (if (showAllAudit) "Show less" else "Show all") else null,
                    onAction = if (canExpandAudit) ({ showAllAudit = !showAllAudit }) else null,
                )
                if (loading && audit.isEmpty()) {
                    SkeletonList(2)
                    LoadingRow("Loading audit log…")
                }
                if (!loading && audit.isEmpty()) {
                    EmptyState("No audit entries", "Actions appear here as you use the vault and AI clients.", icon = SvIcons.receipt)
                }
            }
            items(visibleAudit, key = { "audit-${it.optLong("id")}" }) { entry ->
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
            item {
                if (showAllAudit && auditHasMore) {
                    LoadMoreButton("Load more audit entries", audit.size, loadingMore) { loadMoreAudit() }
                    Spacer(Modifier.height(8.dp))
                }
                if (!showAllAudit && (audit.size > 5 || auditHasMore)) {
                    Text(
                        if (audit.size > 5 && auditHasMore) {
                            "+ ${audit.size - 5} more loaded entries · more available in the local log"
                        } else if (audit.size > 5) {
                            "+ ${audit.size - 5} more entries in the local log"
                        } else {
                            "More entries available in the local log"
                        },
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
    }

    if (showWipe) {
        DestructiveConfirmDialog(
            title = "Wipe this vault permanently?",
            message = "All encrypted records, attachments, projects, graphs, tokens and keys on this device will be destroyed, and the background MCP service will stop. Exported backups are unaffected. This cannot be undone.",
            confirmLabel = if (busy) "Wiping…" else "Delete everything",
            ackLabel = "I understand all local vault data and keys will be destroyed.",
            busy = busy,
            onConfirm = {
                showWipe = false
                scope.launch {
                    busy = true
                    error = null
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
            onDismiss = { if (!busy) showWipe = false },
        )
    }
}

/** Screen 16 of 17: Storage management with per-item deletion and clear confirmations. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun StorageScreen(
    repo: VaultRepository,
    onBack: () -> Unit,
    onOpenBackup: () -> Unit,
    onWiped: () -> Unit,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val runner = remember { ActionRunner(scope) }
    val moreAttachmentsRunner = remember { ActionRunner(scope) }
    val moreDeletedRunner = remember { ActionRunner(scope) }
    var loading by remember { mutableStateOf(true) }
    var loadingMoreAttachments by remember { mutableStateOf(false) }
    var loadingMoreDeleted by remember { mutableStateOf(false) }
    var attachmentsHasMore by remember { mutableStateOf(false) }
    var deletedHasMore by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var stats by remember { mutableStateOf<JSONObject?>(null) }
    var attachments by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    var deleted by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    var info by remember { mutableStateOf<String?>(null) }
    var cacheBytes by remember { mutableLongStateOf(0L) }
    var busy by remember { mutableStateOf(false) }
    var showClearCache by remember { mutableStateOf(false) }
    var showEmptyTrash by remember { mutableStateOf(false) }
    var showDeleteAll by remember { mutableStateOf(false) }
    var pendingAttachment by remember { mutableStateOf<JSONObject?>(null) }
    var pendingTrash by remember { mutableStateOf<JSONObject?>(null) }
    var progress by remember { mutableStateOf<OperationProgress?>(null) }
    var activeOpId by remember { mutableStateOf<String?>(null) }
    var cancelling by remember { mutableStateOf(false) }

    fun cancelActive() {
        if (cancelling) return
        cancelling = true
        activeOpId?.let { id ->
            scope.launch { runCatching { repo.cancelOperation(id) } }
        }
    }

    fun measureCache(): Long = context.cacheDir.walkTopDown().filter { it.isFile }.sumOf { it.length() }

    fun load() {
        moreAttachmentsRunner.cancel()
        moreDeletedRunner.cancel()
        loadingMoreAttachments = false
        loadingMoreDeleted = false
        runner.run({ loading = it }, { error = it }) {
            stats = repo.call("storage.stats")
            val attachmentPage = repo.callArray(
                "storage.attachments",
                JSONObject().put("limit", STORAGE_PAGE_SIZE).put("offset", 0),
            ).objects()
            attachments = attachmentPage
            attachmentsHasMore = attachmentPage.size >= STORAGE_PAGE_SIZE
            val deletedPage = repo.callArray(
                "storage.deleted",
                JSONObject().put("limit", STORAGE_PAGE_SIZE).put("offset", 0),
            ).objects()
            deleted = deletedPage
            deletedHasMore = deletedPage.size >= STORAGE_PAGE_SIZE
            cacheBytes = withContext(Dispatchers.IO) { measureCache() }
        }
    }

    fun loadMoreAttachments() {
        if (loading || loadingMoreAttachments || !attachmentsHasMore) return
        moreAttachmentsRunner.run({ loadingMoreAttachments = it }, { error = it }) {
            val page = repo.callArray(
                "storage.attachments",
                JSONObject().put("limit", STORAGE_PAGE_SIZE).put("offset", attachments.size),
            ).objects()
            if (page.isEmpty()) {
                attachmentsHasMore = false
            } else {
                attachments = attachments + page
                attachmentsHasMore = page.size >= STORAGE_PAGE_SIZE
            }
        }
    }

    fun loadMoreDeleted() {
        if (loading || loadingMoreDeleted || !deletedHasMore) return
        moreDeletedRunner.run({ loadingMoreDeleted = it }, { error = it }) {
            val page = repo.callArray(
                "storage.deleted",
                JSONObject().put("limit", STORAGE_PAGE_SIZE).put("offset", deleted.size),
            ).objects()
            if (page.isEmpty()) {
                deletedHasMore = false
            } else {
                deleted = deleted + page
                deletedHasMore = page.size >= STORAGE_PAGE_SIZE
            }
        }
    }
    LaunchedEffect(Unit) { load() }

    fun perform(message: String, block: suspend () -> String) {
        if (busy) return
        scope.launch {
            busy = true
            error = null
            info = null
            try {
                info = block()
                load()
            } catch (e: Exception) {
                error = e.message ?: "Storage action failed"
            } finally {
                busy = false
            }
        }
    }

    fun startTracked(
        op: String,
        args: JSONObject,
        onDone: (JSONObject) -> String,
        onFinally: () -> Unit = {},
    ) {
        if (busy) return
        scope.launch {
            busy = true
            error = null
            info = null
            progress = null
            cancelling = false
            val opId = repo.newOperationId(op)
            activeOpId = opId
            try {
                val res = repo.callTracked(op, args, opId) { p -> progress = p }
                info = onDone(res)
                load()
            } catch (e: ApiException) {
                if (e.code == "cancelled") {
                    info = "Cancelled. Nothing was committed."
                } else {
                    error = e.message ?: "Storage action failed"
                }
            } catch (e: Exception) {
                error = e.message ?: "Storage action failed"
            } finally {
                busy = false
                progress = null
                activeOpId = null
                cancelling = false
                onFinally()
            }
        }
    }

    SvScaffold(
        title = "Storage",
        subtitle = "Local encrypted data",
        onBack = onBack,
        actions = {
            SvGlassIconButton(icon = SvIcons.refresh, contentDescription = "Refresh storage", onClick = { load() })
        },
    ) { padding ->
        val s = stats
        val totalFiles = (s?.optInt("attachment_count") ?: 0).coerceAtLeast(attachments.size)
        val totalDeleted = (s?.optInt("deleted_memory_count") ?: 0).coerceAtLeast(deleted.size)
        val kindRows = s?.optJSONArray("by_kind")?.let { arr ->
            (0 until arr.length()).mapNotNull { arr.optJSONObject(it) }
        }.orEmpty()
        LazyColumn(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding)
                .padding(horizontal = 16.dp),
        ) {
            item {
                ErrorBanner(error) { error = null }
                if (info != null) {
                    GlassCard(accent = Mint, padding = 12.dp) {
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                            IconTile(icon = SvIcons.check_circle, tint = Mint, size = 34.dp, iconSize = 18.dp, corner = 11.dp)
                            Text(info!!, style = MaterialTheme.typography.bodySmall, modifier = Modifier.weight(1f))
                        }
                    }
                    Spacer(Modifier.height(10.dp))
                }
                if (s != null) {
                    val dbBytes = s.optLong("db_bytes").coerceAtLeast(0)
                    val attachmentBytes = s.optLong("attachments_bytes").coerceAtLeast(0)
                    val totalBytes = s.optLong("total_bytes").coerceAtLeast(dbBytes + attachmentBytes)
                    GlassCard(accent = Cyan, padding = 16.dp) {
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                            StorageRing(
                                segments = listOf(
                                    dbBytes.toFloat() to Violet,
                                    attachmentBytes.toFloat() to Cyan,
                                    cacheBytes.toFloat() to Amber,
                                ),
                                centerTitle = formatBytes(totalBytes + cacheBytes),
                                centerSubtitle = "on this phone",
                                modifier = Modifier.size(124.dp),
                            )
                            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                RingLegend("Vault database", formatBytes(dbBytes), Violet)
                                RingLegend("Attachments", formatBytes(attachmentBytes), Cyan)
                                RingLegend("Temp cache", formatBytes(cacheBytes), Amber)
                            }
                        }
                        Spacer(Modifier.height(8.dp))
                        Text(
                            "Vault data is permanent until you delete an item or wipe the vault. Cache is temporary staging only.",
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    Spacer(Modifier.height(10.dp))
                    SecurityStatTiles(
                        listOf(
                            SecurityStat("Memories", s.optInt("memory_count").toString(), VioletBright, SvIcons.notes),
                            SecurityStat("Files", s.optInt("attachment_count").toString(), Cyan, SvIcons.attach),
                            SecurityStat("In trash", s.optInt("deleted_memory_count").toString(), Amber, SvIcons.delete),
                        ),
                    )

                    // Temporary cache cleanup is clearly separated from permanent deletion.
                    Spacer(Modifier.height(10.dp))
                    SectionHeader("Temporary cache")
                    GlassCard(padding = 14.dp) {
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                            IconTile(icon = SvIcons.clean, tint = Amber, size = 38.dp, iconSize = 19.dp, corner = 12.dp)
                            Text(
                                "${formatBytes(cacheBytes)} of temporary export, import and preview files. Clearing this never removes vault memories or attachments.",
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                modifier = Modifier.weight(1f),
                            )
                        }
                        Spacer(Modifier.height(8.dp))
                        SecondaryButton("Clear temporary cache", Modifier.fillMaxWidth(), enabled = !busy) {
                            showClearCache = true
                        }
                    }
                } else if (loading) {
                    SkeletonList(3)
                    LoadingRow("Measuring encrypted storage…")
                }
            }

            if (s != null) {
                item {
                    // Individual stored attachments.
                    SectionHeader("Stored files (${totalFiles})")
                    if (attachments.isEmpty()) {
                        Text(
                            "No stored attachments.",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.padding(vertical = 6.dp),
                        )
                    }
                }
                items(attachments, key = { "file-${it.str("id")}" }) { file ->
                    GlassCard(padding = 12.dp) {
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                            IconTile(icon = SvIcons.attach, tint = Cyan, size = 36.dp, iconSize = 18.dp, corner = 12.dp)
                            Column(Modifier.weight(1f)) {
                                Text(
                                    file.str("filename").ifBlank { "file" },
                                    style = MaterialTheme.typography.titleMedium,
                                    maxLines = 2,
                                    overflow = TextOverflow.Ellipsis,
                                )
                                Text(
                                    "${file.str("mime", "file")} · ${formatBytes(file.optLong("size"))}",
                                    style = MaterialTheme.typography.labelSmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    maxLines = 2,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                            SvGlassIconButton(
                                icon = SvIcons.delete,
                                contentDescription = "Delete stored file",
                                tint = Rose,
                                onClick = { pendingAttachment = file },
                            )
                        }
                    }
                    Spacer(Modifier.height(6.dp))
                }
                if (attachmentsHasMore) {
                    item {
                        Spacer(Modifier.height(4.dp))
                        LoadMoreButton("Load more files", attachments.size, loadingMoreAttachments) {
                            loadMoreAttachments()
                        }
                    }
                }

                // Soft-deleted memories can be restored or permanently purged.
                item {
                    SectionHeader(
                        "Trash (${totalDeleted})",
                        actionLabel = if (totalDeleted > 0 || deleted.isNotEmpty()) "Empty trash" else null,
                        onAction = if (totalDeleted > 0 || deleted.isNotEmpty()) ({ showEmptyTrash = true }) else null,
                    )
                    if (deleted.isEmpty()) {
                        Text(
                            "Deleted memories appear here until restored or permanently removed.",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.padding(vertical = 6.dp),
                        )
                    }
                }
                items(deleted, key = { "trash-${it.str("id")}" }) { trashItem ->
                    GlassCard(padding = 12.dp) {
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                            IconTile(icon = SvIcons.delete, tint = Amber, size = 36.dp, iconSize = 18.dp, corner = 12.dp)
                            Column(Modifier.weight(1f)) {
                                Text(
                                    trashItem.str("title").ifBlank { "Deleted memory" },
                                    style = MaterialTheme.typography.titleMedium,
                                    maxLines = 2,
                                    overflow = TextOverflow.Ellipsis,
                                )
                                val files = trashItem.optInt("attachment_count")
                                Text(
                                    "${trashItem.str("kind", "note")} · ${trashItem.str("layer", "raw")}" +
                                        if (files > 0) " · $files file${if (files == 1) "" else "s"} (${formatBytes(trashItem.optLong("attachment_bytes"))})" else "",
                                    style = MaterialTheme.typography.labelSmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    maxLines = 2,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                        }
                        Spacer(Modifier.height(6.dp))
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                            SecondaryButton("Restore", Modifier.weight(1f), enabled = !busy) {
                                perform("Memory restored.") {
                                    repo.call("memories.restore", JSONObject().put("id", trashItem.str("id")))
                                    "Memory restored."
                                }
                            }
                            SecondaryButton("Delete forever", Modifier.weight(1f), enabled = !busy) {
                                pendingTrash = trashItem
                            }
                        }
                    }
                    Spacer(Modifier.height(6.dp))
                }
                if (deletedHasMore) {
                    item {
                        Spacer(Modifier.height(4.dp))
                        LoadMoreButton("Load more trash", deleted.size, loadingMoreDeleted) { loadMoreDeleted() }
                    }
                }

                // Optional compact breakdown, kept collapsed to reduce clutter.
                if (kindRows.isNotEmpty()) {
                    item {
                        Spacer(Modifier.height(6.dp))
                        CollapsibleCard(
                            title = "Vault data breakdown",
                            subtitle = "${s.optInt("project_count")} projects · ${s.optInt("memory_count")} active memories",
                            icon = SvIcons.storage,
                            iconTint = Violet,
                            initiallyExpanded = false,
                        ) {
                            val maxCount = kindRows.maxOfOrNull { it.optInt("count") }?.coerceAtLeast(1) ?: 1
                            kindRows.forEachIndexed { index, c ->
                                val count = c.optInt("count")
                                StorageBarRow(
                                    c.str("name", "note"),
                                    count,
                                    count.toFloat() / maxCount,
                                    SvPalette.allTones[index % SvPalette.allTones.size],
                                )
                            }
                        }
                    }
                }
            }

            item {
                Spacer(Modifier.height(12.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                    SecondaryButton("Backup & restore", Modifier.weight(1f), enabled = !busy, onClick = onOpenBackup)
                }

                // Permanent whole-app deletion. Deliberately distinct from cache cleanup.
                SectionHeader("Danger zone")
                GlassCard(accent = Rose, padding = 16.dp) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        IconTile(icon = SvIcons.delete_forever, tint = Rose, size = 40.dp, iconSize = 20.dp, corner = 13.dp)
                        Column(Modifier.weight(1f)) {
                            Text("Delete all app data", style = MaterialTheme.typography.titleMedium, color = Rose)
                            Text(
                                "Permanently destroys the vault, memories, attachments, tokens, keys, settings and cache on this phone. This is not cache cleanup. Exported backups are unaffected.",
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                    Spacer(Modifier.height(10.dp))
                    SecondaryButton("Delete all app data", Modifier.fillMaxWidth(), enabled = !busy) {
                        showDeleteAll = true
                    }
                }
                Spacer(Modifier.height(24.dp))
            }
        }
    }

    if (showClearCache) {
        ConfirmDialog(
            title = "Clear temporary cache?",
            message = "Removes temporary export, import, preview and staging files only. Your vault database, memories, attachments, keys and settings stay intact.",
            confirmLabel = if (busy) "Clearing…" else "Clear cache",
            onConfirm = {
                showClearCache = false
                perform("Cache cleared.") {
                    val freed = withContext(Dispatchers.IO) {
                        val before = measureCache()
                        context.cacheDir.listFiles()?.forEach { it.deleteRecursively() }
                        (before - measureCache()).coerceAtLeast(0L)
                    }
                    cacheBytes = withContext(Dispatchers.IO) { measureCache() }
                    "Cleared ${formatBytes(freed)} of temporary files. Vault data is untouched."
                }
            },
            onDismiss = { showClearCache = false },
        )
    }

    pendingAttachment?.let { file ->
        val name = file.str("filename", "file")
        val displayName = name.ifBlank { "file" }
        DestructiveConfirmDialog(
            title = "Delete stored file?",
            message = "Permanently deletes “$displayName” (${formatBytes(file.optLong("size"))}) and its encrypted file from this phone. The memory it belongs to stays in your vault. This cannot be undone.",
            confirmLabel = if (busy) "Deleting…" else "Delete file",
            ackLabel = "I understand this permanently removes the encrypted file.",
            busy = busy,
            onConfirm = {
                pendingAttachment = null
                perform("Deleted stored file.") {
                    repo.call("attachments.delete", JSONObject().put("id", file.str("id")))
                    "Deleted “$displayName”."
                }
            },
            onDismiss = { pendingAttachment = null },
        )
    }

    pendingTrash?.let { item ->
        val title = item.str("title", "Deleted memory")
        val displayTitle = title.ifBlank { "Deleted memory" }
        val files = item.optInt("attachment_count")
        DestructiveConfirmDialog(
            title = "Delete memory forever?",
            message = "Permanently deletes “$displayTitle”" +
                (if (files > 0) " and its $files attached file${if (files == 1) "" else "s"} (${formatBytes(item.optLong("attachment_bytes"))})" else "") +
                ". This cannot be undone.",
            confirmLabel = if (busy) "Deleting…" else "Delete forever",
            ackLabel = "I understand this memory cannot be restored.",
            busy = busy,
            progress = progress,
            onCancelProgress = { cancelActive() },
            cancelling = cancelling,
            onConfirm = {
                if (busy) return@DestructiveConfirmDialog
                startTracked(
                    op = "storage.purge_memory",
                    args = JSONObject().put("id", item.str("id")),
                    onDone = { "Deleted “$displayTitle” permanently." },
                    onFinally = { pendingTrash = null },
                )
            },
            onDismiss = { if (!busy) pendingTrash = null },
        )
    }

    if (showEmptyTrash) {
        val trashTotal = stats?.optInt("deleted_memory_count")?.coerceAtLeast(deleted.size) ?: deleted.size
        DestructiveConfirmDialog(
            title = "Empty trash?",
            message = "Permanently deletes $trashTotal deleted memor${if (trashTotal == 1) "y" else "ies"} and all of their attached files. Active memories are untouched. This cannot be undone.",
            confirmLabel = if (busy) "Emptying…" else "Empty trash",
            ackLabel = "I understand deleted memories and their files will be gone forever.",
            busy = busy,
            progress = progress,
            onCancelProgress = { cancelActive() },
            cancelling = cancelling,
            onConfirm = {
                if (busy) return@DestructiveConfirmDialog
                startTracked(
                    op = "storage.purge_deleted",
                    args = JSONObject(),
                    onDone = { res -> "Removed ${res.optInt("deleted_memories")} memories and ${res.optInt("deleted_attachments")} files." },
                    onFinally = { showEmptyTrash = false },
                )
            },
            onDismiss = { if (!busy) showEmptyTrash = false },
        )
    }

    if (showDeleteAll) {
        DestructiveConfirmDialog(
            title = "Delete all app data permanently?",
            message = "This destroys the encrypted vault, every memory, attachment, project, graph, AI token, Android Keystore-wrapped key, setting and cached file on this phone. It is not cache cleanup and cannot be undone. Exported backups elsewhere are not affected.",
            confirmLabel = if (busy) "Deleting…" else "Delete everything",
            ackLabel = "I understand all local vault data and keys will be destroyed.",
            busy = busy,
            onConfirm = {
                showDeleteAll = false
                scope.launch {
                    busy = true
                    error = null
                    try {
                        repo.destroyVault()
                        onWiped()
                    } catch (e: Exception) {
                        error = e.message ?: "Could not delete app data"
                    } finally {
                        busy = false
                    }
                }
            },
            onDismiss = { showDeleteAll = false },
        )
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
                "Version ${BuildConfig.VERSION_NAME} · Free · Local-first",
                style = MaterialTheme.typography.labelMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Spacer(Modifier.height(14.dp))
            AuroraMountains(modifier = Modifier.fillMaxWidth().height(154.dp))
            Spacer(Modifier.height(14.dp))

            GlassCard(accent = Violet, padding = 16.dp) {
                Text("Your second brain, sealed on your phone", style = MaterialTheme.typography.titleLarge)
                Spacer(Modifier.height(4.dp))
                Text(
                    "A local-first memory vault with scoped, audited AI access hosted on your phone. No cloud gateway, account or subscription.",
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
                AboutLimit("Semantic search uses deterministic local n-gram similarity, not a neural model.")
                AboutLimit("Local processing is heuristic; richer synthesis belongs to your AI client.")
                AboutLimit("Android battery policies can stop the foreground service.")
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
