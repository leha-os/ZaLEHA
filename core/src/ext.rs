//! User extensions ("Tiện ích & script"): small Rhai scripts run on every incoming
//! message of an account. A script sees a `msg` map and can call `reply`, `send`,
//! `react`, `log`… Actions are collected first and executed afterwards, with limits
//! (operation budget, max actions, per-conversation cooldown) so a script can never
//! freeze the app or spam a chat. Scripts are stored per account (soft delete).

use crate::protocol::RemoteMessage;
use crate::session::Session;
use anyhow::{anyhow, Result};
use chrono::{Datelike, Timelike};
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use rhai::{Array, Dynamic, Engine, Map as RMap, Scope};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;

const KEY: &str = "ext_list";
const LOG_KEY: &str = "ext_log";
const MAX_ACTIONS: usize = 5;
const COOLDOWN_MS: i64 = 20_000;
const LOG_KEEP: usize = 300;

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Reply(String),
    Send(String, String),
    React(String),
    Log(String),
    Webhook(String, String),
}

impl Action {
    fn describe(&self) -> String {
        match self {
            Action::Reply(t) => format!("Trả lời: {t}"),
            Action::Send(c, t) => format!("Gửi tới {c}: {t}"),
            Action::React(e) => format!("Thả cảm xúc {e}"),
            Action::Log(t) => format!("Log: {t}"),
            Action::Webhook(u, _) => format!("Webhook: {}", u.chars().take(60).collect::<String>()),
        }
    }
}

/// Memory for `once(key, seconds)`; cleared on app restart, capped in size.
static ONCE: Lazy<Mutex<HashMap<String, i64>>> = Lazy::new(|| Mutex::new(HashMap::new()));
/// Counter for `count(key, seconds)` (sliding window start, hits).
static COUNTS: Lazy<Mutex<HashMap<String, (i64, i64)>>> = Lazy::new(|| Mutex::new(HashMap::new()));

static COOLDOWN: Lazy<Mutex<HashMap<String, i64>>> = Lazy::new(|| Mutex::new(HashMap::new()));

fn engine(acts: Arc<Mutex<Vec<Action>>>) -> Engine {
    let mut e = Engine::new();
    e.set_max_operations(200_000);
    e.set_max_call_levels(24);
    e.set_max_expr_depths(64, 32);
    e.set_max_string_size(20_000);
    e.set_max_array_size(5_000);
    e.set_max_map_size(1_000);
    let a = acts.clone();
    e.on_print(move |s| a.lock().push(Action::Log(s.chars().take(500).collect())));
    let a = acts.clone();
    e.on_debug(move |s, _, _| a.lock().push(Action::Log(s.chars().take(500).collect())));
    let a = acts.clone();
    e.register_fn("reply", move |t: &str| a.lock().push(Action::Reply(t.to_string())));
    let a = acts.clone();
    e.register_fn("send", move |conv: &str, t: &str| a.lock().push(Action::Send(conv.to_string(), t.to_string())));
    let a = acts.clone();
    e.register_fn("react", move |emoji: &str| a.lock().push(Action::React(emoji.to_string())));
    let a = acts.clone();
    e.register_fn("log", move |t: Dynamic| a.lock().push(Action::Log(t.to_string().chars().take(500).collect())));
    let a = acts;
    e.register_fn("webhook", move |url: &str, body: &str| a.lock().push(Action::Webhook(url.to_string(), body.chars().take(2000).collect())));
    // Helpers
    e.register_fn("norm", |t: &str| crate::text::normalize::fold(t));
    e.register_fn("has", |t: &str, kw: &str| crate::text::normalize::fold(t).contains(&crate::text::normalize::fold(kw)));
    e.register_fn("has_any", |t: &str, kws: Array| {
        let f = crate::text::normalize::fold(t);
        kws.iter().any(|k| f.contains(&crate::text::normalize::fold(&k.to_string())))
    });
    e.register_fn("hour", || crate::crm::local(crate::util::now_ms()).hour() as i64);
    e.register_fn("minute", || crate::crm::local(crate::util::now_ms()).minute() as i64);
    // 0 = Chủ nhật … 6 = Thứ bảy
    e.register_fn("weekday", || crate::crm::local(crate::util::now_ms()).weekday().num_days_from_sunday() as i64);
    e.register_fn("today", || crate::crm::local(crate::util::now_ms()).format("%d/%m/%Y").to_string());
    e.register_fn("now_ms", crate::util::now_ms);
    // First Vietnamese phone number in a text ("" when none): 0912 345 678, +84 912.345.678…
    e.register_fn("find_phone", |t: &str| find_phone(t));
    // true only the first time `key` is seen within `secs` seconds
    e.register_fn("once", |key: &str, secs: i64| {
        let now = crate::util::now_ms();
        let mut m = ONCE.lock();
        if m.len() > 20_000 {
            m.retain(|_, t| now - *t < 86_400_000 * 7);
        }
        match m.get(key) {
            Some(t) if now - *t < secs.max(1) * 1000 => false,
            _ => {
                m.insert(key.to_string(), now);
                true
            }
        }
    });
    // how many times `key` was counted within the last `secs` seconds (this call included)
    e.register_fn("count", |key: &str, secs: i64| {
        let now = crate::util::now_ms();
        let mut m = COUNTS.lock();
        if m.len() > 20_000 {
            m.clear();
        }
        let e = m.entry(key.to_string()).or_insert((now, 0));
        if now - e.0 > secs.max(1) * 1000 {
            *e = (now, 0);
        }
        e.1 += 1;
        e.1
    });
    e.register_fn("month", || crate::crm::local(crate::util::now_ms()).month() as i64);
    e.register_fn("day", || crate::crm::local(crate::util::now_ms()).day() as i64);
    e.register_fn("has_link", |t: &str| {
        let l = t.to_lowercase();
        l.contains("http://") || l.contains("https://") || l.contains("www.")
    });
    e
}

fn find_phone(t: &str) -> String {
    let chars: Vec<char> = t.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_digit() || (chars[i] == '+' && chars.get(i + 1).map(|c| c.is_ascii_digit()).unwrap_or(false)) {
            let mut digits = String::new();
            let mut j = i;
            while j < chars.len() && (chars[j].is_ascii_digit() || " .-+".contains(chars[j])) {
                if chars[j].is_ascii_digit() {
                    digits.push(chars[j]);
                }
                j += 1;
            }
            let d = if let Some(rest) = digits.strip_prefix("84") { format!("0{rest}") } else { digits };
            if d.len() == 10 && d.starts_with('0') && !d.starts_with("00") {
                return d;
            }
            i = j.max(i + 1);
        } else {
            i += 1;
        }
    }
    String::new()
}

fn kind_name(k: i64) -> &'static str {
    match k {
        1 => "image",
        2 => "file",
        3 => "voice",
        4 => "sticker",
        5 => "poll",
        7 => "video",
        6 => "system",
        _ => "text",
    }
}

fn msg_map(m: &Value) -> RMap {
    let mut map = RMap::new();
    let g = |k: &str| m.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    map.insert("text".into(), g("text").into());
    map.insert("sender".into(), g("sender").into());
    map.insert("name".into(), g("name").into());
    map.insert("conv".into(), g("conv").into());
    map.insert("title".into(), g("title").into());
    map.insert("kind".into(), g("kind").into());
    map.insert("group".into(), m.get("group").and_then(|v| v.as_bool()).unwrap_or(false).into());
    map.insert("ts".into(), m.get("ts").and_then(|v| v.as_i64()).unwrap_or(0).into());
    map
}

/// Compile + run one script against a message; returns the collected actions.
pub fn run(code: &str, msg: &Value) -> Result<Vec<Action>> {
    let acts = Arc::new(Mutex::new(Vec::new()));
    let e = engine(acts.clone());
    let ast = e.compile(code).map_err(|err| anyhow!("Lỗi cú pháp: {err}"))?;
    let mut scope = Scope::new();
    scope.push("msg", msg_map(msg));
    e.run_ast_with_scope(&mut scope, &ast).map_err(|err| anyhow!("Lỗi khi chạy: {err}"))?;
    let out = acts.lock().clone();
    Ok(out)
}

pub fn check(code: &str) -> Result<()> {
    let e = engine(Arc::new(Mutex::new(Vec::new())));
    e.compile(code).map(|_| ()).map_err(|err| anyhow!("Lỗi cú pháp: {err}"))
}

// ---------------------------------------------------------------- storage

fn all(s: &Session) -> Vec<Value> {
    s.db.kv_get(KEY).and_then(|v| serde_json::from_str::<Vec<Value>>(&v).ok()).unwrap_or_default()
}

fn store(s: &Session, v: &[Value]) -> Result<()> {
    s.db.kv_set(KEY, &serde_json::to_string(v)?)
}

pub fn list(s: &Session) -> Vec<Value> {
    seed(s);
    all(s).into_iter().filter(|e| !e["is_deleted"].as_bool().unwrap_or(false)).collect()
}

/// First open: install the ready-made extensions, switched off, so the user only flips them on.
fn seed(s: &Session) {
    if s.db.kv_get("ext_seeded").is_some() {
        return;
    }
    let _ = s.db.kv_set("ext_seeded", "1");
    let mut v = all(s);
    let now = crate::util::now_ms();
    for (i, t) in templates().as_array().cloned().unwrap_or_default().into_iter().enumerate() {
        if t["preset"].as_bool() != Some(true) || v.iter().any(|e| e["name"] == t["name"]) {
            continue;
        }
        v.push(json!({"id": format!("p{now}{i}"), "name": t["name"], "code": t["code"], "enabled": false,
                      "scope": t["scope"], "desc": t["desc"], "updated": now, "is_deleted": false}));
    }
    let _ = store(s, &v);
}

pub fn save(s: &Session, a: &Value) -> Result<Value> {
    let name = a["name"].as_str().unwrap_or("").trim().to_string();
    let code = a["code"].as_str().unwrap_or("").to_string();
    if name.is_empty() {
        return Err(anyhow!("Hãy đặt tên tiện ích"));
    }
    if code.len() > 50_000 {
        return Err(anyhow!("Script quá dài"));
    }
    check(&code)?;
    let mut v = all(s);
    let now = crate::util::now_ms();
    let id = a["id"].as_str().filter(|x| !x.is_empty()).map(|x| x.to_string()).unwrap_or_else(|| format!("x{now}"));
    let item = json!({
        "id": id, "name": name, "code": code,
        "enabled": a["enabled"].as_bool().unwrap_or(true),
        "scope": a["scope"].as_str().unwrap_or("all"),
        "desc": a["desc"].as_str().map(String::from).or_else(|| v.iter().find(|e| e["id"] == id).and_then(|e| e["desc"].as_str().map(String::from))).unwrap_or_default(),
        "updated": now, "is_deleted": false,
    });
    match v.iter_mut().find(|e| e["id"] == id) {
        Some(e) => *e = item.clone(),
        None => v.push(item.clone()),
    }
    store(s, &v)?;
    Ok(item)
}

pub fn set_enabled(s: &Session, id: &str, on: bool) -> Result<()> {
    let mut v = all(s);
    for e in v.iter_mut().filter(|e| e["id"] == id) {
        e["enabled"] = json!(on);
        e["updated"] = json!(crate::util::now_ms());
    }
    store(s, &v)
}

pub fn delete(s: &Session, id: &str) -> Result<()> {
    let mut v = all(s);
    for e in v.iter_mut().filter(|e| e["id"] == id) {
        e["is_deleted"] = json!(true);
        e["enabled"] = json!(false);
        e["updated"] = json!(crate::util::now_ms());
    }
    store(s, &v)
}

pub fn log(s: &Session) -> Vec<Value> {
    s.db.kv_get(LOG_KEY).and_then(|v| serde_json::from_str::<Vec<Value>>(&v).ok()).unwrap_or_default()
}

fn append_log(s: &Session, entries: Vec<Value>) {
    if entries.is_empty() {
        return;
    }
    let mut l = log(s);
    l.extend(entries);
    let n = l.len();
    if n > LOG_KEEP {
        l.drain(0..n - LOG_KEEP);
    }
    let _ = s.db.kv_set(LOG_KEY, &serde_json::to_string(&l).unwrap_or_default());
}

// ---------------------------------------------------------------- runtime

/// Runs every enabled extension of the account on a live incoming message.
pub fn on_incoming(s: &Arc<Session>, m: &RemoteMessage) {
    let now = crate::util::now_ms();
    if m.ts < now - 10 * 60_000 {
        return; // history / backfill: never trigger
    }
    let exts: Vec<Value> = list(s).into_iter().filter(|e| e["enabled"].as_bool().unwrap_or(false)).collect();
    if exts.is_empty() {
        return;
    }
    let group = m.conv_id.starts_with('g');
    let title = s.db.conversation(&m.conv_id).ok().flatten().map(|c| c["title"].as_str().unwrap_or("").to_string()).unwrap_or_default();
    let msg = json!({
        "text": m.body, "sender": m.sender_id, "name": m.sender_name, "conv": m.conv_id,
        "title": title, "kind": kind_name(m.kind), "group": group, "ts": m.ts,
    });
    let mut logs = Vec::new();
    for e in exts {
        let scope = e["scope"].as_str().unwrap_or("all");
        if (scope == "user" && group) || (scope == "group" && !group) {
            continue;
        }
        let id = e["id"].as_str().unwrap_or("").to_string();
        let name = e["name"].as_str().unwrap_or("").to_string();
        match run(e["code"].as_str().unwrap_or(""), &msg) {
            Err(err) => logs.push(json!({"ts": now, "ext": name, "text": err.to_string(), "error": true})),
            Ok(actions) => {
                for a in actions.into_iter().take(MAX_ACTIONS) {
                    let res = execute(s, &id, m, &a);
                    let text = match &res {
                        Ok(()) => a.describe(),
                        Err(err) => format!("{} — lỗi: {err}", a.describe()),
                    };
                    logs.push(json!({"ts": now, "ext": name, "text": text, "error": res.is_err()}));
                }
            }
        }
    }
    append_log(s, logs);
}

fn execute(s: &Arc<Session>, ext_id: &str, m: &RemoteMessage, a: &Action) -> Result<()> {
    let cool = |conv: &str| -> Result<()> {
        let key = format!("{}/{}/{}", s.id, ext_id, conv);
        let now = crate::util::now_ms();
        let mut c = COOLDOWN.lock();
        if c.get(&key).map(|t| now - t < COOLDOWN_MS).unwrap_or(false) {
            return Err(anyhow!("bỏ qua (chống spam: tối đa 1 tin/20 giây mỗi hội thoại)"));
        }
        c.insert(key, now);
        Ok(())
    };
    match a {
        Action::Log(_) => Ok(()),
        Action::Webhook(url, body) => {
            // Only https to a public host; the script author configured it themselves.
            let ok_host = reqwest::Url::parse(url).map(|u| u.scheme() == "https" && {
                let h = u.host_str().unwrap_or("");
                !(h == "localhost" || h.starts_with("127.") || h.starts_with("10.") || h.starts_with("192.168.") || h.ends_with(".local"))
            }).unwrap_or(false);
            if ok_host {
                let (url, body) = (url.clone(), body.clone());
                if let Ok(core) = crate::api::core() {
                    core.rt.spawn(async move {
                        let _ = reqwest::Client::new().post(&url).timeout(std::time::Duration::from_secs(10))
                            .header("content-type", "application/json").body(body).send().await;
                    });
                }
            }
            Ok(())
        }
        Action::Reply(t) => {
            cool(&m.conv_id)?;
            s.send_text(&m.conv_id, t, None).map(|_| ())
        }
        Action::Send(conv, t) => {
            if s.db.conversation(conv).ok().flatten().is_none() {
                return Err(anyhow!("không có hội thoại {conv}"));
            }
            cool(conv)?;
            s.send_text(conv, t, None).map(|_| ())
        }
        Action::React(e) => s.react(&m.id, Some(e.clone())),
    }
}

/// Dry run used by the editor: nothing is sent.
pub fn test(code: &str, text: &str, group: bool) -> Value {
    let msg = json!({"text": text, "sender": "0", "name": "Nguyễn Văn An", "conv": if group { "g_test" } else { "u_test" },
                     "title": if group { "Nhóm thử" } else { "Nguyễn Văn An" }, "kind": "text", "group": group, "ts": crate::util::now_ms()});
    match run(code, &msg) {
        Ok(a) => json!({"ok": true, "actions": a.iter().map(|x| x.describe()).collect::<Vec<_>>()}),
        Err(e) => json!({"ok": false, "error": e.to_string()}),
    }
}

/// Ready-made scripts shown in the "Thêm tiện ích" sheet.
pub fn templates() -> Value {
    json!([
        {"name": "Tự trả lời ngoài giờ", "preset": true, "scope": "user", "desc": "Ngoài 8h–21h tự nhắn lại khách", "code":
"// Tự trả lời tin nhắn 1-1 ngoài giờ làm việc
let h = hour();
if h < 8 || h >= 21 {
    reply(\"Dạ em đã nhận tin, em sẽ phản hồi trong giờ làm việc (8h–21h) ạ.\");
}"},
        {"name": "Trả lời theo từ khoá", "preset": true, "scope": "all", "desc": "Khách hỏi giá/địa chỉ → tự trả lời", "code":
"// Không phân biệt dấu/hoa thường: has(\"gia\") khớp cả \"Giá\"
if has(msg.text, \"giá\") || has(msg.text, \"bao nhiêu\") {
    reply(\"Dạ anh/chị xem bảng giá giúp em ạ: *Gói A 199k*, *Gói B 299k*\");
} else if has_any(msg.text, [\"địa chỉ\", \"ở đâu\", \"shop ở\"]) {
    reply(\"Dạ shop ở {red:123 Đường ABC, Q.1, TP.HCM} ạ.\");
}"},
        {"name": "Tự thả tim người thân", "preset": true, "scope": "user", "desc": "Tin của người trong danh sách → ❤️", "code":
"// Ghi tên đúng như trong danh bạ Zalo
let ds = [\"Mẹ\", \"Bố\", \"Vợ yêu\"];
if ds.contains(msg.name) {
    react(\"❤️\");
}"},
        {"name": "Chuyển tin đơn hàng về nhóm", "scope": "all", "desc": "Tin có chữ \"đặt hàng\" → gửi sang 1 nhóm", "code":
"// Đổi g_123456 thành mã nhóm nhận (xem trong Tiện ích → Mã hội thoại)
let nhom = \"g_123456\";
if msg.conv != nhom && has_any(msg.text, [\"đặt hàng\", \"chốt đơn\", \"order\"]) {
    send(nhom, \"🛒 \" + msg.name + \" (\" + msg.title + \"): \" + msg.text);
}"},
        {"name": "Chào khách buổi sáng", "preset": true, "scope": "user", "desc": "Mỗi hội thoại 1 lần/ngày", "code":
"// Ghi lại để biết đã chào chưa (log chỉ để xem trong Nhật ký)
if hour() >= 8 && hour() < 12 && has_any(msg.text, [\"chào\", \"hello\", \"hi\"]) {
    reply(\"Chào buổi sáng \" + msg.name + \" ☀️ em có thể giúp gì ạ?\");
}"},
        {"name": "Cảm ơn khi khách báo đã chuyển khoản", "preset": true, "scope": "user", "desc": "\"đã ck\", \"chuyển khoản rồi\" → cảm ơn + xác nhận", "code":
"if has_any(msg.text, [\"đã chuyển\", \"chuyển khoản rồi\", \"đã ck\", \"ck rồi\", \"đã thanh toán\"]) {
    reply(\"Dạ em cảm ơn \" + msg.name + \" ạ 🙏 Em kiểm tra và xác nhận ngay cho mình nhé.\");
    react(\"❤️\");
}"},
        {"name": "Lưu SĐT khách gửi vào nhóm", "preset": true, "scope": "user", "desc": "Tin 1-1 có số điện thoại → chép sang nhóm lưu trữ", "code":
"// Đổi g_123456 thành mã nhóm lưu SĐT (xem trong Tiện ích → Mã hội thoại)
let nhom = \"g_123456\";
let sdt = find_phone(msg.text);
if sdt != \"\" {
    send(nhom, \"📇 \" + msg.name + \": \" + sdt + \" (\" + today() + \")\");
}"},
        {"name": "Tự thả tim ảnh được gửi tới", "preset": true, "scope": "user", "desc": "Ảnh/video trong chat 1-1 → ❤️", "code":
"if msg.kind == \"image\" || msg.kind == \"video\" {
    react(\"❤️\");
}"},
        {"name": "Báo vắng cuối tuần", "preset": true, "scope": "user", "desc": "Thứ 7, Chủ nhật tự báo nghỉ", "code":
"// weekday(): 0 = Chủ nhật, 6 = Thứ bảy
let d = weekday();
if d == 0 || d == 6 {
    reply(\"Dạ cuối tuần em nghỉ, thứ 2 em phản hồi ngay ạ. Cần gấp anh/chị gọi giúp em nhé.\");
}"},
        {"name": "Nhắc chốt đơn: xin địa chỉ + SĐT", "preset": true, "scope": "user", "desc": "Khách nói \"lấy\", \"chốt\" mà chưa có SĐT → xin thông tin", "code":
"if has_any(msg.text, [\"chốt\", \"lấy cái\", \"lấy mẫu\", \"mua\", \"đặt\"]) && find_phone(msg.text) == \"\" {
    reply(\"Dạ để em lên đơn, anh/chị gửi giúp em *Họ tên – SĐT – Địa chỉ nhận hàng* nhé ạ.\");
}"},
        {"name": "Cảnh báo link lạ trong nhóm", "preset": true, "scope": "group", "desc": "Thành viên gửi link → nhắc cẩn thận", "code":
"if has_link(msg.text) && !has_any(msg.text, [\"zalo.me\", \"youtube.com\", \"facebook.com\"]) {
    reply(\"⚠️ Mọi người cẩn thận khi bấm link lạ, không nhập mật khẩu/OTP nhé.\");
}"},
        {"name": "Báo bận khi đang họp/lái xe", "scope": "user", "desc": "Bật khi bận: báo lại 1 lần mỗi 30 phút/khách", "code":
"// Bật tiện ích này khi bận, tắt khi xong
if once(\"ban:\" + msg.conv, 1800) {
    reply(\"Dạ em đang bận chút, khoảng 30 phút nữa em nhắn lại ngay ạ 🙏\");
}"},
        {"name": "Chào khách mới (1 lần/ngày)", "preset": true, "scope": "user", "desc": "Mỗi khách chỉ được chào 1 lần trong ngày", "code":
"if once(\"chao:\" + msg.conv + \":\" + today(), 86400) {
    let buoi = if hour() < 11 { \"buổi sáng\" } else if hour() < 14 { \"buổi trưa\" } else if hour() < 18 { \"buổi chiều\" } else { \"buổi tối\" };
    reply(\"Chào \" + buoi + \" \" + msg.name + \" 😊 Em có thể hỗ trợ gì cho mình ạ?\");
}"},
        {"name": "Bảng trả lời theo sản phẩm", "preset": true, "scope": "user", "desc": "Danh sách từ khoá → câu trả lời, sửa dễ", "code":
"// Mỗi dòng: [từ khoá, câu trả lời]. Khớp dòng đầu tiên là dừng.
let bang = [
    [\"áo thun\", \"Áo thun cotton 159k, size S–XXL, có 6 màu ạ.\"],
    [\"quần jean\", \"Quần jean 289k, form slim/baggy, size 26–34 ạ.\"],
    [\"ship\", \"Ship toàn quốc 25k, đơn từ 500k freeship ạ.\"],
    [\"đổi trả\", \"Đổi trả trong 7 ngày nếu lỗi/không vừa ạ.\"],
];
for d in bang {
    if has(msg.text, d[0]) {
        reply(d[1]);
        break;
    }
}"},
        {"name": "Gửi STK khi khách hỏi", "preset": true, "scope": "user", "desc": "\"stk\", \"số tài khoản\", \"chuyển khoản\" → gửi STK", "code":
"// Sửa thông tin tài khoản của bạn
if has_any(msg.text, [\"stk\", \"số tài khoản\", \"so tk\", \"chuyển khoản sao\", \"ck vào đâu\", \"thanh toán sao\"]) {
    reply(\"Dạ STK: *0123456789* – Vietcombank – NGUYEN VAN A\\nNội dung: SĐT của mình ạ. Chuyển xong gửi em ảnh để em xác nhận nhé 🙏\");
}"},
        {"name": "Chuyển khiếu nại về nhóm quản lý", "scope": "user", "desc": "Tin có \"khiếu nại\", \"lừa đảo\", \"hoàn tiền\"… → báo nhóm", "code":
"// Đổi g_123456 thành mã nhóm quản lý (Tiện ích → Mã hội thoại)
let nhom = \"g_123456\";
if has_any(msg.text, [\"khiếu nại\", \"lừa đảo\", \"hoàn tiền\", \"bể\", \"hư\", \"lỗi\", \"thất vọng\", \"tệ\"]) {
    send(nhom, \"⚠️ Khiếu nại từ \" + msg.name + \": \" + msg.text);
    reply(\"Dạ em rất xin lỗi vì sự bất tiện 🙏 Quản lý sẽ liên hệ mình ngay ạ.\");
}"},
        {"name": "Thả tim khi được cảm ơn", "preset": true, "scope": "all", "desc": "\"cảm ơn\", \"thanks\", \"tks\" → ❤️", "code":
"if has_any(msg.text, [\"cảm ơn\", \"cám ơn\", \"thank\", \"tks\", \"thanks\"]) {
    react(\"❤️\");
}"},
        {"name": "Chống spam tin lặp lại", "scope": "user", "desc": "Gửi quá 6 tin/1 phút → nhắc 1 lần", "code":
"if count(\"spam:\" + msg.conv, 60) > 6 && once(\"spamwarn:\" + msg.conv, 600) {
    reply(\"Dạ em đã nhận đủ tin, mình chờ em chút để em trả lời lần lượt nhé ạ.\");
}"},
        {"name": "Xác nhận đơn khi có SĐT + địa chỉ", "preset": true, "scope": "user", "desc": "Khách gửi SĐT kèm địa chỉ → xác nhận đơn", "code":
"let sdt = find_phone(msg.text);
if sdt != \"\" && has_any(msg.text, [\"đường\", \"phường\", \"quận\", \"huyện\", \"xã\", \"tp\", \"tỉnh\", \"số nhà\"]) {
    reply(\"Dạ em đã nhận thông tin đơn ✅\\nSĐT: \" + sdt + \"\\nEm lên đơn và báo mã vận đơn cho mình sớm nhất ạ.\");
}"},
        {"name": "Thông báo nghỉ lễ/Tết", "scope": "user", "desc": "Trong khoảng ngày nghỉ → báo lịch nghỉ (1 lần/ngày/khách)", "code":
"// Sửa tháng và khoảng ngày nghỉ
let thang = 1;
let tu = 25;
let den = 31;
if month() == thang && day() >= tu && day() <= den && once(\"le:\" + msg.conv + \":\" + today(), 86400) {
    reply(\"🎉 Shop nghỉ Tết từ \" + tu + \"/\" + thang + \" đến \" + den + \"/\" + thang + \". Đơn sẽ được xử lý khi mở lại ạ. Chúc mình năm mới an khang!\");
}"},
        {"name": "Xin đánh giá khi khách đã nhận hàng", "preset": true, "scope": "user", "desc": "\"đã nhận hàng\", \"nhận được rồi\" → cảm ơn + xin đánh giá", "code":
"if has_any(msg.text, [\"đã nhận hàng\", \"nhận được hàng\", \"nhận được rồi\", \"hàng tới rồi\", \"đã nhận được\"]) {
    reply(\"Dạ em cảm ơn \" + msg.name + \" nhiều ạ 🥰 Mình dùng thấy ưng thì cho shop xin 1 đánh giá/feedback nhỏ nhé!\");
    react(\"❤️\");
}"},
        {"name": "Báo giờ mở cửa", "preset": true, "scope": "user", "desc": "Hỏi \"mấy giờ mở\", \"còn mở không\" → báo giờ", "code":
"if has_any(msg.text, [\"mấy giờ mở\", \"mấy giờ đóng\", \"còn mở\", \"giờ mở cửa\", \"mở cửa\"]) {
    reply(\"Dạ shop mở cửa *8h00 – 21h00* tất cả các ngày trong tuần ạ.\");
}"},
        {"name": "Ghi log khách nhắc tới đối thủ", "scope": "user", "desc": "Tin nhắc tên đối thủ → ghi vào Nhật ký", "code":
"let doi_thu = [\"shop abc\", \"cửa hàng xyz\"];
if has_any(msg.text, doi_thu) {
    log(\"Khách \" + msg.name + \" nhắc đối thủ\");
}"},
        {"name": "Script trống", "scope": "all", "desc": "Tự viết từ đầu", "code":
"// msg.text, msg.name, msg.sender, msg.conv, msg.title, msg.group, msg.kind
// reply(\"…\"), send(\"g_…\", \"…\"), react(\"❤️\"), log(\"…\")
// has(text, kw), has_any(text, [..]), norm(text), hour(), weekday(), today(), day(), month()
// once(\"khoá\", giây) → true lần đầu trong khoảng; count(\"khoá\", giây) → số lần
log(msg.name + \": \" + msg.text);
"}
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_phones() {
        assert_eq!(find_phone("sđt em 0912 345 678 nhé"), "0912345678");
        assert_eq!(find_phone("+84 912.345.678"), "0912345678");
        assert_eq!(find_phone("giá 199000 đ"), "");
    }

    #[test]
    fn runs_scripts_safely() {
        let m = json!({"text": "Cho hỏi GIA bao nhiêu", "name": "Mẹ", "conv": "u_1", "group": false});
        let a = run(r#"if has(msg.text, "giá") { reply("199k"); } if ["Mẹ"].contains(msg.name) { react("❤️"); }"#, &m).unwrap();
        assert_eq!(a, vec![Action::Reply("199k".into()), Action::React("❤️".into())]);
        // Infinite loops hit the operation budget instead of hanging.
        assert!(run("loop { }", &m).is_err());
        assert!(check("if (").is_err());
        for t in templates().as_array().unwrap() {
            check(t["code"].as_str().unwrap()).unwrap();
        }
    }
}
