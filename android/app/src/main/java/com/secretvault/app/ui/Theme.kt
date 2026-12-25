package com.secretvault.app.ui

import android.content.Context
import android.database.ContentObserver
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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.secretvault.app.R

// Minimalist dark palette with a restrained violet accent. State colours stay
// muted and purposeful rather than neon; surfaces are flat with hairline borders.
val Violet = Color(0xFF8B7CF6)
val VioletBright = Color(0xFFC7BFFF)
val VioletDeep = Color(0xFF5B4BD6)
val VioletPink = Color(0xFFB794F6)
val Mint = Color(0xFF5BD6A2)
val Amber = Color(0xFFE8B15C)
val Rose = Color(0xFFF07A8A)
val Cyan = Color(0xFF63C5DA)
val Gold = Color(0xFFE8C36A)

val Ink = Color(0xFF0A0A0E)
val InkSurface = Color(0xFF101014)
val InkCard = Color(0xFF17171D)
val InkCardHigh = Color(0xFF1E1E26)
val InkOutline = Color(0xFF34343F)
val InkOutlineSoft = Color(0xFF23232C)
val InkText = Color(0xFFF4F2F8)
val InkMuted = Color(0xFF9B98A8)

// Muted icon accents used for folders, documents, projects and navigation.
val TileOrange = Color(0xFFE39A63)
val TileBlue = Color(0xFF6FA6E8)
val TileYellow = Color(0xFFDFC069)
val TileCyan = Color(0xFF63C5DA)
val TileMint = Color(0xFF5BD6A2)
val TilePurple = Color(0xFF9F8CF5)
val TilePink = Color(0xFFDD8BB5)
val TileIndigo = Color(0xFF838CE8)

object SvPalette {
    val folderTones = listOf(TileYellow, TileBlue, TileOrange, TileCyan, TileCyan, TileOrange, TileMint, TilePink, TileBlue, TilePurple, TileYellow)
    val allTones = listOf(TilePurple, TileBlue, TileCyan, TileMint, TileYellow, TileOrange, TilePink, TileIndigo)
}

private val DarkColors = darkColorScheme(
    primary = Violet,
    onPrimary = Color(0xFF0D0B17),
    primaryContainer = Color(0xFF262040),
    onPrimaryContainer = VioletBright,
    secondary = VioletPink,
    onSecondary = Color(0xFF17111F),
    secondaryContainer = Color(0xFF242033),
    onSecondaryContainer = Color(0xFFEAE4F5),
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
    onError = Color(0xFF22090D),
    surfaceContainer = InkCard,
    surfaceContainerHigh = InkCardHigh,
    surfaceContainerLow = InkSurface,
    surfaceContainerLowest = Ink,
)

private val LightColors = lightColorScheme(
    primary = Color(0xFF6250D9),
    onPrimary = Color.White,
    primaryContainer = Color(0xFFECE8FB),
    onPrimaryContainer = Color(0xFF241A5C),
    secondary = Color(0xFF7A5FBF),
    onSecondary = Color.White,
    secondaryContainer = Color(0xFFF0ECF8),
    onSecondaryContainer = Color(0xFF241A5C),
    tertiary = Color(0xFF2E7F92),
    background = Color(0xFFF6F5FA),
    onBackground = Color(0xFF15131D),
    surface = Color(0xFFFFFFFF),
    onSurface = Color(0xFF15131D),
    surfaceVariant = Color(0xFFFFFFFF),
    onSurfaceVariant = Color(0xFF656170),
    outline = Color(0xFFD9D6E2),
    outlineVariant = Color(0xFFE8E6EF),
    error = Color(0xFFB83A4C),
    onError = Color.White,
    surfaceContainer = Color(0xFFFFFFFF),
    surfaceContainerHigh = Color(0xFFF1EFF7),
    surfaceContainerLow = Color(0xFFFAF9FD),
    surfaceContainerLowest = Color.White,
)

enum class ThemeMode { SYSTEM, DARK, LIGHT }

data class AppSettings(
    val themeMode: ThemeMode = ThemeMode.DARK,
    val hapticsEnabled: Boolean = true,
    val largeText: Boolean = false,
    val reduceMotion: Boolean = false,
    val privacyMode: Boolean = true,
)

val LocalAppSettings = staticCompositionLocalOf { AppSettings() }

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
    val tile = 12.dp
    val control = 14.dp
    val card = 16.dp
    val pane = 20.dp
    val sheet = 24.dp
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
    extraSmall = RoundedCornerShape(8.dp),
    small = RoundedCornerShape(10.dp),
    medium = RoundedCornerShape(14.dp),
    large = RoundedCornerShape(16.dp),
    extraLarge = RoundedCornerShape(22.dp),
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
fun SecretVaultTheme(settings: AppSettings, content: @Composable () -> Unit) {
    val systemReducedMotion = rememberSystemReducedMotion()
    val dark = when (settings.themeMode) {
        ThemeMode.DARK -> true
        ThemeMode.LIGHT -> false
        ThemeMode.SYSTEM -> isSystemInDarkTheme()
    }
    CompositionLocalProvider(
        LocalAppSettings provides settings,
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
