package com.leha.zaleha.ui.screens

import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.core.content.FileProvider
import com.leha.zaleha.BuildConfig
import com.leha.zaleha.call.ZaloCallAccessCard
import com.leha.zaleha.Bio
import com.leha.zaleha.core.Core
import com.leha.zaleha.core.jo
import com.leha.zaleha.core.map
import com.leha.zaleha.desktop.DesktopPairingScreen
import com.leha.zaleha.media.ImageCache
import com.leha.zaleha.ui.AppVM
import com.leha.zaleha.ui.Fmt
import com.leha.zaleha.ui.Screen
import com.leha.zaleha.ui.components.*
import com.leha.zaleha.ui.theme.Accents
import com.leha.zaleha.ui.theme.BubbleColors
import com.leha.zaleha.ui.theme.LocalChatColors
import com.leha.zaleha.ui.theme.parseColor
import kotlinx.coroutines.launch
import org.json.JSONObject
import java.io.File

@Composable
fun SettingsScreen(vm: AppVM) {
    var showDesktopSync by remember { mutableStateOf(false) }
    val acc = vm.active
    val ctx = LocalContext.current
    val keepAlive = com.leha.zaleha.service.SyncService.enabled(ctx)
    Column(Modifier.fillMaxSize()) {
        SimpleTopBar("Cài đặt", { vm.pop() })
        Column(Modifier.verticalScroll(rememberScrollState())) {
            if (acc != null) {
                Row(
                    Modifier.fillMaxWidth().clickable { vm.push(Screen.AccountsSettings) }.padding(horizontal = 20.dp, vertical = 12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Avatar(acc.label, acc.id, 44.dp)
                    Spacer(Modifier.width(12.dp))
                    Column(Modifier.weight(1f)) {
                        Text(acc.label, style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        Text("Đang dùng · ${vm.accounts.size}/${vm.maxAccounts} tài khoản", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    Icon(Icons.Outlined.ChevronRight, null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                HorizontalDivider(Modifier.padding(horizontal = 20.dp))
            }
            SectionTitle("Tài khoản")
            SettingRow(Icons.Outlined.ManageAccounts, "Tài khoản", "Thêm, chuyển hoặc xoá tài khoản", onClick = { vm.push(Screen.AccountsSettings) })
            SettingRow(Icons.Outlined.Lock, "Khoá app", "Mã PIN và vân tay", onClick = { vm.push(Screen.AppLockSettings) })
            SectionTitle("Trò chuyện")
            if (acc != null) {
                SettingRow(Icons.Outlined.Shield, "Quyền riêng tư", "Đã xem, đã nhận, đang nhập", onClick = { vm.push(Screen.Privacy(acc.id)) })
                SettingRow(Icons.Outlined.VisibilityOff, "Ẩn hội thoại", "Hội thoại đã ẩn, mở bằng mã PIN", onClick = { vm.push(Screen.Hidden(acc.id)) })
            }
            SettingRow(Icons.Outlined.VisibilityOff, "Ẩn thông tin", "Ẩn tên, ảnh và tin gần nhất", onClick = { vm.push(Screen.MaskSettings) })
            if (acc != null) {
                SettingRow(Icons.Outlined.History, "Tin thu hồi", "Xem lại tin đã bị thu hồi", onClick = { vm.push(Screen.RecallLog(acc.id)) })
            }
            SectionTitle("Thông báo & đồng bộ")
            SettingRow(Icons.Outlined.Notifications, "Thông báo", "Bật/tắt theo từng tài khoản", onClick = { vm.push(Screen.NotifySettings) })
            SettingRow(
                Icons.Outlined.Sync, "Đồng bộ & chạy nền",
                if (keepAlive) "Giữ kết nối nền: đang bật" else "Giữ kết nối nền: đang tắt",
                onClick = { vm.push(Screen.SyncSettings) },
            )
            SettingRow(
                Icons.Outlined.Laptop, "Đồng bộ với máy tính",
                "ZaLEHA Desktop trên Windows · nhắn tin realtime qua Wi-Fi",
                onClick = { showDesktopSync = true },
            )
            ZaloCallAccessCard()
            if (acc != null) {
                SectionTitle("Công cụ")
                SettingRow(Icons.Outlined.Build, "Công cụ", "Chăm sóc hội viên CLB & nhân sự: sinh nhật, lịch, kết bạn", onClick = { vm.push(Screen.ToolsHub(acc.id)) })
            }
            SectionTitle("Dữ liệu")
            SettingRow(Icons.Outlined.Backup, "Sao lưu & chuyển máy", "Sao lưu, xuất Excel, chuyển điện thoại", onClick = { vm.push(Screen.Backup) })
            SettingRow(Icons.Outlined.CleaningServices, "Dọn cache", "Giải phóng dung lượng trên máy", onClick = { vm.push(Screen.Storage) })
            SectionTitle("Chung")
            SettingRow(Icons.Outlined.Palette, "Giao diện", "Chủ đề, màu sắc, cỡ chữ", onClick = { vm.push(Screen.Appearance) })
            val night = vm.settings["theme_mode"] == "dark"
            SwitchRow(Icons.Outlined.DarkMode, "Chế độ đêm", "Bật nhanh nền tối", night) { vm.setSetting("theme_mode", if (it) "dark" else "light") }
            SettingRow(Icons.Outlined.SystemUpdate, "Cập nhật ứng dụng", "Phiên bản ${BuildConfig.VERSION_NAME}", onClick = { vm.push(Screen.Update) })
            SettingRow(Icons.Outlined.Info, "Giới thiệu", "ZaLEHA · by Le Ha", onClick = { vm.push(Screen.About) })
            Spacer(Modifier.height(32.dp))
        }
    }
    if (showDesktopSync) {
        Dialog(
            onDismissRequest = { showDesktopSync = false },
            properties = DialogProperties(usePlatformDefaultWidth = false),
        ) {
            DesktopPairingScreen(onBack = { showDesktopSync = false })
        }
    }
}

/** CRM modules for one account; each module can be switched off without losing its data. */
@Composable
fun CrmHubScreen(vm: AppVM, acc: String) {
    val modules = listOf(
        Triple("customers", "Hội viên & nhân sự", "Danh sách hội viên CLB, nhân sự công ty") to Icons.Outlined.Groups,
        Triple("birthday", "Sinh nhật", "Hội viên sắp sinh nhật, gửi lời chúc") to Icons.Outlined.Cake,
        Triple("relay", "Trực nick", "Chuyển tin về nhóm chung") to Icons.Outlined.SupportAgent,
        Triple("jobs", "Lịch gửi", "Gửi tin theo lịch hẹn") to Icons.Outlined.Schedule,
        Triple("templates", "Mẫu tin", "Mẫu lời chúc và tin nhắn") to Icons.Outlined.Description,
        Triple("log", "Nhật ký gửi", "Lịch sử gửi và giới hạn mỗi ngày") to Icons.Outlined.ReceiptLong,
    )
    Column(Modifier.fillMaxSize()) {
        SimpleTopBar("Công cụ", { vm.pop() })
        Column(Modifier.verticalScroll(rememberScrollState())) {
            Text(
                "Tắt một mục chỉ ẩn mục đó khỏi danh sách này, dữ liệu vẫn được giữ nguyên.",
                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(horizontal = 20.dp, vertical = 10.dp),
            )
            modules.forEach { (m, icon) ->
                val (key, title, subtitle) = m
                val enabled = vm.settings["crm_mod_$key"] != "0"
                Box(Modifier.alpha(if (enabled) 1f else 0.45f)) {
                    SettingRow(
                        icon, title, subtitle,
                        onClick = if (enabled) ({ vm.push(Screen.Crm(acc, key)) }) else null,
                    ) {
                        Switch(checked = enabled, onCheckedChange = { vm.setSetting("crm_mod_$key", if (it) "1" else "0") })
                    }
                }
            }
            Spacer(Modifier.height(32.dp))
        }
    }
}

/** Một tab Công cụ duy nhất: lưới gọn, nhóm theo việc. */
@Composable
fun ToolsHubScreen(vm: AppVM, acc: String) {
    val mobileContext = LocalContext.current
    val prefs = remember { mobileContext.getSharedPreferences("tool_pins", 0) }
    var pins by remember(acc) { mutableStateOf(prefs.getStringSet(acc, emptySet()).orEmpty().toSet()) }
    var edit by remember { mutableStateOf(false) }
    var query by rememberSaveable { mutableStateOf("") }
    fun normalize(text: String) = java.text.Normalizer.normalize(text.lowercase().replace('đ','d'),
        java.text.Normalizer.Form.NFD).filterNot { it.category == CharCategory.NON_SPACING_MARK }
    val groups = listOf(
        "Gọi và chia sẻ · thử nghiệm" to listOf(
            Triple(Icons.Outlined.Call, "CTDOZLite · Chat và thử gọi thoại") { com.leha.zaleha.openCtdo(mobileContext) },
            Triple(Icons.Outlined.Call, "Thoại và video") { com.leha.zaleha.mobile.openMobile(mobileContext, acc, false) },
            Triple(Icons.Outlined.Public, "Nhật ký") { com.leha.zaleha.mobile.openMobile(mobileContext, acc, true) },
        ),
        "Chăm sóc hội viên & nhân sự" to listOf(
            Triple(Icons.Outlined.Cake, "Sinh nhật") { vm.push(Screen.Crm(acc, "birthday")) },
            Triple(Icons.Outlined.CalendarMonth, "Lịch cá nhân") { vm.push(Screen.Crm(acc, "calendar")) },
            Triple(Icons.Outlined.Groups, "Hội viên") { vm.push(Screen.Crm(acc, "customers")) },
            Triple(Icons.Outlined.HowToReg, "Kết bạn") { vm.push(Screen.Crm(acc, "friends")) },
            Triple(Icons.Outlined.PersonAddAlt, "Mời kết bạn") { vm.push(Screen.BulkFriend(acc)) },
            Triple(Icons.Outlined.HourglassBottom, "Chưa trả lời") { vm.push(Screen.Unanswered) },
            Triple(Icons.Outlined.PersonSearch, "Ít tương tác") { vm.push(Screen.Friends(acc)) },
            Triple(Icons.Outlined.Alarm, "Nhắc việc") { vm.push(Screen.Reminders(acc)) },
        ),
        "Gửi tin & tự động" to listOf(
            Triple(Icons.Outlined.Schedule, "Lịch gửi") { vm.push(Screen.Crm(acc, "jobs")) },
            Triple(Icons.Outlined.Description, "Mẫu tin") { vm.push(Screen.Crm(acc, "templates")) },
            Triple(Icons.Outlined.Bolt, "Trả lời nhanh") { vm.push(Screen.QuickReplies(acc)) },
            Triple(Icons.Outlined.Campaign, "Gửi hàng loạt") { vm.push(Screen.Broadcast(acc)) },
            Triple(Icons.Outlined.SupportAgent, "Trực nick") { vm.push(Screen.Crm(acc, "relay")) },
            Triple(Icons.Outlined.AutoAwesome, "AI tự động") { vm.push(Screen.AiHub(acc)) },
            Triple(Icons.Outlined.ReceiptLong, "Nhật ký gửi") { vm.push(Screen.Crm(acc, "log")) },
        ),
        "Khác" to listOf(
            Triple(Icons.Outlined.WorkspacePremium, "Mở rộng") { vm.push(Screen.ProTools(acc)) },
            Triple(Icons.Outlined.Extension, "Tiện ích") { vm.push(Screen.Extensions(acc)) },
        ),
    )
    val needle = normalize(query.trim())
    val filtered = groups.map { (title, entries) ->
        title to entries.filter { needle in normalize(it.second + " " + title) }
    }
    val pinned = filtered.flatMap { it.second }.filter { it.second in pins }
    val visible = if (pinned.isEmpty() || edit) filtered else
        listOf("Đã ghim" to pinned) + filtered.map { (title, entries) ->
            title to entries.filterNot { it.second in pins }
        }
    Column(Modifier.fillMaxSize()) {
        SimpleTopBar("Công cụ", { vm.pop() })
        Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 12.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                OutlinedTextField(query, { query = it }, singleLine = true,
                    placeholder = { Text("Tìm công cụ") }, modifier = Modifier.weight(1f),
                    leadingIcon = { Icon(Icons.Outlined.Search, null) },
                    trailingIcon = { if (query.isNotEmpty()) IconButton({ query = "" }) { Icon(Icons.Outlined.Close, "Xóa") } })
                TextButton({ edit = !edit }) { Text(if (edit) "Xong" else "Ghim") }
            }
            if (edit) Text("Chạm công cụ để ghim hoặc bỏ ghim.", Modifier.padding(8.dp))
            if (visible.all { it.second.isEmpty() }) Text("Không tìm thấy công cụ.", Modifier.padding(16.dp))
            visible.filter { it.second.isNotEmpty() }.forEach { (title, items) ->
                Text(title, fontWeight = FontWeight.SemiBold,
                    modifier = Modifier.padding(top = 16.dp, bottom = 8.dp, start = 4.dp))
                items.chunked(4).forEach { row ->
                    Row(Modifier.fillMaxWidth()) {
                        row.forEach { (icon, label, onClick) ->
                            Column(
                                Modifier.weight(1f).pressable(onClick = {
                                    if (!edit) onClick() else {
                                        pins = if (label in pins) pins - label else pins + label
                                        prefs.edit().putStringSet(acc, pins).apply()
                                    }
                                }).padding(vertical = 10.dp),
                                horizontalAlignment = Alignment.CenterHorizontally,
                            ) {
                                Box(
                                    Modifier.size(52.dp).background(MaterialTheme.colorScheme.surfaceVariant, RoundedCornerShape(16.dp)),
                                    contentAlignment = Alignment.Center,
                                ) { Icon(if (edit && label in pins) Icons.Outlined.CheckCircle else icon, label, Modifier.size(26.dp), tint = MaterialTheme.colorScheme.primary) }
                                Spacer(Modifier.height(6.dp))
                                Text(label, fontSize = 12.sp, maxLines = 2, textAlign = TextAlign.Center, lineHeight = 14.sp)
                            }
                        }
                        repeat(4 - row.size) { Spacer(Modifier.weight(1f)) }
                    }
                }
            }
            Spacer(Modifier.height(32.dp))
        }
    }
}

@Composable
fun AppearanceScreen(vm: AppVM) {
    val mode = vm.settings["theme_mode"] ?: "system"
    Column(Modifier.fillMaxSize()) {
        SimpleTopBar("Giao diện", { vm.pop() })
        Column(Modifier.verticalScroll(rememberScrollState())) {
            SectionTitle("Chế độ")
            Row(Modifier.padding(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                listOf("system" to "Theo máy", "light" to "Ngày", "dark" to "Đêm", "auto" to "Tự động").forEach { (k, l) ->
                    FilterChip(mode == k, { vm.setSetting("theme_mode", k) }, { Text(l) })
                }
            }
            if (mode == "auto") {
                val from = vm.settings["night_from"]?.toIntOrNull() ?: 18
                val to = vm.settings["night_to"]?.toIntOrNull() ?: 6
                Text("Ban đêm từ ${"%02d".format(from)}:00 đến ${"%02d".format(to)}:00", Modifier.padding(horizontal = 20.dp, vertical = 6.dp), style = MaterialTheme.typography.bodySmall)
                Text("Bắt đầu đêm", Modifier.padding(horizontal = 20.dp), style = MaterialTheme.typography.labelMedium)
                Slider(from.toFloat(), { vm.setSetting("night_from", it.toInt().toString()) }, valueRange = 0f..23f, steps = 22, modifier = Modifier.padding(horizontal = 20.dp))
                Text("Hết đêm", Modifier.padding(horizontal = 20.dp), style = MaterialTheme.typography.labelMedium)
                Slider(to.toFloat(), { vm.setSetting("night_to", it.toInt().toString()) }, valueRange = 0f..23f, steps = 22, modifier = Modifier.padding(horizontal = 20.dp))
            }
            SectionTitle("Tab hiển thị ở thanh dưới")
            val hiddenTabs = com.leha.zaleha.ui.UiPrefs.hiddenTabs
            listOf("Danh bạ", "Nhóm", "Hộp chung", "CRM").forEach { t ->
                SwitchRow(null, t, null, t !in hiddenTabs) { on ->
                    val next = if (on) hiddenTabs - t else hiddenTabs + t
                    vm.setSetting("hide_tabs", next.joinToString(","))
                }
            }
            Text("Ứng dụng không có quảng cáo. Tin nhắn và Cá nhân luôn hiện.", Modifier.padding(horizontal = 16.dp, vertical = 4.dp),
                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            SectionTitle("Màu chủ đạo")
            ColorRow(Accents, vm.settings["accent"] ?: Accents[0]) { vm.setSetting("accent", it) }
            SectionTitle("Màu bong bóng của tôi")
            ColorRow(BubbleColors, vm.settings["bubble_color"] ?: "") { vm.setSetting("bubble_color", it) }
            SectionTitle("Cỡ chữ toàn app")
            val fs = vm.settings["font_scale"]?.toFloatOrNull() ?: 0.92f
            Text("${(fs * 100).toInt()}%", style = MaterialTheme.typography.bodySmall, modifier = Modifier.padding(horizontal = 20.dp))
            Slider(fs, { vm.setSetting("font_scale", "%.2f".format(java.util.Locale.US, it)) }, valueRange = 0.75f..1.3f, steps = 10, modifier = Modifier.padding(horizontal = 20.dp))
            SectionTitle("Độ gọn giao diện (nút, khoảng cách, ảnh)")
            val us = vm.settings["ui_scale"]?.toFloatOrNull() ?: 0.92f
            Text(if (us < 0.9f) "Rất gọn" else if (us < 0.97f) "Gọn" else if (us < 1.04f) "Chuẩn" else "Thoáng", style = MaterialTheme.typography.bodySmall, modifier = Modifier.padding(horizontal = 20.dp))
            Slider(us, { vm.setSetting("ui_scale", "%.2f".format(java.util.Locale.US, it)) }, valueRange = 0.8f..1.1f, steps = 5, modifier = Modifier.padding(horizontal = 20.dp))
            SectionTitle("Chữ trong khung chat")
            val cs = vm.settings["chat_text_scale"]?.toFloatOrNull() ?: 0.94f
            Text("Cỡ chữ tin nhắn: ${(cs * 100).toInt()}%", Modifier.padding(horizontal = 20.dp), style = MaterialTheme.typography.bodySmall)
            Slider(cs, { vm.setSetting("chat_text_scale", "%.2f".format(java.util.Locale.US, it)) }, valueRange = 0.75f..1.4f, steps = 12, modifier = Modifier.padding(horizontal = 20.dp))
            val dens = vm.settings["chat_density"] ?: "compact"
            Text("Khoảng cách dòng & bong bóng", Modifier.padding(horizontal = 20.dp), style = MaterialTheme.typography.bodySmall)
            Row(Modifier.padding(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                listOf("compact" to "Gọn", "normal" to "Vừa", "comfy" to "Thoáng").forEach { (k, l) ->
                    FilterChip(dens == k, { vm.setSetting("chat_density", k) }, { Text(l) })
                }
            }
            SectionTitle("Độ bo góc bong bóng")
            val r = vm.settings["bubble_radius"]?.toFloatOrNull() ?: 18f
            Slider(r, { vm.setSetting("bubble_radius", it.toInt().toString()) }, valueRange = 4f..26f, modifier = Modifier.padding(horizontal = 20.dp))
            SectionTitle("Xem trước")
            val cc = LocalChatColors.current
            Column(Modifier.padding(16.dp).fillMaxWidth()) {
                Text("Chào bạn 👋\nTin nhắn nhiều dòng để xem giãn dòng", color = cc.onOther, fontSize = (16 * cc.textScale).sp, lineHeight = (16 * cc.textScale * cc.lineMul).sp,
                    modifier = Modifier.clip(RoundedCornerShape(cc.radius)).background(cc.other).padding(horizontal = cc.padH, vertical = cc.padV))
                Spacer(Modifier.height(6.dp))
                Text("Giao diện áp dụng cho tất cả tài khoản", color = cc.onMine, modifier = Modifier.align(Alignment.End).clip(RoundedCornerShape(cc.radius)).background(cc.mine).padding(10.dp))
            }
            Spacer(Modifier.height(32.dp))
        }
    }
}

@Composable
private fun ColorRow(colors: List<String>, selected: String, onPick: (String) -> Unit) {
    Row(Modifier.padding(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        colors.forEach { hex ->
            val c = parseColor(hex, MaterialTheme.colorScheme.primary.copy(alpha = 0.25f))
            Box(
                Modifier.size(34.dp).clip(CircleShape).background(c)
                    .border(if (hex.equals(selected, true)) 3.dp else 0.dp, MaterialTheme.colorScheme.onBackground, CircleShape)
                    .clickable { onPick(hex) },
                contentAlignment = Alignment.Center,
            ) { if (hex.isEmpty()) Text("A", style = MaterialTheme.typography.labelSmall) }
        }
    }
}

/** Per-account privacy & lock settings. */
@Composable
fun PrivacyScreen(vm: AppVM, acc: String, bio: Bio) {
    val scope = rememberCoroutineScope()
    var p by remember { mutableStateOf<JSONObject?>(null) }
    var pinDialog by remember { mutableStateOf<String?>(null) }
    val label = vm.accounts.firstOrNull { it.id == acc }?.label ?: ""
    suspend fun load() { p = runCatching { Core.obj("privacy.get", jo("acc" to acc)) }.getOrNull() }
    LaunchedEffect(acc) { load() }
    fun set(key: String, on: Boolean) = scope.launch {
        runCatching { Core.call("privacy.set", jo("acc" to acc, "key" to key, "on" to on)) }.onFailure { vm.toast(it.message ?: "") }
        load()
    }
    Column(Modifier.fillMaxSize()) {
        SimpleTopBar("Riêng tư · $label", { vm.pop() })
        val v = p ?: return@Column
        Column(Modifier.verticalScroll(rememberScrollState())) {
            SectionTitle("Trạng thái hoạt động")
            SwitchRow(Icons.Outlined.Keyboard, "Ẩn \"Đang soạn tin\"", "Người khác không thấy bạn đang gõ", v.optBoolean("blockTyping")) { set("blockTyping", it) }
            SwitchRow(Icons.Outlined.Done, "Ẩn \"Đã nhận\"", "Không gửi xác nhận đã nhận tin", v.optBoolean("blockDelivered")) { set("blockDelivered", it) }
            SwitchRow(Icons.Outlined.DoneAll, "Ẩn \"Đã xem\"", "Đọc tin mà không báo đã xem", v.optBoolean("blockSeen")) { set("blockSeen", it) }
            SectionTitle("Tin nhắn")
            SwitchRow(Icons.Outlined.History, "Giữ tin đã thu hồi", "Lưu bản sao trên máy khi người gửi thu hồi", v.optBoolean("keepRecalled")) { set("keepRecalled", it) }
            SwitchRow(Icons.Outlined.Link, "Xem trước liên kết", "Tải tiêu đề trang khi có link", v.optBoolean("linkPreview")) { set("linkPreview", it) }
            SectionTitle("Khoá tài khoản này")
            SettingRow(Icons.Outlined.Pin, if (v.optBoolean("appPin")) "Đổi/Tắt mã PIN khoá" else "Đặt mã PIN khoá", "Yêu cầu PIN khi mở tài khoản này", onClick = { pinDialog = "app" })
            if (v.optBoolean("appPin")) SwitchRow(Icons.Outlined.Fingerprint, "Mở khoá bằng sinh trắc học", null, v.optBoolean("appBio")) { on ->
                if (on) bio("Xác nhận sinh trắc học") { ok -> if (ok) set("appBio", true) } else set("appBio", false)
            }
            SectionTitle("Hội thoại ẩn")
            SettingRow(Icons.Outlined.Lock, if (v.optBoolean("hiddenPin")) "Đổi/Tắt PIN hội thoại ẩn" else "Đặt PIN hội thoại ẩn", onClick = { pinDialog = "hidden" })
            if (v.optBoolean("hiddenPin")) SwitchRow(Icons.Outlined.Fingerprint, "Mở hội thoại ẩn bằng vân tay", null, v.optBoolean("hiddenBio")) { on ->
                if (on) bio("Xác nhận sinh trắc học") { ok -> if (ok) set("hiddenBio", true) } else set("hiddenBio", false)
            }
            Spacer(Modifier.height(32.dp))
        }
    }
    pinDialog?.let { which ->
        val has = p?.optBoolean(if (which == "app") "appPin" else "hiddenPin") == true
        PinDialog(has, onDismiss = { pinDialog = null }) { old, new ->
            scope.launch {
                runCatching { Core.call("pin.set", jo("acc" to acc, "which" to which, "old" to old, "pin" to new)) }
                    .onSuccess {
                        vm.toast(if (new == null) "Đã tắt mã PIN" else "Đã lưu mã PIN")
                        if (which == "app") vm.unlocked[acc] = true
                        pinDialog = null
                        vm.refreshAccounts()
                    }
                    .onFailure { vm.toast(it.message ?: "") }
                load()
            }
        }
    }
}

@Composable
internal fun PinDialog(hasPin: Boolean, onDismiss: () -> Unit, onSave: (String?, String?) -> Unit) {
    var old by remember { mutableStateOf("") }
    var new by remember { mutableStateOf("") }
    val kb = KeyboardOptions(keyboardType = KeyboardType.NumberPassword)
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(if (hasPin) "Đổi mã PIN" else "Đặt mã PIN") },
        text = {
            Column {
                if (hasPin) OutlinedTextField(old, { old = it.filter(Char::isDigit).take(8) }, label = { Text("PIN hiện tại") }, singleLine = true, keyboardOptions = kb, visualTransformation = PasswordVisualTransformation())
                OutlinedTextField(new, { new = it.filter(Char::isDigit).take(8) }, label = { Text("PIN mới (4–8 số)") }, singleLine = true, keyboardOptions = kb, visualTransformation = PasswordVisualTransformation())
            }
        },
        confirmButton = { TextButton({ onSave(old.ifEmpty { null }, new) }, enabled = new.length >= 4) { Text("Lưu") } },
        dismissButton = {
            Row {
                if (hasPin) TextButton({ onSave(old, null) }, enabled = old.length >= 4) { Text("Tắt PIN", color = MaterialTheme.colorScheme.error) }
                TextButton(onDismiss) { Text("Huỷ") }
            }
        },
    )
}

@Composable
fun AccountsSettingsScreen(vm: AppVM) {
    val scope = rememberCoroutineScope()
    var confirmDel by remember { mutableStateOf<com.leha.zaleha.core.Account?>(null) }
    confirmDel?.let { a ->
        AlertDialog(
            onDismissRequest = { confirmDel = null },
            title = { Text("Xoá tài khoản \"${a.label}\" khỏi máy?") },
            text = { Text("Chỉ xoá dữ liệu và phiên đăng nhập của tài khoản này. Các tài khoản khác giữ nguyên.") },
            confirmButton = {
                TextButton(onClick = {
                    confirmDel = null
                    scope.launch {
                        runCatching { Core.call("accounts.remove", jo("acc" to a.id)) }.onFailure { vm.toast(it.message ?: "") }
                        vm.refreshAccounts()
                    }
                }) { Text("Xoá", color = MaterialTheme.colorScheme.error) }
            },
            dismissButton = { TextButton(onClick = { confirmDel = null }) { Text("Huỷ") } },
        )
    }
    var max by remember { mutableFloatStateOf(vm.maxAccounts.toFloat()) }
    Column(Modifier.fillMaxSize()) {
        SimpleTopBar("Tài khoản", { vm.pop() })
        SectionTitle("Số tài khoản tối đa: ${max.toInt()}")
        Slider(
            max, { max = it }, valueRange = 1f..10f, steps = 8, modifier = Modifier.padding(horizontal = 20.dp),
            onValueChangeFinished = {
                scope.launch {
                    runCatching { Core.call("accounts.set_max", jo("max" to max.toInt())) }
                        .onFailure { vm.toast(it.message ?: ""); max = vm.maxAccounts.toFloat() }
                    vm.refreshAccounts()
                }
            },
        )
        Text("Mặc định 5, tối đa 10 tài khoản đăng nhập cùng lúc.", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(horizontal = 20.dp))
        SectionTitle("Đã đăng nhập")
        LazyColumn {
            items(vm.accounts, key = { it.id }) { a ->
                SettingRow(null, a.label + if (a.id == vm.activeId) " (đang dùng)" else "",
                    (if (a.broken) "Lỗi khoá dữ liệu · " else "") + when (a.state) { 2 -> "Trực tuyến"; 1 -> "Đang kết nối"; else -> "Ngoại tuyến" } + " · ${a.unread} chưa đọc · bấm để chuyển",
                    onClick = { vm.switchAccount(a.id); vm.resetTo(Screen.Home) }) {
                    IconButton(onClick = { confirmDel = a }) { Icon(Icons.Outlined.Delete, "Xoá tài khoản", tint = MaterialTheme.colorScheme.error) }
                }
            }
            if (vm.accounts.size < vm.maxAccounts) item {
                SettingRow(Icons.Filled.Add, "Thêm tài khoản", onClick = { vm.push(Screen.AddAccount) })
            }
        }
    }
}

@Composable
fun StorageScreen(vm: AppVM) {
    val scope = rememberCoroutineScope()
    var stats by remember { mutableStateOf<List<JSONObject>?>(null) }
    suspend fun load() { stats = runCatching { Core.arr("cache.stats").map { it } }.getOrDefault(emptyList()) }
    LaunchedEffect(Unit) { load() }
    fun clear(acc: String, conv: String?) = scope.launch {
        val freed = runCatching { (Core.call("cache.clear", jo("acc" to acc, "conv" to conv)) as? Number)?.toLong() ?: 0L }.getOrDefault(0L)
        ImageCache.clear()
        vm.toast("Đã giải phóng ${Fmt.bytes(freed)}")
        load()
    }
    Column(Modifier.fillMaxSize()) {
        SimpleTopBar("Bộ nhớ", { vm.pop() })
        val list = stats
        if (list == null) SkeletonList(4) else LazyColumn {
            items(list, key = { it.optString("acc") }) { a ->
                var open by remember { mutableStateOf(false) }
                val convs = a.optJSONArray("convs")?.map { it } ?: emptyList()
                Card(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 6.dp)) {
                    Row(Modifier.clickable { open = !open }.padding(16.dp), verticalAlignment = Alignment.CenterVertically) {
                        Avatar(a.optString("label"), a.optString("acc"), 40.dp)
                        Spacer(Modifier.width(12.dp))
                        Column(Modifier.weight(1f)) {
                            Text(a.optString("label"), fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            Text("Tệp đệm ${Fmt.bytes(a.optLong("bytes"))} · CSDL ${Fmt.bytes(a.optLong("dbBytes"))}", style = MaterialTheme.typography.bodySmall)
                        }
                        TextButton(onClick = { clear(a.optString("acc"), null) }, enabled = a.optLong("bytes") > 0) { Text("Xoá") }
                    }
                    if (open) {
                        if (convs.isEmpty()) Text("Chưa có tệp đệm", Modifier.padding(16.dp), style = MaterialTheme.typography.bodySmall)
                        convs.forEach { c ->
                            Row(Modifier.fillMaxWidth().padding(start = 20.dp, end = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                                Column(Modifier.weight(1f)) {
                                    Text(c.optString("title"), maxLines = 1, overflow = TextOverflow.Ellipsis)
                                    Text("${c.optInt("files")} tệp · ${Fmt.bytes(c.optLong("bytes"))}", style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                                }
                                TextButton(onClick = { clear(a.optString("acc"), c.optString("conv")) }) { Text("Xoá") }
                            }
                        }
                        Spacer(Modifier.height(8.dp))
                    }
                }
            }
            item {
                Text("Xoá bộ nhớ đệm chỉ xoá ảnh/tệp đã lưu trên máy, tin nhắn vẫn được giữ.", style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(20.dp))
            }
        }
    }
}

@Composable
fun FriendsScreen(vm: AppVM, acc: String) {
    var days by rememberSaveable { mutableIntStateOf(30) }
    var list by remember { mutableStateOf<List<JSONObject>?>(null) }
    LaunchedEffect(days, acc) {
        list = null
        list = runCatching { Core.arr("friends.inactive", jo("acc" to acc, "days" to days)).map { it } }.getOrDefault(emptyList())
    }
    val label = vm.accounts.firstOrNull { it.id == acc }?.label ?: ""
    Column(Modifier.fillMaxSize()) {
        SimpleTopBar("Bạn ít tương tác · $label", { vm.pop() })
        Row(Modifier.padding(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            FilterChip(days == 30, { days = 30 }, { Text("Trên 30 ngày") })
            FilterChip(days == 90, { days = 90 }, { Text("Trên 90 ngày") })
        }
        val l = list
        when {
            l == null -> SkeletonList(5)
            l.isEmpty() -> EmptyState(Icons.Outlined.People, "Không có ai", "Bạn đều nhắn tin với mọi người gần đây")
            else -> LazyColumn {
                item { Text("${l.size} người", style = MaterialTheme.typography.labelMedium, modifier = Modifier.padding(horizontal = 20.dp, vertical = 8.dp)) }
                items(l, key = { it.optString("id") }) { f ->
                    val last = f.optLong("lastTs")
                    val conv = f.optString("conv").takeIf { it.isNotEmpty() && it != "null" }
                    SettingRow(
                        null, f.optString("name"),
                        if (last > 0) "Nhắn lần cuối ${Fmt.date(last)}" else "Chưa từng nhắn tin",
                        onClick = conv?.let { c -> { vm.openChat(acc, c, f.optString("name")) } },
                    ) { Avatar(f.optString("name"), f.optString("id"), 40.dp) }
                }
            }
        }
    }
}

private const val RELEASES = "https://github.com/leha-os/ZaLEHA/releases/"
private const val UPDATE_URL = RELEASES + "latest/download/update.json"

private fun validRelease(m: JSONObject?): Boolean =
    m != null && m.optInt("versionCode") > 0 &&
        m.optString("sha256").matches(Regex("[0-9a-fA-F]{64}")) &&
        m.optString("versionName").matches(Regex("[0-9]+[.][0-9]+[.][0-9]+")) &&
        m.optString("apkUrl") == RELEASES + "download/v" + m.optString("versionName") + "/ZaLEHA-arm64.apk"

private fun checkedManifest(result: JSONObject) = result.optJSONObject("manifest")?.takeIf {
    validRelease(it) && it.optInt("versionCode") > BuildConfig.VERSION_CODE
}

@Composable
fun AutoUpdateNotice(vm: AppVM, snackbar: SnackbarHostState) {
    LaunchedEffect(vm.settings["ota_auto"]) {
        if (BuildConfig.DEBUG || vm.settings["ota_auto"] == "0") return@LaunchedEffect
        val now = System.currentTimeMillis()
        val last = vm.settings["ota_last_check"]?.toLongOrNull() ?: 0L
        if (now - last in 0 until 86400000L) return@LaunchedEffect
        vm.setSetting("ota_last_check", now.toString())
        val m = runCatching {
            checkedManifest(Core.obj("ota.check", jo("url" to UPDATE_URL, "current" to BuildConfig.VERSION_CODE)))
        }.getOrNull() ?: return@LaunchedEffect
        if (snackbar.showSnackbar("Có ZaLEHA " + m.optString("versionName"), "Xem", duration = SnackbarDuration.Long) == SnackbarResult.ActionPerformed)
            vm.push(Screen.Update)
    }
}

@Composable
fun UpdateScreen(vm: AppVM) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    var manifest by remember { mutableStateOf<JSONObject?>(null) }
    var status by remember { mutableStateOf<String?>(null) }
    var checking by remember { mutableStateOf(false) }
    var progress by remember { mutableIntStateOf(-2) }
    val lastCheck = vm.settings["ota_last_check"]?.toLongOrNull()
    LaunchedEffect(Unit) {
        Core.events.collect { e -> if (e.optString("type") == "ota_progress") progress = e.optInt("pct") }
    }
    Column(Modifier.fillMaxSize()) {
        SimpleTopBar("Cập nhật ứng dụng", { vm.pop() })
        Column(Modifier.padding(20.dp).verticalScroll(rememberScrollState())) {
            Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
                Box(
                    Modifier.size(72.dp).clip(RoundedCornerShape(18.dp)).background(MaterialTheme.colorScheme.primary),
                    contentAlignment = Alignment.Center,
                ) { Text("Z", color = MaterialTheme.colorScheme.onPrimary, fontSize = 36.sp, fontWeight = FontWeight.Bold) }
                Spacer(Modifier.height(12.dp))
                Text("ZaLEHA", style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.Bold)
                Text("by Le Ha", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                Spacer(Modifier.height(6.dp))
                Text("Phiên bản hiện tại: ${BuildConfig.VERSION_NAME}", style = MaterialTheme.typography.bodyMedium)
                if (lastCheck != null && lastCheck > 0) {
                    Text("Kiểm tra lần cuối: ${Fmt.full(lastCheck)}", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
            Spacer(Modifier.height(20.dp))
            Text("Cập nhật từ GitHub Releases", fontWeight = FontWeight.SemiBold)
            Text("Lịch sinh nhật, tìm và ghim công cụ, chỉnh ảnh và video. Gọi và Nhật ký đang thử nghiệm.",
                style = MaterialTheme.typography.bodyMedium)
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text("Tự kiểm tra mỗi ngày khi mở ứng dụng", Modifier.weight(1f))
                Switch(checked = !BuildConfig.DEBUG && vm.settings["ota_auto"] != "0",
                    enabled = !BuildConfig.DEBUG, onCheckedChange = { vm.setSetting("ota_auto", if (it) "1" else "0") })
            }
            if (BuildConfig.DEBUG) Text("Bản thử dùng gói riêng. Chỉ bản chính thức nhận cập nhật tại chỗ.")
            Button(onClick = {
                vm.setSetting("ota_last_check", System.currentTimeMillis().toString())
                val url = UPDATE_URL
                checking = true; status = "Đang kiểm tra…"; manifest = null
                scope.launch {
                    runCatching { Core.obj("ota.check", jo("url" to url, "current" to BuildConfig.VERSION_CODE)) }
                        .onSuccess { r ->
                            val m = checkedManifest(r)
                            if (m != null) { manifest = m; status = null }
                            else if (!validRelease(r.optJSONObject("manifest"))) status = "Thông tin phiên bản không hợp lệ."
                            else status = "Bạn đang dùng bản mới nhất."
                        }
                        .onFailure { status = "Không kiểm tra được lúc này. Vui lòng thử lại sau." }
                    checking = false
                }
            }, enabled = !checking && !BuildConfig.DEBUG && progress == -2, modifier = Modifier.fillMaxWidth()) {
                if (checking) CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp) else Text("Kiểm tra cập nhật")
            }
            status?.let { Text(it, Modifier.padding(top = 12.dp), style = MaterialTheme.typography.bodyMedium) }
            manifest?.let { m ->
                Card(Modifier.fillMaxWidth().padding(top = 16.dp)) {
                    Column(Modifier.padding(16.dp)) {
                        Text("Có bản mới ${m.optString("versionName")}", fontWeight = FontWeight.Bold)
                        m.optString("notes").takeIf { it.isNotBlank() }?.let {
                            Text(it, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                        Spacer(Modifier.height(10.dp))
                        if (progress >= -1) LinearProgressIndicator(progress = { if (progress < 0) 0f else progress / 100f }, modifier = Modifier.fillMaxWidth())
                        Button(onClick = {
                            if (Build.VERSION.SDK_INT >= 26 && !ctx.packageManager.canRequestPackageInstalls()) {
                                ctx.startActivity(Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:" + ctx.packageName)))
                                return@Button
                            }
                            progress = 0
                            scope.launch {
                                val dir = File(ctx.cacheDir, "update").apply { mkdirs() }
                                val f = File(dir, "zaleha.apk")
                                runCatching { Core.call("ota.download", jo("url" to m.optString("apkUrl"), "sha256" to m.optString("sha256"), "dest" to f.absolutePath)) }
                                    .mapCatching {
                                        @Suppress("DEPRECATION")
                                        val current = ctx.packageManager.getPackageInfo(ctx.packageName, android.content.pm.PackageManager.GET_SIGNATURES)
                                        @Suppress("DEPRECATION")
                                        val next = checkNotNull(ctx.packageManager.getPackageArchiveInfo(f.absolutePath, android.content.pm.PackageManager.GET_SIGNATURES))
                                        @Suppress("DEPRECATION")
                                        check(next.packageName == ctx.packageName && next.versionCode == m.getInt("versionCode") &&
                                            !current.signatures.isNullOrEmpty() && current.signatures.contentEquals(next.signatures))
                                        progress = -2
                                        val uri = FileProvider.getUriForFile(ctx, ctx.packageName + ".files", f)
                                        ctx.startActivity(Intent(Intent.ACTION_VIEW).setDataAndType(uri, "application/vnd.android.package-archive")
                                            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK))
                                    }
                                    .onFailure { status = "Tải bản cập nhật không thành công. Vui lòng thử lại."; progress = -2 }
                            }
                        }, enabled = progress == -2, modifier = Modifier.fillMaxWidth().padding(top = 8.dp)) { Text("Tải và cài đặt") }
                    }
                }
            }
        }
    }
}

/**
 * Hidden screen, reached only by tapping the version 7 times in About.
 * Only the backend choice for newly added accounts lives here.
 */
@Composable
fun DeveloperScreen(vm: AppVM) {
    val scope = rememberCoroutineScope()
    Column(Modifier.fillMaxSize()) {
        SimpleTopBar("Nâng cao", { vm.pop() })
        Column(Modifier.padding(20.dp).verticalScroll(rememberScrollState())) {
            Text("Chế độ cho tài khoản thêm mới", fontWeight = FontWeight.SemiBold)
            Spacer(Modifier.height(8.dp))
            // Unset means the real Zalo backend; existing accounts keep their own mode.
            val demo = vm.settings["backend"] == "demo"
            Row(verticalAlignment = Alignment.CenterVertically) {
                FilterChip(!demo, { scope.launch { runCatching { Core.call("backend.set", jo("value" to "zalo")) }; vm.settings["backend"] = "zalo" } }, { Text("Zalo thật") })
                Spacer(Modifier.width(8.dp))
                FilterChip(demo, { scope.launch { runCatching { Core.call("backend.set", jo("value" to "demo")) }; vm.settings["backend"] = "demo" } }, { Text("Demo (mô phỏng)") })
            }
            Spacer(Modifier.height(8.dp))
            Text("Tài khoản đã thêm giữ nguyên chế độ của nó.", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

@Composable
fun AboutScreen(vm: AppVM) {
    var taps by remember { mutableIntStateOf(0) }
    Column(Modifier.fillMaxSize()) {
        SimpleTopBar("Giới thiệu", { vm.pop() })
        Column(Modifier.padding(20.dp).verticalScroll(rememberScrollState())) {
            Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
                Box(
                    Modifier.size(72.dp).clip(RoundedCornerShape(18.dp)).background(MaterialTheme.colorScheme.primary),
                    contentAlignment = Alignment.Center,
                ) { Text("Z", color = MaterialTheme.colorScheme.onPrimary, fontSize = 36.sp, fontWeight = FontWeight.Bold) }
                Spacer(Modifier.height(12.dp))
                Text("ZaLEHA", style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.Bold)
                Text("by Le Ha", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                Spacer(Modifier.height(6.dp))
                Text(
                    "Phiên bản ${BuildConfig.VERSION_NAME}",
                    style = MaterialTheme.typography.bodyMedium,
                    modifier = Modifier.clip(RoundedCornerShape(8.dp)).clickable {
                        taps++
                        when {
                            taps >= 7 -> { taps = 0; vm.push(Screen.Developer) }
                            taps >= 4 -> vm.toast("Còn ${7 - taps} lần chạm nữa…")
                        }
                    }.padding(horizontal = 12.dp, vertical = 6.dp),
                )
                Spacer(Modifier.height(8.dp))
                Text(
                    "Nhắn tin Zalo nhiều tài khoản trên một máy, gọn nhẹ và dễ dùng.",
                    style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            Spacer(Modifier.height(24.dp))
            Text("ZaLEHA giúp bạn", fontWeight = FontWeight.SemiBold)
            Spacer(Modifier.height(6.dp))
            Text(
                "• Dùng nhiều tài khoản Zalo cùng lúc, chuyển qua lại trong một chạm\n" +
                    "• Không lỡ tin nhờ đồng bộ chạy nền\n" +
                    "• Khoá app bằng mã PIN và vân tay\n" +
                    "• Công cụ: sinh nhật, lịch cá nhân, hội viên, lịch gửi tin\n" +
                    "• Sao lưu và chuyển sang điện thoại mới không mất tin",
                style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Spacer(Modifier.height(20.dp))
            Text("Quyền riêng tư", fontWeight = FontWeight.SemiBold)
            Spacer(Modifier.height(6.dp))
            Text(
                "Tin nhắn và dữ liệu của bạn được lưu ngay trên điện thoại này và bảo vệ bằng mã PIN của bạn. " +
                    "ZaLEHA không có quảng cáo và không gửi nội dung tin nhắn của bạn cho bên thứ ba.",
                style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Spacer(Modifier.height(28.dp))
            Text(
                "© 2026 Le Ha",
                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.align(Alignment.CenterHorizontally),
            )
        }
    }
}
