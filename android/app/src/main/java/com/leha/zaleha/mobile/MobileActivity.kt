package com.leha.zaleha.mobile

import android.Manifest
import android.app.AlertDialog
import android.app.Application
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.*
import android.content.ServiceConnection
import android.content.ComponentName
import android.view.WindowManager
import android.webkit.*
import android.widget.*
import androidx.activity.ComponentActivity
import androidx.activity.result.contract.ActivityResultContracts
import java.io.File
import java.security.MessageDigest
import java.security.SecureRandom

fun openMobile(ctx: Context, acc: String, timeline: Boolean) {
    if (Build.VERSION.SDK_INT < 28) {
        Toast.makeText(ctx, "Tính năng thử nghiệm cần Android 9 trở lên", Toast.LENGTH_LONG).show()
        return
    }
    val id = MessageDigest.getInstance("SHA-256").digest(acc.toByteArray()).hex()
    runCatching {
        val secure = ((ctx as? android.app.Activity)?.window?.attributes?.flags ?: 0) and WindowManager.LayoutParams.FLAG_SECURE != 0
        ctx.startActivity(Intent(ctx, MobileActivity::class.java).putExtra("id", id)
            .putExtra("secure", secure).putExtra("timeline", timeline))
    }.onFailure { Toast.makeText(ctx, "Không mở được màn hình. Vui lòng thử lại.", Toast.LENGTH_LONG).show() }
}
private fun ByteArray.hex() = joinToString("") { "%02x".format(it) }
object MobileEngine {
    init { System.loadLibrary("zaleha_mobile") }
    external fun start(path: String, key: String): Int
}

class MobileActivity : ComponentActivity() {
    private var connection: ServiceConnection? = null
    private var page: WebView? = null
    private var origin = ""
    private var pending: PermissionRequest? = null
    private var files: ValueCallback<Array<Uri>>? = null
    private val picker = registerForActivityResult(ActivityResultContracts.GetMultipleContents()) { list ->
        files?.onReceiveValue(list.filter { it.scheme == "content" }.take(10).toTypedArray())
        files = null
    }
    private val permissions = registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
        pending?.let { approve(it) }
    }
    private fun approve(r: PermissionRequest) {
        pending = null
        if (!isFinishing && itIsLocal(r.origin) && required(r).all { checkSelfPermission(it) == PackageManager.PERMISSION_GRANTED })
            r.grant(r.resources) else r.deny()
    }
    private fun required(r: PermissionRequest) = r.resources.mapNotNull {
        when (it) {
            PermissionRequest.RESOURCE_AUDIO_CAPTURE -> Manifest.permission.RECORD_AUDIO
            PermissionRequest.RESOURCE_VIDEO_CAPTURE -> Manifest.permission.CAMERA
            else -> null
        }
    }
    private fun itIsLocal(uri: Uri) = uri.scheme == "http" && "http://${uri.encodedAuthority}" == origin
    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        if (Build.VERSION.SDK_INT < 28) return finish()
        if (intent.getBooleanExtra("secure", false)) window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        val id = intent.getStringExtra("id") ?: return finish()
        if (!id.matches(Regex("[a-f0-9]{64}"))) return finish()

        val dir = File(noBackupFilesDir, "calls_$id")
        AlertDialog.Builder(this).setTitle("Gọi và Nhật ký · thử nghiệm")
            .setMessage("Dùng Ralo không chính thức, lưu phiên riêng trên máy. Chỉ dùng tài khoản thử. Đăng nhập Mobile để xem và đăng Nhật ký có thể đăng xuất Zalo trên điện thoại và máy tính. Có nguy cơ bị hạn chế tài khoản. Giữ màn hình này mở để nhận cuộc gọi. Kiểm tra đúng tài khoản trước khi gọi hoặc đăng.")
            .setPositiveButton("Mở phiên thử") { _, _ -> launchSession(dir) }
            .setNegativeButton("Quay lại") { _, _ -> finish() }
            .setNeutralButton("Xóa phiên") { _, _ ->
                AlertDialog.Builder(this).setMessage("Xóa dữ liệu phiên thử trên máy của tài khoản này?")
                    .setPositiveButton("Xóa") { _, _ ->
                        if (!dir.deleteRecursively()) Toast.makeText(this, "Chưa xóa hết dữ liệu", Toast.LENGTH_LONG).show()
                        finish()
                    }.setNegativeButton("Hủy") { _, _ -> finish() }.setOnCancelListener { finish() }.show()
            }.setOnCancelListener { finish() }.show()
    }
    private fun launchSession(dir: File) {
        val layout = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        val row = LinearLayout(this)
        layout.addView(row)
        fun button(label: String, clicked: () -> Unit) {
            row.addView(Button(this).apply { text = label; isAllCaps = false; setOnClickListener { clicked() } },
                LinearLayout.LayoutParams(0, -2, 1f))
        }
        fun tab(name: String) {
            page?.evaluateJavascript("document.querySelector('[data-tab=$name]')?.click()", null)
        }
        button("Đóng") { finish() }
        button("Danh bạ") { tab("contacts") }
        button("Nhật ký") { tab("timeline") }
        val status = TextView(this).apply { text = "Đang mở phiên thử…" }
        layout.addView(status)
        setContentView(layout)
        val secret = ByteArray(32).also { SecureRandom().nextBytes(it) }.hex()
        fun fail(message: String) {
            if (isFinishing || isDestroyed) return
            page?.let { layout.removeView(it); runCatching { it.destroy() } }
            page = null
            if (status.parent == null) layout.addView(status)
            status.setPadding(32, 48, 32, 32)
            status.text = message + "\nBấm Đóng để quay về ZaLEHA."
        }
        val response = Messenger(Handler(Looper.getMainLooper()) { result ->
            if (isFinishing || isDestroyed) return@Handler true
            val port = result.arg1
            if (port !in 1..65535) {
                fail(when (result.arg2) {
                    1 -> "Không thể tạo thư mục phiên."
                    2 -> "Không tìm thấy bộ xử lý video trên thiết bị."
                    3 -> "Bộ gọi không khởi động được."
                    else -> "Phiên cũ chưa đóng. Thử lại sau vài giây."
                })
                return@Handler true
            }
            runCatching {
                origin = "http://127.0.0.1:$port"
                val web = WebView(this)
                page = web
                web.settings.apply {
                    javaScriptEnabled = true
                    userAgentString = "$userAgentString RaloClient/2.23.5"
                    domStorageEnabled = true
                    allowFileAccess = false
                    allowContentAccess = false
                    mediaPlaybackRequiresUserGesture = false
                    setGeolocationEnabled(false)
                }
                web.webViewClient = object : WebViewClient() {
                    override fun onRenderProcessGone(v: WebView, detail: RenderProcessGoneDetail): Boolean {
                        fail("Trình hiển thị đã dừng. Hãy cập nhật Android System WebView.")
                        return true
                    }
                    override fun onReceivedError(v: WebView, req: WebResourceRequest, err: WebResourceError) {
                        if (req.isForMainFrame) layout.post { fail("Không tải được màn hình gọi và Nhật ký (WebView ${err.errorCode}).") }
                    }
                    override fun shouldOverrideUrlLoading(v: WebView, r: WebResourceRequest) = !itIsLocal(r.url)
                    override fun shouldInterceptRequest(v: WebView, r: WebResourceRequest): WebResourceResponse? {
                        if (itIsLocal(r.url) || (!r.isForMainFrame && r.url.scheme == "https")) return null
                        return WebResourceResponse("text/plain", "UTF-8", null)
                    }
                    override fun onPageFinished(v: WebView, url: String) {
                        if (!itIsLocal(Uri.parse(url))) return
                        v.evaluateJavascript("localStorage.setItem('zalo-callwin','0')", null)
                        tab(if (intent.getBooleanExtra("timeline", false)) "timeline" else "contacts")
                    }
                }
                web.webChromeClient = object : WebChromeClient() {
                    override fun onPermissionRequest(r: PermissionRequest) {
                        val needs = required(r)
                        if (!hasWindowFocus() || pending != null || !itIsLocal(r.origin) || needs.isEmpty() || needs.size != r.resources.size) return r.deny()
                        pending = r
                        AlertDialog.Builder(this@MobileActivity).setMessage("Cho phép phiên gọi dùng " +
                            needs.joinToString(" và ") { if (it == Manifest.permission.CAMERA) "camera" else "micrô" } + "?")
                            .setPositiveButton("Cho phép") { _, _ -> if (pending === r) permissions.launch(needs.toTypedArray()) }
                            .setNegativeButton("Từ chối") { _, _ -> if (pending === r) { pending=null; r.deny() } }
                            .setCancelable(false).show()
                    }
                    override fun onPermissionRequestCanceled(r: PermissionRequest) { if (pending === r) pending = null }
                    override fun onShowFileChooser(v: WebView, cb: ValueCallback<Array<Uri>>, p: FileChooserParams): Boolean {
                        if (!itIsLocal(Uri.parse(v.url ?: "")) || files != null) return false
                        files = cb
                        picker.launch(if (p.acceptTypes.firstOrNull()?.startsWith("video/") == true) "video/*" else "image/*")
                        return true
                    }
                }
                layout.addView(web, LinearLayout.LayoutParams(-1,0,1f))
                CookieManager.getInstance().setCookie(origin, "zalo_pc_app=$secret; Path=/; HttpOnly; SameSite=Strict") {
                    if (it && !isFinishing && page === web) { layout.removeView(status); web.loadUrl("$origin/") }
                    else status.text = "Không tạo được phiên riêng."
                }
            }.onFailure { fail("Không tạo được WebView. Hãy cập nhật Android System WebView.") }
            true
        })
        val link = object : ServiceConnection {
            override fun onServiceConnected(name: ComponentName, binder: IBinder) {
                if (isFinishing || isDestroyed) return
                runCatching {
                    Messenger(binder).send(Message.obtain().apply {
                        replyTo = response
                        data = Bundle().apply {
                            putString("id", dir.name.removePrefix("calls_"))
                            putString("token", secret)
                        }
                    })
                }.onFailure { fail("Không gửi được yêu cầu khởi động.") }
            }
            override fun onServiceDisconnected(name: ComponentName) {
                disconnect()
                fail("Bộ gọi đã dừng đột ngột. Mã M04.")
            }
            override fun onBindingDied(name: ComponentName) { disconnect(); fail("Mất kết nối bộ gọi. Mã M05.") }
        }
        if (runCatching { bindService(Intent(this, CallEngineService::class.java), link, BIND_AUTO_CREATE) }.getOrDefault(false))
            connection = link else fail("Không thể kết nối bộ gọi. Mã M06.")
    }
    private fun disconnect() {
        connection?.let { runCatching { unbindService(it) } }
        connection = null
    }
    override fun onDestroy() {
        disconnect()
        page?.let { web ->
            runCatching {
                (web.parent as? android.view.ViewGroup)?.removeView(web)
                web.destroy()
                WebStorage.getInstance().deleteOrigin(origin)
                CookieManager.getInstance().setCookie(origin, "zalo_pc_app=; Path=/; Max-Age=0; HttpOnly")
            }
        }
        page = null
        super.onDestroy()
    }
}
