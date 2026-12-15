package com.leha.zaleha.service

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import android.provider.Settings
import android.util.Log
import android.net.Uri
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat
import com.leha.zaleha.MainActivity
import com.leha.zaleha.R
import com.leha.zaleha.ZaLehaApp
import com.leha.zaleha.core.CoreBoot

/**
 * Foreground service that keeps every account's socket alive and lets the
 * CRM scheduler send on time while the app is in background.
 */
class SyncService : Service() {
    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val nm = getSystemService(NotificationManager::class.java)
        if (Build.VERSION.SDK_INT >= 26 && nm.getNotificationChannel(CHANNEL) == null) {
            nm.createNotificationChannel(NotificationChannel(CHANNEL, "Kết nối nền", NotificationManager.IMPORTANCE_MIN).apply {
                description = "Giữ kết nối các tài khoản và chạy lịch gửi tin CRM"
                setShowBadge(false)
            })
        }
        val open = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        val n: Notification = NotificationCompat.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_notify)
            .setContentTitle("ZaLEHA đang chạy nền")
            .setContentText("Nhận tin và gửi lịch CRM đúng giờ")
            .setOngoing(true)
            .setPriority(NotificationCompat.PRIORITY_MIN)
            .setContentIntent(open)
            .build()
        // Never fail silently: a rejected startForeground (type/background
        // restrictions) is the difference between "sync lỗi" and a diagnosis.
        // Log only the exception class — no session/account data.
        runCatching {
            if (Build.VERSION.SDK_INT >= 29) startForeground(ID, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC) else startForeground(ID, n)
        }.onFailure { Log.w(TAG, "startForeground failed: ${it.javaClass.simpleName}") }
        Thread({
            runCatching { CoreBoot.ensure(this) }
                .onFailure { Log.w(TAG, "CoreBoot.ensure failed: ${it.javaClass.simpleName}") }
        }, "zaleha-boot").start()
        return START_STICKY
    }

    companion object {
        private const val TAG = "ZaLEHA-Sync"
        private const val CHANNEL = "sync"
        private const val ID = 7
        private const val MIGRATED_217 = "bg_migrated_217"

        private fun prefs(ctx: Context) = ctx.getSharedPreferences("app", Context.MODE_PRIVATE)

        /**
         * One-time 2.17 migration: installs that persisted bg=false (keep-alive
         * toggle OFF) never started this service, so sockets died with the app
         * and sync looked broken. Force bg=true once; after the flag is set the
         * user's own toggle is respected again.
         */
        private fun migrate217(ctx: Context) {
            val p = prefs(ctx)
            if (!p.contains(MIGRATED_217)) {
                p.edit().putBoolean("bg", true).putBoolean(MIGRATED_217, true).apply()
                Log.i(TAG, "keep-alive migrated to ON for 2.17")
            }
        }

        fun enabled(ctx: Context): Boolean {
            migrate217(ctx)
            return prefs(ctx).getBoolean("bg", true)
        }

        fun setEnabled(ctx: Context, on: Boolean) {
            // An explicit toggle is a user choice: mark migrated so the
            // one-time migration can never override it later.
            prefs(ctx).edit().putBoolean("bg", on).putBoolean(MIGRATED_217, true).apply()
            if (on) start(ctx) else ctx.stopService(Intent(ctx, SyncService::class.java))
        }

        fun start(ctx: Context) {
            if (!enabled(ctx)) return
            if ((ctx.applicationContext as ZaLehaApp).vault.accountKeys().isEmpty()) return
            runCatching { ContextCompat.startForegroundService(ctx, Intent(ctx, SyncService::class.java)) }
                .onFailure { Log.w(TAG, "startForegroundService failed: ${it.javaClass.simpleName}") }
        }

        fun ignoringBattery(ctx: Context): Boolean =
            ctx.getSystemService(PowerManager::class.java).isIgnoringBatteryOptimizations(ctx.packageName)

        /** Ask the system to exclude the app from battery optimization. */
        fun requestBatteryExemption(ctx: Context) {
            val i = Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:" + ctx.packageName))
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            runCatching { ctx.startActivity(i) }.onFailure {
                runCatching { ctx.startActivity(Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
            }
        }
    }
}

/** Restart the background service after reboot / app update. */
class BootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        when (intent.action) {
            Intent.ACTION_BOOT_COMPLETED, Intent.ACTION_MY_PACKAGE_REPLACED -> SyncService.start(context)
        }
    }
}
