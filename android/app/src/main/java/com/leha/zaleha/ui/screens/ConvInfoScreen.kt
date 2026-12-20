@file:OptIn(ExperimentalMaterial3Api::class)

package com.leha.zaleha.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.*
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.leha.zaleha.core.Core
import com.leha.zaleha.core.MediaItem
import com.leha.zaleha.core.Msg
import com.leha.zaleha.core.jo
import com.leha.zaleha.core.map
import com.leha.zaleha.ui.AppVM
import com.leha.zaleha.ui.Fmt
import com.leha.zaleha.ui.Screen
import com.leha.zaleha.ui.components.*
import kotlinx.coroutines.launch
import org.json.JSONObject

private val URL_RE = Regex("""(https?://|www\.)[^\s<>"]+""")

/** Conversation info (Zalo's right-hand panel): actions, members, shared photos/files/links, settings. */
@Composable
fun ConvInfoScreen(vm: AppVM, s: Screen.ConvInfo) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    var info by remember { mutableStateOf<JSONObject?>(null) }
    var tab by remember { mutableIntStateOf(0) }
    var review by remember(s.acc, s.conv) { mutableStateOf(false) }
    if (review) ConversationReview(vm, s.acc, s.conv) { review = false }
    val lists = remember { mutableStateMapOf<Int, List<Msg>>() }
    var viewer by remember { mutableStateOf<Pair<List<MediaItem>, Int>?>(null) }
    var call by remember { mutableStateOf<Boolean?>(null) }
    var showRecalled by remember { mutableStateOf(false) }
    var showPins by remember { mutableStateOf(false) }
    var phoneSync by remember { mutableStateOf(false) }
    var confirmClear by remember { mutableStateOf(false) }
    var membersAll by remember { mutableStateOf(false) }
    var renaming by remember { mutableStateOf(false) }
    var muteSheet by remember { mutableStateOf(false) }
    var profileOf by remember { mutableStateOf<String?>(null) }
    var reminder by remember { mutableStateOf(false) }
    var peer by remember { mutableStateOf<JSONObject?>(null) }
    var dlJob by remember { mutableStateOf<kotlinx.coroutines.Job?>(null) }
    var dlDone by remember { mutableIntStateOf(0) }
    var dlTotal by remember { mutableIntStateOf(0) }
    var dlFail by remember { mutableIntStateOf(0) }
    var dlFinished by remember { mutableStateOf(false) }
    // Walk every photo of the conversation (newest first, 300 messages per page) into Pictures/ZaLEHA.
    fun downloadAll() {
        dlDone = 0; dlTotal = 0; dlFail = 0; dlFinished = false
        dlJob = scope.launch {
            val seen = HashSet<String>()
            var before: Long? = null
            while (true) {
                val page = runCatching {
                    Core.arr("conv.media", jo("acc" to s.acc, "conv" to s.conv, "what" to "media", "limit" to 300, "beforeTs" to before)).map { Msg.from(it) }
                }.getOrDefault(emptyList())
                val fresh = page.filter { seen.add(it.id) }
                if (fresh.isEmpty()) break
                val imgs = fresh.filter { it.kind == Msg.IMAGE }.flatMap { it.items }
                dlTotal += imgs.size
                for (it in imgs) { if (saveToGallery(ctx, s.acc, it.id)) dlDone++ else dlFail++ }
                before = page.minOf { it.ts } + 1
                if (page.size < 300) break
            }
            dlFinished = true
        }
    }

    suspend fun load() { info = runCatching { Core.obj("conv.info", jo("acc" to s.acc, "conv" to s.conv)) }.getOrNull() }
    LaunchedEffect(s.conv) {
        load()
        if (s.conv.startsWith("u_")) peer = runCatching { Core.obj("contact.info", jo("acc" to s.acc, "uid" to s.conv.removePrefix("u_"))) }.getOrNull()
        else {
            // Fill members' phones / birthdays from their Zalo profiles once.
            val ids = info?.optJSONArray("members")?.let { a -> List(a.length()) { a.getJSONObject(it) } }
                ?.filter { it.optString("phone").isEmpty() }?.map { it.optString("id") }.orEmpty()
            if (ids.isNotEmpty()) {
                runCatching { Core.call("contact.profiles", jo("acc" to s.acc, "ids" to org.json.JSONArray(ids.take(300)))) }
                load()
            }
        }
    }
    fun remote(method: String, vararg args: Pair<String, Any?>) = scope.launch {
        runCatching { Core.call(method, jo("acc" to s.acc, "conv" to s.conv, *args)) }.onFailure { vm.toast(it.message ?: "") }
        load()
    }
    LaunchedEffect(tab) {
        if (lists[tab] == null) {
            val what = listOf("media", "file", "link")[tab]
            lists[tab] = runCatching { Core.arr("conv.media", jo("acc" to s.acc, "conv" to s.conv, "what" to what, "limit" to 200)).map { Msg.from(it) } }.getOrDefault(emptyList())
        }
    }
    val conv = info?.optJSONObject("conv")
    val isGroup = conv?.optInt("kind") == 1 || s.conv.startsWith("g")
    val title = conv?.optString("title")?.ifBlank { null } ?: s.title
    fun setFlag(field: String, on: Boolean) = scope.launch {
        runCatching { Core.call("conv.set", jo("acc" to s.acc, "conv" to s.conv, "field" to field, "on" to on)) }
            .onFailure { vm.toast(it.message ?: "") }
        load()
    }

    val memberIds = remember(info) { info?.optJSONArray("members")?.let { a -> List(a.length()) { a.getJSONObject(it).optString("id") } }.orEmpty() }
    val online = rememberLastOnlineMap(s.acc, if (membersAll) memberIds else memberIds.take(6))
    Column(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.surface)) {
        SimpleTopBar(if (isGroup) "Tuỳ chọn nhóm" else "Tuỳ chọn", { vm.pop() })
        LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 32.dp)) {
            item {
                Column(Modifier.fillMaxWidth().padding(top = 16.dp, bottom = 8.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                    Box(Modifier.clip(CircleShape).clickable(enabled = !isGroup) { profileOf = s.conv.removePrefix("u_") }) {
                        Avatar(title, s.conv, 84.dp, group = isGroup, url = conv?.optString("avatar") ?: "", acc = s.acc)
                    }
                    Spacer(Modifier.height(8.dp))
                    Text(title, fontWeight = FontWeight.Bold, fontSize = 20.sp, textAlign = TextAlign.Center, maxLines = 2, overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.padding(horizontal = 24.dp))
                    val phone = info?.optString("phone")?.ifBlank { null } ?: peer?.optString("phone")?.ifBlank { null }
                    val bday = peer?.optString("birthday")?.ifBlank { null }
                    val clip = androidx.compose.ui.platform.LocalClipboardManager.current
                    if (phone != null || bday != null) Text(
                        listOfNotNull(phone?.let { "📞 $it" }, bday?.let { "🎂 $it" }).joinToString("   "),
                        style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.clip(RoundedCornerShape(8.dp)).clickable(enabled = phone != null) {
                            clip.setText(androidx.compose.ui.text.AnnotatedString(phone ?: "")); vm.toast("Đã chép số điện thoại")
                        }.padding(4.dp),
                    )
                    if (!isGroup) rememberLastOnline(s.acc, s.conv.removePrefix("u_"))?.let { Text(it, style = MaterialTheme.typography.bodySmall, color = if (it == ONLINE_TEXT) Color(0xFF15A85F) else MaterialTheme.colorScheme.onSurfaceVariant) }
                    if (!isGroup) TextButton(onClick = { profileOf = s.conv.removePrefix("u_") }) { Text("Xem trang cá nhân") }
                }
                Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 8.dp), horizontalArrangement = Arrangement.SpaceEvenly) {
                    QuickAction(Icons.Outlined.Search, "Tìm\ntin nhắn") { vm.push(Screen.Search(s.acc, s.conv, title)) }
                    val muted = conv?.optBoolean("muted") == true
                    QuickAction(if (muted) Icons.Outlined.NotificationsOff else Icons.Outlined.Notifications, if (muted) "Bật\nthông báo" else "Tắt\nthông báo") {
                        if (muted) remote("conv.mute", "minutes" to 0) else muteSheet = true
                    }
                    val pinned = conv?.optBoolean("pinned") == true
                    QuickAction(Icons.Outlined.PushPin, if (pinned) "Bỏ ghim\ntrò chuyện" else "Ghim\ntrò chuyện") { remote("conv.pin", "on" to !pinned) }
                    if (!isGroup) {
                        QuickAction(Icons.Outlined.Call, "Gọi\nthoại") { call = false }
                        QuickAction(Icons.Outlined.Videocam, "Gọi\nvideo") { call = true }
                    }
                }
                HorizontalDivider(thickness = 6.dp, color = MaterialTheme.colorScheme.surfaceVariant)
            }
            // Members
            val members = info?.optJSONArray("members")?.map { it } ?: emptyList()
            if (isGroup && members.isNotEmpty()) {
                item { SectionTitle("Thành viên (${members.size})") }
                val shownMembers = if (membersAll) members else members.take(6)
                items(shownMembers, key = { "m" + it.optString("id") }) { m ->
                    Row(Modifier.fillMaxWidth().clickable { profileOf = m.optString("id") }.padding(horizontal = 20.dp, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                        Avatar(m.optString("name"), m.optString("id"), 38.dp, url = m.optString("avatar"), acc = s.acc, online = online[m.optString("id")] == ONLINE_TEXT)
                        Spacer(Modifier.width(12.dp))
                        Column(Modifier.weight(1f)) {
                            Text(m.optString("name"), maxLines = 1, overflow = TextOverflow.Ellipsis)
                            val sub = listOfNotNull(online[m.optString("id")], m.optString("phone").ifBlank { null }, m.optString("birthday").ifBlank { null }?.let { "🎂 $it" }).joinToString(" · ")
                            if (sub.isNotEmpty()) Text(sub, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1)
                        }
                        if (m.optBoolean("friend")) Text("Bạn bè", style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.primary)
                    }
                }
                if (members.size > 6) item {
                    TextButton(onClick = { membersAll = !membersAll }, modifier = Modifier.padding(horizontal = 12.dp)) {
                        Text(if (membersAll) "Thu gọn" else "Xem tất cả ${members.size} thành viên")
                    }
                }
                item { HorizontalDivider(thickness = 6.dp, color = MaterialTheme.colorScheme.surfaceVariant) }
            }
            // Messages tools
            item {
                SectionTitle("Tin nhắn")
                if (isGroup) SettingRow(Icons.Outlined.Groups, "Thành viên nhóm & xuất Excel", "Danh sách, SĐT, vai trò · kết bạn hàng loạt", onClick = { vm.push(Screen.GroupMembers(s.acc, s.conv, title)) })
                SettingRow(Icons.Outlined.BarChart, "Thống kê và xuất tin", "Tối đa 500 tin gần nhất trên máy", onClick = { review = true })
                SettingRow(Icons.Outlined.PushPin, "Tin đã ghim", "${info?.optInt("pins") ?: 0} tin", onClick = { showPins = true })
                SettingRow(Icons.Outlined.History, "Tin đã thu hồi", "${info?.optInt("recalled") ?: 0} tin — xem lại nội dung gốc", onClick = { showRecalled = true })
                SettingRow(Icons.Outlined.Alarm, "Nhắc hẹn", "Tạo nhắc hẹn trong cuộc trò chuyện (hiện trên Zalo)", onClick = { reminder = true })
                SettingRow(Icons.Outlined.MarkChatUnread, "Đánh dấu chưa đọc", onClick = { remote("conv.mark_unread"); vm.toast("Đã đánh dấu chưa đọc") })
                val folder = conv?.optInt("folder") ?: 1
                SettingRow(if (folder == 1) Icons.Outlined.MoveDown else Icons.Outlined.MoveUp, if (folder == 1) "Chuyển sang tab Khác" else "Chuyển sang tab Ưu tiên",
                    onClick = { remote("conv.folder", "folder" to if (folder == 1) 2 else 1) })
                SettingRow(Icons.Outlined.PhoneAndroid, "Lấy tin nhắn cũ từ điện thoại", "Đồng bộ như Zalo PC (bấm Đồng ý trên điện thoại)", onClick = { phoneSync = true })
                HorizontalDivider(thickness = 6.dp, color = MaterialTheme.colorScheme.surfaceVariant)
            }
            // Shared media / files / links
            item {
                SectionTitle("Ảnh, file, link đã gửi")
                TabRow(selectedTabIndex = tab, containerColor = MaterialTheme.colorScheme.surface) {
                    listOf("Ảnh/Video (${info?.optInt("media") ?: 0})", "File (${info?.optInt("files") ?: 0})", "Link (${info?.optInt("links") ?: 0})").forEachIndexed { i, l ->
                        Tab(selected = tab == i, onClick = { tab = i }, text = { Text(l, maxLines = 1, softWrap = false, fontSize = 13.sp) })
                    }
                }
            }
            val list = lists[tab]
            when {
                list == null -> item { Box(Modifier.fillMaxWidth().height(120.dp), contentAlignment = Alignment.Center) { CircularProgressIndicator() } }
                list.isEmpty() -> item {
                    Text("Chưa có", Modifier.fillMaxWidth().padding(24.dp), textAlign = TextAlign.Center, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                tab == 0 -> {
                    item {
                        Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp), horizontalArrangement = Arrangement.End) {
                            TextButton(onClick = { downloadAll() }) {
                                Icon(Icons.Outlined.Download, null, Modifier.size(18.dp)); Spacer(Modifier.width(6.dp)); Text("Tải tất cả ảnh về máy")
                            }
                        }
                    }
                    // Flatten albums: each photo is one cell, 4 per row.
                    val cells = list.flatMap { m -> if (m.kind == Msg.IMAGE && m.items.isNotEmpty()) m.items.map { it to m } else listOf(null to m) }
                    val photos = cells.mapNotNull { it.first }
                    items(cells.chunked(4), key = { row -> "r" + row.first().second.id + (row.first().first?.id ?: "") }) { row ->
                        Row(Modifier.fillMaxWidth().padding(horizontal = 2.dp)) {
                            row.forEach { (item, m) ->
                                Box(Modifier.weight(1f).aspectRatio(1f).padding(1.dp).clip(RoundedCornerShape(4.dp))) {
                                    if (item != null) MediaImage(s.acc, item.id, true, Modifier.fillMaxSize().clickable { viewer = photos to photos.indexOf(item).coerceAtLeast(0) })
                                    else Box(Modifier.fillMaxSize().background(Color.Black).clickable { scope.launch { openMedia(ctx, s.acc, m) } }, contentAlignment = Alignment.Center) {
                                        Icon(Icons.Filled.PlayCircle, "Video", tint = Color.White, modifier = Modifier.size(32.dp))
                                    }
                                }
                            }
                            repeat(4 - row.size) { Spacer(Modifier.weight(1f)) }
                        }
                    }
                }
                tab == 1 -> items(list, key = { "f" + it.id }) { m ->
                    Row(Modifier.fillMaxWidth().clickable { scope.launch { openMedia(ctx, s.acc, m) } }.padding(horizontal = 20.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                        Box(Modifier.size(40.dp).clip(RoundedCornerShape(8.dp)).background(MaterialTheme.colorScheme.primary), contentAlignment = Alignment.Center) {
                            Icon(if (m.kind == Msg.VOICE) Icons.Filled.Mic else Icons.Filled.Description, null, tint = Color.White)
                        }
                        Spacer(Modifier.width(12.dp))
                        Column(Modifier.weight(1f)) {
                            Text(m.fileName ?: if (m.kind == Msg.VOICE) "Tin nhắn thoại" else "Tệp", maxLines = 1, overflow = TextOverflow.Ellipsis, fontWeight = FontWeight.Medium)
                            Text(listOfNotNull(Fmt.bytes(m.fileSize).takeIf { m.fileSize > 0 }, m.senderName.ifBlank { null }, Fmt.full(m.ts).take(10)).joinToString(" · "),
                                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        }
                    }
                }
                else -> {
                    val links = list.flatMap { m -> URL_RE.findAll(m.body).map { it.value.trimEnd('.', ',', ')', ';') to m }.toList() }
                    items(links, key = { (u, m) -> "l" + m.id + u }) { (u, m) ->
                        val uri = LocalUriHandler.current
                        Row(Modifier.fillMaxWidth().clickable { runCatching { uri.openUri(if (u.startsWith("www.")) "https://$u" else u) } }.padding(horizontal = 20.dp, vertical = 8.dp),
                            verticalAlignment = Alignment.CenterVertically) {
                            Box(Modifier.size(40.dp).clip(RoundedCornerShape(8.dp)).background(MaterialTheme.colorScheme.secondaryContainer), contentAlignment = Alignment.Center) {
                                Icon(Icons.Filled.Link, null)
                            }
                            Spacer(Modifier.width(12.dp))
                            Column(Modifier.weight(1f)) {
                                Text(m.preview?.title?.ifBlank { null } ?: u.substringAfter("://").substringBefore('/'), maxLines = 1, overflow = TextOverflow.Ellipsis, fontWeight = FontWeight.Medium)
                                Text(u, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.primary, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            }
                        }
                    }
                }
            }
            // Settings
            item {
                HorizontalDivider(thickness = 6.dp, color = MaterialTheme.colorScheme.surfaceVariant)
                SectionTitle("Thiết lập")
                if (s.conv.startsWith("g")) SettingRow(Icons.Outlined.Edit, "Đổi tên nhóm", "Đổi trên Zalo cho cả nhóm", onClick = { renaming = true })
                else SettingRow(Icons.Outlined.Edit, "Đặt tên gợi nhớ", "Chỉ tài khoản này thấy (đồng bộ với Zalo)", onClick = { renaming = true })
                SettingRow(Icons.Outlined.VisibilityOff, "Ẩn trò chuyện", "Chỉ mở được bằng PIN hội thoại ẩn", onClick = { setFlag("hidden", true) })
                SettingRow(Icons.Outlined.Campaign, "Gửi tin tự động (CRM)", "Lịch gửi, mẫu tin, sinh nhật", onClick = { vm.push(Screen.Crm(s.acc, "jobs")) })
                SettingRow(Icons.Outlined.Extension, "Tiện ích & script", "Tự trả lời, tự thả tim, tuỳ biến bằng code", onClick = { vm.push(Screen.Extensions(s.acc)) })
                SettingRow(Icons.Outlined.DeleteSweep, "Xoá lịch sử trò chuyện", "Chỉ xoá trên máy này", onClick = { confirmClear = true })
            }
        }
    }
    if (renaming) RenameDialog(
        if (s.conv.startsWith("g")) "Đổi tên nhóm" else "Tên gợi nhớ", title,
        if (s.conv.startsWith("g")) "Mọi thành viên sẽ thấy tên mới" else "Để trống để bỏ tên gợi nhớ",
        onDismiss = { renaming = false },
    ) { name ->
        runCatching { Core.call("zalo.rename", jo("acc" to s.acc, "what" to if (s.conv.startsWith("g")) "group" else "alias", "target" to s.conv, "name" to name)) }
            .onSuccess { vm.toast("Đã đổi tên"); renaming = false; load() }
            .onFailure { vm.toast(it.message ?: "Không đổi được tên") }
    }
    if (muteSheet) MuteSheet(onDismiss = { muteSheet = false }) { minutes -> muteSheet = false; remote("conv.mute", "minutes" to minutes) }
    profileOf?.let { uid -> ProfileSheet(vm, s.acc, uid) { profileOf = null } }
    if (reminder) ReminderSheet(vm, s.acc, s.conv) { reminder = false }
    if (dlJob != null) AlertDialog(
        onDismissRequest = {},
        title = { Text(if (dlFinished) "Đã tải xong" else "Đang tải ảnh về máy…") },
        text = {
            Column {
                Text("Đã lưu $dlDone/$dlTotal ảnh vào Thư viện (Pictures/ZaLEHA)" + if (dlFail > 0) " · lỗi $dlFail" else "")
                if (!dlFinished) LinearProgressIndicator(Modifier.fillMaxWidth().padding(top = 12.dp))
            }
        },
        confirmButton = {
            TextButton(onClick = { if (!dlFinished) dlJob?.cancel(); dlJob = null }) { Text(if (dlFinished) "Đóng" else "Dừng") }
        },
    )
    viewer?.let { (items, idx) -> ImageViewer(s.acc, items, idx) { viewer = null } }
    call?.let { video -> CallDialog(vm, s.acc, s.conv, title, video) { call = null } }
    if (phoneSync) PhoneSyncSheet(vm, s.acc) { phoneSync = false }
    if (showRecalled) RecalledSheet(s.acc, s.conv, onImage = { items, idx -> viewer = items to idx }, onJump = { showRecalled = false; vm.pop() }) { showRecalled = false }
    if (showPins) {
        var pins by remember { mutableStateOf<List<Msg>?>(null) }
        LaunchedEffect(Unit) { pins = runCatching { Core.arr("conv.pins", jo("acc" to s.acc, "conv" to s.conv)).map { Msg.from(it) } }.getOrDefault(emptyList()) }
        ModalBottomSheet(onDismissRequest = { showPins = false }, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
            Text("Tin đã ghim", fontWeight = FontWeight.Bold, modifier = Modifier.padding(horizontal = 20.dp, vertical = 8.dp))
            val p = pins
            if (p == null) Box(Modifier.fillMaxWidth().height(100.dp), contentAlignment = Alignment.Center) { CircularProgressIndicator() }
            else if (p.isEmpty()) Text("Chưa có tin ghim", Modifier.padding(20.dp), color = MaterialTheme.colorScheme.onSurfaceVariant)
            else p.forEach { m ->
                Column(Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 8.dp)) {
                    Text(m.senderName + " · " + Fmt.full(m.ts).take(16), style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.primary)
                    Text(previewOf(m), maxLines = 3, overflow = TextOverflow.Ellipsis)
                }
            }
            Spacer(Modifier.height(24.dp))
        }
    }
    if (confirmClear) AlertDialog(
        onDismissRequest = { confirmClear = false },
        title = { Text("Xoá lịch sử trò chuyện?") },
        text = { Text("Toàn bộ tin nhắn của \"$title\" sẽ bị ẩn trên máy này. Người kia và Zalo trên điện thoại không bị ảnh hưởng.") },
        confirmButton = {
            Button(onClick = {
                confirmClear = false
                scope.launch {
                    runCatching { Core.call("conv.clear_history", jo("acc" to s.acc, "conv" to s.conv)) }
                        .onSuccess { vm.toast("Đã xoá lịch sử trên máy này"); lists.clear(); load() }
                        .onFailure { vm.toast(it.message ?: "") }
                }
            }, colors = ButtonDefaults.buttonColors(containerColor = MaterialTheme.colorScheme.error)) { Text("Xoá") }
        },
        dismissButton = { TextButton(onClick = { confirmClear = false }) { Text("Huỷ") } },
    )
}

@Composable
private fun QuickAction(icon: ImageVector, label: String, onClick: () -> Unit) {
    Column(
        Modifier.width(72.dp).clip(RoundedCornerShape(12.dp)).pressable(onClick = onClick).padding(vertical = 6.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Box(Modifier.size(42.dp).clip(CircleShape).background(MaterialTheme.colorScheme.surfaceVariant), contentAlignment = Alignment.Center) {
            Icon(icon, null, Modifier.size(22.dp))
        }
        Spacer(Modifier.height(4.dp))
        Text(label, style = MaterialTheme.typography.labelSmall, textAlign = TextAlign.Center, lineHeight = 14.sp, maxLines = 2)
    }
}

@Composable
private fun ConversationReview(vm: AppVM, acc: String, conv: String, close: () -> Unit) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    var list by remember { mutableStateOf<List<Msg>?>(null) }
    var error by remember { mutableStateOf("") }
    var anonymous by remember { mutableStateOf(true) }
    var saving by remember { mutableStateOf(false) }
    suspend fun load(): List<Msg> {
        val args = jo("acc" to acc, "conv" to conv)
        check(!Core.obj("conv.lock_state", args).optBoolean("locked", true)) { "Hãy mở khóa hội thoại trước." }
        val rows = mutableListOf<Msg>()
        while (rows.size < 500) {
            val count = minOf(200, 500 - rows.size)
            val cursor = rows.lastOrNull()
            if (cursor != null) args.put("beforeTs", cursor.ts).put("beforeRow", cursor.rowid)
            val page = Core.arr("msg.page", args.put("limit", count)).map { Msg.from(it) }
            rows.addAll(page)
            if (page.size < count) break
        }
        return rows.filter { it.recalled == 0 && it.kind != Msg.SYSTEM }.asReversed()
    }
    LaunchedEffect(acc, conv) {
        runCatching { load() }.onSuccess { list = it }.onFailure { error = it.message ?: "Không đọc được tin." }
    }
    val picker = androidx.activity.compose.rememberLauncherForActivityResult(
        androidx.activity.result.contract.ActivityResultContracts.CreateDocument("text/plain")
    ) { uri ->
        if (uri != null) scope.launch {
            saving = true
            val mask = anonymous
            runCatching {
                val rows = load()
                kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) {
                    val names = mutableMapOf<String, String>()
                    val fmt = java.text.SimpleDateFormat("dd/MM/yyyy HH:mm", java.util.Locale.ROOT)
                    checkNotNull(ctx.contentResolver.openOutputStream(uri,"wt")).bufferedWriter().use { writer ->
                        rows.forEach { m ->
                            val who = when {
                                m.mine -> "Tôi"
                                mask -> names.getOrPut(m.sender) { "Người ${names.size + 1}" }
                                else -> m.senderName.ifBlank { "Người gửi" }
                            }
                            val content = if (m.kind == Msg.TEXT) m.body else "[Đính kèm]"
                            writer.appendLine("${fmt.format(java.util.Date(m.ts))} · $who · $content")
                        }
                    }
                }
            }.onSuccess { vm.toast("Đã lưu bản văn bản") }.onFailure { vm.toast("Không thể lưu. Kiểm tra quyền và khóa hội thoại.") }
            saving = false
        }
    }
    AlertDialog(onDismissRequest = { if (!saving) close() }, title = { Text("Hoạt động gần đây") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                val rows = list
                when {
                    error.isNotBlank() -> Text(error)
                    rows == null -> CircularProgressIndicator()
                    rows.isEmpty() -> Text("Chưa có tin trên máy.")
                    else -> {
                        Text("${rows.size} tin · ${rows.count { it.mine }} do bạn gửi")
                        Text("${rows.count { it.kind == Msg.IMAGE }} tin ảnh · ${rows.count { it.kind == Msg.VIDEO }} video · ${rows.count { it.kind == Msg.FILE }} tệp")
                        rows.groupBy { if (it.mine) null else it.sender }.values.sortedByDescending { it.size }.take(5).forEach {
                            val m = it.first()
                            Text("${if (m.mine) "Tôi" else m.senderName.ifBlank { "Người gửi" }} · ${it.size}", maxLines = 1, overflow = TextOverflow.Ellipsis)
                        }
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Checkbox(anonymous, { anonymous = it }, enabled = !saving)
                            Text("Ẩn tên người gửi khi xuất")
                        }
                        Text("Tối đa 500 tin mới nhất, bỏ tin hệ thống và thu hồi. Tệp TXT không mã hóa. Nội dung tin vẫn có thể chứa thông tin cá nhân.", style = MaterialTheme.typography.bodySmall)
                    }
                }
            }
        },
        confirmButton = { TextButton({ picker.launch("ZaLEHA.txt") }, enabled = !saving && !list.isNullOrEmpty()) { Text("Lưu TXT") } },
        dismissButton = { TextButton(close, enabled = !saving) { Text("Đóng") } })
}
