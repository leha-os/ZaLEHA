package com.leha.zaleha.media

import android.content.Context
import android.media.AudioAttributes
import android.media.MediaPlayer
import android.media.MediaRecorder
import android.os.Build
import java.io.File

/** Records voice notes as AAC in an .m4a container: the format Zalo itself sends and plays. */
class VoiceRecorder(private val ctx: Context) {
    private var rec: MediaRecorder? = null
    private var file: File? = null
    private var started = 0L
    val mime: String = "audio/mp4"
    val startedAt: Long get() = started

    fun start(): Boolean = runCatching {
        val dir = File(ctx.cacheDir, "up").apply { mkdirs() }
        val f = File(dir, "voice_${System.currentTimeMillis()}.m4a")
        val r = if (Build.VERSION.SDK_INT >= 31) MediaRecorder(ctx) else @Suppress("DEPRECATION") MediaRecorder()
        r.setAudioSource(MediaRecorder.AudioSource.MIC)
        r.setOutputFormat(MediaRecorder.OutputFormat.MPEG_4)
        r.setAudioEncoder(MediaRecorder.AudioEncoder.AAC)
        r.setAudioChannels(1)
        r.setAudioEncodingBitRate(64000)
        r.setAudioSamplingRate(44100)
        r.setOutputFile(f.absolutePath)
        r.prepare()
        r.start()
        rec = r
        file = f
        started = System.currentTimeMillis()
        true
    }.getOrElse { rec?.runCatching { release() }; rec = null; false }

    val isRecording: Boolean get() = rec != null

    /** Returns (file, durationMs) or null when too short / failed / cancelled. */
    fun stop(cancel: Boolean = false): Pair<File, Long>? {
        val r = rec ?: return null
        rec = null
        val dur = System.currentTimeMillis() - started
        val ok = runCatching { r.stop() }.isSuccess
        r.release()
        val f = file ?: return null
        if (cancel || !ok || dur < 800 || f.length() < 1000) {
            f.delete()
            return null
        }
        return f to dur
    }
}

object VoicePlayer {
    private var player: MediaPlayer? = null
    var playingId: String? = null
        private set

    /** Plays a local file; throws when the file cannot be played. */
    fun play(path: String, id: String, onDone: () -> Unit) {
        stop()
        val p = MediaPlayer()
        try {
            p.setAudioAttributes(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_SPEECH).build())
            p.setDataSource(path)
            p.setOnCompletionListener { stop(); onDone() }
            p.setOnErrorListener { _, _, _ -> stop(); onDone(); true }
            p.prepare()
            p.start()
        } catch (e: Exception) {
            p.release()
            throw e
        }
        player = p
        playingId = id
    }

    fun position(): Int = runCatching { player?.currentPosition ?: 0 }.getOrDefault(0)
    fun duration(): Int = runCatching { player?.duration ?: 0 }.getOrDefault(0)

    fun stop() {
        player?.runCatching { stop(); release() }
        player = null
        playingId = null
    }
}
