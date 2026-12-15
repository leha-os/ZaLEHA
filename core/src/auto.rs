//! Automations, each configurable per account (Cài đặt › AI & tự động):
//!
//! * AI labels: classify a chat into the user's own labels (Gemini) and store them
//!   on the customer note; on-demand chat/group summaries.
//! * Transfer receipts: read bank-transfer screenshots (Gemini vision), append
//!   amount/bank/content to the customer note, tag by the user's keyword rules.
//! * Quick replies: templates with variables ({ten}, {gio}, custom ones), "/" picker.
//! * Reminders: "mai gọi lại", "3h chiều thứ 6 giao hàng"… parsed offline (or by
//!   Gemini) into reminders that the Android side turns into notifications.
//!
//! Nothing here logs message text; logs hold chat titles, times and outcomes.

use crate::events::emit;
use crate::protocol::{kind, RemoteMessage};
use crate::session::Session;
use crate::text::normalize::fold;
use anyhow::{anyhow, Result};
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime, Timelike};
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;

fn load_cfg(s: &Session, key: &str, defaults: Value) -> Value {
    let mut v = s.db.kv_get(key).and_then(|x| serde_json::from_str::<Value>(&x).ok()).unwrap_or(json!({}));
    for (k, dv) in defaults.as_object().unwrap() {
        if v.get(k).is_none() {
            v[k] = dv.clone();
        }
    }
    v
}

/// Saves only the keys present in `defaults`, keeping their JSON type.
fn save_cfg(s: &Session, key: &str, defaults: Value, a: &Value) -> Result<Value> {
    let mut cfg = load_cfg(s, key, defaults.clone());
    for (k, dv) in defaults.as_object().unwrap() {
        let Some(nv) = a.get(k) else { continue };
        let ok = match dv {
            Value::Bool(_) => nv.is_boolean(),
            Value::Number(_) => nv.is_number(),
            Value::String(_) => nv.is_string(),
            Value::Array(_) => nv.is_array(),
            Value::Object(_) => nv.is_object(),
            Value::Null => true,
        };
        if ok {
            cfg[k] = nv.clone();
        }
    }
    s.db.kv_set(key, &cfg.to_string())?;
    Ok(cfg)
}

fn strs(v: &Value) -> Vec<String> {
    v.as_array().map(|l| l.iter().filter_map(|x| x.as_str()).map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect()).unwrap_or_default()
}

fn now_local() -> NaiveDateTime {
    crate::crm::local(crate::util::now_ms())
}

fn push_log(s: &Session, title: &str, text: &str, ok: bool) {
    let mut l = crate::ai::log(s).as_array().cloned().unwrap_or_default();
    l.push(json!({"ts": crate::util::now_ms(), "title": title, "text": text, "ok": ok}));
    let n = l.len();
    if n > 300 {
        l.drain(0..n - 300);
    }
    let _ = s.db.kv_set("ai_log", &Value::Array(l).to_string());
}

// ---------------------------------------------------------------- customer note helpers

fn note_key(conv: &str) -> String {
    format!("{}{conv}", crate::pro::NOTE_PREFIX)
}

/// Edits the customer note in place (keeps every field, incl. `aiTags`).
fn note_edit(s: &Session, conv: &str, f: impl FnOnce(&mut Value)) {
    let mut v = s.db.kv_get(&note_key(conv)).and_then(|x| serde_json::from_str::<Value>(&x).ok()).unwrap_or(json!({"note": "", "tags": []}));
    f(&mut v);
    v["updated"] = json!(crate::util::now_ms());
    let _ = s.db.kv_set(&note_key(conv), &v.to_string());
    emit(json!({"type": "note_changed", "acc": s.id, "conv": conv}));
}

fn add_tags(v: &mut Value, tags: &[String]) {
    let mut cur = strs(&v["tags"]);
    for t in tags {
        if !cur.iter().any(|x| x.eq_ignore_ascii_case(t)) {
            cur.push(t.clone());
        }
    }
    cur.truncate(12);
    v["tags"] = json!(cur);
}

// ================================================================ 1. AI labels & summary

pub const LABEL_KEY: &str = "ai_label_cfg";

pub fn label_defaults() -> Value {
    json!({
        "enabled": false, "groups": false, "delaySec": 60, "replaceOld": true,
        "labels": [
            {"name": "Hỏi giá", "hint": "khách hỏi giá, xin báo giá, hỏi bao nhiêu tiền"},
            {"name": "Chốt đơn", "hint": "khách đồng ý mua, đặt hàng, gửi tên/SĐT/địa chỉ nhận"},
            {"name": "Khiếu nại", "hint": "phàn nàn, hàng lỗi, đòi đổi trả/hoàn tiền, bực tức"},
            {"name": "Hỏi giao hàng", "hint": "hỏi ship, phí ship, bao giờ nhận được hàng"},
            {"name": "Khách tiềm năng", "hint": "quan tâm sản phẩm nhưng chưa quyết định"}
        ],
        "summaryMax": 300, "summaryLines": 6,
        "summaryStyle": "Gạch đầu dòng ngắn: chủ đề chính, ai cần gì, quyết định đã chốt, việc cần làm, số tiền/ngày giờ quan trọng."
    })
}

pub fn label_cfg(s: &Session) -> Value {
    load_cfg(s, LABEL_KEY, label_defaults())
}

pub fn label_cfg_save(s: &Session, a: &Value) -> Result<Value> {
    let labels: Vec<Value> = a["labels"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|l| {
            let n = l["name"].as_str()?.trim().chars().take(30).collect::<String>();
            (!n.is_empty()).then(|| json!({"name": n, "hint": l["hint"].as_str().unwrap_or("").trim().chars().take(300).collect::<String>()}))
        })
        .take(20)
        .collect();
    let mut a = a.clone();
    if a.get("labels").is_some() {
        if labels.is_empty() {
            return Err(anyhow!("Cần ít nhất 1 nhãn"));
        }
        a["labels"] = json!(labels);
    }
    save_cfg(s, LABEL_KEY, label_defaults(), &a)
}

static LABEL_SEQ: Lazy<Mutex<HashMap<String, i64>>> = Lazy::new(Default::default);

async fn classify(s: &Session, conv: &str, cfg: &Value) -> Result<Vec<String>> {
    let hist = s.db.recent_for_ai(conv, 30);
    if hist.iter().all(|h| h.0) {
        return Ok(Vec::new());
    }
    let labels: Vec<(String, String)> =
        cfg["labels"].as_array().cloned().unwrap_or_default().iter().map(|l| (l["name"].as_str().unwrap_or("").to_string(), l["hint"].as_str().unwrap_or("").to_string())).collect();
    let list = labels.iter().map(|(n, h)| format!("- \"{n}\": {h}")).collect::<Vec<_>>().join("\n");
    let chat = hist.iter().map(|(mine, who, t)| format!("{}: {}", if *mine { "Shop" } else { who.as_str() }, t)).collect::<Vec<_>>().join("\n");
    let sys = format!(
        "Bạn phân loại hội thoại bán hàng trên Zalo. Chỉ chọn trong danh sách nhãn sau (đúng tên):\n{list}\n\
         Chọn 0-3 nhãn đúng nhất với tình trạng HIỆN TẠI của khách. Trả về JSON {{\"labels\": [\"...\"]}}."
    );
    let out = crate::ai::gemini(&sys, vec![json!({"role": "user", "parts": [{"text": chat}]})], true).await?;
    let v = crate::ai::parse_json(&out).unwrap_or(json!({}));
    Ok(strs(&v["labels"]).into_iter().filter(|x| labels.iter().any(|(n, _)| n == x)).take(3).collect())
}

/// Labels one chat now and stores the result on its note. Returns the labels.
pub fn label_now(s: &Session, conv: &str) -> Result<Vec<String>> {
    let cfg = label_cfg(s);
    let got = crate::api::core()?.rt.block_on(classify(s, conv, &cfg))?;
    apply_labels(s, conv, &got, cfg["replaceOld"].as_bool().unwrap_or(true));
    Ok(got)
}

fn apply_labels(s: &Session, conv: &str, got: &[String], replace: bool) {
    note_edit(s, conv, |v| {
        let old_ai = strs(&v["aiTags"]);
        if replace {
            let keep: Vec<String> = strs(&v["tags"]).into_iter().filter(|t| !old_ai.contains(t) || got.contains(t)).collect();
            v["tags"] = json!(keep);
        }
        add_tags(v, got);
        v["aiTags"] = json!(got);
    });
}

fn label_on_incoming(s: &Arc<Session>, m: &RemoteMessage) {
    let cfg = label_cfg(s);
    if !cfg["enabled"].as_bool().unwrap_or(false) || (m.conv_id.starts_with('g') && !cfg["groups"].as_bool().unwrap_or(false)) {
        return;
    }
    if m.kind != kind::TEXT && m.kind != kind::IMAGE {
        return;
    }
    // Debounce: classify once the customer has paused for `delaySec`.
    let key = format!("{}/{}", s.id, m.conv_id);
    let seq = {
        let mut l = LABEL_SEQ.lock();
        let e = l.entry(key.clone()).or_insert(0);
        *e += 1;
        *e
    };
    let (s, conv, delay) = (s.clone(), m.conv_id.clone(), cfg["delaySec"].as_i64().unwrap_or(60).clamp(5, 3600) as u64);
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(delay));
        if LABEL_SEQ.lock().get(&key).copied() != Some(seq) {
            return; // a newer message restarted the timer
        }
        let title = s.db.conv_title(&conv);
        let Ok(c) = crate::api::core() else { return };
        match c.rt.block_on(classify(&s, &conv, &cfg)) {
            Ok(got) => {
                apply_labels(&s, &conv, &got, cfg["replaceOld"].as_bool().unwrap_or(true));
                if !got.is_empty() {
                    push_log(&s, &title, &format!("Gắn nhãn: {}", got.join(", ")), true);
                }
            }
            Err(e) => push_log(&s, &title, &format!("Gắn nhãn lỗi: {e}"), false),
        }
    });
}

/// Summary of the last `summaryMax` messages of a chat (group or 1-1).
pub fn summarize(s: &Session, conv: &str, count: Option<i64>) -> Result<String> {
    let cfg = label_cfg(s);
    let n = count.unwrap_or_else(|| cfg["summaryMax"].as_i64().unwrap_or(300)).clamp(10, 1000);
    let hist = s.db.recent_for_ai(conv, n);
    if hist.len() < 3 {
        return Err(anyhow!("Hội thoại quá ngắn để tóm tắt"));
    }
    let chat = hist.iter().map(|(mine, who, t)| format!("{}: {}", if *mine { "Tôi" } else { who.as_str() }, t)).collect::<Vec<_>>().join("\n");
    let sys = format!(
        "Tóm tắt đoạn chat Zalo dưới đây bằng tiếng Việt, tối đa {} dòng. Yêu cầu: {}\nKhông bịa thông tin, không dùng markdown đậm/tiêu đề.",
        cfg["summaryLines"].as_i64().unwrap_or(6).clamp(2, 30),
        cfg["summaryStyle"].as_str().unwrap_or("")
    );
    let out = crate::api::core()?.rt.block_on(crate::ai::gemini(&sys, vec![json!({"role": "user", "parts": [{"text": chat}]})], false))?;
    if out.contains("[CHUYEN_NGUOI]") {
        return Err(anyhow!("Gemini không tóm tắt được đoạn chat này"));
    }
    Ok(out)
}

// ================================================================ 2. Transfer receipts

pub const RECEIPT_KEY: &str = "ai_receipt_cfg";

pub fn receipt_defaults() -> Value {
    json!({
        "enabled": false, "groups": false, "mine": false,
        "trigger": "keywords",
        "keywords": ["ck", "chuyển khoản", "đã chuyển", "bill", "thanh toán", "biên lai", "đã ck"],
        "tag": "Đã chuyển khoản",
        "rules": [{"kw": "coc", "tag": "Đã cọc"}, {"kw": "thanh toan", "tag": "Đã thanh toán"}],
        "notify": true
    })
}

pub fn receipt_cfg(s: &Session) -> Value {
    load_cfg(s, RECEIPT_KEY, receipt_defaults())
}

pub fn receipt_cfg_save(s: &Session, a: &Value) -> Result<Value> {
    if let Some(t) = a["trigger"].as_str() {
        if t != "always" && t != "keywords" {
            return Err(anyhow!("Kiểu kích hoạt không hợp lệ"));
        }
    }
    save_cfg(s, RECEIPT_KEY, receipt_defaults(), a)
}

fn image_ids(attach: &Value) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(items) = attach.get("items").and_then(|v| v.as_array()) {
        out.extend(items.iter().filter_map(|i| i["id"].as_str().map(String::from)));
    } else if let Some(id) = attach.get("id").and_then(|v| v.as_str()) {
        out.push(id.to_string());
    }
    out
}

/// JPEG, longest side ≤ 1600 px, for the vision call.
fn shrink(bytes: &[u8]) -> Result<Vec<u8>> {
    let img = image::load_from_memory(bytes)?;
    let img = if img.width().max(img.height()) > 1600 { img.resize(1600, 1600, image::imageops::FilterType::Triangle) } else { img };
    let mut buf = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 85).encode_image(&img.to_rgb8())?;
    Ok(buf)
}

pub fn money(n: i64) -> String {
    let s = n.abs().to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push('.');
        }
        out.push(c);
    }
    format!("{}{}đ", if n < 0 { "-" } else { "" }, out)
}

async fn read_receipt_image(s: &Session, media_id: &str) -> Result<Value> {
    crate::media::fetch_remote(&s.db, media_id, false).await?;
    let raw = crate::media::read(&s.db, media_id, false)?;
    let jpg = shrink(&raw)?;
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD.encode(jpg);
    let sys = "Bạn đọc ảnh chụp màn hình/biên lai chuyển khoản ngân hàng Việt Nam (app ngân hàng, ví điện tử, máy ATM). \
               Trả về JSON: {\"is_transfer\": bool, \"amount\": số tiền VND dạng số nguyên hoặc null, \"bank\": tên ngân hàng/ví, \
               \"content\": nội dung chuyển khoản, \"time\": thời gian giao dịch như trên ảnh, \"sender\": tên người chuyển, \
               \"receiver\": tên/số TK người nhận, \"ref\": mã giao dịch}. Nếu ảnh không phải biên lai chuyển khoản thành công: is_transfer=false.";
    let contents = vec![json!({"role": "user", "parts": [
        {"inline_data": {"mime_type": "image/jpeg", "data": b64}},
        {"text": "Đọc ảnh này."}
    ]})];
    let out = crate::ai::gemini(sys, contents, true).await?;
    crate::ai::parse_json(&out).ok_or_else(|| anyhow!("Gemini trả về dữ liệu không đọc được"))
}

fn amount_of(v: &Value) -> Option<i64> {
    v["amount"].as_i64().or_else(|| v["amount"].as_f64().map(|f| f as i64)).or_else(|| {
        v["amount"].as_str().map(|t| t.chars().filter(|c| c.is_ascii_digit()).collect::<String>()).and_then(|d| d.parse().ok())
    })
}

/// Stores a read receipt on the customer note; returns the note line.
fn apply_receipt(s: &Session, conv: &str, r: &Value, cfg: &Value) -> String {
    let amount = amount_of(r);
    let mut parts = vec![format!("💰 {}", now_local().format("%d/%m/%Y %H:%M"))];
    if let Some(a) = amount {
        parts.push(money(a));
    }
    for k in ["bank", "sender"] {
        if let Some(t) = r[k].as_str().filter(|x| !x.trim().is_empty()) {
            parts.push(t.trim().to_string());
        }
    }
    if let Some(t) = r["content"].as_str().filter(|x| !x.trim().is_empty()) {
        parts.push(format!("ND: {}", t.trim()));
    }
    if let Some(t) = r["ref"].as_str().filter(|x| !x.trim().is_empty()) {
        parts.push(format!("Mã GD: {}", t.trim()));
    }
    let line = parts.join(" · ");
    let content = fold(r["content"].as_str().unwrap_or(""));
    let mut tags: Vec<String> = Vec::new();
    if let Some(t) = cfg["tag"].as_str().filter(|x| !x.trim().is_empty()) {
        tags.push(t.trim().to_string());
    }
    for rule in cfg["rules"].as_array().cloned().unwrap_or_default() {
        let kw = fold(rule["kw"].as_str().unwrap_or("").trim());
        let tag = rule["tag"].as_str().unwrap_or("").trim().to_string();
        if !kw.is_empty() && !tag.is_empty() && content.contains(&kw) {
            tags.push(tag);
        }
    }
    let l2 = line.clone();
    note_edit(s, conv, move |v| {
        let note = v["note"].as_str().unwrap_or("").trim().to_string();
        v["note"] = json!(if note.is_empty() { l2 } else { format!("{note}\n{l2}") });
        add_tags(v, &tags);
    });
    line
}

/// Manual "Đọc ảnh chuyển khoản" on a message.
pub fn read_receipt_msg(s: &Session, msg_id: &str) -> Result<Value> {
    let m = s.db.message(msg_id)?.ok_or_else(|| anyhow!("Không tìm thấy tin nhắn"))?;
    let conv = m["conv"].as_str().unwrap_or("").to_string();
    let ids = image_ids(&m["attach"]);
    let id = ids.first().ok_or_else(|| anyhow!("Tin này không có ảnh"))?;
    let r = crate::api::core()?.rt.block_on(read_receipt_image(s, id))?;
    if !r["is_transfer"].as_bool().unwrap_or(false) {
        return Ok(json!({"ok": false, "text": "Ảnh này không giống biên lai chuyển khoản"}));
    }
    let line = apply_receipt(s, &conv, &r, &receipt_cfg(s));
    Ok(json!({"ok": true, "text": line, "data": r}))
}

/// Voice message -> text (Gemini audio). Cached per message in kv so tapping
/// again is instant and free. The audio goes to Google Gemini with the
/// owner's own API key — the UI says so before the first use.
pub fn transcribe_msg(s: &Session, msg_id: &str) -> Result<Value> {
    let cache_key = format!("transcript_{msg_id}");
    if let Some(t) = s.db.kv_get(&cache_key) {
        if !t.trim().is_empty() {
            return Ok(json!({"ok": true, "text": t, "cached": true}));
        }
    }
    let m = s.db.message(msg_id)?.ok_or_else(|| anyhow!("Không tìm thấy tin nhắn"))?;
    let ids = image_ids(&m["attach"]);
    let id = ids.first().ok_or_else(|| anyhow!("Tin này không có tệp thoại"))?;
    let mime = m["attach"]["mime"].as_str().unwrap_or("audio/mp4").to_string();
    let text = crate::api::core()?.rt.block_on(async {
        crate::media::fetch_remote(&s.db, id, false).await?;
        let raw = crate::media::read(&s.db, id, false)?;
        if raw.len() > 18 * 1024 * 1024 {
            return Err(anyhow!("Tin thoại quá dài để chuyển thành chữ một lần (tối đa khoảng 30 phút)"));
        }
        use base64::Engine;
        let b64 = base64::engine::general_purpose::STANDARD.encode(&raw);
        let sys = "Bạn chuyển tin nhắn thoại tiếng Việt thành văn bản. Chỉ trả về nội dung lời nói,                    giữ nguyên ý, thêm dấu câu hợp lý, không thêm lời bình, không ghi [âm thanh].                    Số điện thoại, địa chỉ, số tiền ghi rõ ràng như người nói đọc.";
        let contents = vec![json!({"role": "user", "parts": [
            {"inline_data": {"mime_type": mime, "data": b64}},
            {"text": "Chuyển đoạn thoại này thành văn bản."}
        ]})];
        crate::ai::gemini(sys, contents, false).await
    })?;
    let text = text.trim().to_string();
    if text.is_empty() || text == "[CHUYEN_NGUOI]" {
        return Ok(json!({"ok": false, "text": "Không nghe rõ nội dung tin thoại này"}));
    }
    let _ = s.db.kv_set(&cache_key, &text);
    Ok(json!({"ok": true, "text": text, "cached": false}))
}

fn receipt_on_message(s: &Arc<Session>, m: &RemoteMessage, mine: bool) {
    if m.kind != kind::IMAGE {
        return;
    }
    let cfg = receipt_cfg(s);
    if !cfg["enabled"].as_bool().unwrap_or(false) || (mine && !cfg["mine"].as_bool().unwrap_or(false)) {
        return;
    }
    if m.conv_id.starts_with('g') && !cfg["groups"].as_bool().unwrap_or(false) {
        return;
    }
    if cfg["trigger"].as_str() == Some("keywords") {
        let kws: Vec<String> = strs(&cfg["keywords"]).iter().map(|k| fold(k)).filter(|k| !k.is_empty()).collect();
        // Caption + recent text messages of the chat (last 15 minutes).
        let mut text = fold(&m.body);
        for (_, _, t) in s.db.recent_for_ai(&m.conv_id, 6) {
            text.push(' ');
            text.push_str(&fold(&t));
        }
        let words: Vec<&str> = text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
        let hit = kws.iter().any(|k| if k.contains(' ') { text.contains(k.as_str()) } else { words.iter().any(|w| w == k) });
        if !hit {
            return;
        }
    }
    let ids = image_ids(&m.attach);
    if ids.is_empty() {
        return;
    }
    let (s, conv) = (s.clone(), m.conv_id.clone());
    std::thread::spawn(move || {
        let Ok(c) = crate::api::core() else { return };
        let title = s.db.conv_title(&conv);
        for id in ids.iter().take(3) {
            match c.rt.block_on(read_receipt_image(&s, id)) {
                Ok(r) if r["is_transfer"].as_bool().unwrap_or(false) => {
                    let line = apply_receipt(&s, &conv, &r, &cfg);
                    push_log(&s, &title, "Đọc biên lai chuyển khoản", true);
                    if cfg["notify"].as_bool().unwrap_or(true) {
                        emit(json!({"type": "crm_notice", "acc": s.id, "conv": conv, "title": format!("💰 {title}"), "text": line}));
                    }
                }
                Ok(_) => {}
                Err(e) => push_log(&s, &title, &format!("Đọc biên lai lỗi: {e}"), false),
            }
        }
    });
}

// ================================================================ 3. Quick replies with variables

pub const QUICK_KEY: &str = "quick_cfg";

pub fn quick_defaults() -> Value {
    json!({"enabled": true, "trigger": "/", "vars": [{"name": "stk", "value": ""}]})
}

pub fn quick_cfg(s: &Session) -> Value {
    load_cfg(s, QUICK_KEY, quick_defaults())
}

pub fn quick_cfg_save(s: &Session, a: &Value) -> Result<Value> {
    if let Some(t) = a["trigger"].as_str() {
        let n = t.chars().count();
        if n != 1 || t.chars().next().map(|c| c.is_alphanumeric() || c.is_whitespace()).unwrap_or(true) {
            return Err(anyhow!("Ký tự gọi mẫu phải là 1 ký hiệu, ví dụ / hoặc # hoặc ."));
        }
    }
    let mut a = a.clone();
    if let Some(l) = a["vars"].as_array().cloned() {
        let mut out = Vec::new();
        for v in l.into_iter().take(50) {
            let name: String = fold(v["name"].as_str().unwrap_or("").trim()).chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').take(30).collect();
            if name.is_empty() || BUILTIN.iter().any(|(b, _)| *b == name) {
                continue;
            }
            out.push(json!({"name": name, "value": v["value"].as_str().unwrap_or("").chars().take(1000).collect::<String>()}));
        }
        a["vars"] = json!(out);
    }
    save_cfg(s, QUICK_KEY, quick_defaults(), &a)
}

/// Built-in variables (name, description) — shown in the settings help.
pub const BUILTIN: &[(&str, &str)] = &[
    ("ten", "Tên gọi của khách (An)"),
    ("ho_ten", "Họ tên đầy đủ (Nguyễn Văn An)"),
    ("gio", "Giờ hiện tại (14:30)"),
    ("ngay", "Ngày hôm nay (16/11/2026)"),
    ("thu", "Thứ trong tuần (Thứ Hai)"),
    ("buoi", "Buổi (sáng/trưa/chiều/tối)"),
    ("chao", "Lời chào theo buổi (Chào buổi sáng)"),
    ("toi", "Tên tài khoản của bạn"),
    ("ngay_mai", "Ngày mai (17/11/2026)"),
];

fn buoi(h: u32) -> &'static str {
    match h {
        4..=10 => "sáng",
        11..=12 => "trưa",
        13..=17 => "chiều",
        _ => "tối",
    }
}

fn thu(d: NaiveDate) -> &'static str {
    ["Thứ Hai", "Thứ Ba", "Thứ Tư", "Thứ Năm", "Thứ Sáu", "Thứ Bảy", "Chủ Nhật"][d.weekday().num_days_from_monday() as usize]
}

pub fn render_vars(text: &str, full_name: &str, me: &str, now: NaiveDateTime, custom: &[(String, String)]) -> String {
    let short = full_name.split_whitespace().last().unwrap_or(full_name);
    let b = buoi(now.hour());
    let mut out = text
        .replace("{ho_ten}", full_name)
        .replace("{ten}", short)
        .replace("{gio}", &now.format("%H:%M").to_string())
        .replace("{ngay_mai}", &(now.date() + Duration::days(1)).format("%d/%m/%Y").to_string())
        .replace("{ngay}", &now.format("%d/%m/%Y").to_string())
        .replace("{thu}", thu(now.date()))
        .replace("{buoi}", b)
        .replace("{chao}", &format!("Chào buổi {b}"))
        .replace("{toi}", me);
    for (k, v) in custom {
        out = out.replace(&format!("{{{k}}}"), v);
    }
    out
}

pub fn quick_render(s: &Session, conv: &str, text: &str) -> String {
    let cfg = quick_cfg(s);
    let custom: Vec<(String, String)> =
        cfg["vars"].as_array().cloned().unwrap_or_default().iter().map(|v| (v["name"].as_str().unwrap_or("").to_string(), v["value"].as_str().unwrap_or("").to_string())).collect();
    let name = if conv.starts_with('g') {
        "mọi người".to_string()
    } else {
        let peer = conv.trim_start_matches("u_");
        let n = s.db.contact_info(peer)["name"].as_str().unwrap_or("").to_string();
        if n.is_empty() { s.db.conv_title(conv) } else { n }
    };
    let me = s.label.read().clone();
    render_vars(text, &name, &me, now_local(), &custom)
}

// ================================================================ 4. Reminders from messages

pub const REMIND_KEY: &str = "remind_cfg";
const REMINDERS: &str = "reminders";

pub fn remind_defaults() -> Value {
    json!({
        "enabled": true, "theirs": true, "mine": true, "groups": false, "useAi": false, "leadMin": 0,
        "keywords": ["gọi lại", "gọi", "hẹn", "nhắc", "gặp", "giao hàng", "giao", "gửi hàng", "lấy hàng", "chuyển khoản",
                     "thanh toán", "báo lại", "trả lời", "liên hệ lại", "nhắn lại", "đến", "qua", "ship", "họp", "lịch"],
        "defaultTime": "09:00", "morning": "09:00", "noon": "12:00", "afternoon": "15:00", "evening": "20:00"
    })
}

pub fn remind_cfg(s: &Session) -> Value {
    load_cfg(s, REMIND_KEY, remind_defaults())
}

pub fn remind_cfg_save(s: &Session, a: &Value) -> Result<Value> {
    for k in ["defaultTime", "morning", "noon", "afternoon", "evening"] {
        if let Some(t) = a[k].as_str() {
            if NaiveTime::parse_from_str(t, "%H:%M").is_err() {
                return Err(anyhow!("Giờ phải dạng HH:mm"));
            }
        }
    }
    save_cfg(s, REMIND_KEY, remind_defaults(), a)
}

fn hm(cfg: &Value, k: &str, d: (u32, u32)) -> (u32, u32) {
    cfg[k].as_str().and_then(|t| NaiveTime::parse_from_str(t, "%H:%M").ok()).map(|t| (t.hour(), t.minute())).unwrap_or(d)
}

fn num(w: &str) -> Option<u32> {
    if !w.is_empty() && w.len() <= 4 && w.chars().all(|c| c.is_ascii_digit()) { w.parse().ok() } else { None }
}

/// "3h", "3h30", "15g", "9gio", "14:30" → (hour, minute)
fn clock(x: &str) -> Option<(u32, u32)> {
    if let Some((a, b)) = x.split_once(':') {
        let (h, m) = (num(a)?, num(b)?);
        return (h < 24 && m < 60 && b.len() == 2).then_some((h, m));
    }
    let d: String = x.chars().take_while(|c| c.is_ascii_digit()).collect();
    if d.is_empty() || d.len() > 2 {
        return None;
    }
    let rest = &x[d.len()..];
    let rest = rest.strip_prefix("gio").or_else(|| rest.strip_prefix('h')).or_else(|| rest.strip_prefix('g'))?;
    let h: u32 = d.parse().ok()?;
    if h > 23 {
        return None;
    }
    let m = if rest.is_empty() { 0 } else { rest.parse::<u32>().ok().filter(|m| *m < 60)? };
    Some((h, m))
}

fn weekday_word(w: &str) -> Option<u32> {
    // Monday = 0
    Some(match w {
        "2" | "hai" => 0,
        "3" | "ba" => 1,
        "4" | "tu" => 2,
        "5" | "nam" => 3,
        "6" | "sau" => 4,
        "7" | "bay" => 5,
        _ => return None,
    })
}

/// Parses Vietnamese time expressions (folded, lowercase) relative to `now`.
/// Returns None when the text names no day/time.
pub fn parse_when(text: &str, now: NaiveDateTime, cfg: &Value) -> Option<NaiveDateTime> {
    let t = fold(text);
    // tokens keep ':' and '/' inside numbers (14:30, 12/12)
    let words: Vec<String> = t
        .split(|c: char| !(c.is_alphanumeric() || c == ':' || c == '/'))
        .filter(|w| !w.is_empty())
        .map(|w| w.trim_matches(|c| c == ':' || c == '/').to_string())
        .filter(|w| !w.is_empty())
        .collect();
    let w = |i: usize| words.get(i).map(|x| x.as_str()).unwrap_or("");
    let has = |a: &str, b: &str| (0..words.len()).any(|i| w(i) == a && w(i + 1) == b);

    // ---- relative: "30 phút nữa", "2 tiếng nữa", "nửa tiếng nữa"
    for i in 0..words.len() {
        if let Some(n) = num(w(i)) {
            let unit = w(i + 1);
            let next = w(i + 2);
            if next == "nua" || (unit.ends_with("nua")) {
                match unit {
                    "phut" | "p" => return Some(now + Duration::minutes(n as i64)),
                    "tieng" | "gio" | "h" | "tiếng" => return Some(now + Duration::hours(n as i64)),
                    _ => {}
                }
            }
        }
        if w(i) == "nua" && w(i + 1) == "tieng" && w(i + 2) == "nua" {
            return Some(now + Duration::minutes(30));
        }
    }

    // ---- day
    let today = now.date();
    let mut day: Option<NaiveDate> = None;
    if has("hom", "nay") || has("sang", "nay") || has("trua", "nay") || has("chieu", "nay") || has("toi", "nay") || has("dem", "nay") {
        day = Some(today);
    }
    if has("ngay", "mai") || words.iter().any(|x| x == "mai") {
        day = Some(today + Duration::days(1));
    }
    if has("ngay", "kia") || has("ngay", "mot") || has("hom", "kia") {
        day = Some(today + Duration::days(2));
    }
    let next_week = has("tuan", "sau") || has("tuan", "toi");
    for i in 0..words.len() {
        if w(i) == "thu" {
            if let Some(wd) = weekday_word(w(i + 1)) {
                let cur = today.weekday().num_days_from_monday();
                let mut add = (wd + 7 - cur) % 7;
                if add == 0 {
                    add = 7;
                }
                if next_week && add < 7 {
                    add += 7;
                }
                day = Some(today + Duration::days(add as i64));
            }
        }
        if (w(i) == "chu" && w(i + 1) == "nhat") || w(i) == "cn" {
            let cur = today.weekday().num_days_from_monday();
            let mut add = (6 + 7 - cur) % 7;
            if add == 0 {
                add = 7;
            }
            day = Some(today + Duration::days(add as i64));
        }
        if w(i) == "cuoi" && w(i + 1) == "tuan" {
            let cur = today.weekday().num_days_from_monday();
            day = Some(today + Duration::days(((5 + 7 - cur) % 7) as i64));
        }
        // 12/12 or 12/12/2026
        if w(i).contains('/') {
            let p: Vec<&str> = w(i).split('/').collect();
            if let (Some(d), Some(m)) = (p.first().and_then(|x| num(x)), p.get(1).and_then(|x| num(x))) {
                let y = p.get(2).and_then(|x| num(x)).map(|y| if y < 100 { 2000 + y as i32 } else { y as i32 }).unwrap_or(today.year());
                if let Some(mut dd) = NaiveDate::from_ymd_opt(y, m, d) {
                    if dd < today && p.get(2).is_none() {
                        dd = NaiveDate::from_ymd_opt(y + 1, m, d).unwrap_or(dd);
                    }
                    day = Some(dd);
                }
            }
        }
        // "ngày 15"
        if w(i) == "ngay" {
            if let Some(d) = num(w(i + 1)).filter(|d| (1..=31).contains(d)) {
                let mut dd = NaiveDate::from_ymd_opt(today.year(), today.month(), d);
                if dd.map(|x| x < today).unwrap_or(false) {
                    let (y, m) = if today.month() == 12 { (today.year() + 1, 1) } else { (today.year(), today.month() + 1) };
                    dd = NaiveDate::from_ymd_opt(y, m, d);
                }
                if dd.is_some() {
                    day = dd;
                }
            }
        }
    }
    if day.is_none() && next_week {
        day = Some(today + Duration::days(7));
    }

    // ---- time of day ("tôi" and "tối" both fold to "toi": only count parts of day
    // that sit next to a day word or a clock time)
    let ctx = ["nay", "mai", "mot", "kia", "buoi", "qua"];
    let part_at = |word: &str| -> bool {
        (0..words.len()).any(|i| {
            w(i) == word
                && (ctx.contains(&w(i + 1)) || (i > 0 && (ctx.contains(&w(i - 1)) || clock(w(i - 1)).is_some() || num(w(i - 1)).is_some())) || clock(w(i + 1)).is_some()
                    || (i > 0 && w(i - 1) == "thu") || (i > 1 && w(i - 2) == "thu"))
        })
    };
    let part = if part_at("sang") {
        Some("sang")
    } else if words.iter().any(|x| x == "trua") {
        Some("trua")
    } else if words.iter().any(|x| x == "chieu") {
        Some("chieu")
    } else if part_at("toi") || part_at("dem") {
        Some("toi")
    } else {
        None
    };
    let mut time: Option<(u32, u32)> = None;
    for i in 0..words.len() {
        if let Some((h, mut m)) = clock(w(i)) {
            if m == 0 && w(i + 1) == "ruoi" {
                m = 30;
            }
            time = Some((h, m));
            break;
        }
        // "3 giờ", "15 giờ 30", "3 giờ rưỡi"
        if let Some(h) = num(w(i)).filter(|h| *h < 24) {
            if w(i + 1) == "gio" {
                let m = if w(i + 2) == "ruoi" { 30 } else { num(w(i + 2)).filter(|m| *m < 60).unwrap_or(0) };
                time = Some((h, m));
                break;
            }
        }
    }
    let explicit = time.is_some();
    if let Some((h, m)) = time {
        let h = match part {
            Some("chieu") | Some("toi") if h < 12 => h + 12,
            Some("trua") if h < 6 => h + 12,
            _ => h,
        };
        time = Some((h.min(23), m));
    } else if let Some(p) = part {
        time = Some(match p {
            "sang" => hm(cfg, "morning", (9, 0)),
            "trua" => hm(cfg, "noon", (12, 0)),
            "chieu" => hm(cfg, "afternoon", (15, 0)),
            _ => hm(cfg, "evening", (20, 0)),
        });
    }
    if day.is_none() && !explicit {
        // "chiều nay" / "tối nay" set the day; a bare "chiều" is too vague
        if part.is_some() && (has("sang", "nay") || has("trua", "nay") || has("chieu", "nay") || has("toi", "nay") || has("dem", "nay")) {
            day = Some(today);
        } else {
            return None;
        }
    }
    let (h, m) = time.unwrap_or_else(|| hm(cfg, "defaultTime", (9, 0)));
    let tt = NaiveTime::from_hms_opt(h, m, 0)?;
    let mut at = day.unwrap_or(today).and_time(tt);
    if day.is_none() && at <= now {
        at += Duration::days(1); // "3h chiều" said after 15:00 → tomorrow
    }
    if at <= now {
        return None;
    }
    Some(at)
}

fn keyword_hit(text: &str, cfg: &Value) -> bool {
    let f = fold(text);
    let words: Vec<&str> = f.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    strs(&cfg["keywords"]).iter().map(|k| fold(k)).filter(|k| !k.is_empty()).any(|k| if k.contains(' ') { f.contains(&k) } else { words.iter().any(|w| *w == k) })
}

pub fn reminders(s: &Session) -> Vec<Value> {
    s.db.kv_get(REMINDERS).and_then(|x| serde_json::from_str::<Vec<Value>>(&x).ok()).unwrap_or_default()
}

fn save_reminders(s: &Session, mut l: Vec<Value>) {
    // keep at most 500: drop the oldest finished ones first
    if l.len() > 500 {
        l.sort_by_key(|r| (!r["done"].as_bool().unwrap_or(false) && !r["deleted"].as_bool().unwrap_or(false), r["at"].as_i64().unwrap_or(0)));
        let n = l.len() - 500;
        l.drain(0..n);
    }
    let _ = s.db.kv_set(REMINDERS, &Value::Array(l).to_string());
}

pub fn add_reminder(s: &Session, conv: &str, at_ms: i64, text: &str, source: &str) -> Value {
    let title = s.db.conv_title(conv);
    let r = json!({
        "id": crate::crypto::random_id("rm_"), "acc": s.id, "conv": conv, "title": title,
        "text": text.chars().take(300).collect::<String>(), "at": at_ms, "created": crate::util::now_ms(),
        "source": source, "done": false, "deleted": false,
    });
    let mut l = reminders(s);
    // same chat, same time (±1 min) → update instead of duplicating
    if let Some(x) = l.iter_mut().find(|x| x["conv"] == conv && (x["at"].as_i64().unwrap_or(0) - at_ms).abs() < 60_000 && !x["deleted"].as_bool().unwrap_or(false)) {
        x["text"] = r["text"].clone();
        let out = x.clone();
        save_reminders(s, l);
        emit(json!({"type": "reminder_set", "acc": s.id, "reminder": out}));
        return out;
    }
    l.push(r.clone());
    save_reminders(s, l);
    emit(json!({"type": "reminder_set", "acc": s.id, "reminder": r}));
    r
}

pub fn update_reminder(s: &Session, id: &str, a: &Value) -> Result<Value> {
    let mut l = reminders(s);
    let r = l.iter_mut().find(|x| x["id"] == id).ok_or_else(|| anyhow!("Không tìm thấy lời nhắc"))?;
    for k in ["done", "deleted"] {
        if let Some(b) = a[k].as_bool() {
            r[k] = json!(b);
        }
    }
    if let Some(t) = a["text"].as_str() {
        r["text"] = json!(t.chars().take(300).collect::<String>());
    }
    if let Some(at) = a["at"].as_i64() {
        r["at"] = json!(at);
        r["done"] = json!(false);
    }
    let out = r.clone();
    save_reminders(s, l);
    emit(json!({"type": "reminder_set", "acc": s.id, "reminder": out}));
    Ok(out)
}

/// Reminders of every account (pending first by time, then recent finished ones).
pub fn all_reminders(c: &crate::account_manager::AccountManager, pending_only: bool) -> Value {
    let mut out: Vec<Value> = Vec::new();
    for sess in c.sessions() {
        let label = sess.label.read().clone();
        for mut r in reminders(&sess) {
            if r["deleted"].as_bool().unwrap_or(false) || (pending_only && r["done"].as_bool().unwrap_or(false)) {
                continue;
            }
            r["accLabel"] = json!(label);
            out.push(r);
        }
    }
    out.sort_by_key(|r| (r["done"].as_bool().unwrap_or(false), r["at"].as_i64().unwrap_or(0)));
    json!(out)
}

fn to_ms(t: NaiveDateTime) -> i64 {
    // local wall time → epoch ms using the same offset crm::local uses
    let now = crate::util::now_ms();
    let off = crate::crm::local(now) - chrono::DateTime::from_timestamp_millis(now).map(|d| d.naive_utc()).unwrap_or_default();
    (t - off).and_utc().timestamp_millis()
}

async fn ai_when(text: &str, now: NaiveDateTime) -> Option<(NaiveDateTime, String)> {
    let sys = format!(
        "Bây giờ là {} ({}). Đọc tin nhắn Zalo và cho biết có hẹn/việc cần nhắc vào thời điểm cụ thể không. \
         Trả JSON {{\"has\": bool, \"datetime\": \"YYYY-MM-DD HH:MM\" giờ địa phương, \"what\": việc cần làm ngắn gọn}}.",
        now.format("%Y-%m-%d %H:%M"),
        thu(now.date())
    );
    let out = crate::ai::gemini(&sys, vec![json!({"role": "user", "parts": [{"text": text}]})], true).await.ok()?;
    let v = crate::ai::parse_json(&out)?;
    if !v["has"].as_bool().unwrap_or(false) {
        return None;
    }
    let at = NaiveDateTime::parse_from_str(v["datetime"].as_str()?, "%Y-%m-%d %H:%M").ok()?;
    Some((at, v["what"].as_str().unwrap_or("").to_string()))
}

/// Checks a live text message (incoming, or sent by me) for an appointment.
pub fn remind_on_text(s: &Arc<Session>, conv: &str, text: &str, mine: bool, ts: i64) {
    let now_ms = crate::util::now_ms();
    if ts < now_ms - 10 * 60_000 || text.trim().is_empty() {
        return;
    }
    let cfg = remind_cfg(s);
    if !cfg["enabled"].as_bool().unwrap_or(false) || (conv.starts_with('g') && !cfg["groups"].as_bool().unwrap_or(false)) {
        return;
    }
    if (mine && !cfg["mine"].as_bool().unwrap_or(true)) || (!mine && !cfg["theirs"].as_bool().unwrap_or(true)) {
        return;
    }
    if !keyword_hit(text, &cfg) {
        return;
    }
    let now = now_local();
    let lead = cfg["leadMin"].as_i64().unwrap_or(0).clamp(0, 24 * 60);
    let who = if mine { "Bạn hẹn" } else { "Khách hẹn" };
    if cfg["useAi"].as_bool().unwrap_or(false) {
        let (s, conv, text) = (s.clone(), conv.to_string(), text.to_string());
        std::thread::spawn(move || {
            let Ok(c) = crate::api::core() else { return };
            if let Some((at, what)) = c.rt.block_on(ai_when(&text, now)) {
                if at > now {
                    let what = if what.is_empty() { text.clone() } else { what };
                    add_reminder(&s, &conv, to_ms(at - Duration::minutes(lead)), &format!("{who}: {what}"), "ai");
                }
            }
        });
        return;
    }
    if let Some(at) = parse_when(text, now, &cfg) {
        add_reminder(s, conv, to_ms(at - Duration::minutes(lead)), &format!("{who}: {}", text.trim()), "rule");
    }
}

// ================================================================ hook

/// Called for every live message (incoming, or mine echoed from another device).
pub fn on_message(s: &Arc<Session>, m: &RemoteMessage, mine: bool) {
    if m.ts < crate::util::now_ms() - 10 * 60_000 {
        return;
    }
    if !mine {
        label_on_incoming(s, m);
    }
    receipt_on_message(s, m, mine);
    if m.kind == kind::TEXT {
        remind_on_text(s, &m.conv_id, &m.body, mine, m.ts);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(y, mo, d).unwrap().and_hms_opt(h, mi, 0).unwrap()
    }
    #[test]
    fn parses_vietnamese_times() {
        let cfg = remind_defaults();
        // Thursday 10/12/2026 10:00
        let now = at(2026, 12, 10, 10, 0);
        assert_eq!(parse_when("mai gọi lại cho chị nhé", now, &cfg), Some(at(2026, 12, 11, 9, 0)));
        assert_eq!(parse_when("3h chiều mai em giao hàng", now, &cfg), Some(at(2026, 12, 11, 15, 0)));
        assert_eq!(parse_when("chiều nay 4h30 qua lấy", now, &cfg), Some(at(2026, 12, 10, 16, 30)));
        assert_eq!(parse_when("thứ 6 gặp anh", now, &cfg), Some(at(2026, 12, 11, 9, 0)));
        assert_eq!(parse_when("thứ hai tuần sau họp", now, &cfg), Some(at(2026, 12, 21, 9, 0)));
        assert_eq!(parse_when("hẹn 15/12 lúc 14:00", now, &cfg), Some(at(2026, 12, 15, 14, 0)));
        assert_eq!(parse_when("30 phút nữa gọi lại", now, &cfg), Some(at(2026, 12, 10, 10, 30)));
        assert_eq!(parse_when("2 tiếng nữa em chuyển khoản", now, &cfg), Some(at(2026, 12, 10, 12, 0)));
        assert_eq!(parse_when("tối nay nhắn lại", now, &cfg), Some(at(2026, 12, 10, 20, 0)));
        assert_eq!(parse_when("9h sáng gọi", now, &cfg), Some(at(2026, 12, 11, 9, 0)));
        assert_eq!(parse_when("ok cảm ơn shop", now, &cfg), None);
    }
    #[test]
    fn keywords_and_vars() {
        let cfg = remind_defaults();
        assert!(keyword_hit("Mai Gọi Lại nhé", &cfg));
        assert!(!keyword_hit("ok cảm ơn", &cfg));
        let now = at(2026, 12, 10, 8, 5);
        let r = render_vars("{chao} {ten}, hôm nay {thu} {ngay} lúc {gio}. STK: {stk}", "Nguyễn Văn An", "Shop", now, &[("stk".into(), "123".into())]);
        assert_eq!(r, "Chào buổi sáng An, hôm nay Thứ Năm 10/12/2026 lúc 08:05. STK: 123");
        assert_eq!(money(1500000), "1.500.000đ");
    }
}
