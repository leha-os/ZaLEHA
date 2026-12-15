package com.leha.zaleha.desktop

import android.content.Context
import android.util.Log
import com.leha.zaleha.BuildConfig
import com.leha.zaleha.core.Core
import com.leha.zaleha.core.CoreBoot
import com.leha.zaleha.core.Native
import com.leha.zaleha.core.jo
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject
import java.io.BufferedInputStream
import java.io.BufferedOutputStream
import java.io.ByteArrayOutputStream
import java.io.InputStream
import java.io.OutputStream
import java.net.Inet4Address
import java.net.NetworkInterface
import java.net.ServerSocket
import java.net.Socket
import java.net.URLDecoder
import java.security.MessageDigest
import java.security.SecureRandom
import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.Executors
import java.util.concurrent.Semaphore
import java.util.concurrent.TimeUnit

/** One paired computer. Only the SHA-256 of its token is stored. */
data class PairedDevice(
    val id: String,
    val name: String,
    val pairedAt: Long,
    val lastSeen: Long,
)

data class DesktopState(
    val enabled: Boolean = false,
    val running: Boolean = false,
    val port: Int = DesktopSync.PORT,
    val ips: List<String> = emptyList(),
    val pairCode: String? = null,
    val pairCodeExpiresAt: Long = 0,
    val devices: List<PairedDevice> = emptyList(),
    val connectedDevices: Int = 0,
    val error: String? = null,
)

/**
 * ZaLEHA Desktop sync: the phone keeps the (single) Zalo web session and
 * serves a small LAN-only HTTP/JSON API + SSE push to the paired computer
 * app (ZaLEHA-Desktop.exe). This avoids Zalo's single-web-session contention:
 * the computer never logs in to Zalo itself.
 *
 * Security: off by default; pairing needs a 6-digit code shown on the phone
 * (5-minute expiry, 5 wrong tries invalidate it); every other endpoint needs
 * the per-device random token issued at pairing; only private/loopback LAN
 * addresses are served; PIN-locked accounts expose no conversations/messages
 * until unlocked on the phone; hidden conversations are never listed.
 * No message content is ever logged.
 */
object DesktopSync {
    const val PORT = 20118
    private const val TAG = "ZaLEHA-Desktop"
    private const val PREFS = "desktop_sync"
    private const val PAIR_TTL_MS = 5 * 60_000L
    private const val PAIR_MAX_TRIES = 5

    private val _state = kotlinx.coroutines.flow.MutableStateFlow(DesktopState())
    val state: kotlinx.coroutines.flow.StateFlow<DesktopState> = _state

    private val random = SecureRandom()
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    @Volatile private var appCtx: Context? = null
    @Volatile private var server: Server? = null
    @Volatile private var pairCode: String? = null
    @Volatile private var pairExpiresAt = 0L
    @Volatile private var pairTries = 0
    @Volatile private var lockedAccs: Set<String> = emptySet()
    @Volatile private var eventsStarted = false

    private fun prefs(ctx: Context) = ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    fun enabled(ctx: Context): Boolean = prefs(ctx).getBoolean("enabled", false)

    /** Turn sync on/off. Turning on starts the foreground service + server. */
    fun setEnabled(ctx: Context, on: Boolean) {
        val app = ctx.applicationContext
        appCtx = app
        prefs(app).edit().putBoolean("enabled", on).apply()
        if (on) {
            DesktopSyncService.start(app)
            ensureRunning(app)
        } else {
            pairCode = null
            stopServer()
            app.stopService(android.content.Intent(app, DesktopSyncService::class.java))
        }
        publish(app)
    }

    /** Called by the foreground service / boot receiver / pairing screen. */
    @Synchronized
    fun ensureRunning(ctx: Context) {
        val app = ctx.applicationContext
        appCtx = app
        if (!enabled(app)) { publish(app); return }
        if (server?.running == true) { publish(app); return }
        Thread({
            runCatching { CoreBoot.ensure(app) }
                .onFailure { Log.w(TAG, "core boot failed: ${it.javaClass.simpleName}") }
            refreshLocked()
        }, "zaleha-desktop-boot").apply { isDaemon = true; start() }
        val s = Server(app)
        server = s
        val err = s.start()
        if (err != null) {
            server = null
            _state.value = _state.value.copy(enabled = true, running = false, error = err)
            Log.w(TAG, "server start failed")
        } else {
            startEventBridge()
        }
        publish(app)
    }

    @Synchronized
    fun stopServer() {
        server?.stop()
        server = null
        appCtx?.let { publish(it) }
    }

    /** Generate a fresh 6-digit pairing code (shown on the phone only). */
    fun newPairCode(ctx: Context): String {
        val app = ctx.applicationContext
        appCtx = app
        if (!enabled(app)) setEnabled(app, true)
        val code = "%06d".format(random.nextInt(1_000_000))
        pairCode = code
        pairExpiresAt = System.currentTimeMillis() + PAIR_TTL_MS
        pairTries = 0
        publish(app)
        return code
    }

    fun cancelPairCode(ctx: Context) {
        pairCode = null
        pairExpiresAt = 0
        publish(ctx.applicationContext)
    }

    fun devices(ctx: Context): List<PairedDevice> {
        val arr = readDevices(ctx.applicationContext)
        return (0 until arr.length()).map { i ->
            val d = arr.optJSONObject(i) ?: org.json.JSONObject()
            PairedDevice(d.optString("id"), d.optString("name"), d.optLong("pairedAt"), d.optLong("lastSeen"))
        }
    }

    fun revoke(ctx: Context, deviceId: String) {
        val app = ctx.applicationContext
        val kept = JSONArray()
        val all = readDevices(app)
        for (i in 0 until all.length()) {
            val d = all.getJSONObject(i)
            if (d.optString("id") != deviceId) kept.put(d)
        }
        prefs(app).edit().putString("devices", kept.toString()).apply()
        server?.dropDevice(deviceId)
        publish(app)
    }

    /** IPv4 LAN addresses of this phone, most likely Wi-Fi first. */
    fun localIps(): List<String> {
        val out = mutableListOf<String>()
        runCatching {
            val ifs = NetworkInterface.getNetworkInterfaces()
            while (ifs.hasMoreElements()) {
                val ni = ifs.nextElement()
                if (!ni.isUp || ni.isLoopback) continue
                val addrs = ni.inetAddresses
                while (addrs.hasMoreElements()) {
                    val a = addrs.nextElement()
                    if (a is Inet4Address && a.isSiteLocalAddress) out.add(a.hostAddress ?: continue)
                }
            }
        }
        return out.sortedBy { if (it.startsWith("192.168.")) 0 else 1 }
    }

    // ------------------------------------------------------------- internals

    private fun publish(ctx: Context) {
        val now = System.currentTimeMillis()
        val code = pairCode?.takeIf { now < pairExpiresAt }
        if (code == null && pairCode != null) pairCode = null
        _state.value = DesktopState(
            enabled = enabled(ctx),
            running = server?.running == true,
            port = PORT,
            ips = localIps(),
            pairCode = code,
            pairCodeExpiresAt = if (code == null) 0 else pairExpiresAt,
            devices = devices(ctx),
            connectedDevices = server?.connectedDeviceCount() ?: 0,
            error = _state.value.error?.takeIf { server?.running != true },
        )
    }

    internal fun refreshState() { appCtx?.let { publish(it) } }

    private fun readDevices(ctx: Context): JSONArray =
        runCatching { JSONArray(prefs(ctx).getString("devices", "[]") ?: "[]") }.getOrDefault(JSONArray())

    private fun sha256Hex(s: String): String =
        MessageDigest.getInstance("SHA-256").digest(s.toByteArray(Charsets.UTF_8))
            .joinToString("") { "%02x".format(it) }

    /** Returns the device record for a valid token, else null. */
    internal fun authenticate(ctx: Context, token: String?): JSONObject? {
        if (token.isNullOrEmpty() || token.length > 128) return null
        val hash = sha256Hex(token).toByteArray(Charsets.UTF_8)
        val all = readDevices(ctx)
        for (i in 0 until all.length()) {
            val d = all.getJSONObject(i)
            val stored = d.optString("tokenHash").toByteArray(Charsets.UTF_8)
            if (stored.isNotEmpty() && MessageDigest.isEqual(stored, hash)) return d
        }
        return null
    }

    internal fun touchDevice(ctx: Context, deviceId: String) {
        val all = readDevices(ctx)
        var changed = false
        for (i in 0 until all.length()) {
            val d = all.getJSONObject(i)
            if (d.optString("id") == deviceId &&
                System.currentTimeMillis() - d.optLong("lastSeen") > 60_000
            ) {
                d.put("lastSeen", System.currentTimeMillis())
                changed = true
            }
        }
        if (changed) {
            prefs(ctx).edit().putString("devices", all.toString()).apply()
            publish(ctx)
        }
    }

    /** Verify a pairing attempt; on success issue + store a device token. */
    internal fun tryPair(ctx: Context, code: String, deviceName: String): JSONObject? {
        val expected = pairCode
        if (expected == null || System.currentTimeMillis() >= pairExpiresAt) return null
        val ok = MessageDigest.isEqual(
            expected.toByteArray(Charsets.UTF_8), code.trim().toByteArray(Charsets.UTF_8)
        )
        if (!ok) {
            pairTries++
            if (pairTries >= PAIR_MAX_TRIES) pairCode = null
            publish(ctx)
            return null
        }
        pairCode = null // one-time use
        val tokenBytes = ByteArray(32).also { random.nextBytes(it) }
        val token = tokenBytes.joinToString("") { "%02x".format(it) }
        val idBytes = ByteArray(8).also { random.nextBytes(it) }
        val id = idBytes.joinToString("") { "%02x".format(it) }
        val name = deviceName.trim().take(60).ifEmpty { "Máy tính" }
        val all = readDevices(ctx)
        // Re-pairing the same computer name replaces its old token.
        val kept = JSONArray()
        for (i in 0 until all.length()) {
            val d = all.getJSONObject(i)
            if (d.optString("name") != name) kept.put(d)
        }
        kept.put(
            JSONObject()
                .put("id", id).put("name", name)
                .put("tokenHash", sha256Hex(token))
                .put("pairedAt", System.currentTimeMillis())
                .put("lastSeen", System.currentTimeMillis())
        )
        prefs(ctx).edit().putString("devices", kept.toString()).apply()
        publish(ctx)
        Log.i(TAG, "a computer paired")
        return JSONObject().put("token", token).put("deviceId", id)
    }

    internal fun isLocked(acc: String): Boolean = acc in lockedAccs

    internal fun refreshLocked() {
        runCatching {
            val r = Core.callSync("accounts.list") as? JSONObject ?: return
            val arr = r.optJSONArray("accounts") ?: return
            val locked = mutableSetOf<String>()
            for (i in 0 until arr.length()) {
                val a = arr.getJSONObject(i)
                if (a.optBoolean("locked")) locked.add(a.optString("id"))
            }
            lockedAccs = locked
        }
    }

    /** Forward core realtime events to SSE clients (whitelisted fields only). */
    private fun startEventBridge() {
        if (eventsStarted) return
        eventsStarted = true
        scope.launch {
            Core.events.collect { e ->
                val srv = server ?: return@collect
                if (!srv.hasClients()) return@collect
                val mapped = mapEvent(e) ?: return@collect
                srv.broadcast(mapped.toString())
            }
        }
    }

    private fun mapEvent(e: JSONObject): JSONObject? {
        val type = e.optString("type")
        val acc = e.optString("acc")
        val out = JSONObject().put("type", type)
        if (acc.isNotEmpty()) out.put("acc", acc)
        val conv = e.optString("conv")
        if (conv.isNotEmpty()) out.put("conv", conv)
        return when (type) {
            "message", "message_updated" -> {
                if (isLocked(acc)) {
                    // Locked account: signal unread only, never content.
                    JSONObject().put("type", "unread").put("acc", acc)
                } else {
                    val msg = e.optJSONObject("msg") ?: return null
                    out.put("msg", mapMsg(msg))
                }
            }
            "typing" -> out.put("name", e.optString("name"))
            "conv_changed", "unread", "history_loaded", "pins_changed",
            "accounts_changed", "account_state" -> {
                if (type == "accounts_changed" || type == "account_state") refreshLocked()
                out
            }
            "account_error" -> out // no error text forwarded
            else -> null
        }
    }

    // ------------------------------------------------------------ JSON maps
    // Whitelist copies of the core's own JSON shapes (see core/Models.kt).

    internal fun mapAccount(a: JSONObject): JSONObject = copyKeys(
        a, listOf("id", "name", "label", "avatar", "state", "unread", "locked", "active", "broken", "muted")
    ) // phone number deliberately not sent to the computer

    internal fun mapConv(c: JSONObject): JSONObject = copyKeys(
        c, listOf("id", "kind", "title", "avatar", "lastTs", "lastPreview", "unread", "pinned", "muted", "folder")
    )

    internal fun mapMsg(m: JSONObject): JSONObject {
        val out = copyKeys(
            m,
            listOf(
                "id", "rowid", "conv", "sender", "senderName", "senderAvatar", "ts", "kind",
                "body", "status", "recalled", "mine", "pinned", "fmt", "reactions", "myReaction", "fwd"
            )
        )
        m.optJSONObject("reply")?.let { out.put("reply", copyKeys(it, listOf("id", "senderName", "preview"))) }
        m.optJSONObject("attach")?.let { at ->
            val a = copyKeys(at, listOf("name", "size", "mime", "durationMs", "duration"))
            at.optJSONArray("items")?.let { items ->
                val arr = JSONArray()
                for (i in 0 until items.length()) {
                    arr.put(copyKeys(items.getJSONObject(i), listOf("id", "w", "h")))
                }
                a.put("items", arr)
            }
            at.optString("id").takeIf { it.isNotEmpty() }?.let { a.put("id", it) }
            at.optJSONObject("preview")?.let {
                a.put("preview", copyKeys(it, listOf("url", "title", "desc", "host", "image")))
            }
            at.optJSONObject("zaloSticker")?.let {
                a.put("zaloSticker", copyKeys(it, listOf("url", "id")))
            }
            at.optJSONObject("card")?.let {
                a.put("card", copyKeys(it, listOf("title", "desc", "image")))
            }
            out.put("attach", a)
        }
        m.optJSONObject("poll")?.let { p ->
            val poll = copyKeys(p, listOf("id", "question", "multi", "voters"))
            p.optJSONArray("options")?.let { opts ->
                val arr = JSONArray()
                for (i in 0 until opts.length()) {
                    arr.put(copyKeys(opts.getJSONObject(i), listOf("text", "votes", "mine")))
                }
                poll.put("options", arr)
            }
            out.put("poll", poll)
        }
        return out
    }

    private fun copyKeys(src: JSONObject, keys: List<String>): JSONObject {
        val out = JSONObject()
        for (k in keys) if (src.has(k) && !src.isNull(k)) out.put(k, src.get(k))
        return out
    }

    // ---------------------------------------------------------------- server

    private class SseClient(val deviceId: String) {
        val queue = ArrayBlockingQueue<String>(256)
        @Volatile var dead = false
    }

    private class Server(private val ctx: Context) {
        @Volatile var running = false
            private set
        private var socket: ServerSocket? = null
        private val pool = Executors.newCachedThreadPool { r ->
            Thread(r, "zaleha-desktop-conn").apply { isDaemon = true }
        }
        private val gate = Semaphore(64)
        private val sseClients = java.util.Collections.synchronizedSet(mutableSetOf<SseClient>())

        fun start(): String? {
            return try {
                val ss = ServerSocket()
                ss.reuseAddress = true
                ss.bind(java.net.InetSocketAddress(PORT))
                socket = ss
                running = true
                Thread({ acceptLoop(ss) }, "zaleha-desktop-accept").apply { isDaemon = true; start() }
                Log.i(TAG, "desktop sync server listening")
                null
            } catch (t: Throwable) {
                running = false
                "Không mở được cổng $PORT (${t.javaClass.simpleName})"
            }
        }

        fun stop() {
            running = false
            runCatching { socket?.close() }
            synchronized(sseClients) { sseClients.forEach { it.dead = true; it.queue.offer("") } }
            sseClients.clear()
            pool.shutdownNow()
        }

        fun hasClients(): Boolean = sseClients.isNotEmpty()
        fun connectedDeviceCount(): Int = synchronized(sseClients) { sseClients.map { it.deviceId }.toSet().size }

        fun broadcast(json: String) {
            synchronized(sseClients) {
                val it = sseClients.iterator()
                while (it.hasNext()) {
                    val c = it.next()
                    if (c.dead || !c.queue.offer(json)) { c.dead = true; it.remove() }
                }
            }
        }

        fun dropDevice(deviceId: String) {
            synchronized(sseClients) {
                val it = sseClients.iterator()
                while (it.hasNext()) {
                    val c = it.next()
                    if (c.deviceId == deviceId) { c.dead = true; c.queue.offer(""); it.remove() }
                }
            }
            refreshState()
        }

        private fun acceptLoop(ss: ServerSocket) {
            while (running) {
                val client = try {
                    ss.accept()
                } catch (t: Throwable) {
                    break
                }
                if (!gate.tryAcquire()) {
                    runCatching { client.close() }
                    continue
                }
                pool.execute {
                    try {
                        handle(client)
                    } catch (t: Throwable) {
                        // Never log request content; class name only.
                        Log.w(TAG, "connection error: ${t.javaClass.simpleName}")
                    } finally {
                        gate.release()
                        runCatching { client.close() }
                    }
                }
            }
        }

        private fun handle(client: Socket) {
            val remote = client.inetAddress
            if (remote == null || !(remote.isLoopbackAddress || remote.isSiteLocalAddress)) {
                return // LAN only
            }
            client.soTimeout = 30_000
            val input = BufferedInputStream(client.getInputStream())
            val output = BufferedOutputStream(client.getOutputStream())
            val requestLine = readLine(input) ?: return
            val parts = requestLine.split(" ")
            if (parts.size < 2) return
            val method = parts[0].uppercase()
            val target = parts[1]
            val headers = mutableMapOf<String, String>()
            while (true) {
                val line = readLine(input) ?: return
                if (line.isEmpty()) break
                val idx = line.indexOf(':')
                if (idx > 0) headers[line.substring(0, idx).trim().lowercase()] =
                    line.substring(idx + 1).trim()
                if (headers.size > 64) return
            }
            val path = target.substringBefore('?')
            val query = parseQuery(target.substringAfter('?', ""))
            val bodyLen = headers["content-length"]?.toIntOrNull() ?: 0
            if (bodyLen < 0 || bodyLen > 65_536) {
                return json(output, 413, err("Nội dung quá lớn"))
            }
            val body = if (bodyLen > 0) readFully(input, bodyLen) else ByteArray(0)

            when {
                method == "GET" && path == "/" -> html(output)
                method == "GET" && path == "/api/ping" -> {
                    val dev = authenticate(ctx, tokenOf(headers, query))
                    json(
                        output, 200, JSONObject()
                            .put("app", "ZaLEHA").put("api", 1)
                            .put("version", BuildConfig.VERSION_NAME)
                            .put("paired", dev != null)
                            .put("serverTime", System.currentTimeMillis())
                    )
                }
                method == "POST" && path == "/api/pair" -> pair(output, body)
                else -> {
                    val dev = authenticate(ctx, tokenOf(headers, query))
                        ?: return json(output, 401, err("Chưa ghép nối hoặc mã đã bị thu hồi"))
                    touchDevice(ctx, dev.optString("id"))
                    route(output, method, path, query, body, dev)
                }
            }
        }

        private fun tokenOf(headers: Map<String, String>, query: Map<String, String>): String? =
            headers["x-zaleha-token"] ?: query["token"]

        private fun pair(output: OutputStream, body: ByteArray) {
            val req = runCatching { JSONObject(String(body, Charsets.UTF_8)) }.getOrNull()
                ?: return json(output, 400, err("Dữ liệu không hợp lệ"))
            val result = tryPair(ctx, req.optString("code"), req.optString("deviceName"))
            if (result == null) {
                Thread.sleep(800) // slow down guessing
                json(output, 403, err("Mã ghép nối sai hoặc đã hết hạn"))
            } else {
                json(
                    output, 200, result
                        .put("app", "ZaLEHA").put("api", 1)
                        .put("version", BuildConfig.VERSION_NAME)
                )
            }
        }

        private fun route(
            output: OutputStream, method: String, path: String,
            query: Map<String, String>, body: ByteArray, dev: JSONObject,
        ) {
            runCatching { CoreBoot.ensure(ctx) }
            when {
                method == "GET" && path == "/api/accounts" -> {
                    refreshLocked()
                    val r = coreObj("accounts.list") ?: return json(output, 500, err("Lỗi đọc tài khoản"))
                    val arr = JSONArray()
                    val list = r.optJSONArray("accounts") ?: JSONArray()
                    for (i in 0 until list.length()) arr.put(mapAccount(list.getJSONObject(i)))
                    json(
                        output, 200, JSONObject().put("accounts", arr)
                            .put("active", if (r.isNull("active")) JSONObject.NULL else r.optString("active"))
                    )
                }
                method == "GET" && path == "/api/conversations" -> {
                    val acc = query["acc"].orEmpty()
                    if (acc.isEmpty()) return json(output, 400, err("Thiếu acc"))
                    if (isLocked(acc)) return json(output, 423, err("Tài khoản đang khoá trên điện thoại"))
                    val limit = (query["limit"]?.toIntOrNull() ?: 100).coerceIn(1, 500)
                    val offset = (query["offset"]?.toIntOrNull() ?: 0).coerceAtLeast(0)
                    val args = jo(
                        "acc" to acc, "filter" to "messages",
                        "q" to (query["q"] ?: ""), "offset" to offset, "limit" to limit
                    )
                    val list = coreArr("conv.list", args)
                        ?: return json(output, 500, err("Lỗi đọc hội thoại"))
                    val arr = JSONArray()
                    for (i in 0 until list.length()) arr.put(mapConv(list.getJSONObject(i)))
                    json(output, 200, JSONObject().put("conversations", arr).put("hasMore", list.length() >= limit))
                }
                method == "GET" && path == "/api/messages" -> {
                    val acc = query["acc"].orEmpty()
                    val conv = query["conv"].orEmpty()
                    if (acc.isEmpty() || conv.isEmpty()) return json(output, 400, err("Thiếu acc/conv"))
                    if (isLocked(acc)) return json(output, 423, err("Tài khoản đang khoá trên điện thoại"))
                    val limit = (query["limit"]?.toIntOrNull() ?: 50).coerceIn(1, 200)
                    val args = jo("acc" to acc, "conv" to conv, "limit" to limit)
                    query["before"]?.toLongOrNull()?.let { args.put("beforeTs", it) }
                    query["beforeRow"]?.toLongOrNull()?.let { args.put("beforeRow", it) }
                    val page = coreArr("msg.page", args)
                        ?: return json(output, 500, err("Lỗi đọc tin nhắn"))
                    // Core pages newest-first; the computer wants oldest-first.
                    val arr = JSONArray()
                    for (i in page.length() - 1 downTo 0) arr.put(mapMsg(page.getJSONObject(i)))
                    json(output, 200, JSONObject().put("messages", arr).put("hasMore", page.length() >= limit))
                }
                method == "POST" && path == "/api/send" -> {
                    val req = runCatching { JSONObject(String(body, Charsets.UTF_8)) }.getOrNull()
                        ?: return json(output, 400, err("Dữ liệu không hợp lệ"))
                    val acc = req.optString("acc")
                    val conv = req.optString("conv")
                    val text = req.optString("text")
                    if (acc.isEmpty() || conv.isEmpty() || text.isBlank()) {
                        return json(output, 400, err("Thiếu acc/conv/text"))
                    }
                    if (text.length > 10_000) return json(output, 413, err("Tin quá dài"))
                    if (isLocked(acc)) return json(output, 423, err("Tài khoản đang khoá trên điện thoại"))
                    val args = jo(
                        "acc" to acc, "conv" to conv, "text" to text,
                        "fmt" to JSONArray(), "replyTo" to req.optString("replyTo").ifEmpty { null }
                    )
                    val sent = try {
                        Core.callSync("msg.send_rich", args) as? JSONObject
                    } catch (t: Throwable) {
                        return json(output, 502, err(t.message ?: "Không gửi được"))
                    }
                    json(output, 200, JSONObject().put("message", sent?.let { mapMsg(it) } ?: JSONObject()))
                }
                method == "POST" && path == "/api/read" -> {
                    val req = runCatching { JSONObject(String(body, Charsets.UTF_8)) }.getOrNull()
                        ?: return json(output, 400, err("Dữ liệu không hợp lệ"))
                    val acc = req.optString("acc")
                    val conv = req.optString("conv")
                    if (acc.isEmpty() || conv.isEmpty()) return json(output, 400, err("Thiếu acc/conv"))
                    if (isLocked(acc)) return json(output, 423, err("Tài khoản đang khoá trên điện thoại"))
                    runCatching { Core.callSync("conv.open", jo("acc" to acc, "conv" to conv)) }
                    json(output, 200, JSONObject().put("ok", true))
                }
                method == "POST" && path == "/api/typing" -> {
                    val req = runCatching { JSONObject(String(body, Charsets.UTF_8)) }.getOrNull()
                        ?: return json(output, 400, err("Dữ liệu không hợp lệ"))
                    val acc = req.optString("acc")
                    val conv = req.optString("conv")
                    if (acc.isNotEmpty() && conv.isNotEmpty() && !isLocked(acc)) {
                        runCatching { Core.callSync("conv.typing", jo("acc" to acc, "conv" to conv)) }
                    }
                    json(output, 200, JSONObject().put("ok", true))
                }
                method == "GET" && path == "/api/media" -> {
                    val acc = query["acc"].orEmpty()
                    val id = query["id"].orEmpty()
                    if (acc.isEmpty() || id.isEmpty() || id.length > 2048) {
                        return json(output, 400, err("Thiếu acc/id"))
                    }
                    if (isLocked(acc)) return json(output, 423, err("Tài khoản đang khoá trên điện thoại"))
                    val thumb = query["thumb"] != "0"
                    val data = runCatching { Native.mediaBytes(acc, id, thumb) }.getOrNull()
                    if (data == null || data.isEmpty()) {
                        json(output, 404, err("Không có ảnh/tệp này"))
                    } else if (data.size > 32 * 1024 * 1024) {
                        json(output, 413, err("Tệp quá lớn"))
                    } else {
                        bytes(output, 200, data, sniffMime(data))
                    }
                }
                method == "GET" && path == "/api/events" -> sse(output, dev)
                else -> json(output, 404, err("Không có đường dẫn này"))
            }
        }

        private fun sse(output: OutputStream, dev: JSONObject) {
            val client = SseClient(dev.optString("id"))
            sseClients.add(client)
            refreshState()
            try {
                val head = "HTTP/1.1 200 OK\r\n" +
                    "Content-Type: text/event-stream; charset=utf-8\r\n" +
                    "Cache-Control: no-cache\r\nConnection: keep-alive\r\n" +
                    "X-Accel-Buffering: no\r\n\r\n"
                output.write(head.toByteArray(Charsets.UTF_8))
                output.write(": connected\n\n".toByteArray(Charsets.UTF_8))
                output.write(
                    "data: ${JSONObject().put("type", "connected").put("serverTime", System.currentTimeMillis())}\n\n"
                        .toByteArray(Charsets.UTF_8)
                )
                output.flush()
                while (running && !client.dead) {
                    val item = client.queue.poll(25, TimeUnit.SECONDS)
                    if (client.dead) break
                    val chunk = if (item == null) ": ping\n\n" else "data: $item\n\n"
                    output.write(chunk.toByteArray(Charsets.UTF_8))
                    output.flush()
                }
            } catch (t: Throwable) {
                // Client went away; nothing to log.
            } finally {
                client.dead = true
                sseClients.remove(client)
                refreshState()
            }
        }

        private fun coreObj(method: String, args: JSONObject = JSONObject()): JSONObject? =
            runCatching { Core.callSync(method, args) as? JSONObject }.getOrNull()

        private fun coreArr(method: String, args: JSONObject): JSONArray? =
            runCatching { Core.callSync(method, args) as? JSONArray }.getOrNull()

        // ------------------------------------------------------------ HTTP io

        private fun err(msg: String) = JSONObject().put("error", msg)

        private fun statusText(code: Int) = when (code) {
            200 -> "OK"; 400 -> "Bad Request"; 401 -> "Unauthorized"; 403 -> "Forbidden"
            404 -> "Not Found"; 413 -> "Payload Too Large"; 423 -> "Locked"
            500 -> "Internal Server Error"; 502 -> "Bad Gateway"; else -> "OK"
        }

        private fun json(output: OutputStream, code: Int, obj: JSONObject) {
            bytes(output, code, obj.toString().toByteArray(Charsets.UTF_8), "application/json; charset=utf-8")
        }

        private fun bytes(output: OutputStream, code: Int, data: ByteArray, mime: String) {
            val head = "HTTP/1.1 $code ${statusText(code)}\r\n" +
                "Content-Type: $mime\r\nContent-Length: ${data.size}\r\n" +
                "Cache-Control: private, no-store\r\nConnection: close\r\n\r\n"
            output.write(head.toByteArray(Charsets.UTF_8))
            output.write(data)
            output.flush()
        }

        private fun html(output: OutputStream) {
            val page = "<!doctype html><html lang=\"vi\"><meta charset=\"utf-8\">" +
                "<title>ZaLEHA</title><body style=\"font-family:sans-serif;padding:24px\">" +
                "<h2>ZaLEHA — Đồng bộ máy tính</h2>" +
                "<p>Máy chủ đồng bộ đang chạy trên điện thoại này. " +
                "Mở <b>ZaLEHA-Desktop.exe</b> trên máy tính và nhập địa chỉ IP cùng mã ghép nối " +
                "hiển thị trong ZaLEHA → Cài đặt → Đồng bộ với máy tính.</p>" +
                "<p style=\"color:#888\">ZaLEHA · by Le Ha</p></body></html>"
            bytes(output, 200, page.toByteArray(Charsets.UTF_8), "text/html; charset=utf-8")
        }

        private fun sniffMime(b: ByteArray): String = when {
            b.size > 4 && b[0] == 0x89.toByte() && b[1] == 'P'.code.toByte() -> "image/png"
            b.size > 4 && b[0] == 'G'.code.toByte() && b[1] == 'I'.code.toByte() -> "image/gif"
            b.size > 12 && b[0] == 'R'.code.toByte() && b[8] == 'W'.code.toByte() -> "image/webp"
            b.size > 12 && b[4] == 'f'.code.toByte() && b[5] == 't'.code.toByte() -> "video/mp4"
            b.size > 4 && b[0] == '%'.code.toByte() && b[1] == 'P'.code.toByte() -> "application/pdf"
            else -> "image/jpeg"
        }

        private fun readLine(input: InputStream): String? {
            val buf = ByteArrayOutputStream()
            while (true) {
                val c = input.read()
                if (c < 0) return if (buf.size() == 0) null else buf.toString("UTF-8").trimEnd('\r')
                if (c == '\n'.code) return buf.toString("UTF-8").trimEnd('\r')
                buf.write(c)
                if (buf.size() > 16_384) return null
            }
        }

        private fun readFully(input: InputStream, len: Int): ByteArray {
            val data = ByteArray(len)
            var off = 0
            while (off < len) {
                val n = input.read(data, off, len - off)
                if (n < 0) break
                off += n
            }
            return if (off == len) data else data.copyOf(off)
        }

        private fun parseQuery(q: String): Map<String, String> {
            if (q.isEmpty()) return emptyMap()
            val out = mutableMapOf<String, String>()
            for (pair in q.split('&')) {
                if (pair.isEmpty()) continue
                val idx = pair.indexOf('=')
                val k = if (idx < 0) pair else pair.substring(0, idx)
                val v = if (idx < 0) "" else pair.substring(idx + 1)
                out[URLDecoder.decode(k, "UTF-8")] = URLDecoder.decode(v, "UTF-8")
            }
            return out
        }
    }
}
