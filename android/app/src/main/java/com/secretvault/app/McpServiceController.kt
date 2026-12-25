package com.secretvault.app

import android.content.Context
import android.content.Intent
import androidx.core.content.ContextCompat
import com.secretvault.app.core.NativeBridge
import com.secretvault.app.data.NativeUtil
import org.json.JSONObject

/** Small state/prefs controller shared by screens, notification actions and boot recovery. */
object McpServiceController {
    const val PREFS = "secretvault_mcp_service"

    fun prefs(context: Context) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    fun start(context: Context, port: Int = 8765, lan: Boolean = false) {
        val p = prefs(context)
        p.edit()
            .putBoolean("enabled", true)
            .putInt("port", port.coerceIn(1024, 65535))
            .putBoolean("lan", lan)
            .remove("last_error")
            .apply()
        val intent = Intent(context, McpService::class.java).apply {
            action = McpService.ACTION_START
            putExtra(McpService.EXTRA_PORT, port.coerceIn(1024, 65535))
            putExtra(McpService.EXTRA_LAN, lan)
        }
        ContextCompat.startForegroundService(context, intent)
    }

    fun stop(context: Context) {
        prefs(context).edit().putBoolean("enabled", false).putBoolean("running", false).apply()
        try {
            context.stopService(Intent(context, McpService::class.java))
        } catch (_: Exception) {
        }
    }

    fun markStopping(context: Context) {
        prefs(context).edit().putBoolean("enabled", false).putBoolean("running", false).apply()
    }

    fun setBootRecovery(context: Context, enabled: Boolean) {
        prefs(context).edit().putBoolean("boot_recovery", enabled).apply()
    }

    /** Clears all persisted service state (used by account wipe). */
    fun reset(context: Context) {
        prefs(context).edit().clear().commit()
    }

    fun bootRecovery(context: Context): Boolean = prefs(context).getBoolean("boot_recovery", false)

    fun shouldAutoStart(context: Context): Boolean {
        val p = prefs(context)
        return p.getBoolean("boot_recovery", false) && p.getBoolean("enabled", false)
    }

    /**
     * Combines the live JNI service handle with persisted state through the
     * Rust status composer so a stale "enabled" flag never claims the server
     * is running and the honest note text lives in one place.
     */
    fun status(context: Context): JSONObject {
        val p = prefs(context)
        val native = try {
            val raw = NativeBridge.nativeServiceStatus()
            if (raw.isNullOrBlank()) JSONObject() else JSONObject(raw)
        } catch (_: Throwable) {
            JSONObject()
        }
        val args = JSONObject()
            .put("native", native)
            .put("enabled", p.getBoolean("enabled", false))
            .put("boot_recovery", p.getBoolean("boot_recovery", false))
            .put("last_error", p.getString("last_error", "") ?: "")
        return try {
            NativeUtil.call("mcp.service_status", args)
        } catch (_: Throwable) {
            JSONObject()
                .put("running", false)
                .put("port", 0)
                .put("endpoint", "")
                .put("active_clients", 0)
                .put("mode", "loopback")
                .put("bind_address", "")
                .put("lan_enabled", false)
                .put("service_enabled", p.getBoolean("enabled", false))
                .put("boot_recovery", p.getBoolean("boot_recovery", false))
                .put("last_error", p.getString("last_error", "") ?: "")
                .put("note", "Background MCP service is stopped. AI clients cannot connect until it is started.")
        }
    }

    fun shouldBoot(context: Context): Boolean {
        val p = prefs(context)
        return p.getBoolean("boot_recovery", false) && p.getBoolean("enabled", false)
    }
}
