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
    private val timer = Handler(Looper.getMainLooper())
    private var attempt = 0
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
        val requestId = ++attempt
        var failed = false
        fun active() = requestId == attempt && !failed && !isFinishing && !isDestroyed
        val timeline = intent.getBooleanExtra("timeline", false)
        val layout = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(0xfff5f7fa.toInt())
        }
        val row = LinearLayout(this).apply { setBackgroundColor(0xff125cae.toInt()) }
        layout.addView(row)
        fun button(label: String, clicked: () -> Unit): Button {
            val b = Button(this).apply {
                text = label
                isAllCaps = false
                setTextColor(android.graphics.Color.WHITE)
                setBackgroundColor(android.graphics.Color.TRANSPARENT)
                setOnClickListener { clicked() }
            }
            row.addView(b, LinearLayout.LayoutParams(0, -2, 1f))
            return b
        }
        fun tab(name: String) {
            page?.evaluateJavascript("document.querySelector('[data-tab=$name]')?.click()", null)
        }
        button("Đóng") { finish() }
        val contacts = button("Danh bạ") { tab("contacts") }
        val feed = button("Nhật ký") { tab("timeline") }
        fun navigation(ready: Boolean) {
            for (b in listOf(contacts, feed)) {
                b.isEnabled = ready
                b.alpha = if (ready) 1f else 0.6f
            }
        }
        navigation(false)
        val panel = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = android.view.Gravity.CENTER
            setPadding(44, 32, 44, 32)
        }
        val spinner = ProgressBar(this)
        val title = TextView(this).apply {
            text = if (timeline) "Nhật ký" else "Gọi thoại và video"
            setTextColor(0xff172b4d.toInt())
            textSize = 21f
            setPadding(0, 36, 0, 16)
        }
        val status = TextView(this).apply {
            setTextColor(0xff35475b.toInt())
            gravity = android.view.Gravity.CENTER
            textSize = 16f
            setPadding(0, 0, 0, 28)
        }
        val retry = Button(this).apply {
            text = "Thử lại"
            isAllCaps = false
            visibility = android.view.View.GONE
            setOnClickListener {
                isEnabled = false
                timer.postDelayed({ if (attempt == requestId && !isFinishing && !isDestroyed) launchSession(dir) }, 450)
            }
        }
        panel.addView(spinner)
        panel.addView(title)
        panel.addView(status)
        panel.addView(retry)
        layout.addView(panel, LinearLayout.LayoutParams(-1,0,1f))
        setContentView(layout)
        val secret = ByteArray(32).also { SecureRandom().nextBytes(it) }.hex()
        fun fail(message: String) {
            if (!active()) return
            failed = true
            timer.removeCallbacksAndMessages(null)
            disconnect()
            navigation(false)
            page?.let { layout.removeView(it); runCatching { it.destroy() } }
            page = null
            if (panel.parent == null) layout.addView(panel, LinearLayout.LayoutParams(-1,0,1f))
            spinner.visibility = android.view.View.GONE
            status.text = message
            retry.visibility = android.view.View.VISIBLE
        }
        fun stage(label: String, code: String, seconds: Int) {
            if (!active()) return
            timer.removeCallbacksAndMessages(null)
            status.text = label
            timer.postDelayed({ fail("Quá thời gian chờ ($code).\n$label") }, seconds * 1000L)
        }
        stage("Đang kết nối dịch vụ trên máy…", "M10", 10)
        val response = Messenger(Handler(Looper.getMainLooper()) { result ->
            if (!active()) return@Handler true
            if (result.what == 1) {
                stage("Đang mở dữ liệu phiên trên máy…", "M12", 40)
                return@Handler true
            }
            val port = result.arg1
            if (port !in 1..65535) {
                fail(when (result.arg2) {
                    1 -> "Không thể tạo thư mục phiên."
                    2 -> "Không tìm thấy bộ xử lý video trên thiết bị."
                    3 -> "Bộ gọi không khởi động được (M03)."
                    else -> "Phiên cũ chưa đóng. Thử lại sau vài giây."
                })
                return@Handler true
            }
            runCatching {
                stage("Đang chuẩn bị trình hiển thị…", "M13", 12)
                origin = "http://127.0.0.1:$port"
                val web = WebView(this)
                page = web
                web.settings.apply {
                    javaScriptEnabled = true
                    userAgentString = "$userAgentString RaloClient/2.23.6"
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
                    override fun onReceivedHttpError(v: WebView, req: WebResourceRequest, res: WebResourceResponse) {
                        if (req.isForMainFrame) layout.post { fail("Không mở được phiên (HTTP ${res.statusCode}).") }
                    }
                    override fun shouldOverrideUrlLoading(v: WebView, r: WebResourceRequest) = !itIsLocal(r.url)
                    override fun shouldInterceptRequest(v: WebView, r: WebResourceRequest): WebResourceResponse? {
                        if (itIsLocal(r.url) || (!r.isForMainFrame && r.url.scheme == "https")) return null
                        return WebResourceResponse("text/plain", "UTF-8", null)
                    }
                    override fun onPageFinished(v: WebView, url: String) {
                        if (!active() || page !== v || !itIsLocal(Uri.parse(url))) return
                        timer.removeCallbacksAndMessages(null)
                        layout.removeView(panel)
                        v.visibility = android.view.View.VISIBLE
                        navigation(true)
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
                web.visibility = android.view.View.GONE
                layout.addView(web, LinearLayout.LayoutParams(-1,0,1f))
                CookieManager.getInstance().setCookie(origin, "zalo_pc_app=$secret; Path=/; HttpOnly; SameSite=Strict") {
                    if (active() && page === web) {
                        if (it) {
                            stage("Đang tải giao diện…", "M14", 18)
                            web.loadUrl("$origin/")
                        } else fail("Không tạo được phiên riêng (M15).")
                    }
                }
            }.onFailure { fail("Không tạo được WebView. Hãy cập nhật Android System WebView.") }
            true
        })
        val link = object : ServiceConnection {
            override fun onServiceConnected(name: ComponentName, binder: IBinder) {
                if (!active()) return
                stage("Đang khởi động bộ gọi…", "M11", 12)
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
                fail("Bộ gọi đã dừng đột ngột. Mã M04.")
            }
            override fun onNullBinding(name: ComponentName) { fail("Dịch vụ không phản hồi (M07).") }
            override fun onBindingDied(name: ComponentName) { fail("Mất kết nối bộ gọi. Mã M05.") }
        }
        if (runCatching { bindService(Intent(this, CallEngineService::class.java), link, BIND_AUTO_CREATE) }.getOrDefault(false))
            connection = link else fail("Không thể kết nối bộ gọi. Mã M06.")
    }
    private fun disconnect() {
        connection?.let { runCatching { unbindService(it) } }
        connection = null
    }
    override fun onDestroy() {
        attempt++
        timer.removeCallbacksAndMessages(null)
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
