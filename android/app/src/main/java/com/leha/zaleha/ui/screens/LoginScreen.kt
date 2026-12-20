package com.leha.zaleha.ui.screens

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.filled.PhoneAndroid
import androidx.compose.material.icons.filled.QrCode2
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.leha.zaleha.core.Core
import com.leha.zaleha.core.jo
import com.leha.zaleha.ui.AppVM
import com.leha.zaleha.ui.components.SimpleTopBar
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.json.JSONObject
import android.content.ContentValues
import android.content.Context
import android.graphics.BitmapFactory
import android.os.Build
import android.provider.MediaStore
import android.util.Base64
import androidx.compose.foundation.Image
import androidx.compose.material.icons.filled.Download
import androidx.compose.material.icons.filled.Key
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext

/** Add an account: Zalo QR (real), session import, or demo OTP. */
@Composable
fun LoginScreen(vm: AppVM, onBack: (() -> Unit)?) {
    var tab by rememberSaveable { mutableIntStateOf(0) }
    val demo = vm.settings["backend"] == "demo"
    Column(Modifier.fillMaxSize().safeDrawingPadding()) {
        if (onBack != null) SimpleTopBar("Thêm tài khoản", onBack)
        val host = androidx.compose.ui.platform.LocalContext.current
        if (onBack == null) TextButton(onClick = { com.leha.zaleha.openCtdo(host) }) { Text("Mở CTDOZLite · Chat và thử gọi thoại") }
        Column(
            Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = 24.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            if (onBack == null) {
                Spacer(Modifier.height(36.dp))
                Text("ZaLEHA", fontSize = 34.sp, fontWeight = FontWeight.Black, color = MaterialTheme.colorScheme.primary)
                Text("Nhiều tài khoản · Nhẹ · Riêng tư", color = MaterialTheme.colorScheme.onSurfaceVariant)
                Spacer(Modifier.height(24.dp))
            }
            Text(
                "Đang có ${vm.accounts.size}/${vm.maxAccounts} tài khoản",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Spacer(Modifier.height(12.dp))
            TabRow(selectedTabIndex = tab, containerColor = Color.Transparent, modifier = Modifier.clip(RoundedCornerShape(12.dp))) {
                Tab(tab == 0, { tab = 0 }, text = { Text("Mã QR") }, icon = { Icon(Icons.Filled.QrCode2, null) })
                Tab(tab == 1, { tab = 1 }, text = { Text(if (demo) "Số điện thoại" else "SĐT & mật khẩu", maxLines = 1) }, icon = { Icon(Icons.Filled.PhoneAndroid, null) })
                if (!demo) Tab(tab == 2, { tab = 2 }, text = { Text("Nhập phiên") }, icon = { Icon(Icons.Filled.Key, null) })
            }
            Spacer(Modifier.height(20.dp))
            when {
                tab == 0 -> QrLogin(vm, onBack, demo)
                demo -> OtpLogin(vm, onBack)
                tab == 1 -> PasswordLogin(vm, onBack)
                else -> ImportLogin(vm, onBack)
            }
            Spacer(Modifier.height(24.dp))
            Text(
                if (demo) "Chế độ demo: máy chủ mô phỏng chạy ngay trong máy. Không có dữ liệu nào gửi ra ngoài."
                else "ZaLEHA đăng nhập như một phiên Zalo Web. Đây là ứng dụng không chính thức; Zalo có thể giới hạn tài khoản nếu gửi tin hàng loạt. Đăng nhập ở đây có thể làm thoát phiên Zalo Web trên trình duyệt.",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                textAlign = TextAlign.Center,
            )
            Spacer(Modifier.height(24.dp))
        }
    }
}

@Composable
private fun QrLogin(vm: AppVM, onBack: (() -> Unit)?, demo: Boolean) {
    val ctx = LocalContext.current
    var qr by remember { mutableStateOf<JSONObject?>(null) }
    var png by remember { mutableStateOf<ByteArray?>(null) }
    var status by remember { mutableStateOf("Đang tạo mã…") }
    var attempt by remember { mutableIntStateOf(0) }
    var flow by remember { mutableStateOf<String?>(null) }
    DisposableEffect(Unit) {
        onDispose { flow?.let { f -> runCatching { Core.callSync("login.cancel", jo("flow" to f)) } } }
    }
    LaunchedEffect(attempt) {
        val key = vm.vault.newKeyHex()
        try {
            val r = Core.obj("login.qr_start", jo("dbKey" to key))
            flow = r.getString("flow")
            if (r.has("png")) {
                png = Base64.decode(r.getString("png"), Base64.DEFAULT)
                qr = JSONObject()
            } else qr = r.getJSONObject("qr")
            status = if (demo) "Quét bằng điện thoại khác" else "Mở Zalo › Quét mã QR. Cùng điện thoại: bấm \"Lưu mã QR\" rồi trong Zalo chọn ảnh từ thư viện."
            while (true) {
                delay(1000)
                val p = Core.obj("login.qr_poll", jo("flow" to flow))
                when (p.optString("status")) {
                    "scanned" -> status = "Đã quét bởi ${p.optString("name")}. Đang chờ xác nhận…"
                    "expired" -> { status = "Mã đã hết hạn"; flow = null; break }
                    "done" -> {
                        val acc = p.getJSONObject("account")
                        if (!acc.optBoolean("existing")) vm.vault.saveAccountKey(acc.getString("id"), key)
                        flow = null
                        vm.refreshAccounts()
                        vm.switchAccount(acc.getString("id"))
                        vm.toast("Đã thêm tài khoản ${acc.optString("name")}")
                        onBack?.invoke()
                        break
                    }
                }
            }
        } catch (t: Throwable) {
            status = t.message ?: "Lỗi"
        }
    }
    Column(horizontalAlignment = Alignment.CenterHorizontally) {
        Box(
            Modifier.size(240.dp).clip(RoundedCornerShape(20.dp)).background(Color.White).padding(14.dp),
            contentAlignment = Alignment.Center,
        ) {
            val q = qr
            val img = png
            when {
                q == null -> CircularProgressIndicator()
                img != null -> {
                    val bmp = remember(img) { BitmapFactory.decodeByteArray(img, 0, img.size) }
                    if (bmp != null) Image(bmp.asImageBitmap(), "Mã QR đăng nhập Zalo", Modifier.fillMaxSize())
                }
                else -> QrCanvas(q.getInt("size"), q.getString("bits"))
            }
        }
        Spacer(Modifier.height(14.dp))
        Text(status, textAlign = TextAlign.Center, style = MaterialTheme.typography.bodyMedium)
        val img = png
        if (img != null && flow != null) {
            Spacer(Modifier.height(8.dp))
            OutlinedButton(onClick = { vm.toast(saveQrToGallery(ctx, img)) }) {
                Icon(Icons.Filled.Download, null, Modifier.size(18.dp)); Spacer(Modifier.width(6.dp)); Text("Lưu mã QR vào Thư viện")
            }
        }
        if (flow == null && (qr != null || status != "Đang tạo mã…")) {
            Spacer(Modifier.height(8.dp))
            OutlinedButton(onClick = { qr = null; png = null; status = "Đang tạo mã…"; attempt++ }) { Text("Tạo mã mới") }
        }
    }
}

@Composable
private fun QrCanvas(size: Int, bits: String) {
    Canvas(Modifier.fillMaxSize()) {
        val cell = this.size.minDimension / size
        for (y in 0 until size) for (x in 0 until size) {
            if (bits[y * size + x] == '1') drawRect(Color.Black, Offset(x * cell, y * cell), Size(cell + 0.5f, cell + 0.5f))
        }
    }
}

@Composable
private fun OtpLogin(vm: AppVM, onBack: (() -> Unit)?) {
    val scope = rememberCoroutineScope()
    var phone by rememberSaveable { mutableStateOf("") }
    var code by rememberSaveable { mutableStateOf("") }
    var flow by remember { mutableStateOf<String?>(null) }
    var key by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    Column(Modifier.fillMaxWidth()) {
        OutlinedTextField(
            value = phone, onValueChange = { phone = it.filter { c -> c.isDigit() || c == '+' }.take(15) },
            label = { Text("Số điện thoại") }, singleLine = true, enabled = flow == null,
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Phone), modifier = Modifier.fillMaxWidth(),
        )
        if (flow != null) {
            Spacer(Modifier.height(12.dp))
            OutlinedTextField(
                value = code, onValueChange = { code = it.filter(Char::isDigit).take(6) },
                label = { Text("Mã OTP (6 số)") }, singleLine = true,
                supportingText = { Text("Demo: nhập 6 chữ số bất kỳ") },
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.NumberPassword), modifier = Modifier.fillMaxWidth(),
            )
        }
        if (error != null) Text(error!!, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
        Spacer(Modifier.height(16.dp))
        Button(
            enabled = !busy && (if (flow == null) phone.length >= 9 else code.length == 6),
            modifier = Modifier.fillMaxWidth().height(50.dp),
            onClick = {
                busy = true; error = null
                scope.launch {
                    try {
                        if (flow == null) {
                            key = vm.vault.newKeyHex()
                            flow = Core.obj("login.otp_request", jo("dbKey" to key, "phone" to phone)).getString("flow")
                        } else {
                            val r = Core.obj("login.otp_verify", jo("flow" to flow, "phone" to phone, "code" to code))
                            val acc = r.getJSONObject("account")
                            if (!acc.optBoolean("existing")) vm.vault.saveAccountKey(acc.getString("id"), key)
                            vm.refreshAccounts()
                            vm.switchAccount(acc.getString("id"))
                            vm.toast("Đã thêm tài khoản ${acc.optString("name")}")
                            onBack?.invoke()
                        }
                    } catch (t: Throwable) {
                        error = t.message
                        if (flow != null && t.message?.contains("hết hạn") == true) flow = null
                    }
                    busy = false
                }
            },
        ) {
            if (busy) CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
            else {
                if (flow != null) Icon(Icons.Filled.CheckCircle, null, Modifier.size(18.dp))
                Spacer(Modifier.width(6.dp))
                Text(if (flow == null) "Gửi mã OTP" else "Xác nhận & đăng nhập")
            }
        }
    }
}

/** Save the login QR so it can be scanned from the Zalo app on the same phone. */
private fun saveQrToGallery(ctx: Context, png: ByteArray): String = runCatching {
    val name = "ZaLEHA_QR_${System.currentTimeMillis()}.png"
    if (Build.VERSION.SDK_INT >= 29) {
        val values = ContentValues().apply {
            put(MediaStore.Images.Media.DISPLAY_NAME, name)
            put(MediaStore.Images.Media.MIME_TYPE, "image/png")
            put(MediaStore.Images.Media.RELATIVE_PATH, "Pictures/ZaLEHA")
        }
        val uri = ctx.contentResolver.insert(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, values) ?: error("MediaStore")
        ctx.contentResolver.openOutputStream(uri)?.use { it.write(png) }
        "Đã lưu vào Ảnh › ZaLEHA. Mở Zalo › Quét QR › chọn ảnh."
    } else {
        // Android 8–9: hand the image to another app (gallery/Zalo) via share.
        val dir = java.io.File(ctx.cacheDir, "share").apply { mkdirs() }
        val f = java.io.File(dir, name).apply { writeBytes(png) }
        val uri = androidx.core.content.FileProvider.getUriForFile(ctx, ctx.packageName + ".files", f)
        val send = android.content.Intent(android.content.Intent.ACTION_SEND).setType("image/png")
            .putExtra(android.content.Intent.EXTRA_STREAM, uri).addFlags(android.content.Intent.FLAG_GRANT_READ_URI_PERMISSION)
        ctx.startActivity(android.content.Intent.createChooser(send, "Lưu mã QR").addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK))
        "Chọn ứng dụng để lưu ảnh QR"
    }
}.getOrElse { "Không lưu được ảnh: ${it.message}" }

/** Import a logged-in Zalo Web session (advanced). */
@Composable
private fun ImportLogin(vm: AppVM, onBack: (() -> Unit)?) {
    val scope = rememberCoroutineScope()
    var data by rememberSaveable { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    Column(Modifier.fillMaxWidth()) {
        Text(
            "Dành cho người dùng nâng cao: dán JSON gồm imei (z_uuid trong localStorage của chat.zalo.me), cookies và userAgent của trình duyệt đã đăng nhập Zalo Web.",
            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        Spacer(Modifier.height(8.dp))
        OutlinedTextField(
            value = data, onValueChange = { data = it }, label = { Text("{\"imei\": \"…\", \"cookies\": […], \"userAgent\": \"…\"}") },
            minLines = 4, maxLines = 8, modifier = Modifier.fillMaxWidth(),
        )
        if (error != null) Text(error!!, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
        Spacer(Modifier.height(12.dp))
        Button(
            enabled = !busy && data.isNotBlank(), modifier = Modifier.fillMaxWidth().height(50.dp),
            onClick = {
                busy = true; error = null
                scope.launch {
                    try {
                        val key = vm.vault.newKeyHex()
                        val r = Core.obj("login.import", jo("dbKey" to key, "data" to data))
                        val acc = r.getJSONObject("account")
                        if (!acc.optBoolean("existing")) vm.vault.saveAccountKey(acc.getString("id"), key)
                        data = ""
                        vm.refreshAccounts()
                        vm.switchAccount(acc.getString("id"))
                        vm.toast("Đã thêm tài khoản ${acc.optString("name")}")
                        onBack?.invoke()
                    } catch (t: Throwable) {
                        error = t.message
                    }
                    busy = false
                }
            },
        ) { if (busy) CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp) else Text("Đăng nhập bằng phiên") }
    }
}
