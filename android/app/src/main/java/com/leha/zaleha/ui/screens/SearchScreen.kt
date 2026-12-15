package com.leha.zaleha.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.outlined.SearchOff
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.leha.zaleha.core.Conv
import com.leha.zaleha.core.Core
import com.leha.zaleha.core.Msg
import com.leha.zaleha.core.jo
import com.leha.zaleha.core.map
import com.leha.zaleha.ui.AppVM
import com.leha.zaleha.ui.Fmt
import com.leha.zaleha.ui.Screen
import com.leha.zaleha.ui.components.EmptyState
import com.leha.zaleha.ui.components.SectionTitle
import com.leha.zaleha.ui.components.pressable
import kotlinx.coroutines.delay

/** Diacritic-insensitive search: this conversation, this account or all accounts. */
@Composable
fun SearchScreen(vm: AppVM, s: Screen.Search) {
    var q by rememberSaveable { mutableStateOf("") }
    var scope by rememberSaveable { mutableStateOf(if (s.conv != null) "conv" else if (vm.accounts.size > 1) "all" else "acc") }
    var convs by remember { mutableStateOf<List<Conv>>(emptyList()) }
    var msgs by remember { mutableStateOf<List<Msg>>(emptyList()) }
    var tookMs by remember { mutableLongStateOf(-1L) }
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { focus.requestFocus() }
    LaunchedEffect(q, scope) {
        if (q.isBlank()) { convs = emptyList(); msgs = emptyList(); tookMs = -1; return@LaunchedEffect }
        delay(180)
        val t = System.currentTimeMillis()
        val r = runCatching { Core.obj("search", jo("acc" to s.acc, "conv" to s.conv, "scope" to scope, "q" to q)) }.getOrNull() ?: return@LaunchedEffect
        convs = r.optJSONArray("convs")?.map { Conv.from(it) } ?: emptyList()
        msgs = r.optJSONArray("msgs")?.map { Msg.from(it) } ?: emptyList()
        tookMs = System.currentTimeMillis() - t
    }
    Column(Modifier.fillMaxSize()) {
        Row(Modifier.fillMaxWidth().padding(4.dp), verticalAlignment = Alignment.CenterVertically) {
            IconButton(onClick = { vm.pop() }) { Icon(Icons.AutoMirrored.Filled.ArrowBack, "Quay lại") }
            TextField(
                value = q, onValueChange = { q = it }, singleLine = true,
                placeholder = { Text(if (s.convTitle != null && scope == "conv") "Tìm trong ${s.convTitle}" else "Tìm tin nhắn, hội thoại (không cần dấu)") },
                modifier = Modifier.weight(1f).focusRequester(focus),
                trailingIcon = { if (q.isNotEmpty()) IconButton(onClick = { q = "" }) { Icon(Icons.Filled.Close, "Xoá") } },
                colors = TextFieldDefaults.colors(
                    focusedIndicatorColor = Color.Transparent, unfocusedIndicatorColor = Color.Transparent,
                    focusedContainerColor = MaterialTheme.colorScheme.surfaceVariant, unfocusedContainerColor = MaterialTheme.colorScheme.surfaceVariant,
                ),
                shape = CircleShape,
            )
        }
        Row(Modifier.padding(horizontal = 12.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            if (s.conv != null) FilterChip(scope == "conv", { scope = "conv" }, { Text("Hội thoại này") })
            FilterChip(scope == "acc", { scope = "acc" }, { Text("Tài khoản hiện tại") })
            FilterChip(scope == "all", { scope = "all" }, { Text("Tất cả tài khoản") })
        }
        if (tookMs >= 0) Text(
            "${msgs.size} tin · ${convs.size} hội thoại · ${tookMs}ms",
            style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(horizontal = 20.dp, vertical = 4.dp),
        )
        LazyColumn(Modifier.fillMaxSize()) {
            if (convs.isNotEmpty()) {
                item { SectionTitle("Hội thoại") }
                items(convs, key = { "c" + (it.acc ?: "") + it.id }) { c ->
                    ConvRow(c, onClick = { vm.openChat(c.acc ?: s.acc, c.id, c.title) }, accLabel = if (scope == "all") c.accLabel else null)
                }
            }
            if (msgs.isNotEmpty()) {
                item { SectionTitle("Tin nhắn") }
                items(msgs, key = { "m" + (it.acc ?: "") + it.id }) { m ->
                    Column(
                        Modifier.fillMaxWidth().pressable(onClick = { vm.openChat(m.acc ?: s.acc, m.conv, m.convTitle ?: "") })
                            .padding(horizontal = 20.dp, vertical = 10.dp)
                    ) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            if (scope == "all" && m.accLabel != null) {
                                Text(m.accLabel, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.primary, maxLines = 1,
                                    modifier = Modifier.clip(CircleShape).background(MaterialTheme.colorScheme.primaryContainer).padding(horizontal = 6.dp))
                                Spacer(Modifier.width(6.dp))
                            }
                            Text(m.convTitle ?: "", fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                            Text(Fmt.full(m.ts), style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                        Text("${if (m.mine) "Bạn" else m.senderName}: ${previewOf(m)}", maxLines = 2, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodyMedium)
                    }
                }
            }
            if (q.isNotBlank() && tookMs >= 0 && convs.isEmpty() && msgs.isEmpty()) item { EmptyState(Icons.Outlined.SearchOff, "Không tìm thấy kết quả") }
        }
    }
}
