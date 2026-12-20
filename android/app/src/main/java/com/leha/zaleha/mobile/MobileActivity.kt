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
import android.system.Os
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
    ctx.startActivity(Intent(ctx, MobileActivity::class.java).putExtra("id", id).putExtra("timeline", timeline))
}
private fun ByteArray.hex() = joinToString("") { "%02x".format(it) }
object MobileEngine {
    init { System.loadLibrary("zaleha_mobile") }
    external fun start(path: String, key: String): Int
}

class MobileActivity : ComponentActivity() {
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
        if (Build.VERSION.SDK_INT < 28 || Application.getProcessName() != "$packageName:mobile") return finish()
        window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        val id = intent.getStringExtra("id") ?: return finish()
        if (!id.matches(Regex("[a-f0-9]{64}"))) return finish()
        WebView.setDataDirectorySuffix("calls_$id")
        val dir = File(noBackupFilesDir, "calls_$id")
        AlertDialog.Builder(this).setTitle("Gọi và Nhật ký · thử nghiệm")
            .setMessage("Dùng Ralo không chính thức, lưu phiên riêng trên máy. Chỉ dùng tài khoản thử. Đăng nhập Mobile để xem và đăng Nhật ký có thể đăng xuất Zalo trên điện thoại và máy tính. Có nguy cơ bị hạn chế tài khoản. Giữ màn hình này mở để nhận cuộc gọi. Kiểm tra đúng tài khoản trước khi gọi hoặc đăng.")
            .setPositiveButton("Mở phiên thử") { _, _ -> launchSession(dir) }
            .setNegativeButton("Quay lại") { _, _ -> finish() }
            .setNeutralButton("Xóa phiên") { _, _ ->
                AlertDialog.Builder(this).setMessage("Xóa dữ liệu phiên thử trên máy của tài khoản này?")
                    .setPositiveButton("Xóa") { _, _ ->
                        dir.deleteRecursively()
                        WebStorage.getInstance().deleteAllData()
                        CookieManager.getInstance().removeAllCookies { finish() }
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
        Thread {
            val port = runCatching {
                dir.mkdirs()
                Os.setenv("TMPDIR", cacheDir.path, true)
                for (tool in listOf("ffmpeg","ffprobe")) {
                    val bin = File(applicationInfo.nativeLibraryDir,"lib$tool.so")
                    check(bin.canExecute())
                    Os.setenv(tool.uppercase(java.util.Locale.ROOT) + "_BIN",bin.path,true)
                }
                MobileEngine.start(dir.path, secret)
            }.getOrDefault(0)
            runOnUiThread {
                if (isFinishing || isDestroyed) return@runOnUiThread
                if (port == 0) { status.text = "Không khởi động được phiên thử."; return@runOnUiThread }
                origin = "http://127.0.0.1:$port"
                val web = WebView(this)
                page = web
                web.settings.apply {
                    javaScriptEnabled = true
                    userAgentString = "$userAgentString RaloClient/2.23.2"
                    domStorageEnabled = true
                    allowFileAccess = false
                    allowContentAccess = false
                    mediaPlaybackRequiresUserGesture = false
                    setGeolocationEnabled(false)
                }
                web.webViewClient = object : WebViewClient() {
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
                    if (it && !isFinishing) { layout.removeView(status); web.loadUrl("$origin/") }
                    else status.text = "Không tạo được phiên riêng."
                }
            }
        }.start()
    }
    override fun onDestroy() {
        page?.destroy()
        super.onDestroy()
        // This process owns just the WebView and its loopback service.
        if (Build.VERSION.SDK_INT >= 28 && Application.getProcessName() == "$packageName:mobile")
            android.os.Process.killProcess(android.os.Process.myPid())
    }
}
