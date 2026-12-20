package com.leha.zaleha.ui.components

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import com.leha.zaleha.core.Span
import androidx.compose.ui.unit.em

val SpanColors = mapOf(
    // Same tones Zalo uses for its text colors.
    "red" to Color(0xFFDB342E), "orange" to Color(0xFFF27806), "yellow" to Color(0xFFF7B503),
    "green" to Color(0xFF15A85F), "blue" to Color(0xFF1E88E5), "purple" to Color(0xFF8E24AA),
    "pink" to Color(0xFFD81B60), "gray" to Color(0xFF757575),
)

/**
 * Some phone system fonts (e.g. several Samsung fonts) have no italic face and Android then
 * draws "italic" exactly like regular text. Detect that once and slant the glyphs ourselves.
 */
object Italic {
    val needsSkew: Boolean by lazy {
        runCatching {
            val base = android.graphics.Typeface.DEFAULT
            val it = if (android.os.Build.VERSION.SDK_INT >= 28) android.graphics.Typeface.create(base, 400, true)
            else android.graphics.Typeface.create(base, android.graphics.Typeface.ITALIC)
            fun bounds(tf: android.graphics.Typeface): android.graphics.RectF {
                val p = android.graphics.Paint().apply { typeface = tf; textSize = 100f }
                val path = android.graphics.Path()
                p.getTextPath("lIl", 0, 3, 0f, 0f, path)
                return android.graphics.RectF().also { r -> path.computeBounds(r, true) }
            }
            val a = bounds(base); val b = bounds(it)
            kotlin.math.abs(a.left - b.left) < 0.5f && kotlin.math.abs(a.right - b.right) < 0.5f
        }.getOrDefault(false)
    }

    val style: SpanStyle
        get() = if (needsSkew) SpanStyle(fontStyle = FontStyle.Italic, textGeometricTransform = androidx.compose.ui.text.style.TextGeometricTransform(skewX = -0.22f))
        else SpanStyle(fontStyle = FontStyle.Italic)
}

/** Convert core-produced spans (UTF-16 offsets) into an AnnotatedString (lists get • / 1. markers). */
fun richText(body: String, spans: List<Span>, linkColor: Color, codeBg: Color, quoteColor: Color, onMention: ((String) -> Unit)? = null): AnnotatedString =
    buildAnnotatedString {
        val markers = listMarkers(body, spans)
        fun out(o: Int): Int = o + markers.filter { it.first <= o }.sumOf { it.second.length }
        var last = 0
        for ((pos, m) in markers) {
            append(body.substring(last, pos))
            pushStyle(SpanStyle(fontWeight = FontWeight.Bold)); append(m); pop()
            last = pos
        }
        append(body.substring(last))
        val n = body.length
        for (sp in spans) {
            val s0 = sp.s.coerceIn(0, n)
            val e0 = sp.e.coerceIn(s0, n)
            if (s0 == e0) continue
            val s = out(s0)
            val e = out(e0)
            when (sp.t) {
                "b" -> addStyle(SpanStyle(fontWeight = FontWeight.Bold), s, e)
                "i" -> addStyle(Italic.style, s, e)
                "u" -> addStyle(SpanStyle(textDecoration = TextDecoration.Underline), s, e)
                "s" -> addStyle(SpanStyle(textDecoration = TextDecoration.LineThrough), s, e)
                "code" -> addStyle(SpanStyle(fontFamily = FontFamily.Monospace, background = codeBg), s, e)
                "quote" -> addStyle(SpanStyle(color = quoteColor, fontStyle = FontStyle.Italic), s, e)
                "big" -> addStyle(SpanStyle(fontSize = 1.3.em), s, e)
                "small" -> addStyle(SpanStyle(fontSize = 0.85.em), s, e)
                "color" -> addStyle(SpanStyle(color = SpanColors[sp.v] ?: linkColor), s, e)
                "mention" -> {
                    val uid = sp.v.orEmpty()
                    val st = SpanStyle(color = linkColor, fontWeight = FontWeight.SemiBold)
                    if (onMention != null && uid.isNotEmpty() && uid != "-1") addLink(LinkAnnotation.Clickable("m:$uid", TextLinkStyles(st)) { onMention(uid) }, s, e)
                    else addStyle(st, s, e)
                }
                "link" -> sp.v?.let {
                    addLink(LinkAnnotation.Url(it, TextLinkStyles(SpanStyle(color = linkColor, textDecoration = TextDecoration.Underline))), s, e)
                }
            }
        }
    }

/**
 * Live styling of raw markup inside a text field (WYSIWYG-ish): the content of
 * *bold*, {red:…}, {big:…}… is shown styled, the markers stay visible but dimmed.
 * Text is unchanged, so the offset mapping is the identity.
 */
class MarkupHighlight(private val markerColor: Color, private val linkColor: Color) : androidx.compose.ui.text.input.VisualTransformation {
    override fun filter(text: AnnotatedString): androidx.compose.ui.text.input.TransformedText {
        val raw = text.text
        val out = buildAnnotatedString {
            append(raw)
            val marker = SpanStyle(color = markerColor, fontSize = 0.8.em, fontWeight = FontWeight.Normal, fontStyle = FontStyle.Normal)
            fun brace(from: Int, to: Int): Int {
                var depth = 0
                for (j in from until to) when (raw[j]) {
                    '\n' -> return -1
                    '{' -> depth++
                    '}' -> if (depth == 0) return j else depth--
                }
                return -1
            }
            fun close(from: Int, to: Int, m: String): Int {
                var j = from + 1
                while (j + m.length <= to) {
                    if (raw[j] == '\n') return -1
                    if (raw.startsWith(m, j)) {
                        if (m == "_" && j + 1 < to && raw[j + 1] == '_') { j += 2; continue }
                        return j
                    }
                    j++
                }
                return -1
            }
            fun parse(from: Int, to: Int) {
                var i = from
                while (i < to) {
                    val c = raw[i]
                    if (c == '{') {
                        val colon = (i + 2..minOf(to - 1, i + 8)).firstOrNull { raw[it] == ':' }
                        if (colon != null) {
                            val name = raw.substring(i + 1, colon)
                            val st = when (name) {
                                "big" -> SpanStyle(fontSize = 1.3.em)
                                "small" -> SpanStyle(fontSize = 0.85.em)
                                else -> SpanColors[name]?.let { SpanStyle(color = it) }
                            }
                            val end = if (st != null) brace(colon + 1, to) else -1
                            if (st != null && end >= 0) {
                                if (end > colon + 1) addStyle(st, colon + 1, end)
                                addStyle(marker, i, colon + 1); addStyle(marker, end, end + 1)
                                parse(colon + 1, end)
                                i = end + 1; continue
                            }
                        }
                    }
                    val m = when {
                        c == '_' && i + 1 < to && raw[i + 1] == '_' -> "__"
                        c == '*' || c == '_' || c == '~' || c == '`' -> c.toString()
                        else -> null
                    }
                    if (m != null && (i == 0 || !raw[i - 1].isLetterOrDigit()) && i + m.length < to && !raw[i + m.length].isWhitespace()) {
                        val end = close(i + m.length - 1, to, m)
                        if (end > i + m.length - 1) {
                            val st = when (m) {
                                "*" -> SpanStyle(fontWeight = FontWeight.Bold)
                                "_" -> SpanStyle(fontStyle = FontStyle.Italic)
                                "__" -> SpanStyle(textDecoration = TextDecoration.Underline)
                                "~" -> SpanStyle(textDecoration = TextDecoration.LineThrough)
                                else -> SpanStyle(fontFamily = FontFamily.Monospace)
                            }
                            addStyle(st, i + m.length, end)
                            addStyle(marker, i, i + m.length); addStyle(marker, end, end + m.length)
                            if (m != "`") parse(i + m.length, end)
                            i = end + m.length; continue
                        }
                    }
                    i++
                }
            }
            var lineStart = 0
            for (line in raw.split('\n')) {
                val end = lineStart + line.length
                if (line.startsWith("> ")) {
                    addStyle(marker, lineStart, lineStart + 2)
                    addStyle(SpanStyle(fontStyle = FontStyle.Italic, color = linkColor), lineStart + 2, end)
                }
                parse(lineStart, end)
                lineStart = end + 1
            }
        }
        return androidx.compose.ui.text.input.TransformedText(out, androidx.compose.ui.text.input.OffsetMapping.Identity)
    }
}

private val longWebLink = Regex("""https?://[^\s<>"]{75,}""", RegexOption.IGNORE_CASE)

fun compactWebLinks(source: AnnotatedString, linkColor: Color): AnnotatedString {
    if (source.length < 82) return source
    return buildAnnotatedString {
        var cursor = 0
        for (match in longWebLink.findAll(source.text)) {
            val url = match.value.trimEnd('.', ',', ';', '!', '?')
            val uri = runCatching { java.net.URI(url) }.getOrNull() ?: continue
            val host = uri.host ?: continue
            if (uri.rawUserInfo != null) continue
            val start = match.range.first
            append(source.subSequence(cursor, start))
            val offset = length
            append(host + "/…")
            addLink(LinkAnnotation.Url(url, TextLinkStyles(SpanStyle(color = linkColor,
                textDecoration = TextDecoration.Underline))), offset, length)
            cursor = start + url.length
        }
        append(source.subSequence(cursor, source.length))
    }
}
