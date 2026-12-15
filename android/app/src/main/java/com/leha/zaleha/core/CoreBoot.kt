package com.leha.zaleha.core

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import com.leha.zaleha.ZaLehaApp
import com.leha.zaleha.notify.Notifier
import org.json.JSONObject
import java.util.TimeZone

/**
 * Starts the Rust core once per process, whoever comes first (UI or the
 * background service). Blocking: call from a background thread.
 */
object CoreBoot {
    @Volatile var started = false
        private set

    @Synchronized
    fun ensure(ctx: Context) {
        if (started) return
        val app = ctx.applicationContext as ZaLehaApp
        val keys = JSONObject(app.vault.accountKeys()).toString()
        val r = JSONObject(Native.init(app.filesDir.absolutePath + "/core", app.vault.masterKey(), keys))
        if (!r.optBoolean("ok")) throw CoreException(r.optString("error", "init"))
        val offsetMin = TimeZone.getDefault().getOffset(System.currentTimeMillis()) / 60_000
        runCatching { Core.callSync("sys.tz", jo("offsetMin" to offsetMin)) }
        Core.startEventPump { e -> Notifier.onEvent(app, e) }
        watchNetwork(app)
        started = true
        Thread { com.leha.zaleha.notify.ReminderAlarm.rescheduleAll(app) }.start()
    }

    /** Reconnect offline accounts as soon as the network comes back. */
    private fun watchNetwork(ctx: Context) {
        val cm = ctx.getSystemService(ConnectivityManager::class.java) ?: return
        var last = 0L
        runCatching {
            cm.registerDefaultNetworkCallback(object : ConnectivityManager.NetworkCallback() {
                override fun onAvailable(network: Network) {
                    val now = System.currentTimeMillis()
                    if (now - last < 3_000) return
                    last = now
                    Thread({
                        Thread.sleep(1_500)
                        runCatching { Core.callSync("net.changed") }
                    }, "zaleha-net").start()
                }
            })
        }
    }
}
