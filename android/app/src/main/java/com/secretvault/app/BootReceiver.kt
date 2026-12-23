package com.secretvault.app

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import com.secretvault.app.core.VaultKeys

/**
 * Optional boot recovery. It only starts the foreground service when the user
 * explicitly turned on "Resume after restart" AND had the service enabled, and
 * only after the Keystore-wrapped vault key is available.
 */
class BootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != Intent.ACTION_BOOT_COMPLETED) return
        if (!McpServiceController.shouldBoot(context)) return
        if (!VaultKeys.isInitialized(context)) return
        val p = McpServiceController.prefs(context)
        McpServiceController.start(
            context,
            p.getInt("port", 8765),
            p.getBoolean("lan", false)
        )
    }
}
