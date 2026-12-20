//! One `Session` per account: its own credentials, connection (socket), sync
//! queue (outbox) and encrypted database. Sessions never share state.

use crate::events::emit;
use crate::protocol::{kind, Connection, Op, OutgoingMessage, PollDef, RemoteMessage, ServerEvent, UploadFile};
use crate::storage::account_db::{AccountDb, NewMessage};
use anyhow::{anyhow, Result};
use parking_lot::{Mutex, RwLock};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::runtime::Handle;
use tokio::sync::{mpsc, Notify};

pub const OFFLINE: i64 = 0;
pub const CONNECTING: i64 = 1;
pub const ONLINE: i64 = 2;

/// Per-account privacy keys stored inside the account database.
pub mod privacy {
    pub const BLOCK_TYPING: &str = "p_block_typing";
    pub const BLOCK_DELIVERED: &str = "p_block_delivered";
    pub const BLOCK_SEEN: &str = "p_block_seen";
    pub const KEEP_RECALLED: &str = "p_keep_recalled";
    pub const LINK_PREVIEW: &str = "p_link_preview";
    pub const APP_PIN: &str = "p_app_pin";
    pub const APP_BIO: &str = "p_app_bio";
    pub const HIDDEN_PIN: &str = "p_hidden_pin";
    pub const HIDDEN_BIO: &str = "p_hidden_bio";
}

pub struct Session {
    pub id: String,
    pub uid: String,
    pub db: Arc<AccountDb>,
    conn: Arc<dyn Connection>,
    pub rt: Handle,
    pub state: AtomicI64,
    pub label: RwLock<String>,
    pub muted: AtomicBool,
    pub(crate) birthday_lock: Mutex<()>,
    pub open_conv: Mutex<Option<String>>,
    pub hidden_unlocked: AtomicBool,
    /// Latest sync status shown in the UI.
    pub sync_status: Mutex<Value>,
    /// Monotonic last-sync point (ms): never regresses when old history
    /// pages or out-of-order realtime messages arrive after newer ones.
    last_sync: Mutex<i64>,
    /// When `state` last changed (ms), for the stale-connection watchdog.
    state_since: AtomicI64,
    kick: Notify,
    stop: Notify,
    stopped: AtomicBool,
    phone_sync: AtomicBool,
    cancel_phone: AtomicBool,
    flushing: AtomicBool,
    flush_again: AtomicBool,
    /// Outbox rows currently uploading in the media lane.
    media_inflight: Mutex<std::collections::HashSet<i64>>,
}

impl Session {
    pub fn new(id: String, uid: String, db: Arc<AccountDb>, conn: Arc<dyn Connection>, rt: Handle, label: String, muted: bool) -> Arc<Self> {
        let last_sync = db.kv_get("last_sync").and_then(|v| v.parse().ok()).unwrap_or(0i64);
        Arc::new(Session {
            id,
            uid,
            db,
            conn,
            rt,
            state: AtomicI64::new(OFFLINE),
            label: RwLock::new(label),
            muted: AtomicBool::new(muted),
            birthday_lock: Mutex::new(()),
            open_conv: Mutex::new(None),
            hidden_unlocked: AtomicBool::new(false),
            sync_status: Mutex::new(json!({"phase": "connecting", "text": "Đang kết nối…", "ts": crate::util::now_ms()})),
            last_sync: Mutex::new(last_sync),
            state_since: AtomicI64::new(crate::util::now_ms()),
            kick: Notify::new(),
            stop: Notify::new(),
            stopped: AtomicBool::new(false),
            phone_sync: AtomicBool::new(false),
            cancel_phone: AtomicBool::new(false),
            flushing: AtomicBool::new(false),
            flush_again: AtomicBool::new(false),
            media_inflight: Mutex::new(std::collections::HashSet::new()),
        })
    }

    pub fn start(self: &Arc<Self>) {
        let me = self.clone();
        self.rt.spawn(async move {
            me.set_state(CONNECTING);
            let (tx, mut rx) = mpsc::channel::<ServerEvent>(512);
            let since = *me.last_sync.lock();
            if let Err(e) = me.conn.clone().start(tx, since).await {
                // No connection task will ever report again: surface an error
                // phase (with Thử lại) instead of "connecting" forever.
                me.set_state(OFFLINE);
                let text = crate::util::safe_err(&e.to_string());
                me.log_sync("error", &text);
                me.set_sync_status(json!({"phase": "error", "text": text, "ts": crate::util::now_ms()}));
                emit(json!({"type": "account_error", "acc": me.id, "error": e.to_string()}));
            }
            let mut tick = tokio::time::interval(Duration::from_secs(3));
            let mut crm_tick = tokio::time::interval(Duration::from_secs(5));
            let mut resync_tick = tokio::time::interval(Duration::from_secs(60));
            // While realtime is down, REST usually still works: poll the open
            // group more often so messages do not wait for the socket.
            let mut offline_tick = tokio::time::interval(Duration::from_secs(20));
            loop {
                tokio::select! {
                    ev = rx.recv() => match ev {
                        Some(ev) => me.handle(ev),
                        None => {
                            // Event channel closed: the connection task is gone
                            // and nothing will reconnect by itself. Say so once
                            // (error phase + Thử lại) instead of spinning silently.
                            me.set_state(OFFLINE);
                            if me.sync_status.lock()["phase"].as_str() != Some("error") {
                                me.set_sync_status(json!({"phase": "error", "text": "Kết nối đã đóng — bấm Thử lại để nối lại", "ts": crate::util::now_ms()}));
                            }
                            tokio::time::sleep(Duration::from_secs(3)).await;
                        }
                    },
                    // Sending never blocks this loop: incoming events stay instant during uploads.
                    _ = tick.tick() => me.spawn_flush(),
                    _ = crm_tick.tick() => crate::crm::tick(&me),
                    _ = resync_tick.tick() => {
                        // Realtime safety net for every account (this loop is
                        // spawned per Session): refill the open conversation
                        // and refresh lists even if a socket event was missed.
                        me.watchdog();
                        if let Some(conv) = me.open_conv.lock().clone() {
                            let m2 = me.clone();
                            me.rt.spawn(async move { let _ = m2.gap_fill(&conv).await; });
                        }
                        emit(json!({"type": "conv_changed", "acc": me.id}));
                    }
                    _ = offline_tick.tick() => {
                        let down = me.state.load(Ordering::Relaxed) != ONLINE
                            || me.sync_status.lock()["phase"].as_str() == Some("reconnecting");
                        if down {
                            if let Some(conv) = me.open_conv.lock().clone() {
                                let m2 = me.clone();
                                me.rt.spawn(async move { let _ = m2.gap_fill(&conv).await; });
                            }
                            emit(json!({"type": "conv_changed", "acc": me.id}));
                        }
                    }
                    _ = me.kick.notified() => me.spawn_flush(),
                    _ = me.stop.notified() => break,
                }
                if me.stopped.load(Ordering::Relaxed) {
                    break;
                }
            }
            me.conn.stop().await;
        });
    }

    pub fn shutdown(&self) {
        self.stopped.store(true, Ordering::Relaxed);
        self.stop.notify_one();
    }

    fn set_state(&self, s: i64) {
        if self.state.swap(s, Ordering::Relaxed) != s {
            self.state_since.store(crate::util::now_ms(), Ordering::Relaxed);
        }
        emit(json!({"type": "account_state", "acc": self.id, "state": s}));
    }

    fn set_sync_status(&self, st: Value) {
        *self.sync_status.lock() = st.clone();
        emit(json!({"type": "sync_status", "acc": self.id, "status": st}));
    }

    fn online_status(&self, text: &str) -> Value {
        json!({"phase": "online", "text": text, "ts": crate::util::now_ms(), "convs": self.db.conversation_count()})
    }

    /// Advance the persisted sync point, never backwards. Serialised so a
    /// spawned gap-fill / phone-sync pump cannot overwrite a newer value
    /// written by the realtime loop (or vice versa).
    fn bump_last_sync(&self, ts: i64) {
        if ts <= 0 {
            return;
        }
        let mut cur = self.last_sync.lock();
        if ts > *cur {
            *cur = ts;
            let _ = self.db.kv_set("last_sync", &ts.to_string());
        }
    }

    /// 60s watchdog: a phase must never outlive the work it describes.
    /// The Connection trait has no reconnect/kick call, so when the state is
    /// stale the recovery offered is an error phase whose banner Thử lại
    /// (sync.retry) rebuilds the session in AccountManager.
    fn watchdog(&self) {
        let now = crate::util::now_ms();
        let (phase, ts, auth) = {
            let st = self.sync_status.lock();
            (
                st["phase"].as_str().unwrap_or("").to_string(),
                st["ts"].as_i64().unwrap_or(0),
                st["auth"].as_bool().unwrap_or(false),
            )
        };
        let state = self.state.load(Ordering::Relaxed);
        let age = if ts > 0 { now - ts } else { 0 };
        match phase.as_str() {
            // Full-sync pass hung (a protocol call never returned): stop
            // showing a spinner forever. Phonesync is excluded — it can
            // legitimately wait minutes for the user to tap ĐỒNG Ý.
            "contacts" | "groups" | "messages" | "login" if age > 240_000 => {
                self.log_sync("info", "Đồng bộ quá lâu, đặt lại trạng thái");
                if state == ONLINE {
                    self.set_sync_status(self.online_status("Đã kết nối"));
                } else {
                    self.set_sync_status(json!({"phase": "reconnecting", "text": "Đang kết nối lại với Zalo…", "ts": ts}));
                }
            }
            "connecting" if age > 240_000 && state != ONLINE => {
                // Keep the original ts: the UI shows the subtle reconnecting
                // banner based on how long we have actually been offline.
                self.set_sync_status(json!({"phase": "reconnecting", "text": "Đang kết nối lại với Zalo…", "ts": ts}));
            }
            // "done" is a confirmation, not a resting state.
            "done" if age > 30_000 => {
                self.set_sync_status(self.online_status("Đã kết nối"));
            }
            // Offline a while with no shared/auth/phonesync explanation:
            // surface as reconnecting (subtle in UI, with Thử lại), never a
            // red error for what is usually a transient drop. ts = when we
            // actually went offline, so the >30s UI rule is honest.
            _ if state == OFFLINE
                && now - self.state_since.load(Ordering::Relaxed) > 90_000
                && !matches!(phase.as_str(), "shared" | "phonesync" | "reconnecting")
                && !auth =>
            {
                let since = self.state_since.load(Ordering::Relaxed);
                self.set_sync_status(json!({"phase": "reconnecting", "text": "Đang kết nối lại với Zalo…", "ts": since}));
            }
            _ => {}
        }
    }

    /// Messages stored by a backfill (History/gap-fill) into the conversation
    /// the user is looking at must reach the open chat: it only listens for
    /// "message" events, so conv_changed alone left it stale until reopened.
    /// notify=false: these are old/missed messages, never a notification.
    fn emit_fresh_open(&self, conv: &str, mut fresh: Vec<(i64, String)>) {
        if fresh.is_empty() || !self.is_open(conv) {
            return;
        }
        if fresh.len() > 50 {
            emit(json!({"type": "history_loaded", "acc": self.id, "conv": conv, "n": fresh.len()}));
            return;
        }
        fresh.sort();
        for (_, id) in fresh {
            if let Ok(Some(m)) = self.db.message(&id) {
                emit(json!({"type": "message", "acc": self.id, "conv": conv, "msg": m, "notify": false, "hidden": false}));
            }
        }
    }

    fn emit_unread(&self) {
        emit(json!({"type": "unread", "acc": self.id, "n": self.db.unread_total()}));
    }

    pub fn emit_msg_updated(&self, id: &str) {
        if let Ok(Some(m)) = self.db.message(id) {
            emit(json!({"type": "message_updated", "acc": self.id, "conv": m["conv"], "msg": m}));
        }
    }

    fn is_open(&self, conv: &str) -> bool {
        self.open_conv.lock().as_deref() == Some(conv)
    }

    fn handle(self: &Arc<Self>, ev: ServerEvent) {
        match ev {
            ServerEvent::Connected => {
                let was_phase = self.sync_status.lock()["phase"].as_str().unwrap_or("").to_string();
                self.set_state(ONLINE);
                // Back from a flap: backfill the open group over REST right
                // away (1-1 recent replays via cmd 510 on the new socket).
                if matches!(was_phase.as_str(), "reconnecting" | "error" | "connecting") {
                    if let Some(conv) = self.open_conv.lock().clone() {
                        let me = self.clone();
                        self.rt.spawn(async move { let _ = me.gap_fill(&conv).await; });
                    }
                }
                // Clear every stale resting phase promptly; a running
                // full-sync phase (contacts/groups/messages/phonesync) is
                // left alone — its own done/error will replace it.
                // Contacts/groups/mute/pin refresh on reconnect is the
                // protocol's job (full_sync + listener ConvState); the
                // Connection trait exposes no trigger session could call.
                let stale = matches!(
                    self.sync_status.lock()["phase"].as_str(),
                    Some("connecting") | Some("error") | Some("shared") | Some("done") | Some("reconnecting")
                );
                if stale {
                    let st = self.online_status("Đã kết nối");
                    self.set_sync_status(st);
                }
                // First connect after a QR login: request the phone history (as Zalo Web does),
                // once the realtime socket had time to come up.
                if self.db.kv_get("auto_phonesync").as_deref() == Some("1") {
                    let _ = self.db.kv_set("auto_phonesync", "0");
                    let me = self.clone();
                    self.rt.spawn(async move {
                        tokio::time::sleep(Duration::from_secs(15)).await;
                        let days = me.db.kv_get("phonesync_days").and_then(|d| d.parse().ok()).unwrap_or(0);
                        if let Err(e) = me.sync_from_phone(days) {
                            me.log_sync("info", &e.to_string());
                        }
                    });
                }
                // Persist refreshed session cookies (encrypted DB only).
                let me = self.clone();
                self.rt.spawn(async move {
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    if let Some(c) = me.conn.credentials().await {
                        let _ = me.db.kv_set("credentials", &c);
                    }
                });
            }
            ServerEvent::Disconnected(e) => {
                self.set_state(OFFLINE);
                self.log_sync("info", &format!("Mất kết nối tạm thời: {}", crate::util::safe_err(&e)));
                // Transient disconnect is NOT a red error: the protocol loop
                // is already retrying with backoff. Phase "reconnecting" is
                // shown subtly by the UI only after >30s offline and clears
                // itself on Connected/online. Preserve an auth error (its
                // Đăng nhập lại action), the shared-session notice, a running
                // phone sync, and the FIRST offline ts (banner timing).
                let (phase, auth) = {
                    let st = self.sync_status.lock();
                    (st["phase"].as_str().unwrap_or("").to_string(), st["auth"].as_bool().unwrap_or(false))
                };
                if !(phase == "error" && auth) && phase != "shared" && phase != "phonesync" && phase != "reconnecting" {
                    self.set_sync_status(json!({"phase": "reconnecting", "text": "Đang kết nối lại với Zalo…", "ts": crate::util::now_ms()}));
                }
            }
            ServerEvent::Sync(v) => {
                let phase = v["phase"].as_str().unwrap_or("").to_string();
                let text = v["text"].as_str().unwrap_or("").to_string();
                let (cur_phase, cur_ts, cur_auth) = {
                    let st = self.sync_status.lock();
                    (st["phase"].as_str().unwrap_or("").to_string(), st["ts"].as_i64().unwrap_or(0), st["auth"].as_bool().unwrap_or(false))
                };
                // A reconnect loop must not flood the log or reset the
                // offline clock on every retry: log/announce the first drop,
                // then stay quiet until we are back online.
                let repeat_reconnect = phase == "reconnecting" && cur_phase == "reconnecting";
                if !repeat_reconnect {
                    self.log_sync(&phase, &text);
                }
                if phase == "online"
                    && matches!(
                        cur_phase.as_str(),
                        "error" | "shared" | "connecting" | "done" | "reconnecting"
                    )
                {
                    let st = self.online_status(&text);
                    self.set_sync_status(st);
                }
                if phase == "reconnecting" {
                    // Never clobber a running phone sync (its sheet owns the
                    // status), the shared-session notice, or an auth error.
                    let protected = cur_phase == "phonesync" || cur_phase == "shared" || (cur_phase == "error" && cur_auth);
                    if !protected {
                        let ts = if cur_phase == "reconnecting" && cur_ts > 0 { cur_ts } else { crate::util::now_ms() };
                        self.set_sync_status(json!({"phase": "reconnecting", "text": text, "ts": ts}));
                    }
                } else if phase != "online" && phase != "info" {
                    let mut st = v.clone();
                    st["ts"] = json!(crate::util::now_ms());
                    if phase == "done" {
                        st["convs"] = json!(self.db.conversation_count());
                    }
                    self.set_sync_status(st);
                }
                if phase == "done" {
                    emit(json!({"type": "conv_changed", "acc": self.id}));
                    // "done" must not linger as the resting phase (stale
                    // text in Settings, banner state): settle to online
                    // after the confirmation has had time to show, unless
                    // something newer replaced it meanwhile.
                    let done_ts = self.sync_status.lock()["ts"].as_i64().unwrap_or(0);
                    let me = self.clone();
                    self.rt.spawn(async move {
                        tokio::time::sleep(Duration::from_secs(8)).await;
                        let cur = me.sync_status.lock();
                        let still_done = cur["phase"].as_str() == Some("done") && cur["ts"].as_i64() == Some(done_ts);
                        drop(cur);
                        if still_done {
                            let st = me.online_status("Đã kết nối");
                            me.set_sync_status(st);
                        }
                    });
                }
            }
            ServerEvent::Contacts(list) => {
                let _ = self.db.upsert_contacts(&list);
            }
            ServerEvent::ConvState { mutes, pinned } => {
                let _ = self.db.apply_mutes(&mutes);
                if let Some(p) = pinned.filter(|p| !p.is_empty()) {
                    let _ = self.db.apply_pinned(&p);
                }
                emit(json!({"type": "conv_changed", "acc": self.id}));
                emit(json!({"type": "unread", "acc": self.id, "n": self.db.unread_total()}));
            }
            ServerEvent::Conversations(list) => {
                let _ = self.db.upsert_conversations(&list);
                emit(json!({"type": "conv_changed", "acc": self.id}));
            }
            ServerEvent::History(list) => {
                let mut max_ts = 0;
                let open_conv = self.open_conv.lock().clone();
                let mut fresh_open: Vec<(i64, String)> = Vec::new();
                let bulk = list.len() > 20;
                if bulk {
                    self.db.begin_bulk();
                }
                for m in &list {
                    let mut named;
                    let m = if m.sender_name.is_empty() && m.sender_id != self.uid {
                        named = m.clone();
                        named.sender_name = self.db.contact_name(&m.sender_id).unwrap_or_default();
                        &named
                    } else {
                        m
                    };
                    // Count echoed own messages too; bump is monotonic, so
                    // old 510/511 pages can no longer drag last_sync back.
                    max_ts = max_ts.max(m.ts);
                    if let Some(p) = &m.poll {
                        let _ = self.db.poll_create(&m.conv_id, p);
                    }
                    self.ensure_conv(m);
                    if self.merge_echo(m) {
                        continue;
                    }
                    self.register_remote_media(m);
                    if matches!(self.db.insert_message(&NewMessage::from_remote(m, &self.uid), false), Ok(true))
                        && open_conv.as_deref() == Some(m.conv_id.as_str())
                    {
                        fresh_open.push((m.ts, m.id.clone()));
                    }
                }
                if bulk {
                    self.db.end_bulk();
                }
                self.bump_last_sync(max_ts);
                if let Some(conv) = &open_conv {
                    self.emit_fresh_open(conv, fresh_open);
                }
                emit(json!({"type": "conv_changed", "acc": self.id}));
                self.emit_unread();
            }
            ServerEvent::Message(m) => {
                if let Some(p) = &m.poll {
                    let _ = self.db.poll_create(&m.conv_id, p);
                }
                self.ensure_conv(&m);
                if self.merge_echo(&m) {
                    return;
                }
                self.register_remote_media(&m);
                let open = self.is_open(&m.conv_id);
                let nm = NewMessage::from_remote(&m, &self.uid);
                if !matches!(self.db.insert_message(&nm, !open), Ok(true)) {
                    return;
                }
                self.bump_last_sync(m.ts);
                // My Documents (self chat) is a vault: no auto-reply, scripts,
                // relay or reminders may process what the owner stores there.
                let self_chat = m.conv_id == format!("u_{}", self.uid);
                if !self_chat {
                    crate::auto::on_message(self, &m, nm.mine);
                    crate::pro2::on_incoming(self, &m, nm.mine);
                }
                if !nm.mine && !self_chat {
                    crate::crm::relay::on_incoming(self, &m);
                    crate::ext::on_incoming(self, &m);
                    crate::ai::on_incoming(self, &m);
                    let meta = if m.meta.is_null() { json!({"id": m.id}) } else { m.meta.clone() };
                    if !self.db.flag(privacy::BLOCK_DELIVERED, false) {
                        let (c, conv, meta) = (self.conn.clone(), m.conv_id.clone(), meta.clone());
                        self.rt.spawn(async move { let _ = c.delivered(&conv, &meta).await; });
                    }
                    if open && !self.db.flag(privacy::BLOCK_SEEN, false) {
                        let (c, conv) = (self.conn.clone(), m.conv_id.clone());
                        self.rt.spawn(async move { let _ = c.seen(&conv, &meta).await; });
                    }
                }
                let hidden = self.db.is_conv_flag(&m.conv_id, "hidden");
                let notify = !nm.mine && !self_chat && !open && !self.muted.load(Ordering::Relaxed) && !self.db.is_conv_flag(&m.conv_id, "muted");
                // Who wrote it: never an empty name in a group notification.
                let sender = if !m.sender_name.is_empty() {
                    m.sender_name.clone()
                } else {
                    let n = self.db.contact_info(&m.sender_id)["name"].as_str().unwrap_or("").to_string();
                    if n.is_empty() { "Thành viên".to_string() } else { n }
                };
                let (title, text) = if hidden {
                    ("Hội thoại ẩn".to_string(), "Bạn có tin nhắn mới".to_string())
                } else {
                    let conv_title = self.db.conv_title(&m.conv_id);
                    let pv = crate::storage::account_db::preview(m.kind, &m.body, &m.attach);
                    let t = if conv_title.is_empty() || conv_title == sender { sender.clone() } else { format!("{} · {}", sender, conv_title) };
                    (t, pv)
                };
                let msg = self.db.message(&m.id).ok().flatten().unwrap_or(Value::Null);
                emit(json!({
                    "type": "message", "acc": self.id, "accLabel": *self.label.read(), "conv": m.conv_id,
                    "msg": msg, "notify": notify, "hidden": hidden, "title": title, "text": text,
                    "sender": if hidden { String::new() } else { sender.clone() }, "senderId": m.sender_id,
                    "group": m.conv_id.starts_with('g'), "convTitle": if hidden { String::new() } else { self.db.conv_title(&m.conv_id) }
                }));
                emit(json!({"type": "conv_changed", "acc": self.id}));
                self.emit_unread();
                self.maybe_link_preview(&m.id, &m.fmt, &m.body);
            }
            ServerEvent::Recall { msg_id, conv_id } => {
                let local = self.db.resolve_id(&msg_id);
                let conv = local.as_deref().and_then(|id| self.db.conv_of(id)).unwrap_or(conv_id.clone());
                if self.db.log_recall(&conv, local.as_deref(), &msg_id).is_ok() {
                    crate::crm::relay::on_recall(self, &conv, local.as_deref());
                    emit(json!({"type": "recall_logged", "acc": self.id, "conv": conv}));
                }
                if let Some(id) = local {
                    let keep = self.db.flag(privacy::KEEP_RECALLED, true);
                    let _ = self.db.recall(&id, keep);
                    self.emit_msg_updated(&id);
                }
            }
            ServerEvent::Reaction { msg_id, user_id, emoji, action_id } => {
                if let Some(id) = self.db.resolve_id(&msg_id) {
                    let _ = self.db.react_count(&id, &user_id, emoji.as_deref(), &action_id);
                    self.emit_msg_updated(&id);
                }
            }
            ServerEvent::Typing { conv_id, user_id: _, name } => {
                emit(json!({"type": "typing", "acc": self.id, "conv": conv_id, "name": name}));
            }
            ServerEvent::Status { msg_id, status } => {
                if let Some(id) = self.db.resolve_id(&msg_id) {
                    let _ = self.db.set_status(&id, status);
                    self.emit_msg_updated(&id);
                }
            }
            ServerEvent::PollVote { poll_id, user_id, options } => {
                let _ = self.db.poll_vote(&poll_id, &user_id, &options);
                if let Some(id) = self.db.poll_message_id(&poll_id) {
                    self.emit_msg_updated(&id);
                }
            }
            ServerEvent::Pin { conv_id, msg_id, pinned } => {
                if let Some(id) = self.db.resolve_id(&msg_id) {
                    let _ = self.db.pin(&conv_id, &id, pinned);
                    emit(json!({"type": "pins_changed", "acc": self.id, "conv": conv_id}));
                    self.emit_msg_updated(&id);
                }
            }
        }
    }

    /// Append one line to the account's sync log (no message content, no tokens).
    pub fn log_sync(&self, phase: &str, text: &str) {
        let mut log: Vec<Value> = self.db.kv_get("sync_log").and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default();
        let text: String = crate::util::safe_err(text).chars().take(300).collect();
        // Collapse repeats (a reconnect loop must not flood the log): same text in the
        // last few entries -> bump its counter and move it to the end.
        let key: String = text.chars().filter(|c| !c.is_ascii_digit()).collect();
        // Wide window: flap lines alternate (reconnect / recent-history /
        // phone-sync retry), so an 8-entry window let repeats slip through.
        let start = log.len().saturating_sub(40);
        let found = (start..log.len()).rev().find(|&i| {
            log[i]["text"].as_str().map(|t| t.chars().filter(|c| !c.is_ascii_digit()).collect::<String>() == key).unwrap_or(false)
        });
        let mut entry = json!({"ts": crate::util::now_ms(), "phase": phase, "text": text, "n": 1});
        if let Some(i) = found {
            let old = log.remove(i);
            entry["n"] = json!(old["n"].as_i64().unwrap_or(1) + 1);
            entry["first"] = old.get("first").cloned().unwrap_or_else(|| old["ts"].clone());
        }
        log.push(entry);
        let start = log.len().saturating_sub(200);
        let _ = self.db.kv_set("sync_log", &Value::Array(log[start..].to_vec()).to_string());
    }

    /// Fill a possible gap at the newest end of a group: fetch newest cloud pages
    /// and page back until a page overlaps what is already stored (max 12 pages).
    /// 1-1 has no server history for web sessions (load_history returns empty),
    /// so there is nothing to backfill there — recent 1-1 arrives via cmd 510.
    pub async fn gap_fill(&self, conv: &str) -> Result<usize> {
        if !conv.starts_with("g_") { return Ok(0); }
        let mut before: Option<String> = None;
        let mut added = 0usize;
        let mut fresh_open: Vec<(i64, String)> = Vec::new();
        let mut max_ts = 0i64;
        for _ in 0..12 {
            let list = self.conn.load_history(conv, before.clone()).await?;
            if list.is_empty() { break; }
            let mut fresh = 0usize;
            // Page cursor = oldest message of the page by ts, not simply the
            // last element (page order is not guaranteed).
            let oldest = list.iter().min_by_key(|m| m.ts).map(|m| m.id.clone());
            for m in &list {
                max_ts = max_ts.max(m.ts);
                if let Some(p) = &m.poll {
                    let _ = self.db.poll_create(&m.conv_id, p);
                }
                self.ensure_conv(m);
                // Own echoed messages must merge into the local copy, not
                // insert a second row under the server id.
                if self.merge_echo(m) { continue; }
                self.register_remote_media(m);
                if matches!(self.db.insert_message(&NewMessage::from_remote(m, &self.uid), false), Ok(true)) {
                    fresh += 1;
                    fresh_open.push((m.ts, m.id.clone()));
                }
            }
            added += fresh;
            // A page that brought nothing new overlaps stored history: gap closed.
            if fresh == 0 { break; }
            // Cursor not advancing would refetch the same page 12 times.
            if oldest.is_none() || oldest == before { break; }
            before = oldest;
        }
        self.bump_last_sync(max_ts);
        if added > 0 {
            self.emit_fresh_open(conv, fresh_open);
            emit(json!({"type": "conv_changed", "acc": self.id}));
            self.emit_unread();
        }
        Ok(added)
    }

    /// Load older messages of a conversation from the server (groups only on Zalo).
    pub async fn fetch_history(&self, conv: &str) -> Result<usize> {
        let before = self.db.oldest_server_id(conv);
        let list = self.conn.load_history(conv, before).await?;
        let mut n = 0;
        for m in &list {
            if let Some(p) = &m.poll {
                let _ = self.db.poll_create(&m.conv_id, p);
            }
            self.ensure_conv(m);
            if self.merge_echo(m) { continue; }
            self.register_remote_media(m);
            if matches!(self.db.insert_message(&NewMessage::from_remote(m, &self.uid), false), Ok(true)) {
                n += 1;
            }
        }
        if n > 0 {
            emit(json!({"type": "history_loaded", "acc": self.id, "conv": conv, "n": n}));
            emit(json!({"type": "conv_changed", "acc": self.id}));
        }
        Ok(n)
    }

    /// Restore old messages from the phone (runs in the background; progress via sync status).
    pub fn cancel_phone_sync(&self) {
        self.cancel_phone.store(true, Ordering::SeqCst);
    }

    pub fn syncing_phone(&self) -> bool {
        self.phone_sync.load(Ordering::SeqCst)
    }

    pub fn sync_from_phone(self: &Arc<Self>, days: i64) -> Result<()> {
        if self.phone_sync.swap(true, Ordering::SeqCst) {
            return Err(anyhow::anyhow!("Đang đồng bộ từ điện thoại, vui lòng đợi"));
        }
        self.cancel_phone.store(false, Ordering::SeqCst);
        self.set_sync_status(json!({"phase":"phonesync","ts":crate::util::now_ms(),"text":"Đang kiểm tra kết nối với Zalo…"}));
        let _ = self.db.kv_set("phonesync_days", &days.to_string());
        let me = self.clone();
        self.rt.spawn(async move {
            let (tx, mut rx) = mpsc::channel::<ServerEvent>(256);
            let pump_me = me.clone();
            let pump = tokio::spawn(async move {
                while let Some(ev) = rx.recv().await {
                    pump_me.handle(ev);
                }
            });
            let from = if days <= 0 { 0 } else { crate::util::now_ms() - days * 86_400_000 };
            let cache = me.db.dir.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| me.db.dir.clone()).join("zproto");
            let r = tokio::select! {
                result = me.conn.sync_from_phone(from, cache, tx) => result,
                _ = async {
                    while !me.cancel_phone.load(Ordering::SeqCst) && !me.stopped.load(Ordering::Relaxed) {
                        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                    }
                } => Err(anyhow::anyhow!("Đã dừng theo yêu cầu. Tin đã lưu vẫn còn trên máy.")),
            };
            let _ = pump.await;
            if me.stopped.load(Ordering::Relaxed) { return; }
            if let Err(e) = r {
                me.handle(ServerEvent::Sync(json!({"phase": "error", "text": format!("Đồng bộ từ điện thoại lỗi: {e}")})));
            }
            me.phone_sync.store(false, Ordering::SeqCst);
        });
        Ok(())
    }

    pub async fn lookup_phones(&self, phones: &[String]) -> Result<Vec<(String, String, String)>> {
        self.conn.lookup_phones(phones).await
    }

    /// Create the conversation row on first contact with a sensible title.
    fn ensure_conv(&self, m: &RemoteMessage) {
        if self.db.conv_exists(&m.conv_id) {
            return;
        }
        let group = m.conv_id.starts_with('g');
        let peer = m.conv_id.strip_prefix("u_").unwrap_or("");
        let title = if group {
            "Nhóm".to_string()
        } else {
            self.db.contact_name(peer).unwrap_or_else(|| if m.sender_id != self.uid { m.sender_name.clone() } else { peer.to_string() })
        };
        let _ = self.db.ensure_conversation(&m.conv_id, &title, group as i64);
    }

    /// Our own message echoed back by the server: attach server ids to the
    /// local copy instead of inserting a duplicate.
    fn merge_echo(&self, m: &RemoteMessage) -> bool {
        if m.sender_id != self.uid {
            return false;
        }
        let cli = m.meta.get("cli").and_then(|v| v.as_str()).unwrap_or("");
        match self.db.find_mine_by_cli(&m.conv_id, cli) {
            Some(local) => {
                let _ = self.db.set_sent(&local, &m.id, &m.meta);
                self.emit_msg_updated(&local);
                true
            }
            None => false,
        }
    }

    /// Remember download URLs of incoming media; files are fetched on demand.
    fn register_remote_media(&self, m: &RemoteMessage) {
        let mut list: Vec<&Value> = Vec::new();
        if let Some(items) = m.attach.get("items").and_then(|v| v.as_array()) {
            list.extend(items.iter());
        } else if m.attach.get("url").is_some() {
            list.push(&m.attach);
        }
        for it in list {
            let (Some(id), Some(url)) = (it.get("id").and_then(|v| v.as_str()), it.get("url").and_then(|v| v.as_str())) else { continue };
            if url.is_empty() {
                continue;
            }
            let name = m.attach.get("name").and_then(|v| v.as_str()).unwrap_or("image.jpg");
            let mime = m.attach.get("mime").and_then(|v| v.as_str()).unwrap_or("image/jpeg");
            let size = m.attach.get("size").and_then(|v| v.as_i64().or_else(|| v.as_str().and_then(|s| s.parse().ok()))).unwrap_or(0);
            let thumb = it.get("thumb").and_then(|v| v.as_str()).unwrap_or("");
            let alts: Vec<String> = it.get("urls").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
            let _ = self.db.media_remote_alts(id, &m.conv_id, m.kind, name, mime, size, url, thumb, &alts);
        }
    }

    /// Decrypt the local attachments of an outgoing message for upload.
    fn upload_files(&self, m: &OutgoingMessage) -> Vec<UploadFile> {
        let mut out = Vec::new();
        let Some(items) = m.attach.get("items").and_then(|v| v.as_array()) else { return out };
        for it in items {
            let Some(id) = it.get("id").and_then(|v| v.as_str()) else { continue };
            let path = self.db.media_path(id, false);
            let Ok(size) = crate::media::plain_size(&path) else { continue };
            let (mname, mmime) = self.db.media_info(id).unwrap_or_default();
            let thumb = if m.kind == kind::VIDEO { crate::media::read(&self.db, id, true).ok().filter(|t| !t.is_empty()) } else { None };
            let name = m.attach.get("name").and_then(|v| v.as_str()).map(String::from).filter(|s| !s.is_empty()).unwrap_or(mname);
            let mime = m.attach.get("mime").and_then(|v| v.as_str()).map(String::from).filter(|s| !s.is_empty()).unwrap_or(mmime);
            out.push(UploadFile {
                name: if name.is_empty() { "tep".into() } else { name },
                mime,
                size,
                src: crate::protocol::UploadSrc::Stored(path, self.db.media_key),
                width: it.get("w").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
                height: it.get("h").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
                thumb,
                duration_ms: m.attach.get("durationMs").and_then(|v| v.as_i64()).unwrap_or(0),
            });
        }
        out
    }

    fn maybe_link_preview(self: &Arc<Self>, msg_id: &str, fmt: &Value, body: &str) {
        if !self.db.flag(privacy::LINK_PREVIEW, true) {
            return;
        }
        let spans: Vec<crate::text::format::Span> = serde_json::from_value(fmt.clone()).unwrap_or_default();
        // Incoming Zalo messages often carry no link span: fall back to the body.
        let url = crate::text::format::first_link(&spans).or_else(|| {
            body.split_whitespace().find(|w| w.starts_with("http://") || w.starts_with("https://"))
                .map(|w| w.trim_end_matches(|c| matches!(c, '.' | ',' | ')' | ']' | '"' | '\'')).to_string())
        });
        let Some(url) = url else { return };
        let me = self.clone();
        let id = msg_id.to_string();
        self.rt.spawn(async move {
            if let Some(p) = crate::link_preview::fetch(&url).await {
                let _ = me.db.set_attach(&id, &json!({ "preview": p }));
                me.emit_msg_updated(&id);
            }
        });
    }

    /// A send just failed: surface the subtle reconnecting banner now (ts
    /// backdated past the UI's 30s rule) instead of failing silently. It
    /// clears on Connected/online, or by itself after 20s if we are in fact
    /// online and no further send fails. Never clobbers auth/shared/phonesync.
    fn note_send_failure(self: &Arc<Self>) {
        let (phase, auth) = {
            let st = self.sync_status.lock();
            (st["phase"].as_str().unwrap_or("").to_string(), st["auth"].as_bool().unwrap_or(false))
        };
        if phase == "phonesync" || phase == "shared" || (phase == "error" && auth) {
            return;
        }
        let ts = crate::util::now_ms() - 31_000;
        self.set_sync_status(json!({"phase": "reconnecting", "text": "Chưa gửi được tin — đang kết nối lại với Zalo…", "ts": ts}));
        let me = self.clone();
        self.rt.spawn(async move {
            tokio::time::sleep(Duration::from_secs(20)).await;
            let still = {
                let st = me.sync_status.lock();
                st["phase"].as_str() == Some("reconnecting") && st["ts"].as_i64() == Some(ts)
            };
            if still && me.state.load(Ordering::Relaxed) == ONLINE {
                let st = me.online_status("Đã kết nối");
                me.set_sync_status(st);
            }
        });
    }

    fn spawn_flush(self: &Arc<Self>) {
        self.flush_again.store(true, Ordering::SeqCst);
        if self.flushing.swap(true, Ordering::SeqCst) {
            return;
        }
        let me = self.clone();
        self.rt.spawn(async move {
            while me.flush_again.swap(false, Ordering::SeqCst) {
                me.flush_outbox().await;
            }
            me.flushing.store(false, Ordering::SeqCst);
        });
    }

    fn has_files(op: &Op) -> bool {
        matches!(op, Op::Send(m) if m.attach.get("items").and_then(|v| v.as_array()).map(|a| !a.is_empty()).unwrap_or(false))
    }

    /// Text lane: queued operations in order, stop at the first failure (keeps order).
    /// Uploads (photos, videos, files, voice) go to a parallel media lane so a big
    /// clip never holds back texts, reactions or incoming events.
    async fn flush_outbox(self: &Arc<Self>) {
        loop {
            let batch = match self.db.outbox_batch(100) {
                Ok(b) if !b.is_empty() => b,
                _ => return,
            };
            let mut progressed = false;
            for (row, op, attempts) in batch {
                if Self::has_files(&op) {
                    self.spawn_media(row, op, attempts);
                    continue;
                }
                let res = tokio::time::timeout(Duration::from_secs(20), self.conn.execute(&op, Vec::new())).await;
                match res {
                    Ok(Ok(sent)) => {
                        if let (Op::Send(m), Some(st)) = (&op, sent) {
                            let _ = self.db.set_sent(&m.local_id, &st.server_id, &st.meta);
                            self.emit_msg_updated(&m.local_id);
                        }
                        let _ = self.db.outbox_done(row);
                        progressed = true;
                    }
                    _ => {
                        let _ = self.db.outbox_retry(row);
                        self.note_send_failure();
                        if attempts >= 4 {
                            // Give up on this one so it cannot block the queue forever.
                            if let Op::Send(m) = &op {
                                let _ = self.db.set_failed(&m.local_id);
                                self.emit_msg_updated(&m.local_id);
                            }
                            let _ = self.db.outbox_done(row);
                            progressed = true;
                            continue;
                        }
                        return;
                    }
                }
            }
            if !progressed {
                return;
            }
        }
    }

    fn spawn_media(self: &Arc<Self>, row: i64, op: Op, attempts: i64) {
        if !self.media_inflight.lock().insert(row) {
            return;
        }
        let me = self.clone();
        self.rt.spawn(async move {
            let Op::Send(m) = &op else { return };
            let files = me.upload_files(m);
            let total: u64 = files.iter().map(|x| x.size).sum();
            // ~50 KB/s worst case + 3 minutes for Zalo's processing.
            let secs = 180 + total / 50_000;
            let res = tokio::time::timeout(Duration::from_secs(secs), me.conn.execute(&op, files)).await;
            match res {
                Ok(Ok(sent)) => {
                    if let Some(st) = sent {
                        let _ = me.db.set_sent(&m.local_id, &st.server_id, &st.meta);
                    }
                    let _ = me.db.outbox_done(row);
                }
                Ok(Err(e)) => {
                    let _ = me.db.outbox_retry(row);
                    me.log_sync("info", &format!("Gửi tệp lỗi (lần {}): {}", attempts + 1, e.to_string().chars().take(160).collect::<String>()));
                    if attempts >= 1 {
                        let _ = me.db.set_failed(&m.local_id);
                        let _ = me.db.outbox_done(row);
                    }
                }
                Err(_) => {
                    let _ = me.db.outbox_retry(row);
                    me.log_sync("info", "Gửi tệp quá thời gian chờ");
                    if attempts >= 1 {
                        let _ = me.db.set_failed(&m.local_id);
                        let _ = me.db.outbox_done(row);
                    }
                }
            }
            me.emit_msg_updated(&m.local_id);
            me.media_inflight.lock().remove(&row);
        });
    }

    fn enqueue(&self, op: Op) -> Result<()> {
        self.db.outbox_push(&op)?;
        self.kick.notify_one();
        Ok(())
    }

    // ---------------- user actions ----------------

    pub fn open_conversation(self: &Arc<Self>, conv: &str) -> Result<()> {
        *self.open_conv.lock() = Some(conv.to_string());
        if conv.starts_with("g_") {
            let me = self.clone();
            let c = conv.to_string();
            let few = self.db.message_count(conv) < 20;
            self.rt.spawn(async move {
                let _ = me.gap_fill(&c).await;
                if few { let _ = me.fetch_history(&c).await; }
            });
        }
        if let Some(last) = self.db.mark_read(conv)? {
            if !self.db.flag(privacy::BLOCK_SEEN, false) {
                let (c, conv, meta) = (self.conn.clone(), conv.to_string(), self.db.message_meta(&last));
                self.rt.spawn(async move { let _ = c.seen(&conv, &meta).await; });
            }
        }
        self.emit_unread();
        emit(json!({"type": "conv_changed", "acc": self.id}));
        Ok(())
    }

    pub fn close_conversation(&self) {
        *self.open_conv.lock() = None;
    }

    pub fn typing(&self, conv: &str) {
        if self.db.flag(privacy::BLOCK_TYPING, false) {
            return;
        }
        let (c, conv) = (self.conn.clone(), conv.to_string());
        self.rt.spawn(async move { let _ = c.typing(&conv).await; });
    }

    /// Queue a failed message again (same local id, keeps its place in the chat).
    pub fn resend(self: &Arc<Self>, msg_id: &str) -> Result<()> {
        let (kind_, body, fmt, attach, _) = self.db.raw(msg_id).ok_or_else(|| anyhow::anyhow!("Không tìm thấy tin"))?;
        let conv = self.db.conv_of(msg_id).unwrap_or_default();
        self.db.force_status(msg_id, 0)?;
        self.enqueue(Op::Send(OutgoingMessage {
            local_id: msg_id.to_string(),
            conv_id: conv,
            kind: kind_,
            body,
            fmt,
            reply_to: None,
            attach,
            poll: None,
            cli: next_cli(),
            reply_meta: Value::Null,
        }))?;
        self.emit_msg_updated(msg_id);
        Ok(())
    }

    /// Save locally first (offline-first), then queue for sending.
    pub fn send(
        self: &Arc<Self>,
        conv: &str,
        kind_: i64,
        body: String,
        fmt: Value,
        reply_to: Option<String>,
        attach: Value,
        poll: Option<PollDef>,
        fwd_from: Option<String>,
    ) -> Result<Value> {
        let local_id = crate::crypto::random_id("l_");
        let cli = next_cli();
        if let Some(p) = &poll {
            self.db.poll_create(conv, p)?;
        }
        let nm = NewMessage {
            id: local_id.clone(),
            server_id: None,
            conv_id: conv.to_string(),
            sender_id: self.uid.clone(),
            sender_name: "Tôi".into(),
            ts: crate::util::now_ms(),
            kind: kind_,
            body: body.clone(),
            fmt: fmt.clone(),
            reply_to: reply_to.clone(),
            fwd_from,
            attach: attach.clone(),
            poll_id: poll.as_ref().map(|p| p.id.clone()),
            status: 0,
            mine: true,
            meta: json!({"cli": cli.to_string()}),
        };
        self.db.insert_message(&nm, false)?;
        let reply_meta = reply_to.as_ref().map(|r| self.db.message_meta(r)).unwrap_or(Value::Null);
        let reply_server = reply_to.and_then(|r| self.db.server_id(&r));
        self.enqueue(Op::Send(OutgoingMessage {
            local_id: local_id.clone(),
            conv_id: conv.to_string(),
            kind: kind_,
            body,
            fmt: fmt.clone(),
            reply_to: reply_server,
            attach,
            poll,
            cli,
            reply_meta,
        }))?;
        emit(json!({"type": "conv_changed", "acc": self.id}));
        self.maybe_link_preview(&local_id, &fmt, &nm.body);
        self.db.message(&local_id)?.ok_or_else(|| anyhow!("message not found"))
    }

    pub fn send_text(self: &Arc<Self>, conv: &str, raw: &str, reply_to: Option<String>) -> Result<Value> {
        let raw = raw.trim_end();
        if raw.trim().is_empty() {
            return Err(anyhow!("Tin nhắn trống"));
        }
        if raw.chars().count() > 10_000 {
            return Err(anyhow!("Tin nhắn quá dài"));
        }
        let (body, spans) = crate::text::format::parse(raw);
        let fmt = if spans.is_empty() { Value::Null } else { serde_json::to_value(spans)? };
        self.send(conv, kind::TEXT, body, fmt, reply_to, Value::Null, None, None)
    }

    /// Text already split into plain body + style spans by the WYSIWYG composer.
    pub fn send_rich(self: &Arc<Self>, conv: &str, body: &str, fmt: Value, reply_to: Option<String>) -> Result<Value> {
        let body = body.trim_end().to_string();
        if body.trim().is_empty() {
            return Err(anyhow!("Tin nhắn trống"));
        }
        if body.chars().count() > 10_000 {
            return Err(anyhow!("Tin nhắn quá dài"));
        }
        let n = body.encode_utf16().count();
        let mut spans: Vec<crate::text::format::Span> = serde_json::from_value(fmt).unwrap_or_default();
        spans.retain_mut(|sp| {
            sp.e = sp.e.min(n);
            sp.s < sp.e
        });
        let fmt = if spans.is_empty() { Value::Null } else { serde_json::to_value(spans)? };
        self.send(conv, kind::TEXT, body, fmt, reply_to, Value::Null, None, None)
    }

    pub fn react(&self, msg_id: &str, emoji: Option<String>) -> Result<()> {
        // Tapping the same emoji again removes the reaction.
        let emoji = match (&emoji, self.db.my_reaction(msg_id)) {
            (Some(e), Some(cur)) if *e == cur => None,
            _ => emoji,
        };
        match &emoji { Some(e) => self.db.react_pending(msg_id, e), None => { let _ = self.db.react(msg_id, "me", None); } }
        let sid = self.db.server_id(msg_id).unwrap_or_else(|| msg_id.to_string());
        let conv_id = self.db.conv_of(msg_id).unwrap_or_default();
        let meta = self.db.message_meta(msg_id);
        self.enqueue(Op::React { msg_id: sid, emoji, conv_id, meta })?;
        self.emit_msg_updated(msg_id);
        Ok(())
    }

    /// React from another signed-in account to a message known by server id
    /// (bulk reactions: Zalo counts one reaction per account per message).
    pub fn react_raw(&self, sid: &str, conv_id: &str, meta: &Value, emoji: &str) -> Result<()> {
        self.enqueue(Op::React { msg_id: sid.to_string(), emoji: Some(emoji.to_string()), conv_id: conv_id.to_string(), meta: meta.clone() })
    }

    pub fn recall(&self, msg_id: &str) -> Result<()> {
        let conv = self.db.conv_of(msg_id).ok_or_else(|| anyhow!("Không tìm thấy tin nhắn"))?;
        let sid = self.db.server_id(msg_id).unwrap_or_else(|| msg_id.to_string());
        let meta = self.db.message_meta(msg_id);
        self.db.recall(msg_id, false)?;
        self.enqueue(Op::Recall { conv_id: conv, msg_id: sid, meta })?;
        self.emit_msg_updated(msg_id);
        Ok(())
    }

    /// Delete on this device and on Zalo. `for_all`: group admin removing someone's
    /// message for everyone; otherwise "delete for me" on every device of this account.
    pub fn delete_remote(self: &Arc<Self>, msg_id: &str, for_all: bool) -> Result<()> {
        let conv = self.db.conv_of(msg_id).ok_or_else(|| anyhow!("Không tìm thấy tin nhắn"))?;
        let meta = self.db.message_meta(msg_id);
        if for_all {
            // Must succeed on the server first: only admins may do this.
            self.rt.block_on(async { tokio::time::timeout(Duration::from_secs(20), self.conn.delete_msg(&conv, &meta, false)).await })
                .map_err(|_| anyhow!("Hết thời gian chờ Zalo"))?
                .map_err(|e| anyhow!("Zalo từ chối xoá với mọi người ({}). Chỉ trưởng/phó nhóm làm được; nếu bạn không phải quản trị nhóm, hãy dùng \"Thu hồi & xoá sạch phía tôi\".", e))?;
        } else {
            let me = self.clone();
            let (c2, m2) = (conv.clone(), meta.clone());
            self.rt.spawn(async move {
                if let Err(e) = me.conn.delete_msg(&c2, &m2, true).await {
                    me.log_sync("info", &format!("Xoá phía tôi trên Zalo lỗi: {}", e.to_string().chars().take(120).collect::<String>()));
                }
            });
        }
        self.db.delete_local(msg_id)?;
        if for_all {
            self.db.scrub_recall_copy(msg_id);
        }
        self.emit_msg_updated(msg_id);
        emit(json!({"type": "conv_changed", "acc": self.id}));
        Ok(())
    }

    /// Recall for the other side, then remove every trace on this account (all devices).
    pub fn recall_and_delete(self: &Arc<Self>, msg_id: &str) -> Result<()> {
        let conv = self.db.conv_of(msg_id).ok_or_else(|| anyhow!("Không tìm thấy tin nhắn"))?;
        let meta = self.db.message_meta(msg_id);
        self.recall(msg_id)?;
        self.db.delete_local(msg_id)?;
        self.db.scrub_recall_copy(msg_id);
        let me = self.clone();
        self.rt.spawn(async move {
            // Let the queued recall go out first.
            tokio::time::sleep(Duration::from_secs(4)).await;
            let _ = me.conn.delete_msg(&conv, &meta, true).await;
        });
        self.emit_msg_updated(msg_id);
        emit(json!({"type": "conv_changed", "acc": self.id}));
        Ok(())
    }

    /// Fire-and-forget protocol call (mute/pin/unread mark); failures go to the sync log.
    pub fn remote(self: &Arc<Self>, op: &str, args: Value) {
        let me = self.clone();
        let op = op.to_string();
        self.rt.spawn(async move {
            if let Err(e) = me.conn.extra(&op, &args).await {
                me.log_sync("info", &format!("Zalo từ chối thao tác {}: {}", op, e.to_string().chars().take(120).collect::<String>()));
            }
        });
    }

    /// Protocol call whose result the user waits for.
    pub fn remote_wait(&self, op: &str, args: Value) -> Result<Value> {
        self.rt
            .block_on(async { tokio::time::timeout(Duration::from_secs(25), self.conn.extra(op, &args)).await })
            .map_err(|_| anyhow!("Hết thời gian chờ Zalo"))?
    }

    /// Rename on Zalo: own display name, a friend's nickname, or a group.
    pub fn rename_remote(&self, what: &str, target: &str, name: &str) -> Result<()> {
        let name = name.trim();
        if name.is_empty() && what != "alias" {
            return Err(anyhow!("Tên không được để trống"));
        }
        if name.chars().count() > 50 {
            return Err(anyhow!("Tên tối đa 50 ký tự"));
        }
        self.rt.block_on(async { tokio::time::timeout(Duration::from_secs(20), self.conn.rename(what, target, name)).await })
            .map_err(|_| anyhow!("Hết thời gian chờ Zalo"))??;
        match what {
            "group" => self.db.set_conv_title(target, name)?,
            "alias" if !name.is_empty() => self.db.set_conv_title(target, name)?,
            _ => {}
        }
        emit(json!({"type": "conv_changed", "acc": self.id}));
        Ok(())
    }

    pub fn pin(&self, conv: &str, msg_id: &str, pinned: bool) -> Result<()> {
        self.db.pin(conv, msg_id, pinned)?;
        let sid = self.db.server_id(msg_id).unwrap_or_else(|| msg_id.to_string());
        self.enqueue(Op::Pin { conv_id: conv.to_string(), msg_id: sid, pinned })?;
        emit(json!({"type": "pins_changed", "acc": self.id, "conv": conv}));
        self.emit_msg_updated(msg_id);
        Ok(())
    }

    pub fn vote(&self, poll_id: &str, options: Vec<i64>) -> Result<()> {
        self.db.poll_vote(poll_id, "me", &options)?;
        self.enqueue(Op::Vote { poll_id: poll_id.to_string(), options })?;
        if let Some(id) = self.db.poll_message_id(poll_id) {
            self.emit_msg_updated(&id);
        }
        Ok(())
    }
}

/// Monotonic numeric client message id (ms timestamp, never repeats).
fn next_cli() -> i64 {
    static LAST: AtomicI64 = AtomicI64::new(0);
    let now = crate::util::now_ms();
    let mut prev = LAST.load(Ordering::Relaxed);
    loop {
        let next = now.max(prev + 1);
        match LAST.compare_exchange(prev, next, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => return next,
            Err(p) => prev = p,
        }
    }
}
