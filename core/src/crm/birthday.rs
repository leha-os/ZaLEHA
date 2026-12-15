//! Birthday greetings (CMSN): reminder batch before the day, owner approval,
//! timed sending of the preset template, at most once per person per day.

use super::{local, report, store, to_ms, Target};
use crate::session::Session;
use anyhow::{anyhow, Result};
use chrono::{Duration as CDuration, NaiveDate, NaiveTime};
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};

pub const JOB: &str = "bday";

pub fn config(s: &Session) -> Value {
    let v: Value = s.db.kv_get("bday_cfg").and_then(|v| serde_json::from_str(&v).ok()).unwrap_or(json!({}));
    json!({
        "enabled": v["enabled"].as_bool().unwrap_or(false),
        "templateId": v["templateId"].as_str().unwrap_or(""),
        "time": v["time"].as_str().unwrap_or("08:00"),
        "leadHours": v["leadHours"].as_i64().unwrap_or(24).clamp(0, 72),
        // approve: send only after "Duyệt"; auto: send without approval; manual: reminders only
        "mode": v["mode"].as_str().unwrap_or("approve"),
    })
}

pub fn save_config(s: &Session, a: &Value) -> Result<Value> {
    let time = a["time"].as_str().unwrap_or("08:00");
    let t = NaiveTime::parse_from_str(time, "%H:%M").map_err(|_| anyhow!("Giờ gửi phải dạng HH:mm"))?;
    let mode = a["mode"].as_str().unwrap_or("approve");
    if !["approve", "auto", "manual"].contains(&mode) {
        return Err(anyhow!("Chế độ không hợp lệ"));
    }
    let tid = a["templateId"].as_str().unwrap_or("");
    let enabled = a["enabled"].as_bool().unwrap_or(false);
    if enabled && mode != "manual" && s.db.with_db(|c| store::template(c, tid))?.is_none() {
        return Err(anyhow!("Chọn mẫu tin chúc mừng sinh nhật"));
    }
    let cfg = json!({
        "enabled": enabled, "templateId": tid, "time": t.format("%H:%M").to_string(),
        "leadHours": a["leadHours"].as_i64().unwrap_or(24).clamp(0, 72), "mode": mode,
    });
    s.db.kv_set("bday_cfg", &cfg.to_string())?;
    Ok(cfg)
}

fn send_at(cfg: &Value, day: NaiveDate) -> i64 {
    let t = NaiveTime::parse_from_str(cfg["time"].as_str().unwrap_or("08:00"), "%H:%M").unwrap_or_default();
    to_ms(day.and_time(t))
}

/// People to greet on `day`: roster + friends with a birthday that day, not opted out.
fn people_on(s: &Session, day: NaiveDate) -> Result<Vec<Value>> {
    Ok(s.db.with_db(store::recipients)?
        .into_iter()
        .filter(|c| !c["optOut"].as_bool().unwrap_or(false))
        .filter(|c| super::born_on(c["birthday"].as_str().unwrap_or(""), day))
        .collect())
}

fn batch_status(s: &Session, day: &str) -> Option<String> {
    s.db.with_conn(|c| c.query_row("SELECT status FROM crm_bday_batch WHERE day=?1", [day], |r| r.get::<_, String>(0)).optional()).ok().flatten()
}

fn set_status(s: &Session, day: &str, status: &str) {
    let _ = s.db.with_conn(|c| c.execute("UPDATE crm_bday_batch SET status=?2, decided_at=?3 WHERE day=?1", params![day, status, crate::util::now_ms()]));
}

fn day_label(day: NaiveDate, now: i64) -> String {
    let today = local(now).date();
    let rel = match (day - today).num_days() {
        0 => "Hôm nay".to_string(),
        1 => "Ngày mai".to_string(),
        2 => "Ngày kia".to_string(),
        _ => String::new(),
    };
    if rel.is_empty() { day.format("%d/%m/%Y").to_string() } else { format!("{} ({})", rel, day.format("%d/%m/%Y")) }
}

/// Build the reminder batch for `day` (idempotent).
pub fn create_batch(s: &Session, day: NaiveDate, now: i64, cfg: &Value) -> Result<()> {
    let key = day.format("%Y-%m-%d").to_string();
    if let Some(st) = batch_status(s, &key) {
        // A batch created before contacts/birthdays finished syncing was locked
        // as "empty" for the whole day. Re-check: if people exist now, rebuild.
        if st != "empty" || people_on(s, day)?.is_empty() {
            return Ok(());
        }
        let _ = s.db.with_conn(|c| {
            c.execute("DELETE FROM crm_bday_items WHERE day=?1", params![key])?;
            c.execute("DELETE FROM crm_bday_batch WHERE day=?1", params![key])
        });
    }
    let people = people_on(s, day)?;
    let mode = cfg["mode"].as_str().unwrap_or("approve");
    let status = if people.is_empty() { "empty" } else if mode == "auto" { "approved" } else if mode == "manual" { "manual" } else { "pending" };
    s.db.with_db(|c| {
        let tx = c.unchecked_transaction()?;
        tx.execute("INSERT OR IGNORE INTO crm_bday_batch(day,status,created) VALUES(?1,?2,?3)", params![key, status, now])?;
        for p in &people {
            let conv = p["conv"].as_str();
            let reason = if conv.is_none() { "Chưa khớp Zalo" } else { "" };
            tx.execute(
                "INSERT OR IGNORE INTO crm_bday_items(day,key,person_id,conv,name,include,reason) VALUES(?1,?2,?3,?4,?5,?6,?7)",
                params![key, p["key"].as_str().unwrap_or(""), p["personId"].as_str(), conv, p["name"].as_str().unwrap_or(""), conv.is_some() as i64, reason],
            )?;
        }
        tx.commit()?;
        Ok(())
    })?;
    if people.is_empty() {
        return Ok(());
    }
    let names: Vec<String> = people.iter().map(|p| p["name"].as_str().unwrap_or("").to_string()).collect();
    let tname = s.db.with_db(|c| store::template(c, cfg["templateId"].as_str().unwrap_or(""))).ok().flatten().and_then(|t| t["name"].as_str().map(String::from));
    let tail = match mode {
        "auto" => format!("Sẽ tự gửi lúc {} bằng mẫu \"{}\".", cfg["time"].as_str().unwrap_or(""), tname.unwrap_or_default()),
        "manual" => "Vào CRM › Sinh nhật để bấm \"Gửi chúc\" từng người.".to_string(),
        _ => match tname {
            Some(n) => format!("Đã set sẵn mẫu \"{}\" — bấm Duyệt để gửi lúc {}.", n, cfg["time"].as_str().unwrap_or("")),
            None => "Chưa chọn mẫu tin — vào CRM › Sinh nhật để chọn mẫu và Duyệt.".to_string(),
        },
    };
    report::send_kind(s, &format!("🎂 {} có {} người sinh nhật: {}. {}", day_label(day, now), people.len(), report::names(&names), tail), "birthday");
    Ok(())
}

/// Periodic: create reminder batches, enqueue approved ones at send time, expire late ones.
pub fn tick(s: &Session, now: i64) {
    let cfg = config(s);
    if !cfg["enabled"].as_bool().unwrap_or(false) {
        // Birthday heads-up even when auto-greeting (CMSN) is off: once a day
        // from 07:00, name today's birthdays so the owner can greet by hand.
        let today = local(now).date();
        let key = today.format("%Y-%m-%d").to_string();
        let hour = {
            use chrono::Timelike;
            local(now).hour()
        };
        let last_check: i64 = s.db.kv_get("bday_notice_check").and_then(|v| v.parse().ok()).unwrap_or(0);
        if hour >= 7 && now - last_check > 1_800_000 && s.db.kv_get("bday_notice_day").as_deref() != Some(key.as_str()) {
            let _ = s.db.kv_set("bday_notice_check", &now.to_string());
            if let Ok(people) = people_on(s, today) {
                if !people.is_empty() {
                    let _ = s.db.kv_set("bday_notice_day", &key);
                    let names: Vec<String> = people.iter().map(|p| p["name"].as_str().unwrap_or("").to_string()).collect();
                    report::send_kind(
                        s,
                        &format!("🎂 Hôm nay sinh nhật: {}. Vào CRM › Sinh nhật để gửi chúc.", report::names(&names)),
                        "birthday",
                    );
                }
            }
        }
        return;
    }
    let last: i64 = s.db.kv_get("bday_tick").and_then(|v| v.parse().ok()).unwrap_or(0);
    if now - last < 30_000 {
        return;
    }
    let _ = s.db.kv_set("bday_tick", &now.to_string());
    let lead = cfg["leadHours"].as_i64().unwrap_or(24) * 3_600_000;
    let today = local(now).date();
    for add in 0..=3 {
        let day = today + CDuration::days(add);
        let at = send_at(&cfg, day);
        if now >= at - lead && now <= at + super::LATE_GRACE_MS {
            let _ = create_batch(s, day, now, &cfg);
        }
    }
    // Act on batches of today / yesterday.
    for add in [-1i64, 0] {
        let day = today + CDuration::days(add);
        let key = day.format("%Y-%m-%d").to_string();
        let at = send_at(&cfg, day);
        if now < at {
            continue;
        }
        match batch_status(s, &key).as_deref() {
            Some("approved") if now - at <= super::LATE_GRACE_MS => {
                let n = enqueue(s, &key, &cfg).unwrap_or(0);
                set_status(s, &key, "queued");
                if n == 0 {
                    report::send_kind(s, &format!("🎂 {}: không còn ai để gửi chúc (đã gửi hoặc bỏ chọn).", day.format("%d/%m/%Y")), "birthday");
                }
            }
            Some("approved") | Some("pending") if now - at > super::LATE_GRACE_MS => {
                set_status(s, &key, "expired");
                report::send_kind(s, &format!("⏭️ Sinh nhật {}: chưa được duyệt/gửi trong 6 giờ sau giờ hẹn — đã bỏ qua. Có thể gửi tay trong CRM.", day.format("%d/%m/%Y")), "birthday");
            }
            _ => {}
        }
    }
}

fn enqueue(s: &Session, day: &str, cfg: &Value) -> Result<i64> {
    let tid = cfg["templateId"].as_str().unwrap_or("").to_string();
    let items: Vec<(Option<String>, String, String)> = s.db.with_db(|c| {
        let mut st = c.prepare("SELECT person_id, conv, name FROM crm_bday_items WHERE day=?1 AND include=1 AND conv IS NOT NULL")?;
        let v = st.query_map([day], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.filter_map(|r| r.ok()).collect();
        Ok(v)
    })?;
    let mut n = 0;
    for (person, conv, name) in items {
        if s.db.with_conn(|c| store::birthday_sent(c, &conv, day)) {
            continue;
        }
        let t = Target { conv, person, name };
        if super::push(s, JOB, day, &t, "birthday", Some(&tid), day)? {
            n += 1;
        }
    }
    Ok(n)
}

/// Pending/recent batches with their items, newest first.
pub fn batches(s: &Session) -> Result<Vec<Value>> {
    let cfg = config(s);
    let today = local(crate::util::now_ms()).date().format("%Y-%m-%d").to_string();
    s.db.with_db(|c| {
        let mut st = c.prepare("SELECT day, status, created FROM crm_bday_batch WHERE status<>'empty' AND day>=date(?1,'-3 day') ORDER BY day DESC")?;
        let heads: Vec<(String, String, i64)> = st.query_map([&today], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.filter_map(|r| r.ok()).collect();
        let mut out = Vec::new();
        for (day, status, created) in heads {
            let mut st = c.prepare(
                "SELECT i.key, i.name, i.conv, i.include, i.reason,
                        (SELECT q.status FROM crm_queue q WHERE q.kind='birthday' AND q.day=i.day AND q.conv_id=i.conv ORDER BY q.status DESC LIMIT 1),
                        (SELECT q.error FROM crm_queue q WHERE q.kind='birthday' AND q.day=i.day AND q.conv_id=i.conv ORDER BY q.id DESC LIMIT 1)
                 FROM crm_bday_items i WHERE i.day=?1 ORDER BY i.name",
            )?;
            let items: Vec<Value> = st
                .query_map([&day], |r| {
                    Ok(json!({"key": r.get::<_, String>(0)?, "name": r.get::<_, String>(1)?, "conv": r.get::<_, Option<String>>(2)?,
                        "include": r.get::<_, i64>(3)? != 0, "reason": r.get::<_, String>(4)?, "sent": r.get::<_, Option<i64>>(5)?, "error": r.get::<_, Option<String>>(6)?}))
                })?
                .filter_map(|r| r.ok())
                .collect();
            let d = NaiveDate::parse_from_str(&day, "%Y-%m-%d").unwrap_or_default();
            out.push(json!({"day": day, "date": d.format("%d/%m/%Y").to_string(), "status": status, "created": created,
                "sendAt": send_at(&cfg, d), "items": items}));
        }
        Ok(out)
    })
}

/// Owner approves a batch; `include` lists the item keys to send to.
pub fn approve(s: &Session, day: &str, include: Option<&[String]>) -> Result<()> {
    let cfg = config(s);
    if s.db.with_db(|c| store::template(c, cfg["templateId"].as_str().unwrap_or("")))?.is_none() {
        return Err(anyhow!("Chưa chọn mẫu tin chúc mừng sinh nhật"));
    }
    match batch_status(s, day).as_deref() {
        Some("pending") | Some("manual") | Some("expired") | Some("cancelled") => {}
        Some("approved") | Some("queued") => return Err(anyhow!("Đã duyệt rồi")),
        _ => return Err(anyhow!("Không có danh sách sinh nhật ngày này")),
    }
    if let Some(keys) = include {
        s.db.with_db(|c| {
            c.execute("UPDATE crm_bday_items SET include=0 WHERE day=?1", [day])?;
            for k in keys {
                c.execute("UPDATE crm_bday_items SET include=1 WHERE day=?1 AND key=?2 AND conv IS NOT NULL", params![day, k])?;
            }
            Ok(())
        })?;
    }
    let d = NaiveDate::parse_from_str(day, "%Y-%m-%d").map_err(|_| anyhow!("Ngày không hợp lệ"))?;
    let now = crate::util::now_ms();
    let at = send_at(&cfg, d);
    if now >= at {
        // Approved after the send time (or for an expired batch): send now.
        let n = enqueue(s, day, &cfg)?;
        set_status(s, day, "queued");
        report::send_kind(s, &format!("✅ Đã duyệt sinh nhật {} — đang gửi {} lời chúc.", d.format("%d/%m/%Y"), n), "birthday");
    } else {
        set_status(s, day, "approved");
        let n: i64 = s.db.with_conn(|c| c.query_row("SELECT COUNT(*) FROM crm_bday_items WHERE day=?1 AND include=1", [day], |r| r.get(0)))?;
        report::send_kind(s, &format!("✅ Đã duyệt: sẽ gửi {} lời chúc lúc {}.", n, local(at).format("%H:%M %d/%m/%Y")), "birthday");
    }
    Ok(())
}

pub fn cancel(s: &Session, day: &str) -> Result<()> {
    set_status(s, day, "cancelled");
    s.db.with_conn(|c| c.execute("UPDATE crm_queue SET status=2, error='Đã huỷ' WHERE status=0 AND kind='birthday' AND day=?1", [day]))?;
    report::send_kind(s, &format!("🚫 Đã huỷ gửi chúc sinh nhật ngày {}.", day), "birthday");
    Ok(())
}

/// Manual "Gửi chúc" for one person (roster key or uid), today.
pub fn send_one(s: &Session, key: &str, template_id: Option<&str>) -> Result<()> {
    let cfg = config(s);
    let tid = template_id.filter(|t| !t.is_empty()).map(String::from).unwrap_or_else(|| cfg["templateId"].as_str().unwrap_or("").to_string());
    if s.db.with_db(|c| store::template(c, &tid))?.is_none() {
        return Err(anyhow!("Chưa chọn mẫu tin chúc mừng sinh nhật"));
    }
    let p = s
        .db
        .with_db(store::recipients)?
        .into_iter()
        .find(|c| c["key"].as_str() == Some(key) || c["uid"].as_str() == Some(key))
        .ok_or_else(|| anyhow!("Không tìm thấy người này"))?;
    let conv = p["conv"].as_str().ok_or_else(|| anyhow!("Người này chưa khớp tài khoản Zalo"))?.to_string();
    let now = crate::util::now_ms();
    let day = local(now).format("%Y-%m-%d").to_string();
    if s.db.with_conn(|c| store::birthday_sent(c, &conv, &day)) {
        return Err(anyhow!("Hôm nay đã gửi chúc người này rồi"));
    }
    let pending: bool = s.db.with_db(|c| {
        Ok(c.query_row("SELECT 1 FROM crm_queue WHERE kind='birthday' AND status=0 AND conv_id=?1 AND day=?2", params![conv, day], |_| Ok(())).optional()?.is_some())
    })?;
    if pending {
        return Err(anyhow!("Đang chờ gửi cho người này"));
    }
    let t = Target { conv, person: p["personId"].as_str().map(String::from), name: p["name"].as_str().unwrap_or("").to_string() };
    super::push(s, JOB, &format!("manual-{}", now), &t, "birthday", Some(&tid), &day)?;
    Ok(())
}
