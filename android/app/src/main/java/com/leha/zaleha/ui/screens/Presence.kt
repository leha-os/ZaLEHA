package com.leha.zaleha.ui.screens

import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.outlined.Download
import androidx.compose.material.icons.outlined.Share
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.core.content.FileProvider
import com.leha.zaleha.core.Core
import com.leha.zaleha.core.jo
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/** "Vừa truy cập" / "Truy cập 5 phút trước" / "Truy cập 3 giờ trước" / "Truy cập 16/11/2026". */
fun lastOnlineText(ts: Long, now: Long = System.currentTimeMillis()): String {
    val d = (now - ts).coerceAtLeast(0)
    return when {
        d < 120_000 -> "Vừa truy cập"
        d < 3_600_000 -> "Truy cập ${d / 60_000} phút trước"
        d < 86_400_000 -> "Truy cập ${d / 3_600_000} giờ trước"
        else -> "Truy cập " + SimpleDateFormat("dd/MM/yyyy", Locale.US).format(Date(ts))
    }
}

const val HIDDEN_TEXT = "Ẩn trạng thái truy cập"
const val ONLINE_TEXT = "Đang hoạt động"

/** Friends online right now, per account; refreshed every minute by [rememberOnlineSet]. */
object OnlineStore {
    val sets = androidx.compose.runtime.mutableStateMapOf<String, Set<String>>()
    private val last = java.util.concurrent.ConcurrentHashMap<String, Long>()
    suspend fun refresh(acc: String, force: Boolean = false) {
        val now = System.currentTimeMillis()
        if (!force && now - (last[acc] ?: 0) < 30_000) return
        last[acc] = now
        val a = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { runCatching { Core.call("contact.onlines", jo("acc" to acc)) as? JSONArray }.getOrNull() } ?: return
        sets[acc] = List(a.length()) { a.optString(it) }.filter { it.isNotEmpty() }.toSet()
    }
}

@Composable
fun rememberOnlineSet(acc: String): Set<String> {
    LaunchedEffect(acc) { while (true) { OnlineStore.refresh(acc); delay(60_000) } }
    return OnlineStore.sets[acc] ?: emptySet()
}

/** Fetch last-online for many uids at once; result maps uid -> display text (hidden ones are left out). */
suspend fun fetchLastOnline(acc: String, ids: List<String>): Map<String, String> {
    if (ids.isEmpty()) return emptyMap()
    val r = runCatching { Core.obj("contact.last_online", jo("acc" to acc, "ids" to JSONArray(ids.distinct().take(300)))) }.getOrNull() ?: return emptyMap()
    val now = System.currentTimeMillis()
    val out = HashMap<String, String>()
    r.keys().forEach { k ->
        val v = r.optJSONObject(k) ?: return@forEach
        val ts = v.optLong("ts")
        if (v.optBoolean("hidden")) out[k] = HIDDEN_TEXT
        else if (ts > 0) out[k] = if (now - ts < 180_000) ONLINE_TEXT else lastOnlineText(ts, now)
    }
    return out
}

/** Last-online text of one user, refreshed every minute while shown. */
@Composable
fun rememberLastOnline(acc: String, uid: String?): String? {
    val online = rememberOnlineSet(acc)
    var text by remember(acc, uid) { mutableStateOf<String?>(null) }
    LaunchedEffect(acc, uid) {
        if (uid.isNullOrBlank()) return@LaunchedEffect
        while (true) {
            fetchLastOnline(acc, listOf(uid))[uid]?.let { text = it }
            delay(60_000)
        }
    }
    return if (uid != null && uid in online) ONLINE_TEXT else text
}

/** Last-online texts for a list (members, friends): fetched in small batches, visible-first. */
@Composable
fun rememberLastOnlineMap(acc: String, ids: List<String>): Map<String, String> {
    val map = remember(acc) { mutableStateMapOf<String, String>() }
    val online = rememberOnlineSet(acc)
    LaunchedEffect(acc, ids) {
        ids.filter { it !in map }.take(300).chunked(40).forEach { chunk -> map.putAll(fetchLastOnline(acc, chunk)) }
    }
    return if (online.isEmpty()) map else map + online.filter { it in ids }.associateWith { ONLINE_TEXT }
}

/** Full-size avatar viewer with download to the gallery and share. */
@Composable
fun AvatarViewer(url: String, name: String, onClose: () -> Unit) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    var file by remember { mutableStateOf<File?>(null) }
    var failed by remember { mutableStateOf(false) }
    LaunchedEffect(url) {
        val f = File(ctx.cacheDir, "share").apply { mkdirs() }.let { File(it, "avatar_${url.hashCode()}.jpg") }
        val ok = withContext(Dispatchers.IO) {
            runCatching { Core.callSync("media.avatar_full", jo("url" to url, "dest" to f.absolutePath)); f.length() > 0 }.getOrDefault(false)
        }
        if (ok) file = f else failed = true
    }
    DisposableEffect(Unit) { onDispose { file?.delete() } }
    val bmp = remember(file) { file?.let { runCatching { android.graphics.BitmapFactory.decodeFile(it.absolutePath)?.asImageBitmap() }.getOrNull() } }
    Dialog(onDismissRequest = onClose, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        Box(Modifier.fillMaxSize().background(Color.Black)) {
            when {
                bmp != null -> com.leha.zaleha.ui.components.ZoomableBox(Modifier.fillMaxSize()) { androidx.compose.foundation.Image(bmp, name, Modifier.fillMaxSize(), contentScale = ContentScale.Fit, filterQuality = androidx.compose.ui.graphics.FilterQuality.High) }
                failed || url.isBlank() -> Text("Không tải được ảnh đại diện", color = Color.White, modifier = Modifier.align(Alignment.Center))
                else -> CircularProgressIndicator(Modifier.align(Alignment.Center), color = Color.White)
            }
            Row(Modifier.align(Alignment.TopStart).fillMaxWidth().safeDrawingPadding().padding(8.dp), verticalAlignment = Alignment.CenterVertically) {
                IconButton(onClick = onClose) { Icon(Icons.Filled.Close, "Đóng", tint = Color.White) }
                Text(name + (bmp?.let { " · ${it.width}×${it.height}px" } ?: ""), color = Color.White, modifier = Modifier.weight(1f))
                val f = file
                if (f != null) {
                    IconButton(onClick = {
                        scope.launch {
                            val ok = saveFileToGallery(ctx, f, "ZaLEHA_avatar_${System.currentTimeMillis()}.jpg")
                            android.widget.Toast.makeText(ctx, if (ok) "Đã lưu avatar nét nhất ${bmp?.width ?: 0}×${bmp?.height ?: 0}px vào Thư viện (Pictures/ZaLEHA)" else "Không lưu được ảnh", android.widget.Toast.LENGTH_SHORT).show()
                        }
                    }) { Icon(Icons.Outlined.Download, "Tải ảnh đại diện", tint = Color.White) }
                    IconButton(onClick = {
                        runCatching {
                            val uri = FileProvider.getUriForFile(ctx, ctx.packageName + ".files", f)
                            ctx.startActivity(Intent.createChooser(Intent(Intent.ACTION_SEND).setType("image/jpeg").putExtra(Intent.EXTRA_STREAM, uri)
                                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION), "Chia sẻ ảnh"))
                        }
                    }) { Icon(Icons.Outlined.Share, "Chia sẻ", tint = Color.White) }
                }
            }
        }
    }
}

/** Copy a plain (already decrypted, non-secret) file into Pictures/ZaLEHA. */
suspend fun saveFileToGallery(ctx: Context, f: File, name: String): Boolean = withContext(Dispatchers.IO) {
    runCatching {
        if (Build.VERSION.SDK_INT >= 29) {
            val cv = ContentValues().apply {
                put(MediaStore.Images.Media.DISPLAY_NAME, name)
                put(MediaStore.Images.Media.MIME_TYPE, "image/jpeg")
                put(MediaStore.Images.Media.RELATIVE_PATH, Environment.DIRECTORY_PICTURES + "/ZaLEHA")
            }
            val uri = ctx.contentResolver.insert(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, cv) ?: return@runCatching false
            ctx.contentResolver.openOutputStream(uri)?.use { out -> f.inputStream().use { it.copyTo(out) } }
            true
        } else {
            @Suppress("DEPRECATION")
            val dir = File(Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_PICTURES), "ZaLEHA").apply { mkdirs() }
            f.copyTo(File(dir, name), overwrite = true)
            true
        }
    }.getOrDefault(false)
}
