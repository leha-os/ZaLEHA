package com.leha.zaleha.call

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.Canvas
import android.os.Build
import android.service.notification.NotificationListenerService
import android.service.notification.StatusBarNotification
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import com.leha.zaleha.R
import com.leha.zaleha.ui.screens.ZALO_PKG

/**
 * Watches ONLY the official Zalo app's notifications, and only after the
 * user grants Notification access in system Settings (see
 * [ZaloCallAccessCard]). On an incoming Zalo voice/video call it raises a
 * silent heads-up banner (Zalo itself is already ringing — we add no sound
 * or vibration, never fake ringing) whose actions are Zalo's own
 * notification intents: open Zalo's call screen, and decline only if Zalo's
 * notification itself offers a decline action.
 *
 * Coordinator: register in AndroidManifest.xml (see A3 report for the exact
 * <service> entry + USE_FULL_SCREEN_INTENT permission).
 */
class ZaloCallListenerService : NotificationListenerService() {

    override fun onNotificationPosted(sbn: StatusBarNotification) {
        if (sbn.packageName != ZALO_PKG) return
        val n = sbn.notification ?: return
        val extras = n.extras
        val title = extras?.getCharSequence(Notification.EXTRA_TITLE)?.toString().orEmpty()
        val text = listOf(
            extras?.getCharSequence(Notification.EXTRA_BIG_TEXT)?.toString(),
            extras?.getCharSequence(Notification.EXTRA_TEXT)?.toString(),
            extras?.getCharSequence(Notification.EXTRA_SUB_TEXT)?.toString(),
        ).firstOrNull { !it.isNullOrBlank() }.orEmpty()
        if (!isIncomingZaloCall(n.category, title, text, n.fullScreenIntent != null)) {
            // The same notification morphed into missed/ended: drop the banner.
            if (IncomingCallState.current.value?.key == sbn.key) dismiss()
            return
        }
        val decline = n.actions?.firstOrNull { a ->
            isDeclineAction(a.title?.toString().orEmpty())
        }?.actionIntent
        val call = IncomingZaloCall(
            key = sbn.key,
            caller = callerName(title, text),
            subtitle = text,
            video = isVideoCall(title, text),
            postedAt = sbn.postTime,
            openIntent = n.contentIntent,
            declineIntent = decline,
            avatar = largeIconBitmap(n),
        )
        val isUpdate = IncomingCallState.current.value?.key == sbn.key
        IncomingCallState.show(call)
        // Zalo updates its call notification while ringing; re-notifying on
        // every update would re-trigger the heads-up/full-screen each time.
        if (!isUpdate) postHeadsUp(call)
    }

    override fun onNotificationRemoved(sbn: StatusBarNotification) {
        if (sbn.packageName != ZALO_PKG) return
        if (IncomingCallState.current.value?.key == sbn.key) dismiss()
    }

    override fun onListenerDisconnected() {
        dismiss()
        super.onListenerDisconnected()
    }

    private fun dismiss() {
        IncomingCallState.clear()
        runCatching { NotificationManagerCompat.from(this).cancel(NOTIF_ID) }
    }

    private fun postHeadsUp(call: IncomingZaloCall) {
        if (Build.VERSION.SDK_INT >= 33 &&
            ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS) !=
            PackageManager.PERMISSION_GRANTED
        ) return
        val nm = getSystemService(NotificationManager::class.java) ?: return
        nm.createNotificationChannel(
            NotificationChannel(CHANNEL, "Cuộc gọi Zalo đến", NotificationManager.IMPORTANCE_HIGH).apply {
                description = "Báo khi có cuộc gọi Zalo đến (nghe trong Zalo)"
                setSound(null, null) // Zalo rings; we never fake ringing.
                enableVibration(false)
            },
        )
        val bannerIntent = PendingIntent.getActivity(
            this, NOTIF_ID,
            Intent(this, IncomingCallActivity::class.java)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val kind = if (call.video) "Cuộc gọi video Zalo đến" else "Cuộc gọi Zalo đến"
        val builder = NotificationCompat.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_notify)
            .setContentTitle(call.caller)
            .setContentText("$kind — bấm để mở Zalo nghe")
            .setCategory(NotificationCompat.CATEGORY_CALL)
            .setPriority(NotificationCompat.PRIORITY_MAX)
            .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
            .setOngoing(true)
            .setAutoCancel(false)
            .setSound(null)
            .setVibrate(longArrayOf(0L))
            .setContentIntent(call.openIntent ?: bannerIntent)
            .setFullScreenIntent(bannerIntent, true)
        call.avatar?.let { builder.setLargeIcon(it) }
        // Actions are Zalo's own intents, fired only on the user's tap.
        call.openIntent?.let {
            builder.addAction(R.drawable.ic_notify, "Mở Zalo để nghe", it)
        }
        call.declineIntent?.let {
            builder.addAction(R.drawable.ic_notify, "Từ chối", it)
        }
        runCatching { NotificationManagerCompat.from(this).notify(NOTIF_ID, builder.build()) }
    }

    private fun largeIconBitmap(n: Notification): Bitmap? {
        // Extras bitmap first (older Zalo), then the Icon (API 26+).
        @Suppress("DEPRECATION")
        (n.extras?.getParcelable<Bitmap>(Notification.EXTRA_LARGE_ICON))?.let { return it }
        return runCatching {
            val drawable = n.getLargeIcon()?.loadDrawable(this) ?: return null
            val w = drawable.intrinsicWidth.coerceIn(1, 512)
            val h = drawable.intrinsicHeight.coerceIn(1, 512)
            Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888).also { bmp ->
                val canvas = Canvas(bmp)
                drawable.setBounds(0, 0, canvas.width, canvas.height)
                drawable.draw(canvas)
            }
        }.getOrNull()
    }

    companion object {
        private const val CHANNEL = "zalo_calls"
        private const val NOTIF_ID = 7701
    }
}
