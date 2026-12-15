package com.leha.zaleha.backup

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.DocumentsContract
import com.leha.zaleha.ZaLehaApp
import com.leha.zaleha.core.Core
import com.leha.zaleha.core.jo
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/**
 * Encrypted backup to a user-chosen folder (SAF): the core writes one `.zlb` file
 * (every account's SQLCipher DB + media, AES-GCM with a password-derived key) and we
 * copy it into the folder. The folder can be a Google Drive / USB / SD card folder,
 * so copying it to a new phone and choosing "Khôi phục" brings back all old messages.
 */
object BackupManager {
    private const val PREFS = "backup"
    private const val KEEP = 7
    private val lock = Mutex()

    private fun prefs(ctx: Context) = ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    fun folder(ctx: Context): Uri? = prefs(ctx).getString("tree", null)?.let(Uri::parse)
    fun setFolder(ctx: Context, uri: Uri) {
        runCatching {
            ctx.contentResolver.takePersistableUriPermission(uri, Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
        }
        prefs(ctx).edit().putString("tree", uri.toString()).apply()
    }

    fun folderLabel(ctx: Context): String {
        val u = folder(ctx) ?: return "Chưa chọn thư mục"
        return runCatching { DocumentsContract.getTreeDocumentId(u).replace("primary:", "Bộ nhớ máy/") }.getOrDefault(u.toString())
    }

    fun password(ctx: Context): String? = (ctx.applicationContext as ZaLehaApp).vault.loadSecret("backup_pw")
    fun setPassword(ctx: Context, pw: String) = (ctx.applicationContext as ZaLehaApp).vault.saveSecret("backup_pw", pw)

    fun includeLogin(ctx: Context) = prefs(ctx).getBoolean("login", true)
    fun setIncludeLogin(ctx: Context, on: Boolean) = prefs(ctx).edit().putBoolean("login", on).apply()
    fun auto(ctx: Context) = prefs(ctx).getBoolean("auto", false)
    fun setAuto(ctx: Context, on: Boolean) = prefs(ctx).edit().putBoolean("auto", on).apply()
    fun lastAt(ctx: Context) = prefs(ctx).getLong("last", 0)
    fun lastInfo(ctx: Context) = prefs(ctx).getString("last_info", "") ?: ""

    val running get() = lock.isLocked

    /** Runs one backup now. Returns the core's summary plus `file` (name in the folder). */
    suspend fun backupNow(ctx: Context): JSONObject = lock.withLock {
        withContext(Dispatchers.IO) {
            val tree = folder(ctx) ?: throw IllegalStateException("Hãy chọn thư mục sao lưu")
            val pw = password(ctx) ?: throw IllegalStateException("Hãy đặt mật khẩu sao lưu")
            val tmpDir = File(ctx.cacheDir, "backup").apply { mkdirs() }
            val tmp = File(tmpDir, "out.zlb")
            tmp.delete()
            try {
                val r = Core.callSync("backup.export", jo("dest" to tmp.absolutePath, "password" to pw, "login" to includeLogin(ctx))) as? JSONObject ?: JSONObject()
                val name = "ZaLEHA-backup-" + SimpleDateFormat("ddMMyyyy-HHmm", Locale.US).format(Date()) + ".zlb"
                val parent = DocumentsContract.buildDocumentUriUsingTree(tree, DocumentsContract.getTreeDocumentId(tree))
                val doc = DocumentsContract.createDocument(ctx.contentResolver, parent, "application/octet-stream", name)
                    ?: throw IllegalStateException("Không ghi được vào thư mục đã chọn (hãy chọn lại thư mục)")
                ctx.contentResolver.openOutputStream(doc, "w")!!.use { out -> tmp.inputStream().use { it.copyTo(out, 1 shl 16) } }
                // Verify the copy has the full size before declaring success.
                val size = ctx.contentResolver.query(doc, arrayOf(DocumentsContract.Document.COLUMN_SIZE), null, null, null)?.use { c ->
                    if (c.moveToFirst()) c.getLong(0) else -1L
                } ?: -1L
                if (size >= 0 && size != tmp.length()) {
                    runCatching { DocumentsContract.deleteDocument(ctx.contentResolver, doc) }
                    throw IllegalStateException("Sao chép tệp sao lưu không đầy đủ, thử lại")
                }
                prune(ctx, tree)
                r.put("file", name)
                val info = "${r.optInt("accounts")} tài khoản · ${r.optLong("messages")} tin · ${r.optInt("media")} tệp"
                prefs(ctx).edit().putLong("last", System.currentTimeMillis()).putString("last_info", info).apply()
                r
            } finally {
                tmp.delete()
            }
        }
    }

    /** Keep only the newest [KEEP] backups in the folder (plus any from the 1st of a month). */
    private fun prune(ctx: Context, tree: Uri) = runCatching {
        val kids = DocumentsContract.buildChildDocumentsUriUsingTree(tree, DocumentsContract.getTreeDocumentId(tree))
        val files = mutableListOf<Pair<String, String>>()
        ctx.contentResolver.query(kids, arrayOf(DocumentsContract.Document.COLUMN_DOCUMENT_ID, DocumentsContract.Document.COLUMN_DISPLAY_NAME), null, null, null)?.use { c ->
            while (c.moveToNext()) {
                val n = c.getString(1) ?: continue
                if (n.startsWith("ZaLEHA-backup-") && n.endsWith(".zlb")) files += c.getString(0) to n
            }
        }
        fun key(n: String): String { // ddMMyyyy-HHmm -> yyyyMMddHHmm
            val d = n.removePrefix("ZaLEHA-backup-").take(13)
            return if (d.length == 13) d.substring(4, 8) + d.substring(2, 4) + d.substring(0, 2) + d.substring(9) else d
        }
        files.sortedByDescending { key(it.second) }.drop(KEEP)
            .filterNot { it.second.removePrefix("ZaLEHA-backup-").startsWith("01") }
            .forEach { (id, _) -> runCatching { DocumentsContract.deleteDocument(ctx.contentResolver, DocumentsContract.buildDocumentUriUsingTree(tree, id)) } }
    }

    /** Auto backup at most once a day, triggered when the app comes to the foreground. */
    suspend fun autoIfDue(ctx: Context) {
        if (!auto(ctx) || running || folder(ctx) == null || password(ctx) == null) return
        if (System.currentTimeMillis() - lastAt(ctx) < 24 * 3600_000L) return
        runCatching { backupNow(ctx) }
    }

    /** Copies a picked backup file into the cache so the core can read it by path. */
    suspend fun stage(ctx: Context, uri: Uri): File = withContext(Dispatchers.IO) {
        val f = File(File(ctx.cacheDir, "backup").apply { mkdirs() }, "restore.zlb")
        ctx.contentResolver.openInputStream(uri)!!.use { inp -> f.outputStream().use { inp.copyTo(it, 1 shl 16) } }
        f
    }
}
