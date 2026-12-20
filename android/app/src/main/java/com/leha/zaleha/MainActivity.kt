package com.leha.zaleha

import android.Manifest
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels
import androidx.biometric.BiometricManager
import androidx.biometric.BiometricPrompt
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import androidx.fragment.app.FragmentActivity
import com.leha.zaleha.notify.Notifier
import com.leha.zaleha.ui.AppVM
import com.leha.zaleha.ui.Screen
import com.leha.zaleha.ui.screens.*
import com.leha.zaleha.ui.theme.ZaTheme

class MainActivity : FragmentActivity() {
    private val vm: AppVM by viewModels()

    private val notifPermission = registerForActivityResult(ActivityResultContracts.RequestPermission()) {}

    override fun onCreate(savedInstanceState: Bundle?) {
        // Blue Zalo-style header sits under the status bar: always light status icons.
        enableEdgeToEdge(statusBarStyle = androidx.activity.SystemBarStyle.dark(android.graphics.Color.TRANSPARENT))
        super.onCreate(savedInstanceState)
        if (Build.VERSION.SDK_INT >= 33 &&
            ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS) != android.content.pm.PackageManager.PERMISSION_GRANTED
        ) notifPermission.launch(Manifest.permission.POST_NOTIFICATIONS)
        handleIntent(intent)
        val reduceMotion = Settings.Global.getFloat(contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f) == 0f
        setContent {
            // "Che màn hình khi rời app": blank in Recents, no screenshots.
            val secure = vm.settings["secure_screen"] == "1"
            androidx.compose.runtime.LaunchedEffect(secure) {
                if (secure) window.addFlags(android.view.WindowManager.LayoutParams.FLAG_SECURE)
                else window.clearFlags(android.view.WindowManager.LayoutParams.FLAG_SECURE)
            }
            ZaTheme(vm.settings) {
                Surface(color = MaterialTheme.colorScheme.background, modifier = Modifier.fillMaxSize()) {
                    Root(vm, reduceMotion, ::biometric)
                }
            }
        }
    }

    override fun onResume() {
        super.onResume()
        vm.onResume()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handleIntent(intent)
    }

    private fun handleIntent(i: Intent?) {
        val acc = i?.getStringExtra(Notifier.EXTRA_ACC) ?: return
        val conv = i.getStringExtra(Notifier.EXTRA_CONV)
        val crm = i.getStringExtra(Notifier.EXTRA_CRM)
        i.removeExtra(Notifier.EXTRA_ACC)
        i.removeExtra(Notifier.EXTRA_CRM)
        if (crm != null) vm.openCrm(acc, crm) else vm.openFromNotification(acc, conv)
    }

    /** Show the system biometric prompt; calls back with success. */
    fun biometric(title: String, onResult: (Boolean) -> Unit) {
        val can = BiometricManager.from(this).canAuthenticate(BiometricManager.Authenticators.BIOMETRIC_WEAK)
        if (can != BiometricManager.BIOMETRIC_SUCCESS) {
            vm.toast("Thiết bị chưa cài vân tay/khuôn mặt")
            onResult(false)
            return
        }
        val prompt = BiometricPrompt(this, ContextCompat.getMainExecutor(this), object : BiometricPrompt.AuthenticationCallback() {
            override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) = onResult(true)
            override fun onAuthenticationError(errorCode: Int, errString: CharSequence) = onResult(false)
        })
        prompt.authenticate(
            BiometricPrompt.PromptInfo.Builder()
                .setTitle(title)
                .setNegativeButtonText("Dùng mã PIN")
                .setAllowedAuthenticators(BiometricManager.Authenticators.BIOMETRIC_WEAK)
                .build()
        )
    }
}

typealias Bio = (String, (Boolean) -> Unit) -> Unit

@Composable
fun Root(vm: AppVM, reduceMotion: Boolean, bio: Bio) {
    val snackbar = remember { SnackbarHostState() }
    LaunchedEffect(Unit) { vm.toast.collect { snackbar.showSnackbar(it) } }

    Scaffold(
        snackbarHost = { SnackbarHost(snackbar) },
        contentWindowInsets = WindowInsets(0),
        containerColor = MaterialTheme.colorScheme.background,
    ) { pad ->
        Column(Modifier.padding(pad).fillMaxSize()) {
          // Status-bar strip in header colour; screens below only pad the remaining sides.
          Spacer(Modifier.fillMaxWidth().background(com.leha.zaleha.ui.components.headerColor()).windowInsetsTopHeight(WindowInsets.safeDrawing))
          Box(Modifier.weight(1f).fillMaxWidth().consumeWindowInsets(WindowInsets.safeDrawing.only(WindowInsetsSides.Top))) {
            when {
                vm.initError != null -> Box(Modifier.fillMaxSize().padding(24.dp), contentAlignment = Alignment.Center) {
                    Text("Không khởi động được: ${vm.initError}")
                }
                !vm.ready -> Box(Modifier.fillMaxSize().safeDrawingPadding()) { com.leha.zaleha.ui.components.SkeletonList() }
                vm.appLocked -> AppLockGate(vm, bio)
                vm.accounts.isEmpty() -> LoginScreen(vm, onBack = null)
                vm.isLocked(vm.active) -> LockScreen(vm, vm.active!!, bio)
                else -> { AutoUpdateNotice(vm, snackbar); NavHost(vm, reduceMotion, bio) }
            }
          }
        }
    }
}

@Composable
private fun NavHost(vm: AppVM, reduceMotion: Boolean, bio: Bio) {
    val holder = rememberSaveableStateHolder()
    BackHandler(enabled = vm.stack.size > 1) { vm.pop() }
    val top = vm.stack.last()
    AnimatedContent(
        targetState = top,
        transitionSpec = {
            if (reduceMotion) fadeIn(tween(0)) togetherWith fadeOut(tween(0))
            else if (vm.navForward) (slideInHorizontally(tween(220)) { it / 3 } + fadeIn(tween(220))) togetherWith fadeOut(tween(150))
            else (slideInHorizontally(tween(220)) { -it / 3 } + fadeIn(tween(220))) togetherWith fadeOut(tween(150))
        },
        label = "nav",
    ) { screen ->
        holder.SaveableStateProvider(screen.toString()) {
            Box(Modifier.fillMaxSize().safeDrawingPadding()) {
                when (screen) {
                    Screen.Home -> HomeScreen(vm)
                    is Screen.Chat -> ChatScreen(vm, screen)
                    is Screen.Search -> SearchScreen(vm, screen)
                    Screen.Settings -> SettingsScreen(vm)
                    Screen.Appearance -> AppearanceScreen(vm)
                    is Screen.Privacy -> PrivacyScreen(vm, screen.acc, bio)
                    Screen.Storage -> StorageScreen(vm)
                    is Screen.Friends -> FriendsScreen(vm, screen.acc)
                    Screen.Update -> UpdateScreen(vm)
                    Screen.AddAccount -> LoginScreen(vm, onBack = { vm.pop() })
                    is Screen.Hidden -> HiddenScreen(vm, screen.acc)
                    Screen.AccountsSettings -> AccountsSettingsScreen(vm)
                    Screen.Developer -> DeveloperScreen(vm)
                    Screen.About -> AboutScreen(vm)
                    is Screen.Crm -> CrmScreen(vm, screen.acc, screen.tab)
                    is Screen.CrmTemplate -> TemplateEditorScreen(vm, screen.acc, screen.id)
                    is Screen.CrmJob -> JobEditorScreen(vm, screen.acc, screen.id)
                    is Screen.Contacts -> ContactsScreen(vm, screen.acc)
                    Screen.AppLockSettings -> AppLockSettingsScreen(vm, bio)
                    Screen.NotifySettings -> NotifySettingsScreen(vm)
                    Screen.SyncSettings -> SyncSettingsScreen(vm)
                    is Screen.RecallLog -> RecallLogScreen(vm, screen.acc)
                    Screen.Backup -> BackupScreen(vm)
                    is Screen.ConvInfo -> ConvInfoScreen(vm, screen)
                    is Screen.Extensions -> ExtensionsScreen(vm, screen.acc)
                    is Screen.ExtEdit -> ExtEditScreen(vm, screen)
                    Screen.Unanswered -> UnansweredScreen(vm)
                    is Screen.Broadcast -> BroadcastScreen(vm, screen.acc)
                    is Screen.AiSettings -> AiSettingsScreen(vm, screen.acc)
                    Screen.MaskSettings -> MaskSettingsScreen(vm)
                    is Screen.AiHub -> AiHubScreen(vm, screen.acc)
                    is Screen.AiLabels -> AiLabelScreen(vm, screen.acc)
                    is Screen.AiReceipt -> AiReceiptScreen(vm, screen.acc)
                    is Screen.QuickReplies -> QuickRepliesScreen(vm, screen.acc)
                    is Screen.Reminders -> RemindersScreen(vm, screen.acc)
                    is Screen.Pipeline -> PipelineScreen(vm, screen.acc)
                    is Screen.BulkFriend -> BulkFriendScreen(vm, screen.acc, screen.uids)
                    is Screen.GroupMembers -> GroupMembersScreen(vm, screen.acc, screen.conv, screen.title)
                    is Screen.ProTools -> ProToolsScreen(vm, screen.acc)
                    is Screen.CrmHub -> CrmHubScreen(vm, screen.acc)
                    is Screen.ToolsHub -> ToolsHubScreen(vm, screen.acc)
                }
            }
        }
    }
}
