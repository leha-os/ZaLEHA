package com.leha.zaleha.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Reply
import androidx.compose.material.icons.filled.*
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.leha.zaleha.core.Conv
import com.leha.zaleha.core.Core
import com.leha.zaleha.core.Msg
import com.leha.zaleha.core.jo
import com.leha.zaleha.core.map
import com.leha.zaleha.ui.AppVM
import com.leha.zaleha.ui.components.Avatar
import com.leha.zaleha.ui.components.SettingRow
import kotlinx.coroutines.launch

/** Zalo's full reaction set (same order as the core table; first 6 = quick bar). */
private val AllReactions: List<String> by lazy {
    runCatching {
        val a = Core.callSync("react.icons") as? org.json.JSONArray
        a?.let { arr -> List(arr.length()) { i -> arr.optJSONObject(i)?.optString("emoji") ?: arr.optString(i) } }
    }.getOrNull()?.filter { it.isNotBlank() }?.takeIf { it.size > 6 }
        ?: listOf("❤️", "👍", "😆", "😮", "😭", "😡")
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun MessageActions(
    m: Msg,
    onDismiss: () -> Unit,
    onReact: (String) -> Unit,
    onReply: () -> Unit,
    onForward: () -> Unit,
    onCopy: () -> Unit,
    onPin: () -> Unit,
    onRecall: () -> Unit,
    onDelete: () -> Unit,
    isGroup: Boolean = false,
    onRecallDelete: () -> Unit = {},
    onSelectText: (() -> Unit)? = null,
    onSaveDocs: (() -> Unit)? = null,
    onCallBack: (() -> Unit)? = null,
    onRetry: (() -> Unit)? = null,
    onSave: (() -> Unit)? = null,
    onReceipt: (() -> Unit)? = null,
    onAiText: ((String) -> Unit)? = null,
    onBulkReact: ((List<Pair<String, Int>>) -> Unit)? = null,
) {
    fun act(f: () -> Unit) { f(); onDismiss() }
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        var more by remember { mutableStateOf(false) }
        var bulk by remember { mutableStateOf(false) }
        val bulkCounts = remember { mutableStateMapOf<String, Int>() }
        if (m.recalled != 1) Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp), horizontalArrangement = Arrangement.SpaceEvenly, verticalAlignment = Alignment.CenterVertically) {
            AllReactions.take(6).forEach { e ->
                Text(
                    e, fontSize = 28.sp,
                    modifier = Modifier.clip(CircleShape)
                        .background(if (m.myReaction == e) MaterialTheme.colorScheme.primaryContainer else MaterialTheme.colorScheme.surface)
                        .clickable { act { onReact(e) } }.padding(7.dp),
                )
            }
            Box(
                Modifier.size(44.dp).clip(CircleShape).background(MaterialTheme.colorScheme.surfaceVariant).clickable { more = !more },
                contentAlignment = Alignment.Center,
            ) { Icon(if (more) Icons.Filled.ExpandLess else Icons.Filled.Add, "Thêm cảm xúc") }
        }
        if (more && m.recalled != 1) {
            // Every Zalo reaction, 8 per row.
            Column(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 6.dp)) {
                AllReactions.drop(6).chunked(8).forEach { row ->
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceEvenly) {
                        row.forEach { e ->
                            Text(e, fontSize = 26.sp, modifier = Modifier.clip(CircleShape)
                                .background(if (m.myReaction == e) MaterialTheme.colorScheme.primaryContainer else Color.Transparent)
                                .clickable { act { onReact(e) } }.padding(6.dp))
                        }
                        repeat(8 - row.size) { Spacer(Modifier.size(42.dp)) }
                    }
                }
            }
        }
        if (m.myReaction != null && m.recalled != 1) SettingRow(Icons.Outlined.HeartBroken, "Bỏ cảm xúc của tôi", onClick = { act { onReact("") } })
        if (onBulkReact != null && m.recalled != 1) {
            SettingRow(Icons.Outlined.Favorite, "Thả cảm xúc hàng loạt", "Chọn các icon + số lượng, hệ thống tự thả theo số ghi", onClick = { bulk = !bulk })
            if (bulk) {
                Column(Modifier.fillMaxWidth().padding(horizontal = 20.dp)) {
                    Text("1 tài khoản thả nhiều lần được. Chọn icon và số lượng, hệ thống tự thả đúng số đã ghi.",
                        style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    AllReactions.take(12).chunked(4).forEach { row ->
                        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceEvenly) {
                            row.forEach { e ->
                                val n = bulkCounts[e] ?: 0
                                Column(horizontalAlignment = Alignment.CenterHorizontally, modifier = Modifier.padding(vertical = 4.dp)) {
                                    Text(e, fontSize = 26.sp, modifier = Modifier.clip(CircleShape)
                                        .background(if (n > 0) MaterialTheme.colorScheme.primaryContainer else Color.Transparent)
                                        .clickable { bulkCounts[e] = n + 1 }.padding(6.dp))
                                    Row(verticalAlignment = Alignment.CenterVertically) {
                                        TextButton(onClick = { bulkCounts[e] = maxOf(0, n - 1) }, contentPadding = PaddingValues(0.dp), modifier = Modifier.size(26.dp)) { Text("−") }
                                        OutlinedTextField(
                                            value = if (n == 0) "" else n.toString(),
                                            onValueChange = { v -> bulkCounts[e] = v.filter { it.isDigit() }.take(4).toIntOrNull() ?: 0 },
                                            placeholder = { Text("0") }, singleLine = true,
                                            keyboardOptions = androidx.compose.foundation.text.KeyboardOptions(keyboardType = androidx.compose.ui.text.input.KeyboardType.Number),
                                            modifier = Modifier.width(58.dp), textStyle = MaterialTheme.typography.bodyMedium.copy(textAlign = androidx.compose.ui.text.style.TextAlign.Center),
                                        )
                                        TextButton(onClick = { bulkCounts[e] = n + 1 }, contentPadding = PaddingValues(0.dp), modifier = Modifier.size(26.dp)) { Text("+") }
                                    }
                                }
                            }
                        }
                    }
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        listOf(10, 50, 100).forEach { q ->
                            AssistChip(onClick = { bulkCounts["❤️"] = q }, label = { Text("❤️ x$q") })
                        }
                        if (bulkCounts.values.any { it > 0 }) AssistChip(onClick = { bulkCounts.clear() }, label = { Text("Xoá chọn") })
                    }
                    val total = bulkCounts.values.sum()
                    Button(onClick = { act { onBulkReact(bulkCounts.filter { it.value > 0 }.map { it.key to it.value }) } },
                        enabled = total > 0, modifier = Modifier.fillMaxWidth().padding(vertical = 8.dp)) {
                        Text("Thả ngay ($total cảm xúc)")
                    }
                }
            }
        }
        Spacer(Modifier.height(8.dp))
        if (m.recalled != 1) {
            SettingRow(Icons.AutoMirrored.Filled.Reply, "Trả lời", onClick = { act(onReply) })
            if (m.kind != Msg.POLL) SettingRow(Icons.Filled.Shortcut, "Chuyển tiếp (chọn tài khoản & hội thoại)", onClick = { act(onForward) })
            if (m.kind == Msg.TEXT) SettingRow(Icons.Outlined.ContentCopy, "Sao chép", onClick = { act(onCopy) })
            if (onSaveDocs != null) SettingRow(Icons.Outlined.Folder, "Lưu vào My Documents", "Lưu vào kho file của chính bạn", onClick = { act(onSaveDocs) })
            SettingRow(Icons.Outlined.PushPin, if (m.pinned) "Bỏ ghim" else "Ghim tin nhắn", onClick = { act(onPin) })
            if (m.mine) SettingRow(Icons.Outlined.DeleteForever, "Thu hồi & xoá sạch phía tôi",
                if (isGroup) "Mất khỏi mọi máy của tôi; thành viên còn thấy dòng \"đã thu hồi\"" else "Mất khỏi mọi máy của tôi; người nhận còn thấy dòng \"đã thu hồi\" (Zalo không cho xoá dòng này)",
                onClick = { act(onRecallDelete) })
            if (m.mine) SettingRow(Icons.Outlined.Undo, "Thu hồi", "Người nhận thấy dòng \"đã thu hồi\"", onClick = { act(onRecall) })
        }
        if (onAiText != null && m.kind == Msg.IMAGE) SettingRow(Icons.Outlined.DocumentScanner, "Trích chữ trong ảnh (OCR)", "Lấy toàn bộ chữ trong ảnh, chọn/copy được", onClick = { act { onAiText("ai.ocr") } })
        if (onAiText != null && m.kind == Msg.TEXT && m.body.isNotBlank()) SettingRow(Icons.Outlined.Translate, "Dịch sang tiếng Việt", "Dịch 1 chạm bằng AI", onClick = { act { onAiText("ai.translate") } })
        if (onAiText != null && m.kind == Msg.VOICE) SettingRow(Icons.Outlined.Summarize, "Tóm tắt tin thoại", "Ý chính + việc cần làm, SĐT, địa chỉ", onClick = { act { onAiText("ai.voice_summary") } })
        onReceipt?.let { SettingRow(Icons.Outlined.Receipt, "Đọc chuyển khoản (AI)", "Lấy số tiền, ngân hàng, nội dung → ghi chú hội viên", onClick = { act(it) }) }
        onSave?.let { SettingRow(Icons.Outlined.Download, if (m.kind == Msg.VIDEO) "Lưu video về máy" else "Lưu ảnh về máy", onClick = { act(it) }) }
        onCallBack?.let { SettingRow(Icons.Outlined.Call, "Gọi lại (mở Zalo)", onClick = { act(it) }) }
        onRetry?.let { SettingRow(Icons.Outlined.Refresh, "Gửi lại", onClick = { act(it) }) }
        SettingRow(Icons.Outlined.Delete, "Xoá ở phía tôi", "Xoá trên mọi máy đăng nhập tài khoản này", onClick = { act(onDelete) })
        Spacer(Modifier.height(24.dp))
    }
}

/** Forward to any conversation of any signed-in account (A -> B). */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ForwardSheet(vm: AppVM, srcAcc: String, m: Msg, onDismiss: () -> Unit) {
    val scope = rememberCoroutineScope()
    var dst by remember { mutableStateOf(srcAcc) }
    var convs by remember { mutableStateOf<List<Conv>>(emptyList()) }
    var sending by remember { mutableStateOf(false) }
    LaunchedEffect(dst) {
        convs = runCatching { Core.arr("conv.list", jo("acc" to dst)).map { Conv.from(it) } }.getOrDefault(emptyList())
    }
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Text("Chuyển tiếp đến", fontWeight = FontWeight.Bold, modifier = Modifier.padding(horizontal = 20.dp))
        Text("1. Chọn tài khoản đích", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(start = 20.dp, top = 8.dp))
        Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 14.dp, vertical = 8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            vm.accounts.filter { !it.broken }.forEach { a ->
                FilterChip(selected = dst == a.id, onClick = { dst = a.id }, label = { Text(a.label, maxLines = 1) }, leadingIcon = { Avatar(a.label, a.id, 22.dp) })
            }
        }
        Text("2. Chọn hội thoại", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(start = 20.dp))
        LazyColumn(Modifier.fillMaxWidth().fillMaxHeight(0.92f)) {
            items(convs, key = { it.id }) { c ->
                Row(
                    Modifier.fillMaxWidth().clickable(enabled = !sending) {
                        sending = true
                        scope.launch {
                            runCatching { Core.call("msg.forward", jo("acc" to srcAcc, "msg" to m.id, "dstAcc" to dst, "dstConv" to c.id)) }
                                .onSuccess { vm.toast("Đã chuyển tiếp đến ${c.title}") }
                                .onFailure { vm.toast(it.message ?: "Không chuyển tiếp được") }
                            onDismiss()
                        }
                    }.padding(horizontal = 20.dp, vertical = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Avatar(c.title, c.id, 38.dp, group = c.kind == 1)
                    Spacer(Modifier.width(12.dp))
                    Text(c.title, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                    Icon(Icons.Filled.Send, null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(18.dp))
                }
            }
        }
        Spacer(Modifier.height(24.dp))
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun PollCreateSheet(onDismiss: () -> Unit, onCreate: (String, List<String>, Boolean) -> Unit) {
    var q by remember { mutableStateOf("") }
    val opts = remember { mutableStateListOf("", "") }
    var multi by remember { mutableStateOf(false) }
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Column(Modifier.padding(horizontal = 20.dp)) {
            Text("Tạo bình chọn", fontWeight = FontWeight.Bold)
            Spacer(Modifier.height(8.dp))
            OutlinedTextField(q, { q = it.take(200) }, label = { Text("Câu hỏi") }, modifier = Modifier.fillMaxWidth())
            opts.forEachIndexed { i, o ->
                Row(verticalAlignment = Alignment.CenterVertically) {
                    OutlinedTextField(o, { opts[i] = it.take(100) }, label = { Text("Lựa chọn ${i + 1}") }, singleLine = true, modifier = Modifier.weight(1f))
                    if (opts.size > 2) IconButton(onClick = { opts.removeAt(i) }) { Icon(Icons.Filled.Close, "Xoá lựa chọn") }
                }
            }
            if (opts.size < 10) TextButton(onClick = { opts.add("") }) { Icon(Icons.Filled.Add, null); Text("Thêm lựa chọn") }
            Row(verticalAlignment = Alignment.CenterVertically) {
                Checkbox(multi, { multi = it })
                Text("Cho phép chọn nhiều")
            }
            Button(
                onClick = { onCreate(q, opts.filter { it.isNotBlank() }, multi) },
                enabled = q.isNotBlank() && opts.count { it.isNotBlank() } >= 2,
                modifier = Modifier.fillMaxWidth(),
            ) { Text("Tạo bình chọn") }
            Spacer(Modifier.height(24.dp))
        }
    }
}


/** Profile of a group member: message them privately or call (via Zalo). */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ProfileSheet(vm: AppVM, acc: String, uid: String, onDismiss: () -> Unit) {
    val scope = rememberCoroutineScope()
    val ctx = androidx.compose.ui.platform.LocalContext.current
    var info by remember { mutableStateOf<org.json.JSONObject?>(null) }
    var call by remember { mutableStateOf<Boolean?>(null) }
    LaunchedEffect(uid) { info = runCatching { Core.obj("contact.info", jo("acc" to acc, "uid" to uid)) }.getOrNull() }
    val name = info?.optString("name")?.ifBlank { null } ?: "Thành viên"
    val conv = "u_$uid"
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Column(Modifier.fillMaxWidth().padding(horizontal = 20.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            var bigAvatar by remember { mutableStateOf(false) }
            val avatarUrl = info?.optString("avatar").orEmpty()
            Box(Modifier.clip(CircleShape).clickable { if (avatarUrl.isNotBlank()) bigAvatar = true else vm.toast("Người này chưa có ảnh đại diện") }) {
                com.leha.zaleha.ui.components.Avatar(name, uid, 84.dp, url = avatarUrl, acc = acc)
            }
            if (bigAvatar) AvatarViewer(avatarUrl, name) { bigAvatar = false }
            Text(name, fontWeight = FontWeight.Bold, fontSize = 20.sp, modifier = Modifier.padding(top = 10.dp))
            rememberLastOnline(acc, uid)?.let { Text(it, style = MaterialTheme.typography.bodySmall, color = if (it == ONLINE_TEXT) Color(0xFF15A85F) else MaterialTheme.colorScheme.onSurfaceVariant) }
            val phone = info?.optString("phone").orEmpty()
            Text(if (info?.optBoolean("isFriend") == true) "Bạn bè" else if (info == null) "Đang tải…" else "Chưa kết bạn",
                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            val bday = info?.optString("birthday").orEmpty()
            if (phone.isNotEmpty() || bday.isNotEmpty()) Text(
                listOfNotNull(phone.ifEmpty { null }?.let { "📞 $it" }, bday.ifEmpty { null }?.let { "🎂 $it" }).joinToString("   "),
                style = MaterialTheme.typography.bodyLarge, modifier = Modifier.padding(top = 4.dp),
            ) else if (info != null) Text("Người này ẩn số điện thoại", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            Row(Modifier.fillMaxWidth().padding(vertical = 16.dp), horizontalArrangement = Arrangement.SpaceEvenly) {
                @Composable
                fun Action(icon: androidx.compose.ui.graphics.vector.ImageVector, label: String, onClick: () -> Unit) {
                    Column(Modifier.clip(RoundedCornerShape(14.dp)).clickable(onClick = onClick).padding(8.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                        Box(Modifier.size(52.dp).clip(CircleShape).background(MaterialTheme.colorScheme.primaryContainer), contentAlignment = Alignment.Center) {
                            Icon(icon, null, tint = MaterialTheme.colorScheme.primary)
                        }
                        Text(label, style = MaterialTheme.typography.labelMedium, modifier = Modifier.padding(top = 6.dp))
                    }
                }
                Action(Icons.Outlined.ChatBubbleOutline, "Nhắn tin") {
                    scope.launch {
                        runCatching { Core.call("conv.start", jo("acc" to acc, "conv" to conv, "title" to name)) }
                        onDismiss(); vm.openChat(acc, conv, name)
                    }
                }
                Action(Icons.Outlined.Call, "Gọi thoại") { call = false }
                Action(Icons.Outlined.Videocam, "Gọi video") { call = true }
                if (info != null && info?.optBoolean("isFriend") != true) Action(Icons.Outlined.PersonAddAlt, "Kết bạn") {
                    scope.launch {
                        runCatching { Core.call("contact.add_friend", jo("acc" to acc, "uid" to uid)) }
                            .onSuccess { vm.toast("Đã gửi lời mời kết bạn tới $name") }
                            .onFailure { vm.toast("Không gửi được: ${it.message}") }
                    }
                }
                if (phone.isNotEmpty()) Action(Icons.Outlined.ContentCopy, "Chép SĐT") {
                    val cm = ctx.getSystemService(android.content.Context.CLIPBOARD_SERVICE) as android.content.ClipboardManager
                    cm.setPrimaryClip(android.content.ClipData.newPlainText("SĐT", phone)); vm.toast("Đã sao chép số điện thoại")
                }
            }
        }
        Spacer(Modifier.height(16.dp))
    }
    call?.let { v -> CallDialog(vm, acc, conv, name, v) { call = null } }
}
