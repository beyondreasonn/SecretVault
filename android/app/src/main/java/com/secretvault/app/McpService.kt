package com.secretvault.app

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import com.secretvault.app.core.NativeBridge
import com.secretvault.app.core.VaultKeys
import org.json.JSONObject
import java.io.File
import java.util.concurrent.Executors

/**
 * Keeps SecretVault's Rust MCP runtime and SQLite vault alive independently of
 * the Compose UI. The service owns a dedicated JNI handle, so locking or
 * closing the app never interrupts a connected AI client. Android may still
 * stop the process under memory pressure or OEM battery policy; see
 * docs/ANDROID_BACKGROUND_SERVICE.md for the honest limits.
 */
class McpService : Service() {
    private val worker = Executors.newSingleThreadExecutor()
    @Volatile private var stopping = false

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        createChannel()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_STOP) {
            McpServiceController.markStopping(applicationContext)
            stopSelf()
            return START_NOT_STICKY
        }
        val prefs = McpServiceController.prefs(applicationContext)
        val port = (intent?.getIntExtra(EXTRA_PORT, prefs.getInt("port", 8765))
            ?: prefs.getInt("port", 8765)).coerceIn(1024, 65535)
        val lan = intent?.getBooleanExtra(EXTRA_LAN, prefs.getBoolean("lan", false))
            ?: prefs.getBoolean("lan", false)
        prefs.edit()
            .putBoolean("enabled", true)
            .putInt("port", port)
            .putBoolean("lan", lan)
            .putBoolean("running", false)
            .remove("last_error")
            .apply()
        // Must call startForeground quickly after startForegroundService().
        startForegroundCompat(buildNotification("Starting local MCP service", "Preparing encrypted vault…", false))
        worker.execute { startRustServer(port, lan) }
        return START_STICKY
    }

    private fun startRustServer(port: Int, lan: Boolean) {
        if (stopping) return
        val prefs = McpServiceController.prefs(applicationContext)
        try {
            val key = VaultKeys.unwrap(applicationContext)
                ?: throw IllegalStateException("Keystore-wrapped vault key is unavailable. Unlock SecretVault once, then start the service again.")
            val root = File(filesDir, "vault").apply { mkdirs() }
            val db = File(root, "vault.db").absolutePath
            val attachments = File(root, "attachments").apply { mkdirs() }.absolutePath
            val raw = NativeBridge.nativeServiceStart(db, attachments, key, port, lan)
                ?: throw IllegalStateException("Native core returned no response")
            val response = JSONObject(raw)
            if (stopping) {
                // A stop request arrived while Rust was starting; never leave an orphan server.
                runCatching { NativeBridge.nativeServiceStop() }
                return
            }
            if (!response.optBoolean("ok", false)) {
                val err = response.optJSONObject("error")
                throw IllegalStateException(err?.optString("message") ?: "Rust MCP server failed to start")
            }
            val data = response.optJSONObject("data") ?: JSONObject()
            prefs.edit()
                .putBoolean("running", true)
                .putInt("port", data.optInt("port", port))
                .putString("endpoint", data.optString("endpoint"))
                .putString("mode", data.optString("mode", if (lan) "lan" else "loopback"))
                .putBoolean("lan", data.optBoolean("lan_enabled", lan))
                .apply()
            val modeLabel = if (lan) "private LAN mode" else "loopback only"
            // Never put the endpoint, host, port or tokens in notifications;
            // lock-screen and notification shade previews must stay non-sensitive.
            val manager = getSystemService(NotificationManager::class.java)
            manager?.notify(
                NOTIFICATION_ID,
                buildNotification("SecretVault MCP is running", "Endpoint hidden · $modeLabel", true)
            )
        } catch (e: Exception) {
            if (!stopping) {
                val message = e.message ?: "MCP service failed to start"
                prefs.edit()
                    .putBoolean("running", false)
                    .putBoolean("enabled", false)
                    .putString("last_error", message)
                    .apply()
            }
            // Remove the foreground notification; the UI shows last_error.
            stopForegroundCompat()
            stopSelf()
        }
    }

    private fun buildNotification(title: String, text: String, running: Boolean): Notification {
        val openIntent = Intent(applicationContext, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
            putExtra("open_route", "mcp")
        }
        val flags = PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        val openPending = PendingIntent.getActivity(applicationContext, 1, openIntent, flags)
        val stopIntent = Intent(applicationContext, McpService::class.java).setAction(ACTION_STOP)
        val stopPending = PendingIntent.getService(applicationContext, 2, stopIntent, flags)
        return NotificationCompat.Builder(applicationContext, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_stat_vault)
            .setContentTitle(title)
            .setContentText(text)
            .setStyle(NotificationCompat.BigTextStyle().bigText(text))
            .setContentIntent(openPending)
            .setOngoing(running)
            .setOnlyAlertOnce(true)
            .setSilent(true)
            .setCategory(NotificationCompat.CATEGORY_SERVICE)
            .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
            .addAction(0, "Open SecretVault", openPending)
            .addAction(0, "Stop service", stopPending)
            .build()
    }

    private fun createChannel() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val manager = getSystemService(NotificationManager::class.java)
            val channel = NotificationChannel(
                CHANNEL_ID,
                "Local MCP server",
                NotificationManager.IMPORTANCE_LOW
            ).apply {
                description = "Keeps the phone-hosted MCP server running for connected AI clients."
                setShowBadge(false)
                enableVibration(false)
                setSound(null, null)
            }
            manager?.createNotificationChannel(channel)
        }
    }

    private fun startForegroundCompat(notification: Notification) {
        val type = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE
        } else {
            0
        }
        ServiceCompat.startForeground(this, NOTIFICATION_ID, notification, type)
    }

    private fun stopForegroundCompat() {
        try {
            ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
        } catch (_: Exception) {
        }
    }

    override fun onDestroy() {
        stopping = true
        worker.shutdownNow()
        try {
            // Give an in-flight start a brief window to observe `stopping`, then
            // stop the Rust handle synchronously so nothing is left listening.
            worker.awaitTermination(2, java.util.concurrent.TimeUnit.SECONDS)
        } catch (_: InterruptedException) {
        }
        try {
            NativeBridge.nativeServiceStop()
        } catch (_: Throwable) {
        }
        // After a vault wipe the wrapping key is gone; never recreate service
        // preferences that the wipe intentionally cleared.
        if (VaultKeys.isInitialized(applicationContext)) {
            McpServiceController.prefs(applicationContext).edit()
                .putBoolean("running", false)
                .apply()
        }
        super.onDestroy()
    }

    companion object {
        const val ACTION_START = "com.secretvault.app.action.MCP_START"
        const val ACTION_STOP = "com.secretvault.app.action.MCP_STOP"
        const val EXTRA_PORT = "port"
        const val EXTRA_LAN = "lan"
        const val CHANNEL_ID = "secretvault_mcp_service"
        const val NOTIFICATION_ID = 4101
    }
}
