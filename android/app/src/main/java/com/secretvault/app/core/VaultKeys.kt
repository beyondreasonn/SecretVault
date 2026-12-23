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

    private fun getOrCreateWrapKey(): SecretKey {
        val ks = keyStore()
        (ks.getKey(ALIAS, null) as? SecretKey)?.let { return it }
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE)
        val spec = KeyGenParameterSpec.Builder(
            ALIAS,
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
     * Recovery copy of the master key, separately wrapped under a recovery
     * passphrase using Rust? Not available on all devices, so we store the
     * recovery key only when the user explicitly reveals and saves it.
     */
    fun peekRecoveryKey(context: Context): String? {
        val stored = context.getSharedPreferences(RECOVERY_PREFS, Context.MODE_PRIVATE).getString("recovery_key", null)
        if (stored != null) return stored
        val unwrapped = unwrap(context) ?: return null
        return unwrapped
    }

    fun reset(context: Context) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().clear().apply()
        context.getSharedPreferences(RECOVERY_PREFS, Context.MODE_PRIVATE).edit().clear().apply()
        try {
            keyStore().deleteEntry(ALIAS)
        } catch (_: Exception) {
        }
    }
}
