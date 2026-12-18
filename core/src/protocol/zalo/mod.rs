//! Real Zalo backend, speaking the same web protocol as chat.zalo.me.
//!
//! This is an unofficial client: Zalo may change the protocol at any time.
//! Everything wire-specific lives in this module.

pub mod client;
pub mod crypto;
pub mod listener;
pub mod login;
pub mod parse;
pub mod sync2;

use crate::protocol::{kind, Backend, Connection, LoginFlow, Op, RemoteContact, RemoteConversation, RemoteMessage, Sent, ServerEvent, UploadFile};
use anyhow::{anyhow, Result};
use async_trait::async_trait;
use client::{thread, vstr, ZaloClient};
use serde_json::{json, Value};
use std::sync::Arc;
use tokio::sync::{mpsc, Notify, RwLock};

/// Woken when the app comes to the foreground: accounts that yielded the realtime
/// socket to another device take it back.
pub static FOREGROUND: once_cell::sync::Lazy<Notify> = once_cell::sync::Lazy::new(Notify::new);

pub struct ZaloBackend;

impl Backend for ZaloBackend {
    fn name(&self) -> &'static str {
        "zalo"
    }
    fn login(&self) -> Box<dyn LoginFlow> {
        Box::new(login::ZaloLogin::new())
    }
    fn connect(&self, uid: &str, credentials: &str) -> Arc<dyn Connection> {
        Arc::new(ZaloConnection {
            uid: uid.to_string(),
            credentials: credentials.to_string(),
            client: RwLock::new(None),
            stop: Arc::new(Notify::new()),
            last_sync: parking_lot::Mutex::new(None),
        })
    }
}

pub struct ZaloConnection {
    uid: String,
    credentials: String,
    client: RwLock<Option<Arc<ZaloClient>>>,
    stop: Arc<Notify>,
    last_sync: parking_lot::Mutex<Option<std::time::Instant>>,
}

impl ZaloConnection {
    async fn c(&self) -> Result<Arc<ZaloClient>> {
        self.client.read().await.clone().ok_or_else(|| anyhow!("Chưa kết nối Zalo"))
    }
}

/// "DD/MM/YYYY" from Zalo's sdob ("dd/mm/yyyy" or "dd/mm") or dob (unix seconds).
fn birthday(u: &Value) -> String {
    let sdob = vstr(u, "sdob");
    if !sdob.is_empty() {
        return sdob;
    }
    match u.get("dob").and_then(|v| v.as_i64()) {
        Some(ts) if ts != 0 => chrono::DateTime::from_timestamp(ts, 0).map(|d| d.format("%d/%m/%Y").to_string()).unwrap_or_default(),
        _ => String::new(),
    }
}

/// Errors that mean the stored web session is dead and only a new QR login helps.
pub fn is_auth_error(e: &str) -> bool {
    let l = e.to_lowercase();
    l.contains("hết hạn") || l.contains("session key") || l.contains("log in again") || l.contains("đăng nhập lại")
}

fn status(phase: &str, text: impl Into<String>) -> ServerEvent {
    ServerEvent::Sync(json!({"phase": phase, "text": text.into()}))
}

/// Reconnect wait: short base, ±30% jitter. Three accounts (and every other
/// ZaLEHA/Zalo Web client dropped at the same moment) must not retry in
/// lock-step and re-trip the server together. Cap is 30s, not 120s: a 24s+
/// silent gap is exactly what the user saw as "mất kết nối" in the log.
fn jittered(base_secs: u64) -> std::time::Duration {
    use rand::Rng;
    let f = rand::thread_rng().gen_range(0.7..=1.3f64);
    std::time::Duration::from_millis((base_secs as f64 * 1000.0 * f) as u64)
}

/// Plain-Vietnamese reason for a dropped realtime socket. Raw transport text
/// ("close_notify", TLS resets) never reaches the banner/log as-is.
fn drop_reason(e: &str) -> &'static str {
    let l = e.to_lowercase();
    if l.contains("không phản hồi") || l.contains("hết thời gian") || l.contains("timeout") {
        "Mạng chậm, Zalo chưa phản hồi"
    } else if l.contains("401") || l.contains("403") {
        "Phiên đăng nhập cần làm mới"
    } else {
        "Zalo tạm ngắt kết nối"
    }
}

/// Groups fetched with recent messages in the first sync pass; the rest load when opened.
const FIRST_PAGE_GROUPS: usize = 150;

/// Full sync: friends (with birthdays) -> groups -> recent group messages.
/// Direct-chat history is not stored on Zalo's servers for web sessions: recent
/// direct messages arrive through the socket (cmd 510) instead.
fn profile_json(key: &str, u: &Value) -> Value {
    let id = { let x = vstr(u, "userId"); if x.is_empty() { key.split('_').next().unwrap_or(key).to_string() } else { x } };
    let dn = vstr(u, "displayName");
    json!({"id": id, "name": if dn.is_empty() { vstr(u, "zaloName") } else { dn }, "phone": vstr(u, "phoneNumber"),
           "avatar": vstr(u, "avatar"), "birthday": birthday(u)})
}

/// Friends whose list entry has no phone: ask their profiles (Zalo shows numbers there).
async fn fill_phones(c: &ZaloClient, friends: &[RemoteContact], tx: &mpsc::Sender<ServerEvent>) {
    let missing: Vec<String> = friends.iter().filter(|f| f.phone.is_empty()).map(|f| f.id.clone()).take(3000).collect();
    if missing.is_empty() {
        return;
    }
    let mut found = 0;
    for chunk in missing.chunks(100) {
        let Ok(info) = c.user_info(chunk).await else { break };
        let list: Vec<RemoteContact> = info
            .iter()
            .map(|(k, u)| profile_json(k, u))
            .filter(|p| !vstr(p, "phone").is_empty() || !vstr(p, "birthday").is_empty())
            .filter_map(|p| {
                let f = friends.iter().find(|f| f.id == vstr(&p, "id"))?;
                Some(RemoteContact { phone: vstr(&p, "phone"), birthday: if f.birthday.is_empty() { vstr(&p, "birthday") } else { f.birthday.clone() }, ..f.clone() })
            })
            .collect();
        found += list.len();
        if !list.is_empty() {
            let _ = tx.send(ServerEvent::Contacts(list)).await;
        }
    }
    let _ = tx.send(status("info", format!("Đã bổ sung số điện thoại cho {found}/{} bạn bè (người ẩn số sẽ không hiện)", missing.len()))).await;
}

async fn full_sync(c: Arc<ZaloClient>, me: String, tx: mpsc::Sender<ServerEvent>) {
    let _ = tx.send(status("contacts", "Đang tải danh bạ…")).await;
    let friends = match c.friends().await {
        Ok(f) => f,
        Err(e) => {
            // Partial failure: keep syncing the rest instead of a red banner that
            // hangs over the whole pass (the final status reports the outcome).
            let _ = tx.send(status("info", format!("Chưa tải được danh bạ lần này: {e}"))).await;
            Vec::new()
        }
    };
    let contacts: Vec<RemoteContact> = friends
        .iter()
        .map(|u| {
            let dn = vstr(u, "displayName");
            RemoteContact {
                id: vstr(u, "userId"),
                name: if dn.is_empty() { vstr(u, "zaloName") } else { dn },
                phone: vstr(u, "phoneNumber"),
                avatar: vstr(u, "avatar"),
                is_friend: true,
                birthday: birthday(u),
            }
        })
        .filter(|c| !c.id.is_empty())
        .collect();
    let n_friends = contacts.len();
    let _ = tx.send(ServerEvent::Contacts(contacts.clone())).await;
    {
        let (c2, tx2) = (c.clone(), tx.clone());
        tokio::spawn(async move { fill_phones(&c2, &contacts, &tx2).await });
    }

    let _ = tx.send(status("groups", format!("Đã tải {n_friends} bạn bè. Đang tải nhóm…"))).await;
    let groups = async {
        let ids = c.group_ids().await?;
        c.group_info(&ids).await
    }
    .await;
    let info = match groups {
        Ok(i) => i,
        Err(e) => {
            let _ = tx.send(status("info", format!("Chưa tải được danh sách nhóm lần này: {e}"))).await;
            Default::default()
        }
    };
    let convs: Vec<RemoteConversation> = info
        .iter()
        .map(|(gid, g)| RemoteConversation {
            id: format!("g_{}", gid),
            kind: 1,
            title: vstr(g, "name"),
            avatar: vstr(g, "avt"),
            peer: None,
            members: g.get("memberIds").and_then(|v| v.as_array()).map(|a| a.iter().map(|x| vstr(&json!({"x": x}), "x")).collect()).unwrap_or_default(),
        })
        .collect();
    let n_groups = convs.len();
    let gids: Vec<String> = info.keys().cloned().collect();
    let _ = tx.send(ServerEvent::Conversations(convs)).await;
    // Mute and pin state as set on the phone (so ZaLEHA rings/pins the same way).
    match c.mutes().await {
        Ok(mutes) => {
            let pinned = c.pinned_convs().await.ok();
            let _ = tx.send(ServerEvent::ConvState { mutes, pinned }).await;
        }
        Err(e) => {
            let _ = tx.send(status("info", format!("Chưa đồng bộ được trạng thái tắt chuông: {e}"))).await;
        }
    }

    let total = gids.len().min(FIRST_PAGE_GROUPS);
    let mut msgs = 0usize;
    let mut failed = 0usize;
    let mut empty = 0usize;
    let mut first_err = String::new();
    for (i, gid) in gids.iter().take(total).enumerate() {
        if i % 5 == 0 {
            let _ = tx.send(status("messages", format!("Đang tải tin nhắn nhóm {}/{}…", i + 1, total))).await;
        }
        match c.cloud_messages(gid, None).await {
            Ok(list) => {
                let parsed: Vec<_> = list.iter().filter(|m| !parse::is_undo(m)).filter_map(|m| parse::message(&me, m, true)).collect();
                msgs += parsed.len();
                if list.is_empty() {
                    empty += 1;
                }
                if !parsed.is_empty() {
                    let _ = tx.send(ServerEvent::History(parsed)).await;
                }
            }
            Err(e) => {
                failed += 1;
                if first_err.is_empty() {
                    // Error text only (code + server message), never message content.
                    first_err = e.to_string().chars().take(120).collect();
                }
            }
        }
    }
    if failed > 0 || empty > 0 {
        let mut t = format!("Chẩn đoán tin nhóm: {} nhóm có tin, {} nhóm trống, {} nhóm lỗi", total - failed - empty, empty, failed);
        if !first_err.is_empty() {
            t.push_str(&format!(" — lỗi đầu tiên: {first_err}"));
        }
        let _ = tx.send(status("info", t)).await;
    }
    let mut text = format!("Đồng bộ xong: {n_friends} bạn bè, {n_groups} nhóm, {msgs} tin nhắn nhóm");
    if failed > 0 {
        text.push_str(&format!(" ({failed} nhóm chưa tải được tin)"));
    }
    if empty > 0 {
        text.push_str(&format!(" · {empty} nhóm chưa có tin trên máy chủ: dùng \"Lấy tin nhắn cũ từ điện thoại\""));
    }
    let _ = tx.send(ServerEvent::Sync(json!({"phase": "done", "text": text, "friends": n_friends, "groups": n_groups, "messages": msgs}))).await;
}

#[async_trait]
impl Connection for ZaloConnection {
    async fn start(self: Arc<Self>, tx: mpsc::Sender<ServerEvent>, _since_ts: i64) -> Result<()> {
        if self.credentials.is_empty() {
            return Err(anyhow!("Thiếu phiên đăng nhập, hãy đăng nhập lại tài khoản này"));
        }
        let me = self.clone();
        tokio::spawn(async move {
            let mut backoff = 2u64;
            loop {
                let _ = tx.send(status("connecting", "Đang đăng nhập Zalo…")).await;
                let client = match ZaloClient::connect(&me.credentials).await {
                    Ok(c) => Arc::new(c),
                    Err(e) => {
                        let es = e.to_string();
                        let auth = is_auth_error(&es);
                        if auth {
                            // Zalo revoked this web session (another Zalo Web/PC login, or logged out on
                            // the phone). Retrying cannot help: ask for a new QR login.
                            let _ = tx.send(ServerEvent::Sync(json!({"phase": "error", "auth": true,
                                "text": "Zalo đã huỷ phiên đăng nhập của tài khoản này (thường do vừa đăng nhập Zalo Web/Zalo PC cùng tài khoản, hoặc đăng xuất trên điện thoại). Bấm \"Đăng nhập lại\" và quét QR — tin nhắn trên máy vẫn giữ nguyên."}))).await;
                        } else {
                            // Transient: "reconnecting", never a red error. The UI
                            // only surfaces it subtly after >30s offline.
                            let _ = tx.send(status("reconnecting", format!("Chưa nối được Zalo ({}) — đang tự thử lại…", crate::util::safe_err(&es)))).await;
                        }
                        let _ = tx.send(ServerEvent::Disconnected(crate::util::safe_err(&es))).await;
                        let wait = if auth { std::time::Duration::from_secs(1800) } else { jittered(backoff) };
                        backoff = (backoff * 2).min(60);
                        tokio::select! {
                            _ = tokio::time::sleep(wait) => continue,
                            _ = me.stop.notified() => return,
                        }
                    }
                };
                backoff = 2;
                *me.client.write().await = Some(client.clone());
                // REST works from here on (sending, CRM) even if realtime fails.
                let _ = tx.send(ServerEvent::Connected).await;
                // Full sync on first connect and after > 5 minutes offline.
                let due = me.last_sync.lock().map(|t| t.elapsed() > std::time::Duration::from_secs(300)).unwrap_or(true);
                if due {
                    *me.last_sync.lock() = Some(std::time::Instant::now());
                    let (txc, cc, uid) = (tx.clone(), client.clone(), client.uid.clone());
                    tokio::spawn(full_sync(cc, uid, txc));
                }
                // Realtime: rotate through the advertised socket hosts with backoff,
                // re-login only after repeated failures or every 30 minutes.
                let logged_in = std::time::Instant::now();
                let mut fails = 0u32;
                // Stagger the starting socket host per account so 3 accounts
                // dropped together do not all hammer the same host first.
                let seed: usize = me.uid.bytes().fold(0usize, |a, b| a.wrapping_mul(31).wrapping_add(b as usize));
                let mut idx = seed % client.ws_count().max(1);
                loop {
                    let started = std::time::Instant::now();
                    let reason = listener::run(client.clone(), me.uid.clone(), tx.clone(), me.stop.clone(), idx).await;
                    match reason {
                        listener::End::Stopped => {
                            *me.client.write().await = None;
                            return;
                        }
                        listener::End::Duplicate => {
                            // Another device (ZaLEHA on a second phone, Zalo Web/PC) took the realtime
                            // socket. The session itself stays valid, so REST (sending, CRM) keeps
                            // working here. Reconnecting on a timer would kick the other device in a
                            // loop: take the socket back only when the user opens the app on this one.
                            let _ = tx.send(ServerEvent::Sync(json!({"phase": "shared",
                                "text": "Tài khoản đang mở trên máy khác. Máy này vẫn gửi tin được; mở ZaLEHA trên máy này để nhận tin realtime."}))).await;
                            tokio::select! {
                                _ = FOREGROUND.notified() => {},
                                _ = tokio::time::sleep(std::time::Duration::from_secs(6 * 3600)) => {},
                                _ = me.stop.notified() => return,
                            }
                            break;
                        }
                        listener::End::Closed(e) => {
                            // A socket that stayed up a while was healthy: this
                            // drop is a fresh blip, not a failure streak.
                            if started.elapsed() > std::time::Duration::from_secs(45) {
                                fails = 0;
                            }
                            fails += 1;
                            idx += 1;
                            // NOTE: do not rewind last_sync here. The old
                            // "now-240s" hack made every flap that lasted ~60s
                            // trigger a full sync (friends+groups+150 group
                            // histories) on reconnect — heavy REST load right
                            // when the server is already dropping us, feeding
                            // the flap loop. Full sync stays due only after a
                            // real >5min gap; missed group messages are
                            // backfilled by gap-fill on reconnect (session.rs)
                            // and 1-1 recent messages replay via cmd 510.
                            // Zalo drops idle sockets routinely: a transient
                            // drop is "reconnecting" (subtle, >30s only in UI),
                            // never a red error phase. Auth is the only red.
                            let _ = tx.send(status("reconnecting", format!("{} — đang kết nối lại với Zalo…", drop_reason(&e)))).await;
                            // 1,2,4,8,15,30s cap, jittered (was 3..120s: the
                            // 24s wait in the user's log was the 4th failure,
                            // which also flipped the banner red).
                            let base = [1u64, 2, 4, 8, 15, 30][(fails as usize - 1).min(5)];
                            tokio::select! {
                                _ = tokio::time::sleep(jittered(base)) => {},
                                _ = me.stop.notified() => return,
                            }
                            // Dead session (401/403 on the socket): re-login
                            // now instead of hammering every host. Otherwise
                            // re-login only after repeated failures / 30min.
                            let authish = e.contains("401") || e.contains("403");
                            if authish || fails as usize >= client.ws_count().max(1) * 3 || logged_in.elapsed() > std::time::Duration::from_secs(1800) {
                                break;
                            }
                        }
                    }
                }
                *me.client.write().await = None;
            }
        });
        Ok(())
    }

    async fn execute(&self, op: &Op, files: Vec<UploadFile>) -> Result<Option<Sent>> {
        let c = self.c().await?;
        match op {
            Op::Send(m) => {
                let t = thread(&m.conv_id)?;
                let to = t.id.clone();
                let mk = |r: &Value, cli: i64, mt: &str, text: &str| -> Option<Sent> {
                    let gid = vstr(r, "msgId");
                    let gid = if gid.is_empty() || gid == "0" { cli.to_string() } else { gid };
                    Some(Sent {
                        server_id: gid.clone(),
                        meta: json!({"gid": gid, "cli": cli.to_string(), "mt": mt, "from": c.uid, "to": to, "ts": crate::util::now_ms().to_string(), "text": text}),
                    })
                };
                let cli = if m.cli > 0 { m.cli } else { crate::util::now_ms() };
                match m.kind {
                    kind::STICKER if m.attach.get("zaloSticker").is_some() => {
                        let z = &m.attach["zaloSticker"];
                        let n = |k: &str| z.get(k).and_then(|v| v.as_i64().or_else(|| v.as_str().and_then(|s| s.parse().ok()))).unwrap_or(0);
                        let r = c.send_sticker(&t, n("id"), n("catId").max(n("cateId")), n("type").max(1), cli).await?;
                        Ok(mk(&r, cli, "chat.sticker", ""))
                    }
                    kind::TEXT | kind::STICKER => {
                        let styles = parse::spans_to_styles(&m.fmt);
                        let quote = if m.reply_meta.is_object() { Some(&m.reply_meta) } else { None };
                        let r = c.send_text(&t, &m.body, &styles, &parse::spans_to_mentions(&m.fmt), quote, cli).await?;
                        Ok(mk(&r, cli, "webchat", &m.body))
                    }
                    kind::POLL => {
                        if !t.group {
                            return Err(anyhow!("Zalo chỉ hỗ trợ bình chọn trong nhóm"));
                        }
                        let p = m.poll.as_ref().ok_or_else(|| anyhow!("poll"))?;
                        let r = c.create_poll(&t.id, &p.question, &p.options, p.multi).await?;
                        Ok(Some(Sent { server_id: vstr(&r, "poll_id"), meta: json!({"zaloPoll": vstr(&r, "poll_id")}) }))
                    }
                    kind::IMAGE => {
                        if files.is_empty() {
                            return Err(anyhow!("Ảnh không còn trong bộ nhớ đệm"));
                        }
                        let r = c.send_images(&t, &files, &m.body).await?;
                        Ok(mk(&r, cli, "chat.photo", "[Hình ảnh]"))
                    }
                    kind::VOICE => {
                        let f = files.into_iter().next().ok_or_else(|| anyhow!("Không còn tệp ghi âm"))?;
                        let r = c.send_voice(&t, &f).await?;
                        Ok(mk(&r, cli, "chat.voice", "[Tin nhắn thoại]"))
                    }
                    kind::VIDEO if files.len() == 1 && files[0].thumb.is_some() => {
                        let f = &files[0];
                        match c.send_video(&t, f, &m.body).await {
                            Ok(r) => Ok(mk(&r, cli, "chat.video.msg", "[Video]")),
                            Err(_) => {
                                // Fall back to a plain file so the clip still arrives.
                                let r = c.send_file(&t, f).await?;
                                Ok(mk(&r, cli, "share.file", &f.name))
                            }
                        }
                    }
                    _ => {
                        let mut last = None;
                        for f in files {
                            let r = c.send_file(&t, &f).await?;
                            last = mk(&r, cli, "share.file", &f.name);
                        }
                        if !m.body.trim().is_empty() {
                            let r = c.send_text(&t, &m.body, &parse::spans_to_styles(&m.fmt), &parse::spans_to_mentions(&m.fmt), None, cli + 1).await?;
                            if last.is_none() {
                                last = mk(&r, cli + 1, "webchat", &m.body);
                            }
                        }
                        last.ok_or_else(|| anyhow!("Không có tệp để gửi")).map(Some)
                    }
                }
            }
            Op::React { conv_id, meta, emoji, .. } => {
                if !meta.is_object() {
                    return Ok(None);
                }
                c.react(&thread(conv_id)?, meta, emoji.as_deref()).await?;
                Ok(None)
            }
            Op::Recall { conv_id, meta, .. } => {
                if meta.is_object() {
                    c.undo(&thread(conv_id)?, meta).await?;
                }
                Ok(None)
            }
            // Zalo pins are not exposed by the web API: kept local only.
            Op::Pin { .. } => Ok(None),
            Op::Vote { poll_id, options, .. } => {
                let detail = c.poll_detail(poll_id).await?;
                let ids: Vec<i64> = detail
                    .get("options")
                    .and_then(|v| v.as_array())
                    .map(|a| options.iter().filter_map(|i| a.get(*i as usize)).filter_map(|o| o.get("option_id").and_then(|x| x.as_i64())).collect())
                    .unwrap_or_default();
                c.vote_poll(poll_id, &ids).await?;
                Ok(None)
            }
        }
    }

    async fn typing(&self, conv_id: &str) -> Result<()> {
        self.c().await?.typing(&thread(conv_id)?).await
    }

    async fn seen(&self, conv_id: &str, meta: &Value) -> Result<()> {
        if !meta.is_object() {
            return Ok(());
        }
        self.c().await?.seen(&thread(conv_id)?, &[meta.clone()]).await
    }

    async fn delivered(&self, conv_id: &str, meta: &Value) -> Result<()> {
        if !meta.is_object() {
            return Ok(());
        }
        self.c().await?.delivered(&thread(conv_id)?, &[meta.clone()]).await
    }

    async fn load_history(&self, conv_id: &str, before: Option<String>) -> Result<Vec<RemoteMessage>> {
        let t = thread(conv_id)?;
        if !t.group {
            return Ok(vec![]);
        }
        let c = self.c().await?;
        let list = c.cloud_messages(&t.id, before.as_deref()).await?;
        Ok(list.iter().filter(|m| !parse::is_undo(m)).filter_map(|m| parse::message(&c.uid, m, true)).collect())
    }

    async fn delete_msg(&self, conv_id: &str, meta: &Value, only_me: bool) -> Result<()> {
        if !meta.is_object() || vstr(meta, "gid").is_empty() {
            return Ok(());
        }
        self.c().await?.delete_msg(&thread(conv_id)?, meta, only_me).await
    }

    async fn extra(&self, op: &str, a: &Value) -> Result<Value> {
        let c = self.c().await?;
        if op == "profiles" {
            // uid list -> [{id,name,phone,avatar,birthday}] from Zalo profiles.
            let ids: Vec<String> = a.get("ids").and_then(|v| v.as_array()).map(|l| l.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
            let info = c.user_info(&ids).await?;
            return Ok(Value::Array(info.iter().map(|(k, u)| profile_json(k, u)).collect()));
        }
        if op == "onlines" {
            return Ok(json!(c.friend_onlines().await?));
        }
        if op == "lastonline" {
            let ids: Vec<String> = a.get("ids").and_then(|v| v.as_array()).map(|l| l.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
            let mut out = serde_json::Map::new();
            for chunk in ids.chunks(8) {
                let res = futures_util::future::join_all(chunk.iter().map(|id| c.last_online(id))).await;
                for (id, r) in chunk.iter().zip(res) {
                    match r {
                        Ok(Some(ts)) => { out.insert(id.clone(), json!({"ts": ts})); }
                        Ok(None) => { out.insert(id.clone(), json!({"hidden": true})); }
                        Err(_) => {}
                    }
                }
            }
            return Ok(Value::Object(out));
        }
        if op == "group_members" {
            // gid -> [{id,name,phone,avatar}] (member ids from group info, names from profiles).
            let gid = vstr(a, "gid");
            let gid = gid.strip_prefix("g_").unwrap_or(&gid).to_string();
            let info = c.group_info(&[gid.clone()]).await?;
            let g = info.get(&gid).cloned().unwrap_or(Value::Null);
            let mut ids: Vec<String> = g.get("memVerList").and_then(|v| v.as_array()).map(|l| l.iter().filter_map(|x| x.as_str().map(|s| s.split('_').next().unwrap_or(s).to_string())).collect()).unwrap_or_default();
            if ids.is_empty() {
                ids = g.get("memberIds").and_then(|v| v.as_array()).map(|l| l.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
            }
            if let Some(cur) = g.get("currentMems").and_then(|v| v.as_array()) {
                for m in cur {
                    let id = vstr(m, "id");
                    if !id.is_empty() && !ids.contains(&id) {
                        ids.push(id);
                    }
                }
            }
            let admins: Vec<String> = g.get("adminIds").and_then(|v| v.as_array()).map(|l| l.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
            let creator = vstr(&g, "creatorId");
            let prof = c.user_info(&ids).await.unwrap_or_default();
            let mut out = Vec::new();
            for id in &ids {
                let p = prof.iter().find(|(k, _)| k.split('_').next() == Some(id.as_str())).map(|(k, u)| profile_json(k, u)).unwrap_or_else(|| json!({"id": id, "name": "", "phone": ""}));
                let mut p = p;
                p["role"] = json!(if *id == creator { "Trưởng nhóm" } else if admins.contains(id) { "Phó nhóm" } else { "Thành viên" });
                out.push(p);
            }
            return Ok(json!({"name": vstr(&g, "name"), "members": out}));
        }
        if op == "phones" {
            let phones: Vec<String> = a.get("phones").and_then(|v| v.as_array()).map(|l| l.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
            let r = c.users_by_phones(&phones).await?;
            return Ok(json!(r.into_iter().map(|(p, u, n)| json!({"phone": p, "uid": u, "name": n})).collect::<Vec<_>>()));
        }
        if op == "friend_requests" {
            return Ok(json!(c.friend_requests().await?));
        }
        if op == "friend_accept" {
            c.accept_friend(&vstr(a, "uid")).await?;
            return Ok(Value::Null);
        }
        if op == "friendreq" {
            c.send_friend_request(&vstr(a, "uid"), &vstr(a, "msg")).await?;
            return Ok(Value::Null);
        }
        if op == "stickers" {
            let kw = vstr(a, "q");
            let ids = c.sticker_suggest(&kw).await?;
            let details = futures_util::future::join_all(ids.iter().take(16).map(|id| c.sticker_detail(*id))).await;
            return Ok(Value::Array(
                details
                    .into_iter()
                    .flatten()
                    .map(|d| {
                        let id = d.get("id").and_then(|v| v.as_i64()).unwrap_or(0);
                        json!({"id": id, "catId": d.get("cateId").cloned().unwrap_or(json!(0)), "type": d.get("type").cloned().unwrap_or(json!(7)),
                               "url": parse::sticker_url(id), "text": vstr(&d, "text")})
                    })
                    .filter(|x| x["id"].as_i64().unwrap_or(0) > 0)
                    .collect(),
            ));
        }
        let conv = a.get("conv").and_then(|v| v.as_str()).unwrap_or("");
        let t = thread(conv)?;
        match op {
            "mute" => {
                let secs = a.get("seconds").and_then(|v| v.as_i64()).unwrap_or(-1);
                c.set_mute(&t, secs, a.get("on").and_then(|v| v.as_bool()).unwrap_or(true)).await?;
                Ok(Value::Null)
            }
            "pin" => c.set_pinned(&t, a.get("on").and_then(|v| v.as_bool()).unwrap_or(true)).await.map(|_| Value::Null),
            "unread" => c.add_unread_mark(&t).await.map(|_| Value::Null),
            "card" => c.send_card(&t, &vstr(a, "uid"), &vstr(a, "phone")).await,
            "reminder" => c.create_reminder(&t, &vstr(a, "title"), a.get("start").and_then(|v| v.as_i64()).unwrap_or(0), a.get("repeat").and_then(|v| v.as_i64()).unwrap_or(0)).await,
            "location" => c.send_location(&t, a.get("lat").and_then(|v| v.as_f64()).unwrap_or(0.0), a.get("lng").and_then(|v| v.as_f64()).unwrap_or(0.0), &vstr(a, "label"), &vstr(a, "address")).await,
            _ => Err(anyhow!("unknown op")),
        }
    }

    async fn rename(&self, what: &str, target: &str, name: &str) -> Result<()> {
        let c = self.c().await?;
        let id = target.trim_start_matches("u_").trim_start_matches("g_");
        match what {
            "self" => c.rename_self(name).await,
            "alias" => c.set_alias(id, name).await,
            "group" => c.rename_group(id, name).await,
            _ => Err(anyhow!("unknown rename")),
        }
    }

    async fn lookup_phones(&self, phones: &[String]) -> Result<Vec<(String, String, String)>> {
        self.c().await?.users_by_phones(phones).await
    }

    async fn sync_from_phone(&self, from_ms: i64, cache: std::path::PathBuf, tx: mpsc::Sender<ServerEvent>) -> Result<Value> {
        let c = self.c().await?;
        sync2::sync_messages(c, from_ms, &cache, tx).await
    }

    async fn credentials(&self) -> Option<String> {
        self.client.read().await.as_ref().and_then(|c| c.credentials().ok())
    }

    async fn stop(&self) {
        self.stop.notify_waiters();
        self.stop.notify_one();
    }
}
