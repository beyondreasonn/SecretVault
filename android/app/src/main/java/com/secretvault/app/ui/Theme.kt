package com.secretvault.app.ui

import android.content.Context
import android.database.ContentObserver
import android.media.SoundPool
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Shapes
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.secretvault.app.R
import java.util.concurrent.ConcurrentHashMap

// Cosmic violet palette derived from the 17-screen visual reference. Violet is
// the brand and action colour; mint / amber / rose / cyan carry state meaning.
val Violet = Color(0xFF8B5CF6)
val VioletBright = Color(0xFFC4A7FF)
val VioletDeep = Color(0xFF5B2BD9)
val VioletPink = Color(0xFFC084FC)
val Mint = Color(0xFF4ADEA0)
val Amber = Color(0xFFF7B955)
val Rose = Color(0xFFFB7185)
val Cyan = Color(0xFF5AD8F5)
val Gold = Color(0xFFF8C45B)

val Ink = Color(0xFF07050E)
val InkSurface = Color(0xFF0D091A)
val InkCard = Color(0xFF151026)
val InkCardHigh = Color(0xFF1D1536)
val InkOutline = Color(0xFF3C2A66)
val InkOutlineSoft = Color(0xFF281D47)
val InkText = Color(0xFFF7F3FF)
val InkMuted = Color(0xFFA79BC7)

// Colourful rounded icon tiles used for folders, documents, projects and nav.
val TileOrange = Color(0xFFFF9F5A)
val TileBlue = Color(0xFF4EA8FF)
val TileYellow = Color(0xFFFFD166)
val TileCyan = Color(0xFF38D6E8)
val TileMint = Color(0xFF4ADEA0)
val TilePurple = Color(0xFFA66BFF)
val TilePink = Color(0xFFF472B6)
val TileIndigo = Color(0xFF7C83FF)

object SvPalette {
    val folderTones = listOf(TileYellow, TileBlue, TileOrange, TileCyan, TileCyan, TileOrange, TileMint, TilePink, TileBlue, TilePurple, TileYellow)
    val allTones = listOf(TilePurple, TileBlue, TileCyan, TileMint, TileYellow, TileOrange, TilePink, TileIndigo)
}

object SvGradients {
    val primary = listOf(Color(0xFFA66BFF), Color(0xFF6D3DF5))
    val primaryBrush = Brush.horizontalGradient(primary)
    val primaryDiagonal = Brush.linearGradient(listOf(Color(0xFFB27CFF), Color(0xFF6D3DF5)))
    val pinkViolet = Brush.horizontalGradient(listOf(Color(0xFFD08CFF), Color(0xFFA66BFF)))
    val card = Brush.linearGradient(listOf(Color(0xFF1B1334), Color(0xFF110B21)))
    val hero = Brush.linearGradient(listOf(Color(0xFF2A1B55), Color(0xFF160F2C)))
    val mint = Brush.horizontalGradient(listOf(Color(0xFF56E3A8), Color(0xFF2FBF87)))
    val cyan = Brush.horizontalGradient(listOf(Color(0xFF6FE4FA), Color(0xFF3BA8F5)))
    val amber = Brush.horizontalGradient(listOf(Color(0xFFFFCC6B), Color(0xFFF59E42)))
    val rose = Brush.horizontalGradient(listOf(Color(0xFFFF8AA0), Color(0xFFEF5A78)))
    val darkBlue = Brush.linearGradient(listOf(Color(0xFF182448), Color(0xFF0F1830)))
}

private val DarkColors = darkColorScheme(
    primary = Violet,
    onPrimary = Color.White,
    primaryContainer = Color(0xFF2A1D52),
    onPrimaryContainer = VioletBright,
    secondary = VioletPink,
    onSecondary = Color(0xFF1B102F),
    secondaryContainer = Color(0xFF281A48),
    onSecondaryContainer = Color(0xFFEEE4FF),
    tertiary = Cyan,
    background = Ink,
    onBackground = InkText,
    surface = InkSurface,
    onSurface = InkText,
    surfaceVariant = InkCard,
    onSurfaceVariant = InkMuted,
    outline = InkOutline,
    outlineVariant = InkOutlineSoft,
    error = Rose,
    onError = Color(0xFF260A11),
    surfaceContainer = InkCard,
    surfaceContainerHigh = InkCardHigh,
    surfaceContainerLow = InkSurface,
    surfaceContainerLowest = Ink,
)

private val LightColors = lightColorScheme(
    primary = Color(0xFF6A43E8),
    onPrimary = Color.White,
    primaryContainer = Color(0xFFEDE5FF),
    onPrimaryContainer = Color(0xFF2B1467),
    secondary = Color(0xFF8B4FE8),
    onSecondary = Color.White,
    secondaryContainer = Color(0xFFF3EAFE),
    onSecondaryContainer = Color(0xFF2B1467),
    tertiary = Color(0xFF147C93),
    background = Color(0xFFF7F4FD),
    onBackground = Color(0xFF1A132B),
    surface = Color(0xFFFFFFFF),
    onSurface = Color(0xFF1A132B),
    surfaceVariant = Color(0xFFFFFFFF),
    onSurfaceVariant = Color(0xFF675C7D),
    outline = Color(0xFFD9D0EA),
    outlineVariant = Color(0xFFEAE3F5),
    error = Color(0xFFC22D4A),
    onError = Color.White,
    surfaceContainer = Color(0xFFFFFFFF),
    surfaceContainerHigh = Color(0xFFF2EDFA),
    surfaceContainerLow = Color(0xFFFBF9FE),
    surfaceContainerLowest = Color.White,
)

enum class ThemeMode { SYSTEM, DARK, LIGHT }

data class AppSettings(
    val themeMode: ThemeMode = ThemeMode.DARK,
    val soundsEnabled: Boolean = true,
    val hapticsEnabled: Boolean = true,
    val largeText: Boolean = false,
    val reduceMotion: Boolean = false,
)

val LocalAppSettings = staticCompositionLocalOf { AppSettings() }
val LocalSound = staticCompositionLocalOf<SoundCues?> { null }

/** Spacing scale used by the SecretVault design system (4dp base grid). */
object SvSpacing {
    val xxs = 2.dp
    val xs = 4.dp
    val sm = 8.dp
    val md = 12.dp
    val lg = 16.dp
    val xl = 20.dp
    val xxl = 28.dp
}

/** Corner radii: rounded reference cards, rows and fully rounded pills. */
object SvRadius {
    val chip = 50.dp
    val tile = 15.dp
    val control = 18.dp
    val card = 22.dp
    val pane = 26.dp
    val sheet = 30.dp
}

/** Semantic palette roles, documented in docs/DESIGN_SYSTEM.md. */
object SvDesign {
    val accent = Violet
    val accentStrong = VioletBright
    val accentMuted = VioletDeep
    val surface = InkSurface
    val card = InkCard
    val cardHigh = InkCardHigh
    val outline = InkOutline
    val success = Mint
    val warning = Amber
    val danger = Rose
    val info = Cyan
    val bodyMuted = InkMuted
}

/**
 * App-scoped sound cue player. A single SoundPool is reused for the whole
 * process instead of being allocated on each interaction.
 */
class SoundCues private constructor(context: Context) {
    private val pool: SoundPool = SoundPool.Builder().setMaxStreams(2).build()
    private val appContext = context.applicationContext
    private val loaded = ConcurrentHashMap<String, Int>()

    private fun id(kind: String): Int = loaded.getOrPut(kind) {
        val res = when (kind) {
            "save" -> R.raw.save
            "unlock" -> R.raw.unlock
            "error" -> R.raw.error
            else -> R.raw.tap
        }
        try {
            pool.load(appContext, res, 1)
        } catch (_: Exception) {
            -1
        }
    }

    fun play(kind: String) {
        try {
            val soundId = id(kind)
            if (soundId >= 0) pool.play(soundId, 0.28f, 0.28f, 1, 0, 1f)
        } catch (_: Exception) {
            // Sound cues are best-effort and must never break an interaction.
        }
    }

    companion object {
        @Volatile
        private var instance: SoundCues? = null

        fun get(context: Context): SoundCues =
            instance ?: synchronized(this) {
                instance ?: SoundCues(context).also { instance = it }
            }
    }
}

val Outfit = FontFamily(
    Font(R.font.outfit_regular, FontWeight.Normal),
    Font(R.font.outfit_medium, FontWeight.Medium),
    Font(R.font.outfit_semibold, FontWeight.SemiBold),
    Font(R.font.outfit_bold, FontWeight.Bold),
    Font(R.font.outfit_extrabold, FontWeight.ExtraBold),
)

private val SvTypography = Typography(
    displayLarge = TextStyle(
        fontFamily = Outfit,
        fontWeight = FontWeight.ExtraBold,
        fontSize = 38.sp,
        lineHeight = 44.sp,
        letterSpacing = (-0.5).sp,
    ),
    displaySmall = TextStyle(
        fontFamily = Outfit,
        fontWeight = FontWeight.Bold,
        fontSize = 32.sp,
        lineHeight = 38.sp,
        letterSpacing = (-0.4).sp,
    ),
    headlineMedium = TextStyle(
        fontFamily = Outfit,
        fontWeight = FontWeight.Bold,
        fontSize = 26.sp,
        lineHeight = 32.sp,
        letterSpacing = (-0.3).sp,
    ),
    headlineSmall = TextStyle(
        fontFamily = Outfit,
        fontWeight = FontWeight.Bold,
        fontSize = 22.sp,
        lineHeight = 28.sp,
        letterSpacing = (-0.2).sp,
    ),
    titleLarge = TextStyle(
        fontFamily = Outfit,
        fontWeight = FontWeight.SemiBold,
        fontSize = 19.sp,
        lineHeight = 25.sp,
    ),
    titleMedium = TextStyle(
        fontFamily = Outfit,
        fontWeight = FontWeight.SemiBold,
        fontSize = 16.sp,
        lineHeight = 22.sp,
    ),
    titleSmall = TextStyle(
        fontFamily = Outfit,
        fontWeight = FontWeight.SemiBold,
        fontSize = 14.sp,
        lineHeight = 19.sp,
    ),
    bodyLarge = TextStyle(
        fontFamily = Outfit,
        fontWeight = FontWeight.Normal,
        fontSize = 15.sp,
        lineHeight = 23.sp,
    ),
    bodyMedium = TextStyle(
        fontFamily = Outfit,
        fontWeight = FontWeight.Normal,
        fontSize = 13.5.sp,
        lineHeight = 20.sp,
    ),
    bodySmall = TextStyle(
        fontFamily = Outfit,
        fontWeight = FontWeight.Normal,
        fontSize = 12.sp,
        lineHeight = 18.sp,
    ),
    labelLarge = TextStyle(
        fontFamily = Outfit,
        fontWeight = FontWeight.SemiBold,
        fontSize = 14.sp,
        lineHeight = 19.sp,
        letterSpacing = 0.1.sp,
    ),
    labelMedium = TextStyle(
        fontFamily = Outfit,
        fontWeight = FontWeight.Medium,
        fontSize = 11.5.sp,
        lineHeight = 16.sp,
        letterSpacing = 0.2.sp,
    ),
    labelSmall = TextStyle(
        fontFamily = Outfit,
        fontWeight = FontWeight.Medium,
        fontSize = 10.5.sp,
        lineHeight = 14.sp,
        letterSpacing = 0.25.sp,
    ),
)

private val SvShapes = Shapes(
    extraSmall = RoundedCornerShape(10.dp),
    small = RoundedCornerShape(14.dp),
    medium = RoundedCornerShape(18.dp),
    large = RoundedCornerShape(22.dp),
    extraLarge = RoundedCornerShape(28.dp),
)

@Composable
private fun rememberSystemReducedMotion(): Boolean {
    val context = LocalContext.current
    val resolver = context.contentResolver
    fun readScale(): Boolean = try {
        Settings.Global.getFloat(resolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f) == 0f
    } catch (_: Exception) {
        false
    }
    var reduced by remember { mutableStateOf(readScale()) }
    DisposableEffect(resolver) {
        val observer = object : ContentObserver(Handler(Looper.getMainLooper())) {
            override fun onChange(selfChange: Boolean) {
                reduced = readScale()
            }
        }
        try {
            resolver.registerContentObserver(
                Settings.Global.getUriFor(Settings.Global.ANIMATOR_DURATION_SCALE),
                false,
                observer,
            )
        } catch (_: Exception) {
        }
        onDispose {
            try {
                resolver.unregisterContentObserver(observer)
            } catch (_: Exception) {
            }
        }
    }
    return reduced
}

@Composable
fun SecretVaultTheme(settings: AppSettings, sound: SoundCues?, content: @Composable () -> Unit) {
    val systemReducedMotion = rememberSystemReducedMotion()
    val dark = when (settings.themeMode) {
        ThemeMode.DARK -> true
        ThemeMode.LIGHT -> false
        ThemeMode.SYSTEM -> isSystemInDarkTheme()
    }
    CompositionLocalProvider(
        LocalAppSettings provides settings,
        LocalSound provides sound,
        LocalReducedMotion provides (settings.reduceMotion || systemReducedMotion),
    ) {
        MaterialTheme(
            colorScheme = if (dark) DarkColors else LightColors,
            typography = SvTypography,
            shapes = SvShapes,
            content = content,
        )
    }
}
