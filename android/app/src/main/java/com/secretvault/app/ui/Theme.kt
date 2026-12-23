package com.secretvault.app.ui

import android.content.Context
import android.media.AudioManager
import android.media.SoundPool
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp
import com.secretvault.app.R

val Violet = Color(0xFF8B5CF6)
val VioletBright = Color(0xFFA78BFA)
val VioletDeep = Color(0xFF6D28D9)
val Ink = Color(0xFF07060B)
val InkSurface = Color(0xFF12101B)
val InkCard = Color(0xFF181526)
val InkOutline = Color(0xFF2A2440)
val Mint = Color(0xFF34D399)
val Amber = Color(0xFFFBBF24)
val Rose = Color(0xFFFB7185)
val Cyan = Color(0xFF22D3EE)

private val DarkColors = darkColorScheme(
    primary = Violet,
    onPrimary = Color.White,
    primaryContainer = Color(0xFF2B1B52),
    onPrimaryContainer = VioletBright,
    secondary = VioletBright,
    onSecondary = Ink,
    secondaryContainer = Color(0xFF241A3D),
    onSecondaryContainer = Color(0xFFE9DDFF),
    tertiary = Cyan,
    background = Ink,
    onBackground = Color(0xFFF3F0FF),
    surface = InkSurface,
    onSurface = Color(0xFFF3F0FF),
    surfaceVariant = InkCard,
    onSurfaceVariant = Color(0xFFB9B0D6),
    outline = InkOutline,
    outlineVariant = Color(0xFF221D35),
    error = Rose,
    onError = Ink,
    surfaceContainer = InkCard,
    surfaceContainerHigh = Color(0xFF1F1A30),
    surfaceContainerLow = InkSurface,
)

private val LightColors = lightColorScheme(
    primary = VioletDeep,
    onPrimary = Color.White,
    primaryContainer = Color(0xFFEDE4FF),
    onPrimaryContainer = Color(0xFF2E1065),
    secondary = Color(0xFF5B21B6),
    onSecondary = Color.White,
    secondaryContainer = Color(0xFFF1E9FF),
    onSecondaryContainer = Color(0xFF2E1065),
    tertiary = Color(0xFF0E7490),
    background = Color(0xFFFAF8FF),
    onBackground = Color(0xFF17131F),
    surface = Color.White,
    onSurface = Color(0xFF17131F),
    surfaceVariant = Color(0xFFF2EEFA),
    onSurfaceVariant = Color(0xFF544B6B),
    outline = Color(0xFFD6CCEB),
    outlineVariant = Color(0xFFE7E0F3),
    error = Color(0xFFBE123C),
    onError = Color.White,
    surfaceContainer = Color(0xFFF6F2FD),
    surfaceContainerHigh = Color(0xFFF1EBFB),
    surfaceContainerLow = Color(0xFFFCFAFF),
)

enum class ThemeMode { SYSTEM, DARK, LIGHT }

data class AppSettings(
    val themeMode: ThemeMode = ThemeMode.DARK,
    val soundsEnabled: Boolean = true,
    val hapticsEnabled: Boolean = true,
    val largeText: Boolean = false,
)

val LocalAppSettings = staticCompositionLocalOf { AppSettings() }
val LocalSound = staticCompositionLocalOf<SoundCues?> { null }

class SoundCues(context: Context) {
    private val pool: SoundPool = SoundPool.Builder().setMaxStreams(2).build()
    private val tap = pool.load(context, R.raw.tap, 1)
    private val save = pool.load(context, R.raw.save, 1)
    private val unlock = pool.load(context, R.raw.unlock, 1)
    private val error = pool.load(context, R.raw.error, 1)

    fun play(kind: String) {
        val id = when (kind) {
            "save" -> save
            "unlock" -> unlock
            "error" -> error
            else -> tap
        }
        try {
            pool.play(id, 0.35f, 0.35f, 1, 0, 1f)
        } catch (_: Exception) {
        }
    }
}

private val SvTypography = Typography(
    displaySmall = TextStyle(fontFamily = FontFamily.SansSerif, fontWeight = FontWeight.Bold, fontSize = 30.sp, lineHeight = 36.sp),
    headlineMedium = TextStyle(fontFamily = FontFamily.SansSerif, fontWeight = FontWeight.Bold, fontSize = 24.sp, lineHeight = 30.sp),
    headlineSmall = TextStyle(fontFamily = FontFamily.SansSerif, fontWeight = FontWeight.SemiBold, fontSize = 20.sp, lineHeight = 26.sp),
    titleLarge = TextStyle(fontFamily = FontFamily.SansSerif, fontWeight = FontWeight.SemiBold, fontSize = 18.sp, lineHeight = 24.sp),
    titleMedium = TextStyle(fontFamily = FontFamily.SansSerif, fontWeight = FontWeight.SemiBold, fontSize = 15.sp, lineHeight = 20.sp),
    bodyLarge = TextStyle(fontFamily = FontFamily.SansSerif, fontWeight = FontWeight.Normal, fontSize = 15.sp, lineHeight = 22.sp),
    bodyMedium = TextStyle(fontFamily = FontFamily.SansSerif, fontWeight = FontWeight.Normal, fontSize = 13.sp, lineHeight = 19.sp),
    labelLarge = TextStyle(fontFamily = FontFamily.SansSerif, fontWeight = FontWeight.SemiBold, fontSize = 13.sp, lineHeight = 18.sp),
    labelMedium = TextStyle(fontFamily = FontFamily.SansSerif, fontWeight = FontWeight.Medium, fontSize = 11.sp, lineHeight = 15.sp),
)

@Composable
fun SecretVaultTheme(settings: AppSettings, sound: SoundCues?, content: @Composable () -> Unit) {
    val dark = when (settings.themeMode) {
        ThemeMode.DARK -> true
        ThemeMode.LIGHT -> false
        ThemeMode.SYSTEM -> isSystemInDarkTheme()
    }
    CompositionLocalProvider(LocalAppSettings provides settings, LocalSound provides sound) {
        MaterialTheme(
            colorScheme = if (dark) DarkColors else LightColors,
            typography = SvTypography,
            content = content,
        )
    }
}
