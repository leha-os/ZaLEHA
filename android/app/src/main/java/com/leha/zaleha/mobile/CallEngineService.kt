package com.leha.zaleha.mobile

import android.app.Application
import android.app.Service
import android.content.Intent
import android.os.*
import android.system.Os
import java.io.File
import java.util.Locale
import java.util.concurrent.atomic.AtomicBoolean

/** Owns only the local media engine. No Android activity runs in this process. */
class CallEngineService : Service() {
    private val started = AtomicBoolean()
    private val inbox by lazy {
        Messenger(Handler(Looper.getMainLooper()) { request ->
            val reply = request.replyTo ?: return@Handler true
            val id = request.data.getString("id").orEmpty()
            val token = request.data.getString("token").orEmpty()
            if (!id.matches(Regex("[a-f0-9]{64}")) || !token.matches(Regex("[a-f0-9]{64}")) ||
                !started.compareAndSet(false, true)) {
                runCatching { reply.send(Message.obtain()) }
                return@Handler true
            }
            Thread {
                var stage = 1
                val port = runCatching {
                    val dir = File(noBackupFilesDir, "calls_$id")
                    check(dir.isDirectory || dir.mkdirs())
                    Os.setenv("TMPDIR", cacheDir.path, true)
                    stage = 2
                    for (name in listOf("ffmpeg", "ffprobe")) {
                        val bin = File(applicationInfo.nativeLibraryDir, "lib$name.so")
                        check(bin.canExecute())
                        Os.setenv(name.uppercase(Locale.ROOT) + "_BIN", bin.path, true)
                    }
                    stage = 3
                    val engine = MobileEngine
                    reply.send(Message.obtain().apply { what = 1 })
                    engine.start(dir.path, token)
                }.getOrDefault(0)
                runCatching { reply.send(Message.obtain().apply { arg1 = port; arg2 = stage }) }
            }.start()
            true
        })
    }
    override fun onBind(intent: Intent): IBinder = inbox.binder
    override fun onDestroy() {
        super.onDestroy()
        // Drop media threads, sockets and in-memory credentials only in the dedicated service.
        if (Build.VERSION.SDK_INT >= 28 && Application.getProcessName() == "$packageName:mobile")
            android.os.Process.killProcess(android.os.Process.myPid())
    }
}
