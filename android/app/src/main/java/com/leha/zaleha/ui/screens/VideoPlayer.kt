package com.leha.zaleha.ui.screens

import android.net.Uri
import android.widget.MediaController
import android.widget.VideoView
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.outlined.Download
import androidx.compose.material.icons.outlined.OpenInNew
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import com.leha.zaleha.core.Core
import com.leha.zaleha.core.Msg
import com.leha.zaleha.core.jo
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File

/**
 * In-app video playback. Not yet cached: streams straight from Zalo's CDN (nothing written in clear);
 * cached: decrypts to a private temp file that is deleted when the player closes.
 */
@Composable
fun VideoPlayerDialog(acc: String, m: Msg, onClose: () -> Unit) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    val id = m.items.firstOrNull()?.id ?: run { onClose(); return }
    var uri by remember { mutableStateOf<Uri?>(null) }
    var temp by remember { mutableStateOf<File?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var buffering by remember { mutableStateOf(true) }
    LaunchedEffect(id) {
        val remote = withContext(Dispatchers.IO) { runCatching { Core.callSync("media.stream_url", jo("acc" to acc, "media" to id)) as? String }.getOrNull() }
        if (remote != null && remote.startsWith("https://")) { uri = Uri.parse(remote); return@LaunchedEffect }
        val f = exportMedia(ctx, acc, m)
        if (f == null) error = "Không tải được video" else { temp = f; uri = Uri.fromFile(f) }
    }
    DisposableEffect(Unit) { onDispose { temp?.delete() } }
    Dialog(onDismissRequest = onClose, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        Box(Modifier.fillMaxSize().background(Color.Black)) {
            val u = uri
            // Pinch / double-tap to zoom the video, drag to pan while zoomed.
            if (u != null) com.leha.zaleha.ui.components.ZoomableBox(Modifier.fillMaxSize()) { AndroidView(
                factory = { c ->
                    VideoView(c).apply {
                        val mc = MediaController(c)
                        mc.setAnchorView(this)
                        setMediaController(mc)
                        setOnPreparedListener { buffering = false; start() }
                        setOnInfoListener { _, what, _ ->
                            if (what == android.media.MediaPlayer.MEDIA_INFO_BUFFERING_START) buffering = true
                            if (what == android.media.MediaPlayer.MEDIA_INFO_BUFFERING_END || what == android.media.MediaPlayer.MEDIA_INFO_VIDEO_RENDERING_START) buffering = false
                            false
                        }
                        setOnErrorListener { _, _, _ -> error = "Máy không phát được video này"; buffering = false; true }
                        setVideoURI(u)
                    }
                },
                onRelease = { it.stopPlayback() },
                modifier = Modifier.fillMaxWidth(),
            ) }
            if (buffering && error == null) CircularProgressIndicator(Modifier.align(Alignment.Center), color = Color.White)
            error?.let { Text(it, color = Color.White, modifier = Modifier.align(Alignment.Center)) }
            Row(Modifier.align(Alignment.TopStart).fillMaxWidth().safeDrawingPadding().padding(8.dp), verticalAlignment = Alignment.CenterVertically) {
                IconButton(onClick = onClose) { Icon(Icons.Filled.Close, "Đóng", tint = Color.White) }
                Spacer(Modifier.weight(1f))
                IconButton(onClick = { scope.launch { openMedia(ctx, acc, m) } }) { Icon(Icons.Outlined.OpenInNew, "Mở bằng app khác", tint = Color.White) }
                IconButton(onClick = {
                    scope.launch {
                        val f = exportMedia(ctx, acc, m)
                        val ok = f != null && saveVideoToGallery(ctx, f)
                        f?.delete()
                        android.widget.Toast.makeText(ctx, if (ok) "Đã lưu video vào Thư viện (Movies/ZaLEHA)" else "Không lưu được video", android.widget.Toast.LENGTH_SHORT).show()
                    }
                }) { Icon(Icons.Outlined.Download, "Tải video", tint = Color.White) }
            }
        }
    }
}

private suspend fun saveVideoToGallery(ctx: android.content.Context, f: File): Boolean = withContext(Dispatchers.IO) {
    runCatching {
        val name = "ZaLEHA_${System.currentTimeMillis()}.mp4"
        if (android.os.Build.VERSION.SDK_INT >= 29) {
            val cv = android.content.ContentValues().apply {
                put(android.provider.MediaStore.Video.Media.DISPLAY_NAME, name)
                put(android.provider.MediaStore.Video.Media.MIME_TYPE, "video/mp4")
                put(android.provider.MediaStore.Video.Media.RELATIVE_PATH, android.os.Environment.DIRECTORY_MOVIES + "/ZaLEHA")
            }
            val uri = ctx.contentResolver.insert(android.provider.MediaStore.Video.Media.EXTERNAL_CONTENT_URI, cv) ?: return@runCatching false
            ctx.contentResolver.openOutputStream(uri)?.use { out -> f.inputStream().use { it.copyTo(out) } }
            true
        } else {
            @Suppress("DEPRECATION")
            val dir = File(android.os.Environment.getExternalStoragePublicDirectory(android.os.Environment.DIRECTORY_MOVIES), "ZaLEHA").apply { mkdirs() }
            f.copyTo(File(dir, name), overwrite = true); true
        }
    }.getOrDefault(false)
}
