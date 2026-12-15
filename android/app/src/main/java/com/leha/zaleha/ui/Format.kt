package com.leha.zaleha.ui

import java.text.SimpleDateFormat
import java.util.Calendar
import java.util.Date
import java.util.Locale

/** Date/time display: always DD/MM/YYYY (and HH:mm). */
object Fmt {
    private val time = SimpleDateFormat("HH:mm", Locale.US)
    private val date = SimpleDateFormat("dd/MM/yyyy", Locale.US)
    private val full = SimpleDateFormat("dd/MM/yyyy HH:mm", Locale.US)

    fun time(ts: Long): String = synchronized(time) { time.format(Date(ts)) }
    /** Lowercase without Vietnamese diacritics (đ→d) for search. */
    fun fold(t: String): String = java.text.Normalizer.normalize(t.lowercase(), java.text.Normalizer.Form.NFD)
        .replace(Regex("\\p{Mn}+"), "").replace('đ', 'd')
    fun date(ts: Long): String = synchronized(date) { date.format(Date(ts)) }
    fun full(ts: Long): String = synchronized(full) { full.format(Date(ts)) }

    fun sameDay(a: Long, b: Long): Boolean {
        val ca = Calendar.getInstance().apply { timeInMillis = a }
        val cb = Calendar.getInstance().apply { timeInMillis = b }
        return ca.get(Calendar.YEAR) == cb.get(Calendar.YEAR) && ca.get(Calendar.DAY_OF_YEAR) == cb.get(Calendar.DAY_OF_YEAR)
    }

    /** Conversation list: time for today, otherwise the date. */
    fun listStamp(ts: Long): String = if (ts <= 0) "" else if (sameDay(ts, System.currentTimeMillis())) time(ts) else if (sameDay(ts, System.currentTimeMillis() - 86_400_000)) "Hôm qua" else date(ts)

    fun dayHeader(ts: Long): String {
        val now = System.currentTimeMillis()
        return when {
            sameDay(ts, now) -> "Hôm nay"
            sameDay(ts, now - 86_400_000) -> "Hôm qua"
            else -> date(ts)
        }
    }

    fun bytes(n: Long): String = when {
        n >= 1L shl 30 -> "%.1f GB".format(n / (1L shl 30).toDouble())
        n >= 1L shl 20 -> "%.1f MB".format(n / (1L shl 20).toDouble())
        n >= 1L shl 10 -> "%.0f KB".format(n / 1024.0)
        else -> "$n B"
    }

    fun duration(ms: Long): String {
        val s = ms / 1000
        return "%d:%02d".format(s / 60, s % 60)
    }
}
