@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package com.leha.zaleha.ui.screens

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.clickable
import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Chat
import androidx.compose.material.icons.filled.*
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.leha.zaleha.core.Core
import com.leha.zaleha.core.jo
import com.leha.zaleha.core.map
import com.leha.zaleha.ui.AppVM
import com.leha.zaleha.ui.Fmt
import com.leha.zaleha.ui.components.*
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject

/** Default customer groups (the owner's four roles). Custom values are allowed too. */
/** Customer groups are the user's own (none built in): created, hidden and deleted from the chip row. */
private fun segPrefs(ctx: android.content.Context) = ctx.getSharedPreferences("crm_segments", android.content.Context.MODE_PRIVATE)
private fun mySegments(ctx: android.content.Context, acc: String): List<String> =
    segPrefs(ctx).getString("list_$acc", "")!!.split('\u0001').filter { it.isNotBlank() }
private fun hiddenSegments(ctx: android.content.Context, acc: String): Set<String> =
    segPrefs(ctx).getString("hidden_$acc", "")!!.split('\u0001').filter { it.isNotBlank() }.toSet()
private fun saveSegments(ctx: android.content.Context, acc: String, list: List<String>, hidden: Set<String>) {
    segPrefs(ctx).edit().putString("list_$acc", list.distinct().joinToString("\u0001")).putString("hidden_$acc", hidden.joinToString("\u0001")).apply()
}
private val VIEWS = listOf("all" to "Tất cả", "roster" to "Hội viên đã nhập", "unmatched" to "Chưa khớp Zalo", "friends" to "Bạn Zalo chưa nhập")
private val WEEK = listOf(1 to "T2", 2 to "T3", 3 to "T4", 4 to "T5", 5 to "T6", 6 to "T7", 7 to "CN")
private val GREEN = Color(0xFF15A85F)

private val EXCEL_TYPES = arrayOf(
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", "application/vnd.ms-excel",
    "application/vnd.oasis.opendocument.spreadsheet", "text/csv", "text/comma-separated-values", "text/plain", "application/octet-stream",
)

private fun msg(e: Throwable) = e.message ?: "Lỗi không xác định"

@Composable
private fun Pill(text: String, bg: Color, fg: Color) {
    Text(
        text, style = MaterialTheme.typography.labelSmall, color = fg, maxLines = 1, softWrap = false,
        modifier = Modifier.clip(RoundedCornerShape(50)).background(bg).padding(horizontal = 8.dp, vertical = 2.dp),
    )
}

@Composable
private fun CardBox(content: @Composable ColumnScope.() -> Unit) {
    Column(
        Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 6.dp)
            .clip(RoundedCornerShape(16.dp)).background(MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.55f)).padding(14.dp),
        content = content,
    )
}

/** Read-only field opening a 24h time picker. */
@Composable
private fun TimeField(label: String, value: String, modifier: Modifier, onChange: (String) -> Unit) {
    var show by remember { mutableStateOf(false) }
    OutlinedTextField(
        value, {}, modifier.widthIn(min = 0.dp), readOnly = true, label = { Text(label) }, singleLine = true,
        trailingIcon = { IconButton(onClick = { show = true }) { Icon(Icons.Outlined.Schedule, "Chọn giờ") } },
    )
    if (show) {
        val p = value.split(":")
        val st = rememberTimePickerState(p.getOrNull(0)?.toIntOrNull() ?: 8, p.getOrNull(1)?.toIntOrNull() ?: 0, is24Hour = true)
        AlertDialog(
            onDismissRequest = { show = false },
            confirmButton = { TextButton(onClick = { onChange("%02d:%02d".format(st.hour, st.minute)); show = false }) { Text("Chọn") } },
            dismissButton = { TextButton(onClick = { show = false }) { Text("Huỷ") } },
            text = { TimePicker(st) },
        )
    }
}

/** Pick a conversation (groups first) as relay/report destination. */
@Composable
internal fun ConvPickerSheet(acc: String, title: String, onDismiss: () -> Unit, onPick: (String, String) -> Unit) {
    var q by remember { mutableStateOf("") }
    var all by remember { mutableStateOf<List<JSONObject>?>(null) }
    LaunchedEffect(acc) { all = runCatching { Core.arr("conv.list", jo("acc" to acc, "limit" to 500)).map { it } }.getOrDefault(emptyList()) }
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Text(title, fontWeight = FontWeight.SemiBold, modifier = Modifier.padding(horizontal = 20.dp))
        OutlinedTextField(q, { q = it }, Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 6.dp), singleLine = true,
            placeholder = { Text("Tìm nhóm") }, leadingIcon = { Icon(Icons.Outlined.Search, null) })
        val qq = q.trim().lowercase()
        val list = (all ?: emptyList()).filter { qq.isEmpty() || it.optString("title").lowercase().contains(qq) }.sortedBy { if (it.optInt("kind") == 1) 0 else 1 }
        if (all != null && list.isEmpty()) Text("Chưa có nhóm. Hãy đồng bộ hoặc nhắn vào nhóm trước.", Modifier.padding(20.dp))
        LazyColumn(Modifier.fillMaxHeight(0.92f)) {
            items(list, key = { it.optString("id") }) { c ->
                Row(Modifier.fillMaxWidth().pressable(onClick = { onPick(c.optString("id"), c.optString("title")) }).padding(horizontal = 16.dp, vertical = 8.dp),
                    verticalAlignment = Alignment.CenterVertically) {
                    Avatar(c.optString("title"), c.optString("id"), 36.dp, group = c.optInt("kind") == 1)
                    Spacer(Modifier.width(10.dp))
                    Text(c.optString("title"), Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
                    if (c.optInt("kind") == 1) Pill("Nhóm", MaterialTheme.colorScheme.primaryContainer, MaterialTheme.colorScheme.onPrimaryContainer)
                }
            }
        }
        Spacer(Modifier.height(24.dp))
    }
}

internal suspend fun openPersonChat(vm: AppVM, acc: String, c: JSONObject) {
    val conv = c.optString("conv").takeIf { it.isNotEmpty() && it != "null" }
        ?: c.optString("uid").takeIf { it.isNotEmpty() && it != "null" }?.let { "u_$it" }
    if (conv == null) { vm.toast("Người này chưa khớp tài khoản Zalo"); return }
    runCatching { Core.call("conv.start", jo("acc" to acc, "conv" to conv, "title" to c.optString("name"))) }
    vm.openChat(acc, conv, c.optString("name"))
}

// ---------------------------------------------------------------- customers

@Composable
fun ContactsScreen(vm: AppVM, acc: String) {
    Column(Modifier.fillMaxSize()) {
        SimpleTopBar("Hội viên & danh bạ", { vm.pop() })
        Box(Modifier.weight(1f)) { CustomersTab(vm, acc) }
    }
}

@Composable
internal fun CustomersTab(vm: AppVM, acc: String) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    var q by rememberSaveable { mutableStateOf("") }
    var seg by rememberSaveable { mutableStateOf("") }
    var view by rememberSaveable { mutableStateOf("all") }
    var list by remember { mutableStateOf<List<JSONObject>?>(null) }
    var summary by remember { mutableStateOf(JSONObject()) }
    var edit by remember { mutableStateOf<JSONObject?>(null) }
    var busy by remember { mutableStateOf<String?>(null) }
    var result by remember { mutableStateOf<JSONObject?>(null) }
    suspend fun load() {
        list = runCatching { Core.arr("crm.people", jo("acc" to acc, "q" to q, "tag" to seg, "view" to view)).map { it } }.getOrDefault(emptyList())
        summary = runCatching { Core.obj("crm.people_summary", jo("acc" to acc)) }.getOrDefault(JSONObject())
    }
    LaunchedEffect(q, seg, view) { delay(150); load() }
    LaunchedEffect(acc) { Core.events.collect { e -> if (e.optString("type") == "crm_changed" && e.optString("acc") == acc && busy == null) load() } }
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        scope.launch {
            busy = "Đang nhập file và khớp SĐT với Zalo…"
            val f = withContext(Dispatchers.IO) { copyToCache(ctx, uri, "application/octet-stream") }
            if (f == null) { busy = null; vm.toast("Không đọc được file"); return@launch }
            runCatching { Core.obj("crm.import", jo("acc" to acc, "path" to f.optString("path"), "name" to f.optString("name"), "segment" to seg, "match" to true)) }
                .onSuccess { result = it }.onFailure { vm.toast(msg(it)) }
            busy = null; load()
        }
    }
    Column(Modifier.fillMaxSize()) {
        var segVersion by remember { mutableIntStateOf(0) }
        val hidden = remember(segVersion, acc) { hiddenSegments(ctx, acc) }
        val segs = remember(segVersion, acc, summary) {
            (mySegments(ctx, acc) + (summary.optJSONArray("segments")?.strings() ?: emptyList())).filter { it.isNotBlank() }
                .distinctBy { it.lowercase() }.filter { s -> hidden.none { it.equals(s, true) } }
        }
        var showFilters by rememberSaveable { mutableStateOf(false) }
        var newSeg by remember { mutableStateOf<String?>(null) }
        var delSeg by remember { mutableStateOf<String?>(null) }
        if (summary.optInt("total") > 0) Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 12.dp, vertical = 6.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            Pill("Tổng ${summary.optInt("total")}", MaterialTheme.colorScheme.secondaryContainer, MaterialTheme.colorScheme.onSecondaryContainer)
            Pill("Bạn Zalo ${summary.optInt("friends")}", Color(0xFFE3F6EA), Color(0xFF1B6B3A))
            Pill("Có Zalo ${summary.optInt("onZalo")}", Color(0xFFE3EEFF), Color(0xFF1D4E9E))
            Pill("Không thấy Zalo ${summary.optInt("notFound")}", MaterialTheme.colorScheme.errorContainer, MaterialTheme.colorScheme.onErrorContainer)
        }
        Row(Modifier.fillMaxWidth().padding(start = 12.dp, end = 4.dp, top = 6.dp), verticalAlignment = Alignment.CenterVertically) {
            com.leha.zaleha.ui.components.ZSearchField(q, { q = it }, "Tìm tên (không dấu) hoặc SĐT", Modifier.weight(1f))
            IconButton(onClick = { showFilters = !showFilters }) {
                Icon(Icons.Outlined.FilterList, "Bộ lọc", tint = if (showFilters || seg.isNotEmpty() || view != "all") MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
        Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 6.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Button(onClick = { picker.launch(EXCEL_TYPES) }, Modifier.weight(1f).widthIn(min = 0.dp), enabled = busy == null, contentPadding = PaddingValues(horizontal = 8.dp)) {
                Icon(Icons.Outlined.UploadFile, null, Modifier.size(18.dp)); Spacer(Modifier.width(4.dp)); Text("Nhập Excel", maxLines = 1)
            }
            OutlinedButton(onClick = { edit = JSONObject().put("segment", seg) }, Modifier.weight(1f).widthIn(min = 0.dp), contentPadding = PaddingValues(horizontal = 8.dp)) {
                Icon(Icons.Outlined.PersonAdd, null, Modifier.size(18.dp)); Spacer(Modifier.width(4.dp)); Text("Thêm SĐT", maxLines = 1)
            }
            OutlinedButton(
                onClick = {
                    scope.launch {
                        busy = "Đang khớp SĐT với Zalo…"
                        runCatching { Core.obj("crm.match", jo("acc" to acc, "retry" to true)) }.onSuccess { result = JSONObject().put("match", it) }.onFailure { vm.toast(msg(it)) }
                        busy = null; load()
                    }
                },
                Modifier.weight(1f).widthIn(min = 0.dp), enabled = busy == null, contentPadding = PaddingValues(horizontal = 8.dp),
            ) { Icon(Icons.Outlined.Sync, null, Modifier.size(18.dp)); Spacer(Modifier.width(4.dp)); Text("Khớp Zalo", maxLines = 1) }
        }
        if (showFilters) {
            Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                FilterChip(seg.isEmpty(), { seg = "" }, { Text("Mọi nhóm") }, Modifier.padding(end = 6.dp))
                segs.forEach { sg ->
                    Box(Modifier.padding(end = 6.dp)) {
                        FilterChip(seg.equals(sg, true), { seg = if (seg.equals(sg, true)) "" else sg }, { Text(sg) },
                            trailingIcon = { Icon(Icons.Filled.Close, "Xoá nhóm $sg", Modifier.size(16.dp).clickable { delSeg = sg }) })
                    }
                }
                AssistChip({ newSeg = "" }, { Text("Nhóm mới") }, leadingIcon = { Icon(Icons.Filled.Add, null, Modifier.size(16.dp)) })
            }
            Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 12.dp)) {
                VIEWS.forEach { (k, l) -> FilterChip(view == k, { view = k }, { Text(l) }, Modifier.padding(end = 6.dp)) }
            }
        }
        newSeg?.let { v ->
            AlertDialog(onDismissRequest = { newSeg = null }, title = { Text("Nhóm hội viên mới") },
                text = { OutlinedTextField(v, { newSeg = it }, singleLine = true, placeholder = { Text("VD: Hội viên VIP") }) },
                confirmButton = { TextButton(onClick = {
                    val n = v.trim()
                    if (n.isNotEmpty()) { saveSegments(ctx, acc, mySegments(ctx, acc) + n, hiddenSegments(ctx, acc).filterNot { it.equals(n, true) }.toSet()); segVersion++ }
                    newSeg = null
                }) { Text("Tạo") } },
                dismissButton = { TextButton(onClick = { newSeg = null }) { Text("Huỷ") } })
        }
        delSeg?.let { d ->
            AlertDialog(onDismissRequest = { delSeg = null }, title = { Text("Xoá nhóm \"$d\"?") },
                text = { Text("Nhóm biến khỏi bộ lọc. Hội viên trong nhóm vẫn giữ nguyên.") },
                confirmButton = { TextButton(onClick = {
                    saveSegments(ctx, acc, mySegments(ctx, acc).filterNot { it.equals(d, true) }, hiddenSegments(ctx, acc) + d)
                    if (seg.equals(d, true)) seg = ""
                    segVersion++; delSeg = null
                }) { Text("Xoá") } },
                dismissButton = { TextButton(onClick = { delSeg = null }) { Text("Huỷ") } })
        }
        busy?.let {
            LinearProgressIndicator(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 4.dp))
            Text(it, style = MaterialTheme.typography.bodySmall, modifier = Modifier.padding(horizontal = 12.dp))
        }
        val l = list
        when {
            l == null -> SkeletonList()
            l.isEmpty() -> LazyColumn(Modifier.weight(1f)) {
                item {
                    EmptyState(Icons.Outlined.Contacts, "Chưa có hội viên",
                        "Bấm \"Nhập Excel\" với các cột: Họ tên, SĐT, Ngày sinh, Nhóm, Ghi chú (thêm cột Thẻ nếu cần: #vip #golfer). Hoặc \"Thêm SĐT\" để nhập tay.")
                }
            }
            else -> LazyColumn(Modifier.weight(1f), contentPadding = PaddingValues(bottom = 24.dp)) {
                item { Text("${l.size} người", style = MaterialTheme.typography.bodySmall, modifier = Modifier.padding(16.dp, 4.dp), color = MaterialTheme.colorScheme.onSurfaceVariant) }
                items(l, key = { it.optString("key") }) { c -> PersonRow(c, onClick = { edit = c }, onChat = { scope.launch { openPersonChat(vm, acc, c) } }) }
            }
        }
    }
    edit?.let { c -> PersonSheet(vm, acc, c, onDone = { edit = null; scope.launch { load() } }) }
    result?.let { r -> ImportResultDialog(r) { result = null } }
}

@Composable
private fun PersonRow(c: JSONObject, onClick: () -> Unit, onChat: () -> Unit) {
    Row(Modifier.fillMaxWidth().pressable(onClick = onClick).padding(horizontal = 16.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        Avatar(c.optString("name"), c.optString("key"), 42.dp)
        Spacer(Modifier.width(12.dp))
        Column(Modifier.weight(1f)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(c.optString("name"), Modifier.weight(1f, fill = false), maxLines = 1, overflow = TextOverflow.Ellipsis, fontWeight = FontWeight.Medium)
                Spacer(Modifier.width(6.dp))
                val inRoster = c.optBoolean("inRoster")
                when {
                    !inRoster -> Pill("Bạn Zalo", Color(0xFFE3F6EA), Color(0xFF1B6B3A))
                    c.optInt("match") == 1 -> Pill("Bạn Zalo", Color(0xFFE3F6EA), Color(0xFF1B6B3A))
                    c.optInt("match") == 2 -> Pill("Có Zalo", Color(0xFFE3EEFF), Color(0xFF1D4E9E))
                    c.optInt("match") == 3 -> Pill("Không thấy Zalo", MaterialTheme.colorScheme.errorContainer, MaterialTheme.colorScheme.onErrorContainer)
                    else -> Pill("Chưa khớp", MaterialTheme.colorScheme.surfaceVariant, MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
            val parts = buildList {
                c.optString("phone").takeIf { it.isNotEmpty() }?.let { add(it) }
                c.optString("birthday").takeIf { it.isNotEmpty() }?.let { add("🎂 $it") }
                c.optString("segment").takeIf { it.isNotEmpty() }?.let { add(it) }
                c.optJSONArray("tags")?.strings()?.takeIf { it.isNotEmpty() }?.let { add(it.joinToString(" ") { t -> "#$t" }) }
                if (c.optBoolean("optOut")) add("Tắt tin tự động")
            }
            if (parts.isNotEmpty()) Text(parts.joinToString(" · "), style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 2, overflow = TextOverflow.Ellipsis)
        }
        if (!c.isNull("conv")) IconButton(onClick = onChat) { Icon(Icons.AutoMirrored.Filled.Chat, "Nhắn tin") }
    }
}

@Composable
private fun ImportResultDialog(r: JSONObject, onDismiss: () -> Unit) {
    val m = r.optJSONObject("match")
    AlertDialog(
        onDismissRequest = onDismiss,
        confirmButton = { TextButton(onClick = onDismiss) { Text("Đóng") } },
        title = { Text(if (r.has("total")) "Đã nhập ${r.optInt("created") + r.optInt("updated")}/${r.optInt("total")} người" else "Kết quả khớp Zalo") },
        text = {
            Column(Modifier.fillMaxHeight(0.92f).verticalScroll(rememberScrollState())) {
                if (r.has("total")) Text("Thêm mới ${r.optInt("created")} · Cập nhật ${r.optInt("updated")}")
                if (r.optInt("noPhone") > 0) Text("Bỏ qua ${r.optInt("noPhone")} dòng không có SĐT", style = MaterialTheme.typography.bodySmall)
                if (m != null) {
                    Text("Khớp Zalo: ${m.optInt("friends")} bạn bè · ${m.optInt("onZalo")} có Zalo (chưa kết bạn)", color = GREEN)
                    m.optString("error").takeIf { it.isNotEmpty() && it != "null" }?.let { Text(it, color = MaterialTheme.colorScheme.error) }
                    val un = m.optJSONArray("unmatched")?.map { it } ?: emptyList()
                    if (un.isNotEmpty()) {
                        Spacer(Modifier.height(8.dp))
                        Text("Không tìm thấy Zalo (${un.size}):", fontWeight = FontWeight.SemiBold, color = MaterialTheme.colorScheme.error)
                        un.forEach { u -> Text("• ${u.optString("name")} — ${u.optString("phone")}", style = MaterialTheme.typography.bodySmall) }
                    }
                }
                val probs = r.optJSONArray("problems")?.map { it } ?: emptyList()
                if (probs.isNotEmpty()) {
                    Spacer(Modifier.height(8.dp))
                    Text("Dòng có lỗi (${probs.size}):", fontWeight = FontWeight.SemiBold)
                    probs.forEach { p -> Text("• ${p.optString("row")} ${p.optString("name")}: ${p.optString("reason")}", style = MaterialTheme.typography.bodySmall) }
                }
            }
        },
    )
}

@Composable
private fun PersonSheet(vm: AppVM, acc: String, c: JSONObject, onDone: () -> Unit) {
    val scope = rememberCoroutineScope()
    val key = c.optString("key")
    val isNew = key.isEmpty()
    var name by remember { mutableStateOf(c.optString("name")) }
    var phone by remember { mutableStateOf(c.optString("phone")) }
    var bday by remember { mutableStateOf(c.optString("birthday")) }
    var segment by remember { mutableStateOf(c.optString("segment")) }
    var tags by remember { mutableStateOf(c.optJSONArray("tags")?.strings()?.joinToString(" ") { "#$it" } ?: "") }
    var note by remember { mutableStateOf(c.optString("note")) }
    var auto by remember { mutableStateOf(!c.optBoolean("optOut")) }
    var error by remember { mutableStateOf<String?>(null) }
    var saving by remember { mutableStateOf(false) }
    var confirmDel by remember { mutableStateOf(false) }
    ModalBottomSheet(onDismissRequest = onDone, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Column(Modifier.padding(horizontal = 16.dp).verticalScroll(rememberScrollState())) {
            Text(if (isNew) "Thêm hội viên" else c.optString("name"), fontWeight = FontWeight.SemiBold, style = MaterialTheme.typography.titleMedium,
                maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (!isNew) {
                val z = c.optString("zaloName").takeIf { it.isNotEmpty() && it != c.optString("name") }
                Text(
                    when {
                        !c.isNull("uid") && c.optString("uid").isNotEmpty() -> "Đã khớp Zalo" + (z?.let { ": $it" } ?: "")
                        c.optInt("match") == 3 -> "Không tìm thấy tài khoản Zalo theo SĐT"
                        else -> "Chưa khớp Zalo"
                    },
                    style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                val uid = c.optString("uid").takeIf { !c.isNull("uid") && it.isNotEmpty() }
                if (uid != null && !c.optBoolean("friend")) {
                    var sent by remember { mutableStateOf(false) }
                    OutlinedButton(
                        enabled = !sent,
                        onClick = {
                            scope.launch {
                                runCatching { Core.call("contact.add_friend", jo("acc" to acc, "uid" to uid, "msg" to "Chào ${c.optString("name")}, mình kết bạn Zalo nhé!")) }
                                    .onSuccess { sent = true; vm.toast("Đã gửi lời mời kết bạn") }
                                    .onFailure { vm.toast("Không gửi được: ${msg(it)}") }
                            }
                        },
                        modifier = Modifier.padding(top = 6.dp),
                    ) { Icon(Icons.Outlined.PersonAddAlt, null, Modifier.size(18.dp)); Spacer(Modifier.width(6.dp)); Text(if (sent) "Đã gửi lời mời" else "Gửi kết bạn") }
                }
            }
            Spacer(Modifier.height(10.dp))
            OutlinedTextField(name, { name = it.take(80) }, Modifier.fillMaxWidth(), label = { Text("Họ tên") }, singleLine = true)
            Spacer(Modifier.height(6.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(phone, { phone = it.filter { ch -> ch.isDigit() || ch == '+' || ch == ' ' }.take(16) }, Modifier.weight(1f).widthIn(min = 0.dp),
                    label = { Text("SĐT") }, singleLine = true, keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Phone))
                OutlinedTextField(bday, { bday = it.filter { ch -> ch.isDigit() || ch == '/' }.take(10) }, Modifier.weight(1f).widthIn(min = 0.dp),
                    label = { Text("Ngày sinh") }, placeholder = { Text("DD/MM/YYYY") }, singleLine = true,
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number))
            }
            Spacer(Modifier.height(6.dp))
            Text("Nhóm", style = MaterialTheme.typography.labelMedium)
            Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState())) {
                val ctx2 = LocalContext.current
                val own = mySegments(ctx2, acc)
                (own + listOfNotNull(segment.takeIf { it.isNotEmpty() && own.none { s -> s.equals(it, true) } })).forEach { sg ->
                    FilterChip(segment.equals(sg, true), { segment = if (segment.equals(sg, true)) "" else sg }, { Text(sg) }, Modifier.padding(end = 6.dp))
                }
            }
            OutlinedTextField(tags, { tags = it }, Modifier.fillMaxWidth(), label = { Text("Thẻ") }, placeholder = { Text("#vip #golfer #nhanvien #doitac") }, singleLine = true)
            Spacer(Modifier.height(6.dp))
            OutlinedTextField(note, { note = it }, Modifier.fillMaxWidth(), label = { Text("Ghi chú") }, minLines = 2, maxLines = 4)
            SwitchRow(null, "Nhận tin tự động", "Tắt để loại khỏi mọi lịch gửi, chúc sinh nhật", auto) { auto = it }
            error?.let { Text(it, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall) }
            Spacer(Modifier.height(8.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                if (!isNew && key.startsWith("p_")) OutlinedButton(onClick = { confirmDel = true }, Modifier.weight(1f).widthIn(min = 0.dp)) { Text("Xoá") }
                if (!c.isNull("conv") && !isNew) OutlinedButton(onClick = { scope.launch { openPersonChat(vm, acc, c) } }, Modifier.weight(1f).widthIn(min = 0.dp)) { Text("Nhắn tin") }
                Button(
                    enabled = !saving,
                    onClick = {
                        saving = true; error = null
                        scope.launch {
                            val phoneChanged = phone.filter(Char::isDigit) != c.optString("phone").filter(Char::isDigit)
                            val args = jo(
                                "acc" to acc, "id" to (if (key.startsWith("p_")) key else null), "name" to name, "phone" to phone, "birthday" to bday.trim(),
                                "segment" to segment, "tags" to tags, "note" to note, "optOut" to !auto,
                                "uid" to c.optString("uid").takeIf { it.isNotEmpty() && it != "null" },
                                "match" to (isNew || phoneChanged || c.isNull("uid")),
                            )
                            runCatching { Core.obj("crm.person_save", args) }
                                .onSuccess { r ->
                                    val m = r.optJSONObject("match")
                                    vm.toast(
                                        when {
                                            m == null -> "Đã lưu"
                                            m.optInt("friends") + m.optInt("onZalo") > 0 -> "Đã lưu · đã khớp Zalo"
                                            !m.isNull("error") -> "Đã lưu · chưa tra được Zalo (mất mạng?)"
                                            else -> "Đã lưu · không tìm thấy Zalo theo SĐT"
                                        }
                                    )
                                    onDone()
                                }
                                .onFailure { error = msg(it) }
                            saving = false
                        }
                    },
                    modifier = Modifier.weight(1f).widthIn(min = 0.dp),
                ) { Text("Lưu") }
            }
            Spacer(Modifier.height(24.dp))
        }
    }
    if (confirmDel) AlertDialog(
        onDismissRequest = { confirmDel = false },
        title = { Text("Xoá \"${c.optString("name")}\" khỏi danh sách hội viên?") },
        text = { Text("Không ảnh hưởng tới bạn bè/tin nhắn Zalo.") },
        confirmButton = {
            TextButton(onClick = {
                confirmDel = false
                scope.launch { runCatching { Core.call("crm.person_delete", jo("acc" to acc, "id" to key)) }; onDone() }
            }) { Text("Xoá") }
        },
        dismissButton = { TextButton(onClick = { confirmDel = false }) { Text("Huỷ") } },
    )
}

// ---------------------------------------------------------------- birthdays

private val BATCH_LABEL = mapOf(
    "pending" to "Chờ duyệt", "approved" to "Đã duyệt", "queued" to "Đã xử lý", "expired" to "Quá hạn — chưa gửi",
    "cancelled" to "Đã huỷ", "manual" to "Chỉ nhắc — gửi tay",
)

@Composable
internal fun BirthdaysTab(vm: AppVM, acc: String) {
    val scope = rememberCoroutineScope()
    var cfg by remember { mutableStateOf<JSONObject?>(null) }
    var batches by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    var upcoming by remember { mutableStateOf<List<JSONObject>?>(null) }
    var templates by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    var pickFor by remember { mutableStateOf<JSONObject?>(null) }
    suspend fun load() {
        templates = runCatching { Core.arr("crm.templates", jo("acc" to acc)).map { it } }.getOrDefault(emptyList())
        if (cfg == null) cfg = runCatching { Core.obj("crm.bday_cfg", jo("acc" to acc)) }.getOrNull()
        batches = runCatching { Core.arr("crm.bday_batches", jo("acc" to acc)).map { it } }.getOrDefault(emptyList())
        upcoming = runCatching { Core.arr("crm.birthdays", jo("acc" to acc, "days" to 30)).map { it } }.getOrDefault(emptyList())
    }
    CrmRefresh(acc) { load() }
    fun sendOne(c: JSONObject, tid: String?) = scope.launch {
        runCatching { Core.call("crm.bday_send", jo("acc" to acc, "key" to c.optString("key"), "templateId" to tid)) }
            .onSuccess { vm.toast("Đã xếp hàng gửi chúc ${c.optString("name")}") }.onFailure { vm.toast(msg(it)) }
    }
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 32.dp)) {
        item { cfg?.let { BirthdayConfigCard(vm, acc, it, templates) { n -> cfg = n; scope.launch { load() } } } }
        item { ManualBdayCard(vm, acc, cfg?.optString("groupConv").orEmpty()) { scope.launch { load() } } }
        items(batches, key = { "b" + it.optString("day") }) { b -> BatchCard(vm, acc, b) { scope.launch { load() } } }
        item { SectionTitle("Sinh nhật 30 ngày tới") }
        val l = upcoming
        when {
            l == null -> item { SkeletonList(4) }
            l.isEmpty() -> item { EmptyState(Icons.Outlined.Cake, "Chưa có sinh nhật trong 30 ngày tới", "Thêm ngày sinh trong danh sách phía trên") }
            else -> items(l, key = { "u" + it.optString("key") }) { c ->
                val days = c.optInt("inDays")
                Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                    Avatar(c.optString("name"), c.optString("key"), 42.dp)
                    Spacer(Modifier.width(12.dp))
                    Column(Modifier.weight(1f)) {
                        Text(c.optString("name"), fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        val age = if (c.isNull("age")) "" else " · ${c.optInt("age")} tuổi"
                        val seg = c.optString("segment").takeIf { it.isNotEmpty() }?.let { " · $it" } ?: ""
                        Text(
                            (when (days) { 0 -> "Hôm nay"; 1 -> "Ngày mai"; else -> "Còn $days ngày" }) + " · " + c.optString("date") + age + seg,
                            style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis,
                            color = if (days == 0) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    if (c.isNull("conv")) Pill("Chưa khớp Zalo", MaterialTheme.colorScheme.surfaceVariant, MaterialTheme.colorScheme.onSurfaceVariant)
                    else FilledTonalButton(onClick = {
                        val tid = cfg?.optString("templateId").orEmpty()
                        if (tid.isEmpty()) pickFor = c else sendOne(c, tid)
                    }) { Text("Gửi chúc") }
                }
            }
        }
    }
    pickFor?.let { c ->
        TemplatePickerSheet(acc, onDismiss = { pickFor = null }) { t -> pickFor = null; sendOne(c, t.optString("id")) }
    }
}

@Composable
private fun BirthdayConfigCard(vm: AppVM, acc: String, cfg: JSONObject, templates: List<JSONObject>, onSaved: (JSONObject) -> Unit) {
    val scope = rememberCoroutineScope()
    var enabled by remember(cfg) { mutableStateOf(cfg.optBoolean("enabled")) }
    var tid by remember(cfg) { mutableStateOf(if (cfg.optString("groupText").isBlank()) cfg.optString("templateId") else "") }
    var time by remember(cfg) { mutableStateOf(cfg.optString("time", "08:00")) }
    var lead by remember(cfg) { mutableStateOf(cfg.optInt("leadHours", 24).toString()) }
    var mode by remember(cfg) { mutableStateOf(cfg.optString("mode", "approve")) }
    var groupConv by remember(cfg) { mutableStateOf(cfg.optString("groupConv")) }
    var groupTitle by remember(cfg) { mutableStateOf(cfg.optString("groupTitle")) }
    var reportConv by remember(cfg) { mutableStateOf(cfg.optString("reportConv")) }
    var reportTitle by remember(cfg) { mutableStateOf(cfg.optString("reportTitle")) }
    val bdayEd = remember(cfg) { com.leha.zaleha.ui.components.RichEditorState().apply { load(cfg.optString("groupText"), cfg.optJSONArray("groupFmt")) } }
    var groupImages by remember(cfg) { mutableStateOf<List<JSONObject>>(cfg.optJSONArray("groupImages")?.let { a -> List(a.length()) { a.getJSONObject(it) } } ?: emptyList()) }
    val ctx = androidx.compose.ui.platform.LocalContext.current
    val pickBdayImages = androidx.activity.compose.rememberLauncherForActivityResult(androidx.activity.result.contract.ActivityResultContracts.GetMultipleContents()) { uris ->
        scope.launch {
            val added = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) {
                uris.mapNotNull { uri ->
                    runCatching {
                        var name = "anh.jpg"
                        ctx.contentResolver.query(uri, arrayOf(android.provider.OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c -> if (c.moveToFirst()) name = c.getString(0) ?: name }
                        val dir = java.io.File(ctx.filesDir, "bday_images").apply { mkdirs() }
                        val f = java.io.File(dir, System.nanoTime().toString() + "_" + name.replace(Regex("[^\\w.\\-]"), "_"))
                        ctx.contentResolver.openInputStream(uri)?.use { i -> f.outputStream().use { o -> i.copyTo(o) } }
                        jo("path" to f.absolutePath, "name" to name)
                    }.getOrNull()
                }
            }
            groupImages = groupImages + added
        }
    }
    var reportText by remember(cfg) { mutableStateOf(cfg.optString("reportText")) }
    var remindConv by remember(cfg) { mutableStateOf(cfg.optString("remindConv")) }
    var remindTitle by remember(cfg) { mutableStateOf(cfg.optString("remindTitle")) }
    var remindOffsets by remember(cfg) { mutableStateOf(cfg.optString("remindOffsets").ifEmpty { "1d" }) }
    var remindText by remember(cfg) { mutableStateOf(cfg.optString("remindText")) }
    var section by rememberSaveable { mutableIntStateOf(0) }
    var sendPrivate by remember(cfg) { mutableStateOf(cfg.optBoolean("sendPrivate", true)) }
    var driveLink by remember(cfg) { mutableStateOf(cfg.optString("driveLink")) }
    var pickGroup by remember { mutableStateOf(0) } // 1 = nhóm chúc, 2 = nhóm báo cáo
    var groups by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    var friends by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    LaunchedEffect(acc) {
        groups = runCatching { Core.arr("conv.list", jo("acc" to acc, "filter" to "groups", "limit" to 1000)).map { it } }.getOrDefault(emptyList())
        friends = runCatching { Core.arr("conv.list", jo("acc" to acc, "filter" to "direct", "limit" to 1000)).map { it } }.getOrDefault(emptyList())
    }
    suspend fun saveBirthday() = Core.obj("crm.bday_cfg_save", jo(
        "acc" to acc,
        "enabled" to enabled,
        "templateId" to tid,
        "time" to time,
        "leadHours" to (lead.toIntOrNull() ?: 24),
        "mode" to mode,
        "groupConv" to groupConv,
        "groupTitle" to groupTitle,
        "reportConv" to reportConv,
        "reportTitle" to reportTitle,
        "groupText" to (if (tid.isBlank()) bdayEd.text else ""),
        "groupFmt" to (if (tid.isBlank()) bdayEd.fmtJson() else org.json.JSONArray()),
        "groupImages" to org.json.JSONArray(groupImages),
        "reportText" to reportText,
        "remindConv" to remindConv,
        "remindTitle" to remindTitle,
        "remindOffsets" to remindOffsets,
        "remindText" to remindText,
        "sendPrivate" to sendPrivate,
        "driveLink" to driveLink
    ))
    var pick by remember { mutableStateOf(false) }
    var open by rememberSaveable { mutableStateOf(!cfg.optBoolean("enabled")) }
    var sendingToday by remember { mutableStateOf(false) }
    CardBox {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f).pressable(onClick = { open = !open })) {
                Text("Lịch chúc sinh nhật", fontWeight = FontWeight.SemiBold)
                Text(
                    if (!enabled) "Đang tắt · Chạm để thiết lập" else when (mode) {
                        "manual" -> "Chỉ nhắc · $time"
                        "auto" -> "Tự gửi · $time"
                        else -> "Cần duyệt · $time"
                    },
                    style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            Switch(enabled, { enabled = it; open = true })
        }
        if (enabled) {
            var background by remember { mutableStateOf(com.leha.zaleha.service.SyncService.enabled(ctx)) }
            if (!background) {
                Text("Đang tắt chạy nền. Lịch có thể bị trễ khi đóng ứng dụng.", color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
                TextButton(onClick = {
                    com.leha.zaleha.service.SyncService.setEnabled(ctx, true)
                    background = true
                }) { Text("Bật chạy nền") }
            } else if (open && !com.leha.zaleha.service.SyncService.ignoringBattery(ctx)) {
                TextButton(onClick = { com.leha.zaleha.service.SyncService.requestBatteryExemption(ctx) }) {
                    Text("Kiểm tra giới hạn pin khi chạy nền")
                }
            }
        }
        if (open) {
            Spacer(Modifier.height(8.dp))
            Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                listOf("Lịch", "Lời chúc", "Nhắc & báo cáo").forEachIndexed { index, label ->
                    FilterChip(section == index, { section = index }, { Text(label) })
                }
            }
            if (section == 0) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                TimeField("Giờ gửi", time, Modifier.weight(1f)) { time = it }
                OutlinedTextField(lead, { lead = it.filter(Char::isDigit).take(2) }, Modifier.weight(1f).widthIn(min = 0.dp), label = { Text("Lập lịch trước (giờ)") },
                    singleLine = true, keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number))
            }
            Spacer(Modifier.height(6.dp))
            Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState())) {
                listOf("approve" to "Duyệt rồi gửi", "auto" to "Tự gửi", "manual" to "Chỉ nhắc").forEach { (k, l) ->
                    FilterChip(mode == k, { mode = k }, { Text(l) }, Modifier.padding(end = 6.dp))
                }
            }
            OutlinedButton(onClick = { pickGroup = 1 }, Modifier.fillMaxWidth()) {
                Icon(Icons.Outlined.Groups, null, Modifier.size(18.dp)); Spacer(Modifier.width(6.dp))
                Text(if (groupConv.isBlank()) "Gửi riêng · Chọn nhóm" else "Nhóm chúc · $groupTitle", maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            if (groupConv.isNotBlank()) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Text("Gửi thêm tin riêng cho người sinh nhật", fontWeight = FontWeight.SemiBold)
                    Text("Tắt để chỉ đăng nhóm.", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                Switch(sendPrivate, { sendPrivate = it })
            }
                Text("Người ngoài nhóm vẫn được chúc theo tên. Tin riêng cần tìm được tài khoản Zalo.", style = MaterialTheme.typography.bodySmall)
            }
            }
            if (section == 1) {
            val tname = templates.firstOrNull { it.optString("id") == tid }?.optString("name")
            OutlinedButton(onClick = { pick = true }, Modifier.fillMaxWidth()) {
                Icon(Icons.Outlined.Description, null, Modifier.size(18.dp)); Spacer(Modifier.width(6.dp))
                Text(tname?.let { "Mẫu: $it" } ?: "Chọn mẫu định kỳ", maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            if (tid.isNotBlank()) {
                TextButton(onClick = { tid = "" }) { Text("Chuyển sang tự soạn") }
            } else {
            com.leha.zaleha.ui.components.RichFormatBar(bdayEd)
            OutlinedTextField(bdayEd.value, bdayEd::onValueChange, Modifier.fillMaxWidth().heightIn(min = 100.dp), minLines = 3,
                placeholder = { Text("🎂 Chúc mừng sinh nhật {tag}! Chúc {ten} tuổi mới thật nhiều sức khoẻ và niềm vui 🎉") },
                visualTransformation = com.leha.zaleha.ui.components.RichEditorTransformation(bdayEd.spans, MaterialTheme.colorScheme.primary, MaterialTheme.colorScheme.primary))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                OutlinedButton(onClick = { pickBdayImages.launch("image/*") }) {
                    Icon(Icons.Outlined.Image, null, Modifier.size(18.dp)); Spacer(Modifier.width(6.dp))
                    Text(if (groupImages.isEmpty()) "Thêm ảnh chúc (1 hoặc nhiều)" else "Thêm ảnh (${groupImages.size} ảnh)")
                }
                if (groupImages.isNotEmpty()) TextButton(onClick = { groupImages = emptyList() }) { Text("Bỏ hết ảnh") }
            }
            groupImages.forEach { im ->
                Text("🖼 ${im.optString("name")}", style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            Text("Dùng {tag} để nhắc tên, {ten} cho tên thường, {ngay} cho ngày gửi. {tuoi} cần năm sinh.",
                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            }
            if (section == 2) {
            OutlinedButton(onClick = { pickGroup = 3 }, Modifier.fillMaxWidth()) {
                Text("🔔 Nhắc sinh nhật vào: " + remindTitle.ifEmpty { "chưa chọn (nhóm hoặc người)" }, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                listOf("7d,3d,1d" to "7-3-1 ngày", "1d" to "Trước 1 ngày", "1d,3h" to "1 ngày + 3 giờ", "12h,1h" to "12h + 1h").forEach { (v, l) ->
                    FilterChip(remindOffsets == v, { remindOffsets = v }, { Text(l) })
                }
            }
            OutlinedTextField(remindOffsets, { remindOffsets = it }, Modifier.fillMaxWidth(), singleLine = true,
                label = { Text("Mốc nhắc tuỳ chỉnh (d=ngày, h=giờ, m=phút — lặp nhiều mốc)") },
                placeholder = { Text("VD: 7d,3d,1d,12h,3h") })
            OutlinedTextField(remindText, { remindText = it }, Modifier.fillMaxWidth(), minLines = 2,
                label = { Text("Câu nhắc (để trống = mẫu sẵn)") },
                placeholder = { Text("🔔 {con_lai} nữa sinh nhật {danh_sach} ({ngay}) nhé!") })
            Text("Biến câu nhắc: {danh_sach}, {ngay}, {con_lai}, {so_luong}, {gio}. Mỗi mốc nhắc 1 lần cho mỗi ngày sinh nhật.",
                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            OutlinedButton(onClick = { pickGroup = 2 }, Modifier.fillMaxWidth()) {
                Icon(Icons.Outlined.Campaign, null, Modifier.size(18.dp)); Spacer(Modifier.width(6.dp))
                Text(if (reportConv.isBlank()) "Báo cáo sau khi gửi: chưa chọn nhóm" else "Báo cáo sau khi gửi vào: $reportTitle", maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            OutlinedTextField(reportText, { reportText = it }, Modifier.fillMaxWidth(), minLines = 2,
                label = { Text("Câu báo cáo vào nhóm chỉ định (để trống = mẫu sẵn)") },
                placeholder = { Text("🎂 Báo cáo sinh nhật {ngay}: đã chúc {danh_sach}. Chưa gửi: {chua_gui}") })
            Text("Biến: {ngay}, {gio}, {danh_sach}, {chua_gui}, {so_luong}.",
                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            if (section == 1) {
            OutlinedTextField(driveLink, { driveLink = it }, Modifier.fillMaxWidth(),
                label = { Text("Link thư mục Drive thiệp sinh nhật (cả năm)") },
                placeholder = { Text("https://drive.google.com/drive/folders/…") }, singleLine = true)
            Text("Tên thiệp theo mẫu 20.12 - Nguyễn An.png. Cần quyền xem qua liên kết.",
                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            OutlinedButton(onClick = {
                scope.launch {
                    runCatching {
                        Core.obj("crm.bday_drive_scan", jo("acc" to acc, "link" to driveLink))
                    }.onSuccess { vm.toast("Đã nhập ${it.optInt("files")} thiệp. Bấm Lưu để dùng thư mục này.") }
                        .onFailure { vm.toast(it.message ?: "Lỗi") }
                }
            }, Modifier.fillMaxWidth()) { Text("☁️ Quét và nhập thiệp Drive") }
            }
            Button(onClick = {
                scope.launch {
                    runCatching {
                        saveBirthday()
                    }.onSuccess { vm.toast("Đã lưu cài đặt sinh nhật"); open = false; onSaved(it) }.onFailure { vm.toast(msg(it)) }
                }
            }, Modifier.fillMaxWidth()) { Text("Lưu") }
            FilledTonalButton(enabled = !sendingToday, onClick = {
                sendingToday = true
                scope.launch {
                    runCatching {
                        val saved = saveBirthday()
                        val result = Core.obj("crm.bday_now", jo("acc" to acc))
                        onSaved(saved)
                        open = false
                        result.optInt("count")
                    }.onSuccess { vm.toast("Đã xếp gửi cho $it người. Xem báo cáo hôm nay.") }.onFailure { vm.toast(msg(it)) }
                }.invokeOnCompletion { sendingToday = false }
            }, modifier = Modifier.fillMaxWidth()) { Text(if (sendingToday) "Đang xử lý…" else "Gửi ngay cho sinh nhật hôm nay") }
        }
    }
    if (pick) TemplatePickerSheet(acc, onDismiss = { pick = false }) { t -> tid = t.optString("id"); pick = false }
    if (pickGroup != 0) {
        ModalBottomSheet(onDismissRequest = { pickGroup = 0 }, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
            Text(when (pickGroup) { 1 -> "Nhóm nhận lời chúc"; 3 -> "Nơi nhận nhắc lịch"; else -> "Nhóm nhận báo cáo" }, fontWeight = FontWeight.Bold, modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp))
            LazyColumn(Modifier.fillMaxHeight(0.92f)) {
                item {
                    Row(Modifier.fillMaxWidth().clickable {
                        when (pickGroup) { 1 -> { groupConv = ""; groupTitle = "" }; 3 -> { remindConv = ""; remindTitle = "" }; else -> { reportConv = ""; reportTitle = "" } }
                        pickGroup = 0
                    }.padding(horizontal = 16.dp, vertical = 12.dp)) { Text("Không chọn", color = MaterialTheme.colorScheme.error) }
                }
                val choices = if (pickGroup == 3) groups + friends else groups
                items(choices.size) { i ->
                    val g = choices[i]
                    Row(Modifier.fillMaxWidth().clickable {
                        if (pickGroup == 1) { groupConv = g.optString("id"); groupTitle = g.optString("title") }
                        else if (pickGroup == 3) { remindConv = g.optString("id"); remindTitle = g.optString("title") }
                        else { reportConv = g.optString("id"); reportTitle = g.optString("title") }
                        pickGroup = 0
                    }.padding(horizontal = 16.dp, vertical = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                        Avatar(g.optString("title"), g.optString("id"), 36.dp, group = g.optString("id").startsWith("g_"), acc = acc)
                        Spacer(Modifier.width(10.dp))
                        Text(g.optString("title"), maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                }
            }
            Spacer(Modifier.height(16.dp))
        }
    }
}

@Composable
private fun BatchCard(vm: AppVM, acc: String, b: JSONObject, onChanged: () -> Unit) {
    val scope = rememberCoroutineScope()
    val status = b.optString("status")
    val items = b.optJSONArray("items")?.map { it } ?: emptyList()
    val editable = status in setOf("pending", "manual", "expired", "cancelled")
    val include = remember(b.toString()) { mutableStateMapOf<String, Boolean>().apply { items.forEach { put(it.optString("key"), it.optBoolean("include")) } } }
    var busy by remember { mutableStateOf(false) }
    CardBox {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text("🎂 ${b.optString("date")} · ${items.size} người", fontWeight = FontWeight.SemiBold, modifier = Modifier.weight(1f))
            val (bg, fg) = when (status) {
                "pending" -> Color(0xFFFFF3CD) to Color(0xFF6B4E00)
                "approved", "queued" -> Color(0xFFE3F6EA) to Color(0xFF1B6B3A)
                else -> MaterialTheme.colorScheme.surface to MaterialTheme.colorScheme.onSurfaceVariant
            }
            Pill(BATCH_LABEL[status] ?: status, bg, fg)
        }
        Text("Giờ gửi: " + Fmt.full(b.optLong("sendAt")), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        b.optString("result").takeIf { it.isNotBlank() }?.let { Text(it, style = MaterialTheme.typography.bodySmall) }
        items.forEach { i ->
            val k = i.optString("key")
            val hasConv = !i.isNull("conv")
            Row(verticalAlignment = Alignment.CenterVertically) {
                Checkbox(include[k] == true, { include[k] = it }, enabled = editable)
                Text(i.optString("name"), Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
                when {
                    !hasConv -> Pill(i.optString("reason").ifEmpty { "Chưa khớp Zalo" }, MaterialTheme.colorScheme.surface, MaterialTheme.colorScheme.onSurfaceVariant)
                    i.optInt("sent", -9) == 1 -> Pill("Đã gửi", Color(0xFFE3F6EA), Color(0xFF1B6B3A))
                    i.optInt("sent", -9) == -1 -> Pill("Lỗi", MaterialTheme.colorScheme.errorContainer, MaterialTheme.colorScheme.onErrorContainer)
                    i.optInt("sent", -9) == 2 -> Pill("Bỏ qua", MaterialTheme.colorScheme.surface, MaterialTheme.colorScheme.onSurfaceVariant)
                    i.optInt("sent", -9) == 0 -> Pill("Đang chờ", MaterialTheme.colorScheme.surface, MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
            i.optString("error").takeIf { it.isNotEmpty() && it != "null" && i.optInt("sent", -9) == -1 }?.let {
                Text(it, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.error, modifier = Modifier.padding(start = 48.dp))
            }
        }
        if (editable) Row(Modifier.padding(top = 6.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            if (status == "pending") OutlinedButton(enabled = !busy, onClick = {
                scope.launch { busy = true; runCatching { Core.call("crm.bday_cancel", jo("acc" to acc, "day" to b.optString("day"))) }; busy = false; onChanged() }
            }, modifier = Modifier.weight(1f)) { Text("Không gửi") }
            Button(enabled = !busy && include.values.any { it }, onClick = {
                scope.launch {
                    busy = true
                    runCatching { Core.call("crm.bday_approve", jo("acc" to acc, "day" to b.optString("day"), "include" to include.filterValues { it }.keys.toList())) }
                        .onSuccess { vm.toast("Đã duyệt gửi chúc ${include.values.count { it }} người") }.onFailure { vm.toast(msg(it)) }
                    busy = false; onChanged()
                }
            }, modifier = Modifier.weight(1f)) { Text("Duyệt (${include.values.count { it }})") }
        }
    }
}

// ---------------------------------------------------------------- relay ("Trực nick")

@Composable
internal fun RelayTab(vm: AppVM, acc: String) {
    val scope = rememberCoroutineScope()
    var cfg by remember { mutableStateOf<JSONObject?>(null) }
    var filter by rememberSaveable { mutableStateOf("unanswered") }
    var inbox by remember { mutableStateOf<List<JSONObject>?>(null) }
    suspend fun load() {
        if (cfg == null) cfg = runCatching { Core.obj("crm.relay_cfg", jo("acc" to acc)) }.getOrNull()
        inbox = runCatching { Core.arr("crm.relay_inbox", jo("acc" to acc, "filter" to filter)).map { it } }.getOrDefault(emptyList())
    }
    CrmRefresh(acc, filter) { load() }
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 32.dp)) {
        item { cfg?.let { RelayConfigCard(vm, acc, it) { n -> cfg = n } } }
        item {
            Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 6.dp)) {
                FilterChip(filter == "unanswered", { filter = "unanswered" }, { Text("Chưa phản hồi") }, Modifier.padding(end = 6.dp))
                FilterChip(filter == "all", { filter = "all" }, { Text("Tất cả") })
            }
        }
        val l = inbox
        when {
            l == null -> item { SkeletonList(4) }
            l.isEmpty() -> item {
                EmptyState(Icons.Outlined.MarkChatRead, if (filter == "unanswered") "Không còn ai chờ phản hồi" else "Chưa có tin nào được trực",
                    "Bật Trực nick để mọi tin nhắn đến được chuyển vào nhóm chung")
            }
            else -> items(l, key = { it.optString("conv") }) { r ->
                Row(
                    Modifier.fillMaxWidth().pressable(onClick = {
                        vm.openChat(acc, r.optString("conv"), r.optString("title").ifEmpty { r.optString("sender") })
                    }).padding(horizontal = 16.dp, vertical = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Avatar(r.optString("title").ifEmpty { r.optString("sender") }, r.optString("conv"), 42.dp, group = r.optString("conv").startsWith("g"))
                    Spacer(Modifier.width(12.dp))
                    Column(Modifier.weight(1f)) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Text(r.optString("title").ifEmpty { r.optString("sender") }, Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis, fontWeight = FontWeight.SemiBold)
                            Text(Fmt.full(r.optLong("lastTs")), style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant, softWrap = false)
                        }
                        Text(r.optString("preview"), style = MaterialTheme.typography.bodySmall, maxLines = 2, overflow = TextOverflow.Ellipsis)
                        Row(Modifier.padding(top = 2.dp), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                            if (r.optBoolean("answered")) Pill("Đã phản hồi " + Fmt.time(r.optLong("answeredAt")), Color(0xFFE3F6EA), Color(0xFF1B6B3A))
                            else Pill("Chưa phản hồi · ${r.optInt("count")} tin", Color(0xFFFFF3CD), Color(0xFF6B4E00))
                            if (r.optBoolean("forwarded")) Pill("Đã chuyển nhóm", MaterialTheme.colorScheme.surfaceVariant, MaterialTheme.colorScheme.onSurfaceVariant)
                            if (r.optBoolean("autoReplied")) Pill("Đã chào tự động", MaterialTheme.colorScheme.surfaceVariant, MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun RelayConfigCard(vm: AppVM, acc: String, cfg: JSONObject, onSaved: (JSONObject) -> Unit) {
    val scope = rememberCoroutineScope()
    var enabled by remember(cfg) { mutableStateOf(cfg.optBoolean("enabled")) }
    var group by remember(cfg) { mutableStateOf(cfg.optString("groupConv")) }
    var groupName by remember(cfg) { mutableStateOf(cfg.optString("groupName")) }
    var fwdGroups by remember(cfg) { mutableStateOf(cfg.optBoolean("forwardGroups")) }
    var mode by remember(cfg) { mutableStateOf(cfg.optString("autoReply", "off")) }
    var greeting by remember(cfg) { mutableStateOf(cfg.optString("greeting")) }
    var start by remember(cfg) { mutableStateOf(cfg.optString("workStart", "08:00")) }
    var end by remember(cfg) { mutableStateOf(cfg.optString("workEnd", "17:30")) }
    var cooldown by remember(cfg) { mutableStateOf(cfg.optInt("cooldownHours", 12).toString()) }
    val days = remember(cfg) { mutableStateListOf<Int>().apply { cfg.optJSONArray("workDays")?.let { a -> (0 until a.length()).forEach { add(a.optInt(it)) } } } }
    var pick by remember { mutableStateOf(false) }
    var open by rememberSaveable { mutableStateOf(!cfg.optBoolean("enabled")) }
    CardBox {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f).pressable(onClick = { open = !open })) {
                Text("Trực nick — chuyển tin về nhóm chung", fontWeight = FontWeight.SemiBold)
                Text(
                    if (!enabled) "Đang tắt" else "Chuyển về: ${groupName.ifEmpty { "chưa chọn nhóm" }}" + when (mode) {
                        "offhours" -> " · chào mẫu ngoài giờ"; "always" -> " · luôn chào mẫu"; else -> " · không tự trả lời"
                    },
                    style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            Switch(enabled, { enabled = it; open = true })
        }
        if (open) {
            Spacer(Modifier.height(8.dp))
            OutlinedButton(onClick = { pick = true }, Modifier.fillMaxWidth()) {
                Icon(Icons.Outlined.Groups, null, Modifier.size(18.dp)); Spacer(Modifier.width(6.dp))
                Text(if (group.isEmpty()) "Chọn nhóm chung nhận tin" else "Nhóm chung: $groupName", maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            Text("Mỗi tin đến (người gửi, giờ, nội dung) được gửi vào nhóm này. Bạn đọc ở nhóm và chỉ đạo; trợ lý trả lời hội viên trong hội thoại gốc.",
                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            SwitchRow(null, "Chuyển cả tin trong nhóm Zalo", null, fwdGroups) { fwdGroups = it }
            Text("Tự trả lời (chỉ câu chào mẫu đã duyệt, không tự soạn)", style = MaterialTheme.typography.labelMedium)
            Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState())) {
                listOf("off" to "Tắt", "offhours" to "Ngoài giờ làm việc", "always" to "Luôn luôn").forEach { (k, l) ->
                    FilterChip(mode == k, { mode = k }, { Text(l) }, Modifier.padding(end = 6.dp))
                }
            }
            if (mode != "off") {
                OutlinedTextField(greeting, { greeting = it.take(500) }, Modifier.fillMaxWidth(), label = { Text("Câu chào mẫu") }, minLines = 2, maxLines = 4)
                Spacer(Modifier.height(6.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    TimeField("Bắt đầu làm", start, Modifier.weight(1f)) { start = it }
                    TimeField("Hết giờ làm", end, Modifier.weight(1f)) { end = it }
                }
                Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(top = 4.dp)) {
                    WEEK.forEach { (n, l) -> FilterChip(n in days, { if (n in days) days.remove(n) else days.add(n) }, { Text(l) }, Modifier.padding(end = 4.dp)) }
                }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                    OutlinedTextField(cooldown, { cooldown = it.filter(Char::isDigit).take(3) }, Modifier.weight(1f).widthIn(min = 0.dp),
                        label = { Text("Chào lại sau (giờ)") }, singleLine = true, keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number))
                    Text("Mỗi hội viên chỉ nhận câu chào 1 lần trong khoảng này.", Modifier.weight(1f), style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
            Spacer(Modifier.height(6.dp))
            Button(onClick = {
                scope.launch {
                    runCatching {
                        Core.obj("crm.relay_cfg_save", jo("acc" to acc, "enabled" to enabled, "groupConv" to group, "forwardGroups" to fwdGroups, "autoReply" to mode,
                            "greeting" to greeting, "workStart" to start, "workEnd" to end, "workDays" to days.sorted(), "cooldownHours" to (cooldown.toIntOrNull() ?: 12)))
                    }.onSuccess { vm.toast(if (it.optBoolean("enabled")) "Đã bật trực nick" else "Đã lưu"); open = false; onSaved(it) }.onFailure { vm.toast(msg(it)) }
                }
            }, Modifier.fillMaxWidth()) { Text("Lưu") }
        }
    }
    if (pick) ConvPickerSheet(acc, "Chọn nhóm chung", { pick = false }) { id, t -> group = id; groupName = t; pick = false }
}

// ---------------------------------------------------------------- log + reports

@Composable
internal fun LogTab(vm: AppVM, acc: String) {
    val scope = rememberCoroutineScope()
    var data by remember { mutableStateOf<JSONObject?>(null) }
    var reports by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    var interval by rememberSaveable { mutableStateOf("") }
    var cap by rememberSaveable { mutableStateOf("") }
    var rep by remember { mutableStateOf<JSONObject?>(null) }
    var pick by remember { mutableStateOf(false) }
    var showReports by rememberSaveable { mutableStateOf(false) }
    suspend fun load() {
        data = runCatching { Core.obj("crm.log", jo("acc" to acc, "limit" to 300)) }.getOrNull()
        reports = runCatching { Core.arr("crm.report_log", jo("acc" to acc)).map { it } }.getOrDefault(emptyList())
    }
    CrmRefresh(acc) { load() }
    LaunchedEffect(acc) {
        runCatching { Core.obj("crm.settings", jo("acc" to acc)) }.onSuccess {
            interval = it.optInt("intervalSec").toString(); cap = it.optInt("dailyCap").toString()
        }
        rep = runCatching { Core.obj("crm.report_cfg", jo("acc" to acc)) }.getOrNull()
    }
    fun saveReport(r: JSONObject) = scope.launch {
        runCatching { Core.obj("crm.report_cfg_save", jo("acc" to acc, "conv" to r.optString("conv"), "notify" to r.optBoolean("notify", true))) }
            .onSuccess { rep = it; vm.toast("Đã lưu nơi nhận báo cáo") }.onFailure { vm.toast(msg(it)) }
    }
    val items = data?.optJSONArray("items")?.map { it } ?: emptyList()
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 24.dp)) {
        item {
            CardBox {
                Text("Báo cáo tin tự động", fontWeight = FontWeight.SemiBold)
                Text("Mọi tin gửi tự động (lịch, sinh nhật, chào mẫu) đều được báo lại.", style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant)
                val r = rep ?: JSONObject()
                SettingRow(Icons.Outlined.Groups, "Gửi báo cáo vào nhóm", r.optString("convName").ifEmpty { "Chưa chọn — chỉ báo trên điện thoại" }, onClick = { pick = true },
                    trailing = if (r.optString("conv").isNotEmpty()) { { TextButton(onClick = { saveReport(JSONObject(r.toString()).put("conv", "")) }) { Text("Bỏ") } } } else null)
                SwitchRow(Icons.Outlined.Notifications, "Thông báo trên điện thoại", null, r.optBoolean("notify", true)) { on -> saveReport(JSONObject(r.toString()).put("notify", on)) }
            }
        }
        item {
            CardBox {
                Text("Giới hạn gửi (chống bị Zalo khoá)", fontWeight = FontWeight.SemiBold)
                Spacer(Modifier.height(6.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                    OutlinedTextField(interval, { interval = it.filter(Char::isDigit).take(4) }, Modifier.weight(1f).widthIn(min = 0.dp),
                        label = { Text("Cách nhau (giây)") }, singleLine = true, keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number))
                    OutlinedTextField(cap, { cap = it.filter(Char::isDigit).take(4) }, Modifier.weight(1f).widthIn(min = 0.dp),
                        label = { Text("Tối đa tin/ngày") }, singleLine = true, keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number))
                }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Button(onClick = {
                        scope.launch {
                            runCatching { Core.obj("crm.settings", jo("acc" to acc, "intervalSec" to (interval.toIntOrNull() ?: 0), "dailyCap" to (cap.toIntOrNull() ?: 0))) }
                                .onSuccess { vm.toast("Đã lưu giới hạn gửi") }.onFailure { vm.toast(msg(it)) }
                        }
                    }) { Text("Lưu") }
                    Spacer(Modifier.weight(1f))
                    val pending = data?.optInt("pending") ?: 0
                    if (pending > 0) TextButton(onClick = { scope.launch { runCatching { Core.call("crm.queue_clear", jo("acc" to acc)) }; load() } }) { Text("Huỷ $pending tin chờ") }
                }
            }
        }
        item {
            Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 6.dp)) {
                FilterChip(!showReports, { showReports = false }, { Text("Tin đã gửi") }, Modifier.padding(end = 6.dp))
                FilterChip(showReports, { showReports = true }, { Text("Báo cáo (${reports.size})") })
            }
        }
        if (showReports) {
            if (reports.isEmpty()) item { EmptyState(Icons.Outlined.Summarize, "Chưa có báo cáo") }
            items(reports) { r ->
                Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp)) {
                    Text(Fmt.full(r.optLong("ts")), style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    Text(r.optString("text"), style = MaterialTheme.typography.bodyMedium)
                }
            }
        } else {
            if (items.isEmpty()) item { EmptyState(Icons.Outlined.History, "Chưa gửi tin tự động nào") }
            items(items, key = { it.optLong("id") }) { x ->
                val st = x.optInt("status")
                Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                    Icon(
                        when (st) { 1 -> Icons.Filled.CheckCircle; -1 -> Icons.Filled.Error; 2 -> Icons.Outlined.Block; else -> Icons.Outlined.HourglassTop },
                        null,
                        tint = when (st) { 1 -> GREEN; -1 -> MaterialTheme.colorScheme.error; else -> MaterialTheme.colorScheme.onSurfaceVariant },
                    )
                    Spacer(Modifier.width(12.dp))
                    Column(Modifier.weight(1f)) {
                        Text(x.optString("name").ifEmpty { x.optString("conv") }, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        val jobName = x.optString("jobName").ifEmpty { "Gửi thủ công" }
                        val tpl = x.optString("template").takeIf { it.isNotEmpty() }?.let { " · mẫu \"$it\"" } ?: ""
                        val at = if (x.isNull("sentAt")) "chờ gửi" else Fmt.full(x.optLong("sentAt"))
                        val err = if (st == -1 || st == 2) " · " + x.optString("error") else ""
                        Text("$jobName$tpl · $at$err", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                            maxLines = 2, overflow = TextOverflow.Ellipsis)
                    }
                }
            }
        }
    }
    if (pick) ConvPickerSheet(acc, "Nhóm nhận báo cáo", { pick = false }) { id, _ ->
        pick = false
        saveReport(JSONObject((rep ?: JSONObject()).toString()).put("conv", id))
    }
}
