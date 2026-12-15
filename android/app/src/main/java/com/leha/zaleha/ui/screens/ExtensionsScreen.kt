@file:OptIn(ExperimentalMaterial3Api::class)

package com.leha.zaleha.ui.screens

import android.content.ClipData
import android.content.Context
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.leha.zaleha.core.Core
import com.leha.zaleha.core.jo
import com.leha.zaleha.core.map
import com.leha.zaleha.ui.AppVM
import com.leha.zaleha.ui.Fmt
import com.leha.zaleha.ui.Screen
import com.leha.zaleha.ui.components.*
import kotlinx.coroutines.launch
import org.json.JSONObject

private val SCOPES = listOf("all" to "Tất cả", "user" to "Chỉ 1-1", "group" to "Chỉ nhóm")

/** "Tiện ích & script": user scripts that react to incoming messages (per account). */
@Composable
fun ExtensionsScreen(vm: AppVM, acc: String) {
    val scope = rememberCoroutineScope()
    var tab by remember { mutableIntStateOf(0) }
    var list by remember { mutableStateOf<List<JSONObject>?>(null) }
    var log by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    var addSheet by remember { mutableStateOf(false) }
    var idsSheet by remember { mutableStateOf(false) }
    var guide by remember { mutableStateOf(false) }
    suspend fun load() {
        list = runCatching { Core.arr("ext.list", jo("acc" to acc)).map { it } }.getOrDefault(emptyList())
        log = runCatching { Core.arr("ext.log", jo("acc" to acc)).map { it }.reversed() }.getOrDefault(emptyList())
    }
    LaunchedEffect(acc) { load() }
    LaunchedEffect(tab) { if (tab == 1) load() }

    Scaffold(
        topBar = {
            SimpleTopBar("Tiện ích & script", { vm.pop() }) {
                IconButton(onClick = { guide = true }) { Icon(Icons.Outlined.MenuBook, "Hướng dẫn viết script") }
                IconButton(onClick = { idsSheet = true }) { Icon(Icons.Outlined.Tag, "Mã hội thoại") }
            }
        },
        floatingActionButton = {
            if (tab == 0) ExtendedFloatingActionButton(
                onClick = { addSheet = true }, icon = { Icon(Icons.Filled.Add, null) }, text = { Text("Thêm tiện ích") },
                containerColor = MaterialTheme.colorScheme.primary, contentColor = MaterialTheme.colorScheme.onPrimary,
            )
        },
    ) { pad ->
        Column(Modifier.padding(pad).fillMaxSize()) {
            TabRow(selectedTabIndex = tab) {
                Tab(tab == 0, { tab = 0 }, text = { Text("Tiện ích (${list?.size ?: 0})") })
                Tab(tab == 1, { tab = 1 }, text = { Text("Nhật ký chạy") })
            }
            if (tab == 0) {
                val l = list
                when {
                    l == null -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) { CircularProgressIndicator() }
                    l.isEmpty() -> Column(Modifier.fillMaxSize().padding(24.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center) {
                        Icon(Icons.Outlined.Extension, null, Modifier.size(56.dp), tint = MaterialTheme.colorScheme.primary)
                        Spacer(Modifier.height(10.dp))
                        Text("Chưa có tiện ích", fontWeight = FontWeight.SemiBold)
                        Text("Tự trả lời, trả lời theo từ khoá, tự thả tim, chuyển tin về nhóm… hoặc tự viết script.",
                            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        TextButton(onClick = { guide = true }) { Text("Hướng dẫn viết script") }
                    }
                    else -> LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 96.dp)) {
                        item {
                            SettingRow(Icons.Outlined.MenuBook, "Hướng dẫn viết script", "Cú pháp, hàm có sẵn, ví dụ, giới hạn an toàn", onClick = { guide = true })
                            HorizontalDivider()
                        }
                        items(l, key = { it.optString("id") }) { e ->
                            Row(
                                Modifier.fillMaxWidth().clickable { vm.push(Screen.ExtEdit(acc, e.optString("id"), null)) }.padding(horizontal = 20.dp, vertical = 12.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Icon(Icons.Outlined.Code, null, tint = MaterialTheme.colorScheme.primary)
                                Spacer(Modifier.width(14.dp))
                                Column(Modifier.weight(1f)) {
                                    Text(e.optString("name"), fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                    Text(listOfNotNull(SCOPES.firstOrNull { it.first == e.optString("scope") }?.second ?: "Tất cả", e.optString("desc").ifBlank { null }).joinToString(" · "),
                                        style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 2, overflow = TextOverflow.Ellipsis)
                                }
                                Switch(checked = e.optBoolean("enabled"), onCheckedChange = { on ->
                                    scope.launch {
                                        runCatching { Core.call("ext.enable", jo("acc" to acc, "id" to e.optString("id"), "on" to on)) }.onFailure { vm.toast(it.message ?: "") }
                                        load()
                                    }
                                })
                            }
                            HorizontalDivider(Modifier.padding(start = 58.dp))
                        }
                    }
                }
            } else {
                if (log.isEmpty()) Text("Chưa có lần chạy nào. Tiện ích chỉ chạy với tin nhắn mới đến.", Modifier.padding(20.dp), color = MaterialTheme.colorScheme.onSurfaceVariant)
                else LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(16.dp)) {
                    items(log) { e ->
                        Row(Modifier.fillMaxWidth().padding(vertical = 5.dp)) {
                            Text(Fmt.full(e.optLong("ts")).take(16), style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                                modifier = Modifier.width(112.dp), softWrap = false)
                            Column(Modifier.weight(1f)) {
                                Text(e.optString("ext"), style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.primary)
                                Text(e.optString("text"), style = MaterialTheme.typography.bodySmall,
                                    color = if (e.optBoolean("error")) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurface)
                            }
                        }
                    }
                }
            }
        }
    }
    if (addSheet) {
        var tpls by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
        LaunchedEffect(Unit) { tpls = runCatching { Core.arr("ext.templates").map { it } }.getOrDefault(emptyList()) }
        ModalBottomSheet(onDismissRequest = { addSheet = false }, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
            Text("Chọn mẫu tiện ích (${tpls.size})", style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.Bold, modifier = Modifier.padding(horizontal = 20.dp))
            LazyColumn(Modifier.fillMaxWidth().weight(1f, fill = false)) {
                items(tpls.size) { i ->
                    val t = tpls[i]
                    SettingRow(Icons.Outlined.Extension, t.optString("name"), t.optString("desc"), onClick = {
                        addSheet = false
                        vm.push(Screen.ExtEdit(acc, null, i))
                    })
                }
                item { Spacer(Modifier.height(24.dp)) }
            }
        }
    }
    if (idsSheet) ConvIdsSheet(vm, acc) { idsSheet = false }
    if (guide) ScriptGuideSheet({ guide = false })
}

/** Lists conversation codes (for `send("g_…", …)` in scripts), tap to copy. */
@Composable
private fun ConvIdsSheet(vm: AppVM, acc: String, onDismiss: () -> Unit) {
    val ctx = LocalContext.current
    var q by remember { mutableStateOf("") }
    var convs by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    LaunchedEffect(q) {
        convs = runCatching { Core.arr("conv.list", jo("acc" to acc, "filter" to "all", "q" to q, "offset" to 0, "limit" to 100)).map { it } }.getOrDefault(emptyList())
    }
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Text("Mã hội thoại — bấm để sao chép", style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.Bold, modifier = Modifier.padding(horizontal = 20.dp))
        OutlinedTextField(q, { q = it }, Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp), placeholder = { Text("Tìm tên") }, singleLine = true)
        LazyColumn(Modifier.fillMaxWidth().heightIn(max = 480.dp)) {
            items(convs, key = { it.optString("id") }) { c ->
                Row(Modifier.fillMaxWidth().clickable {
                    val cm = ctx.getSystemService(Context.CLIPBOARD_SERVICE) as android.content.ClipboardManager
                    cm.setPrimaryClip(ClipData.newPlainText("mã", c.optString("id")))
                    vm.toast("Đã sao chép ${c.optString("id")}")
                }.padding(horizontal = 20.dp, vertical = 10.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text(c.optString("title"), Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(c.optString("id"), style = MaterialTheme.typography.labelSmall.copy(fontFamily = FontFamily.Monospace), color = MaterialTheme.colorScheme.primary)
                }
            }
        }
        Spacer(Modifier.height(24.dp))
    }
}

/** Script editor with dry run. */
@Composable
fun ExtEditScreen(vm: AppVM, s: Screen.ExtEdit) {
    val scope = rememberCoroutineScope()
    var name by remember { mutableStateOf("") }
    var code by remember { mutableStateOf("") }
    var where by remember { mutableStateOf("all") }
    var enabled by remember { mutableStateOf(true) }
    var testText by remember { mutableStateOf("Cho hỏi giá bao nhiêu ạ?") }
    var testGroup by remember { mutableStateOf(false) }
    var result by remember { mutableStateOf<JSONObject?>(null) }
    var saving by remember { mutableStateOf(false) }
    var confirmDelete by remember { mutableStateOf(false) }
    var guide by remember { mutableStateOf(false) }
    LaunchedEffect(s) {
        if (s.id != null) {
            Core.arr("ext.list", jo("acc" to s.acc)).map { it }.firstOrNull { it.optString("id") == s.id }?.let {
                name = it.optString("name"); code = it.optString("code"); where = it.optString("scope", "all"); enabled = it.optBoolean("enabled")
            }
        } else if (s.tpl != null) {
            Core.arr("ext.templates").map { it }.getOrNull(s.tpl)?.let { name = it.optString("name"); code = it.optString("code"); where = it.optString("scope", "all") }
        }
    }
    Column(Modifier.fillMaxSize()) {
        SimpleTopBar(if (s.id == null) "Tiện ích mới" else "Sửa tiện ích", { vm.pop() }) {
            IconButton(onClick = { guide = true }) { Icon(Icons.Outlined.MenuBook, "Hướng dẫn viết script") }
            if (s.id != null) IconButton(onClick = { confirmDelete = true }) { Icon(Icons.Outlined.Delete, "Xoá") }
        }
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(horizontal = 16.dp, vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            OutlinedTextField(name, { name = it.take(60) }, Modifier.fillMaxWidth(), label = { Text("Tên tiện ích") }, singleLine = true)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                SCOPES.forEach { (k, l) -> FilterChip(where == k, { where = k }, label = { Text(l) }) }
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text("Bật", Modifier.weight(1f))
                Switch(enabled, { enabled = it })
            }
            OutlinedTextField(
                code, { code = it }, Modifier.fillMaxWidth().heightIn(min = 240.dp), label = { Text("Script (Rhai)") },
                textStyle = TextStyle(fontFamily = FontFamily.Monospace, fontSize = 14.sp), minLines = 10,
            )
            Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(MaterialTheme.colorScheme.surfaceVariant).padding(12.dp)) {
                Text("Có sẵn trong script", fontWeight = FontWeight.SemiBold, style = MaterialTheme.typography.labelLarge)
                Text(
                    "msg.text · msg.name · msg.sender · msg.conv · msg.title · msg.group · msg.kind\n" +
                        "reply(\"…\") · send(\"g_…\", \"…\") · react(\"❤️\") · log(\"…\")\n" +
                        "has(text, \"từ\") · has_any(text, [\"a\",\"b\"]) · norm(text)\n" +
                        "hour() · minute() · weekday() (0=CN) · today() · day() · month()\n" +
                        "once(\"khoá\", giây) · count(\"khoá\", giây)\n" +
                        "find_phone(text) · has_link(text) · now_ms()\n" +
                        "Chữ màu trong tin: *đậm* {red:đỏ} {big:to}. Tối đa 5 hành động/tin, 1 tin trả lời/20 giây mỗi hội thoại.",
                    style = MaterialTheme.typography.bodySmall.copy(fontFamily = FontFamily.Monospace),
                )
                TextButton(onClick = { guide = true }, contentPadding = PaddingValues(0.dp)) { Text("Xem hướng dẫn đầy đủ + ví dụ") }
            }
            Text("Chạy thử (không gửi thật)", fontWeight = FontWeight.SemiBold)
            OutlinedTextField(testText, { testText = it }, Modifier.fillMaxWidth(), label = { Text("Tin nhắn thử") })
            Row(verticalAlignment = Alignment.CenterVertically) {
                FilterChip(!testGroup, { testGroup = false }, label = { Text("1-1") })
                Spacer(Modifier.width(8.dp))
                FilterChip(testGroup, { testGroup = true }, label = { Text("Nhóm") })
                Spacer(Modifier.weight(1f))
                OutlinedButton(onClick = {
                    scope.launch { result = runCatching { Core.obj("ext.test", jo("code" to code, "text" to testText, "group" to testGroup)) }.getOrNull() }
                }) { Text("Chạy thử") }
            }
            result?.let { r ->
                val ok = r.optBoolean("ok")
                val lines = if (ok) r.optJSONArray("actions")?.let { a -> List(a.length()) { a.optString(it) } }.orEmpty() else listOf(r.optString("error"))
                Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp))
                    .background(if (ok) Color(0xFFE3F6EA) else MaterialTheme.colorScheme.errorContainer).padding(12.dp)) {
                    Text(if (!ok) "Lỗi" else if (lines.isEmpty()) "Không có hành động nào với tin này" else "Sẽ làm:", fontWeight = FontWeight.SemiBold,
                        color = if (ok) Color(0xFF1B6B3A) else MaterialTheme.colorScheme.onErrorContainer)
                    lines.forEach { Text("• $it", style = MaterialTheme.typography.bodySmall, color = if (ok) Color(0xFF1B6B3A) else MaterialTheme.colorScheme.onErrorContainer) }
                }
            }
        }
        Button(
            enabled = !saving && name.isNotBlank(),
            modifier = Modifier.fillMaxWidth().padding(16.dp).height(48.dp),
            onClick = {
                scope.launch {
                    saving = true
                    runCatching { Core.obj("ext.save", jo("acc" to s.acc, "id" to (s.id ?: ""), "name" to name, "code" to code, "scope" to where, "enabled" to enabled)) }
                        .onSuccess { vm.toast("Đã lưu tiện ích"); vm.pop() }
                        .onFailure { vm.toast(it.message ?: "Lỗi") }
                    saving = false
                }
            },
        ) { Text("Lưu tiện ích") }
    }
    if (guide) ScriptGuideSheet({ guide = false }, onUse = { code = it; if (name.isBlank()) name = "Tiện ích của tôi" })
    if (confirmDelete) AlertDialog(
        onDismissRequest = { confirmDelete = false },
        title = { Text("Xoá tiện ích \"$name\"?") },
        confirmButton = {
            Button(onClick = {
                scope.launch {
                    runCatching { Core.call("ext.delete", jo("acc" to s.acc, "id" to s.id)) }
                    confirmDelete = false; vm.pop()
                }
            }) { Text("Xoá") }
        },
        dismissButton = { TextButton(onClick = { confirmDelete = false }) { Text("Huỷ") } },
    )
}
