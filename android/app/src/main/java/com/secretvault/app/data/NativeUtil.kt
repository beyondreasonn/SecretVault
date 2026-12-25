package com.secretvault.app.data

import com.secretvault.app.core.NativeBridge
import org.json.JSONObject

/** Shared envelope handling for stateless Rust utility calls. */
object NativeUtil {
    fun call(op: String, args: JSONObject = JSONObject()): JSONObject {
        val raw = try {
            NativeBridge.nativeUtil(op, args.toString())
        } catch (e: Throwable) {
            throw ApiException("jni_error", e.message ?: "Native utility call failed")
        }
        if (raw.isNullOrBlank()) {
            throw ApiException("jni_error", "Native core returned no response")
        }
        val res = try {
            JSONObject(raw)
        } catch (_: Exception) {
            throw ApiException("jni_error", "Native core returned an invalid response")
        }
        if (!res.optBoolean("ok", false)) {
            val error = res.optJSONObject("error")
            throw ApiException(
                error?.optString("code") ?: "error",
                error?.optString("message") ?: "Operation failed",
            )
        }
        return res.optJSONObject("data") ?: JSONObject()
    }
}
