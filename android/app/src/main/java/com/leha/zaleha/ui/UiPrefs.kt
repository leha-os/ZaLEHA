package com.leha.zaleha.ui

import androidx.compose.runtime.snapshots.SnapshotStateMap
import androidx.compose.runtime.mutableStateMapOf

/** App-wide display preferences read straight from composables (backed by AppVM.settings). */
object UiPrefs {
    var settings: SnapshotStateMap<String, String> = mutableStateMapOf()
    private fun on(k: String) = settings[k] == "1"
    /** "Ẩn thông tin": hide avatars / names / last message in chat lists (shoulder-surfing guard). */
    val maskAvatar get() = on("mask_avatar")
    val maskName get() = on("mask_name")
    val maskPreview get() = on("mask_preview")
    /** Bottom tabs the user turned off (labels, comma separated). */
    val hiddenTabs: Set<String> get() = (settings["hide_tabs"] ?: "").split(',').map { it.trim() }.filter { it.isNotEmpty() }.toSet()
}

/** "Nguyễn Văn An" -> "N••• V•• A••": keeps first letters so chats stay recognisable to the owner. */
fun maskText(t: String): String = t.split(' ').filter { it.isNotEmpty() }.joinToString(" ") { w -> w.take(1) + "•".repeat((w.length - 1).coerceIn(1, 3)) }
