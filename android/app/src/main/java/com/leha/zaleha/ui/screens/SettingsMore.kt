package com.leha.zaleha.ui.screens

import android.content.Intent
import android.provider.Settings
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.leha.zaleha.Bio
import com.leha.zaleha.core.Core
import com.leha.zaleha.core.jo
import com.leha.zaleha.core.map
import com.leha.zaleha.security.AppLock
import com.leha.zaleha.ui.AppVM
import com.leha.zaleha.ui.Fmt
import com.leha.zaleha.ui.Screen
import com.leha.zaleha.ui.components.*
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject

// ---------------------------------------------------------------- whole-app lock

@Composable
fun AppLockGate(vm: AppVM, bio: Bio) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    var error by remember { mutableStateOf<String?>(null) }
    var fails by remember { mutableIntStateOf(0) }
    val useBio = AppLock.bio(ctx)
    LaunchedEffect(Unit) { if (useBio) bio("Mở khoá ZaLEHA") { ok -> if (ok) vm.unlockApp() } }
    Box(Modifier.fillMaxSize().safeDrawingPadding(), contentAlignment = Alignment.Center) {
        PinPad(
            title = "ZaLEHA", subtitle = "Nhập mã PIN để mở ứng dụng", error = error, showBiometric = useBio,
            onBiometric = { bio("Mở khoá ZaLEHA") { ok -> if (ok) vm.unlockApp() } },
            onSubmit = { pin ->
                scope.launch {
                    val ok = withContext(Dispatchers.Default) { AppLock.verify(ctx, pin) }
                    if (ok) vm.unlockApp() else {
                        fails++
                        error = "Sai mã PIN ($fails)"
                        if (fails >= 5) delay(fails * 1000L)
                    }
                }
            },
        )
    }
}

@Composable
fun AppLockSettingsScreen(vm: AppVM, bio: Bio) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    var enabled by remember { mutableStateOf(AppLock.enabled(ctx)) }
    var useBio by remember { mutableStateOf(AppLock.bio(ctx)) }
    var dialog by remember { mutableStateOf(false) }
    Column(Modifier.fillMaxSize()) {
        SimpleTopBar("Khoá app", { vm.pop() })
        Column(Modifier.verticalScroll(rememberScrollState())) {
            SectionTitle("Khoá toàn app")
            SettingRow(Icons.Outlined.Lock, if (enabled) "Đổi/Tắt mã PIN toàn app" else "Đặt mã PIN toàn app",
                if (enabled) "Đang bật — hỏi PIN khi mở app và sau 1 phút chạy nền" else "Đang tắt", onClick = { dialog = true })
            if (enabled) SwitchRow(Icons.Outlined.Fingerprint, "Mở khoá app bằng vân tay/khuôn mặt", null, useBio) { on ->
                if (on) bio("Xác nhận vân tay") { ok -> if (ok) { AppLock.setBio(ctx, true); useBio = true } }
                else { AppLock.setBio(ctx, false); useBio = false }
            }
            SectionTitle("PIN riêng từng tài khoản")
            Text("Mỗi tài khoản có thể có PIN/vân tay riêng; khi chuyển sang tài khoản đó sẽ hỏi PIN.",
                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(horizontal = 20.dp))
            vm.accounts.forEach { a ->
                SettingRow(null, a.label, if (a.locked) "Đã đặt PIN" + (if (a.bio) " · vân tay" else "") else "Chưa đặt PIN",
                    onClick = { vm.push(Screen.Privacy(a.id)) }) { Icon(Icons.Outlined.ChevronRight, null) }
            }
            Spacer(Modifier.height(32.dp))
        }
    }
    if (dialog) {
        val had = enabled
        PinDialog(had, onDismiss = { dialog = false }) { old, new ->
            scope.launch {
                val okOld = !had || (old != null && withContext(Dispatchers.Default) { AppLock.verify(ctx, old) })
                if (!okOld) { vm.toast("PIN hiện tại không đúng"); return@launch }
                withContext(Dispatchers.Default) { AppLock.setPin(ctx, new) }
                enabled = AppLock.enabled(ctx); useBio = AppLock.bio(ctx)
                vm.refreshAppLock()
                dialog = false
                vm.toast(if (new == null) "Đã tắt khoá app" else "Đã đặt mã PIN toàn app")
            }
        }
    }
}

// ---------------------------------------------------------------- notifications

@Composable
fun NotifySettingsScreen(vm: AppVM) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    Column(Modifier.fillMaxSize()) {
        SimpleTopBar("Thông báo", { vm.pop() })
        Column(Modifier.verticalScroll(rememberScrollState())) {
            Text("Mỗi thông báo ghi rõ \"Tài khoản: …\"; bấm vào mở đúng tài khoản và hội thoại. Tài khoản có khoá sẽ ẩn nội dung.",
                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(20.dp, 8.dp))
            SectionTitle("Theo tài khoản")
            vm.accounts.forEach { a ->
                SwitchRow(Icons.Outlined.Notifications, a.label, if (a.muted) "Đang tắt thông báo" else "Đang bật", !a.muted) { on ->
                    scope.launch {
                        runCatching { Core.call("accounts.mute", jo("acc" to a.id, "muted" to !on)) }.onFailure { vm.toast(it.message ?: "") }
                        vm.refreshAccounts()
                    }
                }
            }
            SectionTitle("Hệ thống")
            SettingRow(Icons.Outlined.Settings, "Cài đặt thông báo Android", "Âm thanh, rung, kênh Tin nhắn/CRM", onClick = {
                runCatching {
                    ctx.startActivity(Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, ctx.packageName))
                }
            })
        }
    }
}

// ---------------------------------------------------------------- sync

@Composable
fun SyncSettingsScreen(vm: AppVM) {
    val ctx = LocalContext.current
    var logFor by remember { mutableStateOf<String?>(null) }
    var keepAlive by remember { mutableStateOf(com.leha.zaleha.service.SyncService.enabled(ctx)) }
    var exempt by remember { mutableStateOf(com.leha.zaleha.service.SyncService.ignoringBattery(ctx)) }
    val lifecycle = androidx.compose.ui.platform.LocalLifecycleOwner.current
    DisposableEffect(lifecycle) {
        val obs = androidx.lifecycle.LifecycleEventObserver { _, e ->
            if (e == androidx.lifecycle.Lifecycle.Event.ON_RESUME) exempt = com.leha.zaleha.service.SyncService.ignoringBattery(ctx)
        }
        lifecycle.lifecycle.addObserver(obs)
        onDispose { lifecycle.lifecycle.removeObserver(obs) }
    }
    Column(Modifier.fillMaxSize()) {
        SimpleTopBar("Đồng bộ & chạy nền", { vm.pop() })
        LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 32.dp)) {
            item {
                SwitchRow(
                    Icons.Outlined.Sync, "Giữ kết nối nền",
                    "Nhận tin và chạy lịch gửi ngay cả khi đóng app", keepAlive,
                ) {
                    keepAlive = it
                    com.leha.zaleha.service.SyncService.setEnabled(ctx, it)
                }
                SettingRow(
                    Icons.Outlined.BatteryChargingFull, "Bỏ tối ưu pin",
                    if (exempt) "Đã bật — chạy nền ổn định" else "Nên bật để hệ thống không dừng ZaLEHA",
                    onClick = { if (!exempt) com.leha.zaleha.service.SyncService.requestBatteryExemption(ctx) },
                )
                Text(
                    "Không mở Zalo Web/PC cùng lúc với ZaLEHA cho cùng tài khoản — Zalo chỉ cho 1 phiên web, mở song song sẽ mất tin realtime.",
                    style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.error,
                    modifier = Modifier.padding(horizontal = 20.dp, vertical = 8.dp),
                )
                Text(
                    "Tin mới hiện ngay khi kết nối. Để lấy tin cũ, bấm \"Lấy tin nhắn cũ từ điện thoại\" ở từng tài khoản rồi bấm ĐỒNG Ý trong Zalo trên điện thoại.",
                    style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(horizontal = 20.dp, vertical = 4.dp),
                )
                SectionTitle("Tài khoản")
            }
            items(vm.accounts, key = { it.id }) { a -> SyncAccountCard(vm, a.id, a.label, a.state) { logFor = a.id } }
        }
    }
    logFor?.let { SyncLogSheet(vm, it) { logFor = null } }
}

@Composable
private fun SyncAccountCard(vm: AppVM, acc: String, label: String, state: Int, onLog: () -> Unit) {
    val scope = rememberCoroutineScope()
    val st by rememberSyncStatus(acc)
    var busy by remember { mutableStateOf(false) }
    val phase = st.optString("phase")
    Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Avatar(label, acc, 40.dp)
            Spacer(Modifier.width(12.dp))
            Column(Modifier.weight(1f)) {
                Text(label, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                val (txt, color) = when {
                    isSyncing(st) -> "Đang đồng bộ…" to MaterialTheme.colorScheme.primary
                    phase == "error" -> "Lỗi đồng bộ" to MaterialTheme.colorScheme.error
                    state == 2 -> "Đã kết nối" + (if (st.has("convs")) " · ${st.optInt("convs")} hội thoại" else "") to Color(0xFF15A85F)
                    state == 1 -> "Đang kết nối…" to MaterialTheme.colorScheme.onSurfaceVariant
                    else -> "Ngoại tuyến" to MaterialTheme.colorScheme.onSurfaceVariant
                }
                Text(txt, color = color, style = MaterialTheme.typography.bodySmall)
            }
        }
        val lastSync = st.optLong("ts")
        st.optString("text").takeIf { it.isNotEmpty() }?.let {
            Text(it + (if (lastSync > 0) " · " + Fmt.full(lastSync) else ""), style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(start = 52.dp, top = 2.dp))
        }
        if (st.optString("text").isEmpty() && lastSync > 0) {
            Text("Đồng bộ lần cuối: " + Fmt.full(lastSync), style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(start = 52.dp, top = 2.dp))
        }
        Row(Modifier.padding(start = 52.dp, top = 4.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Button(enabled = !busy, onClick = {
                scope.launch {
                    busy = true
                    runCatching { Core.call("sync.retry", jo("acc" to acc)) }.onSuccess { vm.toast("Đang đồng bộ lại $label") }.onFailure { vm.toast(it.message ?: "") }
                    delay(1500); busy = false
                }
            }) { Text("Đồng bộ lại") }
            OutlinedButton(onClick = onLog) { Text("Nhật ký lỗi") }
        }
        var phone by remember { mutableStateOf(false) }
        FilledTonalButton(onClick = { phone = true }, modifier = Modifier.padding(start = 52.dp, top = 4.dp)) { Text("📱 Lấy tin nhắn cũ từ điện thoại") }
        if (phone) PhoneSyncSheet(vm, acc) { phone = false }
        if (isSyncing(st)) LinearProgressIndicator(Modifier.fillMaxWidth().padding(start = 52.dp, top = 6.dp))
        HorizontalDivider(Modifier.padding(top = 10.dp))
    }
}

// ---------------------------------------------------------------- recall log

@Composable
fun RecallLogScreen(vm: AppVM, acc: String) {
    var q by remember { mutableStateOf("") }
    var list by remember { mutableStateOf<List<JSONObject>?>(null) }
    suspend fun load() { list = runCatching { Core.arr("recall.log", jo("acc" to acc, "q" to q, "limit" to 300)).map { it } }.getOrDefault(emptyList()) }
    LaunchedEffect(q) { delay(150); load() }
    LaunchedEffect(acc) { Core.events.filter { it.optString("type") == "recall_logged" && it.optString("acc") == acc }.collect { load() } }
    Column(Modifier.fillMaxSize()) {
        SimpleTopBar("Nhật ký thu hồi", { vm.pop() })
        OutlinedTextField(q, { q = it }, Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 6.dp), singleLine = true,
            leadingIcon = { Icon(Icons.Outlined.Search, null) }, placeholder = { Text("Tìm người gửi, hội thoại, nội dung") })
        val l = list
        when {
            l == null -> SkeletonList()
            l.isEmpty() -> EmptyState(Icons.Outlined.History, "Chưa có tin bị thu hồi", "Khi ai đó thu hồi tin, nội dung vẫn được giữ trên máy và ghi lại ở đây")
            else -> LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 24.dp)) {
                items(l, key = { it.optLong("id") }) { r ->
                    Column(Modifier.fillMaxWidth().pressable(onClick = {
                        vm.openChat(acc, r.optString("conv"), r.optString("title").ifEmpty { r.optString("sender") })
                    }).padding(horizontal = 16.dp, vertical = 10.dp)) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Text(
                                (if (r.optBoolean("mine")) "Bạn" else r.optString("sender").ifEmpty { "Không rõ" }) +
                                    (r.optString("title").takeIf { it.isNotEmpty() && it != r.optString("sender") }?.let { " · $it" } ?: ""),
                                Modifier.weight(1f), fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis,
                            )
                            Text("thu hồi " + Fmt.full(r.optLong("recalledAt")), style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.error, softWrap = false)
                        }
                        Text(r.optString("preview"), style = MaterialTheme.typography.bodyMedium, maxLines = 4, overflow = TextOverflow.Ellipsis)
                        if (r.optLong("msgTs") > 0) Text("Gửi lúc " + Fmt.full(r.optLong("msgTs")), style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    HorizontalDivider(Modifier.padding(start = 16.dp))
                }
            }
        }
    }
}
