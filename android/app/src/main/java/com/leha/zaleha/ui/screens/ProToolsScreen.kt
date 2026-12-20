@file:OptIn(ExperimentalMaterial3Api::class)

package com.leha.zaleha.ui.screens

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.CalendarMonth
import androidx.compose.material.icons.outlined.CloudUpload
import androidx.compose.material.icons.outlined.Delete
import androidx.compose.material.icons.outlined.Groups
import androidx.compose.material.icons.outlined.History
import androidx.compose.material.icons.outlined.KeyboardArrowDown
import androidx.compose.material.icons.outlined.KeyboardArrowUp
import androidx.compose.material.icons.outlined.Lock
import androidx.compose.material.icons.outlined.PersonSearch
import androidx.compose.material.icons.outlined.Schedule
import androidx.compose.material.icons.outlined.Visibility
import androidx.compose.material.icons.outlined.VisibilityOff
import androidx.compose.material.icons.outlined.Webhook
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.snapshots.SnapshotStateList
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.leha.zaleha.core.Core
import com.leha.zaleha.core.jo
import com.leha.zaleha.core.map
import com.leha.zaleha.ui.AppVM
import com.leha.zaleha.ui.Fmt
import com.leha.zaleha.ui.components.Avatar
import com.leha.zaleha.ui.components.SimpleTopBar
import com.leha.zaleha.ui.components.ZSearchField
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

private fun objSync(method: String, args: JSONObject = JSONObject()): JSONObject =
    (Core.callSync(method, args) as? JSONObject) ?: JSONObject()

/** Internal navigation only — no change to the app Screen enum needed. */
private enum class Tool { HUB, VAULT, DRIP, GROUP, WEBHOOK, DUP, AUDIT, PIN }

private data class DripStepUi(val hours: String, val text: String)
private data class ConvPick(val id: String, val title: String, val avatar: String, val group: Boolean)

private fun fmtHours(h: Double): String =
    if (h == h.toLong().toDouble()) h.toLong().toString() else h.toString().trimEnd('0').trimEnd('.')

/**
 * Parse stored drip steps into editable rows. The stored format is JSON
 * steps:[{delayHours,text}]; a legacy pipe string ("0|text\n24|text") found
 * under steps/stepsText is migrated into rows too, and always saved back as
 * the JSON steps the backend reads.
 */
private fun parseDripSteps(seq: JSONObject): List<DripStepUi> {
    val arr = seq.optJSONArray("steps")
    if (arr != null && arr.length() > 0) {
        return arr.map { DripStepUi(fmtHours(it.optDouble("delayHours", 0.0)), it.optString("text")) }
    }
    val pipe = listOf(seq.optString("steps"), seq.optString("stepsText"))
        .firstOrNull { it.contains("|") }.orEmpty()
    return pipe.lines().filter { it.contains("|") }.map { line ->
        DripStepUi(line.substringBefore("|").trim().ifEmpty { "0" }, line.substringAfter("|").trim())
    }
}

/**
 * Công cụ nâng cao: hub of tool cards, each opening its own guided screen.
 * All config keys / backend calls are the pre-existing ones (cloud.*, drip.*,
 * group.cfg*, webhook.*, crm.dup_scan, audit.list, remind.ics) — UI only.
 */
@Composable
fun ProToolsScreen(vm: AppVM, acc: String) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    var tool by remember { mutableStateOf(Tool.HUB) }
    var status by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    fun run(label: String, block: () -> String) {
        if (busy) return
        scope.launch {
            busy = true; status = "$label…"
            status = runCatching { withContext(Dispatchers.IO) { block() } }
                .getOrElse { "Chưa làm được: ${it.message ?: "lỗi không rõ"}" }
            busy = false
        }
    }
    fun open(t: Tool) { status = ""; tool = t }
    BackHandler(enabled = tool != Tool.HUB) { open(Tool.HUB) }

    // ---- Kho lưu trữ riêng (cloud.*) ----
    var davUrl by remember { mutableStateOf("") }
    var davUser by remember { mutableStateOf("") }
    var davPass by remember { mutableStateOf("") }
    var davEnabled by remember { mutableStateOf(false) }
    var davLoaded by remember { mutableStateOf(false) }
    // ---- Chuỗi chăm sóc (drip.*) ----
    var dripName by remember { mutableStateOf("Chăm sóc hội viên mới") }
    var dripStopOnReply by remember { mutableStateOf(true) }
    val dripSteps = remember { mutableStateListOf<DripStepUi>() }
    var dripSeqId by remember { mutableStateOf("seq1") }
    var dripSeqIndex by remember { mutableIntStateOf(-1) }
    var dripSeqExtra by remember { mutableStateOf(JSONObject()) } // unknown fields of this seq, kept verbatim
    var dripOtherSeqs by remember { mutableStateOf(JSONArray()) } // other sequences, untouched
    var dripEnrollments by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    var dripSaved by remember { mutableStateOf(false) }
    // ---- Quản trị nhóm (group.cfg*) ----
    var welcomeOn by remember { mutableStateOf(false) }
    var welcomeText by remember { mutableStateOf("") }
    var spamOn by remember { mutableStateOf(false) }
    var spamWarn by remember { mutableStateOf("") }
    // ---- Thông báo ra ngoài & lịch (webhook.*, remind.ics) ----
    var hookUrl by remember { mutableStateOf("") }
    var hookUrlTruncated by remember { mutableStateOf(false) } // backend masks long urls with "…"
    var hookKw by remember { mutableStateOf("") }
    var hookOn by remember { mutableStateOf(false) }
    var hookEvents by remember { mutableStateOf(JSONArray().put("keyword")) }
    // ---- Trùng hội viên / Nhật ký ----
    var dupGroups by remember { mutableStateOf<List<JSONObject>?>(null) }
    var auditItems by remember { mutableStateOf<List<JSONObject>?>(null) }

    fun applyDripList(r: JSONObject) {
        val seqs = r.optJSONObject("cfg")?.optJSONArray("seqs") ?: JSONArray()
        val idx = (0 until seqs.length()).firstOrNull { seqs.optJSONObject(it)?.optString("id") == "seq1" }
            ?: if (seqs.length() > 0) 0 else -1
        dripSeqIndex = idx
        dripOtherSeqs = JSONArray().apply {
            for (i in 0 until seqs.length()) if (i != idx) put(seqs.optJSONObject(i))
        }
        val seq = if (idx >= 0) seqs.optJSONObject(idx) else null
        if (seq != null) {
            dripSaved = true
            dripSeqId = seq.optString("id").ifEmpty { "seq1" }
            dripSeqExtra = JSONObject(seq.toString())
            dripName = seq.optString("name").ifEmpty { dripName }
            dripStopOnReply = seq.optBoolean("stopOnReply", true)
            val rows = parseDripSteps(seq)
            dripSteps.clear(); dripSteps.addAll(rows.ifEmpty { listOf(DripStepUi("0", "")) })
        } else if (dripSteps.isEmpty()) {
            dripSteps.addAll(listOf(
                DripStepUi("0", "Chào bạn, cảm ơn bạn đã quan tâm!"),
                DripStepUi("24", "Bạn cần mình tư vấn thêm không ạ?"),
                DripStepUi("72", "Ưu đãi tuần này sắp kết thúc, bạn xem nhé!"),
            ))
        }
        dripEnrollments = r.optJSONArray("enrollments")?.map { it } ?: emptyList()
    }

    LaunchedEffect(acc) {
        withContext(Dispatchers.IO) {
            runCatching { objSync("cloud.cfg", jo("acc" to acc)) }.getOrNull()?.let {
                davUrl = it.optString("webdavUrl"); davUser = it.optString("user")
                davPass = it.optString("pass"); davEnabled = it.optBoolean("enabled"); davLoaded = true
            }
            runCatching { objSync("webhook.cfg", jo("acc" to acc)) }.getOrNull()?.let {
                hookUrl = it.optString("url"); hookUrlTruncated = hookUrl.endsWith("…")
                hookKw = it.optString("keyword"); hookOn = it.optBoolean("enabled")
                it.optJSONArray("events")?.let { e -> if (e.length() > 0) hookEvents = e }
            }
            runCatching { objSync("group.cfg", jo("acc" to acc)) }.getOrNull()?.let {
                welcomeOn = it.optBoolean("welcomeOn"); welcomeText = it.optString("welcomeText")
                spamOn = it.optBoolean("antispamOn"); spamWarn = it.optString("antispamWarn")
            }
            runCatching { objSync("drip.list", jo("acc" to acc)) }.getOrNull()?.let { applyDripList(it) }
        }
    }

    fun saveGroup(on: Boolean? = null, spam: Boolean? = null, msg: String = "Đã lưu cài đặt quản trị nhóm") {
        val w = on ?: welcomeOn; val s = spam ?: spamOn
        run("Đang lưu") {
            objSync("group.cfg_save", jo("acc" to acc, "welcomeOn" to w, "welcomeText" to welcomeText,
                "antispamOn" to s, "antispamWarn" to spamWarn))
            msg
        }
    }
    fun saveHook(enabled: Boolean, msg: String): String {
        val args = jo("acc" to acc, "enabled" to enabled, "keyword" to hookKw, "events" to hookEvents)
        // Never overwrite the stored address with the shortened display copy.
        if (!hookUrlTruncated || !hookUrl.endsWith("…")) args.put("url", hookUrl.trim())
        objSync("webhook.save", args)
        return msg
    }

    Column(Modifier.fillMaxSize()) {
        SimpleTopBar(
            when (tool) {
                Tool.HUB -> "Công cụ nâng cao"; Tool.VAULT -> "Kho lưu trữ riêng"
                Tool.DRIP -> "Chuỗi chăm sóc tự động"; Tool.GROUP -> "Quản trị nhóm"
                Tool.WEBHOOK -> "Thông báo ra ngoài & lịch"; Tool.DUP -> "Trùng hội viên giữa các nick"
                Tool.AUDIT -> "Nhật ký tự động hoá"; Tool.PIN -> "Khoá hội thoại bằng mã PIN"
            },
            onBack = { if (tool == Tool.HUB) vm.pop() else open(Tool.HUB) },
        )
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(horizontal = 16.dp, vertical = 12.dp)) {
            if (status.isNotEmpty()) {
                Surface(color = MaterialTheme.colorScheme.primaryContainer, shape = RoundedCornerShape(12.dp),
                    modifier = Modifier.fillMaxWidth().padding(bottom = 12.dp)) {
                    Row(Modifier.padding(horizontal = 14.dp, vertical = 10.dp), verticalAlignment = Alignment.CenterVertically) {
                        if (busy) { CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp); Spacer(Modifier.width(10.dp)) }
                        Text(status, style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onPrimaryContainer)
                    }
                }
            }
            when (tool) {
                Tool.HUB -> Hub(
                    vaultStatus = when { !davLoaded -> "Đang tải…"; davUrl.isBlank() -> "Chưa cấu hình"
                        davEnabled -> "Đang bật"; else -> "Chưa bật" },
                    vaultOn = davEnabled, vaultToggle = { on ->
                        davEnabled = on
                        run("Đang lưu") { objSync("cloud.save", jo("acc" to acc, "enabled" to on))
                            if (on) "Đã bật kho lưu trữ riêng" else "Đã tắt kho lưu trữ riêng" }
                    },
                    dripStatus = when { dripEnrollments.any { it.optString("status") == "active" } ->
                            "Đang chăm sóc ${dripEnrollments.count { it.optString("status") == "active" }} hội viên"
                        dripSaved -> "Đã sẵn sàng"; else -> "Chưa cấu hình" },
                    groupStatus = when { welcomeOn && spamOn -> "Đang bật chào + chống spam"
                        welcomeOn -> "Đang bật chào thành viên"; spamOn -> "Đang bật chống spam"; else -> "Chưa bật" },
                    hookStatus = when { hookUrl.isBlank() -> "Chưa cấu hình"; hookOn -> "Đang bật"; else -> "Chưa bật" },
                    hookOn = hookOn, hookToggle = { on ->
                        hookOn = on
                        run("Đang lưu") { saveHook(on, if (on) "Đã bật thông báo ra ngoài" else "Đã tắt thông báo ra ngoài") }
                    },
                    open = ::open,
                )
                Tool.VAULT -> VaultDetail(
                    url = davUrl, onUrl = { davUrl = it }, user = davUser, onUser = { davUser = it },
                    pass = davPass, onPass = { davPass = it }, enabled = davEnabled,
                    onEnabled = { davEnabled = it }, busy = busy,
                    onSave = { run("Đang lưu") {
                        val args = jo("acc" to acc, "enabled" to davEnabled, "webdavUrl" to davUrl.trim(), "user" to davUser.trim())
                        if (davPass != "••••••") args.put("pass", davPass) // mask = keep stored password
                        objSync("cloud.save", args); "Đã lưu. Từ giờ file lưu vào My Documents sẽ được sao lưu lên kho riêng của bạn."
                    } },
                    onTest = { run("Đang kiểm tra kết nối") {
                        val args = jo("acc" to acc, "enabled" to davEnabled, "webdavUrl" to davUrl.trim(), "user" to davUser.trim())
                        if (davPass != "••••••") args.put("pass", davPass)
                        objSync("cloud.save", args)
                        val r = objSync("cloud.test", jo("acc" to acc))
                        if (r.optBoolean("ok")) "Kết nối tốt — kho lưu trữ đã sẵn sàng."
                        else "Chưa kết nối được. Kiểm tra lại địa chỉ, tên đăng nhập và mật khẩu rồi thử lại."
                    } },
                )
                Tool.DRIP -> DripDetail(
                    acc = acc, name = dripName, onName = { dripName = it },
                    stopOnReply = dripStopOnReply, onStopOnReply = { dripStopOnReply = it },
                    steps = dripSteps, enrollments = dripEnrollments, busy = busy,
                    onSave = { run("Đang lưu chuỗi") {
                        val steps = JSONArray()
                        dripSteps.filter { it.text.isNotBlank() }.forEach { s ->
                            steps.put(JSONObject().put("delayHours",
                                s.hours.replace(',', '.').toDoubleOrNull() ?: 0.0).put("text", s.text.trim()))
                        }
                        require(steps.length() > 0) { "Hãy nhập nội dung cho ít nhất một tin nhắn" }
                        val seq = JSONObject(dripSeqExtra.toString())
                            .put("id", dripSeqId).put("name", dripName.trim().ifEmpty { "Chăm sóc hội viên mới" })
                            .put("stopOnReply", dripStopOnReply).put("steps", steps)
                        seq.remove("stepsText")
                        val all = JSONArray()
                        val insertAt = if (dripSeqIndex in 0..dripOtherSeqs.length()) dripSeqIndex else dripOtherSeqs.length()
                        for (i in 0..dripOtherSeqs.length()) {
                            if (i == insertAt) all.put(seq)
                            if (i < dripOtherSeqs.length()) all.put(dripOtherSeqs.optJSONObject(i))
                        }
                        objSync("drip.save", jo("acc" to acc, "seqs" to all))
                        dripSaved = true
                        "Đã lưu chuỗi “${seq.optString("name")}” gồm ${steps.length()} tin nhắn."
                    } },
                    onEnroll = { pick -> run("Đang thêm ${pick.title} vào chuỗi") {
                        objSync("drip.enroll", jo("acc" to acc, "conv" to pick.id, "seq" to dripSeqId))
                        applyDripList(objSync("drip.list", jo("acc" to acc)))
                        "Đã thêm ${pick.title}. Tin đầu tiên sẽ gửi theo thời gian chờ ở bước 1."
                    } },
                    onStop = { conv, title -> run("Đang dừng chăm sóc $title") {
                        objSync("drip.stop", jo("acc" to acc, "conv" to conv))
                        applyDripList(objSync("drip.list", jo("acc" to acc)))
                        "Đã dừng chuỗi chăm sóc cho $title."
                    } },
                )
                Tool.GROUP -> GroupDetail(
                    welcomeOn = welcomeOn, onWelcome = { welcomeOn = it },
                    welcomeText = welcomeText, onWelcomeText = { welcomeText = it },
                    spamOn = spamOn, onSpam = { spamOn = it },
                    spamWarn = spamWarn, onSpamWarn = { spamWarn = it }, busy = busy,
                    onSave = { saveGroup() },
                )
                Tool.WEBHOOK -> WebhookDetail(
                    url = hookUrl, onUrl = { hookUrl = it; if (!it.endsWith("…")) hookUrlTruncated = false },
                    urlTruncated = hookUrlTruncated,
                    keyword = hookKw, onKeyword = { hookKw = it },
                    enabled = hookOn, onEnabled = { hookOn = it }, busy = busy,
                    onSave = { run("Đang lưu") { saveHook(hookOn, "Đã lưu cài đặt thông báo ra ngoài.") } },
                    onTest = { run("Đang gửi thử") {
                        saveHook(hookOn, "")
                        val r = objSync("webhook.test", jo("acc" to acc))
                        if (r.optBoolean("ok")) "Gửi thử thành công — nơi nhận đã nhận được tin."
                        else "Chưa gửi được. Kiểm tra lại địa chỉ nhận tin rồi thử lại."
                    } },
                    onIcs = { run("Đang tạo file lịch") {
                        val f = File(ctx.cacheDir, "zaleha-nhac-viec.ics")
                        val r = objSync("remind.ics", jo("acc" to acc, "dest" to f.absolutePath))
                        "Đã tạo file lịch với ${r.optInt("count")} nhắc việc. Mở file zaleha-nhac-viec.ics để thêm vào lịch điện thoại."
                    } },
                )
                Tool.DUP -> DupDetail(groups = dupGroups, busy = busy, onScan = {
                    run("Đang quét các nick") {
                        val r = objSync("crm.dup_scan", jo())
                        dupGroups = r.optJSONArray("groups")?.map { it } ?: emptyList()
                        if (dupGroups!!.isEmpty()) "Không thấy hội viên nào trùng giữa các nick."
                        else "Tìm thấy ${dupGroups!!.size} nhóm hội viên có thể là cùng một người."
                    }
                })
                Tool.AUDIT -> AuditDetail(items = auditItems, busy = busy, onLoad = {
                    run("Đang tải nhật ký") {
                        val r = objSync("audit.list", jo("acc" to acc))
                        auditItems = r.optJSONArray("items")?.map { it } ?: emptyList()
                        "Đã tải ${auditItems!!.size} hoạt động gần nhất."
                    }
                })
                Tool.PIN -> PinGuide()
            }
            Spacer(Modifier.height(28.dp))
            if (tool == Tool.HUB) Text("by Le Ha", style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.align(Alignment.CenterHorizontally))
        }
    }
}

// ---------------------------------------------------------------- hub cards

@Composable
private fun StatusChip(text: String, on: Boolean) {
    val cs = MaterialTheme.colorScheme
    Surface(color = if (on) cs.primaryContainer else cs.surfaceVariant, shape = RoundedCornerShape(50)) {
        Text(text, style = MaterialTheme.typography.labelSmall, fontWeight = FontWeight.SemiBold,
            color = if (on) cs.onPrimaryContainer else cs.onSurfaceVariant,
            modifier = Modifier.padding(horizontal = 10.dp, vertical = 4.dp), maxLines = 1)
    }
}

@Composable
private fun ToolCard(icon: ImageVector, title: String, desc: String, status: String, statusOn: Boolean,
                     toggle: Boolean? = null, onToggle: ((Boolean) -> Unit)? = null, onClick: () -> Unit) {
    Card(onClick = onClick, modifier = Modifier.fillMaxWidth().padding(bottom = 12.dp),
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surface),
        elevation = CardDefaults.cardElevation(defaultElevation = 1.dp)) {
        Row(Modifier.padding(16.dp), verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.size(48.dp).clip(CircleShape).background(MaterialTheme.colorScheme.primaryContainer),
                contentAlignment = Alignment.Center) {
                Icon(icon, null, tint = MaterialTheme.colorScheme.onPrimaryContainer)
            }
            Spacer(Modifier.width(14.dp))
            Column(Modifier.weight(1f)) {
                Text(title, style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold)
                Text(desc, style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(vertical = 4.dp))
                StatusChip(status, statusOn)
            }
            if (toggle != null && onToggle != null) {
                Column(horizontalAlignment = Alignment.CenterHorizontally) {
                    Switch(checked = toggle, onCheckedChange = onToggle)
                    Text(if (toggle) "Đang bật" else "Đang tắt", style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            } else {
                Icon(Icons.AutoMirrored.Filled.KeyboardArrowRight, "Mở",
                    tint = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
    }
}

@Composable
private fun Hub(vaultStatus: String, vaultOn: Boolean, vaultToggle: (Boolean) -> Unit,
                dripStatus: String, groupStatus: String,
                hookStatus: String, hookOn: Boolean, hookToggle: (Boolean) -> Unit, open: (Tool) -> Unit) {
    Text("Các công cụ giúp bạn chăm sóc hội viên, quản trị nhóm và lưu trữ an toàn hơn. Chạm vào một công cụ để xem hướng dẫn và cài đặt.",
        style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier.padding(bottom = 16.dp))
    ToolCard(Icons.Outlined.CloudUpload, "Kho lưu trữ riêng",
        "Sao lưu file trong My Documents lên kho riêng của bạn", vaultStatus, vaultOn,
        toggle = vaultOn, onToggle = vaultToggle) { open(Tool.VAULT) }
    ToolCard(Icons.Outlined.Schedule, "Chuỗi chăm sóc tự động",
        "Tự gửi tin chăm sóc hội viên theo lịch bạn đặt", dripStatus,
        dripStatus.startsWith("Đang")) { open(Tool.DRIP) }
    ToolCard(Icons.Outlined.Groups, "Quản trị nhóm",
        "Chào thành viên mới và nhắc khi có người đăng link quảng cáo", groupStatus,
        groupStatus.startsWith("Đang")) { open(Tool.GROUP) }
    ToolCard(Icons.Outlined.Webhook, "Thông báo ra ngoài & lịch",
        "Báo về bảng tính, Telegram… khi hội viên nhắn từ khoá quan trọng", hookStatus, hookOn,
        toggle = hookOn, onToggle = hookToggle) { open(Tool.WEBHOOK) }
    ToolCard(Icons.Outlined.PersonSearch, "Trùng hội viên giữa các nick",
        "Tìm hội viên có thể đang được chăm sóc ở nhiều nick cùng lúc", "Chạm để quét", false) { open(Tool.DUP) }
    ToolCard(Icons.Outlined.History, "Nhật ký tự động hoá",
        "Xem lại những việc app đã tự làm thay bạn", "Chạm để xem", false) { open(Tool.AUDIT) }
    ToolCard(Icons.Outlined.Lock, "Khoá hội thoại bằng mã PIN",
        "Khoá riêng từng cuộc trò chuyện quan trọng", "Hướng dẫn", false) { open(Tool.PIN) }
}

// ------------------------------------------------------------- shared pieces

@Composable
private fun GuideText(text: String) {
    Text(text, style = MaterialTheme.typography.bodyMedium,
        color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(bottom = 14.dp))
}

@Composable
private fun CardBox(content: @Composable ColumnScope.() -> Unit) {
    Card(Modifier.fillMaxWidth().padding(bottom = 14.dp),
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surface),
        elevation = CardDefaults.cardElevation(defaultElevation = 1.dp)) {
        Column(Modifier.padding(16.dp), content = content)
    }
}

@Composable
private fun ToggleRow(title: String, desc: String, checked: Boolean, onChange: (Boolean) -> Unit) {
    Row(Modifier.fillMaxWidth().clickable { onChange(!checked) }.padding(vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.bodyLarge, fontWeight = FontWeight.Medium)
            Text(desc, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        Spacer(Modifier.width(12.dp))
        Column(horizontalAlignment = Alignment.CenterHorizontally) {
            Switch(checked = checked, onCheckedChange = onChange)
            Text(if (checked) "Đang bật" else "Đang tắt", style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

@Composable
private fun Field(value: String, onChange: (String) -> Unit, label: String, hint: String? = null,
                  singleLine: Boolean = true, password: Boolean = false, number: Boolean = false,
                  modifier: Modifier = Modifier.fillMaxWidth().padding(top = 10.dp)) {
    var show by remember { mutableStateOf(false) }
    OutlinedTextField(value, onChange, label = { Text(label) },
        supportingText = hint?.let { { Text(it) } },
        singleLine = singleLine, minLines = if (singleLine) 1 else 2,
        keyboardOptions = KeyboardOptions(keyboardType = when {
            password -> KeyboardType.Password; number -> KeyboardType.Decimal; else -> KeyboardType.Text }),
        visualTransformation = if (password && !show) PasswordVisualTransformation() else VisualTransformation.None,
        trailingIcon = if (password) ({ IconButton(onClick = { show = !show }) {
            Icon(if (show) Icons.Outlined.VisibilityOff else Icons.Outlined.Visibility,
                if (show) "Ẩn mật khẩu" else "Hiện mật khẩu") } }) else null,
        modifier = modifier)
}

// ------------------------------------------------------------ kho lưu trữ

@Composable
private fun VaultDetail(url: String, onUrl: (String) -> Unit, user: String, onUser: (String) -> Unit,
                        pass: String, onPass: (String) -> Unit, enabled: Boolean, onEnabled: (Boolean) -> Unit,
                        busy: Boolean, onSave: () -> Unit, onTest: () -> Unit) {
    GuideText("File bạn lưu vào My Documents sẽ được sao lưu thêm lên kho lưu trữ riêng của bạn (ví dụ Nextcloud của công ty), " +
        "để không mất khi đổi máy. Bạn chỉ cần nhập thông tin kho một lần ở dưới.")
    CardBox {
        ToggleRow("Sao lưu lên kho riêng",
            if (url.isBlank()) "Nhập thông tin kho ở dưới rồi bật công tắc này" else "File mới trong My Documents sẽ được sao lưu tự động",
            enabled, onEnabled)
        HorizontalDivider(Modifier.padding(vertical = 8.dp))
        Text("Thông tin kho lưu trữ", style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold)
        Field(url, onUrl, "Địa chỉ kho lưu trữ",
            "Địa chỉ dạng https://… do nơi cung cấp kho cấp cho bạn")
        Field(user, onUser, "Tên đăng nhập", "Tên đăng nhập vào kho lưu trữ")
        Field(pass, onPass, "Mật khẩu",
            if (pass == "••••••") "Đã có mật khẩu lưu sẵn — để nguyên nếu không đổi" else "Mật khẩu đăng nhập kho (nên dùng mật khẩu ứng dụng riêng nếu kho có hỗ trợ)",
            password = true)
        Row(Modifier.padding(top = 16.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Button(onClick = onSave, enabled = !busy && url.isNotBlank(), modifier = Modifier.weight(1f)) {
                Text("Lưu cài đặt") }
            OutlinedButton(onClick = onTest, enabled = !busy && url.isNotBlank(), modifier = Modifier.weight(1f)) {
                Text("Kiểm tra kết nối") }
        }
        Text("Kiểm tra kết nối sẽ lưu thông tin ở trên trước, rồi thử kết nối tới kho của bạn.",
            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(top = 8.dp))
    }
    CardBox {
        Text("Cách dùng", style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold)
        Text("1. Nhấn giữ một tin nhắn có file hoặc ảnh, chọn “Lưu vào My Documents”.\n" +
            "2. File sẽ được sao lưu lên kho riêng khi có mạng; file lớn tải dở dang sẽ tự tải tiếp.\n" +
            "File được mã hoá trước khi rời khỏi điện thoại, chỉ bạn mới đọc được.",
            style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(top = 6.dp))
    }
}

// ------------------------------------------------------------ chuỗi chăm sóc

@Composable
private fun DripDetail(acc: String, name: String, onName: (String) -> Unit,
                       stopOnReply: Boolean, onStopOnReply: (Boolean) -> Unit,
                       steps: SnapshotStateList<DripStepUi>, enrollments: List<JSONObject>, busy: Boolean,
                       onSave: () -> Unit, onEnroll: (ConvPick) -> Unit, onStop: (String, String) -> Unit) {
    GuideText("Đặt sẵn một chuỗi tin nhắn, app sẽ tự gửi cho hội viên theo đúng thời gian chờ. " +
        "Ví dụ: chào ngay khi hội viên quan tâm, hôm sau hỏi thăm, vài ngày sau gửi ưu đãi.")
    CardBox {
        Text("Chuỗi tin nhắn", style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold)
        Field(name, onName, "Tên chuỗi", "Tên để bạn dễ nhớ, hội viên không nhìn thấy tên này")
        steps.forEachIndexed { i, step ->
            Surface(color = MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.45f),
                shape = RoundedCornerShape(12.dp), modifier = Modifier.fillMaxWidth().padding(top = 12.dp)) {
                Column(Modifier.padding(12.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text("Tin nhắn ${i + 1}", style = MaterialTheme.typography.titleSmall,
                            fontWeight = FontWeight.SemiBold, modifier = Modifier.weight(1f))
                        IconButton(onClick = { if (i > 0) { steps[i] = steps[i - 1]; steps[i - 1] = step } },
                            enabled = i > 0, modifier = Modifier.size(36.dp)) {
                            Icon(Icons.Outlined.KeyboardArrowUp, "Đưa tin này lên trước") }
                        IconButton(onClick = { if (i < steps.lastIndex) { steps[i] = steps[i + 1]; steps[i + 1] = step } },
                            enabled = i < steps.lastIndex, modifier = Modifier.size(36.dp)) {
                            Icon(Icons.Outlined.KeyboardArrowDown, "Đưa tin này xuống sau") }
                        IconButton(onClick = { if (steps.size > 1) steps.removeAt(i) },
                            enabled = steps.size > 1, modifier = Modifier.size(36.dp)) {
                            Icon(Icons.Outlined.Delete, "Xoá tin này") }
                    }
                    Row(verticalAlignment = Alignment.Top) {
                        Field(step.hours, { v -> steps[i] = step.copy(hours = v.filter { c -> c.isDigit() || c == '.' || c == ',' }) },
                            "Chờ (giờ)", if (i == 0) "0 = gửi ngay" else "Tính từ tin trước",
                            number = true, modifier = Modifier.width(120.dp).padding(top = 8.dp))
                        Spacer(Modifier.width(10.dp))
                        Field(step.text, { v -> steps[i] = step.copy(text = v) },
                            "Nội dung tin nhắn", null, singleLine = false,
                            modifier = Modifier.weight(1f).padding(top = 8.dp))
                    }
                }
            }
        }
        TextButton(onClick = { steps.add(DripStepUi("24", "")) }, modifier = Modifier.padding(top = 6.dp)) {
            Icon(Icons.Outlined.Add, null); Spacer(Modifier.width(6.dp)); Text("Thêm tin nhắn vào chuỗi")
        }
        HorizontalDivider(Modifier.padding(vertical = 8.dp))
        ToggleRow("Dừng khi hội viên trả lời",
            "Hội viên nhắn lại là chuỗi tự dừng, để bạn tự trò chuyện tiếp", stopOnReply, onStopOnReply)
        Button(onClick = onSave, enabled = !busy, modifier = Modifier.fillMaxWidth().padding(top = 10.dp)) {
            Text("Lưu chuỗi chăm sóc") }
    }

    // ---- chọn hội viên từ danh sách hội thoại thật ----
    var query by remember { mutableStateOf("") }
    var convs by remember { mutableStateOf<List<ConvPick>?>(null) }
    var picked by remember { mutableStateOf<ConvPick?>(null) }
    LaunchedEffect(acc) {
        convs = runCatching {
            Core.arr("conv.list", jo("acc" to acc, "filter" to "all", "offset" to 0, "limit" to 300)).map {
                ConvPick(it.optString("id"), it.optString("title").ifEmpty { "Hội thoại" },
                    it.optString("avatar"), it.optString("id").startsWith("g_") || it.optInt("kind") == 1)
            }.filter { it.id.isNotEmpty() }
        }.getOrDefault(emptyList())
    }
    CardBox {
        Text("Thêm hội viên vào chuỗi", style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold)
        Text("Chọn hội viên từ danh sách hội thoại của bạn. Hãy lưu chuỗi ở trên trước khi thêm hội viên.",
            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(top = 4.dp, bottom = 10.dp))
        ZSearchField(query, { query = it }, "Tìm hội viên hoặc nhóm theo tên")
        val shown = convs.orEmpty().filter {
            query.isBlank() || Fmt.fold(it.title).contains(Fmt.fold(query))
        }.take(30)
        when {
            convs == null -> Row(Modifier.padding(vertical = 16.dp), verticalAlignment = Alignment.CenterVertically) {
                CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
                Spacer(Modifier.width(10.dp)); Text("Đang tải danh sách hội thoại…") }
            shown.isEmpty() -> Text("Không thấy hội thoại nào khớp. Thử tìm bằng tên khác.",
                style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(vertical = 14.dp))
            else -> Column(Modifier.padding(top = 6.dp)) {
                shown.forEach { c ->
                    val selected = picked?.id == c.id
                    Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp))
                        .background(if (selected) MaterialTheme.colorScheme.primaryContainer
                            else MaterialTheme.colorScheme.surface)
                        .clickable { picked = if (selected) null else c }
                        .padding(horizontal = 8.dp, vertical = 8.dp),
                        verticalAlignment = Alignment.CenterVertically) {
                        Avatar(c.title, c.id, 40.dp, group = c.group, url = c.avatar, acc = acc)
                        Spacer(Modifier.width(12.dp))
                        Column(Modifier.weight(1f)) {
                            Text(c.title, style = MaterialTheme.typography.bodyLarge, maxLines = 1,
                                overflow = TextOverflow.Ellipsis)
                            Text(if (c.group) "Nhóm" else "Hội viên", style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                        if (selected) Icon(Icons.Filled.Check, "Đã chọn",
                            tint = MaterialTheme.colorScheme.primary)
                    }
                }
                if ((convs?.size ?: 0) > shown.size && query.isBlank())
                    Text("Đang hiện ${shown.size} hội thoại gần nhất — gõ tên để tìm hội viên khác.",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(top = 8.dp))
            }
        }
        Button(onClick = { picked?.let(onEnroll) }, enabled = !busy && picked != null,
            modifier = Modifier.fillMaxWidth().padding(top = 12.dp)) {
            Text(if (picked == null) "Chọn một hội viên ở trên" else "Bắt đầu chăm sóc ${picked!!.title}")
        }
    }

    // ---- hội viên đang trong chuỗi ----
    val titleOf = remember(convs) { convs.orEmpty().associate { it.id to it.title } }
    CardBox {
        Text("Hội viên đang được chăm sóc", style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold)
        val active = enrollments.filter { it.optString("status") == "active" }
        if (active.isEmpty()) {
            Text("Chưa có hội viên nào trong chuỗi. Thêm hội viên ở mục trên để bắt đầu.",
                style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(top = 6.dp))
        } else active.forEach { e ->
            val conv = e.optString("conv")
            val title = titleOf[conv] ?: "Hội viên"
            val nextAt = e.optLong("nextAt")
            Row(Modifier.fillMaxWidth().padding(top = 10.dp), verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Text(title, style = MaterialTheme.typography.bodyLarge, maxLines = 1,
                        overflow = TextOverflow.Ellipsis)
                    Text("Sắp gửi tin nhắn ${e.optInt("step") + 1}" +
                        if (nextAt > 0) " · lúc ${SimpleDateFormat("HH:mm dd/MM", Locale("vi")).format(Date(nextAt))}" else "",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                OutlinedButton(onClick = { onStop(conv, title) }, enabled = !busy) { Text("Dừng") }
            }
        }
        val done = enrollments.count { it.optString("status") != "active" }
        if (done > 0) Text("Đã kết thúc: $done lượt (hội viên đã trả lời, đã gửi hết chuỗi hoặc bạn đã dừng).",
            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(top = 10.dp))
    }
}

// ------------------------------------------------------------ quản trị nhóm

@Composable
private fun GroupDetail(welcomeOn: Boolean, onWelcome: (Boolean) -> Unit,
                        welcomeText: String, onWelcomeText: (String) -> Unit,
                        spamOn: Boolean, onSpam: (Boolean) -> Unit,
                        spamWarn: String, onSpamWarn: (String) -> Unit,
                        busy: Boolean, onSave: () -> Unit) {
    GuideText("App tự chào thành viên mới và tự nhắc khi có người đăng link quảng cáo trong các nhóm của bạn.")
    CardBox {
        ToggleRow("Chào thành viên mới", "Tự gửi lời chào khi có người vừa vào nhóm", welcomeOn, onWelcome)
        if (welcomeOn) Field(welcomeText, onWelcomeText, "Lời chào",
            "Viết {ten} ở chỗ muốn chèn tên người mới, ví dụ: Chào {ten} đã tham gia nhóm!",
            singleLine = false)
    }
    CardBox {
        ToggleRow("Nhắc khi có link quảng cáo",
            "Tự nhắc người đăng link trong nhóm, mỗi người tối đa một lần mỗi giờ", spamOn, onSpam)
        if (spamOn) Field(spamWarn, onSpamWarn, "Lời nhắc", "Nội dung app sẽ gửi để nhắc người đăng link",
            singleLine = false)
    }
    Button(onClick = onSave, enabled = !busy, modifier = Modifier.fillMaxWidth()) {
        Text("Lưu cài đặt quản trị nhóm") }
    Text("Muốn xem thành viên nào lâu chưa hoạt động: mở nhóm, vào Thông tin nhóm, chọn Thành viên.",
        style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier.padding(top = 12.dp))
}

// -------------------------------------------------- thông báo ra ngoài & lịch

@Composable
private fun WebhookDetail(url: String, onUrl: (String) -> Unit, urlTruncated: Boolean,
                          keyword: String, onKeyword: (String) -> Unit,
                          enabled: Boolean, onEnabled: (Boolean) -> Unit, busy: Boolean,
                          onSave: () -> Unit, onTest: () -> Unit, onIcs: () -> Unit) {
    GuideText("Khi hội viên nhắn một từ khoá quan trọng (ví dụ “đặt hàng”), app báo ngay về nơi bạn chọn — " +
        "bảng tính, Telegram, hoặc hệ thống tự động của công ty — để bạn không bỏ sót hội viên.")
    CardBox {
        ToggleRow("Báo ra ngoài khi có từ khoá", "Tắt công tắc này là app ngừng gửi báo, cài đặt vẫn được giữ",
            enabled, onEnabled)
        HorizontalDivider(Modifier.padding(vertical = 8.dp))
        Field(url, onUrl, "Địa chỉ nhận báo",
            if (urlTruncated) "Địa chỉ đã lưu đang hiện rút gọn. Để nguyên nếu không đổi; muốn đổi thì xoá và nhập lại đầy đủ."
            else "Địa chỉ dạng https://… do bảng tính, Telegram hoặc hệ thống của bạn cấp")
        Field(keyword, onKeyword, "Từ khoá cần báo",
            "Ví dụ: đặt hàng. Để trống nếu muốn báo mọi tin nhắn mới")
        Row(Modifier.padding(top = 16.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Button(onClick = onSave, enabled = !busy && url.isNotBlank(), modifier = Modifier.weight(1f)) {
                Text("Lưu cài đặt") }
            OutlinedButton(onClick = onTest, enabled = !busy && url.isNotBlank(), modifier = Modifier.weight(1f)) {
                Text("Gửi thử") }
        }
        Text("Gửi thử sẽ lưu cài đặt ở trên trước, rồi gửi một tin kiểm tra tới địa chỉ nhận báo.",
            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(top = 8.dp))
    }
    CardBox {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Icon(Icons.Outlined.CalendarMonth, null, tint = MaterialTheme.colorScheme.primary)
            Spacer(Modifier.width(10.dp))
            Text("Nhắc việc vào lịch điện thoại", style = MaterialTheme.typography.titleSmall,
                fontWeight = FontWeight.SemiBold)
        }
        Text("Tạo file lịch từ các nhắc việc của bạn, rồi mở file để thêm vào lịch điện thoại.",
            style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(top = 6.dp))
        OutlinedButton(onClick = onIcs, enabled = !busy, modifier = Modifier.fillMaxWidth().padding(top = 12.dp)) {
            Text("Tạo file lịch (.ics)") }
    }
}

// ------------------------------------------------------------ trùng hội viên

@Composable
private fun DupDetail(groups: List<JSONObject>?, busy: Boolean, onScan: () -> Unit) {
    GuideText("Nếu bạn dùng nhiều nick, cùng một hội viên có thể đang được chăm sóc ở nhiều nơi. " +
        "Quét để xem những hội viên có thể là cùng một người, rồi quyết định nick nào tiếp tục chăm sóc.")
    Button(onClick = onScan, enabled = !busy, modifier = Modifier.fillMaxWidth()) {
        Text(if (groups == null) "Quét trùng hội viên" else "Quét lại") }
    when {
        groups == null -> Text("Chưa quét lần nào. Bấm nút trên để bắt đầu, chỉ mất vài giây.",
            style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(top = 14.dp))
        groups.isEmpty() -> CardBox {
            Text("Không thấy hội viên nào trùng giữa các nick. Tốt rồi!",
                style = MaterialTheme.typography.bodyMedium) }
        else -> groups.forEachIndexed { gi, g ->
            CardBox {
                Text("Nhóm ${gi + 1} — có thể là cùng một hội viên", style = MaterialTheme.typography.titleSmall,
                    fontWeight = FontWeight.SemiBold)
                (g.optJSONArray("people")?.map { it } ?: emptyList()).forEach { p ->
                    Row(Modifier.padding(top = 10.dp), verticalAlignment = Alignment.CenterVertically) {
                        Avatar(p.optString("name").ifEmpty { "Hội viên" }, p.optString("id"), 40.dp)
                        Spacer(Modifier.width(12.dp))
                        Column {
                            Text(p.optString("name").ifEmpty { "Chưa có tên" },
                                style = MaterialTheme.typography.bodyLarge)
                            Text(listOf(p.optString("phone").ifEmpty { "Ẩn số" },
                                "nick ${p.optString("accLabel")}").joinToString(" · "),
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                    }
                }
            }
        }
    }
}

// ------------------------------------------------------------ nhật ký

private fun auditLabel(action: String): String = when (action) {
    "drip.save" -> "Đã lưu chuỗi chăm sóc"; "drip.enroll" -> "Đã thêm hội viên vào chuỗi chăm sóc"
    "drip.send" -> "Đã gửi tin chăm sóc tự động"; "drip.stop_reply" -> "Chuỗi chăm sóc tự dừng vì hội viên trả lời"
    "webhook.save" -> "Đã lưu cài đặt báo ra ngoài"; "webhook.fire" -> "Đã báo ra ngoài"
    "cloud.cfg" -> "Đã lưu cài đặt kho lưu trữ"; "cloud.upload" -> "Đã sao lưu file lên kho riêng"
    "group.antispam_warn" -> "Đã nhắc thành viên đăng link"
    "conv.lock_set" -> "Đã khoá một hội thoại"; "conv.unlock_remove" -> "Đã bỏ khoá một hội thoại"
    "conv.unlock_fail" -> "Có lần nhập sai mã PIN khoá hội thoại"
    else -> "Hoạt động tự động"
}

@Composable
private fun AuditDetail(items: List<JSONObject>?, busy: Boolean, onLoad: () -> Unit) {
    GuideText("Mọi việc app tự làm thay bạn — gửi tin chăm sóc, báo ra ngoài, sao lưu file, nhắc thành viên nhóm — đều được ghi lại ở đây.")
    LaunchedEffect(Unit) { if (items == null) onLoad() }
    OutlinedButton(onClick = onLoad, enabled = !busy, modifier = Modifier.fillMaxWidth()) {
        Text("Tải lại nhật ký") }
    when {
        items == null -> Text("Đang tải…", style = MaterialTheme.typography.bodyMedium,
            modifier = Modifier.padding(top = 14.dp))
        items.isEmpty() -> CardBox {
            Text("Chưa có hoạt động tự động nào. Khi bạn bật các công cụ ở màn hình trước, " +
                "những việc app tự làm sẽ hiện ở đây.", style = MaterialTheme.typography.bodyMedium) }
        else -> CardBox {
            items.take(100).forEachIndexed { i, it ->
                if (i > 0) HorizontalDivider(Modifier.padding(vertical = 10.dp))
                Row(verticalAlignment = Alignment.Top) {
                    Icon(Icons.Outlined.History, null, Modifier.size(20.dp).padding(top = 2.dp),
                        tint = MaterialTheme.colorScheme.onSurfaceVariant)
                    Spacer(Modifier.width(12.dp))
                    Column(Modifier.weight(1f)) {
                        Text(auditLabel(it.optString("action")), style = MaterialTheme.typography.bodyLarge)
                        val detail = it.optString("detail")
                        val ts = it.optLong("ts")
                        Text(listOfNotNull(
                            if (ts > 0) SimpleDateFormat("HH:mm dd/MM/yyyy", Locale("vi")).format(Date(ts)) else null,
                            detail.ifBlank { null },
                            if (it.optBoolean("ok", true)) null else "chưa thành công",
                        ).joinToString(" · "),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
            }
        }
    }
}

// ------------------------------------------------------------ khoá PIN

@Composable
private fun PinGuide() {
    GuideText("Khoá riêng những cuộc trò chuyện quan trọng bằng mã PIN, để người cầm điện thoại của bạn " +
        "cũng không mở xem được nếu không biết mã.")
    CardBox {
        Text("Cách khoá một hội thoại", style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold)
        Text("1. Về danh sách hội thoại, nhấn giữ cuộc trò chuyện muốn khoá.\n" +
            "2. Chọn “Khoá hội thoại” và đặt mã PIN từ 4 số trở lên.\n" +
            "3. Từ đó, mỗi lần mở cuộc trò chuyện này app sẽ hỏi mã PIN.\n\n" +
            "Muốn bỏ khoá: nhấn giữ hội thoại đó, chọn bỏ khoá và nhập mã PIN hiện tại. " +
            "Hãy nhớ kỹ mã PIN của bạn — app không lưu mã gốc nên không khôi phục giúp được.",
            style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(top = 6.dp))
    }
}
