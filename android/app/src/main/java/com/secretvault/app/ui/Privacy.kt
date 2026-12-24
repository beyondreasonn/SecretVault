package com.secretvault.app.ui

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import androidx.compose.runtime.Composable

/** True while private MCP connection details should be hidden by default. */
@Composable
fun privacyHidden(): Boolean = LocalAppSettings.current.privacyMode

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
