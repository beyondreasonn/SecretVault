package com.secretvault.app

import android.content.Intent
import android.net.Uri
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Home
import androidx.compose.material.icons.filled.Lock
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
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
import com.secretvault.app.ui.McpScreen
import com.secretvault.app.ui.MemoriesScreen
import com.secretvault.app.ui.MemoryDetailScreen
import com.secretvault.app.ui.OnboardingScreen
import com.secretvault.app.ui.PermissionsScreen
import com.secretvault.app.ui.ProjectDetailScreen
import com.secretvault.app.ui.ProjectsScreen
import com.secretvault.app.ui.ReviewScreen
import com.secretvault.app.ui.SearchScreen
import com.secretvault.app.ui.SecretVaultTheme
import com.secretvault.app.ui.SecurityScreen
import com.secretvault.app.ui.SoundCues
import com.secretvault.app.ui.StorageScreen
import com.secretvault.app.ui.SynchronizationScreen
import com.secretvault.app.ui.loadSettings
import kotlinx.coroutines.launch
import java.net.URLDecoder
import java.net.URLEncoder

class MainActivity : ComponentActivity() {
    private var pendingText by mutableStateOf<String?>(null)
    private var pendingStream by mutableStateOf<Uri?>(null)
    private var pendingRoute by mutableStateOf<String?>(null)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        handleIntent(intent)
        setContent { SecretVaultApp() }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleIntent(intent)
    }

    private fun handleIntent(intent: Intent?) {
        if (intent == null) return
        intent.getStringExtra("open_route")?.takeIf { it.isNotBlank() }?.let { pendingRoute = it }
        when (intent.action) {
            Intent.ACTION_SEND -> {
                val text = intent.getStringExtra(Intent.EXTRA_TEXT)
                val stream = intent.getParcelableExtra<Uri>(Intent.EXTRA_STREAM) ?: intent.data
                val mime = intent.type
                if (stream != null && mime != null && !mime.startsWith("text/plain")) {
                    pendingStream = stream
                } else if (!text.isNullOrBlank()) {
                    pendingText = text
                }
            }
            Intent.ACTION_VIEW -> {
                val data = intent.data
                if (data != null && intent.type?.startsWith("text/plain") == true) {
                    try {
                        contentResolver.openInputStream(data)?.bufferedReader()?.use { reader ->
                            pendingText = reader.readText().take(200_000)
                        }
                    } catch (_: Exception) {
                    }
                }
            }
        }
    }

    @Composable
    private fun SecretVaultApp() {
        val context = LocalContext.current
        val repo = remember { VaultRepository(context) }
        val sound = remember { SoundCues.get(context) }
        var settings by remember { mutableStateOf(loadSettings(context)) }
        var unlocked by remember { mutableStateOf(false) }
        val snackbar = remember { SnackbarHostState() }

        val density = LocalDensity.current
        CompositionLocalProvider(
            LocalDensity provides Density(density.density, fontScale = if (settings.largeText) 1.22f else density.fontScale),
        ) {
            SecretVaultTheme(settings, sound) {
                Box(modifier = Modifier.fillMaxSize()) {
                    if (!unlocked) {
                        OnboardingScreen(repo, onUnlocked = { unlocked = true })
                    } else {
                        MainNavigation(
                            repo = repo,
                            settings = settings,
                            onSettingsChange = { settings = it },
                            onLock = { unlocked = false },
                            onWiped = { unlocked = false },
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
}

private data class Tab(val route: String, val label: String, val icon: ImageVector)

private val TABS = listOf(
    Tab("dashboard", "Home", Icons.Default.Home),
    Tab("vault", "Vault", Icons.Default.Lock),
    Tab("capture", "Capture", Icons.Default.Add),
    Tab("search", "Search", Icons.Default.Search),
    Tab("account", "Account", Icons.Default.Settings),
)

private const val TAB_ROUTES = "dashboard,vault,capture,search,account"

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
    val route = backStack?.destination?.route ?: "dashboard"
    val baseRoute = route.substringBefore("?").substringBefore("/")
    val showTabs = baseRoute in TAB_ROUTES.split(",")
    val scope = rememberCoroutineScope()
    val context = LocalContext.current

    LaunchedEffect(pendingText) {
        if (!pendingText.isNullOrBlank()) {
            nav.navigate("capture?text=${encode(pendingText)}")
            onPendingConsumed()
        }
    }
    LaunchedEffect(pendingStream) {
        val uri = pendingStream ?: return@LaunchedEffect
        try {
            val res = repo.importUri(uri, null)
            snackbar.showSnackbar("Imported ${res.str("title")}")
            nav.navigate("memory/${res.str("id")}")
        } catch (e: Exception) {
            snackbar.showSnackbar("Import failed: ${e.message ?: "unknown error"}")
        } finally {
            onPendingConsumed()
        }
    }
    LaunchedEffect(pendingRoute) {
        val target = pendingRoute ?: return@LaunchedEffect
        if (target in setOf("mcp", "clients", "permissions", "sync", "security", "storage", "account", "vault", "documents", "projects")) {
            nav.navigate(target)
        }
        onPendingConsumed()
    }

    Scaffold(
        containerColor = Color.Transparent,
        snackbarHost = { SnackbarHost(snackbar) },
        bottomBar = {
            if (showTabs) {
                NavigationBar(containerColor = MaterialTheme.colorScheme.surface, tonalElevation = 0.dp) {
                    TABS.forEach { tab ->
                        NavigationBarItem(
                            selected = baseRoute == tab.route,
                            onClick = {
                                if (baseRoute != tab.route) {
                                    nav.navigate(tab.route) {
                                        popUpTo("dashboard") { saveState = true }
                                        launchSingleTop = true
                                        restoreState = true
                                    }
                                }
                            },
                            icon = { Icon(tab.icon, contentDescription = tab.label) },
                            label = { Text(tab.label, fontSize = 11.sp, fontWeight = FontWeight.Medium) },
                        )
                    }
                }
            }
        },
    ) { padding ->
        NavHost(
            navController = nav,
            startDestination = "dashboard",
            modifier = Modifier.fillMaxSize().padding(padding),
        ) {
            composable("dashboard") {
                DashboardScreen(
                    repo = repo,
                    onLock = onLock,
                    onOpenMemory = { nav.navigate("memory/$it") },
                    onGoCapture = { nav.navigate("capture") },
                    onGoSearch = { nav.navigate("search") },
                    onGoProjects = { nav.navigate("projects") },
                    onGoReview = { nav.navigate("review") },
                    onGoMcp = { nav.navigate("mcp") },
                    onGoGraph = { nav.navigate("graph") },
                    onOpenProject = { nav.navigate("project/$it") },
                )
            }
            composable("vault") {
                KnowledgeVaultScreen(
                    repo = repo,
                    onOpenFolder = { folder ->
                        nav.navigate("memories?folder=${encode(folder.orEmpty())}")
                    },
                    onGoGraph = { nav.navigate("graph") },
                    onOpenDocuments = { nav.navigate("documents") },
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
                    onSaved = { id -> nav.navigate("memory/$id") },
                    onBack = { if (!nav.popBackStack()) nav.navigate("dashboard") },
                )
            }
            composable("search") {
                SearchScreen(repo, onOpenMemory = { nav.navigate("memory/$it") })
            }
            composable(
                "memories?folder={folder}",
                arguments = listOf(navArgument("folder") { type = NavType.StringType; defaultValue = "" }),
            ) { entry ->
                val folder = entry.arguments?.getString("folder").orEmpty().let { if (it.isBlank()) "" else decode(it) }
                MemoriesScreen(
                    repo = repo,
                    onOpenMemory = { nav.navigate("memory/$it") },
                    onGoCapture = { nav.navigate("capture") },
                    initialFolder = folder,
                )
            }
            composable("memory/{id}") { entry ->
                val id = entry.arguments?.getString("id") ?: ""
                MemoryDetailScreen(
                    repo = repo,
                    memoryId = id,
                    onBack = { nav.popBackStack() },
                    onDeleted = { nav.popBackStack() },
                )
            }
            composable("projects") {
                ProjectsScreen(repo, onOpenProject = { nav.navigate("project/$it") })
            }
            composable("project/{id}") { entry ->
                val id = entry.arguments?.getString("id") ?: ""
                ProjectDetailScreen(
                    repo = repo,
                    projectId = id,
                    onBack = { nav.popBackStack() },
                    onOpenMemory = { nav.navigate("memory/$it") },
                    onOpenGraph = { nav.navigate("graph?id=$it") },
                )
            }
            composable(
                "graph?id={id}",
                arguments = listOf(navArgument("id") { type = NavType.StringType; defaultValue = "" }),
            ) { entry ->
                GraphScreen(
                    repo = repo,
                    projectId = entry.arguments?.getString("id")?.takeIf { it.isNotBlank() },
                    onBack = { nav.popBackStack() },
                    onOpenMemory = { nav.navigate("memory/$it") },
                )
            }
            composable("documents") {
                DocumentViewerScreen(
                    repo = repo,
                    memoryId = null,
                    onBack = { if (!nav.popBackStack()) nav.navigate("vault") },
                    onOpenDocument = { nav.navigate("document/$it") },
                    onOpenMemory = { nav.navigate("memory/$it") },
                )
            }
            composable("document/{id}") { entry ->
                val id = entry.arguments?.getString("id") ?: ""
                DocumentViewerScreen(
                    repo = repo,
                    memoryId = id,
                    onBack = { nav.popBackStack() },
                    onOpenDocument = { nav.navigate("document/$it") },
                    onOpenMemory = { nav.navigate("memory/$it") },
                )
            }
            composable("mcp") {
                McpScreen(
                    repo = repo,
                    onOpenClients = { nav.navigate("clients") },
                    onOpenPermissions = { nav.navigate("permissions") },
                )
            }
            composable("clients") {
                ConnectedClientsScreen(
                    repo = repo,
                    onBack = { nav.popBackStack() },
                    onOpenPermissions = { nav.navigate("permissions") },
                )
            }
            composable("permissions") {
                PermissionsScreen(
                    repo = repo,
                    onBack = { nav.popBackStack() },
                    onOpenClients = { nav.navigate("clients") },
                )
            }
            composable("sync") {
                SynchronizationScreen(
                    repo = repo,
                    onBack = { if (!nav.popBackStack()) nav.navigate("account") },
                    onOpenBrowser = { nav.navigate("vault") },
                    onOpenBackup = { nav.navigate("backup") },
                )
            }
            composable("backup") {
                BackupScreen(repo, onBack = { nav.popBackStack() })
            }
            composable("security") {
                SecurityScreen(
                    repo = repo,
                    onBack = { nav.popBackStack() },
                    onWiped = { onWiped() },
                )
            }
            composable("storage") {
                StorageScreen(
                    repo = repo,
                    onBack = { nav.popBackStack() },
                    onOpenBackup = { nav.navigate("backup") },
                )
            }
            composable("account") {
                AccountSettingsScreen(
                    repo = repo,
                    settings = settings,
                    onSettingsChange = onSettingsChange,
                    onLock = onLock,
                    onOpenSecurity = { nav.navigate("security") },
                    onOpenStorage = { nav.navigate("storage") },
                    onOpenSync = { nav.navigate("sync") },
                    onOpenAbout = { nav.navigate("about") },
                )
            }
            composable("about") {
                AboutScreen(repo, onBack = { nav.popBackStack() })
            }
            composable("review") {
                ReviewScreen(repo, onBack = { nav.popBackStack() }, onOpenMemory = { nav.navigate("memory/$it") })
            }
        }
    }
}

private fun encode(s: String): String = URLEncoder.encode(s, "UTF-8")
private fun decode(s: String): String = try { URLDecoder.decode(s, "UTF-8") } catch (_: Exception) { s }
