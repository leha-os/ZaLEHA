package com.leha.zaleha.ui.screens

import android.content.Context
import android.content.Intent
import android.net.Uri

internal const val ZALO_PKG = "com.zing.zalo"

/**
 * Honest limit, verbatim for About/Settings/report: ZaLEHA cannot ring or
 * carry a Zalo call itself. Outgoing = one tap into Zalo's call screen;
 * incoming = awareness from Zalo's own notification (user-granted
 * Notification access), answered inside Zalo. No fake ringing, ever.
 */
internal const val CALL_LIMIT_TEXT =
    "ZaLEHA không tự nghe/gọi Zalo được (Zalo không mở giao thức gọi cho app khác). " +
        "Bấm gọi sẽ mở thẳng màn hình gọi của Zalo; có cuộc gọi đến, ZaLEHA chỉ báo " +
        "và mở Zalo để bạn nghe — cuộc gọi luôn diễn ra trong Zalo chính thức."

/**
 * One-tap call handoff to the official Zalo app.
 *
 * ZaLEHA cannot place or receive Zalo calls itself (closed protocol, no public
 * call API), so tapping call must land the user on Zalo's own call screen.
 * The documented-by-usage deep link is `zalo://call/<phone>` with the phone in
 * international format without '+' (e.g. 84xxxxxxxxx for Vietnam). The old code
 * opened `zalo://conversation?uid=...` first, which only opens the chat — the
 * call never started ("vẫn không nghe gọi tại app được").
 *
 * Chain (1-1, Zalo installed), first intent that starts wins:
 *   video only, BEST-EFFORT / UNVERIFIED on device (no documented video
 *   variant exists): zalo://call/<phone>?video=1, then zalo://videocall/<phone>
 *   (or zalo://call?uid=<uid>&video=1 when no phone is known). If Zalo ignores
 *   the video hint the voice call link below still starts a call and the user
 *   can enable the camera in Zalo; a toast says so.
 *   1. zalo://call/<84phone>            (direct call screen)
 *   2. zalo://call?uid=<uid>            (undocumented guess, phone unknown/hidden)
 *   3. zalo://conversation?uid=<uid>    (chat open; toast tells user to tap call)
 *   4. https://zalo.me/<84phone>        (profile/chat; same toast)
 *   5. Zalo launch intent               (toast: find the person, tap call)
 * `tel:` dialling is used ONLY when Zalo is not installed at all — never as a
 * silent substitute for a Zalo call when Zalo is present but a link failed.
 *
 * Caveat: startActivity() succeeding only proves Zalo accepted the intent,
 * not that it honoured the deep link. The video variants and the uid/group
 * variants are unverified until tested on a real device with Zalo installed.
 */
private enum class CallOutcome { DIRECT, VOICE_DOWNGRADE, CONVERSATION, ZALO_HOME }

/** "0901 234 567" / "+84 901…" / "0084…" -> "84901…"; other countries keep digits. */
internal fun normalizeCallPhone(raw: String): String {
    var d = raw.filter { it.isDigit() }
    if (d.startsWith("00")) d = d.drop(2)
    // "+84 0901…" (country code AND trunk 0) is a common stored form.
    if (d.startsWith("840") && d.length == 12) d = "84" + d.drop(3)
    return when {
        d.startsWith("84") -> d
        d.startsWith("0") && d.length >= 9 -> "84" + d.drop(1)
        else -> d
    }
}

private fun zaloView(uri: String): Intent =
    Intent(Intent.ACTION_VIEW, Uri.parse(uri)).setPackage(ZALO_PKG)
        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)

private fun tryStart(ctx: Context, intent: Intent): Boolean =
    runCatching { ctx.startActivity(intent); true }.getOrDefault(false)

internal fun handoffZaloCall(
    ctx: Context,
    conv: String,
    title: String,
    video: Boolean,
    rawPhone: String,
    toast: (String) -> Unit,
) {
    val kind = if (video) "gọi video" else "gọi thoại"
    val who = title.trim().ifBlank { "người này" }
    val isGroup = conv.startsWith("g_") ||
        (conv.length > 1 && conv.startsWith("g") && conv.drop(1).all { it.isDigit() })
    val uid = conv.removePrefix("u_")
        .takeIf { it.isNotBlank() && it.all { c -> c.isDigit() } }
    val gid = if (isGroup) {
        conv.removePrefix("g_").removePrefix("g")
            .takeIf { it.isNotBlank() && it.all { c -> c.isDigit() } }
    } else {
        null
    }
    // Too-short/garbled numbers must not reach zalo://call/<junk>: Zalo would
    // accept the intent, show an error, and the rest of the chain never runs.
    // A Vietnamese number must be exactly 84 + 9 digits; anything else with
    // an 84 prefix is garbled and must not swallow the fallback chain.
    val phone = normalizeCallPhone(rawPhone).takeIf {
        it.length in 10..15 && (!it.startsWith("84") || it.length == 11)
    }

    val pm = ctx.packageManager
    // Manifest already declares <queries><package com.zing.zalo>, so this is
    // visible on Android 11+; a disabled Zalo counts as not installed.
    val zaloInstalled = runCatching {
        pm.getPackageInfo(ZALO_PKG, 0).applicationInfo?.enabled != false
    }.getOrDefault(false)

    if (!zaloInstalled) {
        // Only here is a plain phone call an honest fallback.
        val dialed = if (!isGroup && phone != null) {
            val local = if (phone.startsWith("84") && phone.length == 11) {
                "0" + phone.drop(2)
            } else {
                "+$phone"
            }
            tryStart(
                ctx,
                Intent(Intent.ACTION_DIAL, Uri.parse("tel:$local"))
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
            )
        } else {
            false
        }
        toast(
            when {
                dialed -> "Chưa cài Zalo trên máy này — cài Zalo để $kind; đã mở quay số thường"
                isGroup -> "Chưa cài Zalo trên máy này — cài Zalo để gọi nhóm"
                else -> "Chưa cài Zalo trên máy này — cài Zalo để gọi"
            },
        )
        return
    }

    if (isGroup) {
        // No 1-1 call link exists for a group; open Zalo (group deep links are
        // undocumented guesses) and say plainly what to tap next.
        val opened = listOfNotNull(
            gid?.let { zaloView("zalo://conversation?gid=$it") },
            gid?.let { zaloView("zalo://group?gid=$it") },
            pm.getLaunchIntentForPackage(ZALO_PKG)
                ?.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
        ).any { tryStart(ctx, it) }
        toast(
            if (opened) {
                "Gọi nhóm chỉ thực hiện trong Zalo — đã mở Zalo, vào nhóm $who và bấm biểu tượng $kind"
            } else {
                "Không mở được Zalo để $kind nhóm $who"
            },
        )
        return
    }

    val attempts = buildList {
        if (video) {
            // Best-effort, unverified: no documented Zalo video-call deep link.
            phone?.let { add(zaloView("zalo://call/$it?video=1") to CallOutcome.DIRECT) }
            phone?.let { add(zaloView("zalo://videocall/$it") to CallOutcome.DIRECT) }
            if (phone == null) {
                uid?.let { add(zaloView("zalo://call?uid=$it&video=1") to CallOutcome.DIRECT) }
            }
        }
        val voiceOutcome = if (video) CallOutcome.VOICE_DOWNGRADE else CallOutcome.DIRECT
        phone?.let { add(zaloView("zalo://call/$it") to voiceOutcome) }
        uid?.let { add(zaloView("zalo://call?uid=$it") to voiceOutcome) }
        uid?.let { add(zaloView("zalo://conversation?uid=$it") to CallOutcome.CONVERSATION) }
        phone?.let { add(zaloView("https://zalo.me/$it") to CallOutcome.CONVERSATION) }
        pm.getLaunchIntentForPackage(ZALO_PKG)?.let {
            add(it.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK) to CallOutcome.ZALO_HOME)
        }
    }
    for ((intent, outcome) in attempts) {
        if (!tryStart(ctx, intent)) continue
        when (outcome) {
            // Direct call link: Zalo's call screen is the feedback, stay silent.
            CallOutcome.DIRECT -> Unit
            CallOutcome.VOICE_DOWNGRADE -> toast(
                "Chưa mở được gọi video trực tiếp — đang gọi thoại cho $who, " +
                    "bấm biểu tượng camera trong Zalo để bật video",
            )
            CallOutcome.CONVERSATION -> toast("Đã mở Zalo — bấm biểu tượng $kind để gọi $who")
            CallOutcome.ZALO_HOME -> toast(
                "Không mở được cuộc gọi Zalo trực tiếp — đã mở Zalo, " +
                    "tìm $who và bấm biểu tượng $kind",
            )
        }
        return
    }
    // Zalo is installed but every intent failed: do NOT silently dial tel:.
    toast("Không mở được cuộc gọi Zalo — hãy mở Zalo và $kind cho $who")
}

/** Open the official Zalo app (incoming-call fallback when the notification
 * carries no usable content intent). Returns false if Zalo is absent. */
internal fun openZaloApp(ctx: Context): Boolean {
    val launch = ctx.packageManager.getLaunchIntentForPackage(ZALO_PKG)
        ?.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK) ?: return false
    return tryStart(ctx, launch)
}

internal fun isZaloInstalled(ctx: Context): Boolean = runCatching {
    ctx.packageManager.getPackageInfo(ZALO_PKG, 0).applicationInfo?.enabled != false
}.getOrDefault(false)
