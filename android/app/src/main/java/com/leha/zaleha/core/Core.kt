package com.leha.zaleha.core

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

class CoreException(message: String) : Exception(message)

/** Build a JSON object from pairs; lists become arrays. */
fun jo(vararg pairs: Pair<String, Any?>): JSONObject = JSONObject().apply {
    for ((k, v) in pairs) {
        put(
            k,
            when (v) {
                null -> JSONObject.NULL
                is List<*> -> JSONArray(v)
                else -> v
            }
        )
    }
}

/** Typed access to the Rust core. Every call runs off the main thread. */
object Core {
    private val _events = MutableSharedFlow<JSONObject>(extraBufferCapacity = 512)
    val events: SharedFlow<JSONObject> = _events

    fun emitLocal(e: JSONObject) {
        _events.tryEmit(e)
    }

    fun callSync(method: String, args: JSONObject = JSONObject()): Any? {
        val r = JSONObject(Native.call(method, args.toString()))
        if (r.optBoolean("ok")) {
            val d = r.opt("data")
            return if (d == JSONObject.NULL) null else d
        }
        throw CoreException(r.optString("error", "Lỗi không xác định"))
    }

    suspend fun call(method: String, args: JSONObject = JSONObject()): Any? =
        withContext(Dispatchers.IO) { callSync(method, args) }

    suspend fun obj(method: String, args: JSONObject = JSONObject()): JSONObject =
        (call(method, args) as? JSONObject) ?: JSONObject()

    suspend fun arr(method: String, args: JSONObject = JSONObject()): JSONArray =
        (call(method, args) as? JSONArray) ?: JSONArray()

    /** Blocking event pump; runs on a dedicated thread for the app lifetime. */
    @Volatile private var pumpStarted = false

    @Synchronized
    fun startEventPump(onEvent: (JSONObject) -> Unit) {
        if (pumpStarted) return
        pumpStarted = true
        Thread({
            while (true) {
                val raw = Native.nextEvent(5000) ?: continue
                val e = runCatching { JSONObject(raw) }.getOrNull() ?: continue
                _events.tryEmit(e)
                runCatching { onEvent(e) }
            }
        }, "zaleha-events").apply { isDaemon = true; start() }
    }
}

inline fun <T> JSONArray.map(f: (JSONObject) -> T): List<T> = (0 until length()).map { f(getJSONObject(it)) }
