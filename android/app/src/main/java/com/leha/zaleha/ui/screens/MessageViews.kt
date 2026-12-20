package com.leha.zaleha.ui.screens

import android.content.Intent
import android.graphics.Bitmap
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.core.content.FileProvider
import com.leha.zaleha.core.Core
import com.leha.zaleha.core.MediaItem
import com.leha.zaleha.core.Msg
import com.leha.zaleha.core.jo
import com.leha.zaleha.media.ImageCache
import com.leha.zaleha.media.VoicePlayer
import com.leha.zaleha.ui.Fmt
import com.leha.zaleha.ui.components.ZoomableBox
import com.leha.zaleha.ui.components.pressable
import com.leha.zaleha.ui.components.richText
import com.leha.zaleha.ui.theme.LocalChatColors
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File

@Composable
fun MessageBubble(
    acc: String,
    m: Msg,
    showSender: Boolean,
    onLong: () -> Unit,
    onReplyClick: (String) -> Unit,
    onImage: (List<MediaItem>, Int) -> Unit,
    onVote: (Int) -> Unit,
    onRetryOrInfo: () -> Unit,
    /** Group chats: tap a sender's name/avatar (null = 1-1 chat, no avatar column). */
    onSender: (() -> Unit)? = null,
    /** Avatar beside the first message of a run (1-1 too); the name label stays group-only. */
    showAvatar: Boolean = showSender,
    onCallBack: ((Boolean) -> Unit)? = null,
    /** Time/ticks only on the last message of a run (Zalo style) to save space. */
    showMeta: Boolean = true,
    onVideo: ((Msg) -> Unit)? = null,
    onMention: ((String) -> Unit)? = null,
    /** Tap a person in the reactions list -> open their profile. */
    onUser: ((String) -> Unit)? = null,
    onQuickHeart: (() -> Unit)? = null,
) {
    val cc = LocalChatColors.current
    val maxW = (LocalConfiguration.current.screenWidthDp * 0.78f).dp
    val bg = if (m.mine) cc.mine else cc.other
    val fg = if (m.mine) cc.onMine else cc.onOther
    val shape = RoundedCornerShape(
        topStart = cc.radius, topEnd = cc.radius,
        bottomStart = if (m.mine) cc.radius else 4.dp, bottomEnd = if (m.mine) 4.dp else cc.radius,
    )
    // System/activity lines (pin, unpin, join, birthday notice…) render as a
    // centred grey pill like Zalo, never as a chat bubble.
    val sysText = systemLineText(m)
    if (sysText != null) {
        Box(Modifier.fillMaxWidth().padding(horizontal = 32.dp, vertical = 4.dp), contentAlignment = Alignment.Center) {
            Text(sysText, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
                textAlign = androidx.compose.ui.text.style.TextAlign.Center,
                modifier = Modifier.clip(RoundedCornerShape(12.dp)).background(MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.7f)).padding(horizontal = 12.dp, vertical = 5.dp))
        }
        return
    }
    val caption = m.body.trim().takeUnless { it in listOf("[Hình ảnh]", "[Ảnh]", "Hình ảnh", "[Video]", "[Tệp]") } ?: ""
    val bare = m.recalled != 1 && (m.kind == Msg.STICKER || ((m.kind == Msg.IMAGE || m.kind == Msg.VIDEO) && m.items.isNotEmpty() && caption.isBlank()))
    val avatarCol = onSender != null && !m.mine
    Row(Modifier.fillMaxWidth().padding(start = if (avatarCol) 8.dp else 0.dp)) {
    if (avatarCol) {
        Box(Modifier.padding(top = if (showSender) 16.dp else 0.dp).width(30.dp)) {
            if (showAvatar) Box(Modifier.clip(CircleShape).clickable { onSender?.invoke() }) {
                com.leha.zaleha.ui.components.Avatar(m.senderName, m.sender, 28.dp, url = m.senderAvatar, acc = acc)
            }
        }
    }
    Column(
        Modifier.weight(1f).padding(horizontal = if (avatarCol) 4.dp else 10.dp, vertical = cc.gap),
        horizontalAlignment = if (m.mine) Alignment.End else Alignment.Start,
    ) {
        if (showSender && !m.mine) Text(
            m.senderName.ifBlank { "Thành viên" }, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.primary,
            fontWeight = FontWeight.SemiBold,
            modifier = Modifier.padding(start = 6.dp, bottom = 2.dp).clip(RoundedCornerShape(6.dp))
                .then(if (onSender != null) Modifier.clickable { onSender() } else Modifier).padding(horizontal = 4.dp, vertical = 1.dp),
        )
        Box {
        Column(
            Modifier.widthIn(max = maxW).clip(shape)
                .then(if (bare) Modifier else Modifier.background(bg))
                // Double-tap = quick heart (stock Zalo); long-press = reaction bar / actions.
                .pressable(onClick = {}, onLongClick = onLong, onDoubleClick = onQuickHeart)
                .padding(horizontal = if (bare) 0.dp else cc.padH, vertical = if (bare) 0.dp else cc.padV),
        ) {
            if (m.fwd != null) Row(verticalAlignment = Alignment.CenterVertically) {
                Icon(Icons.Filled.Shortcut, null, Modifier.size(14.dp), tint = fg.copy(alpha = 0.7f))
                Text(" Chuyển tiếp từ ${m.fwd}", style = MaterialTheme.typography.labelSmall, color = fg.copy(alpha = 0.7f), maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            if (m.replyId != null) {
                Row(
                    Modifier.padding(bottom = 6.dp).clip(RoundedCornerShape(8.dp)).background(fg.copy(alpha = 0.08f))
                        .clickable { onReplyClick(m.replyId) }.padding(8.dp).height(IntrinsicSize.Min)
                ) {
                    Box(Modifier.width(3.dp).fillMaxHeight().background(MaterialTheme.colorScheme.primary))
                    Spacer(Modifier.width(6.dp))
                    Column {
                        Text(m.replyName ?: "", style = MaterialTheme.typography.labelSmall, fontWeight = FontWeight.Bold, color = fg)
                        Text(m.replyPreview ?: "", style = MaterialTheme.typography.bodySmall, color = fg.copy(alpha = 0.75f), maxLines = 2, overflow = TextOverflow.Ellipsis)
                    }
                }
            }
            when {
                m.recalled == 1 -> Text("Tin nhắn đã bị thu hồi", fontStyle = FontStyle.Italic, color = fg.copy(alpha = 0.6f))
                else -> {
                    // Recalled: shown in place only, quiet grey label, no red banner.
                    if (m.recalled == 2) Text("Đã thu hồi", style = MaterialTheme.typography.labelSmall, fontStyle = FontStyle.Italic, color = fg.copy(alpha = 0.55f), modifier = Modifier.padding(bottom = 4.dp))
                    MessageContent(acc, m, fg, onImage, onVote, onLong, onCallBack, onVideo, onMention, onQuickHeart)
                }
            }
            if (!bare && (showMeta || m.status == -1 || m.status == 0 || m.pinned)) MetaLine(m, fg, onRetryOrInfo)
        }
        // Visible quick-heart at the bubble's bottom-right corner, like stock Zalo.
        // System/date rows returned above, so they never get one.
        if (onQuickHeart != null && m.recalled != 1) {
            QuickHeart(m, onQuickHeart, Modifier.align(Alignment.BottomEnd).offset(x = 6.dp, y = 7.dp))
        }
        // Menu (bulk reactions, reply, forward…): text long-press is for selecting.
        Box(
            Modifier.align(if (m.mine) Alignment.TopStart else Alignment.TopEnd)
                .offset(x = if (m.mine) (-24).dp else 24.dp, y = 0.dp)
                .size(22.dp).clip(CircleShape).background(MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.85f))
                .clickable { onLong() },
            contentAlignment = Alignment.Center,
        ) { Icon(Icons.Filled.MoreHoriz, "Tuỳ chọn tin nhắn", Modifier.size(16.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant) }
        }
        if (onQuickHeart != null && m.recalled != 1) Spacer(Modifier.height(6.dp))
        if (bare && (showMeta || m.status == -1 || m.status == 0 || m.pinned)) MetaLine(m, MaterialTheme.colorScheme.onSurfaceVariant, onRetryOrInfo)
        // Reactions sit on the bubble's lower corner (Zalo style) instead of taking their own line.
        val otherReactions = m.reactions.filterNot { it.emoji == "❤️" || it.emoji == "❤" }
        if (otherReactions.isNotEmpty()) {
            var showWho by remember(m.id) { mutableStateOf(false) }
            val total = otherReactions.sumOf { it.count }
            Row(
                Modifier.offset(x = if (m.mine) (-46).dp else 8.dp, y = (-13).dp).padding(horizontal = 6.dp)
                    .clip(RoundedCornerShape(10.dp)).background(MaterialTheme.colorScheme.surface)
                    .border(0.5.dp, MaterialTheme.colorScheme.outlineVariant, RoundedCornerShape(10.dp))
                    .clickable { showWho = true }.padding(horizontal = 6.dp, vertical = 1.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                otherReactions.take(3).forEach { r -> Text(r.emoji, fontSize = 12.sp, lineHeight = 14.sp) }
                Text(" $total", fontSize = 11.sp, lineHeight = 14.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            if (showWho) ReactionsSheet(acc, m, onUser) { showWho = false }
        }
    }
    }
}


/** Legacy stored birthday e-card body: "[Thiệp] 12/12 Sinh nhật của …\nhttps://…png". */
private fun isLegacyEcard(m: Msg): Boolean =
    m.body.trimStart().startsWith("[Thiệp]") && m.body.contains("http")

/**
 * Legacy stored genuine reminder (pre-card-attach builds): anchored "⏰ title"
 * or "[Nhắc hẹn] title" plus a weekday/date line, short. This is a stored-format
 * migration only — ordinary text mentioning kế hoạch/nhắc hẹn never matches.
 */
private fun legacyReminderText(m: Msg): String? {
    val lines = m.body.trim().lines().map { it.trim() }.filter { it.isNotEmpty() }
    if (lines.size !in 2..4 || m.body.length > 220) return null
    val first = lines[0]
    if (!first.startsWith("⏰") && !first.startsWith("[Nhắc hẹn]")) return null
    val dateLine = Regex("^(Thứ .+|Chủ Nhật), \\d{1,2} tháng \\d{1,2} lúc \\d{1,2}:\\d{2}.*$")
    if (lines.drop(1).none { dateLine.matches(it) }) return null
    return (listOf(first.removePrefix("⏰").removePrefix("[Nhắc hẹn]").trim()) + lines.drop(1)).joinToString("\n")
}

/** Genuine protocol reminder only: card attach set by the parser, or legacy stored format. */
private fun isReminderCard(m: Msg): Boolean =
    m.cardTitle == "Nhắc hẹn" || (m.kind == Msg.SYSTEM && m.cardTitle.startsWith("⏰")) || legacyReminderText(m) != null

/** Stock-Zalo quick heart: subtle white circle at the bubble corner; filled red when I hearted. */
@Composable
private fun QuickHeart(m: Msg, onQuickHeart: () -> Unit, modifier: Modifier = Modifier) {
    val mine = m.myReaction == "❤️" || m.myReaction == "❤"
    val count = m.reactions.filter { it.emoji == "❤️" || it.emoji == "❤" }.sumOf { it.count }
    Row(
        modifier.height(26.dp).clip(RoundedCornerShape(13.dp))
            .background(MaterialTheme.colorScheme.surface)
            .border(0.5.dp, MaterialTheme.colorScheme.outlineVariant, RoundedCornerShape(13.dp))
            .clickable(onClick = onQuickHeart)
            .padding(horizontal = if (count > 0) 7.dp else 5.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(
            if (mine) Icons.Filled.Favorite else Icons.Outlined.FavoriteBorder,
            if (mine) "Bỏ thả tim" else "Thả tim",
            Modifier.size(16.dp),
            tint = if (mine) Color(0xFFE53935) else MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.75f),
        )
        if (count > 0) Text(" $count", fontSize = 11.sp, lineHeight = 13.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

/** Text for a centred system/activity line, or null for a normal message. */
private fun systemLineText(m: Msg): String? {
    val b = m.body.trim()
    // Cards first: a legacy e-card/reminder stored as kind=SYSTEM with no card
    // attach must render as a card bubble, not a grey system pill (the old bug:
    // this check ran before MessageContent ever saw the [Thiệp] body).
    if (isLegacyEcard(m) || legacyReminderText(m) != null) return null
    if (m.kind == Msg.SYSTEM && m.cardTitle.isEmpty() && m.cardImage.isEmpty()) {
        return b.removePrefix("[Hệ thống]").trim().ifBlank { null }
    }
    val patterns = listOf("đã ghim tin nhắn", "đã bỏ ghim", "đã tham gia nhóm", "đã rời nhóm", "đã được thêm vào nhóm",
        "đã đổi tên nhóm", "đã đổi ảnh nhóm", "đã tạo nhóm", "đã đặt biệt danh", "đã xoá biệt danh", "đã xóa biệt danh")
    if (m.kind == Msg.TEXT && patterns.any { b.contains(it, ignoreCase = true) } && b.length < 220) return b
    return null
}

private fun locationParts(body: String): Pair<String, String>? {
    if (!body.startsWith("📍")) return null
    val url = Regex("https?://\\S+").find(body)?.value ?: return null
    val label = body.removePrefix("📍").substringBefore("\n").trim().ifBlank { "Vị trí" }
    return label to url
}

/** Zalo-style call record: "Cuộc gọi thoại nhỡ" card with a GỌI LẠI button. */
@Composable
private fun CallCard(m: Msg, fg: Color, onCallBack: ((Boolean) -> Unit)?) {
    val video = m.body.contains("video", ignoreCase = true)
    val missed = m.body.contains("nhỡ") || m.body.contains("từ chối") || m.body.contains("hủy") || m.body.contains("huỷ")
    val title = m.body.removePrefix("📞").trim().substringBefore(" · ")
    val detail = m.body.substringAfter(" · ", "")
    Row(verticalAlignment = Alignment.CenterVertically) {
        Box(
            Modifier.size(30.dp).clip(CircleShape).background(if (missed && !m.mine) Color(0xFFE53935) else MaterialTheme.colorScheme.primary),
            contentAlignment = Alignment.Center,
        ) { Icon(if (video) Icons.Outlined.Videocam else Icons.Outlined.Call, null, Modifier.size(17.dp), tint = Color.White) }
        Column(Modifier.padding(start = 8.dp)) {
            Text(title.ifBlank { "Cuộc gọi" }, fontWeight = FontWeight.SemiBold, fontSize = 14.sp, lineHeight = 17.sp,
                color = if (missed && !m.mine) Color(0xFFE53935) else fg)
            Text(detail.ifBlank { if (video) "Cuộc gọi video" else "Cuộc gọi thoại" }, color = fg.copy(alpha = 0.7f), fontSize = 12.sp, lineHeight = 15.sp)
        }
        if (onCallBack != null) Text(
            "Gọi lại", color = MaterialTheme.colorScheme.primary, fontWeight = FontWeight.Bold, fontSize = 13.sp,
            modifier = Modifier.padding(start = 12.dp).clip(RoundedCornerShape(8.dp)).clickable { onCallBack(video) }.padding(horizontal = 6.dp, vertical = 4.dp),
        )
    }
}

@Composable
private fun MetaLine(m: Msg, fg: Color, onRetry: () -> Unit) {
    Row(Modifier.padding(top = 1.dp), verticalAlignment = Alignment.CenterVertically) {
        if (m.pinned) Icon(Icons.Filled.PushPin, "Đã ghim", Modifier.size(11.dp), tint = fg.copy(alpha = 0.6f))
        Text(Fmt.time(m.ts), fontSize = 10.sp, lineHeight = 12.sp, color = fg.copy(alpha = 0.6f), modifier = Modifier.padding(start = 2.dp))
        if (m.mine) {
            Spacer(Modifier.width(3.dp))
            when (m.status) {
                -1 -> Icon(Icons.Filled.ErrorOutline, "Gửi lỗi", Modifier.size(13.dp).clickable(onClick = onRetry), tint = Color(0xFFE53935))
                0 -> Icon(Icons.Outlined.Schedule, "Đang gửi", Modifier.size(12.dp), tint = fg.copy(alpha = 0.6f))
                1 -> Icon(Icons.Filled.Done, "Đã gửi", Modifier.size(13.dp), tint = fg.copy(alpha = 0.6f))
                2 -> Icon(Icons.Filled.DoneAll, "Đã nhận", Modifier.size(13.dp), tint = fg.copy(alpha = 0.6f))
                else -> Icon(Icons.Filled.DoneAll, "Đã xem", Modifier.size(13.dp), tint = Color(0xFF2EA6FF))
            }
        }
    }
}

@Composable
private fun MessageContent(
    acc: String, m: Msg, fg: Color, onImage: (List<MediaItem>, Int) -> Unit, onVote: (Int) -> Unit,
    onLong: () -> Unit = {}, onCallBack: ((Boolean) -> Unit)? = null, onVideo: ((Msg) -> Unit)? = null,
    onMention: ((String) -> Unit)? = null,
    onQuickHeart: (() -> Unit)? = null,
) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    when {
        m.kind == Msg.TEXT && m.body.startsWith("📞") -> CallCard(m, fg, onCallBack)
        m.kind == Msg.VIDEO && m.items.isNotEmpty() -> {
            // Thumbnail + play button; tap plays in the phone's video player.
            var opening by remember { mutableStateOf(false) }
            Column {
            Box(
                Modifier.width(200.dp).aspectRatio(16f / 10f).clip(RoundedCornerShape(12.dp)).background(Color.Black)
                    .pressable(onClick = {
                        if (onVideo != null) onVideo(m) else if (!opening) scope.launch { opening = true; openMedia(ctx, acc, m); opening = false }
                    }, onLongClick = onLong),
                contentAlignment = Alignment.Center,
            ) {
                MediaImage(acc, m.items[0].id, true, Modifier.fillMaxSize())
                Box(Modifier.size(52.dp).clip(CircleShape).background(Color.Black.copy(alpha = 0.45f)), contentAlignment = Alignment.Center) {
                    if (opening) CircularProgressIndicator(Modifier.size(26.dp), color = Color.White, strokeWidth = 2.dp)
                    else Icon(Icons.Filled.PlayArrow, "Phát video", tint = Color.White, modifier = Modifier.size(34.dp))
                }
                if (m.durationMs > 0) Text(
                    Fmt.duration(m.durationMs), color = Color.White, fontSize = 12.sp,
                    modifier = Modifier.align(Alignment.BottomEnd).padding(6.dp).clip(RoundedCornerShape(6.dp)).background(Color.Black.copy(alpha = 0.5f)).padding(horizontal = 5.dp, vertical = 1.dp),
                )
            }
            if (m.body.isNotBlank() && m.body.trim() !in listOf("[Hình ảnh]", "[Ảnh]", "Hình ảnh", "[Video]")) Text(m.body, color = fg, style = MaterialTheme.typography.bodyLarge, modifier = Modifier.padding(top = 6.dp))
            }
        }
        else -> MessageContentByKind(acc, m, fg, onImage, onVote, onLong, onMention, onQuickHeart)
    }
}

@Composable
private fun MessageContentByKind(acc: String, m: Msg, fg: Color, onImage: (List<MediaItem>, Int) -> Unit, onVote: (Int) -> Unit, onLong: () -> Unit, onMention: ((String) -> Unit)? = null, onQuickHeart: (() -> Unit)? = null) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    when (m.kind) {
        Msg.STICKER -> if (m.stickerUrl.isNotEmpty()) StickerImage(acc, m.stickerUrl, 92.dp, Modifier.pressable(onClick = {}, onLongClick = onLong)) else Text(m.body, fontSize = 40.sp, lineHeight = 44.sp)
        Msg.IMAGE -> Column {
            AlbumGrid(acc, m.items, onImage, onLong)
            if (m.body.isNotBlank() && m.body.trim() !in listOf("[Hình ảnh]", "[Ảnh]", "Hình ảnh", "[Video]")) Text(
                richText(m.body, m.spans, MaterialTheme.colorScheme.primary, fg.copy(alpha = 0.1f), fg.copy(alpha = 0.7f), onMention),
                color = fg, style = MaterialTheme.typography.bodyLarge, modifier = Modifier.padding(top = 6.dp),
            )
        }
        Msg.FILE, Msg.VIDEO -> Row(
            Modifier.pressable(onClick = { scope.launch { openMedia(ctx, acc, m) } }, onLongClick = onLong).padding(2.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(Modifier.size(42.dp).clip(RoundedCornerShape(10.dp)).background(MaterialTheme.colorScheme.primary), contentAlignment = Alignment.Center) {
                Icon(if (m.kind == Msg.VIDEO) Icons.Filled.Movie else Icons.Filled.Description, null, tint = Color.White)
            }
            Spacer(Modifier.width(10.dp))
            Column(Modifier.weight(1f, fill = false)) {
                Text(m.fileName ?: "Tệp", color = fg, maxLines = 2, overflow = TextOverflow.Ellipsis, fontWeight = FontWeight.Medium)
                Text(Fmt.bytes(m.fileSize), style = MaterialTheme.typography.labelSmall, color = fg.copy(alpha = 0.6f))
            }
        }
        Msg.VOICE -> {
            var playing by remember { mutableStateOf(VoicePlayer.playingId == m.id) }
            var loading by remember { mutableStateOf(false) }
            var progress by remember { mutableFloatStateOf(0f) }
            LaunchedEffect(playing) {
                while (playing) {
                    val d = VoicePlayer.duration().coerceAtLeast(1)
                    progress = VoicePlayer.position().toFloat() / d
                    if (VoicePlayer.playingId != m.id) { playing = false; progress = 0f }
                    kotlinx.coroutines.delay(150)
                }
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                IconButton(onClick = {
                    if (playing) { VoicePlayer.stop(); playing = false; progress = 0f } else scope.launch {
                        loading = true
                        val f = exportMedia(ctx, acc, m)
                        loading = false
                        if (f == null) { android.widget.Toast.makeText(ctx, "Không tải được tin nhắn thoại", android.widget.Toast.LENGTH_SHORT).show(); return@launch }
                        runCatching { VoicePlayer.play(f.absolutePath, m.id) { playing = false; progress = 0f } }
                            .onSuccess { playing = true }
                            .onFailure { android.widget.Toast.makeText(ctx, "Máy không phát được định dạng này", android.widget.Toast.LENGTH_SHORT).show() }
                    }
                }) {
                    if (loading) CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp, color = fg)
                    else Icon(if (playing) Icons.Filled.Pause else Icons.Filled.PlayArrow, if (playing) "Dừng" else "Phát", tint = fg)
                }
                // Zalo-style waveform: bars fill up as the voice plays.
                val bars = remember(m.id) {
                    val rnd = kotlin.random.Random(m.id.hashCode())
                    List(28) { 0.25f + rnd.nextFloat() * 0.75f }
                }
                Row(Modifier.width(140.dp).height(30.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(2.dp)) {
                    bars.forEachIndexed { idx, h ->
                        val played = progress > 0f && idx.toFloat() / bars.size <= progress
                        Box(Modifier.width(3.dp).height((6 + h * 22).dp).clip(RoundedCornerShape(2.dp))
                            .background(if (played) MaterialTheme.colorScheme.primary else fg.copy(alpha = 0.35f)))
                    }
                }
                Spacer(Modifier.width(8.dp))
                Text(if (m.durationMs > 0) Fmt.duration(m.durationMs) else "0:00", color = fg, style = MaterialTheme.typography.labelMedium, fontWeight = FontWeight.SemiBold)
            }
            // Voice -> text (Gemini, owner's key; cached after the first tap).
            var transcript by remember(m.id) { mutableStateOf<String?>(null) }
            var transcribing by remember(m.id) { mutableStateOf(false) }
            val t = transcript
            if (t != null) {
                androidx.compose.foundation.text.selection.SelectionContainer {
                    Text(t, color = fg, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(top = 6.dp))
                }
            } else Row(
                Modifier.padding(top = 4.dp).clip(RoundedCornerShape(6.dp)).clickable(enabled = !transcribing) {
                    transcribing = true
                    scope.launch {
                        runCatching { Core.obj("ai.transcribe", jo("acc" to acc, "msg" to m.id)) }
                            .onSuccess { r ->
                                if (r.optBoolean("ok")) transcript = r.optString("text")
                                else android.widget.Toast.makeText(ctx, r.optString("text").ifBlank { "Không chuyển được thành chữ" }, android.widget.Toast.LENGTH_LONG).show()
                            }
                            .onFailure { android.widget.Toast.makeText(ctx, it.message ?: "Không chuyển được thành chữ (cần khoá Gemini trong Cài đặt AI)", android.widget.Toast.LENGTH_LONG).show() }
                        transcribing = false
                    }
                }.padding(horizontal = 4.dp, vertical = 2.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                if (transcribing) CircularProgressIndicator(Modifier.size(14.dp), strokeWidth = 2.dp, color = fg)
                else Icon(Icons.Outlined.TextFields, null, Modifier.size(15.dp), tint = MaterialTheme.colorScheme.primary)
                Text(if (transcribing) " Đang chuyển thành văn bản…" else " Chuyển thành văn bản", color = MaterialTheme.colorScheme.primary, style = MaterialTheme.typography.labelMedium, fontWeight = FontWeight.SemiBold)
            }
        }
        Msg.POLL -> PollView(m, fg, onVote)
        // No keyword detection: only a genuine protocol card (parser-set card
        // attach / legacy stored format) renders as a card. Ordinary text —
        // however long, even containing "kế hoạch" — is a normal bubble below.
        else -> if (isReminderCard(m)) {
            ReminderCard(m, fg)
        } else if (locationParts(m.body) != null) {
            LocationCard(acc, m, fg, onLong, onQuickHeart)
        } else if (m.cardTitle.isNotEmpty() || m.cardImage.isNotEmpty() || isLegacyEcard(m)) {
            CardView(acc, m, fg, onLong, onQuickHeart)
        } else {
            val cc = LocalChatColors.current
            val linkColor = if (cc.dark) Color(0xFF8AB4FF) else Color(0xFF1A56DB)
            val fullText = richText(m.body, m.spans, linkColor, fg.copy(alpha = 0.1f), fg.copy(alpha = 0.7f), onMention)
            val shortText = com.leha.zaleha.ui.components.compactWebLinks(fullText, linkColor)
            var expandedUrl by remember(m.id, m.body) { mutableStateOf(false) }
            androidx.compose.foundation.text.selection.SelectionContainer {
                Text(if (expandedUrl) fullText else shortText,
                    color = fg, style = MaterialTheme.typography.bodyLarge.copy(fontSize = (16 * cc.textScale).sp, lineHeight = (16 * cc.textScale * cc.lineMul).sp))
            }
            if (shortText.text != fullText.text) {
                Row {
                    Text(if (expandedUrl) "Thu gọn" else "Hiện đầy đủ", color = linkColor, fontSize = 13.sp,
                        modifier = Modifier.clickable { expandedUrl = !expandedUrl }.padding(vertical = 6.dp))
                    Spacer(Modifier.width(16.dp))
                    Text("Sao chép tin", color = linkColor, fontSize = 13.sp,
                        modifier = Modifier.clickable {
                            ctx.getSystemService(android.content.ClipboardManager::class.java)
                                .setPrimaryClip(android.content.ClipData.newPlainText("ZaLEHA", m.body))
                        }.padding(vertical = 6.dp))
                }
            }
            m.preview?.let { p ->
                Column(
                    Modifier.padding(top = 6.dp).widthIn(max = 280.dp).clip(RoundedCornerShape(10.dp)).background(fg.copy(alpha = 0.07f))
                        .clickable { runCatching { ctx.startActivity(android.content.Intent(android.content.Intent.ACTION_VIEW, android.net.Uri.parse(p.url))) } }
                ) {
                    if (p.image.isNotBlank()) {
                        val img by produceState<Bitmap?>(null, p.image) {
                            value = withContext(Dispatchers.IO) { runCatching {
                                val c = java.net.URL(p.image).openConnection() as java.net.HttpURLConnection
                                c.setRequestProperty("User-Agent", "Mozilla/5.0 (Linux; Android) ZaLEHA"); c.connectTimeout = 8000; c.readTimeout = 8000
                                c.inputStream.use { android.graphics.BitmapFactory.decodeStream(it) }
                            }.getOrNull() }
                        }
                        img?.let { Image(it.asImageBitmap(), null, Modifier.fillMaxWidth().height(140.dp), contentScale = ContentScale.Crop) }
                    }
                    Column(Modifier.padding(8.dp)) {
                    Text(p.host, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.primary)
                    Text(p.title, fontWeight = FontWeight.SemiBold, color = fg, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    if (p.desc.isNotEmpty()) Text(p.desc, style = MaterialTheme.typography.bodySmall, color = fg.copy(alpha = 0.7f), maxLines = 3, overflow = TextOverflow.Ellipsis)
                    }
                }
            }
        }
    }
}

/** Genuine Zalo "Nhắc hẹn": blue clock circle + title + when, no inner grey card. */
@Composable
private fun ReminderCard(m: Msg, fg: Color) {
    val text = when {
        m.cardTitle == "Nhắc hẹn" -> m.cardDesc.ifBlank { m.body }
        m.cardTitle.startsWith("⏰") -> listOf(m.cardTitle.removePrefix("⏰").trim(), m.cardDesc).filter { it.isNotBlank() }.joinToString("\n")
        else -> legacyReminderText(m) ?: m.body
    }
    Row(Modifier.widthIn(min = 220.dp, max = 280.dp), verticalAlignment = Alignment.Top) {
        Box(Modifier.size(40.dp).clip(CircleShape).background(Color(0xFF0068FF)), contentAlignment = Alignment.Center) {
            Icon(Icons.Outlined.Schedule, null, tint = Color.White, modifier = Modifier.size(22.dp))
        }
        Spacer(Modifier.width(10.dp))
        Column {
            Text("Nhắc hẹn", fontWeight = FontWeight.Bold, color = fg)
            if (text.isNotBlank()) Text(text, color = fg, style = MaterialTheme.typography.bodyMedium)
        }
    }
}

/**
 * Native location card like stock Zalo: map with the sender's avatar pin and a
 * label bar ("Vị trí của tôi" mine / "Vị trí của bạn" received, address below
 * when known). Tap opens the maps app; double-tap hearts.
 */
@Composable
private fun LocationCard(acc: String, m: Msg, fg: Color, onLong: () -> Unit, onQuickHeart: (() -> Unit)?) {
    val ctx = LocalContext.current
    val (label, url) = locationParts(m.body) ?: return
    val coords = Regex("q=(-?[0-9.]+),(-?[0-9.]+)").find(url)
    val primary = if (m.mine) "Vị trí của tôi" else "Vị trí của bạn"
    val secondary = label.takeUnless { it in listOf("Vị trí", "Vị trí của tôi", "Vị trí của bạn") } ?: ""
    Column(
        Modifier.width(272.dp).clip(RoundedCornerShape(12.dp))
            .border(0.5.dp, MaterialTheme.colorScheme.outlineVariant, RoundedCornerShape(12.dp))
            .pressable(
                onClick = { runCatching { ctx.startActivity(android.content.Intent(android.content.Intent.ACTION_VIEW, android.net.Uri.parse(url))) } },
                onLongClick = onLong, onDoubleClick = onQuickHeart,
            ),
    ) {
        if (coords != null) {
            val lat = coords.groupValues[1].toDoubleOrNull() ?: 0.0
            val lon = coords.groupValues[2].toDoubleOrNull() ?: 0.0
            val tile by produceState<Bitmap?>(null, lat, lon) {
                value = withContext(Dispatchers.IO) {
                    runCatching {
                        val z = 15; val n = Math.pow(2.0, z.toDouble())
                        val x = ((lon + 180.0) / 360.0 * n).toInt()
                        val latRad = Math.toRadians(lat)
                        val y = ((1.0 - Math.log(Math.tan(latRad) + 1.0 / Math.cos(latRad)) / Math.PI) / 2.0 * n).toInt()
                        val bmp = Bitmap.createBitmap(544, 320, Bitmap.Config.ARGB_8888)
                        val canvas = android.graphics.Canvas(bmp)
                        for (dx in -1..1) for (dy in -1..1) {
                            val u = java.net.URL("https://tile.openstreetmap.org/$z/${x + dx}/${y + dy}.png")
                            val conn = u.openConnection() as java.net.HttpURLConnection
                            conn.setRequestProperty("User-Agent", "ZaLEHA/2.18")
                            conn.connectTimeout = 8000; conn.readTimeout = 8000
                            conn.inputStream.use { st -> android.graphics.BitmapFactory.decodeStream(st)?.let { canvas.drawBitmap(it, (dx + 1) * 256f - 112f, (dy + 1) * 256f - 224f, null) } }
                        }
                        bmp
                    }.getOrNull()
                }
            }
            Box(Modifier.fillMaxWidth().height(160.dp).background(MaterialTheme.colorScheme.surfaceVariant), contentAlignment = Alignment.Center) {
                tile?.let { Image(it.asImageBitmap(), null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop) }
                // Avatar pin like stock Zalo (sender's avatar in a white-ringed circle).
                Box(contentAlignment = Alignment.BottomCenter) {
                    Box(Modifier.clip(CircleShape).background(Color.White).padding(2.dp)) {
                        com.leha.zaleha.ui.components.Avatar(
                            if (m.mine) "Tôi" else m.senderName, m.sender, 44.dp,
                            url = m.senderAvatar, acc = acc,
                        )
                    }
                    Icon(Icons.Filled.LocationOn, null, tint = Color(0xFFE53935), modifier = Modifier.offset(y = 12.dp).size(22.dp))
                }
            }
        }
        Column(Modifier.padding(horizontal = 12.dp, vertical = 10.dp)) {
            Text(primary, fontWeight = FontWeight.SemiBold, fontSize = 15.sp, color = fg, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (secondary.isNotBlank()) Text(secondary, style = MaterialTheme.typography.bodySmall, color = fg.copy(alpha = 0.65f), maxLines = 2, overflow = TextOverflow.Ellipsis)
        }
    }
}

/** Birthday/greeting e-card like Zalo: image on top, title + date below, no raw URL. Tap = full view. */
@Composable
private fun CardView(acc: String, m: Msg, fg: Color, onLong: () -> Unit, onQuickHeart: (() -> Unit)? = null) {
    val legacyUrl = Regex("https?://\\S+").find(m.body)?.value ?: ""
    // Legacy "[Thiệp] 12/12 Sinh nhật của Le Ha\nhttps://…png" -> title + date, URL hidden.
    val legacyLine = m.body.trimStart().removePrefix("[Thiệp]").substringBefore("\n").replace(legacyUrl, "").trim()
    val dateSplit = Regex("^(\\d{1,2}/\\d{1,2})\\s+(.+)$").find(legacyLine)
    val legacyTitle = dateSplit?.groupValues?.get(2) ?: legacyLine
    val title = m.cardTitle.ifBlank { legacyTitle }
    val desc = m.cardDesc.ifBlank { dateSplit?.groupValues?.get(1) ?: "" }
    val imgId = m.items.firstOrNull()?.id ?: ""
    val imgUrl = m.cardImage.ifBlank { legacyUrl }
    var full by remember(m.id) { mutableStateOf(false) }
    Column(
        Modifier.width(240.dp).pressable(onClick = { if (imgId.isNotEmpty() || imgUrl.isNotEmpty()) full = true }, onLongClick = onLong, onDoubleClick = onQuickHeart),
    ) {
        when {
            imgId.isNotEmpty() -> MediaImage(acc, imgId, false, Modifier.fillMaxWidth().aspectRatio(1.4f).clip(RoundedCornerShape(12.dp)))
            imgUrl.isNotEmpty() -> StickerImage(acc, imgUrl, 240.dp, Modifier.clip(RoundedCornerShape(12.dp)))
        }
        if (title.isNotBlank()) Text(title, fontWeight = FontWeight.SemiBold, color = fg, modifier = Modifier.padding(top = 8.dp))
        if (desc.isNotBlank() && desc != title) Text(desc, color = fg.copy(alpha = 0.75f), style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(top = 2.dp))
    }
    if (full) {
        Dialog(onDismissRequest = { full = false }, properties = DialogProperties(usePlatformDefaultWidth = false)) {
            Box(Modifier.fillMaxSize().background(Color.Black).clickable { full = false }, contentAlignment = Alignment.Center) {
                when {
                    imgId.isNotEmpty() -> MediaImage(acc, imgId, false, Modifier.fillMaxWidth().aspectRatio(1f), ContentScale.Fit)
                    imgUrl.isNotEmpty() -> StickerImage(acc, imgUrl, 340.dp)
                }
                IconButton(onClick = { full = false }, modifier = Modifier.align(Alignment.TopEnd).safeDrawingPadding().padding(8.dp)) {
                    Icon(Icons.Filled.Close, "Đóng", tint = Color.White)
                }
            }
        }
    }
}

@Composable
private fun PollView(m: Msg, fg: Color, onVote: (Int) -> Unit) {
    val p = m.poll ?: return
    val total = p.options.sumOf { it.votes }.coerceAtLeast(1)
    Column(Modifier.widthIn(min = 220.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Icon(Icons.Filled.Poll, null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(18.dp))
            Text(" Bình chọn" + if (p.multi) " · nhiều lựa chọn" else "", style = MaterialTheme.typography.labelSmall, color = fg.copy(alpha = 0.7f))
        }
        Text(p.question, fontWeight = FontWeight.Bold, color = fg, modifier = Modifier.padding(vertical = 6.dp))
        p.options.forEachIndexed { i, o ->
            val frac = o.votes.toFloat() / total
            Box(
                Modifier.fillMaxWidth().padding(vertical = 3.dp).clip(RoundedCornerShape(8.dp))
                    .background(fg.copy(alpha = 0.06f)).clickable { onVote(i) },
            ) {
                Box(Modifier.matchParentSize().fillMaxWidth(frac).background(MaterialTheme.colorScheme.primary.copy(alpha = if (o.mine) 0.35f else 0.18f)))
                Row(Modifier.padding(horizontal = 10.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                    if (o.mine) Icon(Icons.Filled.CheckCircle, null, Modifier.size(16.dp), tint = MaterialTheme.colorScheme.primary)
                    Text(" " + o.text, Modifier.weight(1f), color = fg, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    Text("${o.votes}", color = fg, fontWeight = FontWeight.SemiBold)
                }
            }
        }
        Text("${p.voters} người đã bình chọn", style = MaterialTheme.typography.labelSmall, color = fg.copy(alpha = 0.6f), modifier = Modifier.padding(top = 4.dp))
    }
}

@Composable
fun MediaImage(acc: String, id: String, thumb: Boolean, modifier: Modifier, scale: ContentScale = ContentScale.Crop) {
    // 0 = loading, 1 = done, 2 = failed (retried automatically, then on tap of the icon)
    var state by remember(acc, id, thumb) { mutableStateOf(0) }
    var attempt by remember(acc, id, thumb) { mutableStateOf(0) }
    val bmp by produceState<Bitmap?>(ImageCache.peek(acc, id, thumb), acc, id, thumb, attempt) {
        if (value != null) { state = 1; return@produceState }
        state = 0
        var b = ImageCache.load(acc, id, thumb)
        var tries = 0
        while (b == null && tries < 3) { kotlinx.coroutines.delay(1500L * (tries + 1)); b = ImageCache.load(acc, id, thumb); tries++ }
        value = b
        state = if (b != null) 1 else 2
    }
    Box(modifier.background(MaterialTheme.colorScheme.surfaceVariant), contentAlignment = Alignment.Center) {
        val b = bmp
        when {
            b != null -> Image(b.asImageBitmap(), null, Modifier.fillMaxSize(), contentScale = scale, filterQuality = androidx.compose.ui.graphics.FilterQuality.High)
            state == 2 -> Icon(Icons.Outlined.Refresh, "Tải lại ảnh", Modifier.size(36.dp).clip(CircleShape).clickable { attempt++ }.padding(6.dp),
                tint = MaterialTheme.colorScheme.onSurfaceVariant)
            else -> CircularProgressIndicator(Modifier.size(22.dp), strokeWidth = 2.dp, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

@Composable
private fun AlbumGrid(acc: String, items: List<MediaItem>, onImage: (List<MediaItem>, Int) -> Unit, onLong: () -> Unit) {
    if (items.size == 1) {
        val it = items[0]
        val ratio = if (it.w > 0 && it.h > 0) (it.w.toFloat() / it.h).coerceIn(0.75f, 1.8f) else 1f
        MediaImage(acc, it.id, true, Modifier.width(190.dp).aspectRatio(ratio).clip(RoundedCornerShape(14.dp)).pressable(onClick = { onImage(items, 0) }, onLongClick = onLong))
        return
    }
    val cols = if (items.size == 2 || items.size == 4) 2 else 3
    val shown = items.take(9)
    Column(Modifier.width(220.dp).clip(RoundedCornerShape(12.dp)), verticalArrangement = Arrangement.spacedBy(2.dp)) {
        shown.chunked(cols).forEachIndexed { r, row ->
            Row(horizontalArrangement = Arrangement.spacedBy(2.dp)) {
                row.forEachIndexed { c, it ->
                    val idx = r * cols + c
                    Box(Modifier.weight(1f).aspectRatio(1f).pressable(onClick = { onImage(items, idx) }, onLongClick = onLong)) {
                        MediaImage(acc, it.id, true, Modifier.fillMaxSize())
                        if (idx == shown.lastIndex && items.size > shown.size) Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.5f)), contentAlignment = Alignment.Center) {
                            Text("+${items.size - shown.size}", color = Color.White, fontSize = 20.sp, fontWeight = FontWeight.Bold)
                        }
                    }
                }
                repeat(cols - row.size) { Spacer(Modifier.weight(1f)) }
            }
        }
    }
}

@Composable
fun ImageViewer(acc: String, items: List<MediaItem>, start: Int, onClose: () -> Unit) {
    var index by remember { mutableIntStateOf(start) }
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    var busy by remember { mutableStateOf(false) }
    val storagePerm = androidx.activity.compose.rememberLauncherForActivityResult(androidx.activity.result.contract.ActivityResultContracts.RequestPermission()) {}
    Dialog(onDismissRequest = onClose, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        Box(Modifier.fillMaxSize().background(Color.Black)) {
            val pager = androidx.compose.foundation.pager.rememberPagerState(start) { items.size }
            var zoomed by remember { mutableStateOf(false) }
            LaunchedEffect(pager.currentPage) { index = pager.currentPage; zoomed = false }
            LaunchedEffect(index) { if (pager.currentPage != index) pager.animateScrollToPage(index) }
            androidx.compose.foundation.pager.HorizontalPager(
                pager, Modifier.fillMaxSize(), beyondViewportPageCount = 1,
                userScrollEnabled = !zoomed,
            ) { pg ->
                // Pinch / double-tap to zoom, drag to pan (page swipe locks while zoomed).
                key(pg, index == pg) {
                    ZoomableBox(Modifier.fillMaxSize().background(Color.Black), onScale = { if (pg == index) zoomed = it > 1.01f }) {
                        MediaImage(acc, items[pg].id, false, Modifier.fillMaxSize(), ContentScale.Fit)
                    }
                }
            }
            Row(Modifier.align(Alignment.TopStart).fillMaxWidth().safeDrawingPadding().padding(8.dp), verticalAlignment = Alignment.CenterVertically) {
                IconButton(onClick = onClose) { Icon(Icons.Filled.Close, "Đóng", tint = Color.White) }
                Text("${index + 1}/${items.size}", color = Color.White, modifier = Modifier.weight(1f))
                if (busy) CircularProgressIndicator(Modifier.size(22.dp), color = Color.White, strokeWidth = 2.dp)
                IconButton(onClick = {
                    if (android.os.Build.VERSION.SDK_INT < 29 && androidx.core.content.ContextCompat.checkSelfPermission(ctx, android.Manifest.permission.WRITE_EXTERNAL_STORAGE) != android.content.pm.PackageManager.PERMISSION_GRANTED) {
                        storagePerm.launch(android.Manifest.permission.WRITE_EXTERNAL_STORAGE)
                    } else if (!busy) scope.launch {
                        busy = true
                        val ok = saveToGallery(ctx, acc, items[index].id)
                        busy = false
                        android.widget.Toast.makeText(ctx, if (ok) "Đã lưu ảnh vào Thư viện (Pictures/ZaLEHA)" else "Không lưu được ảnh", android.widget.Toast.LENGTH_SHORT).show()
                    }
                }) { Icon(Icons.Outlined.Download, "Tải ảnh về máy", tint = Color.White) }
                IconButton(onClick = { scope.launch { shareMedia(ctx, acc, items[index].id) } }) { Icon(Icons.Outlined.Share, "Chia sẻ", tint = Color.White) }
                if (items.size > 1) TextButton(onClick = {
                    if (!busy) scope.launch {
                        busy = true
                        val ok = items.count { saveToGallery(ctx, acc, it.id) }
                        busy = false
                        android.widget.Toast.makeText(ctx, "Đã lưu $ok/${items.size} ảnh vào Thư viện (Pictures/ZaLEHA)", android.widget.Toast.LENGTH_SHORT).show()
                    }
                }) { Text("Tải tất cả", color = Color.White) }
            }
            if (items.size > 1) Row(Modifier.align(Alignment.BottomCenter).safeDrawingPadding().padding(16.dp)) {
                IconButton(onClick = { if (index > 0) index-- }) { Icon(Icons.Filled.ChevronLeft, "Trước", tint = Color.White) }
                Spacer(Modifier.width(40.dp))
                IconButton(onClick = { if (index < items.lastIndex) index++ }) { Icon(Icons.Filled.ChevronRight, "Sau", tint = Color.White) }
            }
        }
    }
}

/** Decrypt one media object to the cache and return it with a file extension sniffed from its bytes. */
private suspend fun exportById(ctx: android.content.Context, acc: String, id: String): Pair<File, String>? = withContext(Dispatchers.IO) {
    val dir = File(ctx.cacheDir, "share").apply { mkdirs() }
    val tmp = File(dir, "m_${System.nanoTime()}")
    runCatching { Core.callSync("media.export", jo("acc" to acc, "media" to id, "dest" to tmp.absolutePath)) }.getOrNull() ?: return@withContext null
    val head = ByteArray(12).also { b -> tmp.inputStream().use { it.read(b) } }
    val (ext, mime) = when {
        head[0] == 0x89.toByte() && head[1] == 'P'.code.toByte() -> "png" to "image/png"
        head[0] == 'G'.code.toByte() && head[1] == 'I'.code.toByte() -> "gif" to "image/gif"
        head[0] == 'R'.code.toByte() && head[8] == 'W'.code.toByte() -> "webp" to "image/webp"
        head[4] == 'f'.code.toByte() && head[5] == 't'.code.toByte() -> "mp4" to "video/mp4"
        else -> "jpg" to "image/jpeg"
    }
    val f = File(dir, "ZaLEHA_${System.currentTimeMillis()}.$ext")
    tmp.renameTo(f)
    f to mime
}

/** Save a photo/video into the phone's gallery (Pictures/ZaLEHA). */
suspend fun saveToGallery(ctx: android.content.Context, acc: String, id: String): Boolean = withContext(Dispatchers.IO) {
    val (f, mime) = exportById(ctx, acc, id) ?: return@withContext false
    runCatching {
        val video = mime.startsWith("video/")
        val values = android.content.ContentValues().apply {
            put(android.provider.MediaStore.MediaColumns.DISPLAY_NAME, f.name)
            put(android.provider.MediaStore.MediaColumns.MIME_TYPE, mime)
            if (android.os.Build.VERSION.SDK_INT >= 29) {
                put(android.provider.MediaStore.MediaColumns.RELATIVE_PATH, (if (video) "Movies" else "Pictures") + "/ZaLEHA")
                put(android.provider.MediaStore.MediaColumns.IS_PENDING, 1)
            }
        }
        val coll = if (video) android.provider.MediaStore.Video.Media.EXTERNAL_CONTENT_URI else android.provider.MediaStore.Images.Media.EXTERNAL_CONTENT_URI
        val uri = ctx.contentResolver.insert(coll, values) ?: error("insert")
        ctx.contentResolver.openOutputStream(uri)!!.use { out -> f.inputStream().use { it.copyTo(out) } }
        if (android.os.Build.VERSION.SDK_INT >= 29) {
            values.clear(); values.put(android.provider.MediaStore.MediaColumns.IS_PENDING, 0)
            ctx.contentResolver.update(uri, values, null, null)
        }
        true
    }.getOrDefault(false).also { f.delete() }
}

suspend fun shareMedia(ctx: android.content.Context, acc: String, id: String) {
    val (f, mime) = exportById(ctx, acc, id) ?: return
    val uri = FileProvider.getUriForFile(ctx, ctx.packageName + ".files", f)
    val i = Intent(Intent.ACTION_SEND).setType(mime).putExtra(Intent.EXTRA_STREAM, uri).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    runCatching { ctx.startActivity(Intent.createChooser(i, "Chia sẻ").addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
}

/** Decrypt a media object into the private cache so another app can open it. */
suspend fun exportMedia(ctx: android.content.Context, acc: String, m: Msg): File? = withContext(Dispatchers.IO) {
    val id = m.items.firstOrNull()?.id ?: return@withContext null
    val dir = File(ctx.cacheDir, "open").apply { mkdirs() }
    val safe = (m.fileName ?: id).replace(Regex("[^\\p{L}\\p{N}._-]"), "_").ifEmpty { id }
    val f = File(dir, safe)
    runCatching { Core.callSync("media.export", jo("acc" to acc, "media" to id, "dest" to f.absolutePath)); f }.getOrNull()
}

suspend fun openMedia(ctx: android.content.Context, acc: String, m: Msg) {
    val f = exportMedia(ctx, acc, m) ?: return
    val uri = FileProvider.getUriForFile(ctx, ctx.packageName + ".files", f)
    val i = Intent(Intent.ACTION_VIEW).setDataAndType(uri, m.mime ?: "*/*").addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
    runCatching { ctx.startActivity(Intent.createChooser(i, "Mở bằng").addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
}

/** A Zalo sticker image, cached (encrypted) like avatars. */
@Composable
fun StickerImage(acc: String, url: String, size: androidx.compose.ui.unit.Dp, modifier: Modifier = Modifier) {
    var bmp by remember(url, acc) { mutableStateOf(com.leha.zaleha.media.ImageCache.peekSticker(acc, url)?.asImageBitmap()) }
    if (bmp == null) LaunchedEffect(url, acc) { bmp = com.leha.zaleha.media.ImageCache.sticker(acc, url)?.asImageBitmap() }
    Box(modifier.size(size), contentAlignment = Alignment.Center) {
        val b = bmp
        if (b != null) androidx.compose.foundation.Image(b, "Sticker", Modifier.fillMaxSize())
        else CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
    }
}


/** Who reacted with what (tabs per emoji, like Zalo). */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ReactionsSheet(acc: String, m: Msg, onUser: ((String) -> Unit)? = null, onDismiss: () -> Unit) {
    var list by remember { mutableStateOf<List<org.json.JSONObject>?>(null) }
    var tab by remember { mutableStateOf("") }
    LaunchedEffect(m.id) {
        list = runCatching { com.leha.zaleha.core.Core.arr("msg.reactions", com.leha.zaleha.core.jo("acc" to acc, "msg" to m.id)).let { a -> List(a.length()) { a.getJSONObject(it) } } }
            .getOrDefault(emptyList())
    }
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        val all = list
        Text("Cảm xúc · ${m.reactions.sumOf { it.count }}", Modifier.padding(horizontal = 20.dp), fontWeight = FontWeight.SemiBold)
        Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 12.dp, vertical = 6.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            FilterChip(tab == "", { tab = "" }, { Text("Tất cả ${m.reactions.sumOf { it.count }}") })
            m.reactions.forEach { r -> FilterChip(tab == r.emoji, { tab = r.emoji }, { Text("${r.emoji} ${r.count}") }) }
        }
        if (all == null) Box(Modifier.fillMaxWidth().padding(24.dp), contentAlignment = Alignment.Center) { CircularProgressIndicator() }
        else Column(Modifier.fillMaxWidth().fillMaxHeight(0.92f).verticalScroll(rememberScrollState()).padding(bottom = 24.dp)) {
            val shown = all.filter { tab.isEmpty() || it.optString("emoji") == tab }
            if (shown.isEmpty()) Text("Chưa rõ ai đã thả (Zalo chỉ gửi chi tiết cảm xúc mới).", Modifier.padding(20.dp), style = MaterialTheme.typography.bodySmall)
            shown.forEach { r ->
                val uid = r.optString("user")
                Row(
                    Modifier.fillMaxWidth()
                        .then(if (onUser != null && uid.isNotBlank() && uid != "me") Modifier.clickable { onUser(uid); onDismiss() } else Modifier)
                        .padding(horizontal = 16.dp, vertical = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    com.leha.zaleha.ui.components.Avatar(r.optString("name"), r.optString("user"), 40.dp, url = r.optString("avatar"), acc = acc)
                    Spacer(Modifier.width(12.dp))
                    Text(r.optString("name"), Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(r.optString("emoji"), fontSize = 22.sp)
                }
            }
        }
    }
}
