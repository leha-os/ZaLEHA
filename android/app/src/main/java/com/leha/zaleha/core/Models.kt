package com.leha.zaleha.core

import androidx.compose.runtime.Immutable
import org.json.JSONObject

@Immutable
data class Account(
    val id: String,
    val name: String,
    val label: String,
    val phone: String,
    val avatar: String,
    val muted: Boolean,
    val state: Int,
    val unread: Int,
    val locked: Boolean,
    val bio: Boolean,
    val active: Boolean,
    val broken: Boolean,
) {
    companion object {
        fun from(o: JSONObject) = Account(
            id = o.optString("id"),
            name = o.optString("name"),
            label = o.optString("label"),
            phone = o.optString("phone"),
            avatar = o.optString("avatar"),
            muted = o.optBoolean("muted"),
            state = o.optInt("state"),
            unread = o.optInt("unread"),
            locked = o.optBoolean("locked"),
            bio = o.optBoolean("bio"),
            active = o.optBoolean("active"),
            broken = o.optBoolean("broken"),
        )
    }
}

@Immutable
data class Conv(
    val id: String,
    val kind: Int,
    val title: String,
    val avatar: String,
    val lastTs: Long,
    val lastPreview: String,
    val unread: Int,
    val pinned: Boolean,
    val muted: Boolean,
    val hidden: Boolean,
    val folder: Int = 1,
    val mutedUntil: Long = 0,
    val acc: String? = null,
    val accLabel: String? = null,
) {
    companion object {
        fun from(o: JSONObject) = Conv(
            id = o.optString("id"),
            kind = o.optInt("kind"),
            title = o.optString("title"),
            avatar = o.optString("avatar"),
            lastTs = o.optLong("lastTs"),
            lastPreview = o.optString("lastPreview"),
            unread = o.optInt("unread"),
            pinned = o.optBoolean("pinned"),
            muted = o.optBoolean("muted"),
            hidden = o.optBoolean("hidden"),
            folder = o.optInt("folder", 1),
            mutedUntil = o.optLong("mutedUntil"),
            acc = o.optString("acc").ifEmpty { null },
            accLabel = o.optString("accLabel").ifEmpty { null },
        )
    }
}

@Immutable
data class Span(val s: Int, val e: Int, val t: String, val v: String?)

@Immutable
data class PollOption(val text: String, val votes: Int, val mine: Boolean)

@Immutable
data class Poll(val id: String, val question: String, val multi: Boolean, val voters: Int, val options: List<PollOption>)

@Immutable
data class Reaction(val emoji: String, val count: Int)

@Immutable
data class MediaItem(val id: String, val w: Int, val h: Int)

@Immutable
data class LinkPreview(val url: String, val title: String, val desc: String, val host: String, val image: String = "")

@Immutable
data class Msg(
    val rowid: Long,
    val id: String,
    val conv: String,
    val sender: String,
    val senderName: String,
    val senderAvatar: String = "",
    /** Image of a real Zalo sticker (empty for emoji stickers). */
    val stickerUrl: String = "",
    val ts: Long,
    val kind: Int,
    val body: String,
    val spans: List<Span>,
    val replyId: String?,
    val replyName: String?,
    val replyPreview: String?,
    val fwd: String?,
    val items: List<MediaItem>,
    val fileName: String?,
    val fileSize: Long,
    val mime: String?,
    val durationMs: Long,
    val preview: LinkPreview?,
    val status: Int,
    val recalled: Int,
    val mine: Boolean,
    val reactions: List<Reaction>,
    val myReaction: String?,
    val poll: Poll?,
    val pinned: Boolean,
    val acc: String? = null,
    val accLabel: String? = null,
    val convTitle: String? = null,
    val cardTitle: String = "",
    val cardDesc: String = "",
    val cardImage: String = "",
) {
    companion object {
        const val TEXT = 0
        const val IMAGE = 1
        const val FILE = 2
        const val VOICE = 3
        const val STICKER = 4
        const val POLL = 5
        const val SYSTEM = 6
        const val VIDEO = 7

        fun from(o: JSONObject): Msg {
            val fmt = o.optJSONArray("fmt")
            val spans = if (fmt == null) emptyList() else fmt.map { Span(it.optInt("s"), it.optInt("e"), it.optString("t"), it.optString("v").ifEmpty { null }) }
            val reply = o.optJSONObject("reply")
            val attach = o.optJSONObject("attach")
            // Older builds stored single received media as {"id": ...} instead of {"items": [...]}.
            val items = attach?.optJSONArray("items")?.map { MediaItem(it.optString("id"), it.optInt("w"), it.optInt("h")) }
                ?: attach?.optString("id")?.takeIf { it.isNotEmpty() }?.let { listOf(MediaItem(it, 0, 0)) }
                ?: emptyList()
            val pv = attach?.optJSONObject("preview")?.let { LinkPreview(it.optString("url"), it.optString("title"), it.optString("desc"), it.optString("host"), it.optString("image")) }
            val poll = o.optJSONObject("poll")?.let { p ->
                Poll(
                    p.optString("id"), p.optString("question"), p.optBoolean("multi"), p.optInt("voters"),
                    p.optJSONArray("options")?.map { PollOption(it.optString("text"), it.optInt("votes"), it.optBoolean("mine")) } ?: emptyList()
                )
            }
            return Msg(
                rowid = o.optLong("rowid"),
                id = o.optString("id"),
                conv = o.optString("conv"),
                sender = o.optString("sender"),
                senderName = o.optString("senderName"),
                senderAvatar = o.optString("senderAvatar"),
                stickerUrl = attach?.optJSONObject("zaloSticker")?.let { z ->
                    z.optString("url").ifEmpty { z.optLong("id").takeIf { it > 0 }?.let { "https://zalo-api.zadn.vn/api/emoticon/sticker/webpc?eid=$it&size=130" } ?: "" }
                } ?: "",
                ts = o.optLong("ts"),
                kind = o.optInt("kind"),
                body = o.optString("body"),
                spans = spans,
                replyId = reply?.optString("id"),
                replyName = reply?.optString("senderName"),
                replyPreview = reply?.optString("preview"),
                fwd = if (o.isNull("fwd")) null else o.optString("fwd"),
                items = items,
                fileName = attach?.optString("name")?.ifEmpty { null },
                fileSize = attach?.optLong("size") ?: 0,
                mime = attach?.optString("mime")?.ifEmpty { null },
                durationMs = attach?.optLong("durationMs")?.takeIf { it > 0 } ?: attach?.optLong("duration") ?: 0,
                preview = pv,
                status = o.optInt("status"),
                recalled = o.optInt("recalled"),
                mine = o.optBoolean("mine"),
                reactions = o.optJSONArray("reactions")?.map { Reaction(it.optString("e"), it.optInt("n")) } ?: emptyList(),
                myReaction = if (o.isNull("myReaction")) null else o.optString("myReaction"),
                poll = poll,
                pinned = o.optBoolean("pinned"),
                acc = o.optString("acc").ifEmpty { null },
                accLabel = o.optString("accLabel").ifEmpty { null },
                convTitle = o.optString("convTitle").ifEmpty { null },
                cardTitle = attach?.optJSONObject("card")?.optString("title") ?: "",
                cardDesc = attach?.optJSONObject("card")?.optString("desc") ?: "",
                cardImage = attach?.optJSONObject("card")?.optString("image") ?: "",
            )
        }
    }
}
