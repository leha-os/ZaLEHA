package com.leha.zaleha.ui.screens

import android.annotation.SuppressLint
import android.net.Uri
import android.webkit.CookieManager
import android.webkit.WebResourceRequest
import android.webkit.WebStorage
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import com.leha.zaleha.core.Core
import com.leha.zaleha.core.jo
import com.leha.zaleha.ui.AppVM
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject

/** Same desktop browser identity the core uses for Zalo Web. */
private const val DESKTOP_UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Safari/537.36"
private const val LOGIN_URL = "https://id.zalo.me/account?continue=https%3A%2F%2Fchat.zalo.me%2F"
private val COOKIE_HOSTS = listOf("chat.zalo.me", "wpa.chat.zalo.me", "id.zalo.me", "zalo.me", "jr.chat.zalo.me")

/** Wipes everything the login page left in the WebView (cookies, localStorage). */
private fun wipeWebData() {
    runCatching {
        CookieManager.getInstance().removeAllCookies(null)
        CookieManager.getInstance().flush()
        WebStorage.getInstance().deleteAllData()
    }
}

private fun allowedHost(u: Uri?): Boolean {
    val h = u?.host ?: return false
    return u.scheme == "https" && listOf("zalo.me", "zdn.vn", "zadn.vn", "zaloapp.com").any { h == it || h.endsWith(".$it") }
}

/**
 * "Số điện thoại & mật khẩu": Zalo's own login page (id.zalo.me) is shown for the login step only
 * (captcha and phone confirmation stay Zalo's). ZaLEHA never sees the password: once Zalo Web is
 * reached it takes the session cookies + device id into the encrypted account DB, then wipes the WebView.
 * Chats themselves never use a WebView.
 */
@SuppressLint("SetJavaScriptEnabled")
@Composable
fun PasswordLogin(vm: AppVM, onBack: (() -> Unit)?) {
    val scope = rememberCoroutineScope()
    var status by remember { mutableStateOf<String?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var done by remember { mutableStateOf(false) }
    var web by remember { mutableStateOf<WebView?>(null) }
    var attempt by remember { mutableIntStateOf(0) }

    fun finish(view: WebView, imei: String) = scope.launch {
        status = "Đã đăng nhập Zalo, đang lấy phiên…"
        val cm = CookieManager.getInstance()
        val cookies = JSONArray()
        val seen = HashSet<String>()
        for (h in COOKIE_HOSTS) {
            val raw = cm.getCookie("https://$h/") ?: continue
            raw.split(';').forEach { part ->
                val kv = part.trim().split('=', limit = 2)
                if (kv.size == 2 && kv[0].isNotBlank() && seen.add(kv[0].trim())) {
                    cookies.put(JSONObject().put("name", kv[0].trim()).put("value", kv[1].trim()).put("domain", h))
                }
            }
        }
        // Stop Zalo Web in the WebView before ZaLEHA connects (one web session per account).
        view.stopLoading()
        view.loadUrl("about:blank")
        val data = JSONObject().put("imei", imei).put("userAgent", DESKTOP_UA).put("cookies", cookies).toString()
        try {
            val key = vm.vault.newKeyHex()
            val r = Core.obj("login.import", jo("dbKey" to key, "data" to data))
            val acc = r.getJSONObject("account")
            if (!acc.optBoolean("existing")) vm.vault.saveAccountKey(acc.getString("id"), key)
            done = true
            vm.refreshAccounts()
            vm.switchAccount(acc.getString("id"))
            vm.toast(if (acc.optBoolean("existing")) "Đã đăng nhập lại ${acc.optString("name")}" else "Đã thêm tài khoản ${acc.optString("name")}")
            onBack?.invoke()
        } catch (t: Throwable) {
            error = "Không lấy được phiên: ${t.message}. Thử lại hoặc dùng mã QR."
            status = null
        } finally {
            wipeWebData()
        }
    }

    Column(Modifier.fillMaxWidth()) {
        Text(
            "Đăng nhập bằng số điện thoại và mật khẩu trên trang chính thức của Zalo (id.zalo.me). " +
                "ZaLEHA không đọc và không lưu mật khẩu; chỉ giữ phiên đăng nhập trong kho mã hoá của tài khoản.",
            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        Spacer(Modifier.height(8.dp))
        status?.let { Row(verticalAlignment = Alignment.CenterVertically) { CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp); Spacer(Modifier.width(8.dp)); Text(it, style = MaterialTheme.typography.bodySmall) } }
        error?.let { Text(it, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall) }
        if (!done) key(attempt) {
            AndroidView(
                modifier = Modifier.fillMaxWidth().height(560.dp).clip(RoundedCornerShape(12.dp)),
                factory = { ctx ->
                    wipeWebData()
                    WebView(ctx).apply {
                        settings.javaScriptEnabled = true
                        settings.domStorageEnabled = true
                        settings.userAgentString = DESKTOP_UA
                        settings.useWideViewPort = true
                        settings.loadWithOverviewMode = true
                        settings.builtInZoomControls = true
                        settings.displayZoomControls = false
                        settings.allowFileAccess = false
                        settings.allowContentAccess = false
                        CookieManager.getInstance().setAcceptCookie(true)
                        CookieManager.getInstance().setAcceptThirdPartyCookies(this, true)
                        var polling = false
                        webViewClient = object : WebViewClient() {
                            override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean = !allowedHost(request.url)
                            override fun onPageFinished(view: WebView, url: String?) {
                                val u = Uri.parse(url ?: return)
                                if (u.host != "chat.zalo.me" || polling) return
                                polling = true
                                status = "Đang hoàn tất đăng nhập…"
                                scope.launch {
                                    // Zalo Web creates its device id (z_uuid) right after login.
                                    repeat(40) {
                                        var id: String? = null
                                        view.evaluateJavascript("(function(){return localStorage.getItem('z_uuid')||localStorage.getItem('sh_z_uuid')})()") { res ->
                                            id = runCatching { JSONArray("[$res]").optString(0) }.getOrNull()?.takeIf { it.isNotBlank() && it != "null" }
                                        }
                                        delay(500)
                                        id?.let { finish(view, it); return@launch }
                                    }
                                    polling = false
                                    status = null
                                    error = "Zalo chưa cấp mã thiết bị. Bấm \"Tải lại\" rồi đăng nhập lần nữa."
                                }
                            }
                        }
                        loadUrl(LOGIN_URL)
                        web = this
                    }
                },
                onRelease = { it.destroy() },
            )
            Spacer(Modifier.height(8.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedButton(onClick = { error = null; status = null; attempt++ }) { Text("Tải lại") }
                OutlinedButton(onClick = { web?.goBack() }) { Text("Quay lại trang trước") }
            }
        }
    }
    DisposableEffect(Unit) { onDispose { wipeWebData() } }
}
