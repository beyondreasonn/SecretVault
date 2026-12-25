package com.secretvault.app.data

import org.json.JSONObject
import java.io.ByteArrayOutputStream
import java.io.InputStream
import java.net.HttpURLConnection
import java.net.URL

/**
 * Checks the public GitHub releases API over Android's HTTPS stack and hands
 * the response to Rust for release selection and semantic-version comparison.
 * No vault data, identifiers or tokens are sent; only a generic User-Agent.
 */
object UpdateChecker {
    const val RELEASES_URL =
        "https://api.github.com/repos/beyondreasonn/SecretVault/releases?per_page=10"
    private const val MAX_RESPONSE_BYTES = 512 * 1024

    private fun readLimited(input: InputStream, maxBytes: Int): String {
        val out = ByteArrayOutputStream()
        val buf = ByteArray(16 * 1024)
        var total = 0
        while (true) {
            val n = input.read(buf)
            if (n < 0) break
            if (n == 0) continue
            total += n
            if (total > maxBytes) {
                throw ApiException("response_too_large", "GitHub returned a response that was too large.")
            }
            out.write(buf, 0, n)
        }
        return String(out.toByteArray(), Charsets.UTF_8)
    }

    fun check(currentVersion: String): JSONObject {
        var connection: HttpURLConnection? = null
        try {
            connection = (URL(RELEASES_URL).openConnection() as HttpURLConnection).apply {
                requestMethod = "GET"
                connectTimeout = 8_000
                readTimeout = 8_000
                instanceFollowRedirects = true
                useCaches = false
                setRequestProperty("Accept", "application/vnd.github+json")
                setRequestProperty("X-GitHub-Api-Version", "2022-11-28")
                setRequestProperty("User-Agent", "SecretVault/$currentVersion (Android)")
            }
            val code = connection.responseCode
            if (code != HttpURLConnection.HTTP_OK) {
                val errorBody = connection.errorStream?.use { stream ->
                    runCatching { readLimited(stream, 8 * 1024) }.getOrNull()
                }.orEmpty()
                val apiMessage = runCatching { JSONObject(errorBody).optString("message") }
                    .getOrNull()
                    .orEmpty()
                    .trim()
                val message = when {
                    code == 403 && apiMessage.contains("rate limit", ignoreCase = true) ->
                        "GitHub API rate limit reached. Please try again later."
                    code == 404 -> "No public releases were found yet."
                    apiMessage.isNotEmpty() -> "GitHub returned HTTP $code: $apiMessage"
                    else -> "GitHub returned HTTP $code."
                }
                throw ApiException("update_check_http_$code", message)
            }
            val body = connection.inputStream.use { readLimited(it, MAX_RESPONSE_BYTES) }
            return NativeUtil.call(
                "updates.evaluate",
                JSONObject()
                    .put("current_version", currentVersion)
                    .put("releases_json", body),
            )
        } catch (e: ApiException) {
            throw e
        } catch (_: java.net.SocketTimeoutException) {
            throw ApiException(
                "update_check_timeout",
                "Could not reach GitHub in time. Check your connection and try again.",
            )
        } catch (_: java.io.IOException) {
            throw ApiException(
                "update_check_network",
                "Could not reach GitHub. Check your connection and try again.",
            )
        } finally {
            connection?.disconnect()
        }
    }
}
