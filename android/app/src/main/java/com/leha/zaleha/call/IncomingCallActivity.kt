package com.leha.zaleha.call

import android.os.Build
import android.os.Bundle
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Call
import androidx.compose.material.icons.outlined.CallEnd
import androidx.compose.material.icons.outlined.Videocam
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import com.leha.zaleha.ui.screens.openZaloApp
import com.leha.zaleha.ui.theme.ZaTheme

/**
 * Heads-up / full-screen banner for an incoming Zalo call, shown over the
 * lock screen when the system allows it. This screen never rings and never
 * carries audio/video: "Mở Zalo để nghe" fires Zalo's own notification
 * intent, "Từ chối" exists only when Zalo's notification offers that
 * action, and "Ẩn" merely hides this banner (the call keeps ringing in
 * Zalo). The banner closes itself when Zalo's notification goes away
 * (answered, declined, or timed out).
 *
 * Coordinator: register in AndroidManifest.xml (see A3 report).
 */
class IncomingCallActivity : ComponentActivity() {

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (Build.VERSION.SDK_INT >= 27) {
            setShowWhenLocked(true)
            setTurnScreenOn(true)
        } else {
            @Suppress("DEPRECATION")
            window.addFlags(
                WindowManager.LayoutParams.FLAG_SHOW_WHEN_LOCKED or
                    WindowManager.LayoutParams.FLAG_TURN_SCREEN_ON,
            )
        }
        setContent {
            ZaTheme(emptyMap()) {
                val call by IncomingCallState.current.collectAsState()
                LaunchedEffect(call) {
                    if (call == null) finish()
                }
                Surface(color = MaterialTheme.colorScheme.background, modifier = Modifier.fillMaxSize()) {
                    val c = call ?: return@Surface
                    Column(
                        Modifier.fillMaxSize().padding(28.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.Center,
                    ) {
                        val avatar = c.avatar
                        if (avatar != null) {
                            Image(
                                bitmap = avatar.asImageBitmap(),
                                contentDescription = null,
                                contentScale = ContentScale.Crop,
                                modifier = Modifier.size(104.dp).clip(CircleShape),
                            )
                        } else {
                            Box(
                                Modifier.size(104.dp).clip(CircleShape)
                                    .background(MaterialTheme.colorScheme.primaryContainer),
                                contentAlignment = Alignment.Center,
                            ) {
                                Text(
                                    c.caller.trim().take(1).uppercase().ifBlank { "Z" },
                                    style = MaterialTheme.typography.displayMedium,
                                    color = MaterialTheme.colorScheme.onPrimaryContainer,
                                    fontWeight = FontWeight.Bold,
                                )
                            }
                        }
                        Spacer(Modifier.height(20.dp))
                        Text(
                            c.caller,
                            style = MaterialTheme.typography.headlineMedium,
                            fontWeight = FontWeight.Bold,
                            textAlign = TextAlign.Center,
                        )
                        Spacer(Modifier.height(6.dp))
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Icon(
                                if (c.video) Icons.Outlined.Videocam else Icons.Outlined.Call,
                                contentDescription = null,
                                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                            Spacer(Modifier.size(8.dp))
                            Text(
                                if (c.video) "Cuộc gọi video Zalo đến" else "Cuộc gọi Zalo đến",
                                style = MaterialTheme.typography.titleMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        Spacer(Modifier.height(8.dp))
                        Text(
                            "Nghe trong Zalo chính thức — ZaLEHA chỉ báo cuộc gọi đến.",
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            textAlign = TextAlign.Center,
                        )
                        Spacer(Modifier.height(36.dp))
                        Button(
                            onClick = {
                                val opened = c.openIntent?.let {
                                    runCatching { it.send(); true }.getOrDefault(false)
                                } ?: false
                                if (!opened) openZaloApp(this@IncomingCallActivity)
                                finish()
                            },
                            modifier = Modifier.fillMaxWidth().height(54.dp),
                        ) {
                            Icon(Icons.Outlined.Call, contentDescription = null)
                            Spacer(Modifier.size(10.dp))
                            Text("Mở Zalo để nghe", style = MaterialTheme.typography.titleMedium)
                        }
                        if (c.declineIntent != null) {
                            Spacer(Modifier.height(12.dp))
                            OutlinedButton(
                                onClick = {
                                    runCatching { c.declineIntent.send() }
                                    finish()
                                },
                                modifier = Modifier.fillMaxWidth().height(50.dp),
                            ) {
                                Icon(
                                    Icons.Outlined.CallEnd,
                                    contentDescription = null,
                                    tint = MaterialTheme.colorScheme.error,
                                )
                                Spacer(Modifier.size(10.dp))
                                Text("Từ chối", color = MaterialTheme.colorScheme.error)
                            }
                        }
                        Spacer(Modifier.height(8.dp))
                        TextButton(onClick = { finish() }) {
                            Text("Ẩn (cuộc gọi vẫn đổ chuông trong Zalo)")
                        }
                    }
                }
            }
        }
    }
}
