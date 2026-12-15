package com.leha.zaleha.ui.screens

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.leha.zaleha.Bio
import com.leha.zaleha.core.Account
import com.leha.zaleha.core.Core
import com.leha.zaleha.core.jo
import com.leha.zaleha.ui.AppVM
import com.leha.zaleha.ui.components.Avatar
import com.leha.zaleha.ui.components.pressable
import kotlinx.coroutines.launch

/** Per-account app lock. Other (unlocked) accounts stay reachable from here. */
@Composable
fun LockScreen(vm: AppVM, acc: Account, bio: Bio) {
    val scope = rememberCoroutineScope()
    var error by remember { mutableStateOf<String?>(null) }
    var fails by remember { mutableIntStateOf(0) }
    LaunchedEffect(acc.id) {
        error = null
        if (acc.bio) bio("Mở khoá ${acc.label}") { ok -> if (ok) vm.unlocked[acc.id] = true }
    }
    Column(Modifier.fillMaxSize().safeDrawingPadding(), horizontalAlignment = Alignment.CenterHorizontally) {
        Spacer(Modifier.height(24.dp))
        Avatar(acc.label, acc.id, 64.dp)
        Spacer(Modifier.weight(0.1f))
        PinPadBox(acc, error, bio = acc.bio, onBio = {
            bio("Mở khoá ${acc.label}") { ok -> if (ok) vm.unlocked[acc.id] = true }
        }) { pin ->
            scope.launch {
                val ok = runCatching { Core.call("pin.verify", jo("acc" to acc.id, "which" to "app", "pin" to pin)) as? Boolean }.getOrNull() == true
                if (ok) vm.unlocked[acc.id] = true else {
                    fails++
                    error = "Sai mã PIN ($fails)"
                }
            }
        }
        val others = vm.accounts.filter { it.id != acc.id }
        if (others.isNotEmpty()) {
            Text("Chuyển sang tài khoản khác", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            LazyRow(contentPadding = PaddingValues(16.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                items(others, key = { it.id }) { a ->
                    Column(Modifier.pressable(onClick = { vm.switchAccount(a.id) }), horizontalAlignment = Alignment.CenterHorizontally) {
                        Avatar(a.label, a.id, 44.dp)
                        Text(a.label.split(" ").last(), style = MaterialTheme.typography.labelSmall, maxLines = 1)
                    }
                }
            }
        }
    }
}

@Composable
private fun PinPadBox(acc: Account, error: String?, bio: Boolean, onBio: () -> Unit, onSubmit: (String) -> Unit) {
    com.leha.zaleha.ui.components.PinPad(
        title = acc.label,
        subtitle = "Tài khoản này đang được khoá",
        error = error,
        showBiometric = bio,
        onBiometric = onBio,
        onSubmit = onSubmit,
    )
}
