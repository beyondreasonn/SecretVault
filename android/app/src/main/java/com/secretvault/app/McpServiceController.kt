package com.secretvault.app

import android.content.Context
import android.content.Intent
import androidx.core.content.ContextCompat
import com.secretvault.app.core.NativeBridge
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
     * Combines the live JNI service handle with persisted state. A stale
     * "enabled" flag from a killed process is shown as stopped with an honest
     * note instead of claiming the server is running.
     */
    fun status(context: Context): JSONObject {
        val p = prefs(context)
        val native = try {
            val raw = NativeBridge.nativeServiceStatus()
            if (raw.isNullOrBlank()) JSONObject() else JSONObject(raw)
        } catch (_: Throwable) {
            JSONObject()
        }
        val data = native.optJSONObject("data")?.let { JSONObject(it.toString()) } ?: JSONObject()
        val live = data.optBoolean("running", false)
        val enabled = p.getBoolean("enabled", false)
        data.put("running", live)
        data.put("service_enabled", enabled)
        data.put("boot_recovery", p.getBoolean("boot_recovery", false))
        data.put("last_error", p.getString("last_error", "") ?: "")
        if (!live) {
            data.put("port", 0)
            data.put("endpoint", "")
            val lastError = p.getString("last_error", "") ?: ""
            data.put(
                "note",
                when {
                    lastError.isNotBlank() -> "Service could not start: $lastError"
                    enabled -> "Service is starting or was stopped by Android. Open SecretVault and start it again."
                    else -> "Background MCP service is stopped. AI clients cannot connect until it is started."
                }
            )
        }
        return data
    }

    fun shouldBoot(context: Context): Boolean {
        val p = prefs(context)
        return p.getBoolean("boot_recovery", false) && p.getBoolean("enabled", false)
    }
}
