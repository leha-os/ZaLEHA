@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package com.leha.zaleha.ui.screens

import android.content.Context
import android.net.Uri
import android.provider.OpenableColumns
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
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
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.foundation.horizontalScroll
import com.leha.zaleha.core.Core
import com.leha.zaleha.core.Span
import com.leha.zaleha.core.jo
import com.leha.zaleha.core.map
import com.leha.zaleha.ui.AppVM
import com.leha.zaleha.ui.Fmt
import com.leha.zaleha.ui.Screen
import com.leha.zaleha.ui.components.*
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject

private val KIND_LABELS = linkedMapOf(
    "once" to "Một lần", "daily" to "Hằng ngày", "weekly" to "Hằng tuần",
    "monthly" to "Hằng tháng", "yearly" to "Hằng năm", "birthday" to "Sinh nhật",
)
private val WEEKDAYS = listOf(1 to "T2", 2 to "T3", 3 to "T4", 4 to "T5", 5 to "T6", 6 to "T7", 7 to "CN")

internal fun JSONArray.strings(): List<String> = (0 until length()).map { optString(it) }

/** Re-run [load] whenever the core reports a CRM change for this account. */
@Composable
internal fun CrmRefresh(acc: String, key: Any? = null, load: suspend () -> Unit) {
    LaunchedEffect(acc, key) { load() }
    LaunchedEffect(acc) {
        Core.events.collect { e -> if (e.optString("type") == "crm_changed" && e.optString("acc") == acc) load() }
    }
}

// ---------------------------------------------------------------- hub

private val CRM_TABS = listOf("Hội viên & nhân sự", "Sinh nhật", "Lịch cá nhân", "Kết bạn", "Trực nick", "Lịch gửi", "Mẫu tin", "Nhật ký")

@Composable
fun CrmScreen(vm: AppVM, acc: String, initialTab: String? = null) {
    var tab by rememberSaveable(initialTab) {
        mutableIntStateOf(when (initialTab) { "birthday" -> 1; "calendar" -> 2; "friends" -> 3; "relay" -> 4; "jobs" -> 5; "templates" -> 6; "log" -> 7; else -> 0 })
    }
    Column(Modifier.fillMaxSize()) {
        SimpleTopBar(if (initialTab == null) "Công cụ" else CRM_TABS[tab], { vm.pop() })
        if (initialTab == null) ScrollableTabRow(selectedTabIndex = tab, edgePadding = 12.dp, containerColor = Color.Transparent) {
            CRM_TABS.forEachIndexed { i, t -> Tab(tab == i, { tab = i }, text = { Text(t) }) }
        }
        Box(Modifier.weight(1f)) {
            when (tab) {
                0 -> CustomersTab(vm, acc)
                1 -> BirthdaysTab(vm, acc)
                2 -> CalendarTab(vm, acc)
                3 -> FriendAutoTab(vm, acc)
                4 -> RelayTab(vm, acc)
                5 -> JobsTab(vm, acc)
                6 -> TemplatesTab(vm, acc)
                else -> LogTab(vm, acc)
            }
        }
    }
}

@Composable
private fun JobsTab(vm: AppVM, acc: String) {
    val scope = rememberCoroutineScope()
    var list by remember { mutableStateOf<List<JSONObject>?>(null) }
    var menuFor by remember { mutableStateOf<JSONObject?>(null) }
    var confirmDelete by remember { mutableStateOf<JSONObject?>(null) }
    suspend fun load() { list = runCatching { Core.arr("crm.jobs", jo("acc" to acc)).map { it } }.getOrDefault(emptyList()) }
    CrmRefresh(acc) { load() }
    Box(Modifier.fillMaxSize()) {
        val l = list
        when {
            l == null -> SkeletonList(5)
            l.isEmpty() -> EmptyState(Icons.Outlined.Schedule, "Chưa có lịch gửi", "Bấm + để hẹn giờ gửi tin theo ngày, tuần, tháng, năm hoặc sinh nhật")
            else -> LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 96.dp)) {
                items(l, key = { it.optString("id") }) { j ->
                    Row(
                        Modifier.fillMaxWidth().pressable(onClick = { vm.push(Screen.CrmJob(acc, j.optString("id"))) }, onLongClick = { menuFor = j })
                            .padding(horizontal = 16.dp, vertical = 10.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Icon(if (j.optString("kind") == "birthday") Icons.Outlined.Cake else Icons.Outlined.Schedule, null, tint = MaterialTheme.colorScheme.primary)
                        Spacer(Modifier.width(12.dp))
                        Column(Modifier.weight(1f)) {
                            Text(j.optString("name"), fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            val next = if (j.isNull("nextRun")) "Đã xong" else "Lần tới: " + Fmt.full(j.optLong("nextRun"))
                            Text("${KIND_LABELS[j.optString("kind")]} · ${j.optString("time")} · $next", style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        }
                        Switch(j.optBoolean("enabled"), { on ->
                            scope.launch {
                                runCatching { Core.call("crm.job_toggle", jo("acc" to acc, "id" to j.optString("id"), "enabled" to on)) }.onFailure { vm.toast(it.message ?: "") }
                                load()
                            }
                        })
                        IconButton(onClick = { menuFor = j }) { Icon(Icons.Filled.MoreVert, "Thêm") }
                    }
                }
            }
        }
        ExtendedFloatingActionButton(
            onClick = { vm.push(Screen.CrmJob(acc, null)) }, icon = { Icon(Icons.Filled.Add, null) }, text = { Text("Lịch mới") },
            modifier = Modifier.align(Alignment.BottomEnd).padding(16.dp),
            containerColor = MaterialTheme.colorScheme.primary, contentColor = MaterialTheme.colorScheme.onPrimary,
        )
    }
    menuFor?.let { j ->
        ModalBottomSheet(onDismissRequest = { menuFor = null }, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
            Text(j.optString("name"), fontWeight = FontWeight.SemiBold, modifier = Modifier.padding(horizontal = 20.dp))
            SettingRow(Icons.Outlined.Send, "Gửi ngay bây giờ", "Theo danh sách người nhận của lịch", onClick = {
                menuFor = null
                scope.launch {
                    runCatching { Core.call("crm.job_run", jo("acc" to acc, "id" to j.optString("id"))) }
                        .onSuccess { vm.toast("Đã xếp hàng $it tin") }.onFailure { vm.toast(it.message ?: "") }
                }
            })
            SettingRow(Icons.Outlined.Edit, "Sửa lịch", onClick = { menuFor = null; vm.push(Screen.CrmJob(acc, j.optString("id"))) })
            SettingRow(Icons.Outlined.Delete, "Xoá lịch", onClick = { menuFor = null; confirmDelete = j })
            Spacer(Modifier.height(24.dp))
        }
    }
    confirmDelete?.let { j ->
        AlertDialog(
            onDismissRequest = { confirmDelete = null },
            title = { Text("Xoá lịch \"${j.optString("name")}\"?") },
            confirmButton = {
                TextButton(onClick = {
                    confirmDelete = null
                    scope.launch { runCatching { Core.call("crm.job_delete", jo("acc" to acc, "id" to j.optString("id"))) }; load() }
                }) { Text("Xoá") }
            },
            dismissButton = { TextButton(onClick = { confirmDelete = null }) { Text("Huỷ") } },
        )
    }
}

@Composable
private fun TemplatesTab(vm: AppVM, acc: String) {
    var list by remember { mutableStateOf<List<JSONObject>?>(null) }
    CrmRefresh(acc) { list = runCatching { Core.arr("crm.templates", jo("acc" to acc)).map { it } }.getOrDefault(emptyList()) }
    Box(Modifier.fillMaxSize()) {
        val l = list
        when {
            l == null -> SkeletonList(5)
            l.isEmpty() -> EmptyState(Icons.Outlined.Description, "Chưa có mẫu tin", "Soạn sẵn lời chúc, thông báo… có in đậm, màu chữ, ảnh và tệp")
            else -> LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 96.dp)) {
                items(l, key = { it.optString("id") }) { t ->
                    Column(Modifier.fillMaxWidth().pressable(onClick = { vm.push(Screen.CrmTemplate(acc, t.optString("id"))) }).padding(horizontal = 16.dp, vertical = 10.dp)) {
                        Text(t.optString("name"), fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        val n = t.optJSONArray("attach")?.map { it }?.count { it.optString("kind") != "fmt" } ?: 0
                        Text(
                            t.optString("body").replace('\n', ' ').take(120) + if (n > 0) "  · $n tệp đính kèm" else "",
                            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 2, overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }
        }
        ExtendedFloatingActionButton(
            onClick = { vm.push(Screen.CrmTemplate(acc, null)) }, icon = { Icon(Icons.Filled.Add, null) }, text = { Text("Mẫu mới") },
            modifier = Modifier.align(Alignment.BottomEnd).padding(16.dp),
            containerColor = MaterialTheme.colorScheme.primary, contentColor = MaterialTheme.colorScheme.onPrimary,
        )
    }
}

// ---------------------------------------------------------------- template editor

private data class LocalAttach(val json: JSONObject) {
    val label: String get() = json.optString("name").ifEmpty { "tệp" }
    val isImage: Boolean get() = json.optString("kind") == "image"
}

internal fun copyToCache(ctx: Context, uri: Uri, fallbackMime: String): JSONObject? = runCatching {
    var name = "tep"
    ctx.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
        if (c.moveToFirst()) name = c.getString(0) ?: name
    }
    val mime = ctx.contentResolver.getType(uri) ?: fallbackMime
    val dir = java.io.File(ctx.cacheDir, "crm_up").apply { mkdirs() }
    val f = java.io.File(dir, System.nanoTime().toString() + "_" + name.replace(Regex("[^\\w.\\-]"), "_"))
    ctx.contentResolver.openInputStream(uri)?.use { input -> f.outputStream().use { input.copyTo(it) } }
    val kind = when {
        mime.startsWith("image/") && !mime.contains("gif") -> "image"
        mime.startsWith("video/") -> "video"
        else -> "file"
    }
    jo("path" to f.absolutePath, "name" to name, "mime" to mime, "kind" to kind)
}.getOrNull()

@Composable
fun TemplateEditorScreen(vm: AppVM, acc: String, id: String?) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    var name by rememberSaveable { mutableStateOf("") }
    var body by remember { mutableStateOf(TextFieldValue("")) }
    val attach = remember { mutableStateListOf<LocalAttach>() }
    // WYSIWYG formatting saved by bulk send: kept only while the body is left untouched.
    var fmtItems by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    var origBody by remember { mutableStateOf("") }
    var preview by remember { mutableStateOf<Pair<String, List<Span>>?>(null) }
    var saving by remember { mutableStateOf(false) }
    var confirmDelete by remember { mutableStateOf(false) }
    LaunchedEffect(id) {
        if (id == null) return@LaunchedEffect
        val t = Core.arr("crm.templates", jo("acc" to acc)).map { it }.firstOrNull { it.optString("id") == id } ?: return@LaunchedEffect
        name = t.optString("name")
        body = TextFieldValue(t.optString("body"))
        attach.clear()
        val all = t.optJSONArray("attach")?.map { it } ?: emptyList()
        fmtItems = all.filter { it.optString("kind") == "fmt" }
        origBody = t.optString("body")
        all.filter { it.optString("kind") != "fmt" }.forEach { attach.add(LocalAttach(it)) }
    }
    LaunchedEffect(body.text) {
        kotlinx.coroutines.delay(250)
        preview = runCatching {
            val r = Core.obj("crm.preview", jo("acc" to acc, "body" to body.text))
            val spans = r.optJSONArray("fmt")?.map { Span(it.optInt("s"), it.optInt("e"), it.optString("t"), it.optString("v").ifEmpty { null }) } ?: emptyList()
            r.optString("body") to spans
        }.getOrNull()
    }
    val pickImages = rememberLauncherForActivityResult(ActivityResultContracts.GetMultipleContents()) { uris ->
        scope.launch {
            kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { uris.take(20).mapNotNull { copyToCache(ctx, it, "image/jpeg") } }.forEach { attach.add(LocalAttach(it)) }
        }
    }
    val pickFiles = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
        scope.launch {
            kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { uris.take(10).mapNotNull { copyToCache(ctx, it, "application/octet-stream") } }.forEach { attach.add(LocalAttach(it)) }
        }
    }

    fun wrap(open: String, close: String) {
        val t = body.text
        val s = body.selection.min
        val e = body.selection.max
        val nt = t.substring(0, s) + open + t.substring(s, e) + close + t.substring(e)
        body = TextFieldValue(nt, if (s == e) TextRange(s + open.length) else TextRange(e + open.length + close.length))
    }

    fun insert(v: String) {
        val s = body.selection.min
        val e = body.selection.max
        body = TextFieldValue(body.text.substring(0, s) + v + body.text.substring(e), TextRange(s + v.length))
    }

    Column(Modifier.fillMaxSize()) {
        SimpleTopBar(if (id == null) "Mẫu tin mới" else "Sửa mẫu tin", { vm.pop() }) {
            if (id != null) IconButton(onClick = { confirmDelete = true }) { Icon(Icons.Outlined.Delete, "Xoá mẫu") }
        }
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(horizontal = 16.dp)) {
            OutlinedTextField(name, { name = it.take(60) }, Modifier.fillMaxWidth(), label = { Text("Tên mẫu") }, singleLine = true)
            Spacer(Modifier.height(10.dp))
            // Formatting toolbar: only styles Zalo can display.
            Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()), verticalAlignment = Alignment.CenterVertically) {
                FmtButton("B", "In đậm") { wrap("*", "*") }
                FmtButton("I", "In nghiêng") { wrap("_", "_") }
                FmtButton("U", "Gạch chân") { wrap("__", "__") }
                FmtButton("S", "Gạch ngang") { wrap("~", "~") }
                FmtButton("A+", "Chữ lớn") { wrap("{big:", "}") }
                FmtButton("a-", "Chữ nhỏ") { wrap("{small:", "}") }
                listOf("red", "orange", "yellow", "green").forEach { c ->
                    Box(
                        Modifier.padding(4.dp).size(28.dp).clip(CircleShape).background(SpanColors.getValue(c)).pressable(onClick = { wrap("{$c:", "}") }),
                    )
                }
            }
            OutlinedTextField(
                body, { body = it }, Modifier.fillMaxWidth().heightIn(min = 140.dp),
                label = { Text("Nội dung") }, minLines = 5,
                visualTransformation = com.leha.zaleha.ui.components.MarkupHighlight(
                    MaterialTheme.colorScheme.outline, MaterialTheme.colorScheme.primary,
                ),
                supportingText = { Text("Bôi đen chữ rồi bấm B/I/U/màu ở trên · {ten} = tên người nhận") },
            )
            Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState())) {
                listOf("{ten}" to "Tên", "{ten_day_du}" to "Họ tên", "{tuoi}" to "Tuổi", "{sinh_nhat}" to "Ngày sinh", "{ngay}" to "Hôm nay").forEach { (v, l) ->
                    AssistChip({ insert(v) }, { Text("+ $l") }, Modifier.padding(end = 6.dp))
                }
            }
            Spacer(Modifier.height(10.dp))
            Text("Xem trước (với Nguyễn Văn An, sinh 10/12/1990)", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            Spacer(Modifier.height(6.dp))
            Box(Modifier.fillMaxWidth().clip(RoundedCornerShape(16.dp)).background(MaterialTheme.colorScheme.primaryContainer).padding(12.dp)) {
                val p = preview
                if (p == null || p.first.isBlank()) Text("…", color = MaterialTheme.colorScheme.onPrimaryContainer)
                else Text(
                    richText(p.first, p.second, MaterialTheme.colorScheme.primary, MaterialTheme.colorScheme.surfaceVariant, MaterialTheme.colorScheme.onSurfaceVariant),
                    color = MaterialTheme.colorScheme.onPrimaryContainer,
                )
            }
            Spacer(Modifier.height(14.dp))
            Text("Đính kèm", fontWeight = FontWeight.SemiBold)
            attach.forEachIndexed { i, a ->
                Row(Modifier.fillMaxWidth().padding(vertical = 2.dp), verticalAlignment = Alignment.CenterVertically) {
                    Icon(if (a.isImage) Icons.Outlined.Image else Icons.Outlined.AttachFile, null)
                    Spacer(Modifier.width(8.dp))
                    Text(a.label, Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
                    IconButton(onClick = { attach.removeAt(i) }) { Icon(Icons.Filled.Close, "Bỏ tệp") }
                }
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedButton(onClick = { pickImages.launch("image/*") }) { Icon(Icons.Outlined.Image, null); Spacer(Modifier.width(6.dp)); Text("Ảnh") }
                OutlinedButton(onClick = { pickFiles.launch(arrayOf("*/*")) }) { Icon(Icons.Outlined.AttachFile, null); Spacer(Modifier.width(6.dp)); Text("Tệp/video") }
            }
            Text("Ảnh gửi thành album; tệp gửi riêng từng tin sau phần chữ.", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            Spacer(Modifier.height(16.dp))
        }
        Button(
            enabled = !saving && name.isNotBlank() && (body.text.isNotBlank() || attach.isNotEmpty()),
            modifier = Modifier.fillMaxWidth().padding(16.dp).height(50.dp),
            onClick = {
                saving = true
                scope.launch {
                    runCatching {
                        Core.call("crm.template_save", jo("acc" to acc, "id" to id, "name" to name, "body" to body.text,
                            "attach" to JSONArray().apply { attach.forEach { put(it.json) }; if (body.text == origBody) fmtItems.forEach { put(it) } }))
                    }.onSuccess { vm.toast("Đã lưu mẫu tin"); vm.pop() }.onFailure { vm.toast(it.message ?: "") }
                    saving = false
                }
            },
        ) { if (saving) CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp) else Text("Lưu mẫu") }
    }
    if (confirmDelete) AlertDialog(
        onDismissRequest = { confirmDelete = false },
        title = { Text("Xoá mẫu \"$name\"?") },
        text = { Text("Các lịch đang dùng mẫu này sẽ không gửi được.") },
        confirmButton = {
            TextButton(onClick = {
                confirmDelete = false
                scope.launch { runCatching { Core.call("crm.template_delete", jo("acc" to acc, "id" to id)) }; vm.pop() }
            }) { Text("Xoá") }
        },
        dismissButton = { TextButton(onClick = { confirmDelete = false }) { Text("Huỷ") } },
    )
}

@Composable
internal fun FmtButton(label: String, desc: String, onClick: () -> Unit) {
    Box(
        Modifier.padding(4.dp).size(36.dp).clip(RoundedCornerShape(8.dp)).background(MaterialTheme.colorScheme.surfaceVariant).pressable(onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            label, fontWeight = if (label == "B") FontWeight.Black else FontWeight.Medium,
            fontStyle = if (label == "I") androidx.compose.ui.text.font.FontStyle.Italic else null,
            textDecoration = when (label) {
                "U" -> androidx.compose.ui.text.style.TextDecoration.Underline
                "S" -> androidx.compose.ui.text.style.TextDecoration.LineThrough
                else -> null
            },
            modifier = Modifier.semanticsDesc(desc),
        )
    }
}

private fun Modifier.semanticsDesc(d: String): Modifier = this.semantics { contentDescription = d }

// ---------------------------------------------------------------- job editor

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun JobEditorScreen(vm: AppVM, acc: String, id: String?) {
    val scope = rememberCoroutineScope()
    var name by rememberSaveable { mutableStateOf("") }
    var kind by rememberSaveable { mutableStateOf("once") }
    var time by rememberSaveable { mutableStateOf("08:00") }
    var date by rememberSaveable { mutableStateOf(Fmt.date(System.currentTimeMillis())) }
    var mday by rememberSaveable { mutableStateOf("1") }
    val weekdays = remember { mutableStateListOf<Int>() }
    var templateId by rememberSaveable { mutableStateOf("") }
    var templateName by rememberSaveable { mutableStateOf("") }
    var allFriends by rememberSaveable { mutableStateOf(false) }
    val selTags = remember { mutableStateListOf<String>() }
    val selContacts = remember { mutableStateMapOf<String, String>() }
    val selConvs = remember { mutableStateMapOf<String, String>() }
    var enabled by rememberSaveable { mutableStateOf(true) }
    var allTags by remember { mutableStateOf<List<String>>(emptyList()) }
    var pickTemplate by remember { mutableStateOf(false) }
    var pickRecipients by remember { mutableStateOf(false) }
    var showTime by remember { mutableStateOf(false) }
    var showDate by remember { mutableStateOf(false) }
    var saving by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }

    LaunchedEffect(id) {
        val segs = runCatching { Core.obj("crm.people_summary", jo("acc" to acc)).optJSONArray("segments")?.strings() }.getOrNull() ?: emptyList()
        allTags = segs + runCatching { Core.arr("crm.tags", jo("acc" to acc)).strings() }.getOrDefault(emptyList())
        val templates = runCatching { Core.arr("crm.templates", jo("acc" to acc)).map { it } }.getOrDefault(emptyList())
        if (id == null) {
            if (templateId.isEmpty()) templates.firstOrNull()?.let { templateId = it.optString("id"); templateName = it.optString("name") }
            return@LaunchedEffect
        }
        val j = Core.arr("crm.jobs", jo("acc" to acc)).map { it }.firstOrNull { it.optString("id") == id } ?: return@LaunchedEffect
        name = j.optString("name"); kind = j.optString("kind"); time = j.optString("time")
        j.optString("date").takeIf { it.length == 10 }?.let { iso -> date = "${iso.substring(8, 10)}/${iso.substring(5, 7)}/${iso.substring(0, 4)}" }
        mday = j.optInt("mday", 1).toString()
        weekdays.clear(); j.optJSONArray("weekdays")?.let { a -> (0 until a.length()).forEach { weekdays.add(a.optInt(it)) } }
        templateId = j.optString("templateId")
        templateName = templates.firstOrNull { it.optString("id") == templateId }?.optString("name") ?: "(mẫu đã xoá)"
        val t = j.optJSONObject("targets") ?: JSONObject()
        allFriends = t.optBoolean("allFriends")
        selTags.clear(); t.optJSONArray("tags")?.strings()?.let { selTags.addAll(it) }
        selContacts.clear(); t.optJSONArray("contacts")?.strings()?.forEach { selContacts[it] = it }
        selConvs.clear(); t.optJSONArray("convs")?.strings()?.forEach { selConvs[it] = it }
        enabled = j.optBoolean("enabled", true)
        // Resolve display names of selected recipients.
        runCatching { Core.arr("contacts.list", jo("acc" to acc)).map { it } }.getOrNull()?.forEach { c ->
            val cid = c.optString("id"); if (selContacts.containsKey(cid)) selContacts[cid] = c.optString("name")
        }
        for (cv in selConvs.keys.toList()) runCatching { Core.obj("conv.get", jo("acc" to acc, "conv" to cv)) }.getOrNull()?.let { selConvs[cv] = it.optString("title", cv) }
    }

    Column(Modifier.fillMaxSize()) {
        SimpleTopBar(if (id == null) "Lịch gửi mới" else "Sửa lịch gửi", { vm.pop() })
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(horizontal = 16.dp)) {
            OutlinedTextField(name, { name = it.take(60) }, Modifier.fillMaxWidth(), label = { Text("Tên lịch") }, singleLine = true,
                placeholder = { Text("VD: Chúc mừng sinh nhật hội viên VIP") })
            Spacer(Modifier.height(12.dp))
            Text("Lặp lại", style = MaterialTheme.typography.labelLarge)
            FlowRowCompat {
                KIND_LABELS.filterKeys { it != "birthday" || kind == "birthday" }.forEach { (k, l) -> FilterChip(kind == k, { kind = k }, { Text(l) }, Modifier.padding(end = 6.dp)) }
            }
            Spacer(Modifier.height(8.dp))
            // Short fields share a row (time + date/day).
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(time, {}, Modifier.weight(1f).widthIn(min = 0.dp), readOnly = true, label = { Text("Giờ gửi") }, singleLine = true,
                    trailingIcon = { IconButton(onClick = { showTime = true }) { Icon(Icons.Outlined.Schedule, "Chọn giờ") } })
                when (kind) {
                    "once", "yearly" -> OutlinedTextField(date, {}, Modifier.weight(1f).widthIn(min = 0.dp), readOnly = true,
                        label = { Text(if (kind == "once") "Ngày gửi" else "Ngày mỗi năm") }, singleLine = true,
                        trailingIcon = { IconButton(onClick = { showDate = true }) { Icon(Icons.Outlined.CalendarMonth, "Chọn ngày") } })
                    "monthly" -> OutlinedTextField(mday, { mday = it.filter(Char::isDigit).take(2) }, Modifier.weight(1f).widthIn(min = 0.dp),
                        label = { Text("Ngày trong tháng") }, singleLine = true, keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number))
                    else -> Spacer(Modifier.weight(1f))
                }
            }
            if (kind == "weekly") {
                Spacer(Modifier.height(6.dp))
                Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState())) {
                    WEEKDAYS.forEach { (n, l) ->
                        FilterChip(n in weekdays, { if (n in weekdays) weekdays.remove(n) else weekdays.add(n) }, { Text(l) }, Modifier.padding(end = 6.dp))
                    }
                }
            }
            if (kind == "birthday") Text(
                "Mỗi ngày vào giờ này, gửi cho những người có sinh nhật hôm nay (theo ngày sinh Zalo hoặc nhập tay).",
                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(top = 6.dp),
            )
            Spacer(Modifier.height(12.dp))
            SettingRow(Icons.Outlined.Description, "Mẫu tin", templateName.ifEmpty { "Chọn mẫu tin" }, onClick = { pickTemplate = true })
            Spacer(Modifier.height(4.dp))
            Text("Người nhận", style = MaterialTheme.typography.labelLarge)
            SwitchRow(Icons.Outlined.Groups, "Tất cả bạn bè", if (kind == "birthday") "Để trống người nhận = tất cả bạn bè" else null, allFriends) { allFriends = it }
            if (allTags.isNotEmpty()) {
                Text("Theo nhóm/thẻ", style = MaterialTheme.typography.bodySmall)
                Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState())) {
                    allTags.forEach { t -> FilterChip(t in selTags, { if (t in selTags) selTags.remove(t) else selTags.add(t) }, { Text(if (t.any { it.isUpperCase() } || t.contains(' ')) t else "#$t") }, Modifier.padding(end = 6.dp)) }
                }
            }
            val chosen = selContacts.size + selConvs.size
            SettingRow(Icons.Outlined.PersonAdd, "Chọn người/nhóm cụ thể", if (chosen == 0) "Chưa chọn" else "Đã chọn $chosen", onClick = { pickRecipients = true })
            if (chosen > 0) Text(
                (selContacts.values + selConvs.values).joinToString(", "), style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 3, overflow = TextOverflow.Ellipsis,
            )
            SwitchRow(Icons.Outlined.PowerSettingsNew, "Đang bật", null, enabled) { enabled = it }
            error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
            Spacer(Modifier.height(16.dp))
        }
        Button(
            enabled = !saving, modifier = Modifier.fillMaxWidth().padding(16.dp).height(50.dp),
            onClick = {
                saving = true; error = null
                scope.launch {
                    val targets = jo("allFriends" to allFriends, "tags" to selTags.toList(), "contacts" to selContacts.keys.toList(), "convs" to selConvs.keys.toList())
                    runCatching {
                        Core.obj("crm.job_save", jo("acc" to acc, "id" to id, "name" to name, "kind" to kind, "time" to time, "date" to date,
                            "mday" to (mday.toIntOrNull() ?: 1), "weekdays" to weekdays.sorted(), "templateId" to templateId, "targets" to targets, "enabled" to enabled))
                    }.onSuccess { j ->
                        vm.toast(if (j.isNull("nextRun")) "Đã lưu lịch" else "Đã lưu · lần tới ${Fmt.full(j.optLong("nextRun"))}")
                        vm.pop()
                    }.onFailure { error = it.message }
                    saving = false
                }
            },
        ) { if (saving) CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp) else Text("Lưu lịch") }
    }

    if (pickTemplate) TemplatePickerSheet(acc, onDismiss = { pickTemplate = false }) { t ->
        templateId = t.optString("id"); templateName = t.optString("name"); pickTemplate = false
    }
    if (pickRecipients) RecipientPickerSheet(acc, selContacts, selConvs) { pickRecipients = false }
    if (showTime) {
        val parts = time.split(":")
        val st = rememberTimePickerState(parts.getOrNull(0)?.toIntOrNull() ?: 8, parts.getOrNull(1)?.toIntOrNull() ?: 0, is24Hour = true)
        AlertDialog(
            onDismissRequest = { showTime = false },
            confirmButton = { TextButton(onClick = { time = "%02d:%02d".format(st.hour, st.minute); showTime = false }) { Text("Chọn") } },
            dismissButton = { TextButton(onClick = { showTime = false }) { Text("Huỷ") } },
            text = { TimePicker(st) },
        )
    }
    if (showDate) {
        val ds = rememberDatePickerState()
        DatePickerDialog(
            onDismissRequest = { showDate = false },
            confirmButton = {
                TextButton(onClick = {
                    ds.selectedDateMillis?.let { ms ->
                        val f = java.text.SimpleDateFormat("dd/MM/yyyy", java.util.Locale.ROOT).apply { timeZone = java.util.TimeZone.getTimeZone("UTC") }
                        date = f.format(java.util.Date(ms))
                    }
                    showDate = false
                }) { Text("Chọn") }
            },
            dismissButton = { TextButton(onClick = { showDate = false }) { Text("Huỷ") } },
        ) { DatePicker(ds) }
    }
}

/** Wrapping row for chips without the experimental FlowRow API surface. */
@Composable
private fun FlowRowCompat(content: @Composable () -> Unit) {
    Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState())) { content() }
}

@Composable
internal fun TemplatePickerSheet(acc: String, onDismiss: () -> Unit, onPick: (JSONObject) -> Unit) {
    var list by remember { mutableStateOf<List<JSONObject>?>(null) }
    LaunchedEffect(acc) { list = runCatching { Core.arr("crm.templates", jo("acc" to acc)).map { it } }.getOrDefault(emptyList()) }
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Text("Chọn mẫu tin", fontWeight = FontWeight.SemiBold, modifier = Modifier.padding(horizontal = 20.dp))
        val l = list
        if (l != null && l.isEmpty()) Text("Chưa có mẫu. Tạo ở tab Mẫu tin.", Modifier.padding(20.dp))
        LazyColumn(Modifier.fillMaxHeight(0.92f)) {
            items(l ?: emptyList(), key = { it.optString("id") }) { t ->
                Column(Modifier.fillMaxWidth().pressable(onClick = { onPick(t) }).padding(horizontal = 20.dp, vertical = 10.dp)) {
                    Text(t.optString("name"), fontWeight = FontWeight.Medium)
                    Text(t.optString("body").replace('\n', ' ').take(90), style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
        }
        Spacer(Modifier.height(24.dp))
    }
}

@Composable
private fun RecipientPickerSheet(acc: String, contacts: MutableMap<String, String>, convs: MutableMap<String, String>, onDone: () -> Unit) {
    var q by remember { mutableStateOf("") }
    var people by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    var groups by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    LaunchedEffect(q) {
        kotlinx.coroutines.delay(150)
        people = runCatching { Core.arr("contacts.list", jo("acc" to acc, "q" to q)).map { it } }.getOrDefault(emptyList())
        val qq = q.trim().lowercase()
        groups = runCatching { Core.arr("conv.list", jo("acc" to acc)).map { it } }.getOrDefault(emptyList())
            .filter { it.optInt("kind") == 1 && (qq.isEmpty() || it.optString("title").lowercase().contains(qq)) }
    }
    ModalBottomSheet(onDismissRequest = onDone, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Row(Modifier.padding(horizontal = 20.dp), verticalAlignment = Alignment.CenterVertically) {
            Text("Chọn người nhận", fontWeight = FontWeight.SemiBold, modifier = Modifier.weight(1f))
            TextButton(onClick = onDone) { Text("Xong (${contacts.size + convs.size})") }
        }
        OutlinedTextField(q, { q = it }, Modifier.fillMaxWidth().padding(horizontal = 16.dp), singleLine = true,
            placeholder = { Text("Tìm tên") }, leadingIcon = { Icon(Icons.Outlined.Search, null) })
        LazyColumn(Modifier.fillMaxHeight(0.92f)) {
            if (groups.isNotEmpty()) item { SectionTitle("Nhóm") }
            items(groups, key = { "g" + it.optString("id") }) { g ->
                val gid = g.optString("id")
                CheckRow(g.optString("title"), gid in convs) { on -> if (on) convs[gid] = g.optString("title") else convs.remove(gid) }
            }
            item { SectionTitle("Hội viên, nhân sự & bạn bè") }
            items(people.filter { !it.isNull("conv") }, key = { "c" + it.optString("id") }) { c ->
                val cid = c.optString("id")
                CheckRow(c.optString("name"), cid in contacts) { on -> if (on) contacts[cid] = c.optString("name") else contacts.remove(cid) }
            }
        }
        Spacer(Modifier.height(24.dp))
    }
}

@Composable
internal fun CheckRow(title: String, checked: Boolean, onChange: (Boolean) -> Unit) {
    Row(Modifier.fillMaxWidth().pressable(onClick = { onChange(!checked) }).padding(horizontal = 16.dp, vertical = 4.dp), verticalAlignment = Alignment.CenterVertically) {
        Checkbox(checked, onChange)
        Text(title, Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}
