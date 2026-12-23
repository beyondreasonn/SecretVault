package com.secretvault.app.core

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import java.security.KeyStore
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Wraps a random 256-bit vault master key with an AndroidKeyStore AES-GCM key.
 * Only the wrapped blob is stored in SharedPreferences; the raw key exists in
 * memory only while the vault is unlocked.
 */
object VaultKeys {
    private const val PREFS = "secretvault_key_wrap"
    private const val KEYSTORE = "AndroidKeyStore"
    private const val ALIAS = "secretvault_master_wrap_v1"
    private const val WRAP_KEY = "wrapped_master_key"
    private const val WRAP_IV = "wrapped_master_iv"
    private const val RECOVERY_PREFS = "secretvault_recovery"

    private fun keyStore(): KeyStore = KeyStore.getInstance(KEYSTORE).apply { load(null) }

    private fun getOrCreateWrapKey(alias: String = ALIAS): SecretKey {
        val ks = keyStore()
        (ks.getKey(alias, null) as? SecretKey)?.let { return it }
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE)
        val spec = KeyGenParameterSpec.Builder(
            alias,
            KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT
        )
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .setUserAuthenticationRequired(false)
            .build()
        generator.init(spec)
        return generator.generateKey()
    }

    fun isInitialized(context: Context): Boolean =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).contains(WRAP_KEY)

    /** Creates a new master key, wraps it with the keystore key, and returns hex. */
    fun createAndWrap(context: Context): String {
        val bytes = ByteArray(32)
        SecureRandom().nextBytes(bytes)
        val hex = bytes.joinToString("") { "%02x".format(it) }
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, getOrCreateWrapKey())
        val wrapped = cipher.doFinal(hex.toByteArray(Charsets.UTF_8))
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
            .putString(WRAP_KEY, Base64.encodeToString(wrapped, Base64.NO_WRAP))
            .putString(WRAP_IV, Base64.encodeToString(cipher.iv, Base64.NO_WRAP))
            .apply()
        return hex
    }

    fun unwrap(context: Context): String? {
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val wrapped = prefs.getString(WRAP_KEY, null) ?: return null
        val iv = prefs.getString(WRAP_IV, null) ?: return null
        return try {
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(
                Cipher.DECRYPT_MODE,
                getOrCreateWrapKey(),
                GCMParameterSpec(128, Base64.decode(iv, Base64.NO_WRAP))
            )
            String(cipher.doFinal(Base64.decode(wrapped, Base64.NO_WRAP)), Charsets.UTF_8)
        } catch (e: Exception) {
            null
        }
    }

    /**
     * Returns the vault master key hex for the explicit "Show master key"
     * recovery screen. The key is still wrapped by Android Keystore; showing
     * it lets the user save an offline copy before the wrapping key is lost.
     */
    fun peekRecoveryKey(context: Context): String? {
        val stored = context.getSharedPreferences(RECOVERY_PREFS, Context.MODE_PRIVATE).getString("recovery_key", null)
        if (stored != null) return stored
        val unwrapped = unwrap(context) ?: return null
        return unwrapped
    }

    // ---------- Keystore-wrapped sync token ----------
    private const val SYNC_PREFS = "secretvault_sync_secure"
    private const val SYNC_ALIAS = "secretvault_sync_wrap_v1"
    private const val SYNC_KEY = "sync_token_wrapped"
    private const val SYNC_IV = "sync_token_iv"

    fun saveSyncToken(context: Context, token: String) {
        val prefs = context.getSharedPreferences(SYNC_PREFS, Context.MODE_PRIVATE)
        if (token.isBlank()) {
            prefs.edit().remove(SYNC_KEY).remove(SYNC_IV).apply()
            return
        }
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, getOrCreateWrapKey(SYNC_ALIAS))
        val wrapped = cipher.doFinal(token.toByteArray(Charsets.UTF_8))
        prefs.edit()
            .putString(SYNC_KEY, Base64.encodeToString(wrapped, Base64.NO_WRAP))
            .putString(SYNC_IV, Base64.encodeToString(cipher.iv, Base64.NO_WRAP))
            .apply()
    }

    fun loadSyncToken(context: Context): String {
        val prefs = context.getSharedPreferences(SYNC_PREFS, Context.MODE_PRIVATE)
        val wrapped = prefs.getString(SYNC_KEY, null) ?: return ""
        val iv = prefs.getString(SYNC_IV, null) ?: return ""
        return try {
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(
                Cipher.DECRYPT_MODE,
                getOrCreateWrapKey(SYNC_ALIAS),
                GCMParameterSpec(128, Base64.decode(iv, Base64.NO_WRAP))
            )
            String(cipher.doFinal(Base64.decode(wrapped, Base64.NO_WRAP)), Charsets.UTF_8)
        } catch (_: Exception) {
            ""
        }
    }

    fun reset(context: Context) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().clear().apply()
        context.getSharedPreferences(RECOVERY_PREFS, Context.MODE_PRIVATE).edit().clear().apply()
        context.getSharedPreferences(SYNC_PREFS, Context.MODE_PRIVATE).edit().clear().apply()
        context.getSharedPreferences("secretvault_sync", Context.MODE_PRIVATE).edit().clear().apply()
        try {
            val ks = keyStore()
            ks.deleteEntry(ALIAS)
            ks.deleteEntry(SYNC_ALIAS)
        } catch (_: Exception) {
        }
    }
}
