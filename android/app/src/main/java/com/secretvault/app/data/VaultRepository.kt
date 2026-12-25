package com.secretvault.app.data

import android.content.Context
import android.net.Uri
import android.provider.OpenableColumns
import com.secretvault.app.BuildConfig
import com.secretvault.app.McpServiceController
import com.secretvault.app.core.NativeBridge
import com.secretvault.app.core.VaultKeys
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.File
import java.io.InputStream
import java.io.OutputStream
import java.util.concurrent.atomic.AtomicBoolean

class ApiException(val code: String, message: String) : Exception(message)

/** Safely decodes a native JSON envelope, including a null/invalid JNI response. */
private fun parseEnvelope(raw: String?): JSONObject {
    if (raw.isNullOrBlank()) {
        throw ApiException("jni_error", "Native core returned no response")
    }
    return try {
        JSONObject(raw)
    } catch (e: Exception) {
        throw ApiException("jni_error", "Native core returned an invalid response")
    }
}

/** Snapshot of a Rust-tracked long-running operation. */
data class OperationProgress(
    val id: String,
    val kind: String,
    val label: String,
    val stage: String,
    val status: String,
    val current: Long,
    val total: Long,
    val percent: Double?,
    val bytesDone: Long,
    val bytesTotal: Long,
    val message: String,
    val error: String?,
) {
    val isTerminal: Boolean get() = status != "running" && status != "queued"
    val fraction: Float?
        get() = when {
            percent != null -> (percent / 100.0).toFloat().coerceIn(0f, 1f)
            bytesTotal > 0 -> (bytesDone.toFloat() / bytesTotal.toFloat()).coerceIn(0f, 1f)
            total > 0 -> (current.toFloat() / total.toFloat()).coerceIn(0f, 1f)
            else -> null
        }
}

private fun parseOperation(j: JSONObject): OperationProgress = OperationProgress(
    id = j.str("id"),
    kind = j.str("kind"),
    label = j.str("label"),
    stage = j.str("stage"),
    status = j.str("status", "running"),
    current = j.optLong("current"),
    total = j.optLong("total"),
    percent = if (j.isNull("percent")) null else j.optDouble("percent"),
    bytesDone = j.optLong("bytes_done"),
    bytesTotal = j.optLong("bytes_total"),
    message = j.str("message"),
    error = if (j.isNull("error")) null else j.optString("error"),
)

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

    /** Runs a stateless Rust utility without needing an open vault handle. */
    private fun util(op: String, args: JSONObject = JSONObject()): JSONObject = NativeUtil.call(op, args)

    private fun cleanupStaleCache() {
        try {
            util(
                "cache.cleanup",
                JSONObject()
                    .put("cache_dir", context.cacheDir.absolutePath)
                    .put("max_age_ms", 24L * 60L * 60L * 1000L)
                    .put("all", false),
            )
        } catch (_: Exception) {
        }
    }

    /** Creates a fresh Rust-valid operation id for duplicate-operation prevention. */
    fun newOperationId(prefix: String): String =
        util("util.operation_id", JSONObject().put("prefix", prefix)).optString("id")

    /** Sanitizes a user-facing filename in Rust into one safe path segment. */
    fun sanitizeFilename(raw: String, fallback: String = "file"): String =
        util(
            "util.sanitize_filename",
            JSONObject().put("filename", raw).put("fallback", fallback),
        ).optString("filename", fallback)

    /** Reserves a fresh, not-yet-existing cache path through the Rust utility. */
    fun newExportFile(
        suggestedName: String,
        fallback: String,
        extension: String = "",
        prefix: String = "export_",
    ): File {
        cacheDir.mkdirs()
        val data = util(
            "util.unique_export_path",
            JSONObject()
                .put("dir", cacheDir.absolutePath)
                .put("suggested", suggestedName)
                .put("fallback", fallback)
                .put("prefix", prefix)
                .put("extension", extension),
        )
        return File(data.getString("path"))
    }

    private fun tempCacheFile(prefix: String): File {
        val data = util(
            "util.temp_path",
            JSONObject()
                .put("dir", context.cacheDir.absolutePath)
                .put("prefix", prefix),
        )
        return File(data.getString("path"))
    }

    /** Copies a stream with no arbitrary byte cap; callers can cancel via coroutine. */
    private suspend fun copyUnbounded(
        input: InputStream,
        output: OutputStream,
        operationId: String = "",
        label: String = "Preparing file",
        totalBytes: Long = 0L,
        onProgress: ((OperationProgress) -> Unit)? = null,
    ): Long {
        val buf = ByteArray(64 * 1024)
        var total = 0L
        var lastReport = 0L
        fun snapshot(): OperationProgress {
            val pct = if (totalBytes > 0) (total.toDouble() / totalBytes.toDouble() * 100.0).coerceIn(0.0, 100.0) else null
            return OperationProgress(
                id = operationId,
                kind = "stage",
                label = label,
                stage = "copying",
                status = "running",
                current = 0,
                total = 0,
                percent = pct,
                bytesDone = total,
                bytesTotal = totalBytes,
                message = "Streaming file contents",
                error = null,
            )
        }
        while (true) {
            currentCoroutineContext().ensureActive()
            val n = input.read(buf)
            if (n < 0) break
            total += n
            output.write(buf, 0, n)
            val now = System.nanoTime()
            if (onProgress != null && (lastReport == 0L || now - lastReport >= 120_000_000L)) {
                lastReport = now
                withContext(Dispatchers.Main.immediate) { onProgress(snapshot()) }
            }
        }
        if (onProgress != null) {
            withContext(Dispatchers.Main.immediate) { onProgress(snapshot()) }
        }
        return total
    }

    /** Returns a not-yet-existing marker path that Rust checks between package steps. */
    fun newCancelMarker(): File = File(
        util("util.cancel_marker", JSONObject().put("cache_dir", context.cacheDir.absolutePath))
            .getString("path"),
    )
    fun clearCancelMarker(marker: File?) { if (marker != null) runCatching { marker.delete() } }
    fun requestCancel(marker: File?) {
        if (marker != null) runCatching { marker.parentFile?.mkdirs(); marker.createNewFile() }
    }

    // The Rust JNI handle can outlive the Activity (rotation, recents). Deriving
    // the initial UI lock state from the native handle avoids showing a false
    // lock screen while the vault is still open, and avoids an unlocked UI after
    // process death when the native handle is gone.
    private val _locked = MutableStateFlow(!NativeBridge.nativeIsOpen())
    val locked: StateFlow<Boolean> = _locked
    private val _version = MutableStateFlow(BuildConfig.VERSION_NAME)
    val version: StateFlow<String> = _version

    val isInitialized: Boolean get() = VaultKeys.isInitialized(context)
    val isOpen: Boolean get() = !_locked.value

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
        val res = parseEnvelope(NativeBridge.nativeOpen(dbPath, attachmentsDir, key))
        if (!res.optBoolean("ok", false)) throw errorFrom(res)
        _locked.value = false
        _version.value = res.optJSONObject("data")?.optString("version")
            ?.takeIf { it.isNotBlank() } ?: BuildConfig.VERSION_NAME
        return res.optJSONObject("data") ?: JSONObject()
    }

    /** Checks the public GitHub releases feed; parsing/comparison runs in Rust. */
    suspend fun checkForUpdates(currentVersion: String = BuildConfig.VERSION_NAME): JSONObject =
        withContext(Dispatchers.IO) {
            UpdateChecker.check(currentVersion)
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
            runCatching {
                util(
                    "cache.cleanup",
                    JSONObject().put("cache_dir", context.cacheDir.absolutePath).put("all", true),
                )
            }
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
    suspend fun callArray(op: String, args: JSONObject = JSONObject()): org.json.JSONArray = withContext(Dispatchers.IO) {
        if (_locked.value) throw ApiException("vault_locked", "Vault is locked")
        val res = parseEnvelope(NativeBridge.nativeCall(op, args.toString()))
        if (!res.optBoolean("ok", false)) throw errorFrom(res)
        res.optJSONArray("data") ?: org.json.JSONArray()
    }

    private fun callRaw(op: String, args: JSONObject): JSONObject {
        val res = parseEnvelope(NativeBridge.nativeCall(op, args.toString()))
        if (!res.optBoolean("ok", false)) throw errorFrom(res)
        return res.optJSONObject("data") ?: JSONObject()
    }

    private fun errorFrom(res: JSONObject): ApiException {
        val e = res.optJSONObject("error")
        return ApiException(e?.optString("code") ?: "error", e?.optString("message") ?: "Operation failed")
    }

    suspend fun recoveryKeyHex(): String? = withContext(Dispatchers.IO) { VaultKeys.peekRecoveryKey(context) }

    // ---------- tracked long-running operations ----------
    suspend fun operationStatus(operationId: String): OperationProgress = withContext(Dispatchers.IO) {
        parseOperation(callRaw("operation.status", JSONObject().put("id", operationId)))
    }

    suspend fun operationList(): List<OperationProgress> = withContext(Dispatchers.IO) {
        if (_locked.value) throw ApiException("vault_locked", "Vault is locked")
        val res = parseEnvelope(NativeBridge.nativeCall("operation.list", "{}"))
        if (!res.optBoolean("ok", false)) throw errorFrom(res)
        val arr = res.optJSONArray("data") ?: org.json.JSONArray()
        (0 until arr.length()).mapNotNull { arr.optJSONObject(it)?.let(::parseOperation) }
    }

    suspend fun cancelOperation(operationId: String): JSONObject = call(
        "operation.cancel",
        JSONObject().put("id", operationId),
    )

    /**
     * Requests cancellation from a non-suspend cleanup path (screen disposal or
     * superseded load) without blocking the main thread. Best effort only.
     */
    fun cancelOperationAsync(operationId: String) {
        val thread = Thread {
            runCatching {
                NativeBridge.nativeCall(
                    "operation.cancel",
                    JSONObject().put("id", operationId).toString(),
                )
            }
        }
        thread.isDaemon = true
        thread.name = "secretvault-cancel"
        thread.start()
    }

    /**
     * Runs a Rust operation with an `operation_id` while polling its progress
     * from a second IO call. The JNI facade releases its handle lock before
     * dispatch, so status and cancel calls stay responsive during blocking work.
     */
    suspend fun callTracked(
        op: String,
        args: JSONObject,
        operationId: String,
        onProgress: ((OperationProgress) -> Unit)? = null,
    ): JSONObject = coroutineScope {
        if (_locked.value) throw ApiException("vault_locked", "Vault is locked")
        args.put("operation_id", operationId)
        // A blocking JNI call cannot be interrupted from Kotlin, so a sibling
        // watcher requests Rust-side cancellation as soon as the caller is
        // cancelled (screen disposal, superseded scene request, tab switch)
        // instead of waiting for the blocking call to return first.
        val finished = AtomicBoolean(false)
        val cancelWatcher = launch(Dispatchers.IO) {
            try {
                awaitCancellation()
            } finally {
                if (!finished.get()) cancelOperationAsync(operationId)
            }
        }
        val poller = if (onProgress != null) {
            launch {
                while (isActive) {
                    val status = runCatching {
                        withContext(Dispatchers.IO) {
                            callRaw("operation.status", JSONObject().put("id", operationId))
                        }
                    }.getOrNull()
                    if (status != null) {
                        val progress = parseOperation(status)
                        withContext(Dispatchers.Main.immediate) { onProgress(progress) }
                        if (progress.isTerminal) break
                    }
                    delay(120)
                }
            }
        } else null
        try {
            val result = withContext(Dispatchers.IO) { callRaw(op, args) }
            finished.set(true)
            result
        } finally {
            finished.set(true)
            cancelWatcher.cancel()
            poller?.cancel()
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

    private fun contentLength(uri: Uri): Long {
        return try {
            context.contentResolver.query(uri, arrayOf(OpenableColumns.SIZE), null, null, null)?.use { c ->
                if (c.moveToFirst() && !c.isNull(0)) c.getLong(0) else 0L
            } ?: 0L
        } catch (_: Exception) {
            0L
        }
    }


    /** Streams a user-selected content URI into private cache storage with progress. */
    suspend fun stageUriToCache(
        uri: Uri,
        prefix: String,
        label: String = "Reading selected file",
        onProgress: ((OperationProgress) -> Unit)? = null,
    ): File = withContext(Dispatchers.IO) {
        val resolver = context.contentResolver
        val tmp = tempCacheFile(prefix)
        try {
            resolver.openInputStream(uri)?.use { input ->
                tmp.outputStream().use { out ->
                    copyUnbounded(input, out, "${prefix}_copy", label, contentLength(uri), onProgress)
                }
            } ?: throw ApiException("io_error", "Unable to open the selected file")
            tmp
        } catch (e: Exception) {
            tmp.delete()
            throw e
        }
    }

    /** Copies a content URI into a private temp file and imports it via the Rust dispatcher. */
    suspend fun importUri(
        uri: Uri,
        project: String? = null,
        operationId: String? = null,
        onProgress: ((OperationProgress) -> Unit)? = null,
    ): JSONObject = withContext(Dispatchers.IO) {
        val resolver = context.contentResolver
        val name = queryDisplayName(uri) ?: "attachment"
        val mime = resolver.getType(uri) ?: "application/octet-stream"
        val opId = operationId ?: newOperationId("file_capture")
        val tmp = tempCacheFile("import")
        try {
            resolver.openInputStream(uri)?.use { input ->
                tmp.outputStream().use { out ->
                    copyUnbounded(input, out, opId, "Reading $name", contentLength(uri), onProgress)
                }
            } ?: throw ApiException("io_error", "Unable to open the selected file")
            val args = JSONObject()
                .put("path", tmp.absolutePath)
                .put("filename", name)
                .put("mime", mime)
                .put("title", name)
            if (!project.isNullOrBlank()) args.put("project", project)
            callTracked("files.capture", args, opId, onProgress)
        } finally {
            tmp.delete()
        }
    }

    suspend fun importUriAsAttachment(
        memoryId: String,
        uri: Uri,
        operationId: String? = null,
        onProgress: ((OperationProgress) -> Unit)? = null,
    ): JSONObject = withContext(Dispatchers.IO) {
        val resolver = context.contentResolver
        val name = queryDisplayName(uri) ?: "attachment"
        val mime = resolver.getType(uri) ?: "application/octet-stream"
        val opId = operationId ?: newOperationId("attachment_add")
        val tmp = tempCacheFile("attach")
        try {
            resolver.openInputStream(uri)?.use { input ->
                tmp.outputStream().use { out ->
                    copyUnbounded(input, out, opId, "Reading $name", contentLength(uri), onProgress)
                }
            } ?: throw ApiException("io_error", "Unable to open the selected file")
            callTracked(
                "attachments.add",
                JSONObject().put("memory_id", memoryId).put("path", tmp.absolutePath).put("filename", name).put("mime", mime),
                opId,
                onProgress,
            )
        } finally {
            tmp.delete()
        }
    }

    /**
     * Copies a user-selected ZIP into private cache storage without an arbitrary
     * size cap and asks Rust to validate it without extracting anything.
     * Callers must delete [PackageInspection.tempPath] after import or cancel.
     */
    suspend fun inspectProjectPackageUri(
        uri: Uri,
        onProgress: ((OperationProgress) -> Unit)? = null,
    ): PackageInspection = withContext(Dispatchers.IO) {
        val resolver = context.contentResolver
        val name = queryDisplayName(uri) ?: "package.zip"
        val tmp = tempCacheFile("package_inspect")
        try {
            resolver.openInputStream(uri)?.use { input ->
                tmp.outputStream().use { out ->
                    copyUnbounded(input, out, "package_inspect", "Reading $name", contentLength(uri), onProgress)
                }
            } ?: throw ApiException("io_error", "Unable to open the selected archive")
            val preview = call(
                "project_package.inspect",
                JSONObject().put("path", tmp.absolutePath).put("filename", name),
            )
            PackageInspection(preview = preview, tempPath = tmp.absolutePath, filename = name)
        } catch (e: Exception) {
            tmp.delete()
            throw e
        }
    }

    suspend fun importProjectPackage(
        inspection: PackageInspection,
        name: String?,
        description: String?,
        color: String?,
        conflictMode: String,
        cancelMarker: File? = null,
        operationId: String? = null,
        onProgress: ((OperationProgress) -> Unit)? = null,
    ): JSONObject = withContext(Dispatchers.IO) {
        val opId = operationId ?: newOperationId("package_import")
        val args = JSONObject()
            .put("path", inspection.tempPath)
            .put("filename", inspection.filename)
            .put("conflict_mode", conflictMode)
        if (!name.isNullOrBlank()) args.put("name", name.trim())
        if (!description.isNullOrBlank()) args.put("description", description.trim())
        if (!color.isNullOrBlank()) args.put("color", color.trim())
        if (cancelMarker != null) args.put("cancel_file", cancelMarker.absolutePath)
        try {
            val result = callTracked("project_package.import", args, opId, onProgress)
            File(inspection.tempPath).delete()
            result
        } catch (e: ApiException) {
            if (e.code == "cancelled") throw ApiException("cancelled", "Import cancelled. Nothing was added.")
            throw e
        } finally {
            clearCancelMarker(cancelMarker)
        }
    }

    fun discardPackageInspection(inspection: PackageInspection?) {
        if (inspection != null) runCatching { File(inspection.tempPath).delete() }
    }

    /** Exports a project package to private cache; Rust verifies the archive before writing. */
    suspend fun exportProjectPackage(
        projectId: String,
        suggestedName: String,
        cancelMarker: File? = null,
        operationId: String? = null,
        onProgress: ((OperationProgress) -> Unit)? = null,
    ): File = withContext(Dispatchers.IO) {
        val dest = newExportFile(suggestedName, "project", ".zip", "export_")
        val opId = operationId ?: newOperationId("package_export")
        val args = JSONObject()
            .put("project_id", projectId)
            .put("dest", dest.absolutePath)
            .put("overwrite", false)
        if (cancelMarker != null) args.put("cancel_file", cancelMarker.absolutePath)
        try {
            callTracked("project_package.export", args, opId, onProgress)
            dest
        } catch (e: Exception) {
            if (e !is ApiException || e.code != "conflict") dest.delete()
            if (e is ApiException && e.code == "cancelled") {
                throw ApiException("cancelled", "Export cancelled. No file was saved.")
            }
            throw e
        } finally {
            clearCancelMarker(cancelMarker)
        }
    }

    suspend fun writeCacheFileToUri(
        file: File,
        uri: Uri,
        onProgress: ((OperationProgress) -> Unit)? = null,
    ): Long = withContext(Dispatchers.IO) {
        try {
            context.contentResolver.openOutputStream(uri)?.use { out ->
                file.inputStream().use { input ->
                    copyUnbounded(input, out, "save_file", "Saving ${file.name}", file.length(), onProgress)
                }
            } ?: throw ApiException("io_error", "Unable to open the selected save location")
        } finally {
            file.delete()
        }
    }

    suspend fun exportAttachment(
        attachmentId: String,
        filename: String,
        operationId: String? = null,
        onProgress: ((OperationProgress) -> Unit)? = null,
    ): File = withContext(Dispatchers.IO) {
        val dest = newExportFile(filename, "attachment", "", "")
        val opId = operationId ?: newOperationId("attachment_export")
        try {
            callTracked(
                "attachments.export",
                JSONObject().put("id", attachmentId).put("dest", dest.absolutePath),
                opId,
                onProgress,
            )
            dest
        } catch (e: Exception) {
            if (e !is ApiException || e.code != "conflict") dest.delete()
            throw e
        }
    }

    // ---------- streaming backup files ----------
    suspend fun exportBackupFile(
        dest: File,
        passphrase: String,
        includeAttachments: Boolean,
        overwrite: Boolean = false,
        operationId: String? = null,
        onProgress: ((OperationProgress) -> Unit)? = null,
    ): JSONObject = withContext(Dispatchers.IO) {
        val opId = operationId ?: newOperationId("backup_export")
        val args = JSONObject()
            .put("dest", dest.absolutePath)
            .put("overwrite", overwrite)
            .put("include_attachments", includeAttachments)
        if (passphrase.isNotEmpty()) args.put("passphrase", passphrase)
        try {
            callTracked("backup.export_file", args, opId, onProgress)
        } catch (e: Exception) {
            if (e !is ApiException || e.code != "conflict") dest.delete()
            throw e
        }
    }

    suspend fun importBackupFile(
        source: File,
        passphrase: String,
        operationId: String? = null,
        onProgress: ((OperationProgress) -> Unit)? = null,
    ): JSONObject = withContext(Dispatchers.IO) {
        val opId = operationId ?: newOperationId("backup_import")
        val args = JSONObject().put("path", source.absolutePath)
        if (passphrase.isNotEmpty()) args.put("passphrase", passphrase)
        try {
            callTracked("backup.import_file", args, opId, onProgress)
        } catch (e: ApiException) {
            if (e.code == "cancelled") throw ApiException("cancelled", "Import cancelled. Nothing was changed.")
            throw e
        }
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

data class PackageInspection(
    val preview: JSONObject,
    val tempPath: String,
    val filename: String,
)

// ---------- small JSON helpers ----------

fun JSONObject.str(key: String, fallback: String = ""): String = if (isNull(key)) fallback else optString(key, fallback)
fun JSONObject.obj(key: String): JSONObject = optJSONObject(key) ?: JSONObject()
fun JSONObject.arr(key: String): org.json.JSONArray = optJSONArray(key) ?: org.json.JSONArray()
fun org.json.JSONArray.objects(): List<JSONObject> = (0 until length()).mapNotNull { optJSONObject(it) }
fun org.json.JSONArray.strings(): List<String> = (0 until length()).mapNotNull { if (isNull(it)) null else optString(it).ifBlank { null } }
