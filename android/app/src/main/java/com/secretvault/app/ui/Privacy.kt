package com.secretvault.app.ui

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import androidx.compose.runtime.Composable
import androidx.compose.runtime.staticCompositionLocalOf

/** Reveal state is intentionally ephemeral and resets on background/lock. */
data class PrivacyActions(
    val revealed: Boolean,
    val onRevealChange: (Boolean) -> Unit,
)

val LocalPrivacyReveal = staticCompositionLocalOf { false }
val LocalPrivacyActions = staticCompositionLocalOf<PrivacyActions?> { null }

/** True while private vault content must be masked in the UI. */
@Composable
fun privacyHidden(): Boolean = LocalAppSettings.current.privacyMode && !LocalPrivacyReveal.current

/** Masks user content unless privacy mode is off or the user explicitly revealed it. */
@Composable
fun privateText(text: String, mask: String = "••••••"): String =
    if (text.isNotBlank() && privacyHidden()) mask else text

@Composable
fun privateTextOr(text: String, fallback: String, mask: String = "••••••"): String {
    if (text.isBlank()) return fallback
    return if (privacyHidden()) mask else text
}

/** Mask for connection fields such as the MCP endpoint; shown as [HIDDEN] by default. */
fun maskedConnection(value: String, revealed: Boolean, fallback: String = ""): String =
    if (!revealed && value.isNotBlank()) "[HIDDEN]" else value.ifBlank { fallback }

/** Hides endpoint/host/port occurrences inside snippets or status text. */
fun maskedEndpointText(text: String, endpoint: String, revealed: Boolean, mask: String = "[HIDDEN]"): String {
    if (revealed) return text
    var out = text
    if (endpoint.isNotBlank()) out = out.replace(endpoint, mask)
    // Catch any remaining loopback/LAN URL-like value without over-masking labels.
    out = Regex("""https?://[^\s"'`]+""").replace(out, mask)
    return out
}

/** Copies sensitive text with Android's sensitive-content clipboard flag where supported. */
@Suppress("DEPRECATION")
fun copySensitiveClipboard(context: Context, label: String, text: String) {
    val manager = context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager ?: return
    val clip = ClipData.newPlainText(label, text)
    val extras = clip.description.extras ?: android.os.PersistableBundle()
    extras.putBoolean("android.content.extra.IS_SENSITIVE", true)
    clip.description.extras = extras
    manager.setPrimaryClip(clip)
}

fun clearSensitiveClipboard(context: Context) {
    runCatching {
        val manager = context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager ?: return
        manager.setPrimaryClip(ClipData.newPlainText("", ""))
    }
}
