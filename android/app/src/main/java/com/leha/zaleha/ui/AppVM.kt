package com.leha.zaleha.ui

import android.app.Application
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.leha.zaleha.UiState
import com.leha.zaleha.ZaLehaApp
import com.leha.zaleha.core.Account
import com.leha.zaleha.core.Core
import com.leha.zaleha.core.CoreBoot
import com.leha.zaleha.core.Native
import com.leha.zaleha.core.jo
import com.leha.zaleha.core.map
import com.leha.zaleha.notify.Notifier
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject

sealed interface Screen {
    data object Home : Screen
    data class Chat(val acc: String, val conv: String, val title: String) : Screen
    data class Search(val acc: String, val conv: String? = null, val convTitle: String? = null) : Screen
    data object Settings : Screen
    data object Appearance : Screen
    data class Privacy(val acc: String) : Screen
    data object Storage : Screen
    data class Friends(val acc: String) : Screen
    data object Update : Screen
    data object AddAccount : Screen
    data class Hidden(val acc: String) : Screen
    data object AccountsSettings : Screen
    data object Developer : Screen
    data object About : Screen
    data object AppLockSettings : Screen
    data object NotifySettings : Screen
    data object SyncSettings : Screen
    data class RecallLog(val acc: String) : Screen
    data class Crm(val acc: String, val tab: String? = null) : Screen
    data class CrmTemplate(val acc: String, val id: String?) : Screen
    data class CrmJob(val acc: String, val id: String?) : Screen
    data class Contacts(val acc: String) : Screen
    data object Backup : Screen
    data class ConvInfo(val acc: String, val conv: String, val title: String) : Screen
    data class Extensions(val acc: String) : Screen
    data class ExtEdit(val acc: String, val id: String?, val tpl: Int?) : Screen
    data object Unanswered : Screen
    data class Broadcast(val acc: String) : Screen
    data class AiSettings(val acc: String) : Screen
    data object MaskSettings : Screen
    data class AiHub(val acc: String) : Screen
    data class AiLabels(val acc: String) : Screen
    data class AiReceipt(val acc: String) : Screen
    data class QuickReplies(val acc: String) : Screen
    data class Reminders(val acc: String) : Screen
    data class Pipeline(val acc: String) : Screen
    data class BulkFriend(val acc: String, val uids: List<String> = emptyList()) : Screen
    data class GroupMembers(val acc: String, val conv: String, val title: String) : Screen
    data class ProTools(val acc: String) : Screen
    data class CrmHub(val acc: String) : Screen
    data class ToolsHub(val acc: String) : Screen
}

/** App-wide UI state: accounts, navigation stack, theme, locks. */
class AppVM(app: Application) : AndroidViewModel(app) {
    var ready by mutableStateOf(false); private set
    var initError by mutableStateOf<String?>(null); private set
    var accounts by mutableStateOf<List<Account>>(emptyList()); private set
    var maxAccounts by mutableStateOf(5); private set
    var activeId by mutableStateOf<String?>(null); private set
    val settings = mutableStateMapOf<String, String>()
    init { UiPrefs.settings = settings }
    val stack = mutableStateListOf<Screen>(Screen.Home)
    var navForward by mutableStateOf(true); private set
    /** Accounts unlocked (PIN/biometric) during this foreground session. */
    val unlocked = mutableStateMapOf<String, Boolean>()

    private val _toast = MutableSharedFlow<String>(extraBufferCapacity = 8)
    val toast: SharedFlow<String> = _toast
    private val refreshCh = Channel<Unit>(Channel.CONFLATED)

    private var bgStarted = false
    val active: Account? get() = accounts.firstOrNull { it.id == activeId }
    val vault get() = getApplication<ZaLehaApp>().vault

    init {
        viewModelScope.launch {
            try {
                withContext(Dispatchers.IO) { CoreBoot.ensure(getApplication()) }
                loadSettings()
                refreshAccounts()
                ready = true
            } catch (t: Throwable) {
                initError = t.message ?: "Không khởi động được"
            }
        }
        viewModelScope.launch {
            Core.events.collect { e ->
                when (e.optString("type")) {
                    "accounts_changed", "unread", "account_state" -> refreshCh.trySend(Unit)
                    "account_error" -> toast(e.optString("error"))
                }
            }
        }
        viewModelScope.launch {
            for (u in refreshCh) {
                refreshAccounts()
                kotlinx.coroutines.delay(250)
            }
        }
    }

    fun toast(msg: String) {
        _toast.tryEmit(msg)
    }

    suspend fun refreshAccounts() {
        runCatching {
            val r = Core.obj("accounts.list")
            accounts = r.getJSONArray("accounts").map { Account.from(it) }
            maxAccounts = r.optInt("max", 5)
            activeId = if (r.isNull("active")) null else r.optString("active")
            UiState.lockedAccounts = accounts.filter { it.locked }.map { it.id }.toSet()
        }
        if (accounts.isNotEmpty() && !bgStarted) {
            bgStarted = true
            com.leha.zaleha.service.SyncService.start(getApplication())
        }
    }

    private suspend fun loadSettings() {
        runCatching {
            val s = Core.obj("settings.get")
            settings.clear()
            s.keys().forEach { k -> settings[k] = s.get(k).toString() }
        }
    }

    fun setSetting(key: String, value: String) {
        settings[key] = value
        viewModelScope.launch { runCatching { Core.call("settings.set", jo("key" to key, "value" to value)) } }
    }

    fun switchAccount(id: String) {
        if (id == activeId) return
        activeId = id
        viewModelScope.launch {
            runCatching { Core.call("accounts.switch", jo("acc" to id)) }.onFailure { toast(it.message ?: "") }
        }
    }

    /** Whole-app lock state (PIN in [com.leha.zaleha.security.AppLock]). */
    var appLocked by mutableStateOf(com.leha.zaleha.security.AppLock.enabled(getApplication())); private set
    fun unlockApp() { appLocked = false }
    fun refreshAppLock() { if (!com.leha.zaleha.security.AppLock.enabled(getApplication())) appLocked = false }

    fun isLocked(acc: Account?): Boolean = acc != null && acc.locked && unlocked[acc.id] != true

    /** Re-lock accounts after the app was in background for more than 60 s. */
    fun onResume() {
        // Keep-alive: re-start the foreground service if it was killed while away.
        if (accounts.isNotEmpty()) com.leha.zaleha.service.SyncService.start(getApplication())
        viewModelScope.launch { com.leha.zaleha.backup.BackupManager.autoIfDue(getApplication()) }
        if (UiState.backgroundedAt > 0 && System.currentTimeMillis() - UiState.backgroundedAt > 60_000) {
            unlocked.clear()
            if (com.leha.zaleha.security.AppLock.enabled(getApplication())) appLocked = true
        }
    }

    fun push(s: Screen) {
        navForward = true
        stack.add(s)
    }

    fun pop(): Boolean {
        if (stack.size <= 1) return false
        navForward = false
        stack.removeAt(stack.lastIndex)
        return true
    }

    fun resetTo(s: Screen) {
        navForward = true
        stack.clear()
        stack.add(Screen.Home)
        if (s != Screen.Home) stack.add(s)
    }

    fun openChat(acc: String, conv: String, title: String) {
        if (acc != activeId) switchAccount(acc)
        val top = stack.lastOrNull()
        if (top is Screen.Chat && top.acc == acc && top.conv == conv) return
        if (top is Screen.Chat) stack.removeAt(stack.lastIndex)
        push(Screen.Chat(acc, conv, title))
    }

    /** Notification tap: switch to the right account and open the conversation. */
    fun openFromNotification(acc: String?, conv: String?) {
        if (acc == null || conv == null) return
        viewModelScope.launch {
            val c = runCatching { Core.obj("conv.get", jo("acc" to acc, "conv" to conv)) }.getOrNull()
            resetTo(Screen.Home)
            openChat(acc, conv, c?.optString("title") ?: "")
        }
    }

    /** CRM notification tap: switch account and open the CRM screen on a tab. */
    fun openCrm(acc: String, tab: String?) {
        if (accounts.isNotEmpty() && accounts.none { it.id == acc }) return
        switchAccount(acc)
        resetTo(Screen.Home)
        push(Screen.Crm(acc, tab))
    }
}
