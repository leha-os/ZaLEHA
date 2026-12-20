package com.leha.zaleha.ui.screens

import android.Manifest
import android.annotation.SuppressLint
import android.content.Context
import android.content.pm.PackageManager
import android.location.Location
import android.location.LocationManager
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Undo
import androidx.compose.material.icons.filled.*
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.core.content.ContextCompat
import com.leha.zaleha.core.Core
import com.leha.zaleha.core.jo
import com.leha.zaleha.core.map
import com.leha.zaleha.ui.AppVM
import com.leha.zaleha.ui.components.Avatar
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import kotlin.coroutines.resume

/** One tile of the attach panel (round coloured icon + label), like Zalo's "…" panel. */
data class AttachTool(val icon: ImageVector, val label: String, val color: Color, val onClick: () -> Unit)

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun AttachPanel(tools: List<AttachTool>, onDismiss: () -> Unit) {
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        tools.chunked(4).forEach { row ->
            Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 6.dp)) {
                row.forEach { t ->
                    Column(
                        Modifier.weight(1f).clip(RoundedCornerShape(14.dp)).clickable { onDismiss(); t.onClick() }.padding(vertical = 8.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                        Box(Modifier.size(54.dp).clip(CircleShape).background(t.color), contentAlignment = Alignment.Center) {
                            Icon(t.icon, null, tint = Color.White, modifier = Modifier.size(28.dp))
                        }
                        Text(t.label, style = MaterialTheme.typography.labelMedium, textAlign = TextAlign.Center, maxLines = 1,
                            overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 6.dp))
                    }
                }
                repeat(4 - row.size) { Spacer(Modifier.weight(1f)) }
            }
        }
        Spacer(Modifier.height(24.dp))
    }
}

// ---------------- Location ----------------

/** Current position (network/GPS), waiting at most 12 s; null when unavailable. */
@SuppressLint("MissingPermission")
suspend fun currentLocation(ctx: Context): Location? = withContext(Dispatchers.Main) {
    val lm = ctx.getSystemService(Context.LOCATION_SERVICE) as LocationManager
    val providers = listOf(LocationManager.GPS_PROVIDER, LocationManager.NETWORK_PROVIDER).filter { runCatching { lm.isProviderEnabled(it) }.getOrDefault(false) }
    if (providers.isEmpty()) return@withContext null
    val precise = ContextCompat.checkSelfPermission(ctx, Manifest.permission.ACCESS_FINE_LOCATION) == PackageManager.PERMISSION_GRANTED
    val usable = providers.filter { precise || it != LocationManager.GPS_PROVIDER }
    fun recent(l: Location): Boolean =
        android.os.SystemClock.elapsedRealtimeNanos() - l.elapsedRealtimeNanos in 0L..120_000_000_000L
    val candidates = usable.mapNotNull { runCatching { lm.getLastKnownLocation(it) }.getOrNull() }.filter(::recent).toMutableList()
    for (provider in usable) {
        val fix = try {
            withTimeoutOrNull(6500L) {
                suspendCancellableCoroutine<Location?> { cont ->
                    if (android.os.Build.VERSION.SDK_INT >= 30) {
                        val cancel = android.os.CancellationSignal()
                        cont.invokeOnCancellation { cancel.cancel() }
                        lm.getCurrentLocation(provider, cancel, ctx.mainExecutor) { l -> if (cont.isActive) cont.resume(l) }
                    } else {
                        val listener = object : android.location.LocationListener {
                            override fun onLocationChanged(location: Location) { if (cont.isActive) cont.resume(location) }
                            override fun onProviderDisabled(provider: String) {}
                            override fun onProviderEnabled(provider: String) {}
                            override fun onStatusChanged(provider: String?, status: Int, extras: android.os.Bundle?) {}
                        }
                        @Suppress("DEPRECATION")
                        lm.requestSingleUpdate(provider, listener, android.os.Looper.getMainLooper())
                        cont.invokeOnCancellation { runCatching { lm.removeUpdates(listener) } }
                    }
                }
            }
        } catch (_: SecurityException) { null } catch (_: IllegalArgumentException) { null }
        if (fix != null && recent(fix)) {
            if (fix.hasAccuracy() && fix.accuracy <= 50f) return@withContext fix
            candidates.add(fix)
        }
    }
    candidates.filter(::recent).minByOrNull { if (it.hasAccuracy()) it.accuracy else Float.MAX_VALUE }
}

/** Asks for location permission, finds the position and sends a native Zalo location card. */
@Composable
fun rememberLocationSender(vm: AppVM, acc: String, conv: String): () -> Unit {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    fun send() = scope.launch {
        vm.toast("Đang lấy vị trí…")
        val l = currentLocation(ctx)
        if (l == null) { vm.toast("Không lấy được vị trí — bật Vị trí (GPS) của máy rồi thử lại"); return@launch }
        // Best-effort street address for the card's label bar (stock Zalo shows it).
        val address = withContext(Dispatchers.IO) {
            runCatching {
                @Suppress("DEPRECATION")
                android.location.Geocoder(ctx, java.util.Locale("vi", "VN"))
                    .getFromLocation(l.latitude, l.longitude, 1)?.firstOrNull()
                    ?.getAddressLine(0)?.trim().orEmpty()
            }.getOrDefault("")
        }
        runCatching {
            Core.obj("msg.location", jo("acc" to acc, "conv" to conv, "lat" to l.latitude, "lng" to l.longitude, "label" to "Vị trí của tôi", "address" to address))
        }.onSuccess { r ->
            // Native card is the goal; if Zalo rejected it the core already sent a
            // Maps link instead — tell the user rather than pretending it worked.
            if (!r.optBoolean("native", true)) vm.toast("Zalo chưa nhận thẻ vị trí gốc — đã gửi link bản đồ thay thế")
        }.onFailure { vm.toast(it.message ?: "Không gửi được vị trí") }
    }
    val perm = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { r ->
        if (r.values.any { it }) send() else vm.toast("Cần quyền Vị trí để gửi vị trí")
    }
    return {
        val granted = ContextCompat.checkSelfPermission(ctx, Manifest.permission.ACCESS_FINE_LOCATION) == PackageManager.PERMISSION_GRANTED ||
            ContextCompat.checkSelfPermission(ctx, Manifest.permission.ACCESS_COARSE_LOCATION) == PackageManager.PERMISSION_GRANTED
        if (granted) send() else perm.launch(arrayOf(Manifest.permission.ACCESS_FINE_LOCATION, Manifest.permission.ACCESS_COARSE_LOCATION))
    }
}

// ---------------- Contact card ----------------

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun CardPickerSheet(vm: AppVM, acc: String, conv: String, onDismiss: () -> Unit) {
    val scope = rememberCoroutineScope()
    var q by remember { mutableStateOf("") }
    var list by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    var sending by remember { mutableStateOf(false) }
    LaunchedEffect(q) { list = runCatching { Core.arr("friends.list", jo("acc" to acc, "q" to q)).map { it } }.getOrDefault(emptyList()) }
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Text("Gửi danh thiếp", fontWeight = FontWeight.Bold, modifier = Modifier.padding(horizontal = 20.dp))
        OutlinedTextField(q, { q = it }, Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp), singleLine = true,
            placeholder = { Text("Tìm bạn bè") }, leadingIcon = { Icon(Icons.Outlined.Search, null) })
        if (sending) LinearProgressIndicator(Modifier.fillMaxWidth())
        LazyColumn(Modifier.fillMaxWidth().fillMaxHeight(0.92f)) {
            items(list, key = { it.optString("id") }) { f ->
                ListItem(
                    leadingContent = { Avatar(f.optString("name"), f.optString("id"), 40.dp, url = f.optString("avatar"), acc = acc) },
                    headlineContent = { Text(f.optString("name"), maxLines = 1, overflow = TextOverflow.Ellipsis) },
                    supportingContent = { if (f.optString("phone").isNotEmpty()) Text(f.optString("phone")) },
                    modifier = Modifier.clickable(enabled = !sending) {
                        sending = true
                        scope.launch {
                            runCatching { Core.call("msg.card", jo("acc" to acc, "conv" to conv, "uid" to f.optString("id"), "phone" to f.optString("phone"))) }
                                .onSuccess { vm.toast("Đã gửi danh thiếp ${f.optString("name")}"); onDismiss() }
                                .onFailure { vm.toast(it.message ?: "Không gửi được danh thiếp") }
                            sending = false
                        }
                    },
                )
            }
        }
        Spacer(Modifier.height(16.dp))
    }
}

// ---------------- Reminder ----------------

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ReminderSheet(vm: AppVM, acc: String, conv: String, onDismiss: () -> Unit) {
    val scope = rememberCoroutineScope()
    var title by remember { mutableStateOf("") }
    val cal = remember { java.util.Calendar.getInstance().apply { add(java.util.Calendar.HOUR_OF_DAY, 1); set(java.util.Calendar.MINUTE, 0); set(java.util.Calendar.SECOND, 0); set(java.util.Calendar.MILLISECOND, 0) } }
    var at by remember { mutableLongStateOf(cal.timeInMillis) }
    var repeat by remember { mutableIntStateOf(0) }
    var pickDate by remember { mutableStateOf(false) }
    var pickTime by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    val df = remember { java.text.SimpleDateFormat("dd/MM/yyyy", java.util.Locale.US) }
    val tf = remember { java.text.SimpleDateFormat("HH:mm", java.util.Locale.US) }
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Column(Modifier.imePadding().verticalScroll(rememberScrollState()).padding(horizontal = 16.dp)) {
            Text("Tạo nhắc hẹn", fontWeight = FontWeight.Bold, fontSize = 18.sp)
            Text("Mọi người trong cuộc trò chuyện sẽ nhận được nhắc hẹn này.", style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(bottom = 8.dp))
            OutlinedTextField(title, { title = it.take(200) }, Modifier.fillMaxWidth(), label = { Text("Nội dung nhắc hẹn") }, minLines = 2)
            Row(Modifier.fillMaxWidth().padding(top = 8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedButton(onClick = { pickDate = true }, Modifier.weight(1f)) { Icon(Icons.Outlined.Event, null); Text(" " + df.format(java.util.Date(at))) }
                OutlinedButton(onClick = { pickTime = true }, Modifier.weight(1f)) { Icon(Icons.Outlined.Schedule, null); Text(" " + tf.format(java.util.Date(at))) }
            }
            Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(top = 8.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                listOf("Không lặp", "Hằng ngày", "Hằng tuần", "Hằng tháng").forEachIndexed { i, l ->
                    FilterChip(repeat == i, { repeat = i }, { Text(l, fontSize = 12.sp, maxLines = 1) })
                }
            }
            Button(
                onClick = {
                    busy = true
                    scope.launch {
                        runCatching { Core.call("conv.reminder", jo("acc" to acc, "conv" to conv, "title" to title, "start" to at, "repeat" to repeat)) }
                            .onSuccess { vm.toast("Đã tạo nhắc hẹn"); onDismiss() }
                            .onFailure { vm.toast(it.message ?: "Không tạo được nhắc hẹn") }
                        busy = false
                    }
                },
                enabled = title.isNotBlank() && !busy, modifier = Modifier.fillMaxWidth().padding(vertical = 12.dp),
            ) { Text(if (busy) "Đang tạo…" else "Tạo nhắc hẹn") }
        }
        Spacer(Modifier.height(16.dp))
    }
    if (pickDate) {
        val st = rememberDatePickerState(initialSelectedDateMillis = java.time.Instant.ofEpochMilli(at).atZone(java.time.ZoneId.systemDefault()).toLocalDate().toEpochDay() * 86_400_000L)
        DatePickerDialog(onDismissRequest = { pickDate = false }, confirmButton = {
            TextButton({
                st.selectedDateMillis?.let { d ->
                    val c = java.util.Calendar.getInstance().apply { timeInMillis = at }
                    val n = java.util.Calendar.getInstance(java.util.TimeZone.getTimeZone("UTC")).apply { timeInMillis = d }
                    c.set(n.get(java.util.Calendar.YEAR), n.get(java.util.Calendar.MONTH), n.get(java.util.Calendar.DAY_OF_MONTH))
                    at = c.timeInMillis
                }
                pickDate = false
            }) { Text("Chọn") }
        }) { DatePicker(st) }
    }
    if (pickTime) {
        val c0 = java.util.Calendar.getInstance().apply { timeInMillis = at }
        val st = rememberTimePickerState(c0.get(java.util.Calendar.HOUR_OF_DAY), c0.get(java.util.Calendar.MINUTE), true)
        AlertDialog(onDismissRequest = { pickTime = false }, text = { TimePicker(st) }, confirmButton = {
            TextButton({
                at = java.util.Calendar.getInstance().apply { timeInMillis = at; set(java.util.Calendar.HOUR_OF_DAY, st.hour); set(java.util.Calendar.MINUTE, st.minute); set(java.util.Calendar.SECOND, 0) }.timeInMillis
                pickTime = false
            }) { Text("Chọn") }
        })
    }
}

// ---------------- Quick messages ----------------

/** Saved replies: tap to put into the composer; add/delete like Zalo's "Tin nhắn nhanh". */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun QuickMessagesSheet(acc: String, onPick: (String) -> Unit, onDismiss: () -> Unit) {
    val scope = rememberCoroutineScope()
    var list by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    var adding by remember { mutableStateOf(false) }
    var key by remember { mutableStateOf("") }
    var text by remember { mutableStateOf("") }
    LaunchedEffect(acc) {
        list = runCatching { Core.arr("quick.list", jo("acc" to acc)).map { it } }.getOrDefault(emptyList())
    }
    fun save(l: List<JSONObject>) {
        list = l
        scope.launch { runCatching { Core.call("quick.save", jo("acc" to acc, "list" to JSONArray(l))) } }
    }
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 20.dp), verticalAlignment = Alignment.CenterVertically) {
            Text("Tin nhắn nhanh", fontWeight = FontWeight.Bold, fontSize = 18.sp, modifier = Modifier.weight(1f))
            TextButton(onClick = { adding = !adding }) { Text(if (adding) "Đóng" else "+ Thêm") }
        }
        if (adding) Column(Modifier.padding(horizontal = 16.dp)) {
            OutlinedTextField(key, { key = it.take(20) }, Modifier.fillMaxWidth(), singleLine = true, label = { Text("Phím tắt (vd: chao)") })
            OutlinedTextField(text, { text = it.take(2000) }, Modifier.fillMaxWidth().padding(top = 6.dp), minLines = 2, label = { Text("Nội dung") })
            Button(onClick = {
                save(list + JSONObject().put("key", key.trim()).put("text", text.trim()))
                key = ""; text = ""; adding = false
            }, enabled = text.isNotBlank(), modifier = Modifier.fillMaxWidth().padding(vertical = 8.dp)) { Text("Lưu") }
        }
        if (list.isEmpty() && !adding) Text("Chưa có tin nhắn nhanh. Bấm + Thêm để lưu câu hay dùng.", Modifier.padding(20.dp),
            color = MaterialTheme.colorScheme.onSurfaceVariant)
        LazyColumn(Modifier.fillMaxWidth().fillMaxHeight(0.92f)) {
            items(list.size) { i ->
                val q = list[i]
                ListItem(
                    headlineContent = { Text(q.optString("text"), maxLines = 2, overflow = TextOverflow.Ellipsis) },
                    overlineContent = { if (q.optString("key").isNotEmpty()) Text("/" + q.optString("key")) },
                    trailingContent = { IconButton(onClick = { save(list.filterIndexed { j, _ -> j != i }) }) { Icon(Icons.Outlined.Delete, "Xoá") } },
                    modifier = Modifier.clickable { onPick(q.optString("text")); onDismiss() },
                )
            }
        }
        Spacer(Modifier.height(16.dp))
    }
}

// ---------------- Drawing ----------------

private data class Stroke2(val points: List<Offset>, val color: Color, val width: Float)

/** Finger drawing that is sent as a PNG photo (Zalo "Vẽ hình"). */
@Composable
fun DrawDialog(onSend: (File) -> Unit, onDismiss: () -> Unit) {
    val ctx = LocalContext.current
    val strokes = remember { mutableStateListOf<Stroke2>() }
    var current by remember { mutableStateOf<List<Offset>>(emptyList()) }
    var color by remember { mutableStateOf(Color(0xFF111111)) }
    var width by remember { mutableFloatStateOf(10f) }
    var size by remember { mutableStateOf(IntSize.Zero) }
    val palette = listOf(Color(0xFF111111), Color(0xFFDB342E), Color(0xFFF27806), Color(0xFFF7B503), Color(0xFF15A85F), Color(0xFF0068FF), Color(0xFF8E24AA))
    Dialog(onDismissRequest = onDismiss, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        Column(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.surface).safeDrawingPadding()) {
            Row(Modifier.fillMaxWidth().padding(4.dp), verticalAlignment = Alignment.CenterVertically) {
                IconButton(onClick = onDismiss) { Icon(Icons.Filled.Close, "Đóng") }
                Text("Vẽ hình", fontWeight = FontWeight.Bold, modifier = Modifier.weight(1f))
                IconButton(onClick = { if (strokes.isNotEmpty()) strokes.removeAt(strokes.lastIndex) }) { Icon(Icons.AutoMirrored.Filled.Undo, "Hoàn tác") }
                IconButton(onClick = { strokes.clear() }) { Icon(Icons.Outlined.DeleteSweep, "Xoá hết") }
                Button(onClick = {
                    if (strokes.isEmpty() || size.width == 0) return@Button
                    val bmp = android.graphics.Bitmap.createBitmap(size.width, size.height, android.graphics.Bitmap.Config.ARGB_8888)
                    val cv = android.graphics.Canvas(bmp)
                    cv.drawColor(android.graphics.Color.WHITE)
                    strokes.forEach { s ->
                        val p = android.graphics.Paint().apply {
                            isAntiAlias = true; style = android.graphics.Paint.Style.STROKE; strokeWidth = s.width
                            strokeCap = android.graphics.Paint.Cap.ROUND; strokeJoin = android.graphics.Paint.Join.ROUND; this.color = s.color.toArgb()
                        }
                        val path = android.graphics.Path()
                        s.points.forEachIndexed { i, o -> if (i == 0) path.moveTo(o.x, o.y) else path.lineTo(o.x, o.y) }
                        if (s.points.size == 1) path.lineTo(s.points[0].x + 0.1f, s.points[0].y)
                        cv.drawPath(path, p)
                    }
                    val f = File(File(ctx.cacheDir, "up").apply { mkdirs() }, "ve_${System.nanoTime()}.png")
                    f.outputStream().use { bmp.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, it) }
                    onSend(f)
                }, enabled = strokes.isNotEmpty()) { Text("Gửi") }
            }
            Box(
                Modifier.weight(1f).fillMaxWidth().padding(8.dp).clip(RoundedCornerShape(12.dp)).background(Color.White)
                    .onSizeChanged { size = it }
                    .pointerInput(Unit) {
                        detectDragGestures(
                            onDragStart = { o -> current = listOf(o) },
                            onDrag = { ch, _ -> current = current + ch.position },
                            onDragEnd = { strokes += Stroke2(current, color, width); current = emptyList() },
                        )
                    },
            ) {
                Canvas(Modifier.fillMaxSize()) {
                    fun draw(pts: List<Offset>, c: Color, w: Float) {
                        if (pts.isEmpty()) return
                        val p = Path().apply { moveTo(pts[0].x, pts[0].y); pts.drop(1).forEach { lineTo(it.x, it.y) } }
                        drawPath(p, c, style = Stroke(w, cap = StrokeCap.Round, join = StrokeJoin.Round))
                    }
                    strokes.forEach { draw(it.points, it.color, it.width) }
                    draw(current, color, width)
                }
            }
            Row(Modifier.fillMaxWidth().padding(12.dp), verticalAlignment = Alignment.CenterVertically) {
                palette.forEach { c ->
                    Box(Modifier.padding(4.dp).size(30.dp).clip(CircleShape).background(c)
                        .border(if (c == color) 3.dp else 0.dp, MaterialTheme.colorScheme.primary, CircleShape).clickable { color = c })
                }
                Spacer(Modifier.weight(1f))
                listOf(5f, 10f, 20f).forEach { w ->
                    Box(Modifier.padding(4.dp).size(34.dp).clip(CircleShape)
                        .background(if (w == width) MaterialTheme.colorScheme.primaryContainer else Color.Transparent).clickable { width = w },
                        contentAlignment = Alignment.Center) { Box(Modifier.size((w / 1.2f).dp).clip(CircleShape).background(color)) }
                }
            }
        }
    }
}
