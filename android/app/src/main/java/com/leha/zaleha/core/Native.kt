package com.leha.zaleha.core

/** Thin JNI bridge to the Rust core. No logic here. */
object Native {
    init {
        System.loadLibrary("zaleha_core")
    }

    external fun init(dataDir: String, masterKeyHex: String, keysJson: String): String
    external fun call(method: String, argsJson: String): String
    external fun nextEvent(timeoutMs: Int): String?
    external fun mediaBytes(acc: String, mediaId: String, thumb: Boolean): ByteArray?
}
