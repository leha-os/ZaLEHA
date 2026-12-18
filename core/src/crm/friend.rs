//! Tự động đồng ý kết bạn, tuỳ chỉnh: tất cả / bạn cùng nhóm (chọn nhóm) /
//! số điện thoại đã biết trước / người trong lịch sinh nhật.

use crate::session::Session;
use anyhow::Result;
use serde_json::{json, Value};
use std::sync::Arc;

pub fn config(s: &Session) -> Value {
    let v: Value = s.db.kv_get("friend_auto").and_then(|x| serde_json::from_str(&x).ok()).unwrap_or(json!({}));
    json!({
        "enabled": v["enabled"].as_bool().unwrap_or(false),
        "all": v["all"].as_bool().unwrap_or(false),
        "sameGroup": v["sameGroup"].as_bool().unwrap_or(true),
        "groups": v["groups"].clone(),
        "knownPhone": v["knownPhone"].as_bool().unwrap_or(true),
        "inBirthday": v["inBirthday"].as_bool().unwrap_or(false),
        "log": v["log"].clone(),
    })
}

pub fn save_config(s: &Session, a: &Value) -> Result<Value> {
    let mut cfg = config(s);
    for k in ["enabled", "all", "sameGroup", "knownPhone", "inBirthday"] {
        if let Some(v) = a.get(k) { cfg[k] = v.clone(); }
    }
    if let Some(g) = a.get("groups") { cfg["groups"] = g.clone(); }
    s.db.kv_set("friend_auto", &cfg.to_string())?;
    Ok(cfg)
}

fn norm_phone(p: &str) -> String {
    let d: String = p.chars().filter(|c| c.is_ascii_digit()).collect();
    if d.starts_with("84") && d.len() > 9 { format!("0{}", &d[2..]) } else { d }
}

pub fn tick(s: &Arc<Session>, now: i64) {
    let cfg = config(s);
    if !cfg["enabled"].as_bool().unwrap_or(false) { return; }
    let last: i64 = s.db.kv_get("friend_auto_tick").and_then(|v| v.parse().ok()).unwrap_or(0);
    if now - last < 300_000 { return; }
    let _ = s.db.kv_set("friend_auto_tick", &now.to_string());
    let s2 = s.clone();
    std::thread::spawn(move || { let _ = run(&s2); });
}

pub fn run(s: &Arc<Session>) -> Result<Value> {
    let cfg = config(s);
    let reqs = s.remote_wait("friend_requests", json!({}))?;
    let list = reqs.as_array().cloned().unwrap_or_default();
    // Member uids of chosen groups (empty list = any group).
    let chosen: Vec<String> = cfg["groups"].as_array().map(|a| a.iter()
        .filter_map(|g| g["id"].as_str().map(String::from)).collect()).unwrap_or_default();
    let mut group_members: Vec<String> = Vec::new();
    if cfg["sameGroup"].as_bool().unwrap_or(false) {
        let convs: Vec<String> = if chosen.is_empty() {
            s.db.with_conn(|c| {
                let mut st = c.prepare("SELECT id FROM conversations WHERE id LIKE 'g_%'")?;
                let v = st.query_map([], |r| r.get::<_, String>(0))?.filter_map(|r| r.ok()).collect();
                Ok::<_, anyhow::Error>(v)
            }).unwrap_or_default()
        } else { chosen.clone() };
        for g in &convs {
            for m in s.db.conv_members(g) {
                if let Some(id) = m["id"].as_str() { group_members.push(id.to_string()); }
            }
        }
    }
    // Known phones: contacts + CRM roster + birthday list.
    let mut known: Vec<String> = Vec::new();
    if cfg["knownPhone"].as_bool().unwrap_or(false) {
        let phones: Vec<String> = s.db.with_conn(|c| {
            let mut out = Vec::new();
            if let Ok(mut st) = c.prepare("SELECT phone FROM contacts WHERE phone<>'' UNION SELECT phone FROM crm_people WHERE phone<>''") {
                if let Ok(rows) = st.query_map([], |r| r.get::<_, String>(0)) {
                    out.extend(rows.filter_map(|r| r.ok()));
                }
            }
            Ok::<_, anyhow::Error>(out)
        }).unwrap_or_default();
        known = phones.iter().map(|p| norm_phone(p)).collect();
    }
    let bday = super::birthday::manual_list(s).unwrap_or_default();
    let mut accepted = Vec::new();
    for r in &list {
        let uid = r["uid"].as_str().unwrap_or("");
        if uid.is_empty() { continue; }
        let phone = norm_phone(r["phone"].as_str().unwrap_or(""));
        let why = if cfg["all"].as_bool().unwrap_or(false) { Some("tất cả") }
            else if group_members.iter().any(|m| m == uid) { Some("bạn cùng nhóm") }
            else if !phone.is_empty() && known.contains(&phone) { Some("số đã biết") }
            else if cfg["inBirthday"].as_bool().unwrap_or(false)
                && bday.iter().any(|b| b["uid"].as_str() == Some(uid)
                    || (!phone.is_empty() && norm_phone(b["phone"].as_str().unwrap_or("")) == phone)) {
                Some("trong lịch sinh nhật")
            } else { None };
        if let Some(why) = why {
            if s.remote_wait("friend_accept", json!({"uid": uid})).is_ok() {
                accepted.push(json!({"uid": uid, "name": r["name"], "why": why, "at": crate::util::now_ms()}));
            }
        }
    }
    if !accepted.is_empty() {
        let mut cfg2 = config(s);
        let mut log = cfg2["log"].as_array().cloned().unwrap_or_default();
        log.extend(accepted.iter().cloned());
        if log.len() > 100 { log = log[log.len() - 100..].to_vec(); }
        cfg2["log"] = json!(log);
        let _ = s.db.kv_set("friend_auto", &cfg2.to_string());
        let names: Vec<String> = accepted.iter().map(|a| a["name"].as_str().unwrap_or("").into()).collect();
        super::report::send_kind(s, &format!("🤝 Đã tự đồng ý kết bạn: {}", names.join(", ")), "friend");
    }
    Ok(json!({"pending": list.len(), "accepted": accepted}))
}
