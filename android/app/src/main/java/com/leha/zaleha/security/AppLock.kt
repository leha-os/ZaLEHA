package com.leha.zaleha.security

import android.content.Context
import java.security.SecureRandom
import javax.crypto.SecretKeyFactory
import javax.crypto.spec.PBEKeySpec

/**
 * Whole-app lock (on top of per-account locks). Only a salted PBKDF2 hash of
 * the PIN is stored; the PIN itself is never kept.
 */
object AppLock {
    private const val PREFS = "app_lock"
    private const val ITER = 120_000

    private fun prefs(ctx: Context) = ctx.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    fun enabled(ctx: Context): Boolean = prefs(ctx).contains("hash")
    fun bio(ctx: Context): Boolean = prefs(ctx).getBoolean("bio", false)
    fun setBio(ctx: Context, on: Boolean) = prefs(ctx).edit().putBoolean("bio", on).apply()

    private fun hash(pin: String, salt: ByteArray): String {
        val spec = PBEKeySpec(pin.toCharArray(), salt, ITER, 256)
        val out = SecretKeyFactory.getInstance("PBKDF2WithHmacSHA256").generateSecret(spec).encoded
        spec.clearPassword()
        return out.joinToString("") { "%02x".format(it) }
    }

    /** Set (or clear with null) the app PIN. */
    fun setPin(ctx: Context, pin: String?) {
        if (pin == null) {
            prefs(ctx).edit().remove("hash").remove("salt").remove("bio").apply()
            return
        }
        val salt = ByteArray(16).also { SecureRandom().nextBytes(it) }
        prefs(ctx).edit().putString("salt", salt.joinToString("") { "%02x".format(it) }).putString("hash", hash(pin, salt)).apply()
    }

    fun verify(ctx: Context, pin: String): Boolean {
        val p = prefs(ctx)
        val saltHex = p.getString("salt", null) ?: return false
        val salt = saltHex.chunked(2).map { it.toInt(16).toByte() }.toByteArray()
        val expected = p.getString("hash", null) ?: return false
        val got = hash(pin, salt)
        // Constant-time compare.
        var diff = expected.length xor got.length
        for (i in 0 until minOf(expected.length, got.length)) diff = diff or (expected[i].code xor got[i].code)
        return diff == 0
    }
}
