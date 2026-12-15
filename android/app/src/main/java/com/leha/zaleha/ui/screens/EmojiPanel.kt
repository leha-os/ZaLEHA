@file:OptIn(ExperimentalMaterial3Api::class)

package com.leha.zaleha.ui.screens

import android.content.Context
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Backspace
import androidx.compose.material.icons.filled.History
import androidx.compose.material.icons.filled.Search
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.leha.zaleha.ui.components.EmojiCategories
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject

private const val PREFS = "emoji_panel"

private fun prefs(ctx: Context) = ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

private fun recentEmoji(ctx: Context): List<String> =
    prefs(ctx).getString("recent", null)?.split('\u0001')?.filter { it.isNotEmpty() } ?: emptyList()

private fun pushRecentEmoji(ctx: Context, e: String) {
    val l = (listOf(e) + recentEmoji(ctx).filter { it != e }).take(24)
    prefs(ctx).edit().putString("recent", l.joinToString("\u0001")).apply()
}

private fun recentStickers(ctx: Context): List<JSONObject> = runCatching {
    val a = JSONArray(prefs(ctx).getString("stickers", "[]"))
    List(a.length()) { a.getJSONObject(it) }
}.getOrDefault(emptyList())

fun pushRecentSticker(ctx: Context, st: JSONObject) {
    val id = st.optString("id")
    val l = (listOf(st) + recentStickers(ctx).filter { it.optString("id") != id }).take(24)
    prefs(ctx).edit().putString("stickers", JSONArray(l).toString()).apply()
}

/**
 * Zalo-PC-like panel: STICKER (search, keyword chips, recently sent) and EMOJI
 * (recent + 9 categories, category bar to jump). Emoji taps insert and keep the panel open.
 */
@Composable
fun EmojiStickerSheet(
    acc: String,
    onEmoji: (String) -> Unit,
    onBackspace: () -> Unit,
    onSticker: (JSONObject) -> Unit,
    onDismiss: () -> Unit,
    startTab: Int? = null,
) {
    val ctx = LocalContext.current
    var tab by remember { mutableIntStateOf(startTab ?: prefs(ctx).getInt("tab", 1)) }
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        TabRow(selectedTabIndex = tab, containerColor = MaterialTheme.colorScheme.surface) {
            Tab(tab == 0, { tab = 0; prefs(ctx).edit().putInt("tab", 0).apply() }, text = { Text("STICKER", fontWeight = FontWeight.SemiBold) })
            Tab(tab == 1, { tab = 1; prefs(ctx).edit().putInt("tab", 1).apply() }, text = { Text("EMOJI", fontWeight = FontWeight.SemiBold) })
        }
        Box(Modifier.fillMaxWidth().height(420.dp)) {
            if (tab == 1) EmojiTab(onEmoji = { e -> pushRecentEmoji(ctx, e); onEmoji(e) }, onBackspace = onBackspace)
            else StickerTab(acc) { st -> pushRecentSticker(ctx, st); onSticker(st) }
        }
        Spacer(Modifier.navigationBarsPadding())
    }
}

@Composable
private fun EmojiTab(onEmoji: (String) -> Unit, onBackspace: () -> Unit) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    val grid = rememberLazyGridState()
    var recent by remember { mutableStateOf(recentEmoji(ctx)) }
    // Header index of every category in the grid (recent block first when present).
    val starts = remember(recent.isEmpty()) {
        var i = if (recent.isEmpty()) 0 else 1 + recent.size
        EmojiCategories.map { (_, _, list) -> i.also { i += 1 + list.size } }
    }
    Column(Modifier.fillMaxSize()) {
        LazyVerticalGrid(GridCells.Adaptive(46.dp), state = grid, modifier = Modifier.weight(1f).padding(horizontal = 6.dp)) {
            if (recent.isNotEmpty()) {
                item(span = { GridItemSpan(maxLineSpan) }) { CatHeader("Gần đây") }
                recent.forEach { e -> item { EmojiCell(e) { onEmoji(e); recent = recentEmoji(ctx) } } }
            }
            EmojiCategories.forEach { (name, _, list) ->
                item(span = { GridItemSpan(maxLineSpan) }) { CatHeader(name) }
                list.forEach { e -> item { EmojiCell(e) { onEmoji(e) } } }
            }
        }
        HorizontalDivider()
        Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            if (recent.isNotEmpty()) IconButton(onClick = { scope.launch { grid.scrollToItem(0) } }) { Icon(Icons.Filled.History, "Gần đây") }
            EmojiCategories.forEachIndexed { i, (name, icon, _) ->
                Text(icon, fontSize = 22.sp, modifier = Modifier.clip(CircleShape).clickable { scope.launch { grid.scrollToItem(starts[i]) } }.padding(8.dp))
            }
            IconButton(onClick = onBackspace) { Icon(Icons.AutoMirrored.Filled.Backspace, "Xoá ký tự") }
        }
    }
}

@Composable
private fun CatHeader(t: String) = Text(
    t, style = MaterialTheme.typography.labelLarge, fontWeight = FontWeight.SemiBold,
    color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(start = 6.dp, top = 10.dp, bottom = 4.dp),
)

@Composable
private fun EmojiCell(e: String, onClick: () -> Unit) {
    Box(Modifier.size(46.dp).clip(RoundedCornerShape(10.dp)).clickable(onClick = onClick), contentAlignment = Alignment.Center) {
        Text(e, fontSize = 28.sp)
    }
}

@Composable
private fun StickerTab(acc: String, onSticker: (JSONObject) -> Unit) {
    val ctx = LocalContext.current
    var q by remember { mutableStateOf("") }
    var found by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    var loading by remember { mutableStateOf(false) }
    val recent = remember { recentStickers(ctx) }
    LaunchedEffect(q) {
        val k = q.trim().ifEmpty { "chào" }
        loading = true
        delay(if (q.isEmpty()) 0 else 400)
        found = stickerSearch(acc, k)
        loading = false
    }
    Column(Modifier.fillMaxSize().padding(horizontal = 10.dp)) {
        OutlinedTextField(q, { q = it }, Modifier.fillMaxWidth().padding(top = 8.dp), singleLine = true,
            placeholder = { Text("Tìm kiếm sticker") }, leadingIcon = { Icon(Icons.Filled.Search, null) }, shape = RoundedCornerShape(24.dp))
        Row(Modifier.horizontalScroll(rememberScrollState()).padding(vertical = 6.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            listOf("chào", "cảm ơn", "yêu", "haha", "ok", "buồn", "giận", "chúc mừng", "ngủ ngon", "xin lỗi", "đói", "hihi", "like", "boss", "cố lên").forEach { k ->
                FilterChip(selected = q == k, onClick = { q = k }, label = { Text(k) })
            }
        }
        LazyVerticalGrid(GridCells.Adaptive(80.dp), Modifier.weight(1f)) {
            if (recent.isNotEmpty() && q.isEmpty()) {
                item(span = { GridItemSpan(maxLineSpan) }) { CatHeader("Gần đây") }
                recent.forEach { st -> item { StickerCell(acc, st, onSticker) } }
                item(span = { GridItemSpan(maxLineSpan) }) { CatHeader("Gợi ý") }
            }
            if (loading && found.isEmpty()) item(span = { GridItemSpan(maxLineSpan) }) { LinearProgressIndicator(Modifier.fillMaxWidth()) }
            else if (found.isEmpty()) item(span = { GridItemSpan(maxLineSpan) }) {
                Text("Không tìm thấy sticker (cần kết nối Zalo)", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            found.forEach { st -> item { StickerCell(acc, st, onSticker) } }
        }
    }
}

@Composable
private fun StickerCell(acc: String, st: JSONObject, onSticker: (JSONObject) -> Unit) {
    Box(Modifier.padding(4.dp).clip(RoundedCornerShape(12.dp)).clickable { onSticker(st) }.background(MaterialTheme.colorScheme.surface), contentAlignment = Alignment.Center) {
        StickerImage(acc, st.optString("url"), 76.dp)
    }
}
