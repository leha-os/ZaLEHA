package com.leha.zaleha.security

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
 * Database keys are random 256-bit values. Each one is wrapped with an AES-GCM
 * key that never leaves the Android Keystore, and only the wrapped blob is
 * persisted. One key per account + one for the master registry.
 */
class KeyVault(context: Context) {
    private val prefs = context.getSharedPreferences("vault", Context.MODE_PRIVATE)

    private fun wrappingKey(): SecretKey {
        val ks = KeyStore.getInstance(PROVIDER).apply { load(null) }
        (ks.getEntry(ALIAS, null) as? KeyStore.SecretKeyEntry)?.let { return it.secretKey }
        val gen = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, PROVIDER)
        gen.init(
            KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build()
        )
        return gen.generateKey()
    }

    fun newKeyHex(): String {
        val b = ByteArray(32)
        SecureRandom().nextBytes(b)
        return b.joinToString("") { "%02x".format(it) }.also { b.fill(0) }
    }

    private fun store(name: String, hex: String) {
        val c = Cipher.getInstance(TRANSFORM)
        c.init(Cipher.ENCRYPT_MODE, wrappingKey())
        val blob = c.iv + c.doFinal(hex.toByteArray())
        prefs.edit().putString(name, Base64.encodeToString(blob, Base64.NO_WRAP)).commit()
    }

    private fun load(name: String): String? {
        val raw = prefs.getString(name, null) ?: return null
        return runCatching {
            val blob = Base64.decode(raw, Base64.NO_WRAP)
            val c = Cipher.getInstance(TRANSFORM)
            c.init(Cipher.DECRYPT_MODE, wrappingKey(), GCMParameterSpec(128, blob, 0, 12))
            String(c.doFinal(blob, 12, blob.size - 12))
        }.getOrNull()
    }

    fun masterKey(): String = load("master") ?: newKeyHex().also { store("master", it) }

    fun saveAccountKey(accountId: String, hex: String) = store("acc_$accountId", hex)

    /** Small app secrets (e.g. backup password), wrapped by the Keystore key like account keys. */
    fun saveSecret(name: String, value: String) = store("sec_$name", value)

    fun loadSecret(name: String): String? = load("sec_$name")


    fun removeAccountKey(accountId: String) {
        prefs.edit().remove("acc_$accountId").commit()
    }

    fun accountKeys(): Map<String, String> =
        prefs.all.keys.filter { it.startsWith("acc_") }
            .mapNotNull { k -> load(k)?.let { k.removePrefix("acc_") to it } }
            .toMap()

    companion object {
        private const val PROVIDER = "AndroidKeyStore"
        private const val ALIAS = "zaleha_wrap_v1"
        private const val TRANSFORM = "AES/GCM/NoPadding"
    }
}
