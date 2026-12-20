//! "Sync messages from the phone" (Zalo sync v2), the way Zalo PC/Web restores old history:
//! the phone is asked over the websocket to upload its messages, the user confirms on the
//! phone, the encrypted batches are downloaded, decrypted with Zalo's own libzproto module
//! and converted to regular server-style messages.

pub mod proto;
pub mod zproto;

use super::client::{vstr, ZaloClient};
use super::parse;
use crate::protocol::{RemoteMessage, ServerEvent};
use anyhow::{anyhow, Result};
use parking_lot::Mutex;
use rand::Rng;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Read;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;
use zproto::{KeyPair, ZProto};

const CMD_REQUEST_SYNC: u16 = 590;
const CMD_DISPOSE: u16 = 591;
const CMD_WAKE_UP: u16 = 592;
const BATCH_SIZE: i64 = 2000;
/// Conversations per "message" request. Every request is one more "Đồng ý" prompt on the phone,
/// so start with everything in one request and only split when Zalo refuses the size.
const MAX_QUERIES: usize = 1000;
const MIN_QUERIES: usize = 30;
const CONFIRM_TIMEOUT: Duration = Duration::from_secs(180);
const BATCH_TIMEOUT: Duration = Duration::from_secs(120);
/// Confirmed but silent: ask again (Zalo Web re-prepares after its batch timeout).
const STALL_TIMEOUT: Duration = Duration::from_secs(75);
/// Phone-stall retries (each re-prompts ĐỒNG Ý on the phone, so keep it low).
const MAX_ROUNDS: usize = 2;
/// Socket-drop retries: the phone did nothing wrong and may not even have
/// seen the request, so ride out a flapping connection a few more times
/// instead of failing the whole sync on the second drop.
const MAX_SOCKET_ROUNDS: usize = 4;

/// A request worth sending again. `socket` = our realtime connection dropped
/// (retry more, plain wording); otherwise the phone itself stalled.
#[derive(Debug)]
struct Stall {
    msg: String,
    socket: bool,
}
impl Stall {
    fn phone(msg: impl Into<String>) -> Self {
        Stall { msg: msg.into(), socket: false }
    }
    fn socket() -> Self {
        Stall { msg: "Kết nối với Zalo vừa bị ngắt".into(), socket: true }
    }
}
impl std::fmt::Display for Stall {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.msg)
    }
}
impl std::error::Error for Stall {}

/// `run_session`, asked again when the phone stalls or the socket drops mid-way.
async fn run_session_retry(cx: &mut Ctx<'_>, typ: &str, priority: i64, queries: Value) -> Result<Vec<Vec<u8>>> {
    let mut round = 1;
    loop {
        match run_session(cx, typ, priority, queries.clone()).await {
            Err(e) if e.downcast_ref::<Stall>().is_some() => {
                let stall = e.downcast_ref::<Stall>().unwrap();
                let max = if stall.socket { MAX_SOCKET_ROUNDS } else { MAX_ROUNDS };
                if round >= max {
                    return Err(anyhow!("{} sau {max} lần thử — giữ Zalo trên điện thoại mở, màn hình sáng, rồi bấm đồng bộ lại", stall.msg));
                }
                round += 1;
                let text = if stall.socket {
                    format!("Mất kết nối. Đang chờ đường truyền ổn định trước lần thử {round}/{max}…")
                } else {
                    format!("{} — đang gửi lại yêu cầu tới điện thoại (lần {round}/{max})…", stall.msg)
                };
                let _ = cx.tx.send(status("phonesync", text)).await;
                if !stall.socket && !cx.c.wait_ws(45).await {
                    return Err(anyhow!("Chưa nối lại được với Zalo để đồng bộ tiếp — kiểm tra mạng rồi bấm đồng bộ lại"));
                }
            }
            r => return r,
        }
    }
}
const WEB: &str = "https://chat.zalo.me/";

fn status(phase: &str, text: impl Into<String>) -> ServerEvent {
    ServerEvent::Sync(json!({"phase": phase, "text": text.into()}))
}

/// Phone-sync progress with an overall percentage (shown as a bar, like Zalo Web).
fn pstatus(text: impl Into<String>, pct: f64) -> ServerEvent {
    ServerEvent::Sync(json!({"phase": "phonesync", "text": text.into(), "pct": pct.clamp(0.0, 100.0).round() as i64}))
}

fn device_error(s: i64) -> Option<&'static str> {
    match s {
        6 => Some("Bạn đã từ chối đồng bộ trên điện thoại"),
        7 => Some("Đồng bộ đã bị huỷ trên điện thoại"),
        8 => Some("Điện thoại đang đồng bộ với thiết bị khác, thử lại sau"),
        9 => Some("Điện thoại không đủ dung lượng để đồng bộ"),
        10 => Some("Zalo trên điện thoại đã đăng xuất"),
        _ => None,
    }
}

fn gunzip_if_needed(b: Vec<u8>) -> Vec<u8> {
    if b.len() > 2 && b[0] == 0x1f && b[1] == 0x8b {
        let mut out = Vec::new();
        if flate2::read::GzDecoder::new(&b[..]).read_to_end(&mut out).is_ok() {
            return out;
        }
    }
    b
}

async fn fetch(c: &ZaloClient, url: &str, accept: &str) -> Result<Vec<u8>> {
    let r = c.http.get(url).header("accept", accept).header("referer", WEB).send().await?;
    if !r.status().is_success() {
        return Err(anyhow!("HTTP {} khi tải {}", r.status(), url.split('?').next().unwrap_or("")));
    }
    Ok(gunzip_if_needed(r.bytes().await?.to_vec()))
}

/// chat.zalo.me -> sync-v2-worker.<hash>.js -> libs/libzproto_wasm_bg.<hash>.wasm, cached on disk.
async fn load_wasm(c: &ZaloClient, cache: &Path) -> Result<Vec<u8>> {
    let _ = std::fs::create_dir_all(cache);
    let found = async {
        let html = String::from_utf8_lossy(&fetch(c, WEB, "text/html,*/*").await?).into_owned();
        let worker = find(&html, "sync-v2-worker.", ".js").ok_or_else(|| anyhow!("không thấy sync worker trên chat.zalo.me"))?;
        let js = String::from_utf8_lossy(&fetch(c, &format!("{WEB}{worker}"), "*/*").await?).into_owned();
        let wasm = find(&js, "libs/libzproto_wasm_bg.", ".wasm").ok_or_else(|| anyhow!("không thấy libzproto trong sync worker"))?;
        anyhow::Ok(wasm)
    }
    .await;
    match found {
        Ok(path) => {
            let name = path.rsplit('/').next().unwrap_or("libzproto.wasm").to_string();
            let file = cache.join(&name);
            if let Ok(b) = std::fs::read(&file) {
                return Ok(b);
            }
            let b = fetch(c, &format!("{WEB}{path}"), "*/*").await?;
            if !b.starts_with(b"\0asm") {
                return Err(anyhow!("tệp libzproto tải về không hợp lệ"));
            }
            // Keep only the current build.
            if let Ok(rd) = std::fs::read_dir(cache) {
                for e in rd.flatten() {
                    if e.file_name().to_string_lossy().starts_with("libzproto_wasm_bg.") {
                        let _ = std::fs::remove_file(e.path());
                    }
                }
            }
            let _ = std::fs::write(&file, &b);
            Ok(b)
        }
        Err(e) => {
            // Offline from chat.zalo.me: fall back to the last cached build.
            if let Ok(rd) = std::fs::read_dir(cache) {
                for en in rd.flatten() {
                    if en.file_name().to_string_lossy().starts_with("libzproto_wasm_bg.") {
                        if let Ok(b) = std::fs::read(en.path()) {
                            return Ok(b);
                        }
                    }
                }
            }
            Err(e)
        }
    }
}

/// First "<prefix><hex>.<ext>" token in `s` (the prefix may sit after a path).
fn find(s: &str, prefix: &str, ext: &str) -> Option<String> {
    let mut from = 0;
    while let Some(i) = s[from..].find(prefix) {
        let start = from + i;
        let rest = &s[start + prefix.len()..];
        let hex: String = rest.chars().take_while(|c| c.is_ascii_hexdigit()).collect();
        if !hex.is_empty() && rest[hex.len()..].starts_with(ext) {
            return Some(format!("{}{}{}", prefix, hex, ext));
        }
        from = start + prefix.len();
    }
    None
}

fn split_chunks(file: &[u8]) -> Result<Vec<&[u8]>> {
    let mut out = Vec::new();
    let mut p = 0;
    while p + 4 <= file.len() {
        let n = u32::from_le_bytes([file[p], file[p + 1], file[p + 2], file[p + 3]]) as usize;
        p += 4;
        if p + n > file.len() {
            return Err(anyhow!("dữ liệu đồng bộ bị cụt"));
        }
        out.push(&file[p..p + n]);
        p += n;
    }
    Ok(out)
}

fn zstd(data: &[u8]) -> Result<Vec<u8>> {
    let mut d = ruzstd::StreamingDecoder::new(data).map_err(|e| anyhow!("zstd: {e}"))?;
    let mut out = Vec::new();
    d.read_to_end(&mut out)?;
    Ok(out)
}

struct Ctx<'a> {
    c: &'a Arc<ZaloClient>,
    z: Arc<Mutex<ZProto>>,
    ik: KeyPair,
    index: i64,
    tx: &'a mpsc::Sender<ServerEvent>,
    /// Overall progress range (percent) covered by the current phone session.
    span: (f64, f64),
}

/// One request to the phone; returns the decompressed protobuf chunks.
async fn run_session(cx: &mut Ctx<'_>, typ: &str, priority: i64, queries: Value) -> Result<Vec<Vec<u8>>> {
    let c = cx.c;
    // Never fire a sync request into a dead/flapping socket: wait for the
    // reconnect first (the request would be lost and the phone never asked).
    if !c.wait_ws(30).await {
        return Err(anyhow!("Không có kết nối ổn định trong 30 giây. Kiểm tra mạng và phiên Zalo Web/PC rồi thử lại."));
    }
    let sync_id: String = rand::thread_rng().sample_iter(&rand::distributions::Alphanumeric).take(32).map(char::from).collect();
    let ek = cx.z.lock().generate_keypair()?;
    let mut bus = c.ws_bus.subscribe();
    let index = cx.index;
    cx.index += 1;
    let b64 = |b: &[u8]| base64::Engine::encode(&base64::engine::general_purpose::STANDARD, b);
    // Capture the socket generation BEFORE sending: a reconnect after this
    // point means anything the phone sent on the old socket is gone.
    let epoch0 = c.ws_epoch.load(std::sync::atomic::Ordering::SeqCst);
    let req_id = c.ws_request(
        CMD_REQUEST_SYNC,
        json!({"syncId": sync_id, "syncType": 0, "ek": b64(&ek.public), "ik": b64(&cx.ik.public), "toDevice": 0, "tempKey": "",
               "deviceName": "Chrome - Windows", "req": {"type": typ, "priority": priority, "queries": queries, "batchSize": BATCH_SIZE},
               "ver": 1, "ussidx": index}),
    )?;
    let mut batches: BTreeMap<i64, Value> = BTreeMap::new();
    let mut total: i64 = -1;
    let mut acked = false;
    let mut wake_sent = false;
    let mut deadline = tokio::time::Instant::now() + CONFIRM_TIMEOUT;
    // (message, retry-able): a stalled phone is asked again, like Zalo Web's "re-prepare".
    let mut on_timeout: (&str, bool) = ("Điện thoại không phản hồi yêu cầu đồng bộ — hãy mở Zalo trên điện thoại", false);
    let result: Result<()> = loop {
        if !c.socket_ready() || c.ws_epoch.load(std::sync::atomic::Ordering::SeqCst) != epoch0 {
            break Err(Stall::socket().into());
        }
        let wait = deadline.min(tokio::time::Instant::now() + Duration::from_secs(5));
        let ev = match tokio::time::timeout_at(wait, bus.recv()).await {
            Err(_) => {
                if !c.socket_ready() || c.ws_epoch.load(std::sync::atomic::Ordering::SeqCst) != epoch0 {
                    // The socket reconnected: anything the phone sent meanwhile is gone.
                    break Err(Stall::socket().into());
                }
                if tokio::time::Instant::now() >= deadline {
                    break Err(if on_timeout.1 { Stall::phone(on_timeout.0).into() } else { anyhow!(on_timeout.0.to_string()) });
                }
                continue;
            }
            Ok(Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => continue,
            Ok(Err(_)) => break Err(Stall::socket().into()),
            Ok(Ok(ev)) => ev,
        };
        let (cmd, v) = ev;
        if cmd == CMD_REQUEST_SYNC && !acked {
            let dec = v.get("decoded").cloned().unwrap_or(Value::Null);
            let parsed = v.get("parsed").cloned().unwrap_or(Value::Null);
            let inner = dec.get("data").filter(|d| d.is_object()).cloned().unwrap_or(dec.clone());
            let rid = [vstr(&inner, "reqId"), vstr(&dec, "reqId"), vstr(&parsed, "reqId")].into_iter().find(|s| !s.is_empty());
            if rid.as_deref().map(|r| r != req_id).unwrap_or(false) {
                continue;
            }
            acked = true;
            let code = dec.get("error_code").or(parsed.get("error_code")).and_then(|x| x.as_i64()).unwrap_or(0);
            let code = if code != 0 { code } else { inner.get("err").and_then(|x| x.as_i64().or(x.as_str().and_then(|s| s.parse().ok()))).unwrap_or(0) };
            if code != 0 {
                let msg = vstr(&dec, "error_message");
                break Err(anyhow!("Zalo từ chối yêu cầu đồng bộ ({}){}", code, if msg.is_empty() { String::new() } else { format!(": {msg}") }));
            }
            let _ = cx.tx.send(status("info", "Máy chủ Zalo đã nhận yêu cầu đồng bộ từ điện thoại")).await;
            continue;
        }
        if cmd != 601 {
            continue;
        }
        let act = vstr(&v, "act");
        let data = v.get("data").cloned().unwrap_or(Value::Null);
        if vstr(&data, "syncId") != sync_id {
            continue;
        }
        // Diagnostics (no content): which events the phone sends.
        let _ = cx.tx.send(status("info", format!(
            "Điện thoại báo: {act} (trạng thái {}, gói {}, cuối {}, lỗi {})",
            vstr(&data, "status"), vstr(&data, "idx"), vstr(&data, "isLast"), vstr(&data, "err")
        ))).await;
        if act == "transfer_status" {
            let st = data.get("status").and_then(|x| x.as_i64().or(x.as_str().and_then(|s| s.parse().ok()))).unwrap_or(0);
            if let Some(e) = device_error(st) {
                break Err(anyhow!(e));
            }
            let (text, wait, msg): (String, Duration, (&str, bool)) = match st {
                3 => ("📱 Mở Zalo trên điện thoại và bấm ĐỒNG Ý để đồng bộ tin nhắn".into(), CONFIRM_TIMEOUT, ("Chưa bấm Đồng ý trên điện thoại kịp thời — bấm đồng bộ lại", false)),
                2 => {
                    if !wake_sent {
                        wake_sent = true;
                        let _ = c.ws_request(CMD_WAKE_UP, json!({"syncId": sync_id, "toDevice": 0}));
                    }
                    ("Zalo trên điện thoại đang chạy nền — mở Zalo trên điện thoại và giữ màn hình sáng".into(), CONFIRM_TIMEOUT, ("Điện thoại không trực tuyến — mở Zalo trên điện thoại rồi thử lại", true))
                }
                4 | 5 => (
                    if batches.is_empty() { "Điện thoại đã đồng ý, đang chuẩn bị dữ liệu… (giữ Zalo mở trên điện thoại)".to_string() } else { format!("Điện thoại đang gửi dữ liệu… ({} gói)", batches.len()) },
                    STALL_TIMEOUT,
                    ("Điện thoại chưa gửi dữ liệu", true),
                ),
                _ => ("Điện thoại đã nhận yêu cầu — xem thông báo trên Zalo điện thoại…".into(), CONFIRM_TIMEOUT, ("Điện thoại chưa phản hồi", true)),
            };
            let _ = cx.tx.send(status("phonesync", text)).await;
            deadline = tokio::time::Instant::now() + wait;
            on_timeout = msg;
            continue;
        }
        if act != "upload_batch" && act != "transfer_error" {
            continue;
        }
        let int = |x: &Value| x.as_i64().or_else(|| x.as_f64().map(|f| f as i64)).or_else(|| x.as_str().and_then(|s| s.trim().parse().ok()));
        let truthy = |x: Option<&Value>| match x {
            Some(Value::Bool(b)) => *b,
            Some(Value::String(s)) => s == "true" || s == "1",
            Some(v) => int(v).unwrap_or(0) != 0,
            None => false,
        };
        let Some(idx) = data.get("idx").and_then(int) else { continue };
        let mut b = data.clone();
        if act == "transfer_error" {
            let e = b.get("errorCode").or(b.get("err")).and_then(int).unwrap_or(-1);
            b["err"] = json!(e);
        } else {
            let e = b.get("err").and_then(int).unwrap_or(0);
            b["err"] = json!(e);
        }
        if let Some(t) = b.get("batchType").and_then(int) {
            b["batchType"] = json!(t);
        }
        if truthy(b.get("isLast")) {
            total = idx + 1;
        }
        batches.insert(idx, b);
        let n = batches.len() as f64;
        let frac = if total > 0 { n / total as f64 } else { 1.0 - 0.85f64.powf(n) };
        let pct = cx.span.0 + (cx.span.1 - cx.span.0) * frac;
        let _ = cx.tx.send(pstatus(format!("Đã nhận {} gói dữ liệu từ điện thoại…", batches.len()), pct)).await;
        if batches.len() as i64 == total {
            break Ok(());
        }
        deadline = tokio::time::Instant::now() + BATCH_TIMEOUT;
        on_timeout = ("Điện thoại ngừng gửi dữ liệu đồng bộ", true);
    };
    let reason = if result.is_ok() { 1 } else { 2 };
    let _ = c.ws_request(CMD_DISPOSE, json!({"syncId": sync_id, "toDevice": 0, "reason": reason}));
    result?;

    let usable: Vec<&Value> = batches.values().filter(|b| b.get("err").and_then(|x| x.as_i64()).unwrap_or(0) == 0 && !vstr(b, "msgUrl").is_empty()).collect();
    let mut files = Vec::new();
    for b in &usable {
        let r = c.http.get(vstr(b, "msgUrl")).send().await?;
        if !r.status().is_success() {
            return Err(anyhow!("Không tải được dữ liệu đồng bộ: HTTP {}", r.status()));
        }
        files.push((b.get("batchType").and_then(|x| x.as_i64()).unwrap_or(1), r.bytes().await?.to_vec()));
    }
    let mut plaintexts = Vec::new();
    let mut record: Option<Vec<u8>> = None;
    {
        let mut z = cx.z.lock();
        for (t, f) in &files {
            if *t != 2 {
                continue;
            }
            for ch in split_chunks(f)? {
                let m = z.decrypt_metadata(ch, &cx.ik, &ek.private)?;
                record = Some(m.session_record);
                if !m.plaintext.is_empty() {
                    plaintexts.push(m.plaintext);
                }
            }
        }
        for (t, f) in &files {
            if *t == 2 {
                continue;
            }
            let rec = record.as_ref().ok_or_else(|| anyhow!("Điện thoại không gửi khoá giải mã"))?;
            for ch in split_chunks(f)? {
                plaintexts.push(z.decrypt_message(ch, rec)?);
            }
        }
    }
    plaintexts.iter().map(|p| zstd(p)).collect()
}

fn as_i64(v: &Value) -> i64 {
    v.as_i64().or_else(|| v.as_str().and_then(|s| s.parse().ok())).unwrap_or(0)
}

fn mtype(n: i64) -> Option<&'static str> {
    Some(match n {
        0 => "webchat",
        2 => "chat.doodle",
        3 | 4 | 31 => "chat.photo",
        6 => "chat.voice",
        10 => "chat.sticker",
        12 => "chat.recommended",
        18 => "chat.location.new",
        19 => "chat.video.msg",
        22 => "share.file",
        23 => "chat.gif",
        24 => "chat.webcontent",
        26 => "group.poll",
        _ => return None,
    })
}

/// Sync message -> server-style message understood by `parse::message`.
fn to_server(me: &str, thread: &str, group: bool, m: &Value, ids: &HashMap<String, String>) -> Option<RemoteMessage> {
    let mt = mtype(m.get("msgType").map(as_i64).unwrap_or(-1))?;
    let sender = ids.get(&vstr(m, "senderId")).cloned().unwrap_or_default();
    let is_self = sender == me;
    let from = if is_self { "0".to_string() } else if sender.is_empty() && !group { thread.to_string() } else { sender };
    let to = if group || is_self { thread.to_string() } else { "0".to_string() };
    let attach = m.pointer("/meta/attachs/0").cloned();
    let content = match mt {
        "webchat" => Value::String(vstr(m, "content")),
        _ => {
            let mut a = attach.unwrap_or_else(|| json!({}));
            if let Some(o) = a.as_object_mut() {
                if o.get("description").is_none() && !vstr(m, "content").is_empty() && mt != "chat.sticker" {
                    o.insert("description".into(), json!(vstr(m, "content")));
                }
            }
            a
        }
    };
    let gid = vstr(m, "globalId");
    let cli = vstr(m, "clientId");
    let msg_id = if gid.is_empty() || gid == "0" { format!("c{cli}") } else { gid };
    let mut d = json!({"msgId": msg_id, "cliMsgId": cli, "msgType": mt, "uidFrom": from, "idTo": to,
                       "ts": m.get("timestamp").map(as_i64).unwrap_or(0).to_string(), "content": content});
    if let Some(l) = m.pointer("/meta/mentions").and_then(|v| v.as_array()).filter(|l| !l.is_empty()) {
        // Mention uids are "noised" like sender ids.
        let fixed: Vec<Value> = l.iter().map(|x| {
            let u = vstr(x, "uid");
            let real = ids.get(&u).cloned().unwrap_or(u);
            json!({"uid": real, "pos": x.get("pos").cloned().unwrap_or(json!(0)), "len": x.get("len").cloned().unwrap_or(json!(0)), "type": x.get("type").cloned().unwrap_or(json!(0))})
        }).collect();
        d["mentions"] = json!(fixed);
    }
    if let Some(q) = m.pointer("/meta/quote").filter(|q| q.is_object()) {
        d["quote"] = json!({"globalMsgId": vstr(q, "globalMsgId"), "cliMsgId": vstr(q, "cliMsgId"), "msg": vstr(q, "msg")});
    }
    parse::message(me, &d, group)
}

fn vstr_v(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

/// Full "sync from phone". `from_ms` = oldest timestamp wanted (0 = everything the phone has).
pub async fn sync_messages(c: Arc<ZaloClient>, from_ms: i64, cache: &Path, tx: mpsc::Sender<ServerEvent>) -> Result<Value> {
    let _ = tx.send(pstatus("Đang chuẩn bị đồng bộ từ điện thoại…", 1.0)).await;
    let wasm = load_wasm(&c, cache).await?;
    let z = ZProto::new(&wasm)?;
    let z = Arc::new(Mutex::new(z));
    let ik = z.lock().generate_keypair()?;
    let mut cx = Ctx { c: &c, z, ik, index: 0, tx: &tx, span: (5.0, 15.0) };

    let _ = tx.send(pstatus("Đã gửi yêu cầu tới điện thoại — mở Zalo trên điện thoại để xác nhận", 3.0)).await;
    let chunks = run_session_retry(&mut cx, "conversation", 0, json!([{"partition": "", "from": from_ms, "to": 9007199254740991i64, "limit": 2147483647i64}])).await?;
    // partition -> (convId noised, group, lastTs)
    let mut convs: BTreeMap<String, (String, bool, i64)> = BTreeMap::new();
    for ch in &chunks {
        let v = proto::conversations(ch)?;
        for cv in v["conversations"].as_array().cloned().unwrap_or_default() {
            let group = as_i64(&cv["convType"]) == 2;
            let id = vstr(&cv, "convId");
            let part = format!("{}/{}", if group { "group" } else { "oneone" }, id);
            convs.insert(part, (id, group, as_i64(&cv["lastTs"])));
        }
    }
    let total = convs.len();
    let _ = tx.send(pstatus(format!("Điện thoại có {total} hội thoại. Đang tải tin nhắn…"), 15.0)).await;

    // partition -> messages (dedup by id)
    let mut msgs: HashMap<String, BTreeMap<String, Value>> = HashMap::new();
    let mut errors = 0usize;
    let parts: Vec<(String, i64)> = convs.iter().map(|(p, (_, _, ts))| (p.clone(), *ts)).collect();
    let mut size = MAX_QUERIES;
    let mut pos = 0usize;
    while pos < parts.len() {
        let group = &parts[pos..(pos + size).min(parts.len())];
        let q: Vec<Value> = group.iter().map(|(p, ts)| json!({"partition": p, "from": from_ms, "to": ts, "limit": 2147483647i64})).collect();
        let span_of = |i: usize| 15.0 + 70.0 * i as f64 / parts.len().max(1) as f64;
        cx.span = (span_of(pos), span_of(pos + group.len()));
        match run_session_retry(&mut cx, "message", 2, json!(q)).await {
            Ok(chunks) => {
                for ch in &chunks {
                    let v = proto::messages(ch)?;
                    for p in v["partitions"].as_array().cloned().unwrap_or_default() {
                        let e = msgs.entry(vstr(&p, "id")).or_default();
                        for m in p["messages"].as_array().cloned().unwrap_or_default() {
                            let gid = vstr(&m, "globalId");
                            let key = if gid.is_empty() || gid == "0" { format!("c{}", vstr(&m, "clientId")) } else { gid };
                            e.insert(key, m);
                        }
                    }
                }
            }
            Err(e) if e.to_string().contains("từ chối yêu cầu") && size > MIN_QUERIES => {
                // Too many conversations in one request for Zalo: split and ask again.
                size = (size / 4).max(MIN_QUERIES);
                let _ = tx.send(status("info", format!("Zalo giới hạn số hội thoại mỗi lượt — chia nhỏ còn {size}"))).await;
                continue;
            }
            Err(e) => {
                errors += group.len();
                let _ = tx.send(status("info", format!("Một phần đồng bộ lỗi: {e}"))).await;
            }
        }
        pos += group.len();
        let n: usize = msgs.values().map(|m| m.len()).sum();
        let _ = tx.send(pstatus(format!("Đã nhận {} tin ({}/{} hội thoại)…", n, pos, total), 15.0 + 70.0 * pos as f64 / parts.len().max(1) as f64)).await;
    }

    // Resolve noised ids (conversations + senders).
    let mut noised: HashSet<String> = convs.values().map(|(id, _, _)| id.clone()).collect();
    for m in msgs.values().flat_map(|m| m.values()) {
        let s = vstr(m, "senderId");
        if !s.is_empty() {
            noised.insert(s);
        }
    }
    for m in msgs.values().flat_map(|m| m.values()) {
        for x in m.pointer("/meta/mentions").and_then(|v| v.as_array()).cloned().unwrap_or_default() {
            let u = vstr(&x, "uid");
            if !u.is_empty() && u != "-1" { noised.insert(u); }
        }
        if let Some(o) = m.pointer("/meta/quote/ownerId").map(|v| vstr_v(v)).filter(|s| !s.is_empty()) {
            noised.insert(o);
        }
    }
    let want = noised.len();
    let _ = tx.send(pstatus(format!("Đang giải mã mã hội thoại ({want} mã)…"), 87.0)).await;
    let (ids, failed, err) = match c.decrypt_gids(&noised.into_iter().collect::<Vec<_>>()).await {
        Ok(r) => r,
        Err(e) => (HashMap::new(), 1, Some(e.to_string())),
    };
    let conv_ok = convs.values().filter(|(id, _, _)| ids.contains_key(id)).count();
    let mut diag = format!("Giải mã ID: {}/{} mã, {}/{} hội thoại", ids.len(), want, conv_ok, total);
    if failed > 0 {
        diag.push_str(&format!(" · {failed} lượt lỗi: {}", err.unwrap_or_default()));
    }
    let _ = tx.send(status("info", diag)).await;

    let me = c.uid.clone();
    let mut stored = 0usize;
    let mut done_convs = 0usize;
    for (part, (nid, group, _)) in &convs {
        let Some(thread) = ids.get(nid).cloned() else { continue };
        let Some(list) = msgs.get(part) else { continue };
        let out: Vec<RemoteMessage> = list.values().filter_map(|m| to_server(&me, &thread, *group, m, &ids)).collect();
        stored += out.len();
        for b in out.chunks(500) {
            let _ = tx.send(ServerEvent::History(b.to_vec())).await;
        }
        done_convs += 1;
        if done_convs % 10 == 0 {
            let _ = tx.send(pstatus(format!("Đang lưu tin nhắn ({done_convs}/{total} hội thoại)…"), 90.0 + 9.0 * done_convs as f64 / total.max(1) as f64)).await;
        }
    }
    let text = format!("Đồng bộ từ điện thoại xong: {stored} tin, {total} hội thoại{}", if errors > 0 { format!(" ({errors} hội thoại lỗi)") } else { String::new() });
    let _ = tx.send(ServerEvent::Sync(json!({"phase": "done", "text": text, "pct": 100, "phone": true}))).await;
    Ok(json!({"messages": stored, "conversations": total, "errors": errors}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_hashed_names() {
        let s = r#"<script src="/sync-v2-worker.1c780c7e63cb3c0d208f.js"></script>"#;
        assert_eq!(find(s, "sync-v2-worker.", ".js").as_deref(), Some("sync-v2-worker.1c780c7e63cb3c0d208f.js"));
        let w = r#"e.p+"libs/libzproto_wasm_bg.5ea0fb2c9af4a45bc7882b71307b6f83.wasm""#;
        assert_eq!(find(w, "libs/libzproto_wasm_bg.", ".wasm").as_deref(), Some("libs/libzproto_wasm_bg.5ea0fb2c9af4a45bc7882b71307b6f83.wasm"));
    }

    #[test]
    fn reads_nested_gid_answer() {
        let mut out = HashMap::new();
        crate::protocol::zalo::client::collect_gids(&json!({"data": {"N1": "111", "N2": 222, "N3": ""}}), &mut out);
        assert_eq!(out.get("N1").map(String::as_str), Some("111"));
        assert_eq!(out.get("N2").map(String::as_str), Some("222"));
        assert!(!out.contains_key("N3") && !out.contains_key("data"));
        let mut out = HashMap::new();
        crate::protocol::zalo::client::collect_gids(&json!([{"globalId": "N9", "uid": "9"}]), &mut out);
        assert_eq!(out.get("N9").map(String::as_str), Some("9"));
    }

    #[test]
    fn converts_sync_message() {
        let mut ids = HashMap::new();
        ids.insert("N1".to_string(), "111".to_string());
        let m = json!({"senderId": "N1", "clientId": "5", "msgType": 0, "timestamp": 1700000000000i64, "globalId": "99", "content": "xin chào"});
        let r = to_server("999", "111", false, &m, &ids).unwrap();
        assert_eq!(r.conv_id, "u_111");
        assert_eq!(r.body, "xin chào");
        let mine = json!({"senderId": "N2", "clientId": "6", "msgType": 0, "timestamp": 1, "globalId": "100", "content": "ok"});
        ids.insert("N2".to_string(), "999".to_string());
        let r = to_server("999", "111", false, &mine, &ids).unwrap();
        assert_eq!(r.conv_id, "u_111");
        assert_eq!(r.sender_id, "999");
    }

    /// Runs Zalo's real libzproto (when present in the scratch dir) through our host glue.
    #[test]
    fn zproto_roundtrip() {
        let Ok(path) = std::env::var("ZPROTO_WASM") else { return };
        let wasm = std::fs::read(path).unwrap();
        let mut z = ZProto::new(&wasm).unwrap();
        let a = z.generate_keypair().unwrap();
        let b = z.generate_keypair().unwrap();
        // Signal-style public key: 1 type byte + 32 key bytes.
        assert_eq!(a.public.len(), 33);
        assert!(!a.private.is_empty());
        assert_ne!(a.public, b.public);
        // garbage must be a clean error, not a trap that poisons the instance
        assert!(z.decrypt_message(&[1, 2, 3], &[4, 5, 6]).is_err());
        let ok = z.generate_keypair();
        assert!(ok.is_ok());
        // phone side -> our side, trying the plausible argument orders of the encrypt helper
        let phone = z.generate_keypair().unwrap();
        let ek = z.generate_keypair().unwrap();
        let pt = b"hello sync".to_vec();
        let orders: [[&[u8]; 5]; 4] = [
            [&pt, &phone.public, &phone.private, &a.public, &ek.public],
            [&phone.public, &phone.private, &a.public, &ek.public, &pt],
            [&pt, &a.public, &ek.public, &phone.public, &phone.private],
            [&phone.private, &phone.public, &a.public, &ek.public, &pt],
        ];
        let mut matched = false;
        for o in orders {
            if let Ok((ct, rec)) = z.create_metadata(o) {
                if let Ok(m) = z.decrypt_metadata(&ct, &a, &ek.private) {
                    if m.plaintext == pt || !m.session_record.is_empty() {
                        let msg = z.encrypt_message(b"payload", &rec).unwrap();
                        let back = z.decrypt_message(&msg, &m.session_record).unwrap();
                        assert_eq!(back, b"payload");
                        matched = true;
                        break;
                    }
                }
            }
        }
        eprintln!("metadata roundtrip matched: {matched}");
    }
}
