package com.secretvault.app

import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.navigation.NavType
import androidx.navigation.compose.NavHost
import androidx.navigation.compose.composable
import androidx.navigation.compose.currentBackStackEntryAsState
import androidx.navigation.compose.rememberNavController
import androidx.navigation.navArgument
import com.secretvault.app.data.ApiException
import com.secretvault.app.data.OperationProgress
import com.secretvault.app.data.VaultRepository
import com.secretvault.app.data.str
import com.secretvault.app.ui.AboutScreen
import com.secretvault.app.ui.AccountSettingsScreen
import com.secretvault.app.ui.AppSettings
import com.secretvault.app.ui.BackupScreen
import com.secretvault.app.ui.CaptureScreen
import com.secretvault.app.ui.ConnectedClientsScreen
import com.secretvault.app.ui.DashboardScreen
import com.secretvault.app.ui.DocumentViewerScreen
import com.secretvault.app.ui.GraphScreen
import com.secretvault.app.ui.KnowledgeVaultScreen
import com.secretvault.app.ui.LocalPrivacyActions
import com.secretvault.app.ui.LocalPrivacyReveal
import com.secretvault.app.ui.McpScreen
import com.secretvault.app.ui.PrivacyActions
import com.secretvault.app.ui.MemoriesScreen
import com.secretvault.app.ui.MemoryDetailScreen
import com.secretvault.app.ui.OnboardingScreen
import com.secretvault.app.ui.OperationProgressCard
import com.secretvault.app.ui.PermissionsScreen
import com.secretvault.app.ui.ProjectDetailScreen
import com.secretvault.app.ui.ProjectsScreen
import com.secretvault.app.ui.ReviewScreen
import com.secretvault.app.ui.SearchScreen
import com.secretvault.app.ui.SecretVaultTheme
import com.secretvault.app.ui.SecurityScreen
import com.secretvault.app.ui.StorageScreen
import com.secretvault.app.ui.SvGradients
import com.secretvault.app.ui.SvIcon
import com.secretvault.app.ui.SvIcons
import com.secretvault.app.ui.SynchronizationScreen
import com.secretvault.app.ui.ThemeMode
import com.secretvault.app.ui.Violet
import com.secretvault.app.ui.VioletBright
import com.secretvault.app.ui.loadSettings
import kotlinx.coroutines.launch
import java.net.URLDecoder
import java.net.URLEncoder

object Routes {
    const val DASHBOARD = "dashboard"
    const val VAULT = "vault"
    const val GRAPH = "graph"
    const val ACCOUNT = "account"
    const val CAPTURE = "capture"
    const val SEARCH = "search"
    const val PROJECTS = "projects"
    const val DOCUMENTS = "documents"
    const val MCP = "mcp"
    const val CLIENTS = "clients"
    const val PERMISSIONS = "permissions"
    const val SYNC = "sync"
    const val BACKUP = "backup"
    const val SECURITY = "security"
    const val STORAGE = "storage"
    const val ABOUT = "about"
    const val REVIEW = "review"

    val topLevel = setOf(DASHBOARD, VAULT, GRAPH, ACCOUNT)

    val allowedPending = setOf(
        DASHBOARD, VAULT, GRAPH, ACCOUNT, CAPTURE, SEARCH, PROJECTS, DOCUMENTS,
        MCP, CLIENTS, PERMISSIONS, SYNC, BACKUP, SECURITY, STORAGE, ABOUT, REVIEW,
    )
}

private val AppSettingsSaver: Saver<AppSettings, List<Any>> = Saver(
    save = {
        listOf(
            it.themeMode.name,
            it.hapticsEnabled,
            it.largeText,
            it.reduceMotion,
            it.privacyMode,
        )
    },
    restore = { values ->
        AppSettings(
            themeMode = runCatching { ThemeMode.valueOf(values[0] as String) }.getOrDefault(ThemeMode.DARK),
            hapticsEnabled = values[1] as Boolean,
            largeText = values[2] as Boolean,
            reduceMotion = values[3] as Boolean,
            privacyMode = if (values.size > 4) values[4] as Boolean else true,
        )
    },
)

class MainActivity : ComponentActivity() {
    private var privacyRevealed by mutableStateOf(false)
    private var pendingText by mutableStateOf<String?>(null)
    private var pendingStream by mutableStateOf<Uri?>(null)
    private var pendingRoute by mutableStateOf<String?>(null)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Keep decrypted vault content out of screenshots, screen recordings
        // and the recent-apps thumbnail.
        window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        if (savedInstanceState != null) {
            pendingText = savedInstanceState.getString(KEY_PENDING_TEXT)
            pendingRoute = savedInstanceState.getString(KEY_PENDING_ROUTE)
            pendingStream = savedInstanceState.getString(KEY_PENDING_STREAM)?.let(Uri::parse)
        } else {
            handleIntent(intent)
        }
        setContent { SecretVaultApp() }
    }

    override fun onStop() {
        // Reveal is intentionally session-only so backgrounding hides private
        // content again before the next resume or recents snapshot.
        privacyRevealed = false
        super.onStop()
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        outState.putString(KEY_PENDING_TEXT, pendingText)
        outState.putString(KEY_PENDING_ROUTE, pendingRoute)
        outState.putString(KEY_PENDING_STREAM, pendingStream?.toString())
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleIntent(intent)
    }

    private fun handleIntent(intent: Intent?) {
        if (intent == null) return
        intent.getStringExtra("open_route")
            ?.trim()
            ?.takeIf { it in Routes.allowedPending }
            ?.let { pendingRoute = it }
        when (intent.action) {
            Intent.ACTION_SEND -> {
                val text = intent.getStringExtra(Intent.EXTRA_TEXT)
                val stream = intent.getParcelableExtra<Uri>(Intent.EXTRA_STREAM) ?: intent.data
                val mime = intent.type
                if (stream != null && mime != null && !mime.startsWith("text/plain")) {
                    pendingStream = stream
                    pendingText = null
                } else if (!text.isNullOrBlank()) {
                    pendingText = text
                    pendingStream = null
                }
            }
            Intent.ACTION_VIEW -> {
                val data = intent.data
                if (data != null && intent.type?.startsWith("text/plain") == true) {
                    // Stream the shared document through the same unbounded
                    // Rust file-capture path instead of truncating it in memory.
                    pendingStream = data
                    pendingText = null
                }
            }
        }
    }

    @Composable
    private fun SecretVaultApp() {
        val context = LocalContext.current
        val repo = remember { VaultRepository(context) }
        var settings by rememberSaveable(stateSaver = AppSettingsSaver) {
            mutableStateOf(loadSettings(context))
        }
        val locked by repo.locked.collectAsState()
        val snackbar = remember { SnackbarHostState() }
        val density = LocalDensity.current
        // Respect the system font scale and multiply the app's own large-text
        // option on top; keep a floor/ceiling so extreme user scales stay usable.
        val scale = (density.fontScale * if (settings.largeText) 1.2f else 1f)
            .coerceIn(0.85f, 2.4f)

        if (locked) privacyRevealed = false
        CompositionLocalProvider(
            LocalDensity provides Density(density.density, fontScale = scale),
            LocalPrivacyReveal provides (privacyRevealed && !locked),
            LocalPrivacyActions provides PrivacyActions(
                revealed = privacyRevealed,
                onRevealChange = { privacyRevealed = it },
            ),
        ) {
            SecretVaultTheme(settings) {
                Box(modifier = Modifier.fillMaxSize()) {
                    if (locked) {
                        OnboardingScreen(repo, onUnlocked = {})
                    } else {
                        MainNavigation(
                            repo = repo,
                            settings = settings,
                            onSettingsChange = { settings = it },
                            onLock = { repo.lock() },
                            onWiped = {
                                repo.lock()
                                settings = loadSettings(context)
                            },
                            pendingText = pendingText,
                            pendingStream = pendingStream,
                            pendingRoute = pendingRoute,
                            onPendingConsumed = {
                                pendingText = null
                                pendingStream = null
                                pendingRoute = null
                            },
                            snackbar = snackbar,
                        )
                    }
                }
            }
        }
    }

    private companion object {
        const val KEY_PENDING_TEXT = "pending_text"
        const val KEY_PENDING_STREAM = "pending_stream"
        const val KEY_PENDING_ROUTE = "pending_route"
    }
}

private data class Tab(val route: String, val label: String, val icon: Int)

private val LEFT_TABS = listOf(
    Tab(Routes.DASHBOARD, "Home", SvIcons.home),
    Tab(Routes.VAULT, "Vault", SvIcons.folder_open),
)

private val RIGHT_TABS = listOf(
    Tab(Routes.GRAPH, "Graph", SvIcons.graph),
    Tab(Routes.ACCOUNT, "Account", SvIcons.settings),
)

@Composable
private fun MainNavigation(
    repo: VaultRepository,
    settings: AppSettings,
    onSettingsChange: (AppSettings) -> Unit,
    onLock: () -> Unit,
    onWiped: () -> Unit,
    pendingText: String?,
    pendingStream: Uri?,
    pendingRoute: String?,
    onPendingConsumed: () -> Unit,
    snackbar: SnackbarHostState,
) {
    val nav = rememberNavController()
    val backStack by nav.currentBackStackEntryAsState()
    val route = backStack?.destination?.route ?: Routes.DASHBOARD
    val baseRoute = route.substringBefore("?").substringBefore("/")
    val showTabs = baseRoute in Routes.topLevel
    val scope = rememberCoroutineScope()
    var importProgress by remember { mutableStateOf<OperationProgress?>(null) }
    var importOpId by remember { mutableStateOf<String?>(null) }
    var importCancelling by remember { mutableStateOf(false) }

    /** Single-top navigation for detail destinations prevents duplicate screens. */
    fun go(target: String) {
        nav.navigate(target) { launchSingleTop = true }
    }

    /** Deterministic top-level tab navigation: no stale restored stacks. */
    fun navigateTab(target: String) {
        if (baseRoute == target) {
            return
        }
        nav.navigate(target) {
            popUpTo(Routes.DASHBOARD) { inclusive = target == Routes.DASHBOARD }
            launchSingleTop = true
        }
    }

    fun openCapture(text: String? = null) {
        val target = if (text.isNullOrBlank()) Routes.CAPTURE else "capture?text=${encode(text)}"
        go(target)
    }

    LaunchedEffect(pendingText) {
        val text = pendingText
        if (!text.isNullOrBlank()) {
            openCapture(text)
            onPendingConsumed()
        }
    }
    LaunchedEffect(pendingStream) {
        val uri = pendingStream ?: return@LaunchedEffect
        val opId = repo.newOperationId("file_capture")
        importOpId = opId
        importProgress = null
        importCancelling = false
        try {
            val res = repo.importUri(uri, null, opId) { p -> importProgress = p }
            snackbar.showSnackbar("Imported selected file into encrypted vault")
            go("memory/${res.str("id")}")
        } catch (e: ApiException) {
            if (e.code == "cancelled") {
                snackbar.showSnackbar("Import cancelled. Nothing was added.")
            } else {
                snackbar.showSnackbar("Import failed: ${e.message}")
            }
        } catch (e: Exception) {
            snackbar.showSnackbar("Import failed: ${e.message ?: "unknown error"}")
        } finally {
            importProgress = null
            importOpId = null
            importCancelling = false
            onPendingConsumed()
        }
    }
    LaunchedEffect(pendingRoute) {
        val target = pendingRoute ?: return@LaunchedEffect
        if (target in Routes.allowedPending) {
            if (target in Routes.topLevel) navigateTab(target) else go(target)
        }
        onPendingConsumed()
    }

    Scaffold(
        containerColor = MaterialTheme.colorScheme.background,
        contentWindowInsets = WindowInsets(0, 0, 0, 0),
        snackbarHost = { SnackbarHost(snackbar) },
        bottomBar = {
            if (showTabs) {
                SvBottomBar(
                    selectedRoute = baseRoute,
                    onSelect = { navigateTab(it) },
                    onCapture = { openCapture() },
                )
            }
        },
    ) { padding ->
        Box(modifier = Modifier.fillMaxSize()) {
        NavHost(
            navController = nav,
            startDestination = Routes.DASHBOARD,
            modifier = Modifier
                .fillMaxSize()
                .padding(bottom = padding.calculateBottomPadding()),
        ) {
            composable(Routes.DASHBOARD) {
                DashboardScreen(
                    repo = repo,
                    onLock = onLock,
                    onOpenMemory = { go("memory/$it") },
                    onGoSearch = { go(Routes.SEARCH) },
                    onGoProjects = { go(Routes.PROJECTS) },
                    onGoReview = { go(Routes.REVIEW) },
                    onGoMcp = { go(Routes.MCP) },
                    onGoGraph = { navigateTab(Routes.GRAPH) },
                    onOpenProject = { go("project/$it") },
                    onGoMemories = { go("memories") },
                    onGoStorage = { go(Routes.STORAGE) },
                )
            }
            composable(Routes.VAULT) {
                KnowledgeVaultScreen(
                    repo = repo,
                    onOpenFolder = { folder ->
                        go("memories?folder=${encode(folder.orEmpty())}")
                    },
                    onGoGraph = { navigateTab(Routes.GRAPH) },
                    onOpenDocuments = { go(Routes.DOCUMENTS) },
                    onGoSearch = { go(Routes.SEARCH) },
                )
            }
            composable(
                "capture?text={text}",
                arguments = listOf(navArgument("text") { type = NavType.StringType; defaultValue = "" }),
            ) { entry ->
                val shared = entry.arguments?.getString("text").orEmpty().let { if (it.isBlank()) "" else decode(it) }
                CaptureScreen(
                    repo = repo,
                    initialContent = shared,
                    onSaved = { id -> go("memory/$id") },
                    onBack = { if (!nav.popBackStack()) navigateTab(Routes.DASHBOARD) },
                )
            }
            composable(Routes.SEARCH) {
                SearchScreen(
                    repo,
                    onOpenMemory = { go("memory/$it") },
                    onBack = { if (!nav.popBackStack()) navigateTab(Routes.DASHBOARD) },
                )
            }
            composable(
                "memories?folder={folder}",
                arguments = listOf(navArgument("folder") { type = NavType.StringType; defaultValue = "" }),
            ) { entry ->
                val folder = entry.arguments?.getString("folder").orEmpty().let { if (it.isBlank()) "" else decode(it) }
                MemoriesScreen(
                    repo = repo,
                    onOpenMemory = { go("memory/$it") },
                    onGoCapture = { openCapture() },
                    initialFolder = folder,
                    onBack = { if (!nav.popBackStack()) navigateTab(Routes.VAULT) },
                )
            }
            composable("memory/{id}") { entry ->
                val id = entry.arguments?.getString("id") ?: ""
                MemoryDetailScreen(
                    repo = repo,
                    memoryId = id,
                    onBack = { if (!nav.popBackStack()) navigateTab(Routes.DASHBOARD) },
                    onDeleted = { if (!nav.popBackStack()) navigateTab(Routes.DASHBOARD) },
                )
            }
            composable(Routes.PROJECTS) {
                ProjectsScreen(
                    repo,
                    onOpenProject = { go("project/$it") },
                    onBack = { if (!nav.popBackStack()) navigateTab(Routes.DASHBOARD) },
                )
            }
            composable("project/{id}") { entry ->
                val id = entry.arguments?.getString("id") ?: ""
                ProjectDetailScreen(
                    repo = repo,
                    projectId = id,
                    onBack = { if (!nav.popBackStack()) navigateTab(Routes.DASHBOARD) },
                    onOpenMemory = { go("memory/$it") },
                    onOpenGraph = { go("project_graph/$it") },
                )
            }
            // Global graph is a top-level tab; project graphs are a distinct,
            // nested route so the two scopes can never share arguments or state.
            composable(Routes.GRAPH) {
                GraphScreen(
                    repo = repo,
                    projectId = null,
                    onBack = null,
                    onOpenMemory = { go("memory/$it") },
                )
            }
            composable("project_graph/{id}") { entry ->
                val id = entry.arguments?.getString("id") ?: ""
                GraphScreen(
                    repo = repo,
                    projectId = id,
                    onBack = { if (!nav.popBackStack()) navigateTab(Routes.PROJECTS) },
                    onOpenMemory = { go("memory/$it") },
                    onOpenGlobalGraph = { navigateTab(Routes.GRAPH) },
                )
            }
            composable(Routes.DOCUMENTS) {
                DocumentViewerScreen(
                    repo = repo,
                    memoryId = null,
                    onBack = { if (!nav.popBackStack()) navigateTab(Routes.VAULT) },
                    onOpenDocument = { go("document/$it") },
                    onOpenMemory = { go("memory/$it") },
                )
            }
            composable("document/{id}") { entry ->
                val id = entry.arguments?.getString("id") ?: ""
                DocumentViewerScreen(
                    repo = repo,
                    memoryId = id,
                    onBack = { if (!nav.popBackStack()) navigateTab(Routes.VAULT) },
                    onOpenDocument = { go("document/$it") },
                    onOpenMemory = { go("memory/$it") },
                )
            }
            composable(Routes.MCP) {
                McpScreen(
                    repo = repo,
                    onOpenClients = { go(Routes.CLIENTS) },
                    onOpenPermissions = { go(Routes.PERMISSIONS) },
                    onBack = { if (!nav.popBackStack()) navigateTab(Routes.DASHBOARD) },
                )
            }
            composable(Routes.CLIENTS) {
                ConnectedClientsScreen(
                    repo = repo,
                    onBack = { if (!nav.popBackStack()) go(Routes.MCP) },
                    onOpenPermissions = { go(Routes.PERMISSIONS) },
                )
            }
            composable(Routes.PERMISSIONS) {
                PermissionsScreen(
                    repo = repo,
                    onBack = { if (!nav.popBackStack()) go(Routes.MCP) },
                    onOpenClients = { go(Routes.CLIENTS) },
                )
            }
            composable(Routes.SYNC) {
                SynchronizationScreen(
                    repo = repo,
                    onBack = { if (!nav.popBackStack()) navigateTab(Routes.ACCOUNT) },
                    onOpenBackup = { go(Routes.BACKUP) },
                )
            }
            composable(Routes.BACKUP) {
                BackupScreen(repo, onBack = { if (!nav.popBackStack()) navigateTab(Routes.ACCOUNT) })
            }
            composable(Routes.SECURITY) {
                SecurityScreen(
                    repo = repo,
                    onBack = { if (!nav.popBackStack()) navigateTab(Routes.ACCOUNT) },
                    onWiped = { onWiped() },
                )
            }
            composable(Routes.STORAGE) {
                StorageScreen(
                    repo = repo,
                    onBack = { if (!nav.popBackStack()) navigateTab(Routes.ACCOUNT) },
                    onOpenBackup = { go(Routes.BACKUP) },
                    onWiped = { onWiped() },
                )
            }
            composable(Routes.ACCOUNT) {
                AccountSettingsScreen(
                    repo = repo,
                    settings = settings,
                    onSettingsChange = onSettingsChange,
                    onLock = onLock,
                    onOpenSecurity = { go(Routes.SECURITY) },
                    onOpenStorage = { go(Routes.STORAGE) },
                    onOpenSync = { go(Routes.SYNC) },
                    onOpenAbout = { go(Routes.ABOUT) },
                )
            }
            composable(Routes.ABOUT) {
                AboutScreen(repo, onBack = { if (!nav.popBackStack()) navigateTab(Routes.ACCOUNT) })
            }
            composable(Routes.REVIEW) {
                ReviewScreen(
                    repo,
                    onBack = { if (!nav.popBackStack()) navigateTab(Routes.DASHBOARD) },
                    onOpenMemory = { go("memory/$it") },
                )
            }
        }
        if (importProgress != null) {
            Column(
                modifier = Modifier
                    .align(Alignment.BottomCenter)
                    .fillMaxWidth()
                    .padding(horizontal = 16.dp)
                    .padding(bottom = padding.calculateBottomPadding() + 12.dp),
            ) {
                OperationProgressCard(
                    progress = importProgress,
                    title = "Encrypting shared file",
                    onCancel = {
                        if (!importCancelling) {
                            importCancelling = true
                            importOpId?.let { id ->
                                scope.launch { runCatching { repo.cancelOperation(id) } }
                            }
                        }
                    },
                    cancelling = importCancelling,
                )
            }
        }
        }
    }
}

@Composable
private fun SvBottomBar(
    selectedRoute: String,
    onSelect: (String) -> Unit,
    onCapture: () -> Unit,
) {
    val dark = MaterialTheme.colorScheme.background.luminance() < 0.5f
    val barColor = if (dark) Color(0xFF0A0715) else MaterialTheme.colorScheme.surface
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .background(barColor)
            .navigationBarsPadding(),
    ) {
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(1.dp)
                .background(Brush.horizontalGradient(listOf(Color.Transparent, Violet.copy(alpha = 0.55f), Color.Transparent))),
        )
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .heightIn(min = 68.dp)
                .padding(horizontal = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Row(
                modifier = Modifier.weight(1f),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                LEFT_TABS.forEach { tab ->
                    BottomTabItem(
                        tab = tab,
                        selected = selectedRoute == tab.route,
                        modifier = Modifier.weight(1f),
                        onClick = { onSelect(tab.route) },
                    )
                }
            }
            Box(
                modifier = Modifier.widthIn(min = 64.dp).padding(horizontal = 4.dp),
                contentAlignment = Alignment.Center,
            ) {
                val shape = CircleShape
                Box(
                    modifier = Modifier
                        .offset(y = (-4).dp)
                        .size(56.dp)
                        .shadow(14.dp, shape, ambientColor = Violet, spotColor = Violet)
                        .clip(shape)
                        .background(SvGradients.primaryDiagonal)
                        .border(2.dp, Color.White.copy(alpha = 0.24f), shape)
                        .clickable(onClick = onCapture),
                    contentAlignment = Alignment.Center,
                ) {
                    SvIcon(SvIcons.add, "Capture", Modifier.size(28.dp), tint = Color.White)
                }
            }
            Row(
                modifier = Modifier.weight(1f),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                RIGHT_TABS.forEach { tab ->
                    BottomTabItem(
                        tab = tab,
                        selected = selectedRoute == tab.route,
                        modifier = Modifier.weight(1f),
                        onClick = { onSelect(tab.route) },
                    )
                }
            }
        }
    }
}

@Composable
private fun BottomTabItem(
    tab: Tab,
    selected: Boolean,
    modifier: Modifier = Modifier,
    onClick: () -> Unit,
) {
    val tint = if (selected) VioletBright else MaterialTheme.colorScheme.onSurfaceVariant
    val interaction = remember { MutableInteractionSource() }
    Column(
        modifier = modifier
            .clip(RoundedCornerShape(18.dp))
            .clickable(interactionSource = interaction, indication = null, onClick = onClick)
            .padding(vertical = 5.dp, horizontal = 2.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        Box(
            modifier = Modifier
                .clip(RoundedCornerShape(50))
                .background(if (selected) Violet.copy(alpha = 0.18f) else Color.Transparent)
                .padding(horizontal = 10.dp, vertical = 3.dp),
            contentAlignment = Alignment.Center,
        ) {
            SvIcon(tab.icon, tab.label, Modifier.size(22.dp), tint = tint)
        }
        val labelDensity = LocalDensity.current
        CompositionLocalProvider(
            LocalDensity provides Density(
                density = labelDensity.density,
                fontScale = labelDensity.fontScale.coerceAtMost(1.35f),
            ),
        ) {
            Text(
                tab.label,
                fontSize = 10.sp,
                fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium,
                color = tint,
                maxLines = 1,
                overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
                textAlign = androidx.compose.ui.text.style.TextAlign.Center,
            )
        }
    }
}

private fun encode(s: String): String = URLEncoder.encode(s, "UTF-8")
private fun decode(s: String): String = try { URLDecoder.decode(s, "UTF-8") } catch (_: Exception) { s }
