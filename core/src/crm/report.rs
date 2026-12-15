//! Reports: every automatic action is reported back to the owner, as a local
//! notification and (if configured) as a message in a chosen report group.
//! Reports do not count against the daily automatic-message cap.

use crate::session::Session;
use serde_json::{json, Value};
use std::sync::Arc;

pub fn config(s: &Session) -> Value {
    let v: Value = s.db.kv_get("report_cfg").and_then(|v| serde_json::from_str(&v).ok()).unwrap_or(json!({}));
    json!({
        "conv": v["conv"].as_str().unwrap_or(""),
        "convName": v["convName"].as_str().unwrap_or(""),
        "notify": v["notify"].as_bool().unwrap_or(true),
    })
}

pub fn save_config(s: &Session, a: &Value) -> anyhow::Result<Value> {
    let conv = a["conv"].as_str().unwrap_or("").trim();
    let cfg = json!({
        "conv": conv,
        "convName": if conv.is_empty() { String::new() } else { s.db.conv_title(conv) },
        "notify": a["notify"].as_bool().unwrap_or(true),
    });
    s.db.kv_set("report_cfg", &cfg.to_string())?;
    Ok(cfg)
}

/// "A, B, C và 4 người khác"
pub fn names(v: &[String]) -> String {
    if v.len() <= 8 {
        v.join(", ")
    } else {
        format!("{} và {} người khác", v[..8].join(", "), v.len() - 8)
    }
}

fn kv_list(s: &Session, k: &str) -> Vec<Value> {
    s.db.kv_get(k).and_then(|v| serde_json::from_str::<Vec<Value>>(&v).ok()).unwrap_or_default()
}

/// Record a report: history + local notification + outgoing group message.
pub fn send(s: &Session, text: &str) {
    send_kind(s, text, "report");
}

pub fn send_kind(s: &Session, text: &str, kind: &str) {
    let now = crate::util::now_ms();
    let cfg = config(s);
    let mut hist = kv_list(s, "report_log");
    hist.push(json!({"ts": now, "text": text, "kind": kind}));
    let n = hist.len();
    if n > 200 {
        hist.drain(..n - 200);
    }
    let _ = s.db.kv_set("report_log", &Value::Array(hist).to_string());
    if cfg["notify"].as_bool().unwrap_or(true) {
        crate::events::emit(json!({
            "type": "crm_notify", "acc": s.id, "accLabel": *s.label.read(), "kind": kind,
            "title": "ZaLEHA CRM", "text": text
        }));
    }
    if !cfg["conv"].as_str().unwrap_or("").is_empty() {
        let mut out = kv_list(s, "report_pending");
        out.push(json!(text));
        let n = out.len();
        if n > 50 {
            out.drain(..n - 50);
        }
        let _ = s.db.kv_set("report_pending", &Value::Array(out).to_string());
    }
    crate::events::emit(json!({"type": "crm_changed", "acc": s.id}));
}

pub fn history(s: &Session) -> Vec<Value> {
    let mut v = kv_list(s, "report_log");
    v.reverse();
    v
}

/// Deliver at most one pending report per tick (session must be online).
pub fn flush(s: &Arc<Session>) {
    let conv = config(s)["conv"].as_str().unwrap_or("").to_string();
    if conv.is_empty() {
        return;
    }
    let mut out = kv_list(s, "report_pending");
    if out.is_empty() {
        return;
    }
    let last: i64 = s.db.kv_get("report_last").and_then(|v| v.parse().ok()).unwrap_or(0);
    let now = crate::util::now_ms();
    if now - last < 3_000 {
        return;
    }
    let text = out.remove(0);
    let _ = s.db.kv_set("report_pending", &Value::Array(out).to_string());
    let _ = s.db.kv_set("report_last", &now.to_string());
    if !s.db.conv_exists(&conv) {
        let _ = s.db.ensure_conversation(&conv, "Nhóm báo cáo", if conv.starts_with('g') { 1 } else { 0 });
    }
    let _ = s.send_text(&conv, &format!("[ZaLEHA] {}", text.as_str().unwrap_or("")), None);
}
