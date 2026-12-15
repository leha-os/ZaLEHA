//! AI features on Google Gemini (REST `generateContent`): auto-reply, reply
//! suggestions, customer labelling, summaries, transfer-receipt reading.
//!
//! * Auto-reply: per-account config; runs on live incoming 1-1 (optionally group)
//!   messages, inside working hours, with a per-chat cooldown and a daily cap.
//! * Suggest: drafts a reply for the composer; nothing is sent.
//!
//! The API key is entered by the user and stored in the master SQLCipher database
//! (its key lives in Android Keystore). It is never returned to the UI in full and
//! never logged. Message text is never logged; the activity log keeps only
//! chat title, time and outcome.

use crate::protocol::RemoteMessage;
use crate::session::Session;
use anyhow::{anyhow, Result};
use chrono::Timelike;
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;

const CFG_KEY: &str = "ai_cfg";
const LOG_KEY: &str = "ai_log";
const API_KEY: &str = "gemini_api_key";
const MODEL_KEY: &str = "gemini_model";
const HANDOFF: &str = "[CHUYEN_NGUOI]";
pub const DEFAULT_MODEL: &str = "gemini-2.5-flash";

static COOLDOWN: Lazy<Mutex<HashMap<String, i64>>> = Lazy::new(|| Mutex::new(HashMap::new()));
static HTTP: Lazy<reqwest::Client> =
    Lazy::new(|| reqwest::Client::builder().timeout(std::time::Duration::from_secs(60)).build().unwrap_or_default());

// ---------------------------------------------------------------- global key / model

fn master() -> Result<&'static crate::storage::master::MasterDb> {
    Ok(&crate::api::core()?.master)
}

pub fn key_status() -> Value {
    let k = master().ok().and_then(|m| m.get(API_KEY)).unwrap_or_default();
    let model = model();
    let hint = if k.len() > 8 { format!("…{}", &k[k.len() - 4..]) } else { String::new() };
    json!({
        "hasKey": !k.is_empty(), "hint": hint, "model": model,
        "models": [
            {"id": "gemini-2.5-flash", "name": "Gemini 2.5 Flash — nhanh, rẻ (mặc định)"},
            {"id": "gemini-2.5-flash-lite", "name": "Gemini 2.5 Flash-Lite — rẻ nhất"},
            {"id": "gemini-2.5-pro", "name": "Gemini 2.5 Pro — thông minh nhất"},
        ],
    })
}

pub fn set_key(key: &str) -> Result<()> {
    let k = key.trim();
    if !k.is_empty() && (k.len() < 20 || k.contains(' ')) {
        return Err(anyhow!("Khoá API Gemini không hợp lệ (lấy tại aistudio.google.com › Get API key)"));
    }
    master()?.set(API_KEY, k)
}

pub fn set_model(model: &str) -> Result<()> {
    let model = model.trim().trim_start_matches("models/");
    if model.is_empty() || model.len() > 80 || !model.chars().all(|c| c.is_ascii_alphanumeric() || "-._".contains(c)) {
        return Err(anyhow!("Model không hợp lệ"));
    }
    master()?.set(MODEL_KEY, model)
}

// ---------------------------------------------------------------- per-account config

pub fn config(s: &Session) -> Value {
    let mut v = s.db.kv_get(CFG_KEY).and_then(|x| serde_json::from_str::<Value>(&x).ok()).unwrap_or(json!({}));
    let d = json!({
        "enabled": false, "groups": false, "strangersOnly": false,
        "business": "", "style": "Thân thiện, xưng \"em\", gọi khách là \"anh/chị\", ngắn gọn 1-3 câu.",
        "from": "00:00", "to": "23:59", "cooldownMin": 10, "dailyMax": 100, "delaySec": 5,
    });
    for (k, dv) in d.as_object().unwrap() {
        if v.get(k).is_none() {
            v[k] = dv.clone();
        }
    }
    v
}

pub fn save_config(s: &Session, a: &Value) -> Result<Value> {
    let mut cfg = config(s);
    for k in ["enabled", "groups", "strangersOnly"] {
        if let Some(b) = a.get(k).and_then(|v| v.as_bool()) {
            cfg[k] = json!(b);
        }
    }
    for k in ["business", "style", "from", "to"] {
        if let Some(t) = a.get(k).and_then(|v| v.as_str()) {
            cfg[k] = json!(t.chars().take(8000).collect::<String>());
        }
    }
    for (k, lo, hi) in [("cooldownMin", 0, 1440), ("dailyMax", 1, 2000), ("delaySec", 0, 120)] {
        if let Some(n) = a.get(k).and_then(|v| v.as_i64()) {
            cfg[k] = json!(n.clamp(lo, hi));
        }
    }
    for k in ["from", "to"] {
        let t = cfg[k].as_str().unwrap_or("").to_string();
        if chrono::NaiveTime::parse_from_str(&t, "%H:%M").is_err() {
            return Err(anyhow!("Giờ phải dạng HH:mm"));
        }
    }
    if cfg["enabled"].as_bool().unwrap_or(false) {
        if master()?.get(API_KEY).unwrap_or_default().is_empty() {
            return Err(anyhow!("Nhập khoá API Gemini trước khi bật"));
        }
        if cfg["business"].as_str().unwrap_or("").trim().len() < 10 {
            return Err(anyhow!("Nhập thông tin cửa hàng/dịch vụ để AI trả lời đúng"));
        }
    }
    s.db.kv_set(CFG_KEY, &cfg.to_string())?;
    Ok(cfg)
}

pub fn log(s: &Session) -> Value {
    s.db.kv_get(LOG_KEY).and_then(|x| serde_json::from_str::<Value>(&x).ok()).unwrap_or(json!([]))
}

fn push_log(s: &Session, title: &str, outcome: &str, ok: bool) {
    let mut l = log(s).as_array().cloned().unwrap_or_default();
    l.push(json!({"ts": crate::util::now_ms(), "title": title, "text": outcome, "ok": ok}));
    let n = l.len();
    if n > 300 {
        l.drain(0..n - 300);
    }
    let _ = s.db.kv_set(LOG_KEY, &Value::Array(l).to_string());
}

fn in_hours(from: &str, to: &str, now_min: u32) -> bool {
    let p = |t: &str| chrono::NaiveTime::parse_from_str(t, "%H:%M").map(|t| t.hour() * 60 + t.minute()).unwrap_or(0);
    let (f, t) = (p(from), p(to));
    if f <= t { now_min >= f && now_min <= t } else { now_min >= f || now_min <= t }
}

// ---------------------------------------------------------------- Gemini call

fn system_prompt(cfg: &Value, title: &str, group: bool) -> String {
    format!(
        "Bạn là nhân viên chăm sóc khách hàng trả lời tin nhắn Zalo thay cho chủ tài khoản.\n\
         Thông tin cửa hàng/dịch vụ (chỉ dùng thông tin này, không bịa giá, chính sách, địa chỉ):\n<business>\n{}\n</business>\n\
         Phong cách: {}\n\
         Đang trò chuyện {} \"{}\".\n\
         Quy tắc:\n\
         - Trả lời bằng tiếng Việt tự nhiên như người thật, không dùng markdown, không nhắc mình là AI trừ khi được hỏi trực tiếp.\n\
         - Chỉ trả lời câu hỏi/nhu cầu trong tin mới nhất của khách; dựa vào các tin trước để hiểu ngữ cảnh.\n\
         - Nếu thông tin không có ở trên, khách phàn nàn, đòi giảm giá, hỏi chuyện riêng tư, hoặc cần người thật quyết định: chỉ trả về đúng chuỗi {HANDOFF}.\n\
         - Nếu tin của khách chỉ là cảm ơn/chào/sticker không cần trả lời: trả về đúng chuỗi {HANDOFF}.\n\
         - Chỉ in ra nội dung tin nhắn sẽ gửi, không giải thích.",
        cfg["business"].as_str().unwrap_or("").trim(),
        cfg["style"].as_str().unwrap_or("").trim(),
        if group { "trong nhóm" } else { "với khách" },
        title,
    )
}

/// Builds alternating user/assistant turns from local history (customer = user).
fn turns(hist: &[(bool, String, String)], group: bool) -> Vec<Value> {
    let mut out: Vec<(String, String)> = Vec::new();
    for (mine, who, text) in hist {
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        let role = if *mine { "model" } else { "user" };
        let line = if group && !mine { format!("{who}: {text}") } else { text.to_string() };
        match out.last_mut() {
            Some((r, t)) if r == role => {
                t.push('\n');
                t.push_str(&line);
            }
            _ => out.push((role.to_string(), line)),
        }
    }
    while out.first().map(|x| x.0 == "model").unwrap_or(false) {
        out.remove(0);
    }
    out.into_iter().map(|(r, t)| json!({"role": r, "parts": [{"text": t}]})).collect()
}

const GEMINI: &str = "https://generativelanguage.googleapis.com/v1beta";

fn api_key() -> Result<String> {
    let k = master()?.get(API_KEY).unwrap_or_default();
    if k.is_empty() {
        return Err(anyhow!("Chưa nhập khoá API Gemini (Cài đặt › AI & tự động)"));
    }
    Ok(k)
}

pub fn model() -> String {
    master().ok().and_then(|m| m.get(MODEL_KEY)).filter(|m| !m.is_empty()).unwrap_or_else(|| DEFAULT_MODEL.to_string())
}

/// One `generateContent` call. `contents` are Gemini turns ({role, parts}).
/// With `json` the model must answer a JSON object (parsed by the caller).
pub async fn gemini(system: &str, contents: Vec<Value>, json_out: bool) -> Result<String> {
    let key = api_key()?;
    let model = model();
    let mut body = json!({
        "systemInstruction": {"parts": [{"text": system}]},
        "contents": contents,
        "generationConfig": {"maxOutputTokens": 4096, "temperature": 0.4},
    });
    if json_out {
        body["generationConfig"]["responseMimeType"] = json!("application/json");
    }
    let url = format!("{GEMINI}/models/{}:generateContent", model.trim_start_matches("models/"));
    let resp = HTTP
        .post(url)
        .header("x-goog-api-key", key)
        .json(&body)
        .send()
        .await
        .map_err(|e| anyhow!("Không kết nối được Gemini: {}", e.without_url()))?;
    let status = resp.status();
    let v: Value = resp.json().await.unwrap_or(Value::Null);
    if !status.is_success() {
        let msg = v.pointer("/error/message").and_then(|x| x.as_str()).unwrap_or("");
        return Err(anyhow!(match status.as_u16() {
            400 if msg.contains("API key") => "Khoá API Gemini sai".to_string(),
            401 | 403 => format!("Khoá API Gemini không có quyền: {msg}"),
            404 => format!("Không có model {model} — chọn model khác trong Cài đặt AI"),
            429 => "Gemini hết hạn mức/đang giới hạn tốc độ, thử lại sau".to_string(),
            500 | 503 => "Gemini đang quá tải, thử lại sau".to_string(),
            _ => format!("Gemini lỗi {}: {msg}", status.as_u16()),
        }));
    }
    let text: String = v
        .pointer("/candidates/0/content/parts")
        .and_then(|p| p.as_array())
        .map(|l| l.iter().filter(|b| !b["thought"].as_bool().unwrap_or(false)).filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join(""))
        .unwrap_or_default();
    if text.trim().is_empty() {
        // Blocked by safety filters or empty answer.
        return Ok(HANDOFF.to_string());
    }
    Ok(text.trim().to_string())
}

/// Parses a JSON object answer (tolerates ```json fences).
pub fn parse_json(t: &str) -> Option<Value> {
    let t = t.trim().trim_start_matches("```json").trim_start_matches("```").trim_end_matches("```").trim();
    let a = t.find('{')?;
    let b = t.rfind('}')?;
    serde_json::from_str(&t[a..=b]).ok()
}

/// Models the key can use (generateContent), newest names first.
pub fn list_models() -> Result<Value> {
    let key = api_key()?;
    let v: Value = crate::api::core()?.rt.block_on(async {
        let r = HTTP.get(format!("{GEMINI}/models?pageSize=200")).header("x-goog-api-key", key).send().await?;
        let st = r.status();
        let v: Value = r.json().await.unwrap_or(Value::Null);
        if !st.is_success() {
            return Err(anyhow!("Gemini lỗi {}: {}", st.as_u16(), v.pointer("/error/message").and_then(|x| x.as_str()).unwrap_or("")));
        }
        Ok::<Value, anyhow::Error>(v)
    })?;
    let mut out: Vec<Value> = v["models"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|m| m["supportedGenerationMethods"].as_array().map(|a| a.iter().any(|x| x == "generateContent")).unwrap_or(false))
        .filter(|m| m["name"].as_str().map(|n| n.contains("gemini")).unwrap_or(false))
        .map(|m| json!({"id": m["name"].as_str().unwrap_or("").trim_start_matches("models/"), "name": m["displayName"]}))
        .collect();
    out.sort_by(|a, b| b["id"].as_str().cmp(&a["id"].as_str()));
    Ok(json!(out))
}

/// Draft a reply for the composer (nothing is sent).
pub fn suggest(s: &Session, conv: &str) -> Result<String> {
    let cfg = config(s);
    let group = conv.starts_with('g');
    let hist = s.db.recent_for_ai(conv, 16);
    let msgs = turns(&hist, group);
    if msgs.is_empty() || msgs.last().map(|m| m["role"] != "user").unwrap_or(true) {
        return Err(anyhow!("Chưa có tin nào của khách để trả lời"));
    }
    let title = s.db.conv_title(conv);
    let mut sys = system_prompt(&cfg, &title, group);
    sys.push_str("\n- Đây là bản nháp để chủ tài khoản sửa trước khi gửi: luôn viết một câu trả lời (không trả về mã chuyển người).");
    let out = crate::api::core()?.rt.block_on(gemini(&sys, msgs, false))?;
    if out.is_empty() || out.contains(HANDOFF) {
        return Err(anyhow!("AI không đưa ra được gợi ý cho tin này"));
    }
    Ok(out)
}

// ---------------------------------------------------------------- auto-reply

pub fn on_incoming(s: &Arc<Session>, m: &RemoteMessage) {
    let now = crate::util::now_ms();
    if m.ts < now - 5 * 60_000 {
        return; // history / backfill
    }
    let cfg = config(s);
    if !cfg["enabled"].as_bool().unwrap_or(false) {
        return;
    }
    let group = m.conv_id.starts_with('g');
    if group && !cfg["groups"].as_bool().unwrap_or(false) {
        return;
    }
    if !group && cfg["strangersOnly"].as_bool().unwrap_or(false) {
        let peer = m.conv_id.trim_start_matches("u_");
        if s.db.contact_info(peer)["isFriend"].as_bool().unwrap_or(false) {
            return;
        }
    }
    if s.db.is_conv_flag(&m.conv_id, "muted") {
        return;
    }
    let lt = crate::crm::local(now);
    if !in_hours(cfg["from"].as_str().unwrap_or("00:00"), cfg["to"].as_str().unwrap_or("23:59"), lt.hour() * 60 + lt.minute()) {
        return;
    }
    // Per-chat cooldown + daily cap (checked again after the delay).
    let ck = format!("{}/{}", s.id, m.conv_id);
    let cool = cfg["cooldownMin"].as_i64().unwrap_or(10) * 60_000;
    if COOLDOWN.lock().get(&ck).map(|t| now - t < cool).unwrap_or(false) {
        return;
    }
    let day_key = format!("ai_count_{}", lt.format("%Y%m%d"));
    let used: i64 = s.db.kv_get(&day_key).and_then(|x| x.parse().ok()).unwrap_or(0);
    if used >= cfg["dailyMax"].as_i64().unwrap_or(100) {
        return;
    }
    COOLDOWN.lock().insert(ck.clone(), now);
    let (s, conv, delay) = (s.clone(), m.conv_id.clone(), cfg["delaySec"].as_i64().unwrap_or(5).max(0) as u64);
    std::thread::spawn(move || {
        // Wait a little (customer may still be typing) and skip if the owner answered meanwhile.
        std::thread::sleep(std::time::Duration::from_secs(delay));
        let hist = s.db.recent_for_ai(&conv, 16);
        if hist.last().map(|x| x.0).unwrap_or(true) {
            return;
        }
        let title = s.db.conv_title(&conv);
        let msgs = turns(&hist, conv.starts_with('g'));
        let sys = system_prompt(&cfg, &title, conv.starts_with('g'));
        let Ok(c) = crate::api::core() else { return };
        match c.rt.block_on(gemini(&sys, msgs, false)) {
            Err(e) => {
                COOLDOWN.lock().remove(&ck);
                push_log(&s, &title, &format!("Lỗi: {e}"), false);
            }
            Ok(t) if t.is_empty() || t.contains(HANDOFF) => push_log(&s, &title, "Để chủ tài khoản trả lời (ngoài phạm vi AI)", true),
            Ok(t) => {
                if s.db.recent_for_ai(&conv, 1).last().map(|x| x.0).unwrap_or(true) {
                    return; // owner replied while AI was thinking
                }
                let t: String = t.chars().take(2000).collect();
                match s.send_text(&conv, &t, None) {
                    Ok(_) => {
                        let used: i64 = s.db.kv_get(&day_key).and_then(|x| x.parse().ok()).unwrap_or(0);
                        let _ = s.db.kv_set(&day_key, &(used + 1).to_string());
                        push_log(&s, &title, "Đã tự trả lời", true);
                    }
                    Err(e) => push_log(&s, &title, &format!("Gửi lỗi: {e}"), false),
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn turns_alternate() {
        let h = vec![
            (true, "Tôi".into(), "chào".into()),
            (false, "An".into(), "giá bao nhiêu".into()),
            (false, "An".into(), "còn hàng không".into()),
            (true, "Tôi".into(), "dạ còn".into()),
            (false, "An".into(), "ship không".into()),
        ];
        let t = turns(&h, false);
        assert_eq!(t.len(), 3);
        assert_eq!(t[0]["role"], "user");
        assert_eq!(t[0]["parts"][0]["text"], "giá bao nhiêu\ncòn hàng không");
        assert_eq!(t[2]["role"], "user");
    }
    #[test]
    fn hours() {
        assert!(in_hours("08:00", "17:00", 9 * 60));
        assert!(!in_hours("08:00", "17:00", 18 * 60));
        assert!(in_hours("22:00", "06:00", 23 * 60));
        assert!(in_hours("22:00", "06:00", 60));
    }
}
