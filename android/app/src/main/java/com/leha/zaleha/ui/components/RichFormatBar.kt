package com.leha.zaleha.ui.components

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Redo
import androidx.compose.material.icons.automirrored.filled.Undo
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/**
 * Same toolbar as the chat composer: a style turned on applies at once — to the selection, or to
 * whatever is typed next when nothing is selected. The text never shows markup characters.
 */
@Composable
fun RichFormatBar(ed: RichEditorState, onUnicode: (() -> Unit)? = null) {
    Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()), verticalAlignment = Alignment.CenterVertically) {
        Toggle(Icons.Filled.FormatBold, "Đậm", ed.isActive("b")) { ed.toggle("b") }
        Toggle(Icons.Filled.FormatItalic, "Nghiêng", ed.isActive("i")) { ed.toggle("i") }
        Toggle(Icons.Filled.FormatUnderlined, "Gạch chân", ed.isActive("u")) { ed.toggle("u") }
        Toggle(Icons.Filled.FormatStrikethrough, "Gạch ngang", ed.isActive("s")) { ed.toggle("s") }
        Box {
            var open by remember { mutableStateOf(false) }
            val cur = ZaloColors.firstOrNull { ed.isActive("color", it.first) }?.second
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
                    ZaloColors.forEach { (name, color) ->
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
            val tint = if (big || small) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant
            TextButton(onClick = { open = true }, contentPadding = PaddingValues(horizontal = 8.dp)) {
                Text("A", fontSize = 13.sp, fontWeight = FontWeight.Bold, color = tint)
                Text("A", fontSize = 19.sp, fontWeight = FontWeight.Bold, color = tint)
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
        Toggle(Icons.Filled.FormatListBulleted, "Gạch đầu dòng", ed.isActive("ul")) { ed.toggle("ul") }
        Toggle(Icons.Filled.FormatListNumbered, "Đánh số", ed.isActive("ol")) { ed.toggle("ol") }
        if (onUnicode != null) IconButton(onClick = onUnicode) { Icon(Icons.Filled.FontDownload, "Kiểu chữ Unicode") }
        IconButton(onClick = { if (ed.selectedText().isEmpty()) ed.clearAll() else ed.clearStyle() }) { Icon(Icons.Filled.FormatClear, "Bỏ định dạng") }
        IconButton(onClick = { ed.undo() }, enabled = ed.canUndo) { Icon(Icons.AutoMirrored.Filled.Undo, "Hoàn tác") }
        IconButton(onClick = { ed.redo() }, enabled = ed.canRedo) { Icon(Icons.AutoMirrored.Filled.Redo, "Khôi phục") }
    }
}

@Composable
private fun Toggle(icon: ImageVector, label: String, on: Boolean, onClick: () -> Unit) {
    IconButton(
        onClick = onClick,
        modifier = Modifier.padding(1.dp).clip(RoundedCornerShape(10.dp)).background(if (on) MaterialTheme.colorScheme.primaryContainer else Color.Transparent),
    ) { Icon(icon, label, tint = if (on) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant) }
}
