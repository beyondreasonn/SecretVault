package com.secretvault.app.ui

import android.content.Context
import android.media.SoundPool
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Shapes
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import android.provider.Settings
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.secretvault.app.R
import java.util.concurrent.ConcurrentHashMap

// Muted semantic accents. Violet is the restrained brand accent; the greens,
// ambers and rose are only used for state meaning, never as decoration.
val Violet = Color(0xFF8A70F5)
val VioletBright = Color(0xFFB1A2FF)
val VioletDeep = Color(0xFF6A4FE0)
val Mint = Color(0xFF66C89A)
val Amber = Color(0xFFD9AE66)
val Rose = Color(0xFFE27D90)
val Cyan = Color(0xFF6FB5D4)

val Ink = Color(0xFF08080A)
val InkSurface = Color(0xFF0F0F13)
val InkCard = Color(0xFF15151B)
val InkCardHigh = Color(0xFF1B1B23)
val InkOutline = Color(0xFF2B2B35)
val InkOutlineSoft = Color(0xFF202027)

private val DarkColors = darkColorScheme(
    primary = Violet,
    onPrimary = Color(0xFF100C24),
    primaryContainer = Color(0xFF241D45),
    onPrimaryContainer = VioletBright,
    secondary = VioletBright,
    onSecondary = Color(0xFF141021),
    secondaryContainer = Color(0xFF211A3B),
    onSecondaryContainer = Color(0xFFE2DBFF),
    tertiary = Cyan,
    background = Ink,
    onBackground = Color(0xFFF1EFF6),
    surface = InkSurface,
    onSurface = Color(0xFFF1EFF6),
    surfaceVariant = InkCard,
    onSurfaceVariant = Color(0xFFA6A2B2),
    outline = InkOutline,
    outlineVariant = InkOutlineSoft,
    error = Rose,
    onError = Color(0xFF1B0D11),
    surfaceContainer = InkCard,
    surfaceContainerHigh = InkCardHigh,
    surfaceContainerLow = InkSurface,
    surfaceContainerLowest = Ink,
)

private val LightColors = lightColorScheme(
    primary = Color(0xFF5B43C9),
    onPrimary = Color.White,
    primaryContainer = Color(0xFFEAE4FF),
    onPrimaryContainer = Color(0xFF24115F),
    secondary = Color(0xFF5B43C9),
    onSecondary = Color.White,
    secondaryContainer = Color(0xFFF0ECFB),
    onSecondaryContainer = Color(0xFF24115F),
    tertiary = Color(0xFF266C86),
    background = Color(0xFFF7F6F9),
    onBackground = Color(0xFF17151D),
    surface = Color(0xFFFFFFFF),
    onSurface = Color(0xFF17151D),
    surfaceVariant = Color(0xFFFFFFFF),
    onSurfaceVariant = Color(0xFF625C70),
    outline = Color(0xFFD8D4E0),
    outlineVariant = Color(0xFFE8E5EE),
    error = Color(0xFFB8324B),
    onError = Color.White,
    surfaceContainer = Color(0xFFFFFFFF),
    surfaceContainerHigh = Color(0xFFF1EFF5),
    surfaceContainerLow = Color(0xFFFAF9FC),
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
    val xl = 24.dp
    val xxl = 32.dp
}

/** Corner radii: compact, technical, never pill-shaped for large cards. */
object SvRadius {
    val chip = 8.dp
    val control = 10.dp
    val card = 14.dp
    val pane = 16.dp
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
    val bodyMuted = Color(0xFFA6A2B2)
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

private val SvTypography = Typography(
    displaySmall = TextStyle(
        fontFamily = FontFamily.SansSerif,
        fontWeight = FontWeight.SemiBold,
        fontSize = 28.sp,
        lineHeight = 34.sp,
        letterSpacing = (-0.2).sp,
    ),
    headlineMedium = TextStyle(
        fontFamily = FontFamily.SansSerif,
        fontWeight = FontWeight.SemiBold,
        fontSize = 22.sp,
        lineHeight = 28.sp,
        letterSpacing = (-0.1).sp,
    ),
    headlineSmall = TextStyle(
        fontFamily = FontFamily.SansSerif,
        fontWeight = FontWeight.SemiBold,
        fontSize = 19.sp,
        lineHeight = 25.sp,
    ),
    titleLarge = TextStyle(
        fontFamily = FontFamily.SansSerif,
        fontWeight = FontWeight.SemiBold,
        fontSize = 17.sp,
        lineHeight = 23.sp,
    ),
    titleMedium = TextStyle(
        fontFamily = FontFamily.SansSerif,
        fontWeight = FontWeight.SemiBold,
        fontSize = 15.sp,
        lineHeight = 20.sp,
    ),
    bodyLarge = TextStyle(
        fontFamily = FontFamily.SansSerif,
        fontWeight = FontWeight.Normal,
        fontSize = 15.sp,
        lineHeight = 22.sp,
    ),
    bodyMedium = TextStyle(
        fontFamily = FontFamily.SansSerif,
        fontWeight = FontWeight.Normal,
        fontSize = 13.sp,
        lineHeight = 19.sp,
    ),
    bodySmall = TextStyle(
        fontFamily = FontFamily.SansSerif,
        fontWeight = FontWeight.Normal,
        fontSize = 12.sp,
        lineHeight = 17.sp,
    ),
    labelLarge = TextStyle(
        fontFamily = FontFamily.SansSerif,
        fontWeight = FontWeight.SemiBold,
        fontSize = 14.sp,
        lineHeight = 19.sp,
    ),
    labelMedium = TextStyle(
        fontFamily = FontFamily.SansSerif,
        fontWeight = FontWeight.Medium,
        fontSize = 11.sp,
        lineHeight = 15.sp,
    ),
)

private val SvShapes = Shapes(
    extraSmall = RoundedCornerShape(6.dp),
    small = RoundedCornerShape(8.dp),
    medium = RoundedCornerShape(12.dp),
    large = RoundedCornerShape(16.dp),
    extraLarge = RoundedCornerShape(20.dp),
)

@Composable
fun SecretVaultTheme(settings: AppSettings, sound: SoundCues?, content: @Composable () -> Unit) {
    val context = androidx.compose.ui.platform.LocalContext.current
    val systemReducedMotion = remember {
        try {
            Settings.Global.getFloat(context.contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f) == 0f
        } catch (_: Exception) {
            false
        }
    }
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
