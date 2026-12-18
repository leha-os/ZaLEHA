package com.leha.zaleha.ui.components

import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.OffsetMapping
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.input.TransformedText
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.em
import com.leha.zaleha.core.Span
import org.json.JSONArray
import org.json.JSONObject

/** The four text colours Zalo itself offers (everything else is shown as one of these). */
val ZaloColors = listOf(
    "red" to Color(0xFFDB342E), "orange" to Color(0xFFF27806),
    "yellow" to Color(0xFFF7B503), "green" to Color(0xFF15A85F),
)

/** Line-based styles (bullet / numbered list). */
private val LINE_STYLES = setOf("ul", "ol")

/** Styles where only one value may apply at a time. */
private fun exclusiveGroup(t: String): Set<String> = when (t) {
    "color" -> setOf("color")
    "big", "small" -> setOf("big", "small")
    "ul", "ol" -> setOf("ul", "ol")
    else -> setOf(t)
}

/**
 * WYSIWYG composer state: plain text + style spans (UTF-16 offsets), no markup characters.
 * Spans follow edits through a prefix/suffix diff, so typing, deleting, IME composition
 * (Telex/VNI) and pasting all keep formatting where it belongs.
 */
@Stable
class RichEditorState {
    var value by mutableStateOf(TextFieldValue(""))
        private set
    var spans by mutableStateOf(listOf<Span>())
        private set
    /** Styles applied to the next typed text when nothing is selected (Zalo behaviour). */
    var pending by mutableStateOf(listOf<Pair<String, String?>>())
        private set

    val text: String get() = value.text

    // Undo/redo history (text + spans). Typing bursts within 700 ms count as one step.
    private val undoStack = ArrayDeque<Pair<TextFieldValue, List<Span>>>()
    private val redoStack = ArrayDeque<Pair<TextFieldValue, List<Span>>>()
    private var lastSnap = 0L
    var historyVersion by mutableStateOf(0)
        private set
    val canUndo: Boolean get() { historyVersion; return undoStack.isNotEmpty() }
    val canRedo: Boolean get() { historyVersion; return redoStack.isNotEmpty() }

    private fun snap(force: Boolean = false) {
        val now = System.currentTimeMillis()
        if (force || now - lastSnap > 700 || undoStack.isEmpty()) {
            undoStack.addLast(value to spans)
            if (undoStack.size > 100) undoStack.removeFirst()
            redoStack.clear()
            historyVersion++
        }
        lastSnap = now
    }

    fun undo() {
        val prev = undoStack.removeLastOrNull() ?: return
        redoStack.addLast(value to spans)
        value = prev.first; spans = prev.second; pending = emptyList()
        lastSnap = 0L
        historyVersion++
    }

    fun redo() {
        val next = redoStack.removeLastOrNull() ?: return
        undoStack.addLast(value to spans)
        value = next.first; spans = next.second; pending = emptyList()
        lastSnap = 0L
        historyVersion++
    }

    fun clear() {
        value = TextFieldValue("")
        spans = emptyList()
        pending = emptyList()
        undoStack.clear(); redoStack.clear(); historyVersion++
    }

    fun setText(t: String) {
        value = TextFieldValue(t, TextRange(t.length))
        spans = emptyList()
    }

    fun load(t: String, fmt: org.json.JSONArray?) {
        value = TextFieldValue(t, TextRange(t.length))
        spans = if (fmt == null) emptyList() else List(fmt.length()) { i ->
            val o = fmt.getJSONObject(i)
            Span(o.optInt("s"), o.optInt("e"), o.optString("t"), if (o.isNull("v")) null else o.optString("v").ifEmpty { null })
        }
    }

    fun onValueChange(nv: TextFieldValue) {
        val old = value.text
        val new = nv.text
        if (old == new) {
            if (nv.selection != value.selection) pending = emptyList()
            value = nv
            return
        }
        snap()
        var p = 0
        val maxP = minOf(old.length, new.length)
        while (p < maxP && old[p] == new[p]) p++
        var q = 0
        while (q < old.length - p && q < new.length - p && old[old.length - 1 - q] == new[new.length - 1 - q]) q++
        val oldEnd = old.length - q
        val del = oldEnd - p
        val ins = new.length - q - p
        val delta = ins - del
        val out = ArrayList<Span>()
        for (sp in spans) {
            val s = when {
                sp.s < p -> sp.s
                sp.s >= oldEnd -> sp.s + delta
                else -> p
            }
            val e = when {
                sp.e < p -> sp.e
                sp.e == p && del == 0 -> if (sp.t in LINE_STYLES) sp.e + ins else sp.e
                sp.e >= oldEnd -> sp.e + delta
                else -> p
            }
            if (e > s) out += sp.copy(s = s, e = e)
        }
        var list: List<Span> = out
        if (ins > 0) for ((t, v) in pending) list = add(list, t, v, p, p + ins)
        spans = normalize(list, new.length)
        value = nv
    }

    /** Replace [a, b) with [t] (fonts, emoji), keeping spans consistent. */
    fun replace(a: Int, b: Int, t: String) {
        val cur = value.text
        val nt = cur.substring(0, a) + t + cur.substring(b)
        onValueChange(TextFieldValue(nt, TextRange(a + t.length)))
    }

    fun insert(t: String) {
        val a = minOf(value.selection.start, value.selection.end)
        val b = maxOf(value.selection.start, value.selection.end)
        replace(a, b, t)
    }

    private fun selRange(): Pair<Int, Int> =
        minOf(value.selection.start, value.selection.end) to maxOf(value.selection.start, value.selection.end)

    /** Expand a range to whole lines (lists apply per line). */
    private fun lineRange(a: Int, b: Int): Pair<Int, Int> {
        val t = value.text
        val s = t.lastIndexOf('\n', (a - 1).coerceAtLeast(-1)).let { if (a == 0) 0 else it + 1 }
        val e = t.indexOf('\n', b).let { if (it < 0) t.length else it }
        return s to e
    }

    fun isActive(t: String, v: String? = null): Boolean {
        val (a, b) = selRange()
        if (t in LINE_STYLES) {
            val s = lineRange(a, b).first
            return pending.any { it.first == t } || spans.any { it.t == t && it.s <= s && (it.e > s || (it.e == s && s == value.text.length && s > 0)) }
        }
        if (a == b) {
            if (pending.any { it.first == t && (v == null || it.second == v) }) return true
            return spans.any { it.t == t && (v == null || it.v == v) && it.s < a && it.e >= a }
        }
        return covered(t, v, a, b)
    }

    private fun covered(t: String, v: String?, a: Int, b: Int): Boolean {
        var pos = a
        for (sp in spans.filter { it.t == t && (v == null || it.v == v) }.sortedBy { it.s }) {
            if (sp.s <= pos && sp.e > pos) pos = sp.e
            if (pos >= b) return true
        }
        return pos >= b
    }

    /** Toggle a style on the selection (or for the next typed text when nothing is selected). */
    fun toggle(t: String, v: String? = null) {
        snap(force = true)
        var (a, b) = selRange()
        if (t in LINE_STYLES) {
            val r = lineRange(a, b); a = r.first; b = r.second
            if (b == a) {
                // Empty line: end the list here, or start one with the text typed next.
                if (spans.any { it.t == t && it.e >= a && it.s < a }) {
                    spans = normalize(remove(spans, t, (a - 1).coerceAtLeast(0), a + 1), value.text.length)
                    pending = pending.filter { it.first !in LINE_STYLES }
                } else {
                    pending = if (pending.any { it.first == t }) pending.filter { it.first != t } else pending.filter { it.first !in LINE_STYLES } + (t to v)
                }
                return
            }
        }
        if (a == b) {
            val on = isActive(t, v)
            pending = if (on && pending.any { it.first == t && it.second == v }) pending.filter { !(it.first == t && it.second == v) }
            else pending.filter { it.first !in exclusiveGroup(t) } + (t to v)
            return
        }
        val on = covered(t, v, a, b)
        var list = spans
        for (g in exclusiveGroup(t)) list = remove(list, g, a, b)
        if (!on) list = add(list, t, v, a, b)
        spans = normalize(list, value.text.length)
    }

    /** Remove colour (or every style) from the selection. */
    fun clearStyle(only: String? = null) {
        snap(force = true)
        val (a, b) = selRange()
        pending = if (only == null) emptyList() else pending.filter { it.first != only }
        if (a == b) return
        var list = spans
        val kinds = only?.let { listOf(it) } ?: spans.map { it.t }.distinct()
        for (k in kinds) list = remove(list, k, a, b)
        spans = normalize(list, value.text.length)
    }

    /** Replace [a, b) (the typed "@query") with "@name " tagged as a mention of [uid]. */
    fun insertMention(a: Int, b: Int, name: String, uid: String) {
        snap(force = true)
        val tag = "@" + name
        replace(a, b, "$tag ")
        spans = normalize(spans.filter { it.t != "mention" || it.e <= a || it.s >= a + tag.length } + Span(a, a + tag.length, "mention", uid), value.text.length)
    }

    /** "@query" being typed right before the cursor: (start offset, query) or null. */
    fun mentionQuery(): Pair<Int, String>? {
        val sel = value.selection
        if (sel.start != sel.end) return null
        val t = value.text.substring(0, sel.start)
        val at = t.lastIndexOf('@')
        if (at < 0 || (at > 0 && !t[at - 1].isWhitespace())) return null
        val q = t.substring(at + 1)
        if (q.length > 30 || '\n' in q || spans.any { it.t == "mention" && at >= it.s && at < it.e }) return null
        return at to q
    }

    /** Drop every style on the whole text (Zalo PC "Bỏ tất cả định dạng"). */
    fun clearAll() {
        snap(force = true)
        pending = emptyList()
        spans = emptyList()
    }

    /** Delete the selection, or the grapheme before the cursor (emoji-safe). */
    fun backspace() {
        val (a, b) = selRange()
        if (a != b) { replace(a, b, ""); return }
        if (a == 0) return
        val it = android.icu.text.BreakIterator.getCharacterInstance()
        it.setText(value.text)
        val prev = it.preceding(a).let { p -> if (p == android.icu.text.BreakIterator.DONE) a - 1 else p }
        replace(prev.coerceAtLeast(0), a, "")
    }

    fun selectedText(): String {
        val (a, b) = selRange()
        return value.text.substring(a, b)
    }

    fun fmtJson(): JSONArray = JSONArray().apply {
        val n = value.text.trimEnd().length
        for (sp in spans) {
            val e = minOf(sp.e, n)
            if (e <= sp.s) continue
            put(JSONObject().put("s", sp.s).put("e", e).put("t", sp.t).apply { if (sp.v != null) put("v", sp.v) })
        }
    }

    companion object {
        fun add(list: List<Span>, t: String, v: String?, a: Int, b: Int): List<Span> = list + Span(a, b, t, v)

        fun remove(list: List<Span>, t: String, a: Int, b: Int): List<Span> = list.flatMap { sp ->
            if (sp.t != t || sp.e <= a || sp.s >= b) listOf(sp)
            else listOfNotNull(
                if (sp.s < a) sp.copy(e = a) else null,
                if (sp.e > b) sp.copy(s = b) else null,
            )
        }

        /** Clamp, drop empty spans and merge touching/overlapping spans of the same style. */
        fun normalize(list: List<Span>, len: Int): List<Span> {
            val out = ArrayList<Span>()
            list.map { it.copy(s = it.s.coerceIn(0, len), e = it.e.coerceIn(0, len)) }
                .filter { it.e > it.s }
                .groupBy { it.t to it.v }
                .forEach { (_, group) ->
                    var cur: Span? = null
                    for (sp in group.sortedBy { it.s }) {
                        val c = cur
                        cur = if (c != null && sp.s <= c.e) c.copy(e = maxOf(c.e, sp.e)) else { if (c != null) out += c; sp }
                    }
                    cur?.let { out += it }
                }
            return out
        }
    }
}

/** Positions (in the plain text) where a list marker is drawn, with the marker text. */
fun listMarkers(body: String, spans: List<Span>): List<Pair<Int, String>> {
    val out = ArrayList<Pair<Int, String>>()
    for (sp in spans.filter { it.t in LINE_STYLES }.sortedBy { it.s }) {
        var ls = if (sp.s == 0) 0 else body.lastIndexOf('\n', sp.s - 1) + 1
        var n = 1
        while (ls < body.length && ls < sp.e) {
            if (out.none { it.first == ls }) out += ls to (if (sp.t == "ol") "${n}. " else "•  ")
            n++
            val nl = body.indexOf('\n', ls)
            if (nl < 0) break
            ls = nl + 1
        }
    }
    return out.sortedBy { it.first }
}

/** Plain text + spans -> styled text with list markers inserted; returns the mapping too. */
fun styledWithMarkers(body: String, spans: List<Span>, linkColor: Color, markerColor: Color): Pair<AnnotatedString, OffsetMapping> {
    val markers = listMarkers(body, spans)
    fun toOut(o: Int): Int = o + markers.filter { it.first <= o }.sumOf { it.second.length }
    val out = buildAnnotatedString {
        var last = 0
        for ((pos, m) in markers) {
            append(body.substring(last, pos))
            pushStyle(SpanStyle(color = markerColor, fontWeight = FontWeight.Bold))
            append(m)
            pop()
            last = pos
        }
        append(body.substring(last))
        val n = body.length
        for (sp in spans) {
            val s = sp.s.coerceIn(0, n)
            val e = sp.e.coerceIn(s, n)
            if (s == e) continue
            val st = when (sp.t) {
                "b" -> SpanStyle(fontWeight = FontWeight.Bold)
                "i" -> Italic.style
                "u" -> SpanStyle(textDecoration = TextDecoration.Underline)
                "s" -> SpanStyle(textDecoration = TextDecoration.LineThrough)
                "big" -> SpanStyle(fontSize = 1.3.em)
                "small" -> SpanStyle(fontSize = 0.85.em)
                "color" -> SpanStyle(color = SpanColors[sp.v] ?: linkColor)
                "mention" -> SpanStyle(color = linkColor, fontWeight = FontWeight.SemiBold)
                else -> null
            } ?: continue
            addStyle(st, toOut(s), toOut(e))
        }
    }
    val total = out.length
    val mapping = object : OffsetMapping {
        override fun originalToTransformed(offset: Int): Int = toOut(offset).coerceIn(0, total)
        override fun transformedToOriginal(offset: Int): Int {
            var o = offset
            var acc = 0
            for ((pos, m) in markers) {
                val tp = pos + acc
                if (offset < tp) break
                acc += m.length
                o = if (offset < tp + m.length) pos else offset - acc
            }
            return o.coerceIn(0, body.length)
        }
    }
    return out to mapping
}

/** Shows the editor's spans on its plain text: no markup characters at all. */
class RichEditorTransformation(
    private val spans: List<Span>,
    private val linkColor: Color,
    private val markerColor: Color,
) : VisualTransformation {
    override fun filter(text: AnnotatedString): TransformedText {
        val (out, map) = styledWithMarkers(text.text, spans, linkColor, markerColor)
        return TransformedText(out, map)
    }

    override fun equals(other: Any?): Boolean = other is RichEditorTransformation && other.spans == spans && other.linkColor == linkColor
    override fun hashCode(): Int = spans.hashCode()
}
