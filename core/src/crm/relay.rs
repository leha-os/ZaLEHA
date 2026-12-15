//! "Trực nick": watch the account for the owner. Every incoming message is
//! forwarded to a designated group (sender, time, content) so the owner can
//! read it there and instruct an assistant who answers in the original chat.
//! Nothing is ever composed automatically: the only automatic reply is the
//! owner's pre-approved greeting, sent at most once per cooldown per chat.

use super::{local, report};
use crate::protocol::RemoteMessage;
use crate::session::Session;
use anyhow::{anyhow, Result};
use chrono::{Datelike, NaiveTime, Timelike};
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};
use std::sync::Arc;

pub const DEFAULT_GREETING: &str = "Chào anh/chị, em đã nhận được tin nhắn, em sẽ phản hồi lại sớm nha.";

pub fn config(s: &Session) -> Value {
    let v: Value = s.db.kv_get("relay_cfg").and_then(|v| serde_json::from_str(&v).ok()).unwrap_or(json!({}));
    json!({
        "enabled": v["enabled"].as_bool().unwrap_or(false),
        "groupConv": v["groupConv"].as_str().unwrap_or(""),
        "groupName": v["groupName"].as_str().unwrap_or(""),
        "forwardGroups": v["forwardGroups"].as_bool().unwrap_or(false),
        // off | offhours | always
        "autoReply": v["autoReply"].as_str().unwrap_or("off"),
        "greeting": v["greeting"].as_str().filter(|x| !x.trim().is_empty()).unwrap_or(DEFAULT_GREETING),
        "workStart": v["workStart"].as_str().unwrap_or("08:00"),
        "workEnd": v["workEnd"].as_str().unwrap_or("17:30"),
        "workDays": v["workDays"].as_array().cloned().unwrap_or_else(|| vec![json!(1), json!(2), json!(3), json!(4), json!(5), json!(6)]),
        "cooldownHours": v["cooldownHours"].as_i64().unwrap_or(12).clamp(1, 168),
    })
}

pub fn save_config(s: &Session, a: &Value) -> Result<Value> {
    let enabled = a["enabled"].as_bool().unwrap_or(false);
    let group = a["groupConv"].as_str().unwrap_or("").trim().to_string();
    if enabled && group.is_empty() {
        return Err(anyhow!("Chọn nhóm chung để chuyển tin"));
    }
    let mode = a["autoReply"].as_str().unwrap_or("off");
    if !["off", "offhours", "always"].contains(&mode) {
        return Err(anyhow!("Chế độ trả lời không hợp lệ"));
    }
    let start = a["workStart"].as_str().unwrap_or("08:00");
    let end = a["workEnd"].as_str().unwrap_or("17:30");
    let (st, en) = (
        NaiveTime::parse_from_str(start, "%H:%M").map_err(|_| anyhow!("Giờ làm việc phải dạng HH:mm"))?,
        NaiveTime::parse_from_str(end, "%H:%M").map_err(|_| anyhow!("Giờ làm việc phải dạng HH:mm"))?,
    );
    let greeting = a["greeting"].as_str().unwrap_or("").trim().to_string();
    if mode != "off" && greeting.is_empty() {
        return Err(anyhow!("Nhập câu chào mẫu đã duyệt"));
    }
    let days: Vec<i64> = a["workDays"].as_array().map(|x| x.iter().filter_map(|v| v.as_i64()).filter(|v| (1..=7).contains(v)).collect()).unwrap_or_default();
    let cfg = json!({
        "enabled": enabled, "groupConv": group, "groupName": if group.is_empty() { String::new() } else { s.db.conv_title(&group) },
        "forwardGroups": a["forwardGroups"].as_bool().unwrap_or(false), "autoReply": mode, "greeting": greeting,
        "workStart": st.format("%H:%M").to_string(), "workEnd": en.format("%H:%M").to_string(), "workDays": days,
        "cooldownHours": a["cooldownHours"].as_i64().unwrap_or(12).clamp(1, 168),
    });
    s.db.kv_set("relay_cfg", &cfg.to_string())?;
    Ok(cfg)
}

pub fn in_work_hours(cfg: &Value, now: i64) -> bool {
    let t = local(now);
    let wd = t.weekday().number_from_monday() as i64;
    if !cfg["workDays"].as_array().map(|a| a.iter().any(|d| d.as_i64() == Some(wd))).unwrap_or(false) {
        return false;
    }
    let p = |k: &str| NaiveTime::parse_from_str(cfg[k].as_str().unwrap_or(""), "%H:%M").ok();
    let (Some(st), Some(en)) = (p("workStart"), p("workEnd")) else { return true };
    let cur = NaiveTime::from_hms_opt(t.hour(), t.minute(), 0).unwrap_or_default();
    if st <= en { cur >= st && cur < en } else { cur >= st || cur < en }
}

/// Hook for every stored incoming message.
pub fn on_incoming(s: &Session, m: &RemoteMessage) {
    let cfg = config(s);
    if !cfg["enabled"].as_bool().unwrap_or(false) {
        return;
    }
    let now = crate::util::now_ms();
    let group = cfg["groupConv"].as_str().unwrap_or("");
    let report_conv = report::config(s)["conv"].as_str().unwrap_or("").to_string();
    // Only live messages: skip history/backfill, the relay group itself and the report group.
    if m.ts < now - 10 * 60_000 || m.conv_id == group || m.conv_id == report_conv {
        return;
    }
    let is_group = m.conv_id.starts_with("g");
    if is_group && !cfg["forwardGroups"].as_bool().unwrap_or(false) {
        return;
    }
    let mut pv = crate::storage::account_db::preview(m.kind, &m.body, &m.attach);
    if pv.chars().count() > 800 {
        pv = pv.chars().take(800).collect::<String>() + "…";
    }
    let mode = cfg["autoReply"].as_str().unwrap_or("off");
    let want_reply = !is_group && (mode == "always" || (mode == "offhours" && !in_work_hours(&cfg, now)));
    let cooldown = cfg["cooldownHours"].as_i64().unwrap_or(12) * 3_600_000;
    let _ = s.db.with_db(|c| {
        let recent: bool = c
            .query_row("SELECT 1 FROM relay_log WHERE conv=?1 AND auto_replied IN (1,2) AND created>?2", params![m.conv_id, now - cooldown], |_| Ok(()))
            .optional()?
            .is_some();
        c.execute(
            "INSERT INTO relay_log(conv,sender_id,sender_name,preview,msg_id,msg_ts,auto_replied,created) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
            params![m.conv_id, m.sender_id, m.sender_name, pv, m.id, m.ts, if want_reply && !recent { 2 } else { 0 }, now],
        )?;
        Ok(())
    });
    crate::events::emit(json!({"type": "crm_changed", "acc": s.id}));
}

/// Recalls are forwarded too (who, when, what was recalled) when relay is on.
pub fn on_recall(s: &Session, conv: &str, local_id: Option<&str>) {
    let cfg = config(s);
    if !cfg["enabled"].as_bool().unwrap_or(false) || conv == cfg["groupConv"].as_str().unwrap_or("") {
        return;
    }
    if conv.starts_with('g') && !cfg["forwardGroups"].as_bool().unwrap_or(false) {
        return;
    }
    let Ok(Some(r)) = s.db.recall_log("", 0, 1).map(|v| v.into_iter().next()) else { return };
    if r["mine"].as_bool().unwrap_or(false) || local_id.is_none() {
        return;
    }
    let now = crate::util::now_ms();
    let _ = s.db.with_db(|c| {
        c.execute(
            "INSERT INTO relay_log(conv,sender_id,sender_name,preview,msg_id,msg_ts,forwarded,auto_replied,created) VALUES(?1,?2,?3,?4,?5,?6,0,0,?7)",
            params![conv, r["senderId"].as_str().unwrap_or(""), r["sender"].as_str().unwrap_or(""),
                format!("↩️ ĐÃ THU HỒI: {}", r["preview"].as_str().unwrap_or("")), r["msgId"].as_str(), now, now],
        )?;
        Ok(())
    });
}

fn kv_i64(s: &Session, k: &str) -> i64 {
    s.db.kv_get(k).and_then(|v| v.parse().ok()).unwrap_or(0)
}

/// Periodic (online only): send pending greetings, then forward batched messages.
pub fn tick(s: &Arc<Session>, now: i64) {
    let cfg = config(s);
    if !cfg["enabled"].as_bool().unwrap_or(false) || now - kv_i64(s, "relay_last") < 3_000 {
        return;
    }
    // 1) Approved greeting.
    let todo: Option<(i64, String, String)> = s
        .db
        .with_db(|c| Ok(c.query_row("SELECT id, conv, sender_name FROM relay_log WHERE auto_replied=2 ORDER BY id LIMIT 1", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()?))
        .ok()
        .flatten();
    if let Some((id, conv, name)) = todo {
        let _ = s.db.kv_set("relay_last", &now.to_string());
        let greeting = cfg["greeting"].as_str().unwrap_or(DEFAULT_GREETING).to_string();
        let res = s.send_text(&conv, &greeting, None);
        let (status, mid, err) = match &res {
            Ok(m) => (1, m["id"].as_str().map(String::from), None),
            Err(e) => (-1, None, Some(e.to_string())),
        };
        let _ = s.db.with_db(|c| {
            c.execute("UPDATE relay_log SET auto_replied=?2, error=?3 WHERE id=?1", params![id, if status == 1 { 1 } else { -1 }, err])?;
            c.execute(
                "INSERT OR IGNORE INTO crm_queue(job_id,run_key,conv_id,name,kind,status,msg_id,error,created,sent_at,day)
                 VALUES('relay',?1,?2,?3,'relay',?4,?5,?6,?7,?7,'')",
                params![format!("relay-{}", id), conv, name, status, mid, err, now],
            )?;
            Ok(())
        });
        crate::events::emit(json!({"type": "crm_changed", "acc": s.id}));
        return;
    }
    // 2) Forward the oldest conversation's pending messages (4 s batching window).
    let group = cfg["groupConv"].as_str().unwrap_or("").to_string();
    if group.is_empty() {
        return;
    }
    let rows: Vec<(i64, String, String, String, i64, i64)> = s
        .db
        .with_db(|c| {
            let conv: Option<String> = c
                .query_row("SELECT conv FROM relay_log WHERE forwarded=0 AND auto_replied<>2 AND created<=?1 ORDER BY id LIMIT 1", [now - 4_000], |r| r.get(0))
                .optional()?;
            let Some(conv) = conv else { return Ok(Vec::new()) };
            let mut st = c.prepare("SELECT id, conv, sender_name, preview, msg_ts, auto_replied FROM relay_log WHERE forwarded=0 AND conv=?1 ORDER BY id LIMIT 20")?;
            let v = st.query_map([conv], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))?.filter_map(|r| r.ok()).collect();
            Ok(v)
        })
        .unwrap_or_default();
    if rows.is_empty() {
        return;
    }
    let _ = s.db.kv_set("relay_last", &now.to_string());
    let conv = rows[0].1.clone();
    let sender = rows[0].2.clone();
    let where_ = if conv.starts_with('g') { format!(" trong nhóm \"{}\"", s.db.conv_title(&conv)) } else { String::new() };
    let mut text = format!("📩 Tin mới từ {}{} · {}", sender, where_, local(rows[0].4).format("%H:%M %d/%m/%Y"));
    for (_, _, name, pv, ts, _) in &rows {
        if conv.starts_with('g') && *name != sender {
            text.push_str(&format!("\n• {} ({}): {}", name, local(*ts).format("%H:%M"), pv));
        } else {
            text.push_str(&format!("\n• {} {}", local(*ts).format("%H:%M"), pv));
        }
    }
    if rows.iter().any(|r| r.5 == 1) {
        text.push_str("\n↪️ Đã tự gửi câu chào mẫu.");
    }
    if !s.db.conv_exists(&group) {
        let _ = s.db.ensure_conversation(&group, &cfg["groupName"].as_str().unwrap_or("Nhóm chung").to_string(), if group.starts_with('g') { 1 } else { 0 });
    }
    let res = s.send_text(&group, &text, None);
    let err = res.err().map(|e| e.to_string());
    let ids: Vec<i64> = rows.iter().map(|r| r.0).collect();
    let _ = s.db.with_db(|c| {
        for id in &ids {
            c.execute("UPDATE relay_log SET forwarded=?2, error=COALESCE(?3,error) WHERE id=?1", params![id, if err.is_none() { 1 } else { -1 }, err])?;
        }
        Ok(())
    });
    crate::events::emit(json!({"type": "crm_changed", "acc": s.id}));
}

/// Inbox for the "Trực nick" tab. `filter`: all | unanswered
pub fn inbox(s: &Session, filter: &str, limit: i64) -> Result<Vec<Value>> {
    s.db.with_db(|c| {
        let mut st = c.prepare(
            "SELECT r.conv, MAX(r.msg_ts), COUNT(*), (SELECT sender_name FROM relay_log x WHERE x.conv=r.conv ORDER BY x.id DESC LIMIT 1),
                    (SELECT preview FROM relay_log x WHERE x.conv=r.conv ORDER BY x.id DESC LIMIT 1),
                    MAX(r.auto_replied=1), MIN(r.forwarded), COALESCE(cv.title,''),
                    COALESCE((SELECT MAX(m.ts) FROM messages m WHERE m.conv_id=r.conv AND m.mine=1 AND m.is_deleted=0
                       AND m.id NOT IN (SELECT msg_id FROM crm_queue WHERE kind='relay' AND msg_id IS NOT NULL)), 0)
             FROM relay_log r LEFT JOIN conversations cv ON cv.id=r.conv
             GROUP BY r.conv ORDER BY MAX(r.msg_ts) DESC LIMIT ?1",
        )?;
        let v = st
            .query_map([limit.clamp(1, 500)], |r| {
                let last_in: i64 = r.get(1)?;
                let last_out: i64 = r.get(8)?;
                Ok(json!({
                    "conv": r.get::<_, String>(0)?, "lastTs": last_in, "count": r.get::<_, i64>(2)?, "sender": r.get::<_, String>(3)?,
                    "preview": r.get::<_, String>(4)?, "autoReplied": r.get::<_, i64>(5)? == 1, "forwarded": r.get::<_, i64>(6)? == 1,
                    "title": r.get::<_, String>(7)?, "answered": last_out > last_in, "answeredAt": if last_out > 0 { json!(last_out) } else { Value::Null },
                }))
            })?
            .filter_map(|r| r.ok())
            .filter(|v| filter != "unanswered" || !v["answered"].as_bool().unwrap_or(false))
            .collect();
        Ok(v)
    })
}
