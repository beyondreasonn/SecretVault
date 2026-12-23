package com.secretvault.app.data

import android.content.Context
import android.net.Uri
import android.provider.OpenableColumns
import com.secretvault.app.McpServiceController
import com.secretvault.app.core.NativeBridge
import com.secretvault.app.core.VaultKeys
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.io.InputStream
import java.io.OutputStream

class ApiException(val code: String, message: String) : Exception(message)

/**
 * Single gateway from Compose to the Rust core. Every call goes through the
 * JSON operation dispatcher in `secretvault-core::api`.
 */
class VaultRepository(private val context: Context) {
    private val rootDir: File = File(context.filesDir, "vault").apply { mkdirs() }
    private val dbPath: String = File(rootDir, "vault.db").absolutePath
    private val attachmentsDir: String = File(rootDir, "attachments").apply { mkdirs() }.absolutePath
    private val cacheDir: File = File(context.cacheDir, "exported").apply { mkdirs() }

    init {
        cleanupStaleCache()
    }

    private fun cleanupStaleCache() {
        try {
            val cutoff = System.currentTimeMillis() - 24L * 60L * 60L * 1000L
            context.cacheDir.listFiles()?.forEach { entry ->
                val expired = entry.lastModified() < cutoff
                val tempName = entry.name.startsWith("starter_") ||
                    entry.name.startsWith("bundled_starter_") ||
                    entry.name.startsWith("import_") ||
                    entry.name.startsWith("attach_")
                if (entry.isFile && (tempName || expired)) {
                    entry.delete()
                } else if (entry.isDirectory && entry.name == "exported") {
                    entry.listFiles()?.forEach { f -> if (f.lastModified() < cutoff) f.delete() }
                }
            }
        } catch (_: Exception) {
        }
    }

    private fun copyBounded(input: InputStream, output: OutputStream, maxBytes: Long, message: String): Long {
        val buf = ByteArray(32 * 1024)
        var total = 0L
        while (true) {
            val n = input.read(buf)
            if (n < 0) break
            total += n
            if (total > maxBytes) throw ApiException("invalid_input", message)
            output.write(buf, 0, n)
        }
        return total
    }

    private val _locked = MutableStateFlow(true)
    val locked: StateFlow<Boolean> = _locked
    private val _version = MutableStateFlow("0.1.0")
    val version: StateFlow<String> = _version

    val isInitialized: Boolean get() = VaultKeys.isInitialized(context)

    suspend fun createVault(): JSONObject = withContext(Dispatchers.IO) {
        val key = VaultKeys.createAndWrap(context)
        openWithKey(key)
    }

    suspend fun unlock(): JSONObject = withContext(Dispatchers.IO) {
        val key = VaultKeys.unwrap(context)
            ?: throw ApiException("key_unavailable", "Keystore-wrapped key is unavailable on this device. The vault cannot be unlocked without the wrapping key.")
        openWithKey(key)
    }

    private fun openWithKey(key: String): JSONObject {
        val res = JSONObject(NativeBridge.nativeOpen(dbPath, attachmentsDir, key))
        if (!res.optBoolean("ok", false)) throw errorFrom(res)
        _locked.value = false
        _version.value = res.optJSONObject("data")?.optString("version") ?: "0.1.0"
        return res.optJSONObject("data") ?: JSONObject()
    }

    fun lock() {
        NativeBridge.nativeClose()
        _locked.value = true
    }

    /** Wipes local data and the wrapped key (account deletion). */
    suspend fun destroyVault(): JSONObject = withContext(Dispatchers.IO) {
        McpServiceController.stop(context)
        try { NativeBridge.nativeServiceStop() } catch (_: Throwable) {}
        val result = try {
            if (!_locked.value) callRaw("account.wipe", JSONObject()) else null
        } finally {
            NativeBridge.nativeClose()
            _locked.value = true
            rootDir.deleteRecursively()
            rootDir.mkdirs()
            File(attachmentsDir).mkdirs()
            context.cacheDir.listFiles()?.forEach { runCatching { it.deleteRecursively() } }
            cacheDir.mkdirs()
            VaultKeys.reset(context)
            McpServiceController.reset(context)
            context.getSharedPreferences("secretvault_settings", Context.MODE_PRIVATE).edit().clear().commit()
        }
        result ?: JSONObject()
    }

    suspend fun call(op: String, args: JSONObject = JSONObject()): JSONObject = withContext(Dispatchers.IO) {
        if (_locked.value) throw ApiException("vault_locked", "Vault is locked")
        callRaw(op, args)
    }

    /** For operations whose `data` is a JSON array (lists). */
    suspend fun callArray(op: String, args: JSONObject = JSONObject()): JSONArray = withContext(Dispatchers.IO) {
        if (_locked.value) throw ApiException("vault_locked", "Vault is locked")
        val res = JSONObject(NativeBridge.nativeCall(op, args.toString()))
        if (!res.optBoolean("ok", false)) throw errorFrom(res)
        res.optJSONArray("data") ?: JSONArray()
    }

    private fun callRaw(op: String, args: JSONObject): JSONObject {
        val res = JSONObject(NativeBridge.nativeCall(op, args.toString()))
        if (!res.optBoolean("ok", false)) throw errorFrom(res)
        return res.optJSONObject("data") ?: JSONObject()
    }

    private fun errorFrom(res: JSONObject): ApiException {
        val e = res.optJSONObject("error")
        return ApiException(e?.optString("code") ?: "error", e?.optString("message") ?: "Operation failed")
    }

    suspend fun recoveryKeyHex(): String? = withContext(Dispatchers.IO) { VaultKeys.peekRecoveryKey(context) }


    // ---------- starter vault import ----------
    data class StarterStaging(val preview: JSONObject, val tempFile: File)

    suspend fun stageStarter(uri: Uri): StarterStaging = withContext(Dispatchers.IO) {
        val tmp = File(context.cacheDir, "starter_${System.currentTimeMillis()}.zip")
        try {
            context.contentResolver.openInputStream(uri)?.use { input ->
                tmp.outputStream().use { out ->
                    copyBounded(input, out, 16L * 1024 * 1024, "Starter ZIP exceeds the 16 MiB limit")
                }
            } ?: throw ApiException("io_error", "Unable to open the selected ZIP")
            val preview = call("starter.inspect", JSONObject().put("path", tmp.absolutePath))
            StarterStaging(preview, tmp)
        } catch (e: Exception) {
            tmp.delete()
            throw e
        }
    }

    suspend fun stageBundledStarter(): StarterStaging = withContext(Dispatchers.IO) {
        val tmp = File(context.cacheDir, "bundled_starter_${System.currentTimeMillis()}.zip")
        try {
            context.assets.open("SecretVault-Starter-Vault-v1.0.0.zip").use { input ->
                tmp.outputStream().use { out ->
                    copyBounded(input, out, 16L * 1024 * 1024, "Bundled starter ZIP exceeds the 16 MiB limit")
                }
            }
            val preview = call("starter.inspect", JSONObject().put("path", tmp.absolutePath))
            StarterStaging(preview, tmp)
        } catch (e: Exception) {
            tmp.delete()
            throw e
        }
    }

    suspend fun importStarter(staging: StarterStaging): JSONObject = withContext(Dispatchers.IO) {
        try {
            val args = JSONObject()
                .put("path", staging.tempFile.absolutePath)
                .put("expected_vault_id", staging.preview.str("vault_id"))
            call("starter.import", args)
        } finally {
            staging.tempFile.delete()
        }
    }

    // ---------- background MCP service ----------
    suspend fun serviceStatus(): JSONObject = withContext(Dispatchers.IO) {
        McpServiceController.status(context)
    }

    fun startMcpService(port: Int, lan: Boolean) {
        McpServiceController.start(context, port, lan)
    }

    fun stopMcpService() {
        McpServiceController.stop(context)
    }

    fun setBootRecovery(enabled: Boolean) {
        McpServiceController.setBootRecovery(context, enabled)
    }

    fun bootRecoveryEnabled(): Boolean = McpServiceController.bootRecovery(context)

    /** Runs Rust's loopback probe against the phone-hosted MCP listener. */
    suspend fun probeMcp(port: Int, token: String? = null): JSONObject = withContext(Dispatchers.IO) {
        val args = JSONObject().put("port", port)
        if (!token.isNullOrBlank()) args.put("token", token.trim())
        call("mcp.probe", args)
    }

    /** Copies a content URI into a private temp file and imports it via the Rust dispatcher. */
    suspend fun importUri(uri: Uri, project: String? = null): JSONObject = withContext(Dispatchers.IO) {
        val resolver = context.contentResolver
        val name = queryDisplayName(uri) ?: "attachment"
        val mime = resolver.getType(uri) ?: "application/octet-stream"
        val tmp = File(context.cacheDir, "import_${System.currentTimeMillis()}")
        try {
            resolver.openInputStream(uri)?.use { input ->
                tmp.outputStream().use { out ->
                    copyBounded(input, out, 25L * 1024 * 1024, "File exceeds the 25 MB attachment limit")
                }
            } ?: throw ApiException("io_error", "Unable to open the selected file")
            val args = JSONObject()
                .put("path", tmp.absolutePath)
                .put("filename", name)
                .put("mime", mime)
                .put("title", name)
            if (!project.isNullOrBlank()) args.put("project", project)
            call("files.capture", args)
        } finally {
            tmp.delete()
        }
    }

    suspend fun importUriAsAttachment(memoryId: String, uri: Uri): JSONObject = withContext(Dispatchers.IO) {
        val resolver = context.contentResolver
        val name = queryDisplayName(uri) ?: "attachment"
        val mime = resolver.getType(uri) ?: "application/octet-stream"
        val tmp = File(context.cacheDir, "attach_${System.currentTimeMillis()}")
        try {
            resolver.openInputStream(uri)?.use { input ->
                tmp.outputStream().use { out ->
                    copyBounded(input, out, 25L * 1024 * 1024, "File exceeds the 25 MB attachment limit")
                }
            } ?: throw ApiException("io_error", "Unable to open the selected file")
            call("attachments.add", JSONObject().put("memory_id", memoryId).put("path", tmp.absolutePath).put("filename", name).put("mime", mime))
        } finally {
            tmp.delete()
        }
    }

    suspend fun exportAttachment(attachmentId: String, filename: String): File = withContext(Dispatchers.IO) {
        val safe = filename.replace(Regex("[^A-Za-z0-9._-]"), "_").ifBlank { "attachment" }
        cacheDir.mkdirs()
        val dest = File(cacheDir, "${System.currentTimeMillis()}_$safe")
        call("attachments.export", JSONObject().put("id", attachmentId).put("dest", dest.absolutePath))
        dest
    }

    private fun queryDisplayName(uri: Uri): String? {
        return try {
            context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
                if (c.moveToFirst()) c.getString(0) else null
            } ?: uri.lastPathSegment
        } catch (_: Exception) {
            uri.lastPathSegment
        }
    }
}

// ---------- small JSON helpers ----------

fun JSONObject.str(key: String, fallback: String = ""): String = if (isNull(key)) fallback else optString(key, fallback)
fun JSONObject.obj(key: String): JSONObject = optJSONObject(key) ?: JSONObject()
fun JSONObject.arr(key: String): JSONArray = optJSONArray(key) ?: JSONArray()
fun JSONArray.objects(): List<JSONObject> = (0 until length()).mapNotNull { optJSONObject(it) }
fun JSONArray.strings(): List<String> = (0 until length()).mapNotNull { if (isNull(it)) null else optString(it).ifBlank { null } }
