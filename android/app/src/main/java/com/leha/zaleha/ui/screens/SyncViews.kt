@file:OptIn(ExperimentalMaterial3Api::class)

package com.leha.zaleha.ui.screens

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.CheckCircle
import androidx.compose.material.icons.outlined.CloudOff
import androidx.compose.material.icons.outlined.ErrorOutline
import androidx.compose.material.icons.outlined.PhoneAndroid
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.leha.zaleha.core.Core
import com.leha.zaleha.core.jo
import com.leha.zaleha.core.map
import com.leha.zaleha.ui.AppVM
import com.leha.zaleha.ui.Fmt
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.launch
import org.json.JSONObject

/** Phases reported by the core while a sync is running. */
private val RUNNING = setOf("connecting", "contacts", "groups", "messages", "login", "phonesync")

/** Live sync status of an account (from `sync.status` + `sync_status` events). */
@Composable
fun rememberSyncStatus(acc: String): State<JSONObject> {
    val st = remember(acc) { mutableStateOf(JSONObject()) }
    LaunchedEffect(acc) {
        // Subscribe first, then snapshot: fetching first could miss the
        // "online" event that clears an error banner, leaving it stuck.
        // The snapshot only applies if it is not older than an event
        // already received (compared by ts).
        launch {
            Core.events.filter { it.optString("type") == "sync_status" && it.optString("acc") == acc }.collect {
                st.value = it.optJSONObject("status") ?: JSONObject()
            }
        }
        val snap = runCatching { Core.obj("sync.status", jo("acc" to acc)) }.getOrDefault(JSONObject())
        if (snap.optLong("ts") >= st.value.optLong("ts")) st.value = snap
    }
    return st
}

fun isSyncing(st: JSONObject) = st.optString("phase") in RUNNING

/**
 * Banner under the account switcher: progress while syncing, a short
 * "done" confirmation, and errors with "Thử lại" / "Xem log". Never silent.
 */
@Composable
fun SyncBanner(vm: AppVM, acc: String, offline: Boolean, status: JSONObject, onLog: () -> Unit) {
    val scope = rememberCoroutineScope()
    val phase = status.optString("phase")
    val ts = status.optLong("ts")
    // "Done" is only announced after a phone sync; routine reconnect syncs stay silent.
    var showDone by remember(ts) { mutableStateOf(phase == "done" && status.optBoolean("phone") && System.currentTimeMillis() - ts < 15_000) }
    // Routine syncs/offline blips are shown only if they last a while (no flashing banners).
    var slowRun by remember(phase) { mutableStateOf(phase == "phonesync") }
    LaunchedEffect(phase) { if (phase in RUNNING && phase != "phonesync") { delay(5_000); slowRun = true } }
    // Transient reconnect: NO banner at all for the first 30s offline (the
    // core retries silently and usually recovers in seconds). After 30s a
    // subtle neutral "Đang kết nối lại…" appears; it clears itself the
    // moment phase returns to online/done. Age is measured from the first
    // offline ts, which the core preserves across retries.
    var now by remember { mutableLongStateOf(System.currentTimeMillis()) }
    val reconnecting = phase == "reconnecting" || offline || (phase == "error" && !status.optBoolean("auth"))
    LaunchedEffect(reconnecting) {
        while (reconnecting) { now = System.currentTimeMillis(); delay(2_000) }
    }
    var offlineSince by remember { mutableLongStateOf(0L) }
    LaunchedEffect(reconnecting) { offlineSince = if (reconnecting) System.currentTimeMillis() else 0L }
    val statusAge = if (ts > 0) now - ts else 0L
    val longOffline = reconnecting && (statusAge > 30_000 || (offlineSince > 0 && now - offlineSince > 30_000))
    LaunchedEffect(ts) { if (showDone) { delay(6_000); showDone = false } }
    var retrying by remember { mutableStateOf(false) }
    fun retry() = scope.launch {
        retrying = true
        runCatching { Core.call("sync.retry", jo("acc" to acc)) }.onFailure { vm.toast(it.message ?: "Lỗi") }
        delay(1500)
        retrying = false
    }
    val kind = when {
        // online clears the banner promptly, even if the account-state
        // prop has not refreshed yet. Transient reconnects stay invisible
        // for 30s, then kind 3 (subtle). Red (kind 2) is auth-only: the
        // one case the user must act on.
        phase == "online" -> 0
        (phase in RUNNING && slowRun) || retrying -> 1
        phase == "error" && status.optBoolean("auth") -> 2
        phase == "shared" -> 5
        longOffline && phase != "done" -> 3
        showDone -> 4
        else -> 0
    }
    AnimatedVisibility(kind != 0, enter = fadeIn(), exit = fadeOut()) {
        val (bg, fg) = when (kind) {
            2 -> MaterialTheme.colorScheme.errorContainer to MaterialTheme.colorScheme.onErrorContainer
            // Subtle neutral, not yellow/red: a reconnect in progress.
            3 -> MaterialTheme.colorScheme.surfaceVariant to MaterialTheme.colorScheme.onSurfaceVariant
            4 -> Color(0xFFE3F6EA) to Color(0xFF1B6B3A)
            5 -> Color(0xFFE3F0FF) to Color(0xFF0B4A8F)
            else -> MaterialTheme.colorScheme.secondaryContainer to MaterialTheme.colorScheme.onSecondaryContainer
        }
        Column(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 6.dp).background(bg, RoundedCornerShape(12.dp))) {
            Row(Modifier.padding(start = 12.dp, end = 4.dp, top = 6.dp, bottom = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                when (kind) {
                    1 -> CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp, color = fg)
                    2 -> Icon(Icons.Outlined.ErrorOutline, null, Modifier.size(18.dp), tint = fg)
                    3 -> Icon(Icons.Outlined.CloudOff, null, Modifier.size(18.dp), tint = fg)
                    5 -> Icon(Icons.Outlined.PhoneAndroid, null, Modifier.size(18.dp), tint = fg)
                    else -> Icon(Icons.Outlined.CheckCircle, null, Modifier.size(18.dp), tint = fg)
                }
                Spacer(Modifier.width(10.dp))
                Column(Modifier.weight(1f)) {
                    val title = when (kind) {
                        1 -> if (status.has("pct")) "Đang đồng bộ từ điện thoại ${status.optInt("pct")}%" else "Đang đồng bộ…"
                        2 -> if (status.optBoolean("auth")) "Cần đăng nhập lại" else "Lỗi đồng bộ"
                        3 -> "Đang kết nối lại…"
                        5 -> "Tài khoản đang mở trên máy khác"
                        else -> "Đồng bộ xong ${status.optInt("convs")} hội thoại"
                    }
                    Text(title, color = fg, fontWeight = FontWeight.SemiBold, style = MaterialTheme.typography.bodyMedium)
                    // Single web session: Zalo allows one realtime socket per
                    // account, so this device stops receiving until it takes
                    // the session back. Say exactly that, with the remedy.
                    val sub = when {
                        retrying -> "Đang kết nối lại…"
                        kind == 3 -> "Tin nhắn sẽ tự về khi nối lại được. Vẫn gửi tin được, tin sẽ đi khi có mạng."
                        kind == 5 -> status.optString("text").ifBlank {
                            "Zalo chỉ cho 1 máy nhận tin realtime. Máy này vẫn gửi được; bấm \"Dùng ở máy này\" (và tắt Zalo Web/PC) để nhận tin ở đây."
                        }
                        else -> status.optString("text")
                    }
                    if (sub.isNotBlank() && kind != 4) Text(sub, color = fg, style = MaterialTheme.typography.bodySmall, maxLines = if (status.optBoolean("auth") || kind == 5) 4 else 2, overflow = TextOverflow.Ellipsis)
                }
                if (kind == 2 && status.optBoolean("auth")) TextButton(onClick = { vm.push(com.leha.zaleha.ui.Screen.AddAccount) }) { Text("Đăng nhập lại", color = fg, fontWeight = FontWeight.Bold) }
                else if (kind == 5) TextButton(onClick = { scope.launch { runCatching { Core.call("app.foreground") } } }) { Text("Dùng ở máy này", color = fg, fontWeight = FontWeight.Bold) }
                else if (kind == 2 || kind == 3) TextButton(onClick = { retry() }, enabled = !retrying) { Text("Thử lại", color = fg) }
                TextButton(onClick = onLog) { Text("Log", color = fg) }
            }
            if (kind == 1) {
                if (status.has("pct")) LinearProgressIndicator(
                    progress = { status.optInt("pct") / 100f },
                    modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp).padding(bottom = 6.dp), color = fg,
                ) else LinearProgressIndicator(Modifier.fillMaxWidth().padding(horizontal = 12.dp).padding(bottom = 6.dp), color = fg)
            }
        }
    }
}

/** Bottom sheet with the account's sync log (newest first). Contains no message content. */
@Composable
fun SyncLogSheet(vm: AppVM, acc: String, onDismiss: () -> Unit) {
    val scope = rememberCoroutineScope()
    var log by remember { mutableStateOf<List<JSONObject>?>(null) }
    suspend fun load() {
        log = runCatching { Core.arr("sync.log", jo("acc" to acc)).map { it }.reversed() }.getOrDefault(emptyList())
    }
    LaunchedEffect(acc) {
        load()
        Core.events.filter { it.optString("type") == "sync_status" && it.optString("acc") == acc }.collect { load() }
    }
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 20.dp), verticalAlignment = Alignment.CenterVertically) {
            Text("Nhật ký đồng bộ", style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.Bold, modifier = Modifier.weight(1f))
            FilledTonalButton(onClick = {
                scope.launch {
                    runCatching { Core.call("sync.retry", jo("acc" to acc)) }.onFailure { vm.toast(it.message ?: "Lỗi") }
                    delay(800); load()
                }
            }) { Text("Đồng bộ lại") }
        }
        var phone by remember { mutableStateOf(false) }
        TextButton(onClick = { phone = true }, modifier = Modifier.padding(horizontal = 12.dp)) { Text("📱 Lấy tin nhắn cũ từ điện thoại") }
        if (phone) PhoneSyncSheet(vm, acc) { phone = false }
        val list = log
        when {
            list == null -> Box(Modifier.fillMaxWidth().height(160.dp), contentAlignment = Alignment.Center) { CircularProgressIndicator() }
            list.isEmpty() -> Text("Chưa có nhật ký", Modifier.padding(20.dp), color = MaterialTheme.colorScheme.onSurfaceVariant)
            else -> LazyColumn(Modifier.fillMaxWidth().fillMaxHeight(0.92f), contentPadding = PaddingValues(16.dp)) {
                items(list) { e ->
                    val ph = e.optString("phase")
                    val color = when (ph) {
                        "error" -> MaterialTheme.colorScheme.error
                        "done" -> Color(0xFF1B8A4A)
                        else -> MaterialTheme.colorScheme.onSurface
                    }
                    Row(Modifier.fillMaxWidth().padding(vertical = 5.dp)) {
                        Text(
                            Fmt.full(e.optLong("ts")).substring(0, 16), style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.width(112.dp), softWrap = false,
                        )
                        val n = e.optInt("n", 1)
                        Text(
                            e.optString("text") + if (n > 1) " (×$n)" else "",
                            style = MaterialTheme.typography.bodySmall, color = color, modifier = Modifier.weight(1f),
                        )
                    }
                }
            }
        }
        Spacer(Modifier.height(24.dp))
    }
}

/**
 * Pull old messages from the phone (Zalo "đồng bộ tin nhắn"): the phone uploads an
 * end-to-end encrypted copy after the user taps ĐỒNG Ý in the Zalo app on the phone.
 */
@Composable
fun PhoneSyncSheet(vm: AppVM, acc: String, onDismiss: () -> Unit) {
    val scope = rememberCoroutineScope()
    val st by rememberSyncStatus(acc)
    var days by remember { mutableIntStateOf(0) }
    // Attempt-scoped status: only a status stamped at/after this attempt's
    // start may be shown. A stale error/done from an earlier attempt (or a
    // reconnect phase that replaced it) must never linger in the sheet.
    var startedAt by remember { mutableLongStateOf(0L) }
    val phase = st.optString("phase")
    val fresh = startedAt > 0 && st.optLong("ts") >= startedAt - 1_000
    val running = phase == "phonesync" && (startedAt == 0L || fresh)
    val finished = fresh && phase == "done" && st.optBoolean("phone")
    val failed = fresh && phase == "error"
    // Core moved on (reconnected/online) without a phone-sync verdict for
    // this attempt: say so plainly instead of showing the old text forever.
    val superseded = startedAt > 0 && !running && !finished && !failed &&
        phase in setOf("online", "reconnecting", "connecting") && st.optLong("ts") > startedAt
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Column(Modifier.fillMaxWidth().padding(horizontal = 20.dp).padding(bottom = 28.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Text("Đồng bộ tin nhắn cũ từ điện thoại", style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.Bold)
            Text(
                "Giống Zalo PC: điện thoại sẽ gửi bản sao tin nhắn (đã mã hoá) sang ZaLEHA.\n" +
                    "1. Giữ điện thoại có Zalo đang đăng nhập tài khoản này, có mạng.\n" +
                    "2. Bấm BẮT ĐẦU bên dưới.\n" +
                    "3. Mở Zalo trên điện thoại → bấm ĐỒNG Ý ở thông báo đồng bộ.\n" +
                    "Tin nhắn sẽ được lưu vĩnh viễn trong ZaLEHA (kể cả khi sao lưu/chuyển máy).",
                style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Text("Lấy tin nhắn trong", style = MaterialTheme.typography.labelLarge)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                listOf(14 to "14 ngày", 90 to "3 tháng", 365 to "1 năm", 0 to "Tất cả").forEach { (d, l) ->
                    FilterChip(selected = days == d, onClick = { days = d }, label = { Text(l, softWrap = false) }, enabled = !running)
                }
            }
            when {
                running -> {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
                        Spacer(Modifier.width(10.dp))
                        Text(st.optString("text").ifBlank { "Đang gửi yêu cầu tới điện thoại…" }, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.weight(1f))
                    }
                    if (st.has("pct")) LinearProgressIndicator(
                        progress = { st.optInt("pct") / 100f }, modifier = Modifier.fillMaxWidth(),
                    ) else LinearProgressIndicator(Modifier.fillMaxWidth())
                }
                finished -> Row(verticalAlignment = Alignment.CenterVertically) {
                    Icon(Icons.Outlined.CheckCircle, null, Modifier.size(20.dp), tint = Color(0xFF1B8A4A))
                    Spacer(Modifier.width(10.dp))
                    Text(st.optString("text").ifBlank { "Đồng bộ từ điện thoại xong" }, style = MaterialTheme.typography.bodyMedium, color = Color(0xFF1B8A4A), modifier = Modifier.weight(1f))
                }
                failed -> Row(verticalAlignment = Alignment.CenterVertically) {
                    Icon(Icons.Outlined.ErrorOutline, null, Modifier.size(20.dp), tint = MaterialTheme.colorScheme.error)
                    Spacer(Modifier.width(10.dp))
                    Text(st.optString("text").ifBlank { "Đồng bộ từ điện thoại chưa xong" }, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.error, modifier = Modifier.weight(1f))
                }
                superseded -> Text(
                    "Kết nối vừa thay đổi nên lượt đồng bộ này đã dừng. Giữ Zalo trên điện thoại mở rồi bấm BẮT ĐẦU lại.",
                    style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                startedAt > 0 -> Row(verticalAlignment = Alignment.CenterVertically) {
                    CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
                    Spacer(Modifier.width(10.dp))
                    Text("Đang gửi yêu cầu tới điện thoại…", style = MaterialTheme.typography.bodyMedium, modifier = Modifier.weight(1f))
                }
            }
            if (running) OutlinedButton(onClick = {
                scope.launch {
                    runCatching { Core.call("sync.phone_cancel", jo("acc" to acc)) }
                        .onFailure { vm.toast("Không dừng được đồng bộ") }
                }
            }, modifier = Modifier.fillMaxWidth()) { Text("Dừng đồng bộ") }
            else Button(
                enabled = !running, modifier = Modifier.fillMaxWidth().height(48.dp),
                onClick = {
                    startedAt = System.currentTimeMillis()
                    scope.launch {
                        runCatching { Core.call("sync.phone", jo("acc" to acc, "days" to days)) }
                            .onSuccess { vm.toast("Mở Zalo trên điện thoại và bấm ĐỒNG Ý") }
                            .onFailure { startedAt = 0L; vm.toast(it.message ?: "Lỗi") }
                    }
                },
            ) { Text(when { running -> "ĐANG ĐỒNG BỘ…"; finished -> "ĐỒNG BỘ LẠI"; failed || superseded -> "THỬ LẠI"; else -> "BẮT ĐẦU" }) }
        }
    }
}
