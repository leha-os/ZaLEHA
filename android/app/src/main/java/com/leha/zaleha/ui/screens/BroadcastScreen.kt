@file:OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)

package com.leha.zaleha.ui.screens

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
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
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.leha.zaleha.core.Core
import com.leha.zaleha.core.jo
import com.leha.zaleha.core.map
import com.leha.zaleha.ui.AppVM
import com.leha.zaleha.ui.Fmt
import com.leha.zaleha.ui.components.*
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

/** One message of a bulk send: formatted text + its own images/files. */
private class Part {
    val ed = RichEditorState()
    val attach = mutableStateListOf<JSONObject>()
}

private data class Rcpt(val id: String, val title: String, val sub: String = "")

/**
 * Bulk send: several messages (rich text, Unicode fonts, images, files) to friends, groups and
 * CRM labels — now or on a schedule (once, daily, weekly, monthly). Sending is throttled by the
 * CRM queue (Cài đặt CRM → giãn cách, tối đa/ngày) to avoid Zalo blocking the account.
 */
@Composable
fun BroadcastScreen(vm: AppVM, acc: String) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    val parts = remember { mutableStateListOf(Part()) }
    var name by remember { mutableStateOf("") }
    // recipients
    var tab by remember { mutableStateOf(0) }
    var q by remember { mutableStateOf("") }
    var groups by remember { mutableStateOf<List<Rcpt>?>(null) }
    var friends by remember { mutableStateOf<List<Rcpt>?>(null) }
    var tags by remember { mutableStateOf<List<String>>(emptyList()) }
    val pickedConvs = remember { mutableStateMapOf<String, String>() }
    val pickedTags = remember { mutableStateListOf<String>() }
    var allFriends by remember { mutableStateOf(false) }
    // schedule
    var whenMode by remember { mutableStateOf("now") }
    var date by remember { mutableStateOf(Fmt.date(System.currentTimeMillis() + 86_400_000)) }
    var time by remember { mutableStateOf("08:00") }
    val weekdays = remember { mutableStateListOf<Int>() }
    var mday by remember { mutableStateOf(1) }
    var busy by remember { mutableStateOf(false) }
    var fontFor by remember { mutableStateOf<Part?>(null) }

    LaunchedEffect(acc) {
        groups = runCatching { Core.arr("conv.list", jo("acc" to acc, "filter" to "groups", "limit" to 1000)).map { Rcpt(it.optString("id"), it.optString("title")) } }.getOrDefault(emptyList())
        friends = runCatching {
            Core.arr("friends.list", jo("acc" to acc)).map { f ->
                Rcpt(f.optString("conv").ifEmpty { "u_" + f.optString("id") }, f.optString("name"), f.optString("phone"))
            }
        }.getOrDefault(emptyList())
        val segs = runCatching { Core.obj("crm.people_summary", jo("acc" to acc)).optJSONArray("segments").strList() }.getOrDefault(emptyList())
        tags = (segs + runCatching { Core.arr("crm.tags", jo("acc" to acc)).strList() }.getOrDefault(emptyList())).distinct()
    }

    var target: Part? by remember { mutableStateOf(null) }
    val pickImages = rememberLauncherForActivityResult(ActivityResultContracts.GetMultipleContents()) { uris ->
        val p = target ?: return@rememberLauncherForActivityResult
        scope.launch { withContext(Dispatchers.IO) { uris.take(30).mapNotNull { copyToCache(ctx, it, "image/jpeg") } }.forEach { p.attach.add(it) } }
    }
    val pickFiles = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
        val p = target ?: return@rememberLauncherForActivityResult
        scope.launch { withContext(Dispatchers.IO) { uris.take(10).mapNotNull { copyToCache(ctx, it, "application/octet-stream") } }.forEach { p.attach.add(it) } }
    }

    val total = if (allFriends) (friends?.size ?: 0) + pickedConvs.keys.count { it.startsWith("g") } else pickedConvs.size
    val hasContent = parts.any { it.ed.value.text.isNotBlank() || it.attach.isNotEmpty() }
    val hasTarget = pickedConvs.isNotEmpty() || pickedTags.isNotEmpty() || allFriends

    Column(Modifier.fillMaxSize()) {
        SimpleTopBar("Gửi hàng loạt", { vm.pop() })
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(horizontal = 12.dp)) {
            // ---------------- messages
            parts.forEachIndexed { i, p ->
                PartEditor(i, p, canRemove = parts.size > 1, onRemove = { parts.remove(p) },
                    onImages = { target = p; pickImages.launch("image/*") }, onFiles = { target = p; pickFiles.launch(arrayOf("*/*")) },
                    onFonts = { fontFor = p })
            }
            TextButton({ parts.add(Part()) }, enabled = parts.size < 10) {
                Icon(Icons.Outlined.Add, null); Spacer(Modifier.width(6.dp)); Text("Thêm tin tiếp theo (${parts.size}/10)")
            }
            // ---------------- recipients
            SectionTitle("Người nhận")
            TabRow(tab) {
                Tab(tab == 0, { tab = 0 }, text = { Text("Bạn bè") })
                Tab(tab == 1, { tab = 1 }, text = { Text("Nhóm") })
                Tab(tab == 2, { tab = 2 }, text = { Text("Nhãn CRM") })
            }
            if (tab == 2) {
                if (tags.isEmpty()) Text("Chưa có nhãn khách hàng (CRM → Khách hàng).", Modifier.padding(8.dp), style = MaterialTheme.typography.bodySmall)
                FlowRow(Modifier.padding(vertical = 8.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    tags.forEach { t -> FilterChip(t in pickedTags, { if (t in pickedTags) pickedTags.remove(t) else pickedTags.add(t) }, { Text(t) }) }
                }
            } else {
                val src = (if (tab == 0) friends else groups)
                if (tab == 0) CheckRow("Tất cả bạn bè (${friends?.size ?: 0})", allFriends) { allFriends = it }
                ZSearchField(q, { q = it }, if (tab == 0) "Tìm bạn bè (tên, SĐT)" else "Tìm nhóm")
                val shown = src.orEmpty().filter { q.isBlank() || Fmt.fold(it.title).contains(Fmt.fold(q)) || it.sub.contains(q) }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    val allOn = shown.isNotEmpty() && shown.all { it.id in pickedConvs }
                    CheckRow("Chọn tất cả ${if (q.isBlank()) "" else "kết quả "}(${shown.size})", allOn) { on ->
                        if (on) shown.forEach { pickedConvs[it.id] = it.title } else shown.forEach { pickedConvs.remove(it.id) }
                    }
                }
                if (src == null) CircularProgressIndicator(Modifier.padding(16.dp))
                // Plain column inside the scroll view, capped so huge lists stay responsive.
                Column(Modifier.fillMaxWidth().heightIn(max = 380.dp).verticalScroll(rememberScrollState())) {
                    shown.take(800).forEach { r ->
                        CheckRow(if (r.sub.isNotBlank()) "${r.title} · ${r.sub}" else r.title, r.id in pickedConvs || (tab == 0 && allFriends)) { on ->
                            if (on) pickedConvs[r.id] = r.title else pickedConvs.remove(r.id)
                        }
                    }
                    if (shown.size > 800) Text("Hiện 800/${shown.size} — tìm để lọc thêm", Modifier.padding(8.dp), style = MaterialTheme.typography.bodySmall)
                }
            }
            val summary = buildList {
                val g = pickedConvs.keys.count { it.startsWith("g") }
                val f = pickedConvs.size - g
                if (allFriends) add("tất cả bạn bè") else if (f > 0) add("$f bạn bè")
                if (g > 0) add("$g nhóm")
                if (pickedTags.isNotEmpty()) add("nhãn: " + pickedTags.joinToString(", "))
            }
            Text(if (summary.isEmpty()) "Chưa chọn người nhận" else "Đã chọn: " + summary.joinToString(" · "), Modifier.padding(vertical = 6.dp), fontWeight = FontWeight.SemiBold)

            // ---------------- schedule
            SectionTitle("Thời điểm gửi")
            Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                listOf("now" to "Gửi ngay", "once" to "Hẹn 1 lần", "daily" to "Hằng ngày", "weekly" to "Hằng tuần", "monthly" to "Hằng tháng").forEach { (k, l) ->
                    FilterChip(whenMode == k, { whenMode = k }, { Text(l) })
                }
            }
            if (whenMode != "now") {
                Row(Modifier.fillMaxWidth().padding(top = 6.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    if (whenMode == "once") OutlinedTextField(date, { date = it.take(10) }, Modifier.weight(1f).widthIn(min = 0.dp), singleLine = true,
                        label = { Text("Ngày (DD/MM/YYYY)", maxLines = 1) }, keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number))
                    if (whenMode == "monthly") OutlinedTextField(mday.toString(), { v -> v.filter(Char::isDigit).take(2).toIntOrNull()?.let { mday = it.coerceIn(1, 31) } },
                        Modifier.weight(1f).widthIn(min = 0.dp), singleLine = true, label = { Text("Ngày trong tháng") }, keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number))
                    OutlinedTextField(time, { time = it.take(5) }, Modifier.weight(1f).widthIn(min = 0.dp), singleLine = true, label = { Text("Giờ (HH:mm)") },
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number))
                }
                if (whenMode == "weekly") FlowRow(Modifier.padding(top = 6.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    listOf(1 to "T2", 2 to "T3", 3 to "T4", 4 to "T5", 5 to "T6", 6 to "T7", 7 to "CN").forEach { (d, l) ->
                        FilterChip(d in weekdays, { if (d in weekdays) weekdays.remove(d) else weekdays.add(d) }, { Text(l) })
                    }
                }
                OutlinedTextField(name, { name = it.take(60) }, Modifier.fillMaxWidth().padding(top = 6.dp), singleLine = true, label = { Text("Tên lịch (để quản lý trong CRM → Lịch gửi)") })
            }
            Text("Tin được gửi lần lượt, giãn cách theo Cài đặt CRM để tránh bị Zalo khoá. Theo dõi và huỷ trong CRM → Nhật ký / Lịch gửi.",
                Modifier.padding(vertical = 6.dp), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        Button(
            onClick = {
                busy = true
                scope.launch {
                    runCatching {
                        val ps = JSONArray(parts.map { p -> jo("body" to p.ed.value.text, "fmt" to p.ed.fmtJson(), "attach" to JSONArray(p.attach.toList())) })
                        val targets = jo("convs" to JSONArray(pickedConvs.keys.toList()), "tags" to JSONArray(pickedTags.toList()), "allFriends" to allFriends)
                        withContext(Dispatchers.IO) {
                            Core.callSync("crm.broadcast", jo("acc" to acc, "parts" to ps, "targets" to targets, "when" to whenMode, "date" to date, "time" to time,
                                "weekdays" to JSONArray(weekdays.sorted()), "mday" to mday, "name" to name)) as JSONObject
                        }
                    }.onSuccess {
                        vm.toast(if (it.optBoolean("scheduled")) "Đã đặt lịch gửi" else "Đang gửi ${it.optInt("queued")} người nhận (giãn cách chống khoá nick)")
                        vm.pop()
                    }.onFailure { vm.toast(it.message ?: "Lỗi") }
                    busy = false
                }
            },
            enabled = !busy && hasContent && hasTarget,
            modifier = Modifier.fillMaxWidth().padding(12.dp).height(50.dp),
        ) {
            if (busy) CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
            else Text(when (whenMode) { "now" -> "Gửi ${parts.size} tin" + if (total > 0) " tới $total" else ""; else -> "Đặt lịch gửi" })
        }
    }
    fontFor?.let { p ->
        UnicodeFontSheet(acc, p.ed.selectedText().ifEmpty { p.ed.value.text }, onPick = { converted ->
            val sel = p.ed.value.selection
            if (sel.collapsed) p.ed.setText(converted) else p.ed.replace(sel.min, sel.max, converted)
            fontFor = null
        }) { fontFor = null }
    }
}

@Composable
private fun PartEditor(i: Int, p: Part, canRemove: Boolean, onRemove: () -> Unit, onImages: () -> Unit, onFiles: () -> Unit, onFonts: () -> Unit) {
    Column(Modifier.fillMaxWidth().padding(vertical = 6.dp).clip(RoundedCornerShape(14.dp)).background(MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.45f)).padding(10.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text("Tin ${i + 1}", Modifier.weight(1f), fontWeight = FontWeight.SemiBold)
            if (canRemove) IconButton(onRemove) { Icon(Icons.Outlined.Delete, "Xoá tin ${i + 1}") }
        }
        RichFormatBar(p.ed, onUnicode = onFonts)
        val primary = MaterialTheme.colorScheme.primary
        OutlinedTextField(
            p.ed.value, p.ed::onValueChange, Modifier.fillMaxWidth().heightIn(min = 110.dp),
            placeholder = { Text("Nội dung tin ${i + 1}…") }, minLines = 4,
            visualTransformation = RichEditorTransformation(p.ed.spans, primary, primary),
        )
        Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState())) {
            listOf("{ten}" to "Tên", "{ten_day_du}" to "Họ tên", "{ngay}" to "Hôm nay", "{tuoi}" to "Tuổi").forEach { (v, l) ->
                AssistChip({ p.ed.insert(v) }, { Text("+ $l") }, Modifier.padding(end = 6.dp))
            }
        }
        p.attach.forEachIndexed { j, a ->
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Icon(if (a.optString("kind") == "image") Icons.Outlined.Image else Icons.Outlined.AttachFile, null, Modifier.size(18.dp))
                Spacer(Modifier.width(6.dp))
                Text(a.optString("name"), Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodySmall)
                IconButton({ p.attach.removeAt(j) }, Modifier.size(32.dp)) { Icon(Icons.Filled.Close, "Bỏ tệp", Modifier.size(16.dp)) }
            }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            OutlinedButton(onImages) { Icon(Icons.Outlined.Image, null); Spacer(Modifier.width(6.dp)); Text("Ảnh") }
            OutlinedButton(onFiles) { Icon(Icons.Outlined.AttachFile, null); Spacer(Modifier.width(6.dp)); Text("Tệp/video") }
        }
    }
}

/** Pick a Unicode font style (𝐁𝐨𝐥𝐝, 𝓢𝓬𝓻𝓲𝓹𝓽…) for the selection or the whole message. */
@Composable
private fun UnicodeFontSheet(acc: String, text: String, onPick: (String) -> Unit, onDismiss: () -> Unit) {
    val scope = rememberCoroutineScope()
    var fonts by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    LaunchedEffect(text) { fonts = runCatching { Core.arr("text.fonts", jo("text" to text.take(40))).map { it } }.getOrDefault(emptyList()) }
    ModalBottomSheet(onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Text("Kiểu chữ Unicode", Modifier.padding(horizontal = 20.dp), fontWeight = FontWeight.SemiBold)
        Text("Áp dụng cho đoạn đang bôi đen (hoặc cả tin). Hiển thị trên mọi máy.", Modifier.padding(horizontal = 20.dp), style = MaterialTheme.typography.bodySmall)
        Column(Modifier.fillMaxWidth().heightIn(max = 520.dp).verticalScroll(rememberScrollState())) {
            fonts.forEach { f ->
                SettingRow(null, f.optString("sample"), f.optString("name"), onClick = {
                    scope.launch { runCatching { Core.call("text.fancy", jo("text" to text, "font" to f.optString("id"))) as? String }.getOrNull()?.let(onPick) }
                })
            }
            Spacer(Modifier.height(24.dp))
        }
    }
}
