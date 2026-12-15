package com.leha.zaleha.desktop

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Computer
import androidx.compose.material.icons.outlined.ContentCopy
import androidx.compose.material.icons.outlined.Delete
import androidx.compose.material.icons.outlined.Laptop
import androidx.compose.material.icons.outlined.Refresh
import androidx.compose.material.icons.outlined.Wifi
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.leha.zaleha.ui.components.SectionTitle
import com.leha.zaleha.ui.components.SettingRow
import com.leha.zaleha.ui.components.SimpleTopBar
import com.leha.zaleha.ui.components.SwitchRow
import kotlinx.coroutines.delay
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/**
 * "Đồng bộ với máy tính": pair ZaLEHA-Desktop.exe with this phone.
 * The phone keeps the Zalo session; the computer mirrors it over Wi-Fi/LAN
 * realtime, so there is no second Zalo web login fighting this phone.
 *
 * Opened as a full-screen overlay from Settings (worker A4 may not edit the
 * navigation files AppVM.kt / MainActivity.kt).
 */
@Composable
fun DesktopPairingScreen(onBack: () -> Unit) {
    val ctx = LocalContext.current
    val clipboard = LocalClipboardManager.current
    val state by DesktopSync.state.collectAsState()
    var now by remember { mutableLongStateOf(System.currentTimeMillis()) }
    var revokeTarget by remember { mutableStateOf<PairedDevice?>(null) }
    var copied by remember { mutableStateOf<String?>(null) }

    LaunchedEffect(Unit) {
        DesktopSync.ensureRunning(ctx)
        while (true) {
            now = System.currentTimeMillis()
            delay(1_000)
        }
    }

    Column(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background)) {
        SimpleTopBar("Đồng bộ với máy tính", onBack)
        Column(Modifier.verticalScroll(rememberScrollState())) {
            Text(
                "Nhắn tin Zalo trên máy tính bằng ZaLEHA-Desktop.exe. Điện thoại này giữ " +
                    "phiên đăng nhập Zalo, máy tính đồng bộ realtime qua cùng mạng Wi-Fi — " +
                    "không cần đăng nhập Zalo trên máy tính, không bị đá phiên.",
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(horizontal = 20.dp, vertical = 12.dp),
            )
            SwitchRow(
                Icons.Outlined.Laptop,
                "Bật đồng bộ máy tính",
                when {
                    !state.enabled -> "Đang tắt. Bật để ghép nối máy tính."
                    state.running && state.connectedDevices > 0 ->
                        "Đang bật · ${state.connectedDevices} máy tính đang kết nối"
                    state.running -> "Đang bật · chờ máy tính kết nối"
                    else -> state.error ?: "Đang khởi động…"
                },
                state.enabled,
            ) { on -> DesktopSync.setEnabled(ctx, on) }

            if (state.enabled) {
                SectionTitle("Địa chỉ của điện thoại này")
                if (state.ips.isEmpty()) {
                    Text(
                        "Chưa thấy địa chỉ Wi-Fi. Hãy kết nối điện thoại vào Wi-Fi rồi mở lại màn hình này.",
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.error,
                        modifier = Modifier.padding(horizontal = 20.dp, vertical = 8.dp),
                    )
                } else {
                    state.ips.forEach { ip ->
                        val addr = "$ip:${state.port}"
                        SettingRow(
                            Icons.Outlined.Wifi,
                            addr,
                            if (copied == addr) "Đã sao chép" else "Nhập địa chỉ này vào ZaLEHA Desktop · chạm để sao chép",
                            onClick = {
                                clipboard.setText(AnnotatedString(addr))
                                copied = addr
                            },
                        ) {
                            androidx.compose.material3.Icon(
                                Icons.Outlined.ContentCopy, null,
                                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                }

                SectionTitle("Ghép nối máy tính mới")
                val code = state.pairCode?.takeIf { now < state.pairCodeExpiresAt }
                if (code != null) {
                    val remainSec = ((state.pairCodeExpiresAt - now) / 1000).coerceAtLeast(0)
                    Column(
                        Modifier
                            .padding(horizontal = 20.dp, vertical = 8.dp)
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(16.dp))
                            .background(MaterialTheme.colorScheme.surfaceVariant)
                            .padding(20.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                        Text(
                            "Nhập mã này trên máy tính",
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        Spacer(Modifier.height(8.dp))
                        Text(
                            code.chunked(3).joinToString(" "),
                            fontSize = 40.sp,
                            fontWeight = FontWeight.Bold,
                            letterSpacing = 4.sp,
                        )
                        Spacer(Modifier.height(4.dp))
                        Text(
                            "Mã hết hạn sau ${remainSec / 60}:${"%02d".format(remainSec % 60)} · chỉ dùng một lần",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    Row(Modifier.padding(horizontal = 20.dp)) {
                        OutlinedButton(onClick = { DesktopSync.newPairCode(ctx) }) {
                            androidx.compose.material3.Icon(Icons.Outlined.Refresh, null)
                            Spacer(Modifier.padding(horizontal = 4.dp))
                            Text("Tạo mã mới")
                        }
                        Spacer(Modifier.padding(horizontal = 6.dp))
                        TextButton(onClick = { DesktopSync.cancelPairCode(ctx) }) { Text("Huỷ mã") }
                    }
                } else {
                    Text(
                        "Mở ZaLEHA-Desktop.exe trên máy tính (cùng Wi-Fi), bấm nút dưới đây để lấy mã 6 số rồi nhập vào máy tính.",
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.padding(horizontal = 20.dp, vertical = 8.dp),
                    )
                    Button(
                        onClick = { DesktopSync.newPairCode(ctx) },
                        modifier = Modifier.padding(horizontal = 20.dp),
                    ) { Text("Tạo mã ghép nối") }
                }

                SectionTitle("Máy tính đã ghép nối")
                if (state.devices.isEmpty()) {
                    Text(
                        "Chưa có máy tính nào. Sau khi ghép nối, máy tính sẽ tự kết nối lại mỗi lần mở ZaLEHA Desktop.",
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.padding(horizontal = 20.dp, vertical = 8.dp),
                    )
                } else {
                    val fmt = remember { SimpleDateFormat("dd/MM/yyyy HH:mm", Locale("vi", "VN")) }
                    state.devices.forEach { d ->
                        SettingRow(
                            Icons.Outlined.Computer,
                            d.name,
                            "Ghép nối ${fmt.format(Date(d.pairedAt))}" +
                                if (d.lastSeen > 0) " · thấy lần cuối ${fmt.format(Date(d.lastSeen))}" else "",
                            onClick = null,
                        ) {
                            TextButton(onClick = { revokeTarget = d }) {
                                androidx.compose.material3.Icon(Icons.Outlined.Delete, null)
                                Spacer(Modifier.padding(horizontal = 2.dp))
                                Text("Thu hồi")
                            }
                        }
                    }
                }

                Spacer(Modifier.height(16.dp))
                Text(
                    "Lưu ý: điện thoại và máy tính phải cùng mạng Wi-Fi/LAN. Tài khoản đang khoá " +
                        "bằng PIN trên điện thoại sẽ không hiện nội dung trên máy tính cho tới khi mở khoá. " +
                        "Hội thoại ẩn không bao giờ hiện trên máy tính. Tắt công tắc ở trên để ngắt toàn bộ kết nối.",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(horizontal = 20.dp),
                )
                Spacer(Modifier.height(32.dp))
            }
        }
    }

    revokeTarget?.let { d ->
        AlertDialog(
            onDismissRequest = { revokeTarget = null },
            title = { Text("Thu hồi máy tính này?") },
            text = { Text("\"${d.name}\" sẽ bị ngắt kết nối ngay và phải ghép nối lại bằng mã mới nếu muốn dùng tiếp.") },
            confirmButton = {
                TextButton(onClick = {
                    DesktopSync.revoke(ctx, d.id)
                    revokeTarget = null
                }) { Text("Thu hồi") }
            },
            dismissButton = {
                TextButton(onClick = { revokeTarget = null }) { Text("Huỷ") }
            },
        )
    }
}
