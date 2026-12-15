package com.leha.zaleha.call

import android.app.PendingIntent
import android.graphics.Bitmap
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow

/**
 * Incoming Zalo call awareness — the strongest legitimate alternative to
 * in-app calling. ZaLEHA cannot ring or carry a Zalo call (closed protocol,
 * no public call API, and extracting Zalo's APK code is not an option).
 * With the user's explicit Notification-access grant, we watch the official
 * Zalo app's own incoming-call notification and surface a heads-up banner;
 * answering always happens inside Zalo via its own notification intent.
 * No fake ringing: no sound, no vibration of our own.
 */
data class IncomingZaloCall(
    /** StatusBarNotification key, to match removal. */
    val key: String,
    val caller: String,
    val subtitle: String,
    val video: Boolean,
    val postedAt: Long,
    /** Zalo's own tap intent — opens its incoming-call screen. */
    val openIntent: PendingIntent?,
    /** Zalo's own decline action, only when the notification carries one. */
    val declineIntent: PendingIntent?,
    val avatar: Bitmap?,
)

object IncomingCallState {
    private val _current = MutableStateFlow<IncomingZaloCall?>(null)
    val current: StateFlow<IncomingZaloCall?> = _current

    fun show(call: IncomingZaloCall) {
        _current.value = call
    }

    fun clear(key: String? = null) {
        if (key == null || _current.value?.key == key) _current.value = null
    }
}

private val INCOMING_MARKERS = listOf(
    "cuộc gọi đến", "cuộc gọi video đến", "đang gọi cho bạn", "đang gọi đến",
    "incoming call", "incoming video call", "is calling", "calling you",
)
private val EXCLUDE_MARKERS = listOf(
    // Missed / ended / outgoing / already-in-call notifications are not
    // incoming calls and must never raise a banner.
    "cuộc gọi nhỡ", "missed call", "cuộc gọi đã kết thúc", "call ended",
    "cuộc gọi đi", "outgoing", "đang trong cuộc gọi", "cuộc gọi đang diễn ra",
    "in call", "đã từ chối", "declined",
)

/**
 * Is this official-Zalo notification an incoming voice/video call?
 * Strong signals, in order: a full-screen intent on a call-category
 * notification (how Android calling apps ring), or explicit incoming-call
 * wording. Category alone is not enough — the ongoing-call notification
 * shares it.
 */
internal fun isIncomingZaloCall(
    category: String?,
    title: String,
    text: String,
    hasFullScreenIntent: Boolean,
): Boolean {
    val hay = "$title $text".lowercase()
    if (EXCLUDE_MARKERS.any { it in hay }) return false
    val wording = INCOMING_MARKERS.any { it in hay }
    val callCategory = category == android.app.Notification.CATEGORY_CALL
    return wording || (callCategory && hasFullScreenIntent)
}

internal fun isVideoCall(title: String, text: String): Boolean =
    "video" in "$title $text".lowercase()

/** Caller display name from the notification, never a generic app label. */
internal fun callerName(title: String, text: String): String {
    val t = title.trim()
    val generic = t.isBlank() || t.equals("Zalo", ignoreCase = true) ||
        "cuộc gọi" in t.lowercase() || "incoming" in t.lowercase()
    if (!generic) return t
    // "Nguyễn Văn A đang gọi cho bạn" -> "Nguyễn Văn A"
    val cut = listOf(" đang gọi", " is calling").firstNotNullOfOrNull { marker ->
        text.indexOf(marker, ignoreCase = true).takeIf { it > 0 }
    }
    if (cut != null) return text.substring(0, cut).trim()
    return "Cuộc gọi Zalo"
}

internal fun isDeclineAction(actionTitle: String): Boolean {
    val t = actionTitle.lowercase()
    return listOf("từ chối", "decline", "reject", "không nghe").any { it in t }
}
