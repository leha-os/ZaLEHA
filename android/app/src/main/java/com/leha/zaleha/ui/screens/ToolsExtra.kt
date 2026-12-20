@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package com.leha.zaleha.ui.screens

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.leha.zaleha.core.Core
import com.leha.zaleha.core.jo
import com.leha.zaleha.core.map
import com.leha.zaleha.ui.AppVM
import com.leha.zaleha.ui.components.*
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

private fun errMsg(e: Throwable) = e.message ?: "Lỗi không xác định"

private suspend fun copyToCache(ctx: android.content.Context, uri: android.net.Uri): Pair<String, String>? =
    withContext(Dispatchers.IO) {
        runCatching {
            var name = "file.xlsx"
            ctx.contentResolver.query(uri, arrayOf(android.provider.OpenableColumns.DISPLAY_NAME), null, null, null)
                ?.use { c -> if (c.moveToFirst()) name = c.getString(0) ?: name }
            val f = java.io.File(ctx.cacheDir, "imp_" + System.nanoTime() + "_" + name.replace(Regex("[^\\w.\\-]"), "_"))
            ctx.contentResolver.openInputStream(uri)?.use { i -> f.outputStream().use { o -> i.copyTo(o) } }
            f.absolutePath to name
        }.getOrNull()
    }

/** Sinh nhật nhập tay / Excel: người trong nhóm chưa kết bạn vẫn chúc + tag được. */
@Composable
internal fun ManualBdayCard(vm: AppVM, acc: String, groupConv: String, onChanged: () -> Unit) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    var list by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    var paste by remember { mutableStateOf("") }
    var show by remember { mutableStateOf(false) }
    var editM by remember { mutableStateOf<JSONObject?>(null) }
    var q by remember { mutableStateOf("") }
    suspend fun load() { list = runCatching { Core.arr("crm.bday_manual", jo("acc" to acc)).map { it } }.getOrDefault(emptyList()) }
    LaunchedEffect(acc) { load() }
    val pickFile = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) scope.launch {
            val (path, name) = copyToCache(ctx, uri) ?: run { vm.toast("Không đọc được file"); return@launch }
            runCatching { Core.obj("crm.bday_manual_import", jo("acc" to acc, "path" to path, "name" to name, "groupConv" to groupConv)) }
                .onSuccess { vm.toast("Đã nhập ${it.optInt("added")} người · khớp Zalo ${it.optInt("matched")}"); load(); onChanged() }
                .onFailure { vm.toast(errMsg(it)) }
        }
    }
    Card(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 6.dp)) {
        Column(Modifier.padding(16.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Text("Danh sách sinh nhật", fontWeight = FontWeight.SemiBold)
                    Text("${list.size} người, khớp Zalo ${list.count { it.optString("uid").isNotEmpty() }}.",
                        style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                TextButton(onClick = { show = !show }) { Text(if (show) "Thu gọn" else "Mở") }
            }
            if (show) {
                Spacer(Modifier.height(8.dp))
                OutlinedTextField(paste, { paste = it }, Modifier.fillMaxWidth(), minLines = 3,
                    label = { Text("Tên | dd/mm | SĐT (nếu có)") },
                    placeholder = { Text("Nguyễn Văn A | 15/03\nTrần Thị B | 02/11") })
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Button(onClick = {
                        val rows = JSONArray()
                        paste.lines().map { it.trim() }.filter { it.isNotEmpty() }.forEach { line ->
                            val p = line.split("|", ",", "\t").map { it.trim() }
                            if (p.size >= 2) rows.put(jo("name" to p[0], "birthday" to p[1], "phone" to p.getOrNull(2).orEmpty()))
                        }
                        if (rows.length() == 0) { vm.toast("Chưa có dòng hợp lệ"); return@Button }
                        scope.launch {
                            runCatching { Core.obj("crm.bday_manual_save", jo("acc" to acc, "rows" to rows, "groupConv" to groupConv)) }
                                .onSuccess { vm.toast("Đã thêm ${it.optInt("added")} · khớp Zalo ${it.optInt("matched")}"); paste = ""; load(); onChanged() }
                                .onFailure { vm.toast(errMsg(it)) }
                        }
                    }) { Text("Thêm tất cả") }
                    OutlinedButton(onClick = { pickFile.launch(arrayOf("*/*")) }) {
                        Icon(Icons.Outlined.UploadFile, null); Spacer(Modifier.width(6.dp)); Text("Nhập Excel/CSV")
                    }
                }
                OutlinedButton(onClick = {
                    scope.launch {
                        runCatching { Core.obj("crm.bday_manual_rematch", jo("acc" to acc)) }
                            .onSuccess { vm.toast("Đã quét khớp ${it.optInt("matched")}/${it.optInt("total")} người"); load(); onChanged() }
                            .onFailure { vm.toast(errMsg(it)) }
                    }
                }) { Icon(Icons.Outlined.PersonSearch, null); Spacer(Modifier.width(6.dp)); Text("Tìm Zalo theo nhóm và SĐT") }
                Text("File Excel: cột Tên | Ngày sinh | SĐT. Chưa khớp vẫn đăng chúc trong nhóm theo tên, khớp rồi thì tag được.",
                    style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                OutlinedTextField(q, { q = it }, Modifier.fillMaxWidth(),
                    label = { Text("Tìm trong ${list.size} người") }, singleLine = true)
                list.filter { q.isBlank() || it.optString("name").contains(q, true) || it.optString("birthday").contains(q) }
                    .sortedBy { it.optString("birthday").takeLast(2) + it.optString("birthday").take(2) }
                    .forEach { m ->
                    Row(Modifier.fillMaxWidth().padding(vertical = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                        Column(Modifier.weight(1f)) {
                            Text(m.optString("name"), maxLines = 1, overflow = TextOverflow.Ellipsis)
                            Text(m.optString("birthday") + if (m.optString("uid").isEmpty()) " · chưa khớp (vẫn chúc theo tên)" else " · đã khớp Zalo",
                                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                        IconButton(onClick = { editM = m }) { Icon(Icons.Outlined.Edit, "Sửa") }
                        IconButton(onClick = {
                            scope.launch { runCatching { Core.call("crm.bday_manual_delete", jo("acc" to acc, "id" to m.optString("id"))) }; load(); onChanged() }
                        }) { Icon(Icons.Outlined.Delete, "Xoá") }
                    }
                }
            }
        }
    }
    editM?.let { m ->
        var name by remember(m) { mutableStateOf(m.optString("name")) }
        var bday by remember(m) { mutableStateOf(m.optString("birthday")) }
        var phone by remember(m) { mutableStateOf(m.optString("phone")) }
        ModalBottomSheet(onDismissRequest = { editM = null }, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
            Column(Modifier.padding(horizontal = 20.dp)) {
                Text("Sửa lịch sinh nhật", fontWeight = FontWeight.SemiBold)
                OutlinedTextField(name, { name = it }, Modifier.fillMaxWidth(), label = { Text("Tên") }, singleLine = true)
                OutlinedTextField(bday, { bday = it }, Modifier.fillMaxWidth(), label = { Text("Ngày sinh dd/mm (không lấy năm)") }, singleLine = true)
                OutlinedTextField(phone, { phone = it }, Modifier.fillMaxWidth(), label = { Text("SĐT (nếu biết)") }, singleLine = true)
                Button(onClick = {
                    scope.launch {
                        runCatching { Core.call("crm.bday_manual_update", jo("acc" to acc, "id" to m.optString("id"), "name" to name, "birthday" to bday, "phone" to phone)) }
                            .onSuccess { vm.toast("Đã cập nhật"); editM = null; load(); onChanged() }.onFailure { vm.toast(errMsg(it)) }
                    }
                }, Modifier.fillMaxWidth()) { Text("Lưu") }
                Spacer(Modifier.height(32.dp))
            }
        }
    }
}

/** Tự động đồng ý kết bạn, tuỳ chỉnh theo nhóm / số đã biết / tất cả. */
@Composable
internal fun FriendAutoTab(vm: AppVM, acc: String) {
    val scope = rememberCoroutineScope()
    var cfg by remember { mutableStateOf<JSONObject?>(null) }
    var pending by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    var pickGroup by remember { mutableStateOf(false) }
    suspend fun load() {
        cfg = runCatching { Core.obj("crm.friend_cfg", jo("acc" to acc)) }.getOrNull()
        pending = runCatching { Core.arr("crm.friend_requests", jo("acc" to acc)).map { it } }.getOrDefault(emptyList())
    }
    LaunchedEffect(acc) { load() }
    fun save(patch: JSONObject) {
        val c = cfg ?: return
        patch.keys().forEach { k -> c.put(k, patch.get(k)) }
        cfg = JSONObject(c.toString())
        scope.launch { runCatching { Core.obj("crm.friend_cfg_save", jo("acc" to acc).apply { patch.keys().forEach { k -> put(k, patch.get(k)) } }) }
            .onFailure { vm.toast(errMsg(it)) } }
    }
    val c = cfg
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 32.dp)) {
        item {
            Text("Có lời mời kết bạn tới, app tự xác nhận theo điều kiện bạn bật. Kiểm tra mỗi 5 phút.",
                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(horizontal = 20.dp, vertical = 10.dp))
        }
        if (c != null) {
            item { SwitchRow(Icons.Outlined.HowToReg, "Tự động đồng ý kết bạn", "Bật/tắt toàn bộ", c.optBoolean("enabled")) { save(jo("enabled" to it)) } }
            item { SwitchRow(Icons.Outlined.Groups, "Bạn cùng nhóm", "Người đó có trong nhóm bạn chọn (chưa chọn = mọi nhóm)", c.optBoolean("sameGroup")) { save(jo("sameGroup" to it)) } }
            item {
                val groups = c.optJSONArray("groups")?.let { a -> List(a.length()) { a.getJSONObject(it) } } ?: emptyList()
                Column(Modifier.padding(horizontal = 20.dp)) {
                    groups.forEach { g ->
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Text(g.optString("title"), Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
                            IconButton(onClick = {
                                save(jo("groups" to JSONArray(groups.filter { it.optString("id") != g.optString("id") })))
                            }) { Icon(Icons.Outlined.Delete, "Bỏ nhóm") }
                        }
                    }
                    OutlinedButton(onClick = { pickGroup = true }) { Icon(Icons.Outlined.Add, null); Spacer(Modifier.width(6.dp)); Text("Thêm nhóm được tự xác nhận") }
                }
            }
            item { SwitchRow(Icons.Outlined.Phone, "Số điện thoại đã biết trước", "Số đó đã có trong danh bạ/hội viên của bạn", c.optBoolean("knownPhone")) { save(jo("knownPhone" to it)) } }
            item { SwitchRow(Icons.Outlined.Cake, "Người trong lịch sinh nhật", "Đã khớp Zalo hoặc trùng SĐT trong lịch sinh nhật", c.optBoolean("inBirthday")) { save(jo("inBirthday" to it)) } }
            item { SwitchRow(Icons.Outlined.People, "Tất cả mọi người", "Ai gửi lời mời cũng tự đồng ý", c.optBoolean("all")) { save(jo("all" to it)) } }
            item {
                Button(onClick = {
                    scope.launch {
                        runCatching { Core.obj("crm.friend_run", jo("acc" to acc)) }
                            .onSuccess { vm.toast("Đang chờ ${it.optInt("pending")} · đã đồng ý ${it.optJSONArray("accepted")?.length() ?: 0}"); load() }
                            .onFailure { vm.toast(errMsg(it)) }
                    }
                }, Modifier.fillMaxWidth().padding(horizontal = 20.dp)) { Text("Quét & đồng ý ngay") }
            }
            item { SectionTitle("Lời mời đang chờ (${pending.size})") }
            items(pending, key = { it.optString("uid") }) { r ->
                Row(Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text(r.optString("name"), fontWeight = FontWeight.SemiBold)
                        Text(listOf(r.optString("phone"), r.optString("msg")).filter { it.isNotEmpty() }.joinToString(" · "),
                            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
            }
            val log = c.optJSONArray("log")?.let { a -> List(a.length()) { a.getJSONObject(it) } } ?: emptyList()
            if (log.isNotEmpty()) {
                item { SectionTitle("Đã tự đồng ý gần đây") }
                items(log.reversed().take(20), key = { it.optString("uid") + it.optLong("at") }) { r ->
                    Text("🤝 ${r.optString("name")} · ${r.optString("why")}",
                        Modifier.padding(horizontal = 20.dp, vertical = 3.dp), style = MaterialTheme.typography.bodySmall)
                }
            }
        }
    }
    if (pickGroup) ConvPickerSheet(acc, "Chọn nhóm", { pickGroup = false }) { id, title ->
        val groups = cfg?.optJSONArray("groups")?.let { a -> List(a.length()) { a.getJSONObject(it) } } ?: emptyList()
        if (id.startsWith("g_")) save(jo("groups" to JSONArray(groups + jo("id" to id, "title" to title))))
        else vm.toast("Hãy chọn một nhóm")
        pickGroup = false
    }
}

/** Lịch cá nhân: set 1 lần nhiều việc cả năm, nhắc 1 ngày + 3 giờ, gửi nhóm/người kèm tag. */
@Composable
internal fun CalendarTab(vm: AppVM, acc: String) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    var list by remember { mutableStateOf<List<JSONObject>?>(null) }
    var edit by remember { mutableStateOf<JSONObject?>(null) }
    var bulk by remember { mutableStateOf(false) }
    suspend fun load() { list = runCatching { Core.arr("crm.cal_list", jo("acc" to acc)).map { it } }.getOrDefault(emptyList()) }
    LaunchedEffect(acc) { load() }
    val pickFile = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) scope.launch {
            val (path, name) = copyToCache(ctx, uri) ?: run { vm.toast("Không đọc được file"); return@launch }
            runCatching { Core.obj("crm.cal_import", jo("acc" to acc, "path" to path, "name" to name, "remind" to "1d,3h")) }
                .onSuccess { vm.toast("Đã nhập ${it.optInt("added")} việc"); load() }
                .onFailure { vm.toast(errMsg(it)) }
        }
    }
    Box(Modifier.fillMaxSize()) {
        LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 110.dp)) {
            item {
                Text("Việc riêng của bạn: set 1 lần cho cả năm, nhắc trước 1 ngày + 3 giờ, tới giờ tự gửi vào nhóm/người chỉ định kèm tag, tin định dạng màu/đậm/nghiêng + nhiều ảnh.",
                    style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(horizontal = 20.dp, vertical = 10.dp))
                Row(Modifier.padding(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedButton(onClick = { bulk = true }) { Icon(Icons.Outlined.PlaylistAdd, null); Spacer(Modifier.width(6.dp)); Text("Thêm nhiều dòng") }
                    OutlinedButton(onClick = { pickFile.launch(arrayOf("*/*")) }) { Icon(Icons.Outlined.UploadFile, null); Spacer(Modifier.width(6.dp)); Text("Nhập Excel") }
                }
            }
            val l = list
            when {
                l == null -> item { SkeletonList(4) }
                l.isEmpty() -> item { EmptyState(Icons.Outlined.CalendarMonth, "Chưa có việc nào", "Bấm + để thêm, hoặc nhập Excel cả năm một lần") }
                else -> items(l, key = { it.optString("id") }) { ev ->
                    Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                        Icon(Icons.Outlined.Event, null, tint = MaterialTheme.colorScheme.primary)
                        Spacer(Modifier.width(12.dp))
                        Column(Modifier.weight(1f)) {
                            Text(ev.optString("title"), fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            val rep = when (ev.optString("repeat")) { "monthly" -> " · hằng tháng"; "yearly" -> " · hằng năm"; else -> "" }
                            Text("${ev.optString("date")} ${ev.optString("time")}$rep · nhắc ${ev.optString("remind")}" +
                                if (ev.optString("convTitle").isNotEmpty()) " · → ${ev.optString("convTitle")}" else " · chưa chọn nơi gửi",
                                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                                maxLines = 2, overflow = TextOverflow.Ellipsis)
                        }
                        FilledTonalButton(onClick = {
                            scope.launch {
                                runCatching { Core.call("crm.cal_send_now", jo("acc" to acc, "id" to ev.optString("id"))) }
                                    .onSuccess { vm.toast("Đã gửi ngay") }.onFailure { vm.toast(errMsg(it)) }
                            }
                        }) { Text("Gửi ngay") }
                        IconButton(onClick = { edit = ev }) { Icon(Icons.Outlined.Edit, "Sửa") }
                        IconButton(onClick = {
                            scope.launch { runCatching { Core.call("crm.cal_delete", jo("acc" to acc, "id" to ev.optString("id"))) }; load() }
                        }) { Icon(Icons.Outlined.Delete, "Xoá") }
                    }
                }
            }
        }
        ExtendedFloatingActionButton(
            onClick = { edit = JSONObject() }, icon = { Icon(Icons.Filled.Add, null) }, text = { Text("Việc mới") },
            modifier = Modifier.align(Alignment.BottomEnd).padding(16.dp),
            containerColor = MaterialTheme.colorScheme.primary, contentColor = MaterialTheme.colorScheme.onPrimary,
        )
    }
    edit?.let { ev -> CalendarEditSheet(vm, acc, ev, onDismiss = { edit = null }) { edit = null; scope.launch { load() } } }
    if (bulk) {
        var paste by remember { mutableStateOf("") }
        ModalBottomSheet(onDismissRequest = { bulk = false }, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
            Column(Modifier.padding(horizontal = 20.dp).verticalScroll(rememberScrollState())) {
                Text("Thêm nhiều việc một lần", fontWeight = FontWeight.SemiBold)
                Text("Mỗi dòng: Việc | dd/mm/yyyy | hh:mm | ghi chú. Set luôn cả năm cũng được, sau đó sửa từng việc để chọn nhóm/tag/ảnh.",
                    style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                OutlinedTextField(paste, { paste = it }, Modifier.fillMaxWidth(), minLines = 6,
                    placeholder = { Text("Họp CLB | 15/01/2027 | 08:00\nĐóng phí | 01/02/2027 | 09:00 | nhắc cả nhóm") })
                Button(onClick = {
                    val rows = JSONArray()
                    paste.lines().map { it.trim() }.filter { it.isNotEmpty() }.forEach { line ->
                        val p = line.split("|").map { it.trim() }
                        if (p.size >= 2) rows.put(jo("title" to p[0], "date" to p[1],
                            "time" to (p.getOrNull(2)?.takeIf { it.contains(":") } ?: "08:00"),
                            "note" to p.getOrNull(3).orEmpty()))
                    }
                    if (rows.length() == 0) { vm.toast("Chưa có dòng hợp lệ"); return@Button }
                    scope.launch {
                        runCatching { Core.obj("crm.cal_save_many", jo("acc" to acc, "rows" to rows, "remind" to "1d,3h")) }
                            .onSuccess { vm.toast("Đã thêm ${it.optInt("added")} việc"); bulk = false; load() }
                            .onFailure { vm.toast(errMsg(it)) }
                    }
                }, Modifier.fillMaxWidth()) { Text("Thêm tất cả") }
                Spacer(Modifier.height(32.dp))
            }
        }
    }
}

@Composable
private fun CalendarEditSheet(vm: AppVM, acc: String, ev: JSONObject, onDismiss: () -> Unit, onSaved: () -> Unit) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    var title by remember { mutableStateOf(ev.optString("title")) }
    var date by remember { mutableStateOf(ev.optString("date")) }
    var time by remember { mutableStateOf(ev.optString("time", "08:00")) }
    var note by remember { mutableStateOf(ev.optString("note")) }
    var repeat by remember { mutableStateOf(ev.optString("repeat", "none")) }
    var remind by remember { mutableStateOf(ev.optString("remind", "1d,3h")) }
    var conv by remember { mutableStateOf(ev.optString("conv")) }
    var convTitle by remember { mutableStateOf(ev.optString("convTitle")) }
    var tagName by remember { mutableStateOf(ev.optString("tagName")) }
    var tagUid by remember { mutableStateOf(ev.optString("tagUid")) }
    var images by remember { mutableStateOf<List<JSONObject>>(ev.optJSONArray("images")?.let { a -> List(a.length()) { a.getJSONObject(it) } } ?: emptyList()) }
    val ed = remember { com.leha.zaleha.ui.components.RichEditorState().apply { load(ev.optString("text"), ev.optJSONArray("fmt")) } }
    var pickConv by remember { mutableStateOf(false) }
    var members by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    LaunchedEffect(conv) {
        members = if (conv.startsWith("g_")) runCatching {
            Core.obj("conv.info", jo("acc" to acc, "conv" to conv)).optJSONArray("members")?.let { a -> List(a.length()) { a.getJSONObject(it) } } ?: emptyList()
        }.getOrDefault(emptyList()) else emptyList()
    }
    val pickImages = rememberLauncherForActivityResult(ActivityResultContracts.GetMultipleContents()) { uris ->
        scope.launch {
            val added = withContext(Dispatchers.IO) {
                uris.mapNotNull { uri ->
                    runCatching {
                        var name = "anh.jpg"
                        ctx.contentResolver.query(uri, arrayOf(android.provider.OpenableColumns.DISPLAY_NAME), null, null, null)
                            ?.use { c -> if (c.moveToFirst()) name = c.getString(0) ?: name }
                        val dir = java.io.File(ctx.filesDir, "cal_images").apply { mkdirs() }
                        val f = java.io.File(dir, System.nanoTime().toString() + "_" + name.replace(Regex("[^\\w.\\-]"), "_"))
                        ctx.contentResolver.openInputStream(uri)?.use { i -> f.outputStream().use { o -> i.copyTo(o) } }
                        jo("path" to f.absolutePath, "name" to name)
                    }.getOrNull()
                }
            }
            images = images + added
        }
    }
    fun payload() = jo(
        "acc" to acc, "id" to ev.optString("id"), "title" to title, "date" to date, "time" to time,
        "note" to note, "repeat" to repeat, "remind" to remind, "conv" to conv, "convTitle" to convTitle,
        "tagUid" to tagUid, "tagName" to tagName, "text" to ed.text, "fmt" to ed.fmtJson(),
        "images" to JSONArray(images), "enabled" to true,
    )
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Column(Modifier.padding(horizontal = 20.dp).verticalScroll(rememberScrollState())) {
            Text(if (ev.optString("id").isEmpty()) "Việc mới" else "Sửa việc", fontWeight = FontWeight.SemiBold)
            OutlinedTextField(title, { title = it }, Modifier.fillMaxWidth(), label = { Text("Tên việc") }, singleLine = true)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(date, { date = it }, Modifier.weight(1f), label = { Text("Ngày dd/mm/yyyy") }, singleLine = true)
                OutlinedTextField(time, { time = it }, Modifier.weight(1f), label = { Text("Giờ hh:mm") }, singleLine = true)
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                listOf("none" to "Một lần", "monthly" to "Hằng tháng", "yearly" to "Hằng năm").forEach { (k, l) ->
                    FilterChip(repeat == k, { repeat = k }, { Text(l) })
                }
            }
            OutlinedTextField(remind, { remind = it }, Modifier.fillMaxWidth(), singleLine = true,
                label = { Text("Nhắc trước (1d,3h = 1 ngày + 3 giờ)") })
            OutlinedButton(onClick = { pickConv = true }, Modifier.fillMaxWidth()) {
                Icon(Icons.Outlined.Groups, null); Spacer(Modifier.width(8.dp))
                Text(if (convTitle.isEmpty()) "Gửi vào nhóm / người chỉ định" else "Gửi vào: $convTitle", maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            if (members.isNotEmpty()) {
                Text("Tag người trong nhóm:", style = MaterialTheme.typography.bodySmall)
                var q by remember { mutableStateOf("") }
                OutlinedTextField(q, { q = it }, Modifier.fillMaxWidth(), singleLine = true, placeholder = { Text("Tìm tên để tag") })
                members.filter { q.isEmpty() || it.optString("name").contains(q, true) }.take(8).forEach { m ->
                    Row(Modifier.fillMaxWidth().padding(vertical = 2.dp), verticalAlignment = Alignment.CenterVertically) {
                        Text(m.optString("name"), Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
                        if (tagUid == m.optString("id")) Text("Đang tag", color = MaterialTheme.colorScheme.primary)
                        else TextButton(onClick = { tagUid = m.optString("id"); tagName = m.optString("name") }) { Text("Tag") }
                    }
                }
                if (tagUid.isNotEmpty()) TextButton(onClick = { tagUid = ""; tagName = "" }) { Text("Bỏ tag $tagName") }
            }
            Text("Nội dung tin gửi — soạn tại đây, bôi đen chữ rồi chọn màu/đậm/nghiêng. {tag} = tên được tag.",
                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            com.leha.zaleha.ui.components.RichFormatBar(ed)
            OutlinedTextField(ed.value, ed::onValueChange, Modifier.fillMaxWidth().heightIn(min = 90.dp), minLines = 3,
                placeholder = { Text("Để trống = gửi tên việc + ghi chú") },
                visualTransformation = com.leha.zaleha.ui.components.RichEditorTransformation(ed.spans, MaterialTheme.colorScheme.primary, MaterialTheme.colorScheme.primary))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                OutlinedButton(onClick = { pickImages.launch("image/*") }) {
                    Icon(Icons.Outlined.Image, null); Spacer(Modifier.width(6.dp)); Text("Thêm ảnh (${images.size})")
                }
                if (images.isNotEmpty()) TextButton(onClick = { images = emptyList() }) { Text("Bỏ hết ảnh") }
            }
            images.forEach { Text("🖼 ${it.optString("name")}", style = MaterialTheme.typography.bodySmall) }
            OutlinedTextField(note, { note = it }, Modifier.fillMaxWidth(), label = { Text("Ghi chú riêng") }, minLines = 2)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(onClick = {
                    scope.launch {
                        runCatching { Core.obj("crm.cal_save", payload()) }
                            .onSuccess { vm.toast("Đã lưu lịch"); onSaved() }.onFailure { vm.toast(errMsg(it)) }
                    }
                }, Modifier.weight(1f)) { Text("Lưu") }
                FilledTonalButton(onClick = {
                    scope.launch {
                        runCatching {
                            val saved = Core.obj("crm.cal_save", payload())
                            Core.call("crm.cal_send_now", jo("acc" to acc, "id" to saved.optString("id")))
                        }.onSuccess { vm.toast("Đã gửi ngay"); onSaved() }.onFailure { vm.toast(errMsg(it)) }
                    }
                }, Modifier.weight(1f)) { Text("Gửi ngay") }
            }
            Spacer(Modifier.height(32.dp))
        }
    }
    if (pickConv) ConvPickerSheet(acc, "Nhóm / người nhận", { pickConv = false }) { id, t ->
        conv = id; convTitle = t; tagUid = ""; tagName = ""; pickConv = false
    }
}
