@file:OptIn(ExperimentalMaterial3Api::class)

package com.leha.zaleha.ui.screens

import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import com.leha.zaleha.backup.BackupManager
import com.leha.zaleha.core.Core
import com.leha.zaleha.core.jo
import com.leha.zaleha.core.map
import com.leha.zaleha.ui.AppVM
import com.leha.zaleha.ui.Fmt
import com.leha.zaleha.ui.components.*
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.File

/** "Sao lưu & chuyển máy": encrypted backup to a folder, restore on any phone. */
@Composable
fun BackupScreen(vm: AppVM) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    var folder by remember { mutableStateOf(BackupManager.folderLabel(ctx)) }
    var hasPw by remember { mutableStateOf(BackupManager.password(ctx) != null) }
    var login by remember { mutableStateOf(BackupManager.includeLogin(ctx)) }
    var auto by remember { mutableStateOf(BackupManager.auto(ctx)) }
    var last by remember { mutableLongStateOf(BackupManager.lastAt(ctx)) }
    var busy by remember { mutableStateOf<String?>(null) }
    var pwDialog by remember { mutableStateOf(false) }
    // Restore flow state
    var staged by remember { mutableStateOf<File?>(null) }
    var restorePw by remember { mutableStateOf<String?>(null) }
    var preview by remember { mutableStateOf<JSONObject?>(null) }
    var report by remember { mutableStateOf<String?>(null) }
    // Excel export state
    var xlAcc by remember { mutableStateOf(vm.active?.id ?: vm.accounts.firstOrNull()?.id) }
    var xlMsgs by remember { mutableStateOf(false) }
    val exportXlsx = rememberLauncherForActivityResult(
        ActivityResultContracts.CreateDocument("application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"),
    ) { uri: Uri? ->
        val acc = xlAcc
        if (uri != null && acc != null) scope.launch {
            busy = "Đang xuất Excel…"
            val label = vm.accounts.firstOrNull { it.id == acc }?.label ?: ""
            runCatching {
                withContext(Dispatchers.IO) {
                    val tmp = File(File(ctx.cacheDir, "backup").apply { mkdirs() }, "export.xlsx")
                    tmp.delete()
                    try {
                        val r = Core.callSync("backup.excel", jo("acc" to acc, "dest" to tmp.absolutePath, "messages" to xlMsgs, "label" to label)) as? JSONObject ?: JSONObject()
                        ctx.contentResolver.openOutputStream(uri, "w")!!.use { out -> tmp.inputStream().use { it.copyTo(out, 1 shl 16) } }
                        r
                    } finally { tmp.delete() }
                }
            }.onSuccess { r ->
                report = "Đã xuất Excel ($label):\n" +
                    "• Danh bạ: ${r.optInt("contacts")} người, ${r.optInt("withPhone")} có SĐT\n" +
                    "• Nhóm: ${r.optInt("groups")} · thành viên nhóm: ${r.optInt("members")}\n" +
                    "• Khách hàng CRM: ${r.optInt("customers")}" +
                    (if (xlMsgs) "\n• Tin nhắn: ${r.optInt("messages")}" else "") +
                    "\n\nKhôi phục sang Zalo mới: đăng nhập tài khoản mới → CRM → Khách hàng → Nhập Excel → chọn tệp này → Khớp Zalo → Kết bạn."
            }.onFailure { vm.toast("Xuất Excel lỗi: ${it.message}") }
            busy = null
        }
    }

    val pickFolder = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { uri: Uri? ->
        if (uri != null) { BackupManager.setFolder(ctx, uri); folder = BackupManager.folderLabel(ctx) }
    }
    val pickFile = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri: Uri? ->
        if (uri != null) scope.launch {
            busy = "Đang đọc tệp sao lưu…"
            runCatching { BackupManager.stage(ctx, uri) }
                .onSuccess { staged = it; restorePw = BackupManager.password(ctx) ?: "" }
                .onFailure { vm.toast("Không đọc được tệp: ${it.message}") }
            busy = null
        }
    }

    fun backup() = scope.launch {
        if (BackupManager.folder(ctx) == null) { pickFolder.launch(null); return@launch }
        if (!hasPw) { pwDialog = true; return@launch }
        busy = "Đang sao lưu… (đừng tắt app)"
        runCatching { BackupManager.backupNow(ctx) }
            .onSuccess { r ->
                last = BackupManager.lastAt(ctx)
                report = "Đã sao lưu ${r.optInt("accounts")} tài khoản, ${r.optLong("messages")} tin nhắn, ${r.optInt("media")} ảnh/tệp\n" +
                    "Tệp: ${r.optString("file")} (${Fmt.bytes(r.optLong("bytes"))})\nThư mục: $folder"
            }
            .onFailure { vm.toast(it.message ?: "Sao lưu lỗi") }
        busy = null
    }

    Column(Modifier.fillMaxSize()) {
        SimpleTopBar("Sao lưu & chuyển máy", { vm.pop() })
        Column(Modifier.verticalScroll(rememberScrollState()).padding(bottom = 32.dp)) {
            Text(
                "Sao lưu toàn bộ tin nhắn, ảnh, tệp của mọi tài khoản thành 1 tệp mã hoá (.zlb) vào thư mục bạn chọn " +
                    "(Google Drive, thẻ nhớ, USB…). Sang điện thoại mới: cài ZaLEHA → Khôi phục từ tệp này → tin cũ trở lại đầy đủ.",
                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(20.dp, 8.dp),
            )
            SectionTitle("Sao lưu")
            SettingRow(Icons.Outlined.Folder, "Thư mục sao lưu", folder, onClick = { pickFolder.launch(null) })
            SettingRow(Icons.Outlined.Password, if (hasPw) "Đổi mật khẩu sao lưu" else "Đặt mật khẩu sao lưu",
                "Cần để mở tệp trên máy khác — hãy ghi nhớ", onClick = { pwDialog = true })
            SwitchRow(Icons.Outlined.Login, "Kèm phiên đăng nhập", "Máy mới dùng ngay, không cần quét QR lại", login) { login = it; BackupManager.setIncludeLogin(ctx, it) }
            SwitchRow(Icons.Outlined.Schedule, "Tự động sao lưu mỗi ngày", "Khi mở app, nếu lần trước đã quá 24 giờ · giữ 7 bản gần nhất", auto) { auto = it; BackupManager.setAuto(ctx, it) }
            Text(
                if (last > 0) "Lần sao lưu gần nhất: ${Fmt.full(last).take(16)} · ${BackupManager.lastInfo(ctx)}" else "Chưa sao lưu lần nào",
                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(horizontal = 20.dp, vertical = 4.dp),
            )
            Button(
                onClick = { backup() }, enabled = busy == null,
                modifier = Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 8.dp).height(50.dp),
            ) {
                if (busy != null) { CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp); Spacer(Modifier.width(10.dp)) }
                Text("SAO LƯU NGAY", fontWeight = FontWeight.Bold)
            }
            busy?.let { LinearProgressIndicator(Modifier.fillMaxWidth().padding(horizontal = 20.dp)); Text(it, Modifier.padding(20.dp, 6.dp), style = MaterialTheme.typography.bodySmall) }

            SectionTitle("Xuất Excel (chuyển sang Zalo khác)")
            Text(
                "Xuất danh bạ, số điện thoại, ngày sinh, nhóm, thành viên nhóm và khách hàng CRM ra tệp Excel (.xlsx). " +
                    "Dùng để gửi kế toán/lưu trữ, hoặc nạp vào một tài khoản Zalo khác để kết bạn lại.",
                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(20.dp, 4.dp),
            )
            if (vm.accounts.size > 1) Row(Modifier.fillMaxWidth().padding(horizontal = 20.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                vm.accounts.forEach { a -> FilterChip(xlAcc == a.id, { xlAcc = a.id }, label = { Text(a.label, maxLines = 1) }) }
            }
            SwitchRow(Icons.Outlined.Chat, "Kèm tin nhắn", "Thêm sheet 100.000 tin chữ gần nhất (tệp lớn hơn)", xlMsgs) { xlMsgs = it }
            OutlinedButton(
                onClick = {
                    val label = vm.accounts.firstOrNull { it.id == xlAcc }?.label ?: "ZaLEHA"
                    val day = java.text.SimpleDateFormat("ddMMyyyy", java.util.Locale.US).format(java.util.Date())
                    exportXlsx.launch("ZaLEHA-${label.replace(Regex("[^\\p{L}\\p{N}]+"), "_")}-$day.xlsx")
                },
                enabled = busy == null && xlAcc != null,
                modifier = Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 8.dp).height(48.dp),
            ) {
                Icon(Icons.Outlined.TableChart, null); Spacer(Modifier.width(8.dp)); Text("XUẤT EXCEL", fontWeight = FontWeight.Bold)
            }
            Text(
                "Lưu ý: người đã ẩn số điện thoại trên Zalo sẽ không có SĐT trong tệp — Zalo không trả số đó cho bất kỳ ứng dụng nào.",
                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(20.dp, 0.dp),
            )

            SectionTitle("Chuyển máy / khôi phục")
            SettingRow(Icons.Outlined.Restore, "Khôi phục từ tệp sao lưu", "Chọn tệp .zlb — gộp vào tài khoản đang có, không trùng tin",
                onClick = { if (busy == null) pickFile.launch(arrayOf("*/*")) })
            Text(
                "Cách chuyển sang điện thoại mới:\n" +
                    "1. Máy cũ: SAO LƯU NGAY vào thư mục Google Drive (hoặc chép tệp .zlb sang máy mới).\n" +
                    "2. Máy mới: cài ZaLEHA → Cài đặt → Sao lưu & chuyển máy → Khôi phục → nhập mật khẩu.\n" +
                    "3. Nếu tắt \"Kèm phiên đăng nhập\": đăng nhập lại cùng số Zalo trước, rồi khôi phục — tin cũ được gộp vào.",
                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(20.dp, 8.dp),
            )
        }
    }

    if (pwDialog) PasswordDialog(
        title = "Mật khẩu sao lưu", confirm = true,
        onDismiss = { pwDialog = false },
    ) { pw -> BackupManager.setPassword(ctx, pw); hasPw = true; pwDialog = false; vm.toast("Đã lưu mật khẩu sao lưu") }

    staged?.let { f ->
        if (preview == null) PasswordDialog(
            title = "Nhập mật khẩu của tệp sao lưu", confirm = false, initial = restorePw ?: "",
            onDismiss = { staged = null; f.delete() },
        ) { pw ->
            scope.launch {
                busy = "Đang kiểm tra tệp…"
                runCatching { Core.obj("backup.inspect", jo("path" to f.absolutePath, "password" to pw)) }
                    .onSuccess { restorePw = pw; preview = it }
                    .onFailure { vm.toast(it.message ?: "Sai mật khẩu") }
                busy = null
            }
        }
    }
    preview?.let { p ->
        val f = staged
        val accs = p.optJSONArray("accounts")?.map { it.optString("name") }?.joinToString(", ") ?: ""
        AlertDialog(
            onDismissRequest = { preview = null; staged = null; f?.delete() },
            title = { Text("Khôi phục sao lưu?") },
            text = {
                Text(
                    "Tạo lúc: ${Fmt.full(p.optLong("created")).take(16)}\nTài khoản: $accs\n" +
                        (if (p.optBoolean("login")) "Có kèm phiên đăng nhập." else "Không kèm đăng nhập: tài khoản chưa có trên máy này sẽ bị bỏ qua — hãy đăng nhập trước.") +
                        "\n\nTin nhắn được gộp, không xoá dữ liệu đang có.",
                )
            },
            confirmButton = {
                Button(enabled = busy == null, onClick = {
                    val file = f ?: return@Button
                    scope.launch {
                        busy = "Đang khôi phục… (đừng tắt app)"
                        runCatching { Core.obj("backup.restore", jo("path" to file.absolutePath, "password" to (restorePw ?: ""))) }
                            .onSuccess { r ->
                                r.optJSONObject("keys")?.let { keys -> keys.keys().forEach { id -> vm.vault.saveAccountKey(id, keys.getString(id)) } }
                                vm.refreshAccounts()
                                report = r.optJSONArray("accounts")?.map { a ->
                                    val st = when (a.optString("status")) { "created" -> "đã thêm"; "merged" -> "đã gộp"; else -> "bỏ qua (chưa đăng nhập)" }
                                    "• ${a.optString("name")}: $st · ${a.optLong("messages")} tin · ${a.optInt("media")} tệp"
                                }?.joinToString("\n")?.let { "Khôi phục xong:\n$it" } ?: "Khôi phục xong"
                            }
                            .onFailure { vm.toast(it.message ?: "Khôi phục lỗi") }
                        withContext(Dispatchers.IO) { file.delete() }
                        busy = null; preview = null; staged = null
                    }
                }) { Text("KHÔI PHỤC") }
            },
            dismissButton = { TextButton(onClick = { preview = null; staged = null; f?.delete() }) { Text("Huỷ") } },
        )
    }
    report?.let { r ->
        AlertDialog(onDismissRequest = { report = null }, title = { Text("Hoàn tất") }, text = { Text(r) },
            confirmButton = { TextButton(onClick = { report = null }) { Text("OK") } })
    }
}

@Composable
private fun PasswordDialog(title: String, confirm: Boolean, initial: String = "", onDismiss: () -> Unit, onOk: (String) -> Unit) {
    var pw by remember { mutableStateOf(initial) }
    var pw2 by remember { mutableStateOf("") }
    val ok = pw.length >= 6 && (!confirm || pw == pw2)
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(title) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(pw, { pw = it }, label = { Text("Mật khẩu (tối thiểu 6 ký tự)") }, singleLine = true,
                    visualTransformation = PasswordVisualTransformation(), keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password))
                if (confirm) OutlinedTextField(pw2, { pw2 = it }, label = { Text("Nhập lại") }, singleLine = true,
                    visualTransformation = PasswordVisualTransformation(), keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
                    isError = pw2.isNotEmpty() && pw2 != pw)
            }
        },
        confirmButton = { Button(enabled = ok, onClick = { onOk(pw) }) { Text("OK") } },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Huỷ") } },
    )
}
