@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class, androidx.compose.foundation.layout.ExperimentalLayoutApi::class)

package com.leha.zaleha.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.leha.zaleha.core.Conv
import com.leha.zaleha.core.Core
import com.leha.zaleha.core.jo
import com.leha.zaleha.core.map
import com.leha.zaleha.ui.AppVM
import com.leha.zaleha.ui.Fmt
import com.leha.zaleha.ui.Screen
import com.leha.zaleha.ui.UiPrefs
import com.leha.zaleha.ui.components.*
import kotlinx.coroutines.FlowPreview
import kotlinx.coroutines.flow.debounce
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject

// ------------------------------------------------------------------ Hộp chung

/** Unread chats of every account in one list (bottom tab "Hộp chung"). */
@OptIn(FlowPreview::class)
@Composable
fun UnifiedInboxTab(vm: AppVM) {
    var list by remember { mutableStateOf<List<Conv>?>(null) }
    suspend fun load() { list = runCatching { Core.arr("inbox.unread", jo("limit" to 300)).map { Conv.from(it) } }.getOrDefault(emptyList()) }
    LaunchedEffect(Unit) { load() }
    LaunchedEffect(Unit) {
        Core.events.filter { it.optString("type").let { t -> t == "conv_changed" || t == "message" || t == "unread" } }.debounce(400).collect { load() }
    }
    Column(Modifier.fillMaxSize()) {
        Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 12.dp, vertical = 6.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            AssistChip({ vm.push(Screen.Unanswered) }, { Text("Chưa trả lời >24h") }, leadingIcon = { Icon(Icons.Outlined.HourglassBottom, null, Modifier.size(18.dp)) })
            AssistChip({ vm.active?.let { vm.push(Screen.Search(it.id)) } }, { Text("Tìm mọi tài khoản") }, leadingIcon = { Icon(Icons.Outlined.Search, null, Modifier.size(18.dp)) })
            AssistChip({ vm.active?.let { vm.push(Screen.Broadcast(it.id)) } }, { Text("Gửi hàng loạt") }, leadingIcon = { Icon(Icons.Outlined.Campaign, null, Modifier.size(18.dp)) })
        }
        val l = list
        when {
            l == null -> SkeletonList()
            l.isEmpty() -> EmptyState(Icons.Outlined.Inbox, "Không còn tin chưa đọc", "Tin chưa đọc của tất cả ${vm.accounts.size} tài khoản sẽ gom về đây")
            else -> {
                Text("${l.size} hội thoại chưa đọc · ${vm.accounts.size} tài khoản", Modifier.padding(horizontal = 16.dp, vertical = 2.dp),
                    style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                LazyColumn(Modifier.fillMaxSize()) {
                    items(l, key = { (it.acc ?: "") + "/" + it.id }) { c ->
                        ConvRow(c, onClick = { c.acc?.let { a -> vm.openChat(a, c.id, c.title) } }, accLabel = c.accLabel, accId = c.acc ?: "")
                    }
                }
            }
        }
    }
}

// ------------------------------------------------------------------ Chưa trả lời

@Composable
fun UnansweredScreen(vm: AppVM) {
    var hours by remember { mutableIntStateOf(24) }
    var groups by remember { mutableStateOf(false) }
    var list by remember { mutableStateOf<List<JSONObject>?>(null) }
    LaunchedEffect(hours, groups) {
        list = null
        list = runCatching { Core.arr("report.unanswered", jo("hours" to hours, "days" to 30, "groups" to groups)).map { it } }.getOrDefault(emptyList())
    }
    Column(Modifier.fillMaxSize()) {
        SimpleTopBar("Hội viên chưa được trả lời", { vm.pop() })
        Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 12.dp, vertical = 4.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            listOf(24, 48, 72).forEach { h -> FilterChip(hours == h, { hours = h }, { Text("Quá ${h}h") }) }
            FilterChip(groups, { groups = !groups }, { Text("Gồm cả nhóm") })
        }
        Text("Hội thoại mà tin cuối cùng là của hội viên, chưa ai trả lời (30 ngày gần đây, mọi tài khoản).",
            Modifier.padding(horizontal = 16.dp, vertical = 2.dp), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        val l = list
        when {
            l == null -> SkeletonList()
            l.isEmpty() -> EmptyState(Icons.Outlined.TaskAlt, "Không có hội viên nào bị bỏ quên", "Mọi tin nhắn đều đã được trả lời trong ${hours} giờ")
            else -> LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 24.dp)) {
                item {
                    Text("${l.size} hội thoại", Modifier.padding(horizontal = 16.dp, vertical = 4.dp), fontWeight = FontWeight.SemiBold)
                }
                items(l, key = { it.optString("acc") + "/" + it.optString("id") }) { o ->
                    val c = Conv.from(o)
                    Column {
                        ConvRow(c, onClick = { vm.openChat(o.optString("acc"), c.id, c.title) }, accLabel = o.optString("accLabel"), accId = o.optString("acc"))
                        val wait = o.optLong("waitHours")
                        Text(
                            "⏱ Chờ " + (if (wait >= 48) "${wait / 24} ngày" else "$wait giờ") + " · tin hội viên lúc " + Fmt.full(o.optLong("lastInTs")),
                            Modifier.padding(start = 68.dp, bottom = 6.dp), style = MaterialTheme.typography.labelSmall,
                            color = if (wait >= 72) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.tertiary,
                        )
                    }
                }
            }
        }
    }
}

// (Gửi hàng loạt: BroadcastScreen.kt)

// ------------------------------------------------------------------ Trợ lý AI

@Composable
fun AiSettingsScreen(vm: AppVM, acc: String) {
    val scope = rememberCoroutineScope()
    var st by remember { mutableStateOf<JSONObject?>(null) }
    var cfg by remember { mutableStateOf<JSONObject?>(null) }
    var log by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    var key by remember { mutableStateOf("") }
    LaunchedEffect(acc) {
        st = runCatching { Core.obj("ai.key_status") }.getOrNull()
        cfg = runCatching { Core.obj("ai.cfg", jo("acc" to acc)) }.getOrNull()
        log = runCatching { Core.arr("ai.log", jo("acc" to acc)).map { it }.reversed() }.getOrDefault(emptyList())
    }
    val c = cfg
    Column(Modifier.fillMaxSize()) {
        SimpleTopBar("Trợ lý AI (Gemini)", { vm.pop() })
        if (c == null) { SkeletonList(); return@Column }
        var enabled by remember { mutableStateOf(c.optBoolean("enabled")) }
        var groupsOn by remember { mutableStateOf(c.optBoolean("groups")) }
        var strangers by remember { mutableStateOf(c.optBoolean("strangersOnly")) }
        var business by remember { mutableStateOf(c.optString("business")) }
        var style by remember { mutableStateOf(c.optString("style")) }
        var from by remember { mutableStateOf(c.optString("from")) }
        var to by remember { mutableStateOf(c.optString("to")) }
        var cool by remember { mutableStateOf(c.optInt("cooldownMin").toString()) }
        var max by remember { mutableStateOf(c.optInt("dailyMax").toString()) }
        var delaySec by remember { mutableStateOf(c.optInt("delaySec").toString()) }
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(horizontal = 12.dp)) {
            SectionTitle("Khoá API Google Gemini (dùng chung mọi tài khoản)")
            val s = st
            Text(
                if (s?.optBoolean("hasKey") == true) "Đã lưu khoá ${s.optString("hint")} — mã hoá trong máy, không hiện lại."
                else "Chưa có khoá. Lấy miễn phí tại aistudio.google.com › Get API key (gói miễn phí có giới hạn lượt/phút; gói trả phí tính theo lượng dùng).",
                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(key, { key = it.trim() }, Modifier.weight(1f).widthIn(min = 0.dp), singleLine = true, placeholder = { Text("AIza…") },
                    visualTransformation = PasswordVisualTransformation())
                Button({
                    scope.launch { runCatching { Core.obj("ai.set_key", jo("key" to key)) }.onSuccess { st = it; key = ""; vm.toast("Đã lưu khoá") }.onFailure { vm.toast(it.message ?: "Lỗi") } }
                }, enabled = key.isNotEmpty()) { Text("Lưu") }
            }
            if (s?.optBoolean("hasKey") == true) TextButton({ scope.launch { runCatching { Core.obj("ai.set_key", jo("key" to "")) }.onSuccess { st = it; vm.toast("Đã xoá khoá") } } }) { Text("Xoá khoá") }
            Text("Model", style = MaterialTheme.typography.labelLarge, modifier = Modifier.padding(top = 6.dp))
            var extra by remember { mutableStateOf<List<String>>(emptyList()) }
            var loadingModels by remember { mutableStateOf(false) }
            val cur = s?.optString("model").orEmpty()
            val base = s?.optJSONArray("models")?.map { it.optString("id") } ?: emptyList()
            FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                (base + extra + listOf(cur)).filter { it.isNotBlank() }.distinct().forEach { id ->
                    FilterChip(cur == id, { scope.launch { runCatching { Core.obj("ai.set_model", jo("model" to id)) }.onSuccess { st = it } } }, { Text(id) })
                }
            }
            var custom by remember { mutableStateOf("") }
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(custom, { custom = it.trim() }, Modifier.weight(1f).widthIn(min = 0.dp), singleLine = true, placeholder = { Text("Tên model khác, VD gemini-2.5-pro") })
                TextButton({
                    scope.launch { runCatching { Core.obj("ai.set_model", jo("model" to custom)) }.onSuccess { st = it; custom = ""; vm.toast("Đã chọn model") }.onFailure { vm.toast(it.message ?: "Lỗi") } }
                }, enabled = custom.isNotBlank()) { Text("Dùng") }
            }
            TextButton({
                loadingModels = true
                scope.launch {
                    runCatching { (Core.call("ai.models") as? JSONArray).objList().map { it.optString("id") } }
                        .onSuccess { extra = it; vm.toast("Tải được ${it.size} model") }.onFailure { vm.toast(it.message ?: "Lỗi") }
                    loadingModels = false
                }
            }, enabled = !loadingModels && s?.optBoolean("hasKey") == true) { Text(if (loadingModels) "Đang tải…" else "Tải danh sách model từ Google") }
            OutlinedButton({ vm.push(Screen.AiHub(acc)) }, Modifier.fillMaxWidth()) { Text("Gắn nhãn, tóm tắt, đọc chuyển khoản, nhắc việc…") }
            SectionTitle("Tự trả lời")
            SwitchRow(Icons.Outlined.SmartToy, "Bật tự trả lời", "Chỉ tin mới đến; tự dừng nếu bạn đã trả lời", enabled) { enabled = it }
            SwitchRow(Icons.Outlined.Groups, "Trả lời cả trong nhóm", null, groupsOn) { groupsOn = it }
            SwitchRow(Icons.Outlined.PersonSearch, "Chỉ người lạ (chưa kết bạn)", "Bạn bè quen vẫn do bạn trả lời", strangers) { strangers = it }
            OutlinedTextField(business, { business = it }, Modifier.fillMaxWidth().heightIn(min = 120.dp), label = { Text("Thông tin cửa hàng / dịch vụ / bảng giá / câu hỏi thường gặp") },
                placeholder = { Text("VD: Tiệm bánh kem ABC, 12 Lê Lợi Q1. Bánh 16cm 250k, 20cm 350k. Giao nội thành 30k. Mở 7h–21h…") })
            OutlinedTextField(style, { style = it }, Modifier.fillMaxWidth().padding(top = 8.dp), label = { Text("Cách xưng hô, giọng văn") })
            Row(Modifier.fillMaxWidth().padding(top = 8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(from, { from = it }, Modifier.weight(1f).widthIn(min = 0.dp), singleLine = true, label = { Text("Từ giờ") })
                OutlinedTextField(to, { to = it }, Modifier.weight(1f).widthIn(min = 0.dp), singleLine = true, label = { Text("Đến giờ") })
            }
            Row(Modifier.fillMaxWidth().padding(top = 8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(cool, { cool = it.filter(Char::isDigit) }, Modifier.weight(1f).widthIn(min = 0.dp), singleLine = true, label = { Text("Nghỉ/chat (phút)", maxLines = 1) },
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number))
                OutlinedTextField(max, { max = it.filter(Char::isDigit) }, Modifier.weight(1f).widthIn(min = 0.dp), singleLine = true, label = { Text("Tối đa/ngày", maxLines = 1) },
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number))
                OutlinedTextField(delaySec, { delaySec = it.filter(Char::isDigit) }, Modifier.weight(1f).widthIn(min = 0.dp), singleLine = true, label = { Text("Chờ (giây)", maxLines = 1) },
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number))
            }
            Text("AI chỉ dùng thông tin bạn nhập; câu khó (khiếu nại, mặc cả, ngoài thông tin) sẽ để bạn tự trả lời. Nội dung chat gần nhất được gửi tới Google Gemini để soạn câu trả lời.",
                Modifier.padding(vertical = 6.dp), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            Button({
                scope.launch {
                    runCatching {
                        Core.obj("ai.cfg_save", jo("acc" to acc, "enabled" to enabled, "groups" to groupsOn, "strangersOnly" to strangers, "business" to business,
                            "style" to style, "from" to from, "to" to to, "cooldownMin" to (cool.toIntOrNull() ?: 10), "dailyMax" to (max.toIntOrNull() ?: 100),
                            "delaySec" to (delaySec.toIntOrNull() ?: 5)))
                    }.onSuccess { vm.toast("Đã lưu cài đặt AI") }.onFailure { vm.toast(it.message ?: "Lỗi") }
                }
            }, Modifier.fillMaxWidth().height(48.dp)) { Text("Lưu cài đặt") }
            SectionTitle("Nhật ký AI (${log.size})")
            if (log.isEmpty()) Text("Chưa có hoạt động", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            log.take(100).forEach { r ->
                Row(Modifier.fillMaxWidth().padding(vertical = 3.dp)) {
                    Text(Fmt.full(r.optLong("ts")), style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.width(110.dp))
                    Text(r.optString("title") + " · " + r.optString("text"), style = MaterialTheme.typography.bodySmall, maxLines = 2, overflow = TextOverflow.Ellipsis,
                        color = if (r.optBoolean("ok")) MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.error, modifier = Modifier.weight(1f))
                }
            }
            Spacer(Modifier.height(24.dp))
        }
    }
}

// ------------------------------------------------------------------ Ẩn thông tin

@Composable
fun MaskSettingsScreen(vm: AppVM) {
    Column(Modifier.fillMaxSize()) {
        SimpleTopBar("Ẩn thông tin", { vm.pop() })
        Text("Che thông tin trong danh sách trò chuyện khi người khác nhìn màn hình. Mở hội thoại vẫn xem bình thường.",
            Modifier.padding(16.dp), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        SwitchRow(Icons.Outlined.AccountCircle, "Ẩn ảnh đại diện", "Hiện chữ cái thay cho ảnh", UiPrefs.maskAvatar) { vm.setSetting("mask_avatar", if (it) "1" else "0") }
        SwitchRow(Icons.Outlined.Badge, "Ẩn tên", "Nguyễn Văn An → N••• V•• A••", UiPrefs.maskName) { vm.setSetting("mask_name", if (it) "1" else "0") }
        SwitchRow(Icons.Outlined.Sms, "Ẩn tin nhắn gần nhất", "Hiện \"Tin nhắn đã ẩn\"", UiPrefs.maskPreview) { vm.setSetting("mask_preview", if (it) "1" else "0") }
        SwitchRow(Icons.Outlined.Screenshot, "Che màn hình khi rời app", "Ảnh xem trước trong Đa nhiệm bị che, chặn chụp màn hình", vm.settings["secure_screen"] == "1") {
            vm.setSetting("secure_screen", if (it) "1" else "0")
        }
    }
}

// ------------------------------------------------------------------ Ghi chú & nhãn hội viên

/** Labels under the chat header; tap to edit note & labels. */
@Composable
fun ConvNoteBar(acc: String, conv: String, onEdit: () -> Unit) {
    var note by remember(acc, conv) { mutableStateOf<JSONObject?>(null) }
    LaunchedEffect(acc, conv) {
        note = runCatching { Core.obj("conv.note_get", jo("acc" to acc, "conv" to conv)) }.getOrNull()
        Core.events.filter { it.optString("type") == "note_changed" && it.optString("conv") == conv }.collect {
            note = runCatching { Core.obj("conv.note_get", jo("acc" to acc, "conv" to conv)) }.getOrNull()
        }
    }
    val n = note ?: return
    val tags = n.optJSONArray("tags")?.let { a -> List(a.length()) { a.optString(it) } } ?: emptyList()
    val text = n.optString("note")
    val stage = n.optString("stage")
    if (tags.isEmpty() && text.isBlank() && stage.isBlank()) return
    Row(
        Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.secondaryContainer.copy(alpha = 0.5f)).pressable(onClick = onEdit)
            .horizontalScroll(rememberScrollState()).padding(horizontal = 10.dp, vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Icon(Icons.Outlined.Sell, "Nhãn", Modifier.size(16.dp), tint = MaterialTheme.colorScheme.onSecondaryContainer)
        if (stage.isNotBlank()) Text("▸ $stage", fontSize = 11.sp, fontWeight = FontWeight.Bold, color = MaterialTheme.colorScheme.tertiary)
        tags.forEach { TagPill(it) }
        if (text.isNotBlank()) Text("📝 " + text.lineSequence().first().take(60), fontSize = 12.sp, maxLines = 1, color = MaterialTheme.colorScheme.onSecondaryContainer)
    }
}

@Composable
private fun TagPill(t: String) {
    Text(t, fontSize = 11.sp, maxLines = 1, color = MaterialTheme.colorScheme.onPrimary,
        modifier = Modifier.clip(RoundedCornerShape(50)).background(MaterialTheme.colorScheme.primary).padding(horizontal = 8.dp, vertical = 2.dp))
}

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun ConvNoteSheet(vm: AppVM, acc: String, conv: String, title: String, onDismiss: () -> Unit) {
    val scope = rememberCoroutineScope()
    var note by remember { mutableStateOf("") }
    val tags = remember { mutableStateListOf<String>() }
    var known by remember { mutableStateOf<List<String>>(emptyList()) }
    var newTag by remember { mutableStateOf("") }
    var stage by remember { mutableStateOf("") }
    var stages by remember { mutableStateOf<List<String>>(emptyList()) }
    LaunchedEffect(acc, conv) {
        stages = runCatching { (Core.call("crm.stages") as? JSONArray).strList() }.getOrDefault(emptyList())
        runCatching { Core.obj("conv.note_get", jo("acc" to acc, "conv" to conv)) }.getOrNull()?.let { n ->
            note = n.optString("note")
            stage = n.optString("stage")
            tags.clear(); n.optJSONArray("tags")?.let { a -> repeat(a.length()) { tags.add(a.optString(it)) } }
        }
        known = runCatching { Core.arr("conv.note_tags", jo("acc" to acc)).map { it.optString("tag") } }.getOrDefault(emptyList())
    }
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp).padding(bottom = 24.dp)) {
            Text("Ghi chú & nhãn · $title", fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text("Giai đoạn", style = MaterialTheme.typography.labelLarge, modifier = Modifier.padding(top = 8.dp))
            FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                stages.forEach { st -> FilterChip(stage == st, { stage = if (stage == st) "" else st }, { Text(st) }) }
            }
            Text("Nhãn", style = MaterialTheme.typography.labelLarge, modifier = Modifier.padding(top = 6.dp))
            FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                (tags + known.filter { it !in tags }).distinct().take(30).forEach { t ->
                    FilterChip(t in tags, { if (t in tags) tags.remove(t) else tags.add(t) }, { Text(t) })
                }
            }
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(newTag, { newTag = it.take(30) }, Modifier.weight(1f).widthIn(min = 0.dp), singleLine = true,
                    placeholder = { Text("Nhãn mới: VIP, Đã cọc, Chờ giao…") })
                TextButton({ val t = newTag.trim(); if (t.isNotEmpty() && t !in tags) tags.add(t); newTag = "" }, enabled = newTag.isNotBlank()) { Text("Thêm") }
            }
            OutlinedTextField(note, { note = it }, Modifier.fillMaxWidth().heightIn(min = 100.dp).padding(top = 8.dp), label = { Text("Ghi chú về hội viên") },
                placeholder = { Text("Sở thích, đơn đã mua, hẹn gọi lại…") })
            Button({
                scope.launch {
                    runCatching {
                        Core.obj("conv.note_set", jo("acc" to acc, "conv" to conv, "note" to note, "tags" to JSONArray(tags.toList())))
                        Core.obj("conv.stage_set", jo("acc" to acc, "conv" to conv, "stage" to stage))
                    }
                        .onSuccess { vm.toast("Đã lưu ghi chú"); onDismiss() }.onFailure { vm.toast(it.message ?: "Lỗi") }
                }
            }, Modifier.fillMaxWidth().padding(top = 12.dp).height(48.dp)) { Text("Lưu") }
        }
    }
}
