package com.leha.zaleha

import android.app.Application
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.ProcessLifecycleOwner
import com.leha.zaleha.notify.Notifier
import com.leha.zaleha.security.KeyVault

class ZaLehaApp : Application() {
    lateinit var vault: KeyVault
        private set

    override fun onCreate() {
        super.onCreate()
        instance = this
        if (android.os.Build.VERSION.SDK_INT >= 28 && Application.getProcessName() in listOf("$packageName:mobile", "$packageName:ctdo")) return
        vault = KeyVault(this)
        Notifier.init(this)
        ProcessLifecycleOwner.get().lifecycle.addObserver(object : DefaultLifecycleObserver {
            override fun onStart(owner: LifecycleOwner) {
                UiState.foreground = true
                // Take the realtime socket back if another device was using this account.
                Thread { runCatching { com.leha.zaleha.core.Core.callSync("app.foreground") } }.start()
            }

            override fun onStop(owner: LifecycleOwner) {
                UiState.foreground = false
                UiState.backgroundedAt = System.currentTimeMillis()
            }
        })
    }

    companion object {
        lateinit var instance: ZaLehaApp
            private set
    }
}

/** Process-wide UI facts the notifier needs (read from the event thread). */
object UiState {
    @Volatile var foreground = false
    @Volatile var backgroundedAt = 0L
    @Volatile var openAcc: String? = null
    @Volatile var openConv: String? = null
    @Volatile var lockedAccounts: Set<String> = emptySet()
}
