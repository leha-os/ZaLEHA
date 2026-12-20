package com.leha.zaleha.ui.screens

import android.Manifest
import android.content.ClipData
import android.content.Context
import android.content.pm.PackageManager
import android.net.Uri
import android.provider.OpenableColumns
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material.icons.automirrored.filled.Undo
import androidx.compose.material.icons.automirrored.filled.Redo
import androidx.compose.material.icons.filled.*
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.ContextCompat
import com.leha.zaleha.UiState
import com.leha.zaleha.core.Core
import com.leha.zaleha.core.MediaItem
import com.leha.zaleha.core.Msg
import com.leha.zaleha.core.jo
import com.leha.zaleha.core.map
import com.leha.zaleha.media.VoiceRecorder
import com.leha.zaleha.notify.Notifier
import com.leha.zaleha.ui.AppVM
import com.leha.zaleha.ui.Fmt
import com.leha.zaleha.ui.Screen
import com.leha.zaleha.ui.components.Avatar
import com.leha.zaleha.ui.components.OnHeader
import com.leha.zaleha.ui.components.headerColor
import com.leha.zaleha.ui.components.SpanColors
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.File

private const val PAGE = 50

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ChatScreen(vm: AppVM, s: Screen.Chat) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    val msgs = remember { mutableStateListOf<Msg>() }
    var loading by remember { mutableStateOf(false) }
    var end by remember { mutableStateOf(false) }
    var title by remember { mutableStateOf(s.title) }
    var isGroup by remember { mutableStateOf(false) }
    var avatarUrl by remember { mutableStateOf("") }
    var typing by remember { mutableStateOf<String?>(null) }
    var pins by remember { mutableStateOf<List<Msg>>(emptyList()) }
    var replyTo by remember { mutableStateOf<Msg?>(null) }
    var actionMsg by remember { mutableStateOf<Msg?>(null) }
    var forwardMsg by remember { mutableStateOf<Msg?>(null) }
    var viewer by remember { mutableStateOf<Pair<List<MediaItem>, Int>?>(null) }
    var videoMsg by remember { mutableStateOf<Msg?>(null) }
    var showPins by remember { mutableStateOf(false) }
    var selectMsg by remember { mutableStateOf<Msg?>(null) }
    var aiText by remember { mutableStateOf<String?>(null) }
    var convLocked by remember { mutableStateOf(false) }
    var unlockPin by remember { mutableStateOf("") }
    var callVideo by remember { mutableStateOf<Boolean?>(null) }
    var profileOf by remember { mutableStateOf<String?>(null) }
    var phoneSync by remember { mutableStateOf(false) }
    val listState = rememberLazyListState()
    var showNote by remember { mutableStateOf(false) }
    val accLabel = vm.accounts.firstOrNull { it.id == s.acc }?.label ?: ""

    suspend fun loadOlder() {
        if (loading || end) return
        loading = true
        val last = msgs.lastOrNull()
        val args = jo("acc" to s.acc, "conv" to s.conv, "limit" to PAGE)
        if (last != null) { args.put("beforeTs", last.ts); args.put("beforeRow", last.rowid) }
        var page = runCatching { Core.arr("msg.page", args).map { Msg.from(it) } }.getOrDefault(emptyList())
        if (page.size < PAGE && s.conv.startsWith("g")) {
            // Local history ran out: fetch older group messages from the server (Zalo cloud).
            val got = runCatching { (Core.call("conv.fetch_older", jo("acc" to s.acc, "conv" to s.conv)) as? Number)?.toInt() ?: 0 }.getOrDefault(0)
            if (got > 0) page = runCatching { Core.arr("msg.page", args).map { Msg.from(it) } }.getOrDefault(page)
        }
        val known = msgs.mapTo(HashSet()) { it.id }
        msgs.addAll(page.filter { it.id !in known })
        if (page.size < PAGE) end = true
        loading = false
    }
    suspend fun loadPins() {
        pins = runCatching { Core.arr("conv.pins", jo("acc" to s.acc, "conv" to s.conv)).map { Msg.from(it) } }.getOrDefault(emptyList())
    }
    fun upsert(m: Msg, isNew: Boolean) {
        val i = msgs.indexOfFirst { it.id == m.id }
        if (i >= 0) msgs[i] = m else if (isNew) {
            msgs.add(0, m)
            if (listState.firstVisibleItemIndex <= 2) scope.launch { listState.animateScrollToItem(0) }
        }
    }

    DisposableEffect(s.acc, s.conv) {
        UiState.openAcc = s.acc
        UiState.openConv = s.conv
        Notifier.cancelFor(ctx, s.acc, s.conv)
        scope.launch { runCatching { Core.call("conv.open", jo("acc" to s.acc, "conv" to s.conv)) } }
        onDispose {
            UiState.openAcc = null
            UiState.openConv = null
            runCatching { Core.callSync("conv.close", jo("acc" to s.acc)) }
        }
    }
    LaunchedEffect(s.conv) {
        convLocked = runCatching { Core.obj("conv.lock_state", jo("acc" to s.acc, "conv" to s.conv)).optBoolean("locked") }.getOrDefault(false)
        runCatching { Core.obj("conv.get", jo("acc" to s.acc, "conv" to s.conv)) }.getOrNull()?.let {
            if (it.optString("title").isNotEmpty()) title = it.optString("title")
            avatarUrl = it.optString("avatar")
            isGroup = it.optInt("kind") == 1
        }
        // Strangers often arrive without a name/avatar: look the profile up once and remember it.
        fun badTitle(t: String) = t.isBlank() || t == "?" || t == s.conv.removePrefix("u_") || (t.length >= 9 && t.all { it.isDigit() })
        if (!isGroup && s.conv.startsWith("u_") && (badTitle(title) || avatarUrl.isBlank())) {
            runCatching { Core.obj("contact.info", jo("acc" to s.acc, "uid" to s.conv.removePrefix("u_"))) }.getOrNull()?.let { p ->
                val n = p.optString("name")
                if (n.isNotBlank() && badTitle(title)) {
                    title = n
                    runCatching { Core.call("conv.start", jo("acc" to s.acc, "conv" to s.conv, "title" to n)) }
                }
                if (avatarUrl.isBlank()) avatarUrl = p.optString("avatar")
            }
        }
        if (msgs.isEmpty() && !convLocked) loadOlder()
        loadPins()
    }
    LaunchedEffect(s.conv) {
        Core.events.collect { e ->
            if (e.optString("acc") != s.acc || e.optString("conv") != s.conv) return@collect
            when (e.optString("type")) {
                "message" -> e.optJSONObject("msg")?.let { upsert(Msg.from(it), true); typing = null }
                "message_updated" -> e.optJSONObject("msg")?.let { upsert(Msg.from(it), false) }
                "typing" -> { typing = e.optString("name"); launch { delay(4000); typing = null } }
                "pins_changed" -> loadPins()
                "history_loaded" -> { msgs.clear(); end = false; loadOlder() }
            }
        }
    }
    // Infinite scroll towards older messages.
    // Consecutive photos from one sender are shown as one compact album (like Zalo).
    val rows by remember { derivedStateOf { groupAlbums(msgs) } }
    fun rowOf(id: String) = rows.indexOfFirst { r -> id in r.ids }
    val nearEnd by remember { derivedStateOf { (listState.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: 0) >= rows.size - 15 } }
    LaunchedEffect(nearEnd, msgs.size) { if (nearEnd) loadOlder() }

    fun send(method: String, args: JSONObject) = scope.launch {
        runCatching { Core.obj(method, args) }
            .onSuccess { if (it.has("id")) upsert(Msg.from(it), true) }
            .onFailure { vm.toast(it.message ?: "Không gửi được") }
    }

    if (convLocked) {
        AlertDialog(
            onDismissRequest = { vm.pop() },
            title = { Text("Hội thoại đã khoá") },
            text = { OutlinedTextField(unlockPin, { unlockPin = it }, label = { Text("Nhập PIN") }, singleLine = true) },
            confirmButton = {
                TextButton(onClick = {
                    scope.launch {
                        runCatching { Core.obj("conv.unlock", jo("acc" to s.acc, "conv" to s.conv, "pin" to unlockPin)) }
                            .onSuccess { convLocked = false; if (msgs.isEmpty()) loadOlder() }
                            .onFailure { vm.toast(it.message ?: "PIN không đúng") }
                    }
                }) { Text("Mở khoá") }
            },
            dismissButton = { TextButton(onClick = { vm.pop() }) { Text("Quay lại") } },
        )
    }
    Column(Modifier.fillMaxSize().imePadding()) {
        // Header (Zalo-style blue bar)
        OnHeader {
            Row(
                Modifier.fillMaxWidth().background(headerColor()).padding(horizontal = 2.dp, vertical = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                val peerOnline = rememberLastOnline(s.acc, if (isGroup) null else s.conv.removePrefix("u_"))
                IconButton(onClick = { vm.pop() }) { Icon(Icons.AutoMirrored.Filled.ArrowBack, "Quay lại") }
                Box(Modifier.clip(CircleShape).clickable { if (isGroup) vm.push(Screen.ConvInfo(s.acc, s.conv, title)) else profileOf = s.conv.removePrefix("u_") }) {
                    Avatar(title, s.conv, 36.dp, group = isGroup, url = avatarUrl, acc = s.acc, online = peerOnline == ONLINE_TEXT)
                }
                Spacer(Modifier.width(10.dp))
                Column(Modifier.weight(1f).clickable { vm.push(Screen.ConvInfo(s.acc, s.conv, title)) }) {
                    Text(title.takeIf { it.isNotBlank() && it != "?" && !(it.length >= 9 && it.all { c -> c.isDigit() }) } ?: "Người dùng Zalo", fontWeight = FontWeight.SemiBold, fontSize = 17.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, color = Color.White)
                    (typing?.let { "$it đang soạn tin…" } ?: peerOnline)?.let { sub ->
                        Text(sub, style = MaterialTheme.typography.labelSmall,
                            color = Color.White.copy(alpha = 0.85f), maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                }
                if (!isGroup) {
                    IconButton(onClick = { callVideo = false }) { Icon(Icons.Outlined.Call, "Gọi thoại") }
                    IconButton(onClick = { callVideo = true }) { Icon(Icons.Outlined.Videocam, "Gọi video") }
                }
                IconButton(onClick = { vm.push(Screen.Search(s.acc, s.conv, title)) }) { Icon(Icons.Outlined.Search, "Tìm trong hội thoại") }
                IconButton(onClick = { vm.push(Screen.ConvInfo(s.acc, s.conv, title)) }) { Icon(Icons.Outlined.Menu, "Tuỳ chọn hội thoại") }
            }
        }
        // Customer labels & note (tap to edit).
        ConvNoteBar(s.acc, s.conv) { showNote = true }
        // Pinned bar
        AnimatedVisibility(pins.isNotEmpty()) {
            val p = pins.firstOrNull()
            if (p != null) Row(
                Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.surface).clickable { showPins = true }.padding(horizontal = 16.dp, vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(Icons.Filled.PushPin, null, Modifier.size(16.dp), tint = MaterialTheme.colorScheme.primary)
                Spacer(Modifier.width(8.dp))
                Column(Modifier.weight(1f)) {
                    Text("Tin đã ghim (${pins.size})", style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.primary)
                    Text(previewOf(p), maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodySmall)
                }
            }
        }
        // Recalled messages show in place only (no top banner).
        HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)

        Box(Modifier.weight(1f).fillMaxWidth()) {
            LazyColumn(state = listState, reverseLayout = true, modifier = Modifier.fillMaxSize(), contentPadding = PaddingValues(vertical = 8.dp)) {
                itemsIndexed(rows, key = { _, r -> r.m.id }, contentType = { _, r -> r.m.kind }) { i, r ->
                    val m = r.m
                    val older = rows.getOrNull(i + 1)?.m
                    val newer = rows.getOrNull(i - 1)?.m
                    Column(Modifier.animateItem()) {
                        if (older == null || !Fmt.sameDay(older.ts, m.ts)) DayHeader(m.ts)
                        MessageBubble(
                            acc = s.acc, m = m,
                            showSender = isGroup && (older == null || older.sender != m.sender || !Fmt.sameDay(older.ts, m.ts)),
                            showAvatar = older == null || older.sender != m.sender || !Fmt.sameDay(older.ts, m.ts) || older.kind == Msg.SYSTEM,
                            onLong = { actionMsg = m },
                            showMeta = newer == null || newer.sender != m.sender || newer.kind == Msg.SYSTEM || newer.ts - m.ts > 5 * 60_000 || !Fmt.sameDay(newer.ts, m.ts),
                            onVideo = { vm2 -> videoMsg = vm2 },
                            onMention = { uid -> profileOf = uid },
                            onReplyClick = { rid ->
                                val idx = rowOf(rid)
                                if (idx >= 0) scope.launch { listState.animateScrollToItem(idx) }
                            },
                            onImage = { items, idx -> viewer = items to idx },
                            onVote = { opt ->
                                val p = m.poll ?: return@MessageBubble
                                val mine = p.options.mapIndexedNotNull { j, o -> if (o.mine) j else null }.toMutableSet()
                                if (p.multi) { if (!mine.add(opt)) mine.remove(opt) } else { mine.clear(); mine.add(opt) }
                                scope.launch { runCatching { Core.call("poll.vote", jo("acc" to s.acc, "poll" to p.id, "options" to mine.toList())) } }
                            },
                            onSender = { profileOf = m.sender },
                            onQuickHeart = {
                                val hearted = m.myReaction == "❤️" || m.myReaction == "❤"
                                scope.launch { runCatching { Core.call("msg.react", jo("acc" to s.acc, "msg" to m.id, "emoji" to if (hearted) "" else "❤️")) } }
                            },
                            onUser = { uid -> profileOf = uid },
                            onCallBack = if (!isGroup) ({ v -> callVideo = v }) else null,
                            onRetryOrInfo = {
                                if (m.status == -1) scope.launch {
                                    runCatching { Core.call("msg.retry", jo("acc" to s.acc, "msg" to m.id)) }
                                        .onSuccess { vm.toast("Đang gửi lại…") }.onFailure { vm.toast(it.message ?: "") }
                                } else vm.toast("Tin sẽ tự gửi khi có mạng")
                            },
                        )
                    }
                }
                if (loading) item { Box(Modifier.fillMaxWidth().padding(12.dp), contentAlignment = Alignment.Center) { CircularProgressIndicator(Modifier.size(22.dp), strokeWidth = 2.dp) } }
            }
            if (msgs.isEmpty() && end && !loading) Column(
                Modifier.align(Alignment.Center).padding(24.dp), horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Text("Chưa có tin nhắn trên ZaLEHA", fontWeight = FontWeight.SemiBold)
                Text("Tin nhắn cũ nằm trên điện thoại. Đồng bộ để xem lại.", style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(top = 4.dp, bottom = 12.dp))
                FilledTonalButton(onClick = { phoneSync = true }) { Text("📱 Lấy tin nhắn cũ từ điện thoại") }
            }
            val showJump by remember { derivedStateOf { listState.firstVisibleItemIndex > 6 } }
            if (showJump) SmallFloatingActionButton(
                onClick = { scope.launch { listState.scrollToItem(0) } },
                modifier = Modifier.align(Alignment.BottomEnd).padding(14.dp),
                containerColor = MaterialTheme.colorScheme.surface, contentColor = MaterialTheme.colorScheme.primary,
            ) { Icon(Icons.Filled.KeyboardArrowDown, "Tin mới nhất") }
        }

        Composer(
            vm = vm, acc = s.acc, conv = s.conv, replyTo = replyTo, onCancelReply = { replyTo = null },
            onSendText = { text, fmt -> send("msg.send_rich", jo("acc" to s.acc, "conv" to s.conv, "text" to text, "fmt" to fmt, "replyTo" to replyTo?.id)); replyTo = null },
            onSendSticker = { st -> send("msg.sticker", jo("acc" to s.acc, "conv" to s.conv, "sticker" to st)) },
            onSendZSticker = { st -> send("msg.zsticker", jo("acc" to s.acc, "conv" to s.conv, "sticker" to st)) },
            onSendMedia = { args -> send("msg.send_media", args.put("acc", s.acc).put("conv", s.conv).put("replyTo", replyTo?.id ?: "")); replyTo = null },
            onPoll = { q, opts, multi -> send("poll.create", jo("acc" to s.acc, "conv" to s.conv, "question" to q, "options" to opts, "multi" to multi)) },
            onNote = { showNote = true },
        )
    }

    if (showNote) ConvNoteSheet(vm, s.acc, s.conv, title) { showNote = false }
    actionMsg?.let { m ->
        MessageActions(
            m = m,
            onDismiss = { actionMsg = null },
            onReact = { e -> scope.launch { runCatching { Core.call("msg.react", jo("acc" to s.acc, "msg" to m.id, "emoji" to e)) } } },
            onReply = { replyTo = m },
            onForward = { forwardMsg = m },
            onCopy = {
                val cm = ctx.getSystemService(Context.CLIPBOARD_SERVICE) as android.content.ClipboardManager
                cm.setPrimaryClip(ClipData.newPlainText("tin nhắn", m.body))
                vm.toast("Đã sao chép")
            },
            onBulkReact = { items ->
                scope.launch {
                    runCatching {
                        Core.obj("msg.react_bulk", jo("acc" to s.acc, "msg" to m.id,
                            "items" to org.json.JSONArray(items.map { jo("emoji" to it.first, "count" to it.second) })))
                    }.onSuccess { r ->
                        vm.toast("Đã thả ${r.optInt("sent")} cảm xúc")
                    }.onFailure { vm.toast(it.message ?: "Không thả được") }
                }
            },
            onSaveDocs = {
                scope.launch {
                    runCatching {
                        val docs = Core.obj("mydocs.open", jo("acc" to s.acc)).optString("conv")
                        Core.call("msg.forward", jo("acc" to s.acc, "msg" to m.id, "dstAcc" to s.acc, "dstConv" to docs))
                    }.onSuccess { vm.toast("Đã lưu vào My Documents") }
                        .onFailure { vm.toast(it.message ?: "Không lưu được vào My Documents") }
                }
            },
            onPin = { scope.launch { runCatching { Core.call("msg.pin", jo("acc" to s.acc, "conv" to s.conv, "msg" to m.id, "pinned" to !m.pinned)) }; loadPins() } },
            onRecall = { scope.launch { runCatching { Core.call("msg.recall", jo("acc" to s.acc, "msg" to m.id)) }.onFailure { vm.toast(it.message ?: "") } } },
            onDelete = { scope.launch { runCatching { Core.call("msg.delete_remote", jo("acc" to s.acc, "msg" to m.id, "forAll" to false)) }; msgs.removeAll { it.id == m.id } } },
            isGroup = s.conv.startsWith("g"),
            onRecallDelete = {
                scope.launch {
                    runCatching { Core.call("msg.recall_delete", jo("acc" to s.acc, "msg" to m.id)) }
                        .onSuccess { msgs.removeAll { it.id == m.id } }.onFailure { vm.toast(it.message ?: "") }
                }
            },
            onCallBack = if (m.body.startsWith("📞") && !s.conv.startsWith("g")) ({ callVideo = m.body.contains("video", ignoreCase = true) }) else null,
            onSave = if (m.items.isNotEmpty() && (m.kind == Msg.IMAGE || m.kind == Msg.VIDEO)) ({
                scope.launch {
                    var ok = true
                    m.items.forEach { ok = saveToGallery(ctx, s.acc, it.id) && ok }
                    vm.toast(if (ok) "Đã lưu vào Thư viện ảnh" else "Không lưu được")
                }
            }) else null,
            onRetry = if (m.status == -1) ({ scope.launch { runCatching { Core.call("msg.retry", jo("acc" to s.acc, "msg" to m.id)) }.onFailure { vm.toast(it.message ?: "") } } }) else null,
            onAiText = { action ->
                vm.toast("AI đang xử lý…")
                scope.launch {
                    runCatching { Core.obj(action, jo("acc" to s.acc, "msg" to m.id)) }
                        .onSuccess { r -> aiText = r.optString("text").ifBlank { "Không có kết quả" } }
                        .onFailure { vm.toast(it.message ?: "AI lỗi (cần khoá Gemini)") }
                }
            },
            onReceipt = if (m.items.isNotEmpty() && m.kind == Msg.IMAGE) ({
                vm.toast("Gemini đang đọc ảnh…")
                scope.launch {
                    runCatching { Core.obj("ai.read_receipt", jo("acc" to s.acc, "msg" to m.id)) }
                        .onSuccess { r -> vm.toast(if (r.optBoolean("ok")) "Đã ghi: " + r.optString("text").take(120) else r.optString("text")) }
                        .onFailure { vm.toast(it.message ?: "AI lỗi") }
                }
            }) else null,
        )
    }
    forwardMsg?.let { m ->
        ForwardSheet(vm, s.acc, m) { forwardMsg = null }
    }
    // Browser-style partial text selection: long-press, drag the handles, Copy.
    selectMsg?.let { m ->
        AlertDialog(
            onDismissRequest = { selectMsg = null },
            title = { Text("Chọn văn bản") },
            text = {
                Column(Modifier.verticalScroll(rememberScrollState())) {
                    androidx.compose.foundation.text.selection.SelectionContainer {
                        Text(m.body, style = MaterialTheme.typography.bodyLarge)
                    }
                    Text("Nhấn giữ rồi kéo hai đầu để chọn đoạn cần sao chép.", style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(top = 12.dp))
                }
            },
            confirmButton = {
                TextButton(onClick = {
                    val cm = ctx.getSystemService(Context.CLIPBOARD_SERVICE) as android.content.ClipboardManager
                    cm.setPrimaryClip(ClipData.newPlainText("tin nhắn", m.body))
                    selectMsg = null; vm.toast("Đã sao chép cả tin")
                }) { Text("Sao chép cả tin") }
            },
            dismissButton = { TextButton(onClick = { selectMsg = null }) { Text("Đóng") } },
        )
    }
    aiText?.let { txt ->
        AlertDialog(
            onDismissRequest = { aiText = null },
            title = { Text("Kết quả AI") },
            text = {
                Column(Modifier.verticalScroll(rememberScrollState())) {
                    androidx.compose.foundation.text.selection.SelectionContainer {
                        Text(txt, style = MaterialTheme.typography.bodyLarge)
                    }
                }
            },
            confirmButton = {
                TextButton(onClick = {
                    val cm = ctx.getSystemService(Context.CLIPBOARD_SERVICE) as android.content.ClipboardManager
                    cm.setPrimaryClip(ClipData.newPlainText("AI", txt))
                    aiText = null; vm.toast("Đã sao chép")
                }) { Text("Sao chép") }
            },
            dismissButton = { TextButton(onClick = { aiText = null }) { Text("Đóng") } },
        )
    }
    viewer?.let { (items, idx) -> ImageViewer(s.acc, items, idx) { viewer = null } }
    videoMsg?.let { m -> VideoPlayerDialog(s.acc, m) { videoMsg = null } }
    if (phoneSync) PhoneSyncSheet(vm, s.acc) { phoneSync = false }
    callVideo?.let { video -> CallDialog(vm, s.acc, s.conv, title, video) { callVideo = null } }
    profileOf?.let { uid -> ProfileSheet(vm, s.acc, uid) { profileOf = null } }
    if (showPins) {
        ModalBottomSheet(onDismissRequest = { showPins = false }, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
            Text("Tin đã ghim", fontWeight = FontWeight.Bold, modifier = Modifier.padding(horizontal = 20.dp, vertical = 8.dp))
            pins.forEach { p ->
                Row(Modifier.fillMaxWidth().clickable {
                    showPins = false
                    val idx = rowOf(p.id)
                    if (idx >= 0) scope.launch { listState.animateScrollToItem(idx) }
                }.padding(horizontal = 20.dp, vertical = 10.dp), verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text(p.senderName, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.primary)
                        Text(previewOf(p), maxLines = 2, overflow = TextOverflow.Ellipsis)
                    }
                    IconButton(onClick = { scope.launch { runCatching { Core.call("msg.pin", jo("acc" to s.acc, "conv" to s.conv, "msg" to p.id, "pinned" to false)) }; loadPins() } }) {
                        Icon(Icons.Filled.Close, "Bỏ ghim")
                    }
                }
            }
            Spacer(Modifier.height(24.dp))
        }
    }
}

fun previewOf(m: Msg): String = when {
    m.recalled == 1 -> "Tin nhắn đã bị thu hồi"
    m.kind == Msg.IMAGE -> if (m.items.size > 1) "[Album ${m.items.size} ảnh]" else "[Hình ảnh]"
    m.kind == Msg.FILE -> "[Tệp] ${m.fileName ?: ""}"
    m.kind == Msg.VIDEO -> "[Video]"
    m.kind == Msg.VOICE -> "[Tin nhắn thoại]"
    m.kind == Msg.STICKER -> if (m.stickerUrl.isNotEmpty()) "[Sticker]" else "[Sticker] ${m.body}"
    m.kind == Msg.POLL -> "[Bình chọn] ${m.body}"
    else -> m.body.replace('\n', ' ')
}

@Composable
private fun DayHeader(ts: Long) {
    Box(Modifier.fillMaxWidth().padding(vertical = 5.dp), contentAlignment = Alignment.Center) {
        Text(
            Fmt.dayHeader(ts), style = MaterialTheme.typography.labelSmall, fontSize = 11.sp,
            modifier = Modifier.clip(CircleShape).background(MaterialTheme.colorScheme.surfaceVariant).padding(horizontal = 8.dp, vertical = 2.dp),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

private val stickerCache = java.util.concurrent.ConcurrentHashMap<String, List<JSONObject>>()

/** Zalo's sticker suggestions for a keyword (cached for the session). */
/** One list row: a message, or several photo messages merged into one album. */
data class MsgRow(val m: Msg, val ids: List<String>)

private fun albumable(m: Msg) = m.kind == Msg.IMAGE && m.recalled != 1 && m.replyId.isNullOrEmpty() &&
    m.items.isNotEmpty() && m.poll == null && m.body.trim().let { it.isEmpty() || it.startsWith("[") || it == "Hình ảnh" || it == "Ảnh" }

/** [msgs] is newest-first; merges runs of photo-only messages (same sender, same day, gaps <= 10 min). */
fun groupAlbums(msgs: List<Msg>): List<MsgRow> {
    val out = ArrayList<MsgRow>(msgs.size)
    var i = 0
    while (i < msgs.size) {
        val head = msgs[i]
        val group = mutableListOf(head)
        var j = i + 1
        if (albumable(head)) while (j < msgs.size) {
            val n = msgs[j]
            val prev = group.last()
            if (!albumable(n) || n.sender != head.sender || prev.ts - n.ts !in 0..600_000 || !Fmt.sameDay(n.ts, prev.ts) ||
                group.sumOf { it.items.size } + n.items.size > 60) break
            group.add(n); j++
        }
        out.add(if (group.size == 1) MsgRow(head, listOf(head.id)) else MsgRow(head.copy(items = group.asReversed().flatMap { it.items }), group.map { it.id }))
        i = j
    }
    return out
}

suspend fun stickerSearch(acc: String, q: String): List<JSONObject> {
    val key = "$acc/${q.lowercase()}"
    stickerCache[key]?.let { return it }
    val arr = runCatching { Core.arr("sticker.suggest", jo("acc" to acc, "q" to q)) }.getOrNull() ?: return emptyList()
    return List(arr.length()) { arr.getJSONObject(it) }.also { if (it.isNotEmpty()) stickerCache[key] = it }
}

val Stickers = listOf("🐱", "🐶", "🐼", "🦊", "🐻", "🐰", "🐸", "🐵", "🎉", "🎂", "🎁", "💐", "🌹", "☕", "🍜", "🍻", "😴", "🤗", "🥳", "😭", "🤣", "😱", "🙈", "💪", "👌", "🙏", "❤️", "💔", "🔥", "⭐", "🌈", "🚀")

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun Composer(
    vm: AppVM,
    acc: String,
    conv: String,
    replyTo: Msg?,
    onCancelReply: () -> Unit,
    onSendText: (String, org.json.JSONArray) -> Unit,
    onSendSticker: (String) -> Unit,
    onSendZSticker: (JSONObject) -> Unit,
    onSendMedia: (JSONObject) -> Unit,
    onPoll: (String, List<String>, Boolean) -> Unit,
    onNote: () -> Unit = {},
) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    val ed = remember(conv) { com.leha.zaleha.ui.components.RichEditorState() }
    var showFormat by remember { mutableStateOf(false) }
    var expanded by remember { mutableStateOf(false) }
    var showEmoji by remember { mutableStateOf(false) }
    var showFonts by remember { mutableStateOf(false) }
    var showCard by remember { mutableStateOf(false) }
    var showReminder by remember { mutableStateOf(false) }
    var showQuick by remember { mutableStateOf(false) }
    var showDraw by remember { mutableStateOf(false) }
    var showAttach by remember { mutableStateOf(false) }
    var showStickers by remember { mutableStateOf(false) }
    var showPoll by remember { mutableStateOf(false) }
    var recording by remember { mutableStateOf(false) }
    var aiBusy by remember { mutableStateOf(false) }
    var showSummary by remember { mutableStateOf(false) }
    fun aiLabel() {
        vm.toast("AI đang phân loại…")
        scope.launch {
            runCatching { Core.call("ai.label_now", jo("acc" to acc, "conv" to conv)) as? org.json.JSONArray }
                .onSuccess { l -> vm.toast(if (l == null || l.length() == 0) "Không có nhãn phù hợp" else "Đã gắn: " + List(l.length()) { l.optString(it) }.joinToString(", ")) }
                .onFailure { vm.toast(it.message ?: "AI lỗi") }
        }
    }
    fun aiSuggest() {
        if (aiBusy) return
        aiBusy = true
        scope.launch {
            runCatching { Core.call("ai.suggest", jo("acc" to acc, "conv" to conv)) as? String }
                .onSuccess { t -> if (!t.isNullOrBlank()) ed.setText(t) }
                .onFailure { vm.toast(it.message ?: "AI lỗi") }
            aiBusy = false
        }
    }
    var lastTyping by remember { mutableLongStateOf(0L) }
    val recorder = remember { VoiceRecorder(ctx) }

    // Photo quality: Original (exact bytes, like Zalo "Original") or HD (sharp, lighter).
    // Dictation: speak Vietnamese, text lands in the composer to edit before sending.
    var dictateAutoSend by remember { mutableStateOf(false) }
    val dictateLauncher = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { r ->
        val said = r.data?.getStringArrayListExtra(android.speech.RecognizerIntent.EXTRA_RESULTS)?.firstOrNull()
        if (!said.isNullOrBlank()) {
            if (dictateAutoSend) onSendText(said, org.json.JSONArray())
            else ed.insert((if (ed.text.isBlank() || ed.text.endsWith(" ")) "" else " ") + said)
        }
        dictateAutoSend = false
    }
    fun dictate(autoSend: Boolean = false) {
        dictateAutoSend = autoSend
        val intent = android.content.Intent(android.speech.RecognizerIntent.ACTION_RECOGNIZE_SPEECH).apply {
            putExtra(android.speech.RecognizerIntent.EXTRA_LANGUAGE_MODEL, android.speech.RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
            putExtra(android.speech.RecognizerIntent.EXTRA_LANGUAGE, "vi-VN")
            putExtra(android.speech.RecognizerIntent.EXTRA_PROMPT, "Nói tiếng Việt…")
        }
        runCatching { dictateLauncher.launch(intent) }
            .onFailure { vm.toast("Máy chưa có dịch vụ nhận dạng giọng nói (cài Google app / bật nhập giọng nói)") }
    }
    val prefs = remember { ctx.getSharedPreferences("zaleha_ui", Context.MODE_PRIVATE) }
    var imgQuality by remember { mutableStateOf(prefs.getString("img_quality", "original") ?: "original") }
    var editing by remember(acc, conv) { mutableStateOf<Picked?>(null) }
    val editPicker = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
        if (uri != null) scope.launch {
            editing = withContext(Dispatchers.IO) { copyToCache(ctx, uri) }
            if (editing == null) vm.toast("Không mở được tệp")
        }
    }
    editing?.let { source ->
        DisposableEffect(source) { onDispose { File(source.path).delete() } }
        MediaEdit(source, { editing = null }) { result ->
            editing = null
            scope.launch {
                val video = result.mime.startsWith("video/")
                val msg = jo("kind" to (if (video) "video" else if (imgQuality == "file") "file" else "image"),
                    "quality" to imgQuality, "paths" to listOf(result.path), "names" to listOf(result.name), "mimes" to listOf(result.mime))
                if (video) {
                    val meta = withContext(Dispatchers.IO) { videoMeta(ctx, result.path) }
                    msg.put("thumbPath", meta.thumb).put("durationMs", meta.durationMs).put("width", meta.width).put("height", meta.height)
                }
                onSendMedia(msg)
            }
        }
    }
    val pickImages = rememberLauncherForActivityResult(ActivityResultContracts.PickMultipleVisualMedia(30)) { uris ->
        if (uris.isEmpty()) return@rememberLauncherForActivityResult
        scope.launch {
            val files = withContext(Dispatchers.IO) { uris.mapNotNull { copyToCache(ctx, it) } }
            val (videos, images) = files.partition { it.mime.startsWith("video/") }
            if (images.isNotEmpty()) onSendMedia(jo("kind" to (if (imgQuality == "file") "file" else "image"), "quality" to imgQuality, "paths" to images.map { it.path }, "names" to images.map { it.name }, "mimes" to images.map { it.mime }))
            videos.forEach { v ->
                val meta = withContext(Dispatchers.IO) { videoMeta(ctx, v.path) }
                onSendMedia(jo("kind" to "video", "paths" to listOf(v.path), "names" to listOf(v.name), "mimes" to listOf(v.mime),
                    "thumbPath" to meta.thumb, "durationMs" to meta.durationMs, "width" to meta.width, "height" to meta.height))
            }
        }
    }
    val pickFiles = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
        if (uris.isEmpty()) return@rememberLauncherForActivityResult
        scope.launch {
            val files = withContext(Dispatchers.IO) { uris.mapNotNull { copyToCache(ctx, it) } }
            onSendMedia(jo("kind" to "file", "paths" to files.map { it.path }, "names" to files.map { it.name }, "mimes" to files.map { it.mime }))
        }
    }
    val micPermission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { ok ->
        if (!ok) vm.toast("Cần quyền micro để ghi âm")
    }

    Column(Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.surface).navigationBarsPadding()) {
        if (replyTo != null) Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 4.dp, top = 6.dp), verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.width(3.dp).height(32.dp).background(MaterialTheme.colorScheme.primary))
            Spacer(Modifier.width(8.dp))
            Column(Modifier.weight(1f)) {
                Text("Trả lời ${replyTo.senderName}", style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.primary)
                Text(previewOf(replyTo), maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodySmall)
            }
            IconButton(onClick = onCancelReply) { Icon(Icons.Filled.Close, "Huỷ trả lời") }
        }
        AnimatedVisibility(showFormat) {
            // Zalo PC toolbar: B I U S | A (colour) | AA (size) | undo/redo | … | expand.
            Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                FmtToggle(Icons.Filled.FormatBold, "Đậm", ed.isActive("b")) { ed.toggle("b") }
                FmtToggle(Icons.Filled.FormatItalic, "Nghiêng", ed.isActive("i")) { ed.toggle("i") }
                FmtToggle(Icons.Filled.FormatUnderlined, "Gạch chân", ed.isActive("u")) { ed.toggle("u") }
                FmtToggle(Icons.Filled.FormatStrikethrough, "Gạch ngang", ed.isActive("s")) { ed.toggle("s") }
                Box {
                    var open by remember { mutableStateOf(false) }
                    val cur = com.leha.zaleha.ui.components.ZaloColors.firstOrNull { ed.isActive("color", it.first) }?.second
                    IconButton(onClick = { open = true }) {
                        Column(horizontalAlignment = Alignment.CenterHorizontally) {
                            Text("A", fontWeight = FontWeight.Bold, fontSize = 18.sp, lineHeight = 18.sp, color = cur ?: MaterialTheme.colorScheme.onSurfaceVariant)
                            Box(Modifier.width(16.dp).height(3.dp).background(cur ?: MaterialTheme.colorScheme.onSurface))
                        }
                    }
                    DropdownMenu(open, { open = false }) {
                        Row(Modifier.padding(horizontal = 8.dp)) {
                            Box(
                                Modifier.padding(6.dp).size(30.dp).clip(CircleShape).background(MaterialTheme.colorScheme.onSurface)
                                    .border(if (cur == null) 3.dp else 0.dp, MaterialTheme.colorScheme.primary, CircleShape)
                                    .clickable { ed.clearStyle("color"); open = false },
                            )
                            com.leha.zaleha.ui.components.ZaloColors.forEach { (name, color) ->
                                val on = ed.isActive("color", name)
                                Box(
                                    Modifier.padding(6.dp).size(30.dp).clip(CircleShape).background(color)
                                        .border(if (on) 3.dp else 0.dp, MaterialTheme.colorScheme.onSurface, CircleShape)
                                        .clickable { ed.toggle("color", name); open = false },
                                )
                            }
                        }
                    }
                }
                Box {
                    var open by remember { mutableStateOf(false) }
                    val big = ed.isActive("big"); val small = ed.isActive("small")
                    TextButton(onClick = { open = true }, contentPadding = PaddingValues(horizontal = 8.dp)) {
                        Text("A", fontSize = 13.sp, fontWeight = FontWeight.Bold, color = if (big || small) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant)
                        Text("A", fontSize = 19.sp, fontWeight = FontWeight.Bold, color = if (big || small) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    DropdownMenu(open, { open = false }) {
                        DropdownMenuItem(text = { Text("Nhỏ", fontSize = 13.sp) }, trailingIcon = { if (small) Icon(Icons.Filled.Check, null) },
                            onClick = { if (!small) ed.toggle("small"); open = false })
                        DropdownMenuItem(text = { Text("Bình thường", fontSize = 16.sp) }, trailingIcon = { if (!big && !small) Icon(Icons.Filled.Check, null) },
                            onClick = { if (big) ed.toggle("big"); if (small) ed.toggle("small"); open = false })
                        DropdownMenuItem(text = { Text("Lớn", fontSize = 20.sp) }, trailingIcon = { if (big) Icon(Icons.Filled.Check, null) },
                            onClick = { if (!big) ed.toggle("big"); open = false })
                    }
                }
                IconButton(onClick = { ed.undo() }, enabled = ed.canUndo) { Icon(Icons.AutoMirrored.Filled.Undo, "Hoàn tác") }
                IconButton(onClick = { ed.redo() }, enabled = ed.canRedo) { Icon(Icons.AutoMirrored.Filled.Redo, "Khôi phục hoàn tác") }
                Box {
                    var open by remember { mutableStateOf(false) }
                    IconButton(onClick = { open = true }) { Icon(Icons.Filled.MoreHoriz, "Thêm định dạng") }
                    DropdownMenu(open, { open = false }) {
                        DropdownMenuItem(text = { Text("Bỏ tất cả định dạng") }, leadingIcon = { Icon(Icons.Filled.FormatClear, null) },
                            onClick = { if (ed.selectedText().isEmpty()) ed.clearAll() else ed.clearStyle(); open = false })
                        DropdownMenuItem(text = { Text("Gạch đầu dòng") }, leadingIcon = { Icon(Icons.Filled.FormatListBulleted, null) },
                            trailingIcon = { if (ed.isActive("ul")) Icon(Icons.Filled.Check, null) }, onClick = { ed.toggle("ul"); open = false })
                        DropdownMenuItem(text = { Text("Đánh số") }, leadingIcon = { Icon(Icons.Filled.FormatListNumbered, null) },
                            trailingIcon = { if (ed.isActive("ol")) Icon(Icons.Filled.Check, null) }, onClick = { ed.toggle("ol"); open = false })
                        DropdownMenuItem(text = { Text("Kiểu chữ Unicode") }, leadingIcon = { Icon(Icons.Filled.FontDownload, null) },
                            onClick = { showFonts = true; open = false })
                        HorizontalDivider()
                        DropdownMenuItem(text = { Text("Hoàn tác") }, leadingIcon = { Icon(Icons.AutoMirrored.Filled.Undo, null) }, enabled = ed.canUndo,
                            onClick = { ed.undo(); open = false })
                        DropdownMenuItem(text = { Text("Khôi phục hoàn tác") }, leadingIcon = { Icon(Icons.AutoMirrored.Filled.Redo, null) }, enabled = ed.canRedo,
                            onClick = { ed.redo(); open = false })
                    }
                }
                IconButton(onClick = { expanded = !expanded }) {
                    Icon(if (expanded) Icons.Filled.CloseFullscreen else Icons.Filled.OpenInFull, if (expanded) "Thu nhỏ khung soạn" else "Mở rộng khung soạn",
                        tint = if (expanded) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
        }
        // @mention picker (groups): typing "@" lists members, picking one tags them like Zalo.
        val isGroupConv = conv.startsWith("g")
        var members by remember(conv) { mutableStateOf<List<JSONObject>>(emptyList()) }
        LaunchedEffect(conv) {
            if (isGroupConv) members = runCatching {
                val a = Core.obj("conv.info", jo("acc" to acc, "conv" to conv)).optJSONArray("members")
                if (a == null) emptyList() else List(a.length()) { a.getJSONObject(it) }
            }.getOrDefault(emptyList())
        }
        val mq = if (isGroupConv) ed.mentionQuery() else null
        if (mq != null) {
            fun fold(x: String) = java.text.Normalizer.normalize(x.lowercase(), java.text.Normalizer.Form.NFD).replace(Regex("\\p{M}+"), "").replace('đ', 'd')
            val q = fold(mq.second)
            val hits = members.filter { q.isEmpty() || fold(it.optString("name")).contains(q) }.take(40)
            Surface(tonalElevation = 3.dp, modifier = Modifier.fillMaxWidth()) {
                LazyColumn(Modifier.fillMaxHeight(0.92f)) {
                    if (q.isEmpty() || "tat ca".startsWith(q) || "all".startsWith(q)) item {
                        Row(Modifier.fillMaxWidth().clickable { ed.insertMention(mq.first, ed.value.selection.start, "All", "-1") }.padding(horizontal = 14.dp, vertical = 7.dp),
                            verticalAlignment = Alignment.CenterVertically) {
                            Box(Modifier.size(32.dp).clip(CircleShape).background(MaterialTheme.colorScheme.primary), contentAlignment = Alignment.Center) { Text("@", color = Color.White, fontWeight = FontWeight.Bold) }
                            Spacer(Modifier.width(10.dp)); Text("Báo cho cả nhóm (@All)", fontWeight = FontWeight.Medium)
                        }
                    }
                    items(hits.size) { i ->
                        val mb = hits[i]
                        Row(Modifier.fillMaxWidth().clickable { ed.insertMention(mq.first, ed.value.selection.start, mb.optString("name"), mb.optString("id")) }
                            .padding(horizontal = 14.dp, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                            Avatar(mb.optString("name"), mb.optString("id"), 32.dp, url = mb.optString("avatar"), acc = acc)
                            Spacer(Modifier.width(10.dp)); Text(mb.optString("name"), maxLines = 1, overflow = TextOverflow.Ellipsis)
                        }
                    }
                    if (hits.isEmpty() && members.isEmpty()) item { Text("Đang tải thành viên…", Modifier.padding(14.dp), style = MaterialTheme.typography.bodySmall) }
                }
            }
        }
        // "/" quick replies with variables.
        if (mq == null) QuickPopup(acc, conv, ed.text) { t -> ed.setText(t) }
        // Zalo-style sticker suggestions for what is being typed (short texts only).
        val typed = ed.text.trim()
        var sugg by remember(conv) { mutableStateOf<List<JSONObject>>(emptyList()) }
        var suggOff by remember(conv) { mutableStateOf(false) }
        LaunchedEffect(typed) {
            sugg = emptyList()
            if (suggOff || typed.isEmpty() || typed.length > 24 || '\n' in typed || '@' in typed) return@LaunchedEffect
            delay(450)
            sugg = stickerSearch(acc, typed)
        }
        if (sugg.isNotEmpty()) Row(Modifier.fillMaxWidth().padding(start = 8.dp, top = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            LazyRow(Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                items(sugg.size) { i ->
                    val st = sugg[i]
                    StickerImage(acc, st.optString("url"), 60.dp, Modifier.clip(RoundedCornerShape(10.dp)).clickable { onSendZSticker(st); ed.clear(); sugg = emptyList() })
                }
            }
            IconButton(onClick = { suggOff = true; sugg = emptyList() }) { Icon(Icons.Filled.Close, "Tắt gợi ý sticker", Modifier.size(18.dp)) }
        }
        Row(Modifier.fillMaxWidth().padding(horizontal = 4.dp, vertical = 6.dp), verticalAlignment = Alignment.Bottom) {
            IconButton(onClick = { showFormat = !showFormat }) {
                Icon(Icons.Filled.TextFormat, "Định dạng", tint = if (showFormat) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant)
            }
            if (recording) {
                var elapsed by remember { mutableLongStateOf(0L) }
                LaunchedEffect(Unit) { while (true) { elapsed = System.currentTimeMillis() - recorder.startedAt; delay(250) } }
                Row(Modifier.weight(1f).height(48.dp).padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                    IconButton(onClick = { recorder.stop(cancel = true); recording = false }) {
                        Icon(Icons.Filled.Delete, "Huỷ ghi âm", tint = MaterialTheme.colorScheme.error)
                    }
                    Box(Modifier.size(10.dp).clip(CircleShape).background(Color(0xFFE53935)))
                    Text("  Đang ghi âm  " + Fmt.duration(elapsed), color = MaterialTheme.colorScheme.onSurface, fontWeight = FontWeight.Medium)
                }
            } else {
                TextField(
                    value = ed.value,
                    onValueChange = {
                        ed.onValueChange(it)
                        val now = System.currentTimeMillis()
                        if (it.text.isNotEmpty() && now - lastTyping > 3000) {
                            lastTyping = now
                            scope.launch { runCatching { Core.call("conv.typing", jo("acc" to acc, "conv" to conv)) } }
                        }
                    },
                    placeholder = { Text("Tin nhắn") },
                    trailingIcon = {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            if (ed.text.isBlank()) IconButton(onClick = { aiSuggest() }, Modifier.size(40.dp)) {
                                if (aiBusy) CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
                                else Icon(Icons.Filled.AutoAwesome, "AI gợi ý trả lời", tint = Color(0xFF8E24AA))
                            }
                            IconButton(onClick = { showEmoji = true }, Modifier.size(40.dp)) { Icon(Icons.Filled.EmojiEmotions, "Emoji & sticker", tint = MaterialTheme.colorScheme.onSurfaceVariant) }
                        }
                    },
                    visualTransformation = com.leha.zaleha.ui.components.RichEditorTransformation(
                        ed.spans, MaterialTheme.colorScheme.primary, MaterialTheme.colorScheme.primary,
                    ),
                    modifier = Modifier.weight(1f).then(if (expanded) Modifier.heightIn(min = 260.dp, max = 480.dp) else Modifier.heightIn(min = 48.dp, max = 160.dp)),
                    shape = RoundedCornerShape(24.dp),
                    colors = TextFieldDefaults.colors(
                        focusedIndicatorColor = Color.Transparent, unfocusedIndicatorColor = Color.Transparent,
                        focusedContainerColor = MaterialTheme.colorScheme.surfaceVariant, unfocusedContainerColor = MaterialTheme.colorScheme.surfaceVariant,
                    ),
                )
            }
            if (ed.text.isBlank()) {
                if (!recording) IconButton(onClick = { showAttach = true }) { Icon(Icons.Filled.AddCircleOutline, "Đính kèm") }
                // Tap to start, tap the red send button to send, trash to cancel (Zalo style).
                Box(
                    Modifier.size(48.dp).clip(CircleShape).background(if (recording) MaterialTheme.colorScheme.primary else Color.Transparent)
                        .clickable {
                            if (!recording) {
                                if (ContextCompat.checkSelfPermission(ctx, Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
                                    micPermission.launch(Manifest.permission.RECORD_AUDIO)
                                } else if (recorder.start()) {
                                    recording = true
                                } else vm.toast("Không mở được micro — kiểm tra quyền Micro của ZaLEHA")
                            } else {
                                recording = false
                                val r = recorder.stop()
                                if (r == null) vm.toast("Ghi âm quá ngắn") else onSendMedia(
                                    jo("kind" to "voice", "paths" to listOf(r.first.absolutePath), "names" to listOf(r.first.name), "mimes" to listOf(recorder.mime), "durationMs" to r.second)
                                )
                            }
                        },
                    contentAlignment = Alignment.Center,
                ) {
                    if (recording) Icon(Icons.AutoMirrored.Filled.Send, "Gửi ghi âm", tint = Color.White)
                    else Icon(Icons.Filled.Mic, "Ghi âm", tint = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            } else {
                IconButton(onClick = { onSendText(ed.text, ed.fmtJson()); ed.clear() }) {
                    Icon(Icons.AutoMirrored.Filled.Send, "Gửi", tint = MaterialTheme.colorScheme.primary)
                }
            }
        }
    }

    val sendLocation = rememberLocationSender(vm, acc, conv)
    if (showAttach) AttachPanel(
        listOf(
            AttachTool(Icons.Filled.Image, "Ảnh/Video", Color(0xFF15A85F)) { pickImages.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageAndVideo)) },
            AttachTool(Icons.Filled.Edit, "Sửa ảnh/clip", Color(0xFF007D83)) { editPicker.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageAndVideo)) },
            AttachTool(Icons.Filled.AttachFile, "Tài liệu", Color(0xFF3F51B5)) { pickFiles.launch(arrayOf("*/*")) },
            AttachTool(Icons.Filled.LocationOn, "Vị trí", Color(0xFFEF5350)) { sendLocation() },
            AttachTool(Icons.Filled.Alarm, "Nhắc hẹn", Color(0xFFD81B60)) { showReminder = true },
            AttachTool(Icons.Filled.ContactPage, "Danh thiếp", Color(0xFF26C6DA)) { showCard = true },
            AttachTool(Icons.Filled.Poll, "Bình chọn", Color(0xFFF57C00)) { if (conv.startsWith("g")) showPoll = true else vm.toast("Zalo chỉ cho tạo bình chọn trong nhóm") },
            AttachTool(Icons.Filled.EmojiEmotions, "Sticker", Color(0xFFFFB300)) { showStickers = true },
            AttachTool(Icons.Filled.HighQuality, when (imgQuality) { "file" -> "Tệp gốc"; "original" -> "Ảnh nét"; else -> "Ảnh HD" }, Color(0xFF3949AB)) {
                imgQuality = when (imgQuality) { "original" -> "file"; "file" -> "hd"; else -> "original" }
                prefs.edit().putString("img_quality", imgQuality).apply()
                vm.toast(when (imgQuality) { "file" -> "Tệp gốc · Giữ nguyên dữ liệu ảnh, kể cả thông tin vị trí nếu có"; "original" -> "Ảnh nét · Zalo có thể nén ảnh"; else -> "HD · Tối đa 2048 px" })
            },
        ),
        onDismiss = { showAttach = false },
    )
    if (showSummary) ConvSummarySheet(acc, conv, "") { showSummary = false }
    if (showCard) CardPickerSheet(vm, acc, conv) { showCard = false }
    if (showReminder) ReminderSheet(vm, acc, conv) { showReminder = false }
    if (showQuick) QuickMessagesSheet(acc, onPick = { t -> ed.insert(t) }) { showQuick = false }
    if (showDraw) DrawDialog(onSend = { f -> showDraw = false; onSendMedia(jo("kind" to "image", "paths" to listOf(f.absolutePath), "names" to listOf(f.name), "mimes" to listOf("image/png"))) }) { showDraw = false }
    if (showStickers || showEmoji) EmojiStickerSheet(
        acc,
        onEmoji = { e -> ed.insert(e) },
        onBackspace = { ed.backspace() },
        onSticker = { st -> showStickers = false; showEmoji = false; onSendZSticker(st) },
        onDismiss = { showStickers = false; showEmoji = false },
        startTab = if (showStickers) 0 else null,
    )
    if (showPoll) PollCreateSheet(onDismiss = { showPoll = false }) { q, opts, multi -> showPoll = false; onPoll(q, opts, multi) }
    if (showFonts) FancyFontSheet(ed.selectedText().ifBlank { ed.text }, onDismiss = { showFonts = false }) { font ->
        showFonts = false
        scope.launch {
            val sel = ed.selectedText()
            val whole = sel.isBlank()
            val src = if (whole) ed.text else sel
            if (src.isBlank()) { vm.toast("Gõ chữ rồi chọn kiểu chữ"); return@launch }
            val conv2 = withContext(Dispatchers.IO) { runCatching { Core.call("text.fancy", jo("text" to src, "font" to font)) as String }.getOrNull() } ?: return@launch
            if (whole) ed.replace(0, ed.text.length, conv2)
            else ed.replace(minOf(ed.value.selection.start, ed.value.selection.end), maxOf(ed.value.selection.start, ed.value.selection.end), conv2)
        }
    }
}

/** Unicode letter styles (𝐁𝐨𝐥𝐝, 𝑰𝒕𝒂𝒍𝒊𝒄, 𝓢𝓬𝓻𝓲𝓹𝓽…): they show the same on every phone. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun FancyFontSheet(sample: String, onDismiss: () -> Unit, onPick: (String) -> Unit) {
    var fonts by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    LaunchedEffect(sample) {
        fonts = withContext(Dispatchers.IO) { runCatching { Core.arr("text.fonts", jo("text" to sample)).map { it } }.getOrDefault(emptyList()) }
    }
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Text("Kiểu chữ Unicode", style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.Bold, modifier = Modifier.padding(horizontal = 20.dp))
        Text("Áp dụng cho chữ đang chọn (hoặc cả tin nếu chưa chọn). Người nhận thấy đúng kiểu này trên mọi máy.",
            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(horizontal = 20.dp, vertical = 4.dp))
        LazyColumn(Modifier.fillMaxWidth().fillMaxHeight(0.92f)) {
            item {
                ListItem(headlineContent = { Text("Chữ thường (bỏ kiểu)") }, modifier = Modifier.clickable { onPick("plain") })
            }
            items(fonts.size) { i ->
                val f = fonts[i]
                ListItem(
                    headlineContent = { Text(f.optString("sample"), fontSize = 18.sp, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                    supportingContent = { Text(f.optString("name")) },
                    modifier = Modifier.clickable { onPick(f.optString("id")) },
                )
            }
        }
        Spacer(Modifier.height(24.dp))
    }
}

@Composable
private fun FmtToggle(icon: androidx.compose.ui.graphics.vector.ImageVector, label: String, on: Boolean, onClick: () -> Unit) {
    IconButton(
        onClick = onClick,
        modifier = Modifier.padding(1.dp).clip(RoundedCornerShape(10.dp)).background(if (on) MaterialTheme.colorScheme.primaryContainer else Color.Transparent),
    ) { Icon(icon, label, tint = if (on) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant) }
}

@Composable
private fun FmtBtn(icon: androidx.compose.ui.graphics.vector.ImageVector, label: String, onClick: () -> Unit) {
    IconButton(onClick = onClick) { Icon(icon, label) }
}

@Composable
private fun AttachBtn(icon: androidx.compose.ui.graphics.vector.ImageVector, label: String, onClick: () -> Unit) {
    Column(Modifier.clip(RoundedCornerShape(16.dp)).clickable(onClick = onClick).padding(8.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        Box(Modifier.size(56.dp).clip(CircleShape).background(MaterialTheme.colorScheme.primaryContainer), contentAlignment = Alignment.Center) {
            Icon(icon, null, tint = MaterialTheme.colorScheme.primary)
        }
        Spacer(Modifier.height(6.dp))
        Text(label, style = MaterialTheme.typography.labelMedium)
    }
}

internal data class Picked(val path: String, val name: String, val mime: String)

private data class VideoMeta(val thumb: String, val durationMs: Long, val width: Int, val height: Int)

/** Preview frame (JPEG in cache), duration and upright size of a video, for Zalo's native video message. */
private fun videoMeta(ctx: Context, path: String): VideoMeta {
    val r = android.media.MediaMetadataRetriever()
    return try {
        r.setDataSource(path)
        fun num(k: Int) = r.extractMetadata(k)?.toLongOrNull() ?: 0L
        val dur = num(android.media.MediaMetadataRetriever.METADATA_KEY_DURATION)
        var w = num(android.media.MediaMetadataRetriever.METADATA_KEY_VIDEO_WIDTH).toInt()
        var h = num(android.media.MediaMetadataRetriever.METADATA_KEY_VIDEO_HEIGHT).toInt()
        val rot = num(android.media.MediaMetadataRetriever.METADATA_KEY_VIDEO_ROTATION).toInt()
        if (rot == 90 || rot == 270) { val t = w; w = h; h = t }
        var thumb = ""
        val frame = r.getFrameAtTime(minOf(1_000_000L, dur * 500L), android.media.MediaMetadataRetriever.OPTION_CLOSEST_SYNC)
        if (frame != null) {
            val scale = minOf(1f, 720f / maxOf(frame.width, frame.height))
            val bm = if (scale < 1f) android.graphics.Bitmap.createScaledBitmap(frame, (frame.width * scale).toInt(), (frame.height * scale).toInt(), true) else frame
            val f = File(File(ctx.cacheDir, "up").apply { mkdirs() }, "${System.nanoTime()}_thumb.jpg")
            f.outputStream().use { bm.compress(android.graphics.Bitmap.CompressFormat.JPEG, 85, it) }
            thumb = f.absolutePath
        }
        VideoMeta(thumb, dur, w, h)
    } catch (_: Throwable) {
        VideoMeta("", 0, 0, 0)
    } finally {
        runCatching { r.release() }
    }
}

/** Copy a picked document into app cache; the core encrypts it then deletes the copy. */
private fun copyToCache(ctx: Context, uri: Uri): Picked? = runCatching {
    val cr = ctx.contentResolver
    var name = "tep"
    cr.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c -> if (c.moveToFirst()) name = c.getString(0) ?: name }
    val mime = cr.getType(uri) ?: "application/octet-stream"
    val dir = File(ctx.cacheDir, "up").apply { mkdirs() }
    val f = File(dir, "${System.nanoTime()}_${name.replace(Regex("[^\\p{L}\\p{N}._-]"), "_")}")
    cr.openInputStream(uri)!!.use { input -> f.outputStream().use { input.copyTo(it) } }
    Picked(f.absolutePath, name, mime)
}.getOrNull()

/** Every recalled message kept on this device for one conversation, newest first. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun RecalledSheet(acc: String, conv: String, onImage: (List<MediaItem>, Int) -> Unit, onJump: (String) -> Unit, onDismiss: () -> Unit) {
    var list by remember { mutableStateOf<List<Msg>?>(null) }
    LaunchedEffect(conv) {
        list = runCatching { Core.arr("conv.recalled", jo("acc" to acc, "conv" to conv)).map { Msg.from(it) } }.getOrDefault(emptyList())
    }
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Text("Tin nhắn đã thu hồi", style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.Bold, modifier = Modifier.padding(horizontal = 20.dp))
        Text("Nội dung gốc được giữ lại trên máy này (người gửi đã thu hồi).", style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(horizontal = 20.dp, vertical = 4.dp))
        val l = list
        when {
            l == null -> Box(Modifier.fillMaxWidth().height(140.dp), contentAlignment = Alignment.Center) { CircularProgressIndicator() }
            l.isEmpty() -> Text("Không có tin thu hồi", Modifier.padding(20.dp), color = MaterialTheme.colorScheme.onSurfaceVariant)
            else -> LazyColumn(Modifier.fillMaxWidth().fillMaxHeight(0.92f), contentPadding = PaddingValues(vertical = 8.dp)) {
                itemsIndexed(l, key = { _, m -> m.id }) { _, m ->
                    Column(Modifier.fillMaxWidth().clickable { onJump(m.id) }.padding(vertical = 4.dp)) {
                        Text(
                            (if (m.mine) "Bạn" else m.senderName) + " · " + Fmt.full(m.ts).take(16),
                            style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.primary,
                            modifier = Modifier.padding(horizontal = 20.dp), maxLines = 1, overflow = TextOverflow.Ellipsis,
                        )
                        MessageBubble(acc = acc, m = m, showSender = false, onLong = {}, onReplyClick = {}, onImage = onImage, onVote = {}, onRetryOrInfo = {})
                    }
                }
            }
        }
        Spacer(Modifier.height(24.dp))
    }
}

/**
 * Tap call = call, like Zalo: one-tap handoff to the official Zalo call screen
 * for this person (see CallHandoff.kt for the intent chain). Every call entry
 * point — chat header, ConvInfo, friends list, member profile, "Gọi lại" on a
 * call card — funnels through here.
 */
@Composable
internal fun CallDialog(vm: AppVM, acc: String, conv: String, title: String, video: Boolean, onDismiss: () -> Unit) {
    val ctx = LocalContext.current
    var external by remember(conv, video) { mutableStateOf(false) }
    if (!external) {
        androidx.compose.material3.AlertDialog(
            onDismissRequest = onDismiss,
            title = { Text(if (video) "Gọi video" else "Gọi thoại") },
            text = { Text(if (video) "CTDOZLite chưa hỗ trợ camera Android. Bạn có thể dùng phiên Ralo thử nghiệm." else "Mở danh bạ CTDOZLite và chọn lại $title để thử gọi thoại.") },
            confirmButton = { androidx.compose.material3.TextButton(onClick = {
                if (!video) com.leha.zaleha.openCtdo(ctx) else com.leha.zaleha.mobile.openMobile(ctx, acc, false)
                onDismiss()
            }) { Text(if (video) "Thử Ralo" else "Mở CTDOZLite") } },
            dismissButton = { androidx.compose.material3.TextButton(onClick = { external = true }) { Text("Mở Zalo") } }
        )
        return
    }
    LaunchedEffect(conv, video) {
        // Groups have no 1-1 phone; skip the lookup and let the handoff explain.
        val phone = if (conv.startsWith("g")) {
            ""
        } else {
            runCatching { Core.call("conv.phone", jo("acc" to acc, "conv" to conv)) as? String ?: "" }.getOrDefault("")
        }
        handoffZaloCall(ctx, conv, title, video, phone) { vm.toast(it) }
        onDismiss()
    }
}
