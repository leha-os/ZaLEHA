package com.leha.zaleha.ui.components

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.Backspace
import androidx.compose.material.icons.filled.Fingerprint
import androidx.compose.material3.*
import androidx.compose.runtime.*
import kotlinx.coroutines.launch
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.foundation.LocalIndication
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.foundation.Image
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.rememberTransformableState
import androidx.compose.foundation.gestures.transformable
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.unit.IntSize
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Groups
import androidx.compose.material.icons.filled.Search
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import com.leha.zaleha.media.ImageCache

private val AvatarPalette = listOf(
    Color(0xFF5C6BC0), Color(0xFF26A69A), Color(0xFFEF5350), Color(0xFFAB47BC), Color(0xFFFFA726),
    Color(0xFF42A5F5), Color(0xFF8D6E63), Color(0xFF66BB6A), Color(0xFFEC407A), Color(0xFF29B6F6),
)

fun initials(name: String): String {
    val parts = name.trim().split(Regex("\\s+")).filter { it.isNotEmpty() && it[0].isLetterOrDigit() }
    return when {
        parts.isEmpty() -> "?"
        parts.size == 1 -> parts[0].take(2).uppercase()
        else -> (parts[parts.size - 2].take(1) + parts.last().take(1)).uppercase()
    }
}

/** Zalo-style header colour: brand blue in light mode, dark slate in dark mode. */
@Composable
fun headerColor(): Color = LocalHeaderBg.current
    ?: if (com.leha.zaleha.ui.theme.LocalChatColors.current.dark) Color(0xFF1C2029) else MaterialTheme.colorScheme.primary

/** Header background resolved *before* [OnHeader] turns `primary` white (else the bar went white-on-white). */
val LocalHeaderBg = androidx.compose.runtime.staticCompositionLocalOf<Color?> { null }

/** Content on the blue header: buttons/text/switches turn white. */
@Composable
fun OnHeader(content: @Composable () -> Unit) {
    val cs = MaterialTheme.colorScheme
    val bg = headerColor()
    MaterialTheme(colorScheme = cs.copy(primary = Color.White, onSurface = Color.White, onSurfaceVariant = Color.White.copy(alpha = 0.85f), onBackground = Color.White)) {
        CompositionLocalProvider(LocalContentColor provides Color.White, LocalHeaderBg provides bg, content = content)
    }
}

/**
 * Round avatar: real photo when [url] + [acc] are given (decrypted cache, loaded off the main
 * thread), coloured initials otherwise or while loading.
 */
@Composable
fun Avatar(name: String, seed: String, size: Dp = 48.dp, group: Boolean = false, url: String = "", acc: String = "", online: Boolean = false) {
    if (online) {
        Box(Modifier.size(size)) {
            Avatar(name, seed, size, group, url, acc, false)
            val d = (size.value * 0.28f).coerceIn(9f, 16f).dp
            Box(
                Modifier.align(Alignment.BottomEnd).size(d).clip(CircleShape).background(MaterialTheme.colorScheme.surface).padding(2.dp)
                    .clip(CircleShape).background(Color(0xFF30C85E)),
            )
        }
        return
    }
    val color = AvatarPalette[(seed.hashCode() and 0x7fffffff) % AvatarPalette.size]
    val usable = url.startsWith("https://") && acc.isNotEmpty()
    var bmp by remember(url, acc) { mutableStateOf(if (usable) ImageCache.peek(acc, url, true)?.asImageBitmap() else null) }
    if (usable && bmp == null) LaunchedEffect(url, acc) { bmp = ImageCache.avatar(acc, url)?.asImageBitmap() }
    Box(
        Modifier.size(size).clip(CircleShape).background(color),
        contentAlignment = Alignment.Center,
    ) {
        val b = bmp
        if (b != null) Image(b, name, Modifier.fillMaxSize(), contentScale = ContentScale.Crop, filterQuality = FilterQuality.High)
        else if (group && name.isBlank()) Icon(Icons.Filled.Groups, null, tint = Color.White, modifier = Modifier.size(size * 0.55f))
        else Text(initials(name), color = Color.White, fontWeight = FontWeight.SemiBold, fontSize = (size.value * 0.36f).sp, maxLines = 1)
    }
}

/** Rounded grey search box (Zalo style) instead of an outlined Material field. */
@Composable
fun ZSearchField(value: String, onChange: (String) -> Unit, placeholder: String, modifier: Modifier = Modifier) {
    androidx.compose.foundation.text.BasicTextField(
        value, onChange, singleLine = true,
        textStyle = MaterialTheme.typography.bodyLarge.copy(color = MaterialTheme.colorScheme.onSurface, fontSize = 16.sp),
        cursorBrush = androidx.compose.ui.graphics.SolidColor(MaterialTheme.colorScheme.primary),
        modifier = modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 8.dp),
        decorationBox = { inner ->
            Row(
                Modifier.fillMaxWidth().height(40.dp).clip(RoundedCornerShape(10.dp)).background(MaterialTheme.colorScheme.surfaceVariant).padding(horizontal = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(Icons.Filled.Search, null, Modifier.size(20.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                Spacer(Modifier.width(8.dp))
                Box(Modifier.weight(1f)) {
                    if (value.isEmpty()) Text(placeholder, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    inner()
                }
                if (value.isNotEmpty()) Icon(Icons.Filled.Close, "Xoá", Modifier.size(20.dp).clip(CircleShape).clickable { onChange("") }, tint = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        },
    )
}

@Composable
fun CountBadge(n: Int, modifier: Modifier = Modifier, muted: Boolean = false) {
    if (n <= 0) return
    Box(
        modifier
            .defaultMinSize(minWidth = 18.dp, minHeight = 18.dp)
            .clip(CircleShape)
            .background(if (muted) MaterialTheme.colorScheme.onSurfaceVariant else Color(0xFFE53935))
            .padding(horizontal = 5.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(if (n > 99) "99+" else "$n", color = Color.White, fontSize = 10.sp, fontWeight = FontWeight.Bold, maxLines = 1)
    }
}

/** Pressed-state scale feedback (GPU-only transform). */
@OptIn(ExperimentalFoundationApi::class)
fun Modifier.pressable(onClick: () -> Unit, onLongClick: (() -> Unit)? = null, onDoubleClick: (() -> Unit)? = null): Modifier = composed {
    val src = remember { MutableInteractionSource() }
    val pressed by src.collectIsPressedAsState()
    val scale by animateFloatAsState(if (pressed) 0.96f else 1f, tween(150), label = "press")
    this
        .graphicsLayer { scaleX = scale; scaleY = scale }
        .combinedClickable(interactionSource = src, indication = LocalIndication.current, onClick = onClick, onLongClick = onLongClick, onDoubleClick = onDoubleClick)
}

/**
 * Pinch-to-zoom + pan + double-tap toggle (1x <-> 2.5x), like Zalo's viewer.
 * [onScale] lets a pager disable page swipes while zoomed in.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun ZoomableBox(modifier: Modifier = Modifier, onScale: (Float) -> Unit = {}, content: @Composable () -> Unit) {
    var scale by remember { mutableFloatStateOf(1f) }
    var offset by remember { mutableStateOf(Offset.Zero) }
    var size by remember { mutableStateOf(IntSize.Zero) }
    fun clampOffset(o: Offset, s: Float): Offset {
        if (s <= 1f) return Offset.Zero
        val mx = size.width * (s - 1f) / 2f
        val my = size.height * (s - 1f) / 2f
        return Offset(o.x.coerceIn(-mx, mx), o.y.coerceIn(-my, my))
    }
    val state = rememberTransformableState { zoom, pan, _ ->
        scale = (scale * zoom).coerceIn(1f, 5f)
        offset = clampOffset(offset + pan, scale)
        onScale(scale)
    }
    Box(
        modifier
            .onSizeChanged { size = it }
            .pointerInput(Unit) {
                detectTapGestures(onDoubleTap = {
                    if (scale > 1.01f) { scale = 1f; offset = Offset.Zero } else scale = 2.5f
                    onScale(scale)
                })
            }
            .transformable(state, canPan = { scale > 1f }),
        contentAlignment = Alignment.Center,
    ) {
        Box(Modifier.graphicsLayer {
            scaleX = scale; scaleY = scale
            translationX = offset.x; translationY = offset.y
        }) { content() }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SimpleTopBar(title: String, onBack: () -> Unit, actions: @Composable RowScope.() -> Unit = {}) {
    val bg = headerColor()
    OnHeader {
        TopAppBar(
            title = { Text(title, maxLines = 1, overflow = TextOverflow.Ellipsis, fontWeight = FontWeight.SemiBold, fontSize = 18.sp) },
            navigationIcon = { IconButton(onClick = onBack) { Icon(Icons.AutoMirrored.Filled.ArrowBack, "Quay lại") } },
            actions = actions,
            windowInsets = WindowInsets(0),
            colors = TopAppBarDefaults.topAppBarColors(
                containerColor = bg, titleContentColor = Color.White, navigationIconContentColor = Color.White, actionIconContentColor = Color.White,
            ),
        )
    }
}

@Composable
fun SectionTitle(text: String) {
    Text(
        text.uppercase(),
        style = MaterialTheme.typography.labelMedium,
        color = MaterialTheme.colorScheme.primary,
        modifier = Modifier.padding(start = 20.dp, end = 20.dp, top = 20.dp, bottom = 6.dp),
    )
}

@Composable
fun SettingRow(icon: ImageVector?, title: String, subtitle: String? = null, onClick: (() -> Unit)? = null, trailing: @Composable (() -> Unit)? = null) {
    Row(
        Modifier.fillMaxWidth().then(if (onClick != null) Modifier.clickable(onClick = onClick) else Modifier).padding(horizontal = 20.dp, vertical = 14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (icon != null) {
            Icon(icon, null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
            Spacer(Modifier.width(16.dp))
        }
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.bodyLarge, maxLines = 2, overflow = TextOverflow.Ellipsis)
            if (subtitle != null) Text(subtitle, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        if (trailing != null) {
            Spacer(Modifier.width(12.dp))
            trailing()
        }
    }
}

@Composable
fun SwitchRow(icon: ImageVector?, title: String, subtitle: String?, checked: Boolean, onChange: (Boolean) -> Unit) {
    SettingRow(icon, title, subtitle, onClick = { onChange(!checked) }) { Switch(checked = checked, onCheckedChange = onChange) }
}

@Composable
fun EmptyState(icon: ImageVector, title: String, subtitle: String? = null) {
    Column(Modifier.fillMaxWidth().padding(40.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        Icon(icon, null, Modifier.size(56.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.5f))
        Spacer(Modifier.height(12.dp))
        Text(title, style = MaterialTheme.typography.titleMedium, textAlign = TextAlign.Center)
        if (subtitle != null) {
            Spacer(Modifier.height(4.dp))
            Text(subtitle, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center)
        }
    }
}

/** Skeleton rows shown while the first page loads. */
@Composable
fun SkeletonList(rows: Int = 8) {
    Column {
        repeat(rows) {
            Row(Modifier.padding(horizontal = 16.dp, vertical = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.size(48.dp).clip(CircleShape).background(MaterialTheme.colorScheme.surfaceVariant))
                Spacer(Modifier.width(12.dp))
                Column {
                    Box(Modifier.fillMaxWidth(0.5f).height(14.dp).clip(RoundedCornerShape(4.dp)).background(MaterialTheme.colorScheme.surfaceVariant))
                    Spacer(Modifier.height(8.dp))
                    Box(Modifier.fillMaxWidth(0.8f).height(12.dp).clip(RoundedCornerShape(4.dp)).background(MaterialTheme.colorScheme.surfaceVariant))
                }
            }
        }
    }
}

/** Numeric PIN pad used for app lock and hidden conversations. */
@Composable
fun PinPad(
    title: String,
    subtitle: String?,
    error: String?,
    showBiometric: Boolean,
    onBiometric: () -> Unit,
    onSubmit: (String) -> Unit,
    maxLen: Int = 8,
    autoSubmitLen: Int? = null,
) {
    var pin by remember { mutableStateOf("") }
    LaunchedEffect(error) { if (error != null) pin = "" }
    Column(Modifier.fillMaxWidth().padding(24.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        Text(title, style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold, textAlign = TextAlign.Center)
        if (subtitle != null) Text(subtitle, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center)
        Spacer(Modifier.height(20.dp))
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            repeat(maxOf(4, pin.length)) { i ->
                Box(
                    Modifier.size(14.dp).clip(CircleShape)
                        .then(if (i < pin.length) Modifier.background(MaterialTheme.colorScheme.primary) else Modifier.border(1.5.dp, MaterialTheme.colorScheme.onSurfaceVariant, CircleShape))
                )
            }
        }
        Spacer(Modifier.height(10.dp))
        Text(error ?: " ", color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
        Spacer(Modifier.height(10.dp))
        val keys = listOf("1", "2", "3", "4", "5", "6", "7", "8", "9", "bio", "0", "del")
        Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
            keys.chunked(3).forEach { row ->
                Row(horizontalArrangement = Arrangement.spacedBy(20.dp)) {
                    row.forEach { k ->
                        Box(
                            Modifier.size(68.dp).clip(CircleShape)
                                .background(if (k == "bio" || k == "del") Color.Transparent else MaterialTheme.colorScheme.surfaceVariant)
                                .pressable(onClick = {
                                    when (k) {
                                        "del" -> pin = pin.dropLast(1)
                                        "bio" -> if (showBiometric) onBiometric()
                                        else -> if (pin.length < maxLen) {
                                            pin += k
                                            if (autoSubmitLen != null && pin.length == autoSubmitLen) onSubmit(pin)
                                        }
                                    }
                                }),
                            contentAlignment = Alignment.Center,
                        ) {
                            when (k) {
                                "del" -> Icon(Icons.Filled.Backspace, "Xoá")
                                "bio" -> if (showBiometric) Icon(Icons.Filled.Fingerprint, "Vân tay", Modifier.size(30.dp))
                                else -> Text(k, fontSize = 26.sp)
                            }
                        }
                    }
                }
            }
        }
        Spacer(Modifier.height(16.dp))
        Button(onClick = { onSubmit(pin) }, enabled = pin.length >= 4, modifier = Modifier.fillMaxWidth(0.7f)) { Text("Xác nhận") }
    }
}


/** Small rename dialog; [onSave] runs in a coroutine and closes the dialog itself. */
@Composable
fun RenameDialog(title: String, initial: String, hint: String, onDismiss: () -> Unit, onSave: suspend (String) -> Unit) {
    val scope = androidx.compose.runtime.rememberCoroutineScope()
    var name by androidx.compose.runtime.remember { androidx.compose.runtime.mutableStateOf(initial) }
    var busy by androidx.compose.runtime.remember { androidx.compose.runtime.mutableStateOf(false) }
    androidx.compose.material3.AlertDialog(
        onDismissRequest = { if (!busy) onDismiss() },
        title = { androidx.compose.material3.Text(title) },
        text = {
            androidx.compose.material3.OutlinedTextField(
                name, { name = it.take(50) }, singleLine = true,
                supportingText = { androidx.compose.material3.Text(hint) },
            )
        },
        confirmButton = {
            androidx.compose.material3.TextButton(
                onClick = { busy = true; scope.launch { try { onSave(name.trim()) } finally { busy = false } } },
                enabled = !busy,
            ) { androidx.compose.material3.Text(if (busy) "Đang lưu…" else "Lưu") }
        },
        dismissButton = { androidx.compose.material3.TextButton(onClick = onDismiss, enabled = !busy) { androidx.compose.material3.Text("Huỷ") } },
    )
}
