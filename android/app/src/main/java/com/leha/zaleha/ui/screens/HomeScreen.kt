package com.leha.zaleha.ui.screens

import androidx.compose.animation.animateContentSize
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.leha.zaleha.core.Account
import com.leha.zaleha.core.Conv
import com.leha.zaleha.core.Core
import com.leha.zaleha.core.jo
import com.leha.zaleha.core.map
import com.leha.zaleha.ui.AppVM
import com.leha.zaleha.ui.Fmt
import com.leha.zaleha.ui.Screen
import com.leha.zaleha.ui.UiPrefs
import com.leha.zaleha.ui.maskText
import com.leha.zaleha.ui.components.*
import kotlinx.coroutines.FlowPreview
import kotlinx.coroutines.flow.debounce
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.launch

private data class HomeTab(val label: String, val on: androidx.compose.ui.graphics.vector.ImageVector, val off: androidx.compose.ui.graphics.vector.ImageVector)

private val HOME_TABS = listOf(
    HomeTab("Tin nhắn", Icons.Filled.ChatBubble, Icons.Outlined.ChatBubbleOutline),
    HomeTab("Danh bạ", Icons.Filled.Contacts, Icons.Outlined.Contacts),
    HomeTab("Nhóm", Icons.Filled.Groups, Icons.Outlined.Groups),
    HomeTab("Hộp chung", Icons.Filled.Inbox, Icons.Outlined.Inbox),
    HomeTab("Công cụ", Icons.Filled.Build, Icons.Outlined.Build),
    HomeTab("Cá nhân", Icons.Filled.Person, Icons.Outlined.Person),
)

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun HomeScreen(vm: AppVM) {
    val acc = vm.active ?: return
    var tab by rememberSaveable { mutableIntStateOf(0) }
    val hiddenNow = UiPrefs.hiddenTabs
    LaunchedEffect(hiddenNow) { if (HOME_TABS.getOrNull(tab)?.label in hiddenNow) tab = 0 }
    var accSheet by remember { mutableStateOf<Account?>(null) }
    var showLog by remember { mutableStateOf(false) }
    var showQr by remember { mutableStateOf(false) }
    val sync by rememberSyncStatus(acc.id)

    Column(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.surface)) {
        // Zalo-style blue header: search pill + quick actions.
        OnHeader {
            Row(
                Modifier.fillMaxWidth().background(headerColor()).height(52.dp).padding(start = 8.dp, end = 2.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Row(
                    Modifier.weight(1f).fillMaxHeight().pressable(onClick = { vm.push(Screen.Search(acc.id)) }).padding(horizontal = 6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Icon(Icons.Outlined.Search, "Tìm kiếm", Modifier.size(24.dp))
                    Spacer(Modifier.width(14.dp))
                    Text("Tìm kiếm", color = Color.White.copy(alpha = 0.8f), fontSize = 16.sp, maxLines = 1)
                }
                IconButton(onClick = { showQr = true }) { Icon(Icons.Outlined.QrCodeScanner, "Quét mã QR") }
                IconButton(onClick = { showLog = true }) {
                    if (isSyncing(sync)) CircularProgressIndicator(Modifier.size(20.dp), color = Color.White, strokeWidth = 2.dp)
                    else Icon(Icons.Outlined.Sync, "Đồng bộ")
                }
                IconButton(onClick = { vm.push(Screen.AddAccount) }) { Icon(Icons.Outlined.PersonAddAlt, "Thêm tài khoản") }
            }
        }
        if (vm.accounts.size > 1 || vm.accounts.size < vm.maxAccounts) AccountSwitcher(vm, onLong = { accSheet = it })
        SyncBanner(vm, acc.id, offline = acc.state == 0, status = sync, onLog = { showLog = true })
        if (tab == 0) PhoneSyncHint(vm, acc.id)
        Box(Modifier.weight(1f)) {
            when (tab) {
                0 -> MessagesTab(vm, acc, sync, onLog = { showLog = true })
                1 -> FriendsTab(vm, acc.id, sync)
                3 -> UnifiedInboxTab(vm)
                else -> ConvListTab(vm, acc, "groups", sync, onLog = { showLog = true })
            }
        }
        HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
        Row(Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.surface).height(56.dp)) {
            val hidden = UiPrefs.hiddenTabs
            HOME_TABS.forEachIndexed { i, t ->
                if (t.label in hidden && i in 1..5) return@forEachIndexed
                val sel = tab == i
                val tint = if (sel) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant
                Column(
                    Modifier.weight(1f).fillMaxHeight().pressable(onClick = {
                        when (i) {
                            4 -> vm.push(Screen.ToolsHub(acc.id))
                            5 -> vm.push(Screen.Settings)
                            else -> tab = i
                        }
                    }),
                    horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center,
                ) {
                    Box {
                        Icon(if (sel) t.on else t.off, t.label, Modifier.size(24.dp), tint = tint)
                        if (i == 3) CountBadge(vm.accounts.sumOf { it.unread }, Modifier.align(Alignment.TopEnd).offset(x = 10.dp, y = (-6).dp))
                        if (i == 0) CountBadge(acc.unread, Modifier.align(Alignment.TopEnd).offset(x = 10.dp, y = (-6).dp), muted = acc.muted)
                    }
                    Text(t.label, fontSize = 11.sp, color = tint, fontWeight = if (sel) FontWeight.SemiBold else FontWeight.Normal, maxLines = 1)
                }
            }
        }
    }
    accSheet?.let { a -> AccountSheet(vm, a) { accSheet = null } }
    if (showLog) SyncLogSheet(vm, acc.id) { showLog = false }
    if (showQr) QrScanSheet(vm, acc.id) { showQr = false }
}

/** "messages": every chat (1-1 + group) with messages, newest first. "groups": all groups. */
@OptIn(ExperimentalMaterial3Api::class, FlowPreview::class)
@Composable
private fun ConvListTab(vm: AppVM, acc: Account, filter: String, sync: org.json.JSONObject, onLog: () -> Unit) {
    val scope = rememberCoroutineScope()
    var convs by remember(acc.id, filter) { mutableStateOf<List<Conv>?>(null) }
    var refreshing by remember { mutableStateOf(false) }
    var convSheet by remember { mutableStateOf<Conv?>(null) }
    var q by rememberSaveable(filter) { mutableStateOf("") }
    var limit by remember(acc.id, filter) { mutableIntStateOf(PAGE) }
    var hasMore by remember(acc.id, filter) { mutableStateOf(false) }
    val listState = rememberLazyListState()

    suspend fun load() {
        val l = runCatching { Core.arr("conv.list", jo("acc" to acc.id, "filter" to filter, "q" to q, "offset" to 0, "limit" to limit)).map { Conv.from(it) } }
            .getOrDefault(emptyList())
        hasMore = l.size >= limit
        convs = l
    }
    LaunchedEffect(acc.id, filter, q) { load() }
    // Chats titled with a bare uid ("53895481815189…"): fetch real names once.
    LaunchedEffect(acc.id) { if (filter != "groups") runCatching { Core.call("conv.fix_titles", jo("acc" to acc.id)) } }
    LaunchedEffect(acc.id, filter) {
        Core.events.filter { (it.optString("type") == "conv_changed" || it.optString("type") == "message") && it.optString("acc") == acc.id }
            .debounce(300).collect { load() }
    }
    val onlineNow = if (filter == "groups") emptySet() else rememberOnlineSet(acc.id)
    LaunchedEffect(acc.id, filter, listState) {
        snapshotFlow { listState.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: 0 }
            .collect { last -> if (hasMore && last >= (convs?.size ?: 0) - 8) { limit += PAGE; load() } }
    }
    Column(Modifier.fillMaxSize()) {
        if (filter == "groups") {
            ZSearchField(q, { q = it }, "Tìm nhóm")
            convs?.let { l ->
                Text(
                    "Nhóm đang tham gia (${l.size}${if (hasMore) "+" else ""})", fontWeight = FontWeight.SemiBold, fontSize = 15.sp,
                    modifier = Modifier.padding(start = 16.dp, end = 16.dp, top = 4.dp, bottom = 4.dp),
                )
            }
        }
        PullToRefreshBox(
            isRefreshing = refreshing,
            onRefresh = {
                scope.launch {
                    refreshing = true
                    // Pull-to-refresh must also recover a shared session or a
                    // connecting phase that has clearly stalled, not just
                    // offline/error.
                    val ph = sync.optString("phase")
                    // Banner recovery: a reconnect that has run >30s (the
                    // subtle banner is showing) may be kicked manually by
                    // pull-to-refresh; a fresh transient blip may not.
                    val stalled = (ph == "connecting" || ph == "reconnecting") && sync.optLong("ts") > 0 &&
                        System.currentTimeMillis() - sync.optLong("ts") > 30_000
                    if (acc.state == 0 || ph == "error" || ph == "shared" || stalled) runCatching { Core.call("sync.retry", jo("acc" to acc.id)) }
                    load(); vm.refreshAccounts(); refreshing = false
                }
            },
            modifier = Modifier.fillMaxSize(),
        ) {
            val list = convs
            when {
                list == null -> SkeletonList()
                list.isEmpty() && isSyncing(sync) -> Column(Modifier.fillMaxSize()) {
                    Text("Đang tải…", Modifier.padding(16.dp), color = MaterialTheme.colorScheme.onSurfaceVariant)
                    SkeletonList()
                }
                list.isEmpty() -> LazyColumn(Modifier.fillMaxSize()) {
                    item {
                        val err = sync.optString("phase") == "error"
                        EmptyState(
                            if (filter == "groups") Icons.Outlined.Groups else Icons.Outlined.Forum,
                            when { q.isNotEmpty() -> "Không tìm thấy nhóm"; filter == "groups" -> "Chưa có nhóm"; else -> "Chưa có tin nhắn" },
                            when {
                                q.isNotEmpty() -> null
                                err -> "Lỗi đồng bộ: " + sync.optString("text")
                                filter == "groups" -> "Bấm Đồng bộ lại để tải danh sách nhóm."
                                else -> "Tin 1-1 và tin nhóm mới sẽ hiện ngay khi có. Zalo Web không lưu lịch sử 1-1 cũ; mở tab Danh bạ để nhắn cho ai đó."
                            },
                        )
                        if (q.isEmpty()) Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.Center) {
                            Button(onClick = { scope.launch { runCatching { Core.call("sync.retry", jo("acc" to acc.id)) }.onFailure { vm.toast(it.message ?: "Lỗi") } } }) {
                                Text("Đồng bộ lại")
                            }
                            Spacer(Modifier.width(8.dp))
                            OutlinedButton(onClick = onLog) { Text("Xem log") }
                        }
                    }
                }
                else -> LazyColumn(Modifier.fillMaxSize(), state = listState, contentPadding = PaddingValues(bottom = 16.dp)) {
                    items(list, key = { it.id }, contentType = { 0 }) { c ->
                        ConvRow(c, onClick = { vm.openChat(acc.id, c.id, c.title) }, onLong = { convSheet = c }, modifier = Modifier.animateItem(), accId = acc.id,
                            online = c.kind != 1 && c.id.removePrefix("u_") in onlineNow)
                    }
                    if (hasMore) item(key = "more") {
                        Box(Modifier.fillMaxWidth().padding(16.dp), contentAlignment = Alignment.Center) { CircularProgressIndicator(Modifier.size(22.dp), strokeWidth = 2.dp) }
                    }
                }
            }
        }
    }
    convSheet?.let { c -> ConvSheet(vm, acc.id, c, onDone = { convSheet = null; scope.launch { load() } }) }
}

/** Tin nhắn: Ưu tiên / Khác + the owner's own custom tabs (folder >= 3). */
@OptIn(FlowPreview::class, ExperimentalFoundationApi::class)
@Composable
private fun MessagesTab(vm: AppVM, acc: Account, sync: org.json.JSONObject, onLog: () -> Unit) {
    val scope = rememberCoroutineScope()
    // folder: 1 = Ưu tiên, 2 = Khác, >=3 = custom tab id.
    var folder by rememberSaveable(acc.id) { mutableIntStateOf(1) }
    var counts by remember(acc.id) { mutableStateOf(0 to 0) }
    var tabs by remember(acc.id) { mutableStateOf<List<org.json.JSONObject>>(emptyList()) }
    var editTab by remember { mutableStateOf<org.json.JSONObject?>(null) }
    var newTab by remember { mutableStateOf(false) }
    suspend fun loadCounts() {
        runCatching { Core.obj("conv.folder_unread", jo("acc" to acc.id)) }.onSuccess { r ->
            counts = r.optInt("priority") to r.optInt("other")
            val a = r.optJSONArray("custom")
            tabs = if (a == null) emptyList() else List(a.length()) { a.getJSONObject(it) }
        }
    }
    LaunchedEffect(acc.id) { loadCounts() }
    LaunchedEffect(acc.id) {
        Core.events.filter { val t = it.optString("type"); (t == "conv_changed" || t == "message" || t == "unread") && it.optString("acc") == acc.id }
            .debounce(400).collect { loadCounts() }
    }
    if (folder >= 3 && tabs.none { it.optInt("id") == folder }) folder = 1
    Column(Modifier.fillMaxSize()) {
        // My Documents: personal file vault (self chat), always one tap away.
        Row(
            Modifier.fillMaxWidth().clickable {
                scope.launch {
                    runCatching { Core.obj("mydocs.open", jo("acc" to acc.id)) }
                        .onSuccess { vm.openChat(acc.id, it.optString("conv"), "My Documents") }
                        .onFailure { vm.toast(it.message ?: "Không mở được My Documents") }
                }
            }.padding(horizontal = 16.dp, vertical = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(Modifier.size(44.dp).clip(CircleShape).background(Color(0xFF0068FF)), contentAlignment = Alignment.Center) {
                Icon(Icons.Filled.Folder, null, tint = Color.White, modifier = Modifier.size(24.dp))
            }
            Spacer(Modifier.width(12.dp))
            Column(Modifier.weight(1f)) {
                Text("My Documents", fontWeight = FontWeight.SemiBold, fontSize = 16.sp)
                Text("Kho file của chính bạn · tối đa 1GB/file · giữ thêm bản sao lưu cho file quan trọng",
                    style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            Icon(Icons.Filled.ChevronRight, null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
        Row(
            Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.surface)
                .horizontalScroll(rememberScrollState()).padding(horizontal = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            val all = listOf(Triple(1, "Ưu tiên", counts.first), Triple(2, "Khác", counts.second)) +
                tabs.map { Triple(it.optInt("id"), it.optString("name"), it.optInt("unread")) }
            all.forEach { (id, label, n) ->
                val sel = folder == id
                Column(
                    Modifier.combinedClickable(
                        onClick = { folder = id },
                        onLongClick = { if (id >= 3) editTab = tabs.firstOrNull { it.optInt("id") == id } },
                    ).padding(horizontal = 12.dp).padding(top = 10.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(label, fontWeight = if (sel) FontWeight.Bold else FontWeight.Medium, fontSize = 16.sp,
                            color = if (sel) MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1)
                        if (n > 0 && !sel) Box(Modifier.padding(start = 4.dp).size(7.dp).clip(CircleShape).background(Color(0xFFE53935)))
                    }
                    Spacer(Modifier.height(8.dp))
                    Box(Modifier.width(48.dp).height(3.dp).clip(RoundedCornerShape(2.dp)).background(if (sel) MaterialTheme.colorScheme.onSurface else Color.Transparent))
                }
            }
            IconButton(onClick = { newTab = true }) {
                Icon(Icons.Filled.Add, "Thêm tab", tint = MaterialTheme.colorScheme.primary)
            }
        }
        HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
        key(folder) {
            ConvListTab(vm, acc, when (folder) { 1 -> "priority"; 2 -> "other"; else -> "folder:$folder" }, sync, onLog)
        }
    }
    if (newTab) TabNameDialog("Thêm tab mới", "") { name ->
        newTab = false
        if (name != null) scope.launch {
            runCatching { Core.obj("conv.tab_create", jo("acc" to acc.id, "name" to name)) }
                .onSuccess { loadCounts(); folder = it.optInt("id") }
                .onFailure { vm.toast(it.message ?: "Không tạo được tab") }
        }
    }
    editTab?.let { tab ->
        var renaming by remember(tab.optInt("id")) { mutableStateOf(false) }
        if (renaming) TabNameDialog("Đổi tên tab", tab.optString("name")) { name ->
            renaming = false; editTab = null
            if (name != null) scope.launch {
                runCatching { Core.call("conv.tab_rename", jo("acc" to acc.id, "id" to tab.optInt("id"), "name" to name)) }
                loadCounts()
            }
        } else AlertDialog(
            onDismissRequest = { editTab = null },
            title = { Text("Tab “${tab.optString("name")}”") },
            text = { Text("Nhấn giữ tab để đổi tên hoặc xoá. Xoá tab không xoá hội thoại — các hội thoại quay về Ưu tiên/Khác.") },
            confirmButton = { TextButton(onClick = { renaming = true }) { Text("Đổi tên") } },
            dismissButton = {
                Row {
                    TextButton(onClick = {
                        val id = tab.optInt("id"); editTab = null
                        scope.launch {
                            runCatching { Core.call("conv.tab_delete", jo("acc" to acc.id, "id" to id)) }
                            if (folder == id) folder = 1
                            loadCounts()
                        }
                    }) { Text("Xoá tab", color = MaterialTheme.colorScheme.error) }
                    TextButton(onClick = { editTab = null }) { Text("Đóng") }
                }
            },
        )
    }
}

@Composable
private fun TabNameDialog(title: String, initial: String, onDone: (String?) -> Unit) {
    var name by remember { mutableStateOf(initial) }
    AlertDialog(
        onDismissRequest = { onDone(null) },
        title = { Text(title) },
        text = {
            OutlinedTextField(name, { name = it.take(24) }, label = { Text("Tên tab") }, singleLine = true,
                placeholder = { Text("VD: Hội viên VIP, Gia đình, Việc cần làm…") })
        },
        confirmButton = { TextButton(onClick = { onDone(name.trim().ifBlank { null }) }) { Text("Lưu") } },
        dismissButton = { TextButton(onClick = { onDone(null) }) { Text("Huỷ") } },
    )
}

/** Zalo friends; tap opens the 1-1 conversation. */
@OptIn(FlowPreview::class)
@Composable
private fun FriendsTab(vm: AppVM, acc: String, sync: org.json.JSONObject) {
    val scope = rememberCoroutineScope()
    var q by rememberSaveable { mutableStateOf("") }
    var list by remember(acc) { mutableStateOf<List<org.json.JSONObject>?>(null) }
    var call by remember { mutableStateOf<Pair<org.json.JSONObject, Boolean>?>(null) }
    var bigAvatar by remember { mutableStateOf<Pair<String, String>?>(null) }
    var onlyOnline by rememberSaveable { mutableStateOf(false) }
    val onlineNow = rememberOnlineSet(acc)
    // Last-online of the rows on screen, fetched in small debounced batches.
    val online = remember(acc) { mutableStateMapOf<String, String>() }
    val want = remember(acc) { kotlinx.coroutines.channels.Channel<String>(kotlinx.coroutines.channels.Channel.UNLIMITED) }
    LaunchedEffect(acc) {
        while (true) {
            val batch = mutableSetOf(want.receive())
            kotlinx.coroutines.delay(400)
            while (true) batch.add(want.tryReceive().getOrNull() ?: break)
            online.putAll(fetchLastOnline(acc, batch.filter { it !in online }))
        }
    }
    suspend fun load() { list = runCatching { Core.arr("friends.list", jo("acc" to acc, "q" to q)).map { it } }.getOrDefault(emptyList()) }
    LaunchedEffect(acc, q) { kotlinx.coroutines.delay(120); load() }
    LaunchedEffect(acc) {
        Core.events.filter { it.optString("type") == "sync_status" && it.optString("acc") == acc }.debounce(500).collect { load() }
    }
    Column(Modifier.fillMaxSize()) {
        ZSearchField(q, { q = it }, "Tìm bạn (không dấu) hoặc SĐT")
        val l = list
        when {
            l == null -> SkeletonList()
            l.isEmpty() -> LazyColumn(Modifier.fillMaxSize()) {
                item {
                    EmptyState(Icons.Outlined.Contacts, if (q.isEmpty()) "Chưa có danh bạ" else "Không tìm thấy",
                        if (q.isEmpty()) (if (isSyncing(sync)) "Đang tải danh bạ…" else "Bấm Đồng bộ lại để tải danh bạ Zalo.") else null)
                    if (q.isEmpty()) Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.Center) {
                        Button(onClick = { scope.launch { runCatching { Core.call("sync.retry", jo("acc" to acc)) } } }) { Text("Đồng bộ lại") }
                    }
                }
            }
            else -> LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 16.dp)) {
                item {
                    Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 12.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        FilterChip(!onlyOnline, { onlyOnline = false }, { Text("Tất cả (${l.size})") })
                        FilterChip(onlyOnline, { onlyOnline = true }, { Text("Đang hoạt động (${l.count { it.optString("id").let { id -> id in onlineNow || online[id] == ONLINE_TEXT } }})") },
                            leadingIcon = { Box(Modifier.size(9.dp).clip(CircleShape).background(androidx.compose.ui.graphics.Color(0xFF30C85E))) })
                    }
                }
                val sorted = l.filter { !onlyOnline || it.optString("id").let { id -> id in onlineNow || online[id] == ONLINE_TEXT } }.sortedBy { letterOf(it.optString("name")) + it.optString("name").lowercase() }
                var prev = ""
                sorted.forEach { f ->
                    val letter = letterOf(f.optString("name"))
                    if (letter != prev) {
                        prev = letter
                        item(key = "h_$letter") {
                            Text(letter, fontWeight = FontWeight.Bold, fontSize = 14.sp, color = MaterialTheme.colorScheme.onSurface,
                                modifier = Modifier.fillMaxWidth().padding(start = 16.dp, top = 10.dp, bottom = 2.dp))
                        }
                    }
                    item(key = f.optString("id")) {
                    Row(
                        Modifier.fillMaxWidth().pressable(onClick = {
                            scope.launch {
                                val conv = f.optString("conv").ifEmpty { "u_" + f.optString("id") }
                                runCatching { Core.call("conv.start", jo("acc" to acc, "conv" to conv, "title" to f.optString("name"))) }
                                vm.openChat(acc, conv, f.optString("name"))
                            }
                        }).padding(horizontal = 16.dp, vertical = 8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        val fid = f.optString("id")
                        LaunchedEffect(fid) { if (fid !in online) want.trySend(fid) }
                        Box(Modifier.clip(CircleShape).clickable { if (f.optString("avatar").isNotBlank()) bigAvatar = f.optString("avatar") to f.optString("name") }) {
                            Avatar(f.optString("name"), fid, 46.dp, url = f.optString("avatar"), acc = acc, online = fid in onlineNow || online[fid] == ONLINE_TEXT)
                        }
                        Spacer(Modifier.width(14.dp))
                        Column(Modifier.weight(1f)) {
                            Text(f.optString("name"), maxLines = 1, overflow = TextOverflow.Ellipsis, fontSize = 16.sp)
                            val sub = listOfNotNull(if (fid in onlineNow) ONLINE_TEXT else online[fid], f.optString("phone").takeIf { it.isNotEmpty() }, f.optString("birthday").takeIf { it.isNotEmpty() }?.let { "🎂 $it" })
                            if (sub.isNotEmpty()) Text(sub.joinToString(" · "), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1)
                        }
                        IconButton(onClick = { call = f to false }) { Icon(Icons.Outlined.Call, "Gọi thoại", tint = MaterialTheme.colorScheme.onSurfaceVariant) }
                        IconButton(onClick = { call = f to true }) { Icon(Icons.Outlined.Videocam, "Gọi video", tint = MaterialTheme.colorScheme.onSurfaceVariant) }
                    }
                    }
                }
            }
        }
    }
    bigAvatar?.let { (url, name) -> AvatarViewer(url, name) { bigAvatar = null } }
    call?.let { (f, video) ->
        CallDialog(vm, acc, f.optString("conv").ifEmpty { "u_" + f.optString("id") }, f.optString("name"), video) { call = null }
    }
}

@Composable
private fun AccountSwitcher(vm: AppVM, onLong: (Account) -> Unit) {
    LazyRow(
        modifier = Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.surface),
        contentPadding = PaddingValues(horizontal = 12.dp, vertical = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        items(vm.accounts, key = { it.id }) { a ->
            val selected = a.id == vm.activeId
            Column(
                Modifier.width(62.dp).pressable(onClick = { vm.switchAccount(a.id) }, onLongClick = { onLong(a) }),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Box {
                    Box(
                        Modifier.clip(CircleShape)
                            .border(2.5.dp, if (selected) MaterialTheme.colorScheme.primary else Color.Transparent, CircleShape)
                            .padding(3.dp)
                    ) { Avatar(a.label, a.id, 40.dp, url = a.avatar, acc = a.id) }
                    val dot = when (a.state) { 2 -> Color(0xFF2EC27E); 1 -> Color(0xFFF5A623); else -> Color(0xFF9AA1B2) }
                    Box(
                        Modifier.align(Alignment.BottomEnd).padding(2.dp).size(13.dp).clip(CircleShape)
                            .background(MaterialTheme.colorScheme.background).padding(2.dp).clip(CircleShape).background(dot)
                    )
                    CountBadge(a.unread, Modifier.align(Alignment.TopEnd), muted = a.muted)
                    if (a.muted) Icon(
                        Icons.Filled.NotificationsOff, "Đã tắt thông báo",
                        Modifier.align(Alignment.BottomStart).size(14.dp).clip(CircleShape).background(MaterialTheme.colorScheme.surface),
                        tint = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    if (a.locked) Icon(
                        Icons.Filled.Lock, "Có khoá",
                        Modifier.align(Alignment.TopStart).size(14.dp).clip(CircleShape).background(MaterialTheme.colorScheme.surface),
                        tint = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                Spacer(Modifier.height(4.dp))
                Text(
                    a.label.split(" ").last(), style = MaterialTheme.typography.labelSmall, maxLines = 1, overflow = TextOverflow.Ellipsis,
                    fontWeight = if (selected) FontWeight.Bold else FontWeight.Normal,
                    color = if (selected) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        if (vm.accounts.size < vm.maxAccounts) item {
            Column(Modifier.width(62.dp).pressable(onClick = { vm.push(Screen.AddAccount) }), horizontalAlignment = Alignment.CenterHorizontally) {
                Box(
                    Modifier.padding(3.dp).size(40.dp).clip(CircleShape).background(MaterialTheme.colorScheme.surfaceVariant),
                    contentAlignment = Alignment.Center,
                ) { Icon(Icons.Filled.Add, "Thêm tài khoản", tint = MaterialTheme.colorScheme.primary) }
                Spacer(Modifier.height(4.dp))
                Text("Thêm", style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
    }
}

@Composable
fun ConvRow(c: Conv, onClick: () -> Unit, onLong: (() -> Unit)? = null, modifier: Modifier = Modifier, accLabel: String? = null, accId: String = c.acc ?: "", online: Boolean = false) {
    Row(
        modifier.fillMaxWidth().pressable(onClick = onClick, onLongClick = onLong).padding(start = 12.dp, end = 12.dp, top = 7.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Avatar(if (UiPrefs.maskName) "•" else c.title, c.id, 46.dp, group = c.kind == 1, url = if (UiPrefs.maskAvatar) "" else c.avatar, acc = accId, online = online)
        Spacer(Modifier.width(10.dp))
        Column(Modifier.weight(1f)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                // Title + icons take the remaining width; the time is pinned to the right edge.
                Row(Modifier.weight(1f), verticalAlignment = Alignment.CenterVertically) {
                    if (c.kind == 1) Icon(Icons.Filled.Groups, "Nhóm", Modifier.padding(end = 4.dp).size(16.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                    Text(
                        if (UiPrefs.maskName) maskText(c.title) else c.title, Modifier.weight(1f, fill = false), maxLines = 1, overflow = TextOverflow.Ellipsis, fontSize = 15.sp,
                        fontWeight = if (c.unread > 0) FontWeight.Bold else FontWeight.Normal, color = MaterialTheme.colorScheme.onSurface,
                    )
                    if (c.pinned) Icon(Icons.Filled.PushPin, "Đã ghim", Modifier.padding(start = 4.dp).size(14.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                    if (c.muted) Icon(Icons.Filled.NotificationsOff, "Đã tắt thông báo", Modifier.padding(start = 4.dp).size(14.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                if (c.lastTs > 0) Text(
                    Fmt.listStamp(c.lastTs), Modifier.padding(start = 8.dp).widthIn(min = 72.dp), fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant,
                    softWrap = false, maxLines = 1, textAlign = androidx.compose.ui.text.style.TextAlign.End,
                )
            }
            Spacer(Modifier.height(1.dp))
            Row(verticalAlignment = Alignment.CenterVertically) {
                if (accLabel != null) {
                    Text(accLabel, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.primary, maxLines = 1,
                        modifier = Modifier.clip(CircleShape).background(MaterialTheme.colorScheme.primaryContainer).padding(horizontal = 6.dp))
                    Spacer(Modifier.width(6.dp))
                }
                Text(
                    if (UiPrefs.maskPreview) "Tin nhắn đã ẩn" else c.lastPreview.ifEmpty { if (c.kind == 1) "Nhóm · bấm để xem tin nhắn" else "" }, Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis,
                    fontSize = 13.sp,
                    fontWeight = if (c.unread > 0) FontWeight.SemiBold else FontWeight.Normal,
                    color = if (c.unread > 0) MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.onSurfaceVariant,
                )
                CountBadge(c.unread, Modifier.padding(start = 6.dp), muted = c.muted)
            }
            Spacer(Modifier.height(7.dp))
            HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.6f), thickness = 0.5.dp)
        }
    }
}

/** First letter for the A–Z sections of the friends list (diacritics folded, "#" for others). */
private fun letterOf(name: String): String {
    val c = java.text.Normalizer.normalize(name.trim().take(1), java.text.Normalizer.Form.NFD).firstOrNull()?.uppercaseChar() ?: return "#"
    return when {
        name.trim().startsWith("Đ") || name.trim().startsWith("đ") -> "Đ"
        c in 'A'..'Z' -> c.toString()
        else -> "#"
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun AccountSheet(vm: AppVM, a: Account, onDismiss: () -> Unit) {
    val scope = rememberCoroutineScope()
    var rename by remember { mutableStateOf(false) }
    var renameZalo by remember { mutableStateOf(false) }
    var confirmDelete by remember { mutableStateOf(false) }
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Row(Modifier.padding(horizontal = 20.dp), verticalAlignment = Alignment.CenterVertically) {
            Avatar(a.label, a.id, 44.dp)
            Spacer(Modifier.width(12.dp))
            Column {
                Text(a.label, fontWeight = FontWeight.SemiBold)
                Text(if (a.phone.isNotEmpty()) a.phone else a.name, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
        Spacer(Modifier.height(8.dp))
        SettingRow(Icons.Outlined.Badge, "Đổi tên Zalo", "Tên mọi người thấy trên Zalo", onClick = { renameZalo = true })
        SettingRow(Icons.Outlined.Edit, "Đổi tên hiển thị trong ZaLEHA", "Chỉ trên máy này", onClick = { rename = true })
        SettingRow(
            if (a.muted) Icons.Outlined.Notifications else Icons.Outlined.NotificationsOff,
            if (a.muted) "Bật thông báo tài khoản này" else "Tắt thông báo tài khoản này",
            onClick = { scope.launch { runCatching { Core.call("accounts.mute", jo("acc" to a.id, "muted" to !a.muted)) }; onDismiss() } },
        )
        SettingRow(Icons.Outlined.Shield, "Riêng tư & khoá", onClick = { onDismiss(); vm.push(Screen.Privacy(a.id)) })
        SettingRow(Icons.Outlined.Delete, "Xoá tài khoản khỏi máy", "Chỉ xoá dữ liệu của tài khoản này", onClick = { confirmDelete = true })
        Spacer(Modifier.height(24.dp))
    }
    if (rename) {
        var name by remember { mutableStateOf(a.label) }
        AlertDialog(
            onDismissRequest = { rename = false },
            title = { Text("Tên hiển thị") },
            text = { OutlinedTextField(name, { name = it.take(40) }, singleLine = true, supportingText = { Text("Để trống để dùng tên gốc") }) },
            confirmButton = {
                TextButton({
                    scope.launch {
                        runCatching { Core.call("accounts.rename", jo("acc" to a.id, "name" to name)) }.onFailure { vm.toast(it.message ?: "") }
                        rename = false; onDismiss()
                    }
                }) { Text("Lưu") }
            },
            dismissButton = { TextButton({ rename = false }) { Text("Huỷ") } },
        )
    }
    if (renameZalo) RenameDialog("Đổi tên Zalo", a.name.ifBlank { a.label }, "Đổi trên Zalo, mọi người sẽ thấy tên mới", onDismiss = { renameZalo = false }) { name ->
        runCatching { Core.call("zalo.rename", jo("acc" to a.id, "what" to "self", "name" to name)) }
            .onSuccess { vm.toast("Đã đổi tên Zalo"); vm.refreshAccounts(); renameZalo = false; onDismiss() }
            .onFailure { vm.toast(it.message ?: "Không đổi được tên") }
    }
    if (confirmDelete) {
        AlertDialog(
            onDismissRequest = { confirmDelete = false },
            title = { Text("Xoá ${a.label}?") },
            text = { Text("Toàn bộ tin nhắn, tệp và phiên đăng nhập của tài khoản này trên máy sẽ bị xoá. Các tài khoản khác không bị ảnh hưởng.") },
            confirmButton = {
                TextButton({
                    scope.launch {
                        runCatching { Core.call("accounts.remove", jo("acc" to a.id)) }
                            .onSuccess { vm.vault.removeAccountKey(a.id); vm.unlocked.remove(a.id); vm.refreshAccounts(); vm.toast("Đã xoá tài khoản") }
                            .onFailure { vm.toast(it.message ?: "") }
                        confirmDelete = false; onDismiss()
                    }
                }) { Text("Xoá", color = MaterialTheme.colorScheme.error) }
            },
            dismissButton = { TextButton({ confirmDelete = false }) { Text("Huỷ") } },
        )
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ConvSheet(vm: AppVM, acc: String, c: Conv, onDone: () -> Unit) {
    val scope = rememberCoroutineScope()
    var muteSheet by remember { mutableStateOf(false) }
    fun call(method: String, vararg args: Pair<String, Any?>) = scope.launch {
        runCatching { Core.call(method, jo("acc" to acc, "conv" to c.id, *args)) }.onFailure { vm.toast(it.message ?: "") }
        onDone()
    }
    ModalBottomSheet(onDismissRequest = onDone, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Text(c.title, fontWeight = FontWeight.SemiBold, modifier = Modifier.padding(horizontal = 20.dp), maxLines = 1, overflow = TextOverflow.Ellipsis)
        Spacer(Modifier.height(8.dp))
        SettingRow(Icons.Outlined.PushPin, if (c.pinned) "Bỏ ghim hội thoại" else "Ghim hội thoại", onClick = { call("conv.pin", "on" to !c.pinned) })
        if (c.muted) SettingRow(Icons.Outlined.Notifications, "Bật thông báo", muteLabel(c.mutedUntil), onClick = { call("conv.mute", "minutes" to 0) })
        else SettingRow(Icons.Outlined.NotificationsOff, "Tắt thông báo", onClick = { muteSheet = true })
        SettingRow(Icons.Outlined.MarkChatUnread, "Đánh dấu chưa đọc", onClick = { call("conv.mark_unread") })
        // Move to any tab: Ưu tiên / Khác / custom tabs.
        var myTabs by remember(acc) { mutableStateOf<List<org.json.JSONObject>>(emptyList()) }
        LaunchedEffect(acc) {
            myTabs = runCatching { Core.arr("conv.tabs", jo("acc" to acc)).map { it } }.getOrDefault(emptyList())
        }
        (listOf(1 to "Ưu tiên", 2 to "Khác") + myTabs.map { it.optInt("id") to it.optString("name") }).forEach { (fid, label) ->
            if (c.folder != fid) SettingRow(Icons.Outlined.DriveFileMove, "Chuyển sang tab $label", onClick = { call("conv.folder", "folder" to fid) })
        }
        SettingRow(if (c.hidden) Icons.Outlined.Visibility else Icons.Outlined.VisibilityOff, if (c.hidden) "Bỏ ẩn hội thoại" else "Ẩn hội thoại (cần PIN)",
            onClick = { call("conv.set", "field" to "hidden", "on" to !c.hidden) })
        var lockPin by remember { mutableStateOf<String?>(null) }
        SettingRow(Icons.Outlined.Lock, "Khoá hội thoại bằng PIN riêng", "Mở hội thoại này phải nhập PIN", onClick = { lockPin = "" })
        lockPin?.let { pin ->
            AlertDialog(
                onDismissRequest = { lockPin = null },
                title = { Text("PIN khoá hội thoại") },
                text = {
                    Column {
                        OutlinedTextField(pin, { lockPin = it }, label = { Text("PIN (để trống = bỏ khoá)") }, singleLine = true)
                        Text("PIN này chỉ khoá hội thoại này trong ZaLEHA.", style = MaterialTheme.typography.bodySmall)
                    }
                },
                confirmButton = { TextButton(onClick = { val p = pin; lockPin = null; call("conv.lock_set", "pin" to p) }) { Text("Lưu") } },
                dismissButton = { TextButton(onClick = { lockPin = null }) { Text("Huỷ") } },
            )
        }
        Spacer(Modifier.height(24.dp))
    }
    if (muteSheet) MuteSheet(onDismiss = { muteSheet = false }) { minutes -> muteSheet = false; call("conv.mute", "minutes" to minutes) }
}

/** "Tắt đến 08:00", "Trong 1 giờ"… as Zalo shows it. */
fun muteLabel(until: Long): String = when {
    until <= 1L -> "Đang tắt cho đến khi bật lại"
    else -> "Đang tắt đến " + java.text.SimpleDateFormat("HH:mm dd/MM/yyyy", java.util.Locale.US).format(java.util.Date(until))
}

/** Zalo's mute choices; returns minutes (-1 = until turned back on). */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun MuteSheet(onDismiss: () -> Unit, onPick: (Int) -> Unit) {
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Text("Tắt thông báo", fontWeight = FontWeight.Bold, modifier = Modifier.padding(horizontal = 20.dp, vertical = 4.dp))
        val until8 = run {
            val now = java.util.Calendar.getInstance()
            val t = (now.clone() as java.util.Calendar).apply { set(java.util.Calendar.HOUR_OF_DAY, 8); set(java.util.Calendar.MINUTE, 0); set(java.util.Calendar.SECOND, 0) }
            if (!t.after(now)) t.add(java.util.Calendar.DAY_OF_MONTH, 1)
            ((t.timeInMillis - now.timeInMillis) / 60_000L).toInt().coerceAtLeast(1)
        }
        listOf("Trong 1 giờ" to 60, "Trong 4 giờ" to 240, "Cho đến 8:00 sáng" to until8, "Cho đến khi được mở lại" to -1).forEach { (label, m) ->
            SettingRow(Icons.Outlined.NotificationsOff, label, onClick = { onPick(m) })
        }
        Spacer(Modifier.height(24.dp))
    }
}

/** Hidden conversations, unlocked by PIN or biometrics per account. */
@Composable
fun HiddenScreen(vm: AppVM, acc: String) {
    val scope = rememberCoroutineScope()
    var unlocked by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var convs by remember { mutableStateOf<List<Conv>>(emptyList()) }
    var hasPin by remember { mutableStateOf<Boolean?>(null) }
    var hasBio by remember { mutableStateOf(false) }
    var sheet by remember { mutableStateOf<Conv?>(null) }
    val activity = androidx.compose.ui.platform.LocalContext.current as? com.leha.zaleha.MainActivity

    suspend fun load() {
        convs = runCatching { Core.arr("conv.list", jo("acc" to acc, "hidden" to true)).map { Conv.from(it) } }.getOrDefault(emptyList())
    }
    suspend fun unlock(pin: String?, biometric: Boolean) {
        val ok = runCatching { Core.call("hidden.unlock", jo("acc" to acc, "pin" to pin, "biometric" to biometric)) as? Boolean }.getOrNull() == true
        if (ok) { unlocked = true; load() } else error = "Sai mã PIN"
    }
    LaunchedEffect(Unit) {
        val p = Core.obj("privacy.get", jo("acc" to acc))
        hasPin = p.optBoolean("hiddenPin")
        hasBio = p.optBoolean("hiddenBio")
    }
    DisposableEffect(Unit) { onDispose { runCatching { Core.callSync("hidden.lock", jo("acc" to acc)) } } }

    Column(Modifier.fillMaxSize()) {
        SimpleTopBar("Hội thoại ẩn", { vm.pop() })
        when {
            hasPin == null -> {}
            hasPin == false -> Column(Modifier.padding(24.dp)) {
                EmptyState(Icons.Outlined.Lock, "Chưa đặt mã PIN", "Đặt mã PIN cho hội thoại ẩn trong Riêng tư & khoá của tài khoản này")
                Button(onClick = { vm.push(Screen.Privacy(acc)) }, Modifier.fillMaxWidth()) { Text("Mở cài đặt riêng tư") }
            }
            !unlocked -> PinPad(
                title = "Nhập mã PIN", subtitle = "Mở khoá hội thoại ẩn", error = error,
                showBiometric = hasBio,
                onBiometric = { activity?.biometric("Mở hội thoại ẩn") { ok -> if (ok) scope.launch { unlock(null, true) } } },
                onSubmit = { scope.launch { unlock(it, false) } },
            )
            convs.isEmpty() -> EmptyState(Icons.Outlined.VisibilityOff, "Không có hội thoại ẩn", "Nhấn giữ một hội thoại ở danh sách để ẩn")
            else -> LazyColumn(Modifier.fillMaxSize().animateContentSize()) {
                items(convs, key = { it.id }) { c -> ConvRow(c, onClick = { vm.openChat(acc, c.id, c.title) }, onLong = { sheet = c }) }
            }
        }
    }
    sheet?.let { c -> ConvSheet(vm, acc, c) { sheet = null; scope.launch { load() } } }
}
private const val PAGE = 50

/** One-time card (per account) offering to pull old messages from the phone. */
@Composable
private fun PhoneSyncHint(vm: AppVM, acc: String) {
    val ctx = androidx.compose.ui.platform.LocalContext.current
    val prefs = remember { ctx.getSharedPreferences("ui", android.content.Context.MODE_PRIVATE) }
    var hidden by remember(acc) { mutableStateOf(prefs.getBoolean("phonesync_hint_$acc", false)) }
    var open by remember { mutableStateOf(false) }
    // Once a phone sync has finished, never nag again for this account.
    LaunchedEffect(acc) {
        Core.events.filter { it.optString("type") == "sync_status" && it.optString("acc") == acc && it.optJSONObject("status")?.optBoolean("phone") == true }
            .collect { hidden = true; prefs.edit().putBoolean("phonesync_hint_$acc", true).apply() }
    }
    if (!hidden) {
        Row(
            Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 4.dp)
                .background(MaterialTheme.colorScheme.primaryContainer, androidx.compose.foundation.shape.RoundedCornerShape(12.dp))
                .pressable(onClick = { open = true }).padding(start = 12.dp, top = 8.dp, bottom = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text("📱", fontSize = 22.sp)
            Spacer(Modifier.width(10.dp))
            Column(Modifier.weight(1f)) {
                Text("Thiếu tin nhắn cũ?", fontWeight = FontWeight.SemiBold, color = MaterialTheme.colorScheme.onPrimaryContainer)
                Text("Bấm để đồng bộ từ Zalo trên điện thoại", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onPrimaryContainer)
            }
            IconButton(onClick = { hidden = true; prefs.edit().putBoolean("phonesync_hint_$acc", true).apply() }) {
                Icon(Icons.Outlined.Close, "Ẩn", tint = MaterialTheme.colorScheme.onPrimaryContainer)
            }
        }
    }
    if (open) PhoneSyncSheet(vm, acc) { open = false }
}
