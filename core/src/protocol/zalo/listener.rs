//! Zalo realtime websocket: binary frames `[ver u8][cmd u16 LE][sub u8] + JSON`.

use super::client::{vstr, ZaloClient};
use super::{crypto, parse};
use crate::protocol::ServerEvent;
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, Notify};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::Message as WsMsg;

pub enum End {
    Stopped,
    Duplicate,
    Closed(String),
}

fn frame(cmd: u16, sub: u8, data: &Value) -> Vec<u8> {
    let body = data.to_string();
    let mut out = Vec::with_capacity(4 + body.len());
    out.push(1u8);
    out.extend_from_slice(&cmd.to_le_bytes());
    out.push(sub);
    out.extend_from_slice(body.as_bytes());
    out
}

pub async fn run(c: Arc<ZaloClient>, my_uid: String, tx: mpsc::Sender<ServerEvent>, stop: Arc<Notify>, ws_idx: usize) -> End {
    let Some(url) = c.ws_url(ws_idx) else { return End::Closed("Không có máy chủ realtime".into()) };
    let mut req = match url.as_str().into_client_request() {
        Ok(r) => r,
        Err(e) => return End::Closed(e.to_string()),
    };
    {
        let h = req.headers_mut();
        h.insert("Origin", HeaderValue::from_static("https://chat.zalo.me"));
        if let Ok(v) = HeaderValue::from_str(&c.ua) {
            h.insert("User-Agent", v);
        }
        if let Ok(v) = HeaderValue::from_str(&c.cookie_header("https://chat.zalo.me/")) {
            h.insert("Cookie", v);
        }
        h.insert("Accept-Language", HeaderValue::from_static("vi-VN,vi;q=0.9,en;q=0.8"));
        h.insert("Accept-Encoding", HeaderValue::from_static("gzip, deflate, br"));
        h.insert("Cache-Control", HeaderValue::from_static("no-cache"));
        h.insert("Pragma", HeaderValue::from_static("no-cache"));
    }
    let ws = match tokio::time::timeout(Duration::from_secs(15), tokio_tungstenite::connect_async(req)).await {
        Ok(Ok((ws, _))) => ws,
        Ok(Err(e)) => return End::Closed(format!("Không kết nối được realtime: {e}")),
        Err(_) => return End::Closed("Hết thời gian kết nối realtime".into()),
    };
    let (mut sink, mut stream) = ws.split();
    let ping_ms = c.setting_i64("/features/socket/ping_interval", 20_000).clamp(10_000, 180_000) as u64;
    let mut ping = tokio::time::interval(Duration::from_millis(ping_ms));
    ping.tick().await;
    let mut keepalive = tokio::time::interval(Duration::from_secs(300));
    let mut resync = tokio::time::interval(Duration::from_secs(60));
    resync.tick().await;
    keepalive.tick().await;
    let mut cipher: Option<String> = None;
    let mut req_id = 0u64;
    let mut old_pages: std::collections::HashMap<u16, (u32, u64)> = std::collections::HashMap::new();
    let mut react_asked: Vec<u16> = Vec::new();
    let mut last_rx = tokio::time::Instant::now();
    // Mute/pin state as set on the phone, refreshed on every (re)connect and
    // then every keepalive tick — muting in Zalo must silence ZaLEHA too,
    // without waiting for a full sync.
    {
        let (cc, txc) = (c.clone(), tx.clone());
        tokio::spawn(async move {
            if let Ok(mutes) = cc.mutes().await {
                let pinned = cc.pinned_convs().await.ok();
                let _ = txc.send(ServerEvent::ConvState { mutes, pinned }).await;
            }
        });
    }
    let (out_tx, mut out_rx) = tokio::sync::mpsc::unbounded_channel::<Vec<u8>>();
    let handshake = tokio::time::sleep(Duration::from_secs(20));
    tokio::pin!(handshake);
    loop {
        tokio::select! {
            _ = &mut handshake, if cipher.is_none() => return End::Closed("Hết giờ chờ Zalo xác nhận phiên".into()),
            Some(f) = out_rx.recv() => {
                if sink.send(WsMsg::Binary(f)).await.is_err() {
                    return End::Closed("Mất kết nối".into());
                }
            }
            _ = stop.notified() => {
                let _ = sink.send(WsMsg::Close(None)).await;
                return End::Stopped;
            }
            _ = ping.tick() => {
                if sink.send(WsMsg::Binary(frame(2, 1, &json!({"eventId": crate::util::now_ms()})))).await.is_err() {
                    return End::Closed("Mất kết nối".into());
                }
            }
            _ = resync.tick() => {
                // Chống sót tin: mỗi phút xin lại tin gần đây (510/511), DB tự
                // khử trùng theo msgId. Tài khoản phụ hay sót khi realtime rớt gói.
                if cipher.is_some() {
                    for cmd in [510u16, 511u16] {
                        req_id += 1;
                        let d = json!({"first": true, "lastId": null, "preIds": [], "req_id": format!("req_{}", req_id)});
                        let _ = sink.send(WsMsg::Binary(frame(cmd, 1, &d))).await;
                    }
                }
            }
            _ = keepalive.tick() => {
                let cc = c.clone();
                tokio::spawn(async move { let _ = cc.keepalive().await; });
                let (cc, txc) = (c.clone(), tx.clone());
                tokio::spawn(async move {
                    if let Ok(mutes) = cc.mutes().await {
                        let pinned = cc.pinned_convs().await.ok();
                        let _ = txc.send(ServerEvent::ConvState { mutes, pinned }).await;
                    }
                });
            }
            msg = tokio::time::timeout(Duration::from_millis(ping_ms * 3).saturating_sub(last_rx.elapsed()), stream.next()) => {
                let msg = match msg {
                    Err(_) => return End::Closed("Realtime không phản hồi".into()),
                    Ok(None) => return End::Closed("Máy chủ đóng kết nối".into()),
                    Ok(Some(Err(e))) => return End::Closed(e.to_string()),
                    Ok(Some(Ok(m))) => m,
                };
                last_rx = tokio::time::Instant::now();
                let data = match msg {
                    WsMsg::Ping(payload) => {
                        if sink.send(WsMsg::Pong(payload)).await.is_err() {
                            return End::Closed("Mất kết nối".into());
                        }
                        continue;
                    }
                    WsMsg::Binary(b) => b,
                    WsMsg::Close(f) => {
                        if f.as_ref().map(|f| u16::from(f.code) == 3000).unwrap_or(false) {
                            return End::Duplicate;
                        }
                        return End::Closed("Máy chủ đóng kết nối".into());
                    }
                    _ => continue,
                };
                if data.len() < 5 {
                    continue;
                }
                let (ver, cmd, sub) = (data[0], u16::from_le_bytes([data[1], data[2]]), data[3]);
                let Ok(parsed) = serde_json::from_slice::<Value>(&data[4..]) else { continue };
                if ver == 1 && cmd == 1 && sub == 1 {
                    if let Some(k) = parsed.get("key").and_then(|v| v.as_str()) {
                        if k.is_empty() { continue; }
                        let first = cipher.is_none();
                        cipher = Some(k.to_string());
                        if !first { continue; }
                        // Publish only after the server confirms this connection.
                        c.ws_epoch.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        *c.ws_out.lock() = Some(out_tx.clone());
                        let _ = tx.send(ServerEvent::Connected).await;
                        let _ = tx.send(ServerEvent::Sync(json!({"phase":"online","text":"Đã kết nối realtime"}))).await;
                        // Ask for recent history of direct and group chats.
                        for cmd in [510u16, 511u16] {
                            req_id += 1;
                            let d = json!({"first": true, "lastId": null, "preIds": [], "req_id": format!("req_{}", req_id)});
                            let _ = sink.send(WsMsg::Binary(frame(cmd, 1, &d))).await;
                        }
                    }
                    continue;
                }
                if (590..=592).contains(&cmd) {
                    // Phone-sync request answers: hand to whoever waits on the bus.
                    let dec = if parsed.get("data").map(|d| d.is_string()).unwrap_or(false) && parsed.get("encrypt").is_some() {
                        crypto::decode_event(&parsed, cipher.as_deref()).ok()
                    } else { None };
                    let _ = c.ws_bus.send((cmd, json!({"parsed": parsed, "decoded": dec})));
                    continue;
                }
                if cmd == 3000 {
                    let _ = sink.send(WsMsg::Close(None)).await;
                    return End::Duplicate;
                }
                let decoded = match crypto::decode_event(&parsed, cipher.as_deref()) {
                    Ok(v) => v,
                    Err(e) => {
                        if matches!(cmd, 510 | 511 | 501 | 551 | 521 | 601 | 612 | 610 | 611) {
                            let _ = tx.send(ServerEvent::Sync(json!({"phase": "info", "text": format!("Không giải mã được gói tin {cmd}: {e}")}))).await;
                        }
                        continue;
                    }
                };
                let d = decoded.get("data").cloned().unwrap_or(Value::Null);
                if matches!(cmd, 510 | 511) && sub == 1 {
                    // Page further back through the "recent messages" the server keeps.
                    let list = d.get(if cmd == 511 { "groupMsgs" } else { "msgs" }).and_then(|v| v.as_array()).cloned().unwrap_or_default();
                    let oldest = list.iter().filter_map(|m| vstr(m, "msgId").parse::<u64>().ok()).min();
                    let (pages, prev) = old_pages.entry(cmd).or_insert((0u32, u64::MAX));
                    if let Some(id) = oldest {
                        // Stop when the server repeats itself (no older page).
                        if id < *prev && *pages < 12 {
                            *pages += 1;
                            *prev = id;
                            req_id += 1;
                            let q = json!({"first": true, "lastId": id.to_string(), "preIds": [], "req_id": format!("req_{}", req_id)});
                            tokio::time::sleep(Duration::from_millis(300)).await;
                            let _ = sink.send(WsMsg::Binary(frame(cmd, 1, &q))).await;
                        }
                    }
                }
                handle(&c, &my_uid, cmd, sub, &d, &tx).await;
                if matches!(cmd, 510 | 511) && sub == 1 && !react_asked.contains(&cmd) {
                    // After the recent messages are stored, ask for their reactions (610 1-1, 611 groups).
                    react_asked.push(cmd);
                    req_id += 1;
                    let q = json!({"first": true, "lastId": null, "preIds": [], "req_id": format!("req_{}", req_id)});
                    let _ = sink.send(WsMsg::Binary(frame(cmd + 100, 1, &q))).await;
                }
            }
        }
    }
}

async fn handle(c: &ZaloClient, me: &str, cmd: u16, sub: u8, d: &Value, tx: &mpsc::Sender<ServerEvent>) {
    let arr = |k: &str| d.get(k).and_then(|v| v.as_array()).cloned().unwrap_or_default();
    match (cmd, sub) {
        (501 | 551, 0) | (521, 0) => {
            let group = cmd == 521;
            for m in arr(if group { "groupMsgs" } else { "msgs" }) {
                if parse::is_undo(&m) {
                    if let Some((conv_id, msg_id)) = parse::undo(me, &m, group) {
                        let _ = tx.send(ServerEvent::Recall { conv_id, msg_id }).await;
                    }
                } else if let Some(rm) = parse::message(me, &m, group) {
                    let _ = tx.send(ServerEvent::Message(rm)).await;
                }
            }
        }
        (510, 1) | (511, 1) => {
            let group = cmd == 511;
            let list: Vec<_> = arr(if group { "groupMsgs" } else { "msgs" })
                .iter()
                .filter(|m| !parse::is_undo(m))
                .filter_map(|m| parse::message(me, m, group))
                .collect();
            if !list.is_empty() {
                let label = if group { "nhóm" } else { "1-1" };
            let _ = tx.send(ServerEvent::Sync(json!({"phase": "info", "text": format!("Realtime gửi {} tin {} gần đây", list.len(), label)}))).await;
                let _ = tx.send(ServerEvent::History(list)).await;
            }
        }
        (612, _) | (610, 1) | (611, 1) => {
            for r in arr("reacts").iter().chain(arr("reactGroups").iter()) {
                for (msg_id, user_id, emoji, action_id) in parse::reaction(me, r) {
                    let _ = tx.send(ServerEvent::Reaction { msg_id, user_id, emoji, action_id }).await;
                }
            }
        }
        (601, 0) => {
            for ctl in arr("controls") {
                let content = ctl.get("content").cloned().unwrap_or(Value::Null);
                if vstr(&content, "act_type") == "transfer_sync2" {
                    let data = match content.get("data") {
                        Some(Value::String(s)) => serde_json::from_str(s).unwrap_or(Value::Null),
                        Some(v) => v.clone(),
                        None => Value::Null,
                    };
                    let _ = c.ws_bus.send((601, json!({"act": vstr(&content, "act"), "data": data})));
                    continue;
                }
                if vstr(&content, "act_type") == "file_done" {
                    let file_id = vstr(&content, "fileId");
                    let url = content.pointer("/data/url").map(|u| vstr(&json!({"u": u}), "u")).unwrap_or_default();
                    if let Some(w) = c.upload_waiters.lock().remove(&file_id) {
                        let _ = w.send(url);
                    } else {
                        let mut e = c.early_done.lock();
                        if e.len() > 64 {
                            e.clear();
                        }
                        e.insert(file_id, url);
                    }
                }
            }
        }
        (602, 0) => {
            for a in arr("actions") {
                if vstr(&a, "act_type") != "typing" {
                    continue;
                }
                let inner: Value = serde_json::from_str(&format!("{{{}}}", vstr(&a, "data"))).unwrap_or(Value::Null);
                let act = vstr(&a, "act");
                let uid = vstr(&inner, "uid");
                let conv_id = if act == "gtyping" { format!("g_{}", vstr(&inner, "gid")) } else { format!("u_{}", uid) };
                let _ = tx.send(ServerEvent::Typing { conv_id, user_id: uid, name: String::new() }).await;
            }
        }
        (502, 0) | (522, 0) => {
            for x in arr("delivereds") {
                let _ = tx.send(ServerEvent::Status { msg_id: vstr(&x, "msgId"), status: 2 }).await;
            }
            for x in arr("seens").iter().chain(arr("groupSeens").iter()) {
                let _ = tx.send(ServerEvent::Status { msg_id: vstr(x, "msgId"), status: 3 }).await;
            }
        }
        _ => {}
    }
}
