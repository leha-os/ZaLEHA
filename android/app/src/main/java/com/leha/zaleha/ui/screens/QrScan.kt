package com.leha.zaleha.ui.screens

import android.content.ClipData
import android.content.Context
import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.core.content.FileProvider
import com.leha.zaleha.core.Core
import com.leha.zaleha.core.jo
import com.leha.zaleha.ui.AppVM
import com.leha.zaleha.ui.components.SettingRow
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.File

/**
 * Scan a QR code: take a photo of it or pick a screenshot; the core decodes it and says
 * what it is (Zalo phone/link, group link, web login, URL, text).
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun QrScanSheet(vm: AppVM, acc: String, onDismiss: () -> Unit) {
    val ctx = LocalContext.current
    val uri = LocalUriHandler.current
    val scope = rememberCoroutineScope()
    var busy by remember { mutableStateOf(false) }
    var result by remember { mutableStateOf<JSONObject?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var shot by remember { mutableStateOf<File?>(null) }

    fun scan(path: String) {
        busy = true; error = null; result = null
        scope.launch {
            runCatching { withContext(Dispatchers.IO) { Core.obj("qr.scan", jo("acc" to acc, "path" to path, "temp" to true)) } }
                .onSuccess { result = it }
                .onFailure { error = it.message ?: "Không đọc được mã QR" }
            busy = false
        }
    }

    val takePhoto = rememberLauncherForActivityResult(ActivityResultContracts.TakePicture()) { ok ->
        val f = shot
        if (ok && f != null && f.length() > 0) scan(f.absolutePath) else f?.delete()
    }
    val pick = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { u ->
        if (u != null) scope.launch {
            val p = withContext(Dispatchers.IO) { copyForScan(ctx, u) }
            if (p != null) scan(p) else error = "Không mở được ảnh"
        }
    }

    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Column(Modifier.fillMaxWidth().padding(horizontal = 20.dp)) {
            Text("Quét mã QR", style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.Bold)
            Text(
                "Chụp mã QR (danh thiếp Zalo, mã nhóm, đường link…) hoặc chọn ảnh chụp màn hình có mã.",
                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(top = 4.dp, bottom = 12.dp),
            )
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                Button(
                    onClick = {
                        val dir = File(ctx.cacheDir, "scan").apply { mkdirs() }
                        val f = File(dir, "qr_${System.nanoTime()}.jpg")
                        shot = f
                        takePhoto.launch(FileProvider.getUriForFile(ctx, ctx.packageName + ".files", f))
                    },
                    enabled = !busy, modifier = Modifier.weight(1f),
                ) { Icon(Icons.Outlined.PhotoCamera, null); Spacer(Modifier.width(6.dp)); Text("Chụp mã") }
                OutlinedButton(
                    onClick = { pick.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) },
                    enabled = !busy, modifier = Modifier.weight(1f),
                ) { Icon(Icons.Outlined.Image, null); Spacer(Modifier.width(6.dp)); Text("Chọn ảnh") }
            }
            Spacer(Modifier.height(12.dp))
            if (busy) Box(Modifier.fillMaxWidth().height(80.dp), contentAlignment = Alignment.Center) { CircularProgressIndicator() }
            error?.let { Text(it, color = MaterialTheme.colorScheme.error, modifier = Modifier.padding(vertical = 8.dp)) }
        }
        result?.let { r ->
            val text = r.optString("text")
            fun copy() {
                val cm = ctx.getSystemService(Context.CLIPBOARD_SERVICE) as android.content.ClipboardManager
                cm.setPrimaryClip(ClipData.newPlainText("QR", text))
                vm.toast("Đã sao chép")
            }
            Card(Modifier.fillMaxWidth().padding(horizontal = 16.dp)) {
                Text(text, Modifier.padding(14.dp), style = MaterialTheme.typography.bodyMedium)
            }
            when (r.optString("kind")) {
                "phone" -> {
                    val conv = r.optString("conv")
                    if (conv.isNotEmpty()) SettingRow(Icons.Outlined.Chat, "Nhắn tin với ${r.optString("name")}", r.optString("phone"), onClick = {
                        scope.launch {
                            runCatching { Core.call("conv.start", jo("acc" to acc, "conv" to conv, "title" to r.optString("name"))) }
                            onDismiss(); vm.openChat(acc, conv, r.optString("name"))
                        }
                    })
                    else Text("Không tìm thấy tài khoản Zalo của số ${r.optString("phone")} (hoặc người này chặn tìm bằng số điện thoại).",
                        Modifier.padding(20.dp), color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                "login" -> Text(
                    "Đây là mã đăng nhập Zalo Web/PC. Zalo chỉ cho phép app Zalo chính thức trên điện thoại xác nhận mã này, " +
                        "nên ZaLEHA không thể quét để đăng nhập hộ. Mở app Zalo → biểu tượng QR → quét mã.",
                    Modifier.padding(20.dp), color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                "group_link", "zalo_link", "url" -> SettingRow(Icons.Outlined.OpenInNew, if (r.optString("kind") == "group_link") "Mở link nhóm (vào nhóm bằng Zalo)" else "Mở liên kết", onClick = {
                    runCatching { uri.openUri(if (text.startsWith("http")) text else "https://$text") }
                })
            }
            SettingRow(Icons.Outlined.ContentCopy, "Sao chép nội dung", onClick = { copy() })
        }
        Spacer(Modifier.height(28.dp))
    }
}

private fun copyForScan(ctx: Context, u: Uri): String? = runCatching {
    val dir = File(ctx.cacheDir, "scan").apply { mkdirs() }
    val f = File(dir, "pick_${System.nanoTime()}")
    ctx.contentResolver.openInputStream(u)!!.use { i -> f.outputStream().use { i.copyTo(it) } }
    f.absolutePath
}.getOrNull()
