package com.leha.zaleha.notify

import android.Manifest
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import com.leha.zaleha.MainActivity
import com.leha.zaleha.R
import com.leha.zaleha.UiState
import org.json.JSONObject

/** Message notifications. Every notification names the account it belongs to. */
object Notifier {
    private const val CHANNEL = "messages"
    private const val CHANNEL_CRM = "crm"
    const val EXTRA_ACC = "acc"
    const val EXTRA_CONV = "conv"
    const val EXTRA_CRM = "crm_tab"

    fun init(ctx: Context) {
        val nm = ctx.getSystemService(NotificationManager::class.java)
        nm.createNotificationChannel(
            NotificationChannel(CHANNEL, "Tin nhắn", NotificationManager.IMPORTANCE_HIGH).apply {
                description = "Tin nhắn mới của các tài khoản"
            }
        )
        nm.createNotificationChannel(
            NotificationChannel(CHANNEL_CRM, "CRM & báo cáo tự động", NotificationManager.IMPORTANCE_HIGH).apply {
                description = "Nhắc sinh nhật cần duyệt, báo cáo tin đã gửi tự động"
            }
        )
    }

    /** CRM reminders/reports: tapping opens the account's CRM screen on the right tab. */
    private fun onCrm(ctx: Context, e: JSONObject) {
        if (Build.VERSION.SDK_INT >= 33 &&
            ContextCompat.checkSelfPermission(ctx, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) return
        val acc = e.optString("acc")
        val accLabel = e.optString("accLabel")
        val kind = e.optString("kind")
        val text = e.optString("text")
        val intent = Intent(ctx, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP
            putExtra(EXTRA_ACC, acc)
            putExtra(EXTRA_CRM, when (kind) { "birthday", "calendar" -> kind; else -> "log" })
        }
        // Unique id per report: a birthday notice must not overwrite (or be
        // overwritten by) the next CRM report.
        val req = ("crm" + acc + kind + System.currentTimeMillis()).hashCode()
        val pi = PendingIntent.getActivity(ctx, req, intent, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
        val n = NotificationCompat.Builder(ctx, CHANNEL_CRM)
            .setSmallIcon(R.drawable.ic_notify)
            .setContentTitle(when (kind) { "birthday" -> "Sinh nhật · $accLabel"; "calendar" -> "Lịch cá nhân · $accLabel"; else -> "Báo cáo · $accLabel" })
            .setContentText(text)
            .setSubText("Tài khoản: $accLabel")
            .setStyle(NotificationCompat.BigTextStyle().bigText(text))
            .setAutoCancel(true)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setContentIntent(pi)
            .build()
        runCatching { NotificationManagerCompat.from(ctx).notify(req, n) }
    }

    /** Simple notification that opens a chat (reminders, receipt read by AI). */
    fun show(ctx: Context, req: Int, acc: String, conv: String, title: String, text: String, accLabel: String) {
        if (Build.VERSION.SDK_INT >= 33 &&
            ContextCompat.checkSelfPermission(ctx, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) return
        val intent = Intent(ctx, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP
            putExtra(EXTRA_ACC, acc)
            if (conv.isNotEmpty()) putExtra(EXTRA_CONV, conv)
        }
        val pi = PendingIntent.getActivity(ctx, req, intent, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
        val locked = acc in UiState.lockedAccounts
        val n = NotificationCompat.Builder(ctx, CHANNEL_CRM)
            .setSmallIcon(R.drawable.ic_notify)
            .setContentTitle(if (locked) "ZaLEHA" else title)
            .setContentText(if (locked) "Bạn có lời nhắc" else text)
            .apply { if (accLabel.isNotBlank()) setSubText("Tài khoản: $accLabel") }
            .setStyle(NotificationCompat.BigTextStyle().bigText(if (locked) "Bạn có lời nhắc" else text))
            .setAutoCancel(true)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setContentIntent(pi)
            .build()
        runCatching { NotificationManagerCompat.from(ctx).notify(req, n) }
    }

    fun onEvent(ctx: Context, e: JSONObject) {
        if (e.optString("type") == "crm_notify") return onCrm(ctx, e)
        if (e.optString("type") == "reminder_set") { e.optJSONObject("reminder")?.let { ReminderAlarm.schedule(ctx, it) }; return }
        if (e.optString("type") == "crm_notice") {
            return show(ctx, ("notice" + e.optString("conv") + System.currentTimeMillis()).hashCode(), e.optString("acc"), e.optString("conv"),
                e.optString("title"), e.optString("text"), e.optString("accLabel"))
        }
        if (e.optString("type") != "message" || !e.optBoolean("notify")) return
        val acc = e.optString("acc")
        val conv = e.optString("conv")
        if (UiState.foreground && UiState.openAcc == acc && UiState.openConv == conv) return
        if (Build.VERSION.SDK_INT >= 33 &&
            ContextCompat.checkSelfPermission(ctx, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) return
        val accLabel = e.optString("accLabel")
        val locked = acc in UiState.lockedAccounts
        val title = if (locked) "ZaLEHA" else e.optString("title")
        val text = if (locked) "Bạn có tin nhắn mới" else e.optString("text")
        val intent = Intent(ctx, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP
            putExtra(EXTRA_ACC, acc)
            putExtra(EXTRA_CONV, conv)
        }
        val req = (acc + conv).hashCode()
        val pi = PendingIntent.getActivity(ctx, req, intent, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
        // Chat style: each line shows who wrote it (group notifications name the sender).
        val sender = if (locked) "" else e.optString("sender")
        val group = e.optBoolean("group") && !locked
        val line = Line(if (sender.isBlank()) title else sender, text, System.currentTimeMillis())
        val lines = synchronized(history) { history.getOrPut(req) { ArrayDeque() }.apply { addLast(line); while (size > 6) removeFirst() }.toList() }
        val me = androidx.core.app.Person.Builder().setName("Tôi · $accLabel").build()
        val style = NotificationCompat.MessagingStyle(me).also { st ->
            if (group) { st.conversationTitle = "${e.optString("convTitle").ifBlank { title }} · $accLabel"; st.isGroupConversation = true }
            else st.conversationTitle = "$title · $accLabel"
            lines.forEach { l -> st.addMessage(l.text, l.ts, androidx.core.app.Person.Builder().setName(l.who).build()) }
        }
        val n = NotificationCompat.Builder(ctx, CHANNEL)
            .setSmallIcon(R.drawable.ic_notify)
            .setContentTitle(title)
            .setContentText(if (group && sender.isNotBlank()) "$sender: $text" else text)
            .setSubText("Tài khoản: $accLabel")
            .setStyle(if (locked) NotificationCompat.BigTextStyle().bigText(text).setSummaryText("Tài khoản: $accLabel") else style)
            .setGroup("acc_$acc")
            .setAutoCancel(true)
            .setCategory(NotificationCompat.CATEGORY_MESSAGE)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setContentIntent(pi)
            .build()
        runCatching { NotificationManagerCompat.from(ctx).notify(req, n) }
    }

    private data class Line(val who: String, val text: String, val ts: Long)
    private val history = HashMap<Int, ArrayDeque<Line>>()

    fun cancelFor(ctx: Context, acc: String, conv: String) {
        synchronized(history) { history.remove((acc + conv).hashCode()) }
        NotificationManagerCompat.from(ctx).cancel((acc + conv).hashCode())
    }
}
