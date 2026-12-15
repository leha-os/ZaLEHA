package com.leha.zaleha.media

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.util.LruCache
import com.leha.zaleha.core.Native
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.coroutines.sync.withPermit

/** Small in-memory bitmap cache; decrypted bytes never touch disk. */
object ImageCache {
    private val cache = object : LruCache<String, Bitmap>((Runtime.getRuntime().maxMemory() / 8).toInt().coerceIn(16 * 1024 * 1024, 64 * 1024 * 1024)) {
        override fun sizeOf(key: String, value: Bitmap) = value.byteCount
    }

    private val failed = java.util.Collections.synchronizedSet(HashSet<String>())

    fun peek(acc: String, id: String, thumb: Boolean): Bitmap? = cache.get("$acc/$id/$thumb")

    /** Avatar by URL (Rust keeps an encrypted 128px copy on disk). Failures are not retried this session. */
    suspend fun avatar(acc: String, url: String): Bitmap? {
        val key = "$acc/$url"
        if (key in failed) return null
        return load(acc, url, true, 256).also { if (it == null) failed.add(key) }
    }

    /** Zalo sticker by URL: PNG with transparency, kept in full colour. */
    suspend fun sticker(acc: String, url: String): Bitmap? {
        val key = "$acc/$url/st"
        cache.get(key)?.let { return it }
        if (key in failed) return null
        return withContext(Dispatchers.IO) {
            val bytes = Native.mediaBytes(acc, url, true) ?: return@withContext null
            BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.also { cache.put(key, it) }
        }.also { if (it == null) failed.add(key) }
    }

    fun peekSticker(acc: String, url: String): Bitmap? = cache.get("$acc/$url/st")

    /** Limits parallel downloads/decodes so the visible images finish first instead of all crawling. */
    private val gate = kotlinx.coroutines.sync.Semaphore(8)

    suspend fun load(acc: String, id: String, thumb: Boolean, maxSide: Int = if (thumb) 1024 else 4096): Bitmap? {
        val key = "$acc/$id/$thumb"
        cache.get(key)?.let { return it }
        val work: suspend () -> Bitmap? = { withContext(Dispatchers.IO) {
            cache.get(key)?.let { return@withContext it }
            val bytes = Native.mediaBytes(acc, id, thumb) ?: return@withContext null
            val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
            var sample = 1
            while (bounds.outWidth / sample > maxSide || bounds.outHeight / sample > maxSide) sample *= 2
            val bmp = BitmapFactory.decodeByteArray(bytes, 0, bytes.size, BitmapFactory.Options().apply {
                inSampleSize = sample
                inPreferredConfig = Bitmap.Config.ARGB_8888
            })
            if (bmp != null && thumb) cache.put(key, bmp)
            bmp
        } }
        // Only thumbnails queue; opening a full picture never waits behind them.
        return if (thumb && !id.startsWith("http")) gate.withPermit { work() } else work()
    }

    fun clear() { cache.evictAll(); failed.clear() }
}
