@file:OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)

package com.leha.zaleha.ui.screens

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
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
import com.leha.zaleha.ui.Screen
import com.leha.zaleha.ui.components.*
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

// ------------------------------------------------------------------ shared helpers

internal fun JSONArray?.strList(): List<String> = if (this == null) emptyList() else List(length()) { optString(it) }
internal fun JSONArray?.objList(): List<JSONObject> = if (this == null) emptyList() else List(length()) { optJSONObject(it) ?: JSONObject() }
private fun JSONObject.with(k: String, v: Any?): JSONObject = JSONObject(toString()).put(k, v)

/** Holds an editable config object loaded from `load` and saved with `save`. */
private class CfgState(initial: JSONObject) {
    var v by mutableStateOf(initial)
    fun set(k: String, value: Any?) { v = v.with(k, value) }
    fun bool(k: String) = v.optBoolean(k)
    fun str(k: String) = v.optString(k)
    fun int(k: String) = v.optInt(k)
}

@Composable
private fun rememberCfg(acc: String, method: String): CfgState? {
    var st by remember(acc, method) { mutableStateOf<CfgState?>(null) }
    LaunchedEffect(acc, method) {
        st = runCatching { Core.obj(method, jo("acc" to acc)) }.getOrNull()?.let { CfgState(it) } ?: CfgState(JSONObject())
    }
    return st
}

@Composable
private fun CfgSwitch(c: CfgState, key: String, icon: ImageVector?, title: String, sub: String? = null) {
    SwitchRow(icon, title, sub, c.bool(key)) { c.set(key, it) }
}

@Composable
private fun NumField(label: String, value: Int, modifier: Modifier = Modifier, onChange: (Int) -> Unit) {
    var t by remember(value) { mutableStateOf(value.toString()) }
    OutlinedTextField(t, { s -> t = s.filter(Char::isDigit).take(5); t.toIntOrNull()?.let(onChange) }, modifier.widthIn(min = 0.dp), singleLine = true,
        label = { Text(label, maxLines = 1, overflow = TextOverflow.Ellipsis) }, keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number))
}

/** Chips with remove buttons plus an "add" field. */
@Composable
internal fun ChipListEditor(title: String, items: List<String>, placeholder: String, onChange: (List<String>) -> Unit) {
    var add by remember { mutableStateOf("") }
    Text(title, style = MaterialTheme.typography.labelLarge, modifier = Modifier.padding(top = 8.dp, bottom = 4.dp))
    FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        items.forEach { k ->
            InputChip(true, { onChange(items - k) }, { Text(k) }, trailingIcon = { Icon(Icons.Filled.Close, "Bỏ", Modifier.size(16.dp)) })
        }
    }
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        OutlinedTextField(add, { add = it.take(60) }, Modifier.weight(1f).widthIn(min = 0.dp), singleLine = true, placeholder = { Text(placeholder) })
        TextButton({
            val n = add.split(',').map { it.trim() }.filter { it.isNotEmpty() && it !in items }
            if (n.isNotEmpty()) onChange(items + n)
            add = ""
        }, enabled = add.isNotBlank()) { Text("Thêm") }
    }
}

@Composable
private fun SaveButton(text: String = "Lưu cài đặt", busy: Boolean = false, onClick: () -> Unit) {
    Button(onClick, Modifier.fillMaxWidth().padding(vertical = 12.dp).height(48.dp), enabled = !busy) {
        if (busy) CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp) else Text(text)
    }
}

@Composable
private fun Hint(t: String) {
    Text(t, Modifier.padding(vertical = 4.dp), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
}

@Composable
private fun NeedKeyBanner(vm: AppVM, acc: String) {
    var has by remember { mutableStateOf(true) }
    LaunchedEffect(Unit) { has = runCatching { Core.obj("ai.key_status").optBoolean("hasKey") }.getOrDefault(true) }
    if (!has) Row(
        Modifier.fillMaxWidth().padding(vertical = 6.dp).clip(RoundedCornerShape(12.dp)).background(MaterialTheme.colorScheme.errorContainer).padding(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text("Chưa có khoá API Gemini — tính năng AI chưa chạy được.", Modifier.weight(1f), color = MaterialTheme.colorScheme.onErrorContainer, style = MaterialTheme.typography.bodySmall)
        TextButton({ vm.push(Screen.AiSettings(acc)) }) { Text("Nhập khoá") }
    }
}

// ------------------------------------------------------------------ hub

@Composable
fun AiHubScreen(vm: AppVM, acc: String) {
    Column(Modifier.fillMaxSize()) {
        SimpleTopBar("AI & tự động", { vm.pop() })
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState())) {
            SectionTitle("Trí tuệ nhân tạo (Google Gemini)")
            SettingRow(Icons.Outlined.Key, "Khoá API & trả lời tự động", "Khoá Gemini, model, AI tự trả lời hội viên", onClick = { vm.push(Screen.AiSettings(acc)) })
            SettingRow(Icons.Outlined.Sell, "Gắn nhãn hội viên & tóm tắt nhóm", "Hỏi giá, chốt đơn, khiếu nại… · tóm tắt nhóm dài", onClick = { vm.push(Screen.AiLabels(acc)) })
            SettingRow(Icons.Outlined.Receipt, "Đọc ảnh chuyển khoản", "Lấy số tiền, nội dung, ngân hàng → ghi chú hội viên", onClick = { vm.push(Screen.AiReceipt(acc)) })
            SectionTitle("Soạn tin nhanh")
            SettingRow(Icons.Outlined.Bolt, "Mẫu trả lời nhanh", "Gõ / để chọn · biến {ten} {gio} {stk}…", onClick = { vm.push(Screen.QuickReplies(acc)) })
            SettingRow(Icons.Outlined.Alarm, "Nhắc việc từ tin nhắn", "\"mai gọi lại\" → tự đặt nhắc", onClick = { vm.push(Screen.Reminders(acc)) })
            SectionTitle("Bán hàng")
            SettingRow(Icons.Outlined.Campaign, "Gửi hàng loạt", "Nhiều tin, chữ màu/to nhỏ, ảnh, tệp · hẹn giờ · bạn bè, nhóm, nhãn", onClick = { vm.push(Screen.Broadcast(acc)) })
            SettingRow(Icons.Outlined.FilterAlt, "Phễu hội viên", "Mới → Đã trả lời → Quan tâm → Theo dõi → Chốt/Từ chối", onClick = { vm.push(Screen.Pipeline(acc)) })
            SettingRow(Icons.Outlined.PersonAddAlt, "Kết bạn hàng loạt", "Dán danh sách số điện thoại, gửi lời mời giãn cách", onClick = { vm.push(Screen.BulkFriend(acc)) })
            SettingRow(Icons.Outlined.Extension, "Tiện ích & script", "Tự trả lời theo từ khoá, giờ, nhóm…", onClick = { vm.push(Screen.Extensions(acc)) })
            Spacer(Modifier.height(24.dp))
        }
    }
}

// ------------------------------------------------------------------ labels & summary

@Composable
fun AiLabelScreen(vm: AppVM, acc: String) {
    val scope = rememberCoroutineScope()
    val c = rememberCfg(acc, "ai.label_cfg")
    Column(Modifier.fillMaxSize()) {
        SimpleTopBar("Gắn nhãn & tóm tắt", { vm.pop() })
        if (c == null) { SkeletonList(); return@Column }
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(horizontal = 12.dp)) {
            NeedKeyBanner(vm, acc)
            SectionTitle("Tự gắn nhãn hội viên")
            CfgSwitch(c, "enabled", Icons.Outlined.Sell, "Bật tự gắn nhãn", "AI đọc tin mới của hội viên rồi gắn nhãn phù hợp")
            CfgSwitch(c, "groups", Icons.Outlined.Groups, "Gắn cả trong nhóm")
            CfgSwitch(c, "replaceOld", Icons.Outlined.SwapHoriz, "Thay nhãn AI cũ", "Tắt: giữ cả nhãn cũ do AI gắn trước đó")
            NumField("Chờ hội viên nhắn xong (giây)", c.int("delaySec"), Modifier.fillMaxWidth()) { c.set("delaySec", it) }
            Hint("Gom các tin liên tiếp rồi mới phân loại 1 lần — tiết kiệm lượt gọi AI. Nhãn bạn tự gắn không bị xoá.")
            Text("Danh sách nhãn", style = MaterialTheme.typography.labelLarge, modifier = Modifier.padding(top = 10.dp))
            val labels = c.v.optJSONArray("labels").objList()
            labels.forEachIndexed { i, l ->
                Row(Modifier.fillMaxWidth().padding(vertical = 3.dp), verticalAlignment = Alignment.Top, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    OutlinedTextField(l.optString("name"), { n -> c.set("labels", JSONArray(labels.mapIndexed { j, x -> if (j == i) x.with("name", n.take(30)) else x })) },
                        Modifier.weight(0.38f).widthIn(min = 0.dp), singleLine = true, label = { Text("Nhãn") })
                    OutlinedTextField(l.optString("hint"), { h -> c.set("labels", JSONArray(labels.mapIndexed { j, x -> if (j == i) x.with("hint", h.take(300)) else x })) },
                        Modifier.weight(0.62f).widthIn(min = 0.dp), label = { Text("Khi nào gắn") }, maxLines = 3)
                    IconButton({ c.set("labels", JSONArray(labels.filterIndexed { j, _ -> j != i })) }) { Icon(Icons.Outlined.Delete, "Xoá nhãn") }
                }
            }
            TextButton({ c.set("labels", JSONArray(labels + jo("name" to "", "hint" to ""))) }, enabled = labels.size < 20) {
                Icon(Icons.Outlined.Add, null); Spacer(Modifier.width(6.dp)); Text("Thêm nhãn")
            }
            SectionTitle("Tóm tắt nhóm dài")
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                NumField("Số tin đọc tối đa", c.int("summaryMax"), Modifier.weight(1f)) { c.set("summaryMax", it) }
                NumField("Số dòng tóm tắt", c.int("summaryLines"), Modifier.weight(1f)) { c.set("summaryLines", it) }
            }
            OutlinedTextField(c.str("summaryStyle"), { c.set("summaryStyle", it.take(500)) }, Modifier.fillMaxWidth().padding(top = 8.dp), label = { Text("Cách tóm tắt") }, minLines = 2)
            Hint("Trong hội thoại: bấm ＋ → \"Tóm tắt\" hoặc \"Gắn nhãn AI\".")
            SaveButton {
                scope.launch {
                    runCatching { Core.obj("ai.label_cfg_save", JSONObject(c.v.toString()).put("acc", acc)) }
                        .onSuccess { c.v = it; vm.toast("Đã lưu") }.onFailure { vm.toast(it.message ?: "Lỗi") }
                }
            }
        }
    }
}

// ------------------------------------------------------------------ bank-transfer receipts

@Composable
fun AiReceiptScreen(vm: AppVM, acc: String) {
    val scope = rememberCoroutineScope()
    val c = rememberCfg(acc, "ai.receipt_cfg")
    Column(Modifier.fillMaxSize()) {
        SimpleTopBar("Đọc ảnh chuyển khoản", { vm.pop() })
        if (c == null) { SkeletonList(); return@Column }
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(horizontal = 12.dp)) {
            NeedKeyBanner(vm, acc)
            CfgSwitch(c, "enabled", Icons.Outlined.Receipt, "Bật tự đọc biên lai", "Ảnh chuyển khoản → số tiền, ngân hàng, nội dung vào ghi chú hội viên")
            CfgSwitch(c, "groups", Icons.Outlined.Groups, "Đọc cả ảnh trong nhóm")
            CfgSwitch(c, "mine", Icons.Outlined.Person, "Đọc cả ảnh mình gửi")
            CfgSwitch(c, "notify", Icons.Outlined.Notifications, "Thông báo khi đọc được")
            Text("Khi nào đọc ảnh", style = MaterialTheme.typography.labelLarge, modifier = Modifier.padding(top = 8.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                FilterChip(c.str("trigger") == "keywords", { c.set("trigger", "keywords") }, { Text("Có từ khoá gần ảnh") })
                FilterChip(c.str("trigger") == "always", { c.set("trigger", "always") }, { Text("Mọi ảnh") })
            }
            if (c.str("trigger") == "keywords") {
                ChipListEditor("Từ khoá (trong chú thích hoặc tin gần ảnh)", c.v.optJSONArray("keywords").strList(), "ck, bill, đã chuyển…") { c.set("keywords", JSONArray(it)) }
                Hint("Không phân biệt dấu và hoa thường. \"Mọi ảnh\" tốn lượt gọi AI hơn.")
            }
            OutlinedTextField(c.str("tag"), { c.set("tag", it.take(30)) }, Modifier.fillMaxWidth().padding(top = 8.dp), singleLine = true, label = { Text("Nhãn gắn khi đọc được") })
            Text("Gắn thêm nhãn theo nội dung chuyển khoản", style = MaterialTheme.typography.labelLarge, modifier = Modifier.padding(top = 10.dp))
            val rules = c.v.optJSONArray("rules").objList()
            rules.forEachIndexed { i, r ->
                Row(Modifier.fillMaxWidth().padding(vertical = 3.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    OutlinedTextField(r.optString("kw"), { v -> c.set("rules", JSONArray(rules.mapIndexed { j, x -> if (j == i) x.with("kw", v.take(40)) else x })) },
                        Modifier.weight(1f).widthIn(min = 0.dp), singleLine = true, label = { Text("Nội dung chứa") })
                    OutlinedTextField(r.optString("tag"), { v -> c.set("rules", JSONArray(rules.mapIndexed { j, x -> if (j == i) x.with("tag", v.take(30)) else x })) },
                        Modifier.weight(1f).widthIn(min = 0.dp), singleLine = true, label = { Text("→ Nhãn") })
                    IconButton({ c.set("rules", JSONArray(rules.filterIndexed { j, _ -> j != i })) }) { Icon(Icons.Outlined.Delete, "Xoá") }
                }
            }
            TextButton({ c.set("rules", JSONArray(rules + jo("kw" to "", "tag" to ""))) }) { Icon(Icons.Outlined.Add, null); Spacer(Modifier.width(6.dp)); Text("Thêm quy tắc") }
            Hint("VD: nội dung \"coc\" → nhãn \"Đã cọc\". Đọc thủ công: giữ ảnh trong chat → \"Đọc chuyển khoản\". Ảnh được gửi tới Google Gemini để đọc.")
            SaveButton {
                scope.launch {
                    runCatching { Core.obj("ai.receipt_cfg_save", JSONObject(c.v.toString()).put("acc", acc)) }
                        .onSuccess { c.v = it; vm.toast("Đã lưu") }.onFailure { vm.toast(it.message ?: "Lỗi") }
                }
            }
        }
    }
}

// ------------------------------------------------------------------ quick replies

@Composable
fun QuickRepliesScreen(vm: AppVM, acc: String) {
    val scope = rememberCoroutineScope()
    val c = rememberCfg(acc, "quick.cfg")
    val list = remember { mutableStateListOf<JSONObject>() }
    LaunchedEffect(acc) {
        list.clear()
        // Older entries were saved as "/chao": keep the bare key.
        list.addAll(runCatching { Core.arr("quick.list", jo("acc" to acc)).map { jo("key" to it.optString("key").trimStart('/', '#', '.', '!'), "text" to it.optString("text")) } }.getOrDefault(emptyList()))
    }
    var edit by remember { mutableStateOf<Int?>(null) }
    Column(Modifier.fillMaxSize()) {
        SimpleTopBar("Mẫu trả lời nhanh", { vm.pop() })
        if (c == null) { SkeletonList(); return@Column }
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(horizontal = 12.dp)) {
            CfgSwitch(c, "enabled", Icons.Outlined.Bolt, "Gõ ký tự để gọi mẫu", "Gõ ${c.str("trigger")} trong ô soạn tin → hiện danh sách mẫu")
            OutlinedTextField(c.str("trigger"), { c.set("trigger", it.take(1)) }, Modifier.width(160.dp), singleLine = true, label = { Text("Ký tự gọi mẫu") })
            SectionTitle("Mẫu tin (${list.size})")
            list.forEachIndexed { i, q ->
                SettingRow(null, "${c.str("trigger")}${q.optString("key")}", q.optString("text").take(120), onClick = { edit = i }) {
                    IconButton({ list.removeAt(i) }) { Icon(Icons.Outlined.Delete, "Xoá mẫu") }
                }
            }
            TextButton({ list.add(jo("key" to "", "text" to "")); edit = list.lastIndex }) { Icon(Icons.Outlined.Add, null); Spacer(Modifier.width(6.dp)); Text("Thêm mẫu") }
            SectionTitle("Biến tự đặt")
            val vars = c.v.optJSONArray("vars").objList()
            vars.forEachIndexed { i, v ->
                Row(Modifier.fillMaxWidth().padding(vertical = 3.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    OutlinedTextField(v.optString("name"), { n -> c.set("vars", JSONArray(vars.mapIndexed { j, x -> if (j == i) x.with("name", n.take(30)) else x })) },
                        Modifier.weight(0.35f).widthIn(min = 0.dp), singleLine = true, label = { Text("Tên biến") }, prefix = { Text("{") }, suffix = { Text("}") })
                    OutlinedTextField(v.optString("value"), { n -> c.set("vars", JSONArray(vars.mapIndexed { j, x -> if (j == i) x.with("value", n.take(1000)) else x })) },
                        Modifier.weight(0.65f).widthIn(min = 0.dp), label = { Text("Giá trị") }, maxLines = 3)
                    IconButton({ c.set("vars", JSONArray(vars.filterIndexed { j, _ -> j != i })) }) { Icon(Icons.Outlined.Delete, "Xoá biến") }
                }
            }
            TextButton({ c.set("vars", JSONArray(vars + jo("name" to "", "value" to ""))) }) { Icon(Icons.Outlined.Add, null); Spacer(Modifier.width(6.dp)); Text("Thêm biến") }
            Text("Biến có sẵn", style = MaterialTheme.typography.labelLarge, modifier = Modifier.padding(top = 8.dp))
            c.v.optJSONArray("builtin").objList().forEach { b ->
                Text("{${b.optString("name")}} — ${b.optString("desc")}", style = MaterialTheme.typography.bodySmall)
            }
            Hint("VD: \"Chào {ten}, {chao}! STK: {stk}\" → \"Chào An, chào buổi sáng! STK: 0123…\"")
            SaveButton {
                scope.launch {
                    runCatching {
                        Core.call("quick.save", jo("acc" to acc, "list" to JSONArray(list.filter { it.optString("text").isNotBlank() })))
                        Core.obj("quick.cfg_save", JSONObject(c.v.toString()).put("acc", acc))
                    }.onSuccess { vm.toast("Đã lưu mẫu & biến") }.onFailure { vm.toast(it.message ?: "Lỗi") }
                }
            }
        }
    }
    edit?.let { i ->
        val q = list.getOrNull(i) ?: return@let
        var key by remember(i) { mutableStateOf(q.optString("key")) }
        var text by remember(i) { mutableStateOf(q.optString("text")) }
        ModalBottomSheet({ edit = null }, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
            Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp).padding(bottom = 24.dp)) {
                Text("Mẫu trả lời", fontWeight = FontWeight.SemiBold)
                OutlinedTextField(key, { key = it.filter { ch -> !ch.isWhitespace() }.take(20) }, Modifier.fillMaxWidth().padding(top = 8.dp), singleLine = true,
                    label = { Text("Từ gọi (không dấu cách)") }, prefix = { Text(c?.str("trigger") ?: "/") })
                OutlinedTextField(text, { text = it.take(2000) }, Modifier.fillMaxWidth().heightIn(min = 120.dp).padding(top = 8.dp), label = { Text("Nội dung") },
                    supportingText = { Text("{ten} tên · {gio} giờ · {ngay} ngày · {chao} lời chào") })
                Button({ list[i] = jo("key" to key, "text" to text); edit = null }, Modifier.fillMaxWidth().padding(top = 8.dp).height(48.dp), enabled = text.isNotBlank()) { Text("Xong") }
            }
        }
    }
}

// ------------------------------------------------------------------ reminders

@Composable
fun RemindersScreen(vm: AppVM, acc: String) {
    val scope = rememberCoroutineScope()
    val ctx = LocalContext.current
    val c = rememberCfg(acc, "remind.cfg")
    var list by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    var tab by remember { mutableStateOf(0) }
    suspend fun load() { list = runCatching { Core.arr("remind.list", jo("pending" to false)).map { it } }.getOrDefault(emptyList()) }
    LaunchedEffect(Unit) {
        load()
        Core.events.filter { it.optString("type") == "reminder_set" }.collect { load() }
    }
    Column(Modifier.fillMaxSize()) {
        SimpleTopBar("Nhắc việc", { vm.pop() })
        TabRow(tab) {
            Tab(tab == 0, { tab = 0 }, text = { Text("Lời nhắc (${list.count { !it.optBoolean("done") }})") })
            Tab(tab == 1, { tab = 1 }, text = { Text("Cài đặt") })
        }
        if (tab == 0) {
            if (list.isEmpty()) EmptyState(Icons.Outlined.Alarm, "Chưa có lời nhắc", "Nhắn \"mai 9h gọi lại\" — app tự đặt nhắc")
            LazyColumn(Modifier.weight(1f)) {
                items(list, key = { it.optString("id") }) { r ->
                    val done = r.optBoolean("done")
                    val late = !done && r.optLong("at") < System.currentTimeMillis()
                    Row(Modifier.fillMaxWidth().pressable(onClick = { vm.openChat(r.optString("acc"), r.optString("conv"), r.optString("title")) }).padding(horizontal = 12.dp, vertical = 8.dp),
                        verticalAlignment = Alignment.CenterVertically) {
                        Checkbox(done, { on ->
                            scope.launch {
                                runCatching { Core.call("remind.update", jo("acc" to r.optString("acc"), "id" to r.optString("id"), "done" to on)) }
                                com.leha.zaleha.notify.ReminderAlarm.cancel(ctx, r.optString("id"))
                                load()
                            }
                        })
                        Column(Modifier.weight(1f)) {
                            Text(r.optString("text"), maxLines = 2, overflow = TextOverflow.Ellipsis,
                                style = MaterialTheme.typography.bodyMedium, color = if (done) MaterialTheme.colorScheme.onSurfaceVariant else MaterialTheme.colorScheme.onSurface)
                            Text("${Fmt.full(r.optLong("at"))} · ${r.optString("title")}", style = MaterialTheme.typography.labelSmall,
                                color = if (late) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        }
                        IconButton({
                            scope.launch {
                                runCatching { Core.call("remind.update", jo("acc" to r.optString("acc"), "id" to r.optString("id"), "deleted" to true)) }
                                com.leha.zaleha.notify.ReminderAlarm.cancel(ctx, r.optString("id"))
                                load()
                            }
                        }) { Icon(Icons.Outlined.Delete, "Xoá") }
                    }
                }
            }
            return@Column
        }
        if (c == null) { SkeletonList(); return@Column }
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(horizontal = 12.dp)) {
            CfgSwitch(c, "enabled", Icons.Outlined.Alarm, "Tự đặt nhắc từ tin nhắn", "\"mai gọi lại\", \"thứ 6 giao hàng\", \"15h họp\"…")
            CfgSwitch(c, "theirs", Icons.Outlined.Person, "Từ tin hội viên nhắn")
            CfgSwitch(c, "mine", Icons.Outlined.Send, "Từ tin mình gửi")
            CfgSwitch(c, "groups", Icons.Outlined.Groups, "Cả trong nhóm")
            CfgSwitch(c, "useAi", Icons.Outlined.AutoAwesome, "Dùng AI khi câu khó hiểu", "Gemini đoán thời điểm nếu bộ đọc có sẵn không hiểu")
            NumField("Nhắc sớm hơn (phút)", c.int("leadMin"), Modifier.fillMaxWidth()) { c.set("leadMin", it) }
            ChipListEditor("Từ khoá việc cần làm", c.v.optJSONArray("keywords").strList(), "gọi lại, giao hàng…") { c.set("keywords", JSONArray(it)) }
            Text("Giờ mặc định", style = MaterialTheme.typography.labelLarge, modifier = Modifier.padding(top = 8.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                listOf("defaultTime" to "Không nói giờ", "morning" to "Sáng").forEach { (k, l) ->
                    OutlinedTextField(c.str(k), { c.set(k, it.take(5)) }, Modifier.weight(1f).widthIn(min = 0.dp), singleLine = true, label = { Text(l, maxLines = 1) })
                }
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.padding(top = 6.dp)) {
                listOf("noon" to "Trưa", "afternoon" to "Chiều", "evening" to "Tối").forEach { (k, l) ->
                    OutlinedTextField(c.str(k), { c.set(k, it.take(5)) }, Modifier.weight(1f).widthIn(min = 0.dp), singleLine = true, label = { Text(l, maxLines = 1) })
                }
            }
            var test by remember { mutableStateOf("") }
            var parsed by remember { mutableStateOf<String?>(null) }
            LaunchedEffect(test) { parsed = if (test.isBlank()) null else runCatching { Core.call("remind.parse", jo("acc" to acc, "text" to test)) as? String }.getOrNull() ?: "Không nhận ra thời điểm" }
            OutlinedTextField(test, { test = it }, Modifier.fillMaxWidth().padding(top = 10.dp), singleLine = true, label = { Text("Thử câu") }, placeholder = { Text("mai 3h chiều gọi lại nhé") })
            parsed?.let { Hint("→ $it") }
            SaveButton {
                scope.launch {
                    runCatching { Core.obj("remind.cfg_save", JSONObject(c.v.toString()).put("acc", acc)) }
                        .onSuccess { c.v = it; vm.toast("Đã lưu") }.onFailure { vm.toast(it.message ?: "Lỗi") }
                }
            }
        }
    }
}

// ------------------------------------------------------------------ pipeline

@Composable
fun PipelineScreen(vm: AppVM, acc: String) {
    var data by remember { mutableStateOf<List<JSONObject>?>(null) }
    var sel by remember { mutableStateOf(0) }
    LaunchedEffect(acc) {
        data = runCatching { Core.arr("crm.pipeline", jo("acc" to acc)).map { it } }.getOrDefault(emptyList())
        Core.events.filter { it.optString("type") == "note_changed" }.collect {
            data = runCatching { Core.arr("crm.pipeline", jo("acc" to acc)).map { it } }.getOrDefault(emptyList())
        }
    }
    Column(Modifier.fillMaxSize()) {
        SimpleTopBar("Phễu hội viên", { vm.pop() })
        val d = data
        if (d == null) { SkeletonList(); return@Column }
        ScrollableTabRow(sel, edgePadding = 8.dp) {
            d.forEachIndexed { i, s -> Tab(sel == i, { sel = i }, text = { Text("${s.optString("stage")} (${s.optInt("count")})", maxLines = 1) }) }
        }
        val convs = d.getOrNull(sel)?.optJSONArray("convs").objList()
        if (convs.isEmpty()) EmptyState(Icons.Outlined.FilterAlt, "Chưa có hội viên ở bước này", "Trong chat: bấm thanh nhãn/ghi chú → chọn giai đoạn")
        LazyColumn(Modifier.weight(1f)) {
            items(convs, key = { it.optString("id") }) { c ->
                SettingRow(Icons.Outlined.Person, c.optString("title").ifBlank { c.optString("id") }, if (c.optLong("ts") > 0) "Cập nhật ${Fmt.full(c.optLong("ts"))}" else null,
                    onClick = { vm.openChat(acc, c.optString("id"), c.optString("title")) })
            }
        }
    }
}

// ------------------------------------------------------------------ bulk friend requests

@Composable
fun BulkFriendScreen(vm: AppVM, acc: String, uids: List<String> = emptyList()) {
    val scope = rememberCoroutineScope()
    var phones by remember { mutableStateOf("") }
    var msg by remember { mutableStateOf("Xin chào {ten}, mình kết bạn nhé!") }
    var delay by remember { mutableStateOf(45) }
    var prog by remember { mutableStateOf<JSONObject?>(null) }
    var log by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    suspend fun loadLog() { log = runCatching { (Core.call("friend.bulk_log", jo("acc" to acc)) as? JSONArray).objList().reversed() }.getOrDefault(emptyList()) }
    LaunchedEffect(acc) {
        loadLog()
        Core.events.filter { it.optString("type") == "bulk_friend" && it.optString("acc") == acc }.collect { prog = it; if (!it.optBoolean("running")) loadLog() }
    }
    val running = prog?.optBoolean("running") == true
    val count = phones.split('\n', ',', ';').count { it.filter(Char::isDigit).length >= 9 } + uids.size
    Column(Modifier.fillMaxSize()) {
        SimpleTopBar("Kết bạn hàng loạt", { vm.pop() })
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(horizontal = 12.dp)) {
            if (uids.isNotEmpty()) Hint("Đã chọn ${uids.size} người từ nhóm.")
            OutlinedTextField(phones, { phones = it }, Modifier.fillMaxWidth().heightIn(min = 120.dp), label = { Text("Số điện thoại (mỗi dòng 1 số)") },
                placeholder = { Text("0912345678\n0987654321") }, keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Phone))
            OutlinedTextField(msg, { msg = it.take(150) }, Modifier.fillMaxWidth().padding(top = 8.dp), label = { Text("Lời mời") }, supportingText = { Text("{ten} = tên, {ho_ten} = họ tên · tối đa 150 ký tự") })
            NumField("Giãn cách giữa 2 lời mời (giây, ≥ 15)", delay, Modifier.fillMaxWidth()) { delay = it }
            Hint("Zalo giới hạn số lời mời mỗi ngày; gửi dồn dập dễ bị khoá tính năng. Nên ≤ 30–50 người/ngày, giãn cách 45 giây trở lên.")
            prog?.let { p ->
                val total = p.optInt("total").coerceAtLeast(1)
                Text("${if (running) "Đang gửi" else "Xong"}: ${p.optInt("done")}/${p.optInt("total")} · ✅ ${p.optInt("ok")} · ❌ ${p.optInt("fail")}",
                    Modifier.padding(top = 8.dp), fontWeight = FontWeight.SemiBold)
                LinearProgressIndicator(progress = { p.optInt("done") / total.toFloat() }, modifier = Modifier.fillMaxWidth().padding(vertical = 6.dp))
            }
            if (running) OutlinedButton({ scope.launch { runCatching { Core.call("friend.bulk_stop", jo("acc" to acc)) } } }, Modifier.fillMaxWidth()) { Text("Dừng") }
            else SaveButton("Gửi lời mời ($count)") {
                scope.launch {
                    runCatching { Core.obj("friend.bulk", jo("acc" to acc, "phones" to phones, "uids" to JSONArray(uids), "msg" to msg, "delaySec" to delay)) }
                        .onSuccess { vm.toast("Bắt đầu gửi ${it.optInt("total")} lời mời") }.onFailure { vm.toast(it.message ?: "Lỗi") }
                }
            }
            SectionTitle("Nhật ký (${log.size})")
            log.take(200).forEach { l ->
                Row(Modifier.fillMaxWidth().padding(vertical = 2.dp)) {
                    Text(if (l.optBoolean("ok")) "✅" else "❌", Modifier.width(28.dp))
                    Text(listOf(l.optString("name"), l.optString("phone")).filter { it.isNotBlank() }.joinToString(" · ") + " — " + l.optString("text"),
                        style = MaterialTheme.typography.bodySmall, maxLines = 2, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                }
            }
            Spacer(Modifier.height(24.dp))
        }
    }
}

// ------------------------------------------------------------------ group members

@Composable
fun GroupMembersScreen(vm: AppVM, acc: String, conv: String, title: String) {
    val scope = rememberCoroutineScope()
    val ctx = LocalContext.current
    var members by remember { mutableStateOf<List<JSONObject>?>(null) }
    var err by remember { mutableStateOf<String?>(null) }
    var q by remember { mutableStateOf("") }
    LaunchedEffect(conv) {
        runCatching { withContext(Dispatchers.IO) { Core.obj("group.members", jo("acc" to acc, "conv" to conv)) } }
            .onSuccess { members = it.optJSONArray("members").objList() }.onFailure { err = it.message; members = emptyList() }
    }
    val save = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/vnd.openxmlformats-officedocument.spreadsheetml.sheet")) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        scope.launch {
            runCatching {
                withContext(Dispatchers.IO) {
                    val tmp = java.io.File(ctx.cacheDir, "members_${System.nanoTime()}.xlsx")
                    val r = Core.callSync("group.members_xlsx", jo("acc" to acc, "conv" to conv, "dest" to tmp.absolutePath)) as JSONObject
                    ctx.contentResolver.openOutputStream(uri)?.use { o -> tmp.inputStream().use { it.copyTo(o) } }
                    tmp.delete()
                    r
                }
            }.onSuccess { vm.toast("Đã xuất ${it.optInt("count")} thành viên · ${it.optInt("withPhone")} người hiện SĐT · ${it.optInt("count") - it.optInt("withPhone")} người ẩn số") }.onFailure { vm.toast(it.message ?: "Lỗi xuất Excel") }
        }
    }
    val all = members
    val shown = all.orEmpty().filter { q.isBlank() || Fmt.fold(it.optString("name")).contains(Fmt.fold(q)) || it.optString("phone").contains(q) }
    Column(Modifier.fillMaxSize()) {
        SimpleTopBar("Thành viên · $title", { vm.pop() }) {
            IconButton({ save.launch("ThanhVien_${title.take(30).replace(Regex("[^\\p{L}\\p{N}]+"), "_")}.xlsx") }, enabled = !all.isNullOrEmpty()) {
                Icon(Icons.Outlined.TableChart, "Xuất Excel")
            }
        }
        if (all == null) { SkeletonList(); return@Column }
        err?.let { Hint("Không tải được: $it") }
        ZSearchField(q, { q = it }, "Tìm tên hoặc SĐT")
        val notFriends = all.filter { !it.optBoolean("friend") }
        var statsText by remember { mutableStateOf("") }
        Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp), verticalAlignment = Alignment.CenterVertically) {
            Text("${all.size} thành viên · ${notFriends.size} chưa kết bạn", Modifier.weight(1f), style = MaterialTheme.typography.labelMedium)
            TextButton({
                scope.launch {
                    runCatching { withContext(Dispatchers.IO) { Core.obj("group.stats", jo("acc" to acc, "conv" to conv, "days" to 30)) } }
                        .onSuccess { r ->
                            val silent = r.optJSONArray("members")?.objList()?.filter { it.optBoolean("silent") } ?: emptyList()
                            statsText = "30 ngày qua: ${r.optInt("silent")}/${r.optInt("total")} người im lặng" +
                                if (silent.isNotEmpty()) "\n" + silent.take(30).joinToString(", ") { it.optString("name") } else ""
                        }.onFailure { vm.toast(it.message ?: "Lỗi thống kê") }
                }
            }) { Text("Ai im lặng?") }
            TextButton({ vm.push(Screen.BulkFriend(acc, notFriends.map { it.optString("id") }.take(200))) }, enabled = notFriends.isNotEmpty()) { Text("Kết bạn tất cả") }
        }
        if (statsText.isNotEmpty()) Text(statsText, style = MaterialTheme.typography.bodySmall, modifier = Modifier.padding(horizontal = 12.dp, vertical = 4.dp))
        LazyColumn(Modifier.weight(1f)) {
            items(shown, key = { it.optString("id") }) { m ->
                Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                    Avatar(m.optString("name"), m.optString("id"), 40.dp, url = m.optString("avatar"), acc = acc)
                    Spacer(Modifier.width(10.dp))
                    Column(Modifier.weight(1f)) {
                        Text(m.optString("name").ifBlank { m.optString("id") }, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        Text(listOf(m.optString("role"), m.optString("phone"), m.optString("phoneSource"), if (m.optBoolean("friend")) "Bạn bè" else "").filter { it.isNotBlank() }.joinToString(" · "),
                            style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    if (!m.optBoolean("friend")) TextButton({
                        scope.launch {
                            runCatching { Core.call("contact.add_friend", jo("acc" to acc, "uid" to m.optString("id"))) }
                                .onSuccess { vm.toast("Đã gửi lời mời") }.onFailure { vm.toast(it.message ?: "Lỗi") }
                        }
                    }) { Text("Kết bạn") }
                    else TextButton({ vm.openChat(acc, "u_" + m.optString("id"), m.optString("name")) }) { Text("Nhắn") }
                }
            }
        }
    }
}

// ------------------------------------------------------------------ in-chat AI tools

/** Summary of the conversation (last N messages) from Gemini. */
@Composable
fun ConvSummarySheet(acc: String, conv: String, title: String, onDismiss: () -> Unit) {
    var text by remember { mutableStateOf<String?>(null) }
    var count by remember { mutableStateOf(0) }
    LaunchedEffect(count) {
        text = null
        text = runCatching {
            withContext(Dispatchers.IO) { Core.callSync("ai.summary", jo("acc" to acc, "conv" to conv).apply { if (count > 0) put("count", count) }) as? String }
        }.getOrElse { "⚠️ " + (it.message ?: "Lỗi") } ?: ""
    }
    val ctx = LocalContext.current
    ModalBottomSheet(onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp).padding(bottom = 24.dp)) {
            Text("Tóm tắt · $title", fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp), modifier = Modifier.padding(vertical = 6.dp)) {
                listOf(0 to "Mặc định", 100 to "100 tin", 300 to "300 tin", 1000 to "1000 tin").forEach { (n, l) -> FilterChip(count == n, { count = n }, { Text(l) }) }
            }
            val t = text
            if (t == null) Row(verticalAlignment = Alignment.CenterVertically) {
                CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp); Spacer(Modifier.width(8.dp)); Text("Gemini đang đọc…")
            } else {
                Text(t, Modifier.fillMaxHeight(0.92f).verticalScroll(rememberScrollState()), style = MaterialTheme.typography.bodyMedium)
                TextButton({
                    val cm = ctx.getSystemService(android.content.Context.CLIPBOARD_SERVICE) as android.content.ClipboardManager
                    cm.setPrimaryClip(android.content.ClipData.newPlainText("tóm tắt", t))
                }) { Text("Sao chép") }
            }
        }
    }
}

/** "/" popup: quick replies whose key starts with what is typed after the trigger. */
@Composable
fun QuickPopup(acc: String, conv: String, typed: String, onPick: (String) -> Unit) {
    var cfg by remember { mutableStateOf<JSONObject?>(null) }
    var list by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    LaunchedEffect(acc) {
        cfg = runCatching { Core.obj("quick.cfg", jo("acc" to acc)) }.getOrNull()
        list = runCatching { Core.arr("quick.list", jo("acc" to acc)).map { it } }.getOrDefault(emptyList())
    }
    val c = cfg ?: return
    if (!c.optBoolean("enabled")) return
    val trig = c.optString("trigger", "/")
    // the token being typed: last word, starting with the trigger
    val token = typed.substringAfterLast(' ').substringAfterLast('\n')
    if (!token.startsWith(trig)) return
    val q = Fmt.fold(token.drop(trig.length))
    val hits = list.filter { Fmt.fold(it.optString("key").removePrefix(trig)).startsWith(q) || (q.length >= 2 && Fmt.fold(it.optString("text")).contains(q)) }.take(30)
    if (hits.isEmpty()) return
    val scope = rememberCoroutineScope()
    Surface(tonalElevation = 3.dp, shadowElevation = 4.dp, shape = RoundedCornerShape(12.dp), modifier = Modifier.fillMaxWidth().padding(horizontal = 8.dp)) {
        LazyColumn(Modifier.fillMaxHeight(0.92f)) {
            items(hits) { h ->
                Column(Modifier.fillMaxWidth().pressable(onClick = {
                    scope.launch {
                        val r = runCatching { Core.call("quick.render", jo("acc" to acc, "conv" to conv, "text" to h.optString("text"))) as? String }.getOrNull() ?: h.optString("text")
                        onPick(typed.dropLast(token.length) + r)
                    }
                }).padding(horizontal = 12.dp, vertical = 8.dp)) {
                    Text(trig + h.optString("key").removePrefix(trig), fontWeight = FontWeight.SemiBold, style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary)
                    Text(h.optString("text"), maxLines = 2, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodySmall)
                }
            }
        }
    }
}
