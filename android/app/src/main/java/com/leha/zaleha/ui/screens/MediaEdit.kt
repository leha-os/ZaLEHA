package com.leha.zaleha.ui.screens

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Matrix
import android.media.*
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File
import java.nio.ByteBuffer

private fun bitmapEdit(path: String, turns: Int, square: Boolean, preview: Boolean): Bitmap {
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeFile(path, bounds)
    require(bounds.outWidth > 0 && bounds.outHeight > 0) { "Không đọc được ảnh" }
    val options = BitmapFactory.Options()
    if (preview) {
        while (maxOf(bounds.outWidth, bounds.outHeight) / options.inSampleSize.coerceAtLeast(1) > 1024)
            options.inSampleSize = options.inSampleSize.coerceAtLeast(1) * 2
    } else require(bounds.outWidth.toLong() * bounds.outHeight < Runtime.getRuntime().maxMemory() / 16) {
        "Ảnh quá lớn để sửa an toàn trên máy này"
    }
    val img = requireNotNull(BitmapFactory.decodeFile(path, options))
    val exif = android.media.ExifInterface(path)
    val transform = Matrix().apply {
        when (exif.getAttributeInt(android.media.ExifInterface.TAG_ORIENTATION, 1)) {
            2 -> setScale(-1f, 1f)
            3 -> setRotate(180f)
            4 -> setScale(1f, -1f)
            5 -> { setScale(-1f, 1f); postRotate(-90f) }
            6 -> setRotate(90f)
            7 -> { setScale(-1f, 1f); postRotate(90f) }
            8 -> setRotate(270f)
        }
        postRotate(turns * 90f)
    }
    val side = minOf(img.width, img.height)
    val w = if (square) side else img.width
    val h = if (square) side else img.height
    return Bitmap.createBitmap(img, (img.width - w)/2, (img.height - h)/2, w, h, transform, true)
}

// Remux without re-encoding. Start on the first decodable frame at or after the cut.
private fun trimVideo(path: String, dest: File, from: Long, end: Long, mute: Boolean) {
    val extractor = MediaExtractor()
    try {
        extractor.setDataSource(path)
        val mux = MediaMuxer(dest.path, MediaMuxer.OutputFormat.MUXER_OUTPUT_MPEG_4)
        try {
            val tracks = mutableMapOf<Int,Int>()
            var video = -1
            var capacity = 4 * 1024 * 1024
            for (i in 0 until extractor.trackCount) {
                val fmt = extractor.getTrackFormat(i)
                val mime = fmt.getString(MediaFormat.KEY_MIME).orEmpty()
                if (mime.startsWith("video/") && video == -1) {
                    video = i
                    if (fmt.containsKey(MediaFormat.KEY_ROTATION)) mux.setOrientationHint(fmt.getInteger(MediaFormat.KEY_ROTATION))
                } else if (mute || !mime.startsWith("audio/")) continue
                if (fmt.containsKey(MediaFormat.KEY_MAX_INPUT_SIZE)) capacity = maxOf(capacity, fmt.getInteger(MediaFormat.KEY_MAX_INPUT_SIZE))
                tracks[i] = mux.addTrack(fmt)
            }
            require(video >= 0 && capacity <= 32 * 1024 * 1024) { "Video không hỗ trợ chỉnh sửa" }
            extractor.selectTrack(video)
            extractor.seekTo(from, MediaExtractor.SEEK_TO_NEXT_SYNC)
            val start = extractor.sampleTime
            require(start >= from && start < end) { "Đoạn quá ngắn, hãy chọn điểm đầu sớm hơn" }
            tracks.keys.filter { it != video }.forEach { extractor.selectTrack(it) }
            mux.start()
            val buf = ByteBuffer.allocateDirect(capacity)
            val info = MediaCodec.BufferInfo()
            var frames = 0
            while (extractor.sampleTrackIndex >= 0 && extractor.sampleTime < end) {
                if (extractor.sampleTime >= start) {
                    buf.clear()
                    val size = extractor.readSampleData(buf, 0)
                    if (size < 0) break
                    val sync = extractor.sampleFlags and MediaExtractor.SAMPLE_FLAG_SYNC != 0
                    info.set(0, size, extractor.sampleTime - start, if (sync) MediaCodec.BUFFER_FLAG_KEY_FRAME else 0)
                    mux.writeSampleData(tracks.getValue(extractor.sampleTrackIndex), buf, info)
                    if (extractor.sampleTrackIndex == video) frames++
                }
                if (!extractor.advance()) break
            }
            require(frames > 0) { "Đoạn đã chọn không có hình" }
            mux.stop()
        } finally { mux.release() }
    } finally { extractor.release() }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun MediaEdit(input: Picked, dismiss: () -> Unit, send: (Picked) -> Unit) {
    val video = input.mime.startsWith("video/")
    var rotation by remember { mutableIntStateOf(0) }
    var square by remember { mutableStateOf(false) }
    var mute by remember { mutableStateOf(false) }
    var duration by remember { mutableLongStateOf(0) }
    var range by remember { mutableStateOf(0f..1f) }
    var preview by remember { mutableStateOf<Bitmap?>(null) }
    var error by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    LaunchedEffect(input, rotation, square, range.start) {
        error = ""
        preview = null
        if (video) kotlinx.coroutines.delay(160)
        try {
            val frame = withContext(Dispatchers.IO) {
                if (video) {
                    val r = MediaMetadataRetriever()
                    try {
                        r.setDataSource(input.path)
                        val ms = r.extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION)?.toLongOrNull() ?: 0
                        require(ms > 0)
                        Pair(r.getFrameAtTime((ms * 1000 * range.start).toLong(), MediaMetadataRetriever.OPTION_NEXT_SYNC), ms)
                    } finally { r.release() }
                } else Pair(bitmapEdit(input.path, rotation, square, true), 0L)
            }
            duration = frame.second
            preview = frame.first
            if (preview == null) error = "Không có hình xem trước tại mốc này"
        } catch (e: kotlinx.coroutines.CancellationException) { throw e }
        catch (_: Exception) { error = "Không đọc được tệp để chỉnh sửa" }
    }
    ModalBottomSheet(onDismissRequest = { if (!busy) dismiss() }, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(20.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Text(if (video) "Cắt video" else "Chỉnh ảnh", style = MaterialTheme.typography.titleLarge)
            preview?.let { Image(it.asImageBitmap(), "Xem trước", Modifier.fillMaxWidth().height(240.dp)) }
            if (video) {
                Text("%.1f – %.1f giây".format(range.start * duration / 1000f, range.endInclusive * duration / 1000f))
                RangeSlider(value = range, onValueChange = { range = it }, enabled = !busy)
                Text("Điểm đầu sẽ dịch tới khung hình chính kế tiếp.", style = MaterialTheme.typography.bodySmall)
                FilterChip(mute, { mute = !mute }, { Text("Bỏ âm thanh") }, enabled = !busy)
            } else Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedButton({ rotation = (rotation + 1) % 4 }, enabled = !busy) { Text("Xoay 90°") }
                FilterChip(square, { square = !square }, { Text("Cắt vuông") }, enabled = !busy)
            }
            if (error.isNotBlank()) Text(error, color = MaterialTheme.colorScheme.error)
            Button(enabled = !busy && preview != null, modifier = Modifier.fillMaxWidth(), onClick = {
                busy = true
                scope.launch {
                    try {
                        val edited = withContext(Dispatchers.IO) {
                            val output = File.createTempFile("edit_", if (video) ".mp4" else ".png", File(input.path).parentFile)
                            try {
                                if (video) trimVideo(input.path, output, (range.start * duration * 1000).toLong(), (range.endInclusive * duration * 1000).toLong(), mute)
                                else output.outputStream().use { check(bitmapEdit(input.path, rotation, square, false).compress(Bitmap.CompressFormat.PNG, 100, it)) }
                                Picked(output.path, output.name, if (video) "video/mp4" else "image/png")
                            } catch (e: Exception) { output.delete(); throw e }
                        }
                        send(edited)
                    } catch (e: Exception) { error = e.message ?: "Không lưu được bản sửa" }
                    finally { busy = false }
                }
            }) { Text(if (busy) "Đang xử lý…" else "Gửi bản đã sửa") }
        }
    }
}
