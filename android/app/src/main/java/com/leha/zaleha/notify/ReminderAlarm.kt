package com.leha.zaleha.notify

import android.app.AlarmManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import com.leha.zaleha.core.Core
import com.leha.zaleha.core.jo
import org.json.JSONArray
import org.json.JSONObject

/** Reminder alarms: exact when Android allows it, inexact fallback otherwise. */
object ReminderAlarm {
    private fun pi(ctx: Context, id: String, r: JSONObject?): PendingIntent {
        val i = Intent(ctx, ReminderReceiver::class.java).setAction("com.leha.zaleha.REMIND.$id")
        if (r != null) {
            i.putExtra("id", id)
            i.putExtra("acc", r.optString("acc"))
            i.putExtra("conv", r.optString("conv"))
            i.putExtra("title", r.optString("title"))
            i.putExtra("text", r.optString("text"))
            i.putExtra("accLabel", r.optString("accLabel"))
        }
        return PendingIntent.getBroadcast(ctx, id.hashCode(), i, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
    }

    fun schedule(ctx: Context, r: JSONObject) {
        val id = r.optString("id").ifEmpty { return }
        val am = ctx.getSystemService(AlarmManager::class.java) ?: return
        if (r.optBoolean("done") || r.optBoolean("deleted")) return cancel(ctx, id)
        val at = r.optLong("at").coerceAtLeast(System.currentTimeMillis() + 5_000)
        val p = pi(ctx, id, r)
        // setAlarmClock is exact and Doze-proof without SCHEDULE_EXACT_ALARM;
        // it is the same mechanism clock apps use, so reminders fire on time.
        val show = PendingIntent.getActivity(
            ctx, id.hashCode() + 7,
            Intent(ctx, com.leha.zaleha.MainActivity::class.java),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val ok = runCatching { am.setAlarmClock(AlarmManager.AlarmClockInfo(at, show), p); true }.getOrDefault(false)
        if (!ok) runCatching { am.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, p) }
    }

    fun cancel(ctx: Context, id: String) {
        val am = ctx.getSystemService(AlarmManager::class.java) ?: return
        runCatching { am.cancel(pi(ctx, id, null)) }
    }

    /** At start/boot: (re)arm every pending reminder. */
    fun rescheduleAll(ctx: Context) {
        val l = runCatching { Core.callSync("remind.list", jo("pending" to true)) as? JSONArray }.getOrNull() ?: return
        for (i in 0 until l.length()) l.optJSONObject(i)?.let { schedule(ctx, it) }
    }
}

class ReminderReceiver : BroadcastReceiver() {
    override fun onReceive(ctx: Context, intent: Intent) {
        val id = intent.getStringExtra("id") ?: return
        Notifier.show(
            ctx, id.hashCode(), intent.getStringExtra("acc") ?: "", intent.getStringExtra("conv") ?: "",
            "⏰ ${intent.getStringExtra("title").orEmpty()}", intent.getStringExtra("text").orEmpty(), intent.getStringExtra("accLabel").orEmpty(),
        )
    }
}
