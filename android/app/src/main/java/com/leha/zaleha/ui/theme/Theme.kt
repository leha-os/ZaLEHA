package com.leha.zaleha.ui.theme

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.unit.sp
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

val Accents = listOf(
    "#0068FF", "#2F6BFF", "#7C4DFF", "#00A884", "#FF6D00", "#E91E63", "#0097A7", "#5D4037", "#455A64"
)
val BubbleColors = listOf("", "#DCE7FF", "#D9FDD3", "#FFE0B2", "#F8BBD0", "#E1BEE7", "#B2EBF2")

fun parseColor(hex: String?, fallback: Color): Color = runCatching {
    if (hex.isNullOrBlank()) fallback else Color(android.graphics.Color.parseColor(hex))
}.getOrDefault(fallback)

@Immutable
data class ChatColors(
    val mine: Color,
    val onMine: Color,
    val other: Color,
    val onOther: Color,
    val radius: Dp,
    val dark: Boolean,
    /** Chat text size multiplier and line spacing (settings "chat_text_scale" / "chat_density"). */
    val textScale: Float = 1f,
    val lineMul: Float = 1.3f,
    val padH: Dp = 10.dp,
    val padV: Dp = 8.dp,
    val gap: Dp = 2.dp,
)

val LocalChatColors = staticCompositionLocalOf {
    ChatColors(Color(0xFFDCE7FF), Color.Black, Color.White, Color.Black, 18.dp, false)
}

@Composable
fun ZaTheme(settings: Map<String, String>, content: @Composable () -> Unit) {
    val sysDark = isSystemInDarkTheme()
    // "auto": night between night_from and night_to (default 18:00 → 06:00), re-checked every minute.
    val hour by androidx.compose.runtime.produceState(java.util.Calendar.getInstance().get(java.util.Calendar.HOUR_OF_DAY)) {
        while (true) {
            kotlinx.coroutines.delay(60_000)
            value = java.util.Calendar.getInstance().get(java.util.Calendar.HOUR_OF_DAY)
        }
    }
    val dark = when (settings["theme_mode"]) {
        "dark" -> true
        "light" -> false
        "auto" -> isNight(hour, settings["night_from"]?.toIntOrNull() ?: 18, settings["night_to"]?.toIntOrNull() ?: 6)
        else -> sysDark
    }
    val accent = parseColor(settings["accent"], Color(0xFF0068FF))
    val spec = tween<Color>(220)
    val primary by animateColorAsState(if (dark) lerpLight(accent) else accent, spec, label = "p")
    val bg by animateColorAsState(if (dark) Color(0xFF0F1117) else Color(0xFFF1F2F4), spec, label = "bg")
    val surface by animateColorAsState(if (dark) Color(0xFF181B24) else Color.White, spec, label = "s")
    val surfaceVar by animateColorAsState(if (dark) Color(0xFF232733) else Color(0xFFEEF0F3), spec, label = "sv")
    val onBg by animateColorAsState(if (dark) Color(0xFFE8EAF0) else Color(0xFF081C36), spec, label = "ob")
    val onVar by animateColorAsState(if (dark) Color(0xFF9AA1B2) else Color(0xFF7589A3), spec, label = "ov")

    val base = if (dark) darkColorScheme() else lightColorScheme()
    val scheme = base.copy(
        primary = primary,
        onPrimary = if (primary.luminance() > 0.5f) Color.Black else Color.White,
        primaryContainer = primary.copy(alpha = 0.16f),
        onPrimaryContainer = onBg,
        secondaryContainer = primary.copy(alpha = 0.14f),
        onSecondaryContainer = onBg,
        background = bg,
        onBackground = onBg,
        surface = surface,
        onSurface = onBg,
        surfaceVariant = surfaceVar,
        onSurfaceVariant = onVar,
        surfaceContainer = surface,
        surfaceContainerLow = surface,
        surfaceContainerHigh = surfaceVar,
        surfaceContainerHighest = surfaceVar,
        outlineVariant = onVar.copy(alpha = 0.25f),
    )
    val customBubble = settings["bubble_color"]
    val mineBase = if (customBubble.isNullOrBlank()) primary.copy(alpha = if (dark) 0.45f else 0.16f).compositeOverBg(surface) else parseColor(customBubble, primary)
    val mine by animateColorAsState(if (dark && !customBubble.isNullOrBlank()) mineBase.darken() else mineBase, spec, label = "m")
    val chat = ChatColors(
        mine = mine,
        onMine = if (mine.luminance() > 0.45f) Color(0xFF111111) else Color.White,
        other = surface,
        onOther = onBg,
        radius = (settings["bubble_radius"]?.toFloatOrNull() ?: 18f).dp,
        dark = dark,
        // Compact is the default (Zalo-like dense chat); "normal"/"comfy" are opt-in.
        textScale = settings["chat_text_scale"]?.toFloatOrNull()?.coerceIn(0.75f, 1.4f) ?: 0.94f,
        lineMul = when (settings["chat_density"]) { "normal" -> 1.3f; "comfy" -> 1.5f; else -> 1.18f },
        padH = when (settings["chat_density"]) { "normal" -> 10.dp; "comfy" -> 12.dp; else -> 8.dp },
        padV = when (settings["chat_density"]) { "normal" -> 7.dp; "comfy" -> 10.dp; else -> 5.dp },
        gap = when (settings["chat_density"]) { "normal" -> 2.dp; "comfy" -> 3.dp; else -> 1.dp },
    )
    // Whole-app text size and density. Defaults are a bit denser than stock Material (Zalo-like).
    val scale = settings["font_scale"]?.toFloatOrNull()?.coerceIn(0.75f, 1.4f) ?: 0.92f
    val ui = settings["ui_scale"]?.toFloatOrNull()?.coerceIn(0.8f, 1.15f) ?: 0.92f
    val d = LocalDensity.current
    CompositionLocalProvider(
        LocalChatColors provides chat,
        LocalDensity provides Density(d.density * ui, d.fontScale.coerceAtMost(1.3f) * scale),
    ) {
        MaterialTheme(colorScheme = scheme, typography = TightTypography, content = content)
    }
}

fun isNight(hour: Int, from: Int, to: Int): Boolean = if (from > to) hour >= from || hour < to else hour in from until to

private fun lerpLight(c: Color) = Color(
    red = c.red + (1 - c.red) * 0.25f,
    green = c.green + (1 - c.green) * 0.25f,
    blue = c.blue + (1 - c.blue) * 0.25f,
)

private fun Color.darken() = Color(red * 0.55f, green * 0.55f, blue * 0.55f)

private fun Color.compositeOverBg(bg: Color): Color {
    val a = alpha
    return Color(red * a + bg.red * (1 - a), green * a + bg.green * (1 - a), blue * a + bg.blue * (1 - a))
}

/** Material 3 type scale with tighter line heights (stock ones read as airy/"thưa"). */
private val TightTypography: androidx.compose.material3.Typography = androidx.compose.material3.Typography().let { t ->
    fun androidx.compose.ui.text.TextStyle.tight(mul: Float) = copy(lineHeight = (fontSize.value * mul).sp, letterSpacing = 0.sp)
    t.copy(
        bodyLarge = t.bodyLarge.tight(1.28f), bodyMedium = t.bodyMedium.tight(1.28f), bodySmall = t.bodySmall.tight(1.25f),
        titleLarge = t.titleLarge.tight(1.2f), titleMedium = t.titleMedium.tight(1.22f), titleSmall = t.titleSmall.tight(1.22f),
        labelLarge = t.labelLarge.tight(1.2f), labelMedium = t.labelMedium.tight(1.2f), labelSmall = t.labelSmall.tight(1.2f),
    )
}
