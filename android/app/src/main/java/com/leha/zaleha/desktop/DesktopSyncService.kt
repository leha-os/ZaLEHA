package com.leha.zaleha.desktop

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
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat
import com.leha.zaleha.MainActivity
import com.leha.zaleha.R
import com.leha.zaleha.core.CoreBoot

/**
 * Foreground service keeping the ZaLEHA Desktop LAN server alive while sync
 * is switched on, so the computer stays connected realtime even when the
 * phone app is in the background. Only runs when the user enabled
 * "Đồng bộ với máy tính" (off by default).
 *
 * COORDINATOR: declare in AndroidManifest.xml (not edited by worker A4):
 *   <service android:name=".desktop.DesktopSyncService"
 *       android:exported="false" android:foregroundServiceType="dataSync" />
 *   <receiver android:name=".desktop.DesktopBootReceiver" android:exported="false">
 *       <intent-filter>
 *           <action android:name="android.intent.action.BOOT_COMPLETED" />
 *           <action android:name="android.intent.action.MY_PACKAGE_REPLACED" />
 *       </intent-filter>
 *   </receiver>
 * Permissions: INTERNET, FOREGROUND_SERVICE, FOREGROUND_SERVICE_DATA_SYNC,
 * RECEIVE_BOOT_COMPLETED and WAKE_LOCK are already in the manifest.
 * ACCESS_WIFI_STATE / ACCESS_NETWORK_STATE are NOT needed (NetworkInterface
 * enumeration + ServerSocket work without them).
 */
class DesktopSyncService : Service() {
    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (!DesktopSync.enabled(this)) {
            stopSelf()
            return START_NOT_STICKY
        }
        val nm = getSystemService(NotificationManager::class.java)
        if (Build.VERSION.SDK_INT >= 26 && nm.getNotificationChannel(CHANNEL) == null) {
            nm.createNotificationChannel(
                NotificationChannel(CHANNEL, "Đồng bộ máy tính", NotificationManager.IMPORTANCE_MIN).apply {
                    description = "Giữ kết nối với ZaLEHA Desktop trên máy tính"
                    setShowBadge(false)
                }
            )
        }
        val open = PendingIntent.getActivity(
            this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE
        )
        val n: Notification = NotificationCompat.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_notify)
            .setContentTitle("ZaLEHA · Đồng bộ máy tính đang bật")
            .setContentText("Máy tính đã ghép nối nhận tin realtime qua Wi-Fi")
            .setOngoing(true)
            .setPriority(NotificationCompat.PRIORITY_MIN)
            .setContentIntent(open)
            .build()
        runCatching {
            if (Build.VERSION.SDK_INT >= 29) {
                startForeground(ID, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
            } else {
                startForeground(ID, n)
            }
        }.onFailure { Log.w(TAG, "startForeground failed: ${it.javaClass.simpleName}") }
        Thread({
            runCatching { CoreBoot.ensure(this) }
                .onFailure { Log.w(TAG, "CoreBoot.ensure failed: ${it.javaClass.simpleName}") }
            DesktopSync.ensureRunning(this)
        }, "zaleha-desktop-service").apply { isDaemon = true; start() }
        return START_STICKY
    }

    override fun onDestroy() {
        DesktopSync.stopServer()
        super.onDestroy()
    }

    companion object {
        private const val TAG = "ZaLEHA-Desktop"
        private const val CHANNEL = "desktop_sync"
        private const val ID = 8 // SyncService uses 7

        fun start(ctx: Context) {
            if (!DesktopSync.enabled(ctx)) return
            runCatching {
                ContextCompat.startForegroundService(ctx, Intent(ctx, DesktopSyncService::class.java))
            }.onFailure { Log.w(TAG, "startForegroundService failed: ${it.javaClass.simpleName}") }
        }
    }
}

/** Restart desktop sync after reboot / app update, if the user left it on. */
class DesktopBootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        when (intent.action) {
            Intent.ACTION_BOOT_COMPLETED, Intent.ACTION_MY_PACKAGE_REPLACED ->
                DesktopSyncService.start(context)
        }
    }
}
