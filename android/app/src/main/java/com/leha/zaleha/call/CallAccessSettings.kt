package com.leha.zaleha.call

import android.app.NotificationManager
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Call
import androidx.compose.material.icons.outlined.CheckCircle
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.core.app.NotificationManagerCompat
import com.leha.zaleha.ui.screens.CALL_LIMIT_TEXT
import com.leha.zaleha.ui.screens.isZaloInstalled
import kotlinx.coroutines.delay

/**
 * Settings guidance for incoming-call awareness. Coordinator: place this
 * card in Settings (e.g. under the sync/notification section) with
 * `ZaloCallAccessCard()` — it is self-contained and re-checks the grant
 * while visible, so returning from system Settings updates it live.
 *
 * Notification access is a powerful, user-granted permission: the text
 * says exactly what it is used for (official Zalo call notifications only)
 * and the honest calling limit, before the user taps through.
 */
@Composable
fun ZaloCallAccessCard(modifier: Modifier = Modifier) {
    val ctx = LocalContext.current
    var granted by remember { mutableStateOf(false) }
    var fullScreenOk by remember { mutableStateOf(true) }
    val zaloInstalled = remember { isZaloInstalled(ctx) }
    LaunchedEffect(Unit) {
        while (true) {
            granted = NotificationManagerCompat.getEnabledListenerPackages(ctx)
                .contains(ctx.packageName)
            fullScreenOk = if (Build.VERSION.SDK_INT >= 34) {
                ctx.getSystemService(NotificationManager::class.java)
                    ?.canUseFullScreenIntent() ?: true
            } else {
                true
            }
            delay(1_500)
        }
    }
    Card(modifier.fillMaxWidth()) {
        Column(
            Modifier.padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Icon(Icons.Outlined.Call, contentDescription = null)
                Spacer(Modifier.size(10.dp))
                Text(
                    "Báo cuộc gọi Zalo đến",
                    style = MaterialTheme.typography.titleMedium,
                    fontWeight = FontWeight.Bold,
                    modifier = Modifier.weight(1f),
                )
                if (granted) {
                    Icon(
                        Icons.Outlined.CheckCircle,
                        contentDescription = null,
                        tint = Color(0xFF1B8A4A),
                        modifier = Modifier.size(20.dp),
                    )
                    Spacer(Modifier.size(6.dp))
                    Text("Đã bật", color = Color(0xFF1B8A4A), fontWeight = FontWeight.SemiBold)
                } else {
                    Text(
                        "Chưa bật",
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        fontWeight = FontWeight.SemiBold,
                    )
                }
            }
            Text(
                "Khi có người gọi Zalo, ZaLEHA hiện banner báo cuộc gọi đến " +
                    "(tên người gọi, gọi thoại/video) và nút mở Zalo để nghe. " +
                    "Để làm vậy, ZaLEHA cần quyền \"Truy cập thông báo\" và chỉ " +
                    "đọc thông báo cuộc gọi của app Zalo chính thức — không đọc " +
                    "tin nhắn hay thông báo của app khác.",
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            if (!zaloInstalled) {
                Text(
                    "Chưa cài Zalo chính thức trên máy này — cài Zalo để nghe/gọi.",
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.error,
                )
            }
            Button(
                onClick = {
                    runCatching {
                        ctx.startActivity(
                            Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS)
                                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                        )
                    }
                },
                modifier = Modifier.fillMaxWidth(),
            ) {
                Text(if (granted) "Mở cài đặt quyền thông báo" else "Bật quyền truy cập thông báo")
            }
            if (granted && !fullScreenOk) {
                Text(
                    "Máy đang chặn hiện toàn màn hình khi có cuộc gọi đến " +
                        "(Android 14+). Bật thêm quyền này để banner hiện cả khi khoá máy.",
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                OutlinedButton(
                    onClick = {
                        runCatching {
                            ctx.startActivity(
                                Intent(
                                    Settings.ACTION_MANAGE_APP_USE_FULL_SCREEN_INTENT,
                                    Uri.parse("package:${ctx.packageName}"),
                                ).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                            )
                        }
                    },
                    modifier = Modifier.fillMaxWidth(),
                ) { Text("Cho phép hiện toàn màn hình khi có cuộc gọi") }
            }
            Spacer(Modifier.height(2.dp))
            Text(
                CALL_LIMIT_TEXT,
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}
