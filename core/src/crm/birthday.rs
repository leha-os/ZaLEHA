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
    let v: Value =
        s.db.kv_get("bday_cfg")
            .and_then(|v| serde_json::from_str(&v).ok())
            .unwrap_or(json!({}));
    json!({
        "enabled": v["enabled"].as_bool().unwrap_or(false),
        "templateId": v["templateId"].as_str().unwrap_or(""),
        "time": v["time"].as_str().unwrap_or("08:00"),
        "leadHours": v["leadHours"].as_i64().unwrap_or(24).clamp(0, 72),
        // approve: send only after "Duyệt"; auto: send without approval; manual: reminders only
        "mode": v["mode"].as_str().unwrap_or("approve"),
        "groupConv": v["groupConv"].as_str().unwrap_or(""),
        "groupTitle": v["groupTitle"].as_str().unwrap_or(""),
        "reportConv": v["reportConv"].as_str().unwrap_or(""),
        "reportTitle": v["reportTitle"].as_str().unwrap_or(""),
        "groupText": v["groupText"].as_str().unwrap_or(""),
        "groupFmt": v["groupFmt"].clone(),
        "groupImages": v["groupImages"].clone(),
        "reportText": v["reportText"].as_str().unwrap_or(""),
        "remindConv": v["remindConv"].as_str().unwrap_or(""),
        "remindTitle": v["remindTitle"].as_str().unwrap_or(""),
        "remindOffsets": v["remindOffsets"].as_str().unwrap_or("1d"),
        "remindText": v["remindText"].as_str().unwrap_or(""),
        "sendPrivate": v["sendPrivate"].as_bool().unwrap_or(true),
        "driveLink": v["driveLink"].as_str().unwrap_or(""),
    })
}

pub fn save_config(s: &Session, a: &Value) -> Result<Value> {
    let time = a["time"].as_str().unwrap_or("08:00");
    let t =
        NaiveTime::parse_from_str(time, "%H:%M").map_err(|_| anyhow!("Giờ gửi phải dạng HH:mm"))?;
    let mode = a["mode"].as_str().unwrap_or("approve");
    if !["approve", "auto", "manual"].contains(&mode) {
        return Err(anyhow!("Chế độ không hợp lệ"));
    }
    let tid = a["templateId"].as_str().unwrap_or("");
    let enabled = a["enabled"].as_bool().unwrap_or(false);
    if !a["remindConv"].as_str().unwrap_or("").is_empty() {
        let raw = a["remindOffsets"].as_str().unwrap_or("1d");
        if parse_offsets(raw).len() != raw.split(',').count() {
            return Err(anyhow!("Mốc nhắc từ 1 phút đến 31 ngày, ví dụ 1d,3h"));
        }
    }
    let has_own = !a["groupText"].as_str().unwrap_or("").trim().is_empty();
    if enabled
        && mode != "manual"
        && !has_own
        && s.db.with_db(|c| store::template(c, tid))?.is_none()
    {
        return Err(anyhow!("Soạn câu chúc sinh nhật hoặc chọn mẫu tin"));
    }
    let cfg = json!({
        "enabled": enabled, "templateId": tid, "time": t.format("%H:%M").to_string(),
        "leadHours": a["leadHours"].as_i64().unwrap_or(24).clamp(0, 72), "mode": mode,
        "groupConv": a["groupConv"].as_str().unwrap_or(""),
        "groupTitle": a["groupTitle"].as_str().unwrap_or(""),
        "reportConv": a["reportConv"].as_str().unwrap_or(""),
        "reportTitle": a["reportTitle"].as_str().unwrap_or(""),
        "groupText": a["groupText"].as_str().unwrap_or(""),
        "groupFmt": a["groupFmt"].clone(),
        "groupImages": a["groupImages"].clone(),
        "reportText": a["reportText"].as_str().unwrap_or(""),
        "remindConv": a["remindConv"].as_str().unwrap_or(""),
        "remindTitle": a["remindTitle"].as_str().unwrap_or(""),
        "remindOffsets": a["remindOffsets"].as_str().unwrap_or("1d"),
        "remindText": a["remindText"].as_str().unwrap_or(""),
        "sendPrivate": a["sendPrivate"].as_bool().unwrap_or(true),
        "driveLink": a["driveLink"].as_str().unwrap_or(""),
    });
    let _guard = s.birthday_lock.lock();
    s.db.kv_set("bday_cfg", &cfg.to_string())?;
    s.db.kv_set("bday_tick", "0")?;
    Ok(cfg)
}

fn send_at(cfg: &Value, day: NaiveDate) -> i64 {
    let t = NaiveTime::parse_from_str(cfg["time"].as_str().unwrap_or("08:00"), "%H:%M")
        .unwrap_or_default();
    to_ms(day.and_time(t))
}

/// People to greet on `day`: roster + friends with a birthday that day, not opted out.
pub(super) fn birthday_people(s: &Session) -> Result<Vec<Value>> {
    let mut out = s.db.with_db(store::recipients)?;
    // Manual entries (typed / Excel): people in the group who are not friends.
    for m in manual_list(s)? {
        let uid = m["uid"].as_str().unwrap_or("").to_string();
        if !uid.is_empty() {
            if let Some(c) = out
                .iter_mut()
                .find(|c| c["uid"].as_str() == Some(uid.as_str()))
            {
                c["birthday"] = m["birthday"].clone();
                continue;
            }
        }
        out.push(json!({"key": format!("m_{}", m["id"].as_str().unwrap_or("")),
            "phone":m["phone"], "inRoster": true, "personId": null, "name": m["name"], "uid": if uid.is_empty() { Value::Null } else { json!(uid) },
            "conv": if uid.is_empty() { Value::Null } else { json!(format!("u_{}", uid)) },
            "birthday": m["birthday"], "optOut": false}));
    }
    out.retain(|c| !c["optOut"].as_bool().unwrap_or(false));
    Ok(out)
}

fn people_on(s: &Session, day: NaiveDate) -> Result<Vec<Value>> {
    Ok(birthday_people(s)?
        .into_iter()
        .filter(|c| super::born_on(c["birthday"].as_str().unwrap_or(""), day))
        .collect())
}

fn ensure_manual(s: &Session) {
    let _ = s.db.with_conn(|c| c.execute_batch(
        "CREATE TABLE IF NOT EXISTS bday_manual(id TEXT PRIMARY KEY, name TEXT, uid TEXT, birthday TEXT, phone TEXT)"));
}

pub fn manual_list(s: &Session) -> Result<Vec<Value>> {
    ensure_manual(s);
    // Bỏ năm khỏi dữ liệu cũ: chỉ giữ dd/mm.
    let _ = s.db.with_conn(|c| {
        c.execute(
            "UPDATE bday_manual SET birthday=substr(birthday,1,5) WHERE length(birthday)>5",
            [],
        )
    });
    s.db.with_conn(|c| {
        let mut st = c.prepare("SELECT id,name,uid,birthday,phone FROM bday_manual ORDER BY name")?;
        let v = st.query_map([], |r| Ok(json!({"id": r.get::<_,String>(0)?, "name": r.get::<_,String>(1)?,
            "uid": r.get::<_,String>(2)?, "birthday": r.get::<_,String>(3)?, "phone": r.get::<_,String>(4)?})))?
            .filter_map(|r| r.ok()).collect();
        Ok(v)
    })
}

/// Add/update many manual birthdays at once. Rows: {name, birthday, uid?, phone?}
/// uid auto-matched by exact name against group members/contacts when missing.
pub fn manual_save_many(s: &Session, a: &Value) -> Result<Value> {
    ensure_manual(s);
    let group = a["groupConv"].as_str().unwrap_or("");
    let members = if group.starts_with("g_") {
        s.db.conv_members(group)
    } else {
        vec![]
    };
    let mut added = 0;
    let mut matched = 0;
    let mut errors = Vec::new();
    for (i, row) in a["rows"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .enumerate()
    {
        let name = row["name"].as_str().unwrap_or("").trim().to_string();
        let bday_raw = row["birthday"].as_str().unwrap_or("").trim().to_string();
        // Chỉ lấy ngày/tháng, bỏ năm.
        let bday = super::parse_birthday(&bday_raw)
            .map(|(d, m, _)| format!("{:02}/{:02}", d, m))
            .unwrap_or(bday_raw);
        if name.is_empty() || super::parse_birthday(&bday).is_none() {
            errors.push(format!("Dòng {}: cần tên + ngày sinh dd/mm[/yyyy]", i + 1));
            continue;
        }
        let mut uid = row["uid"].as_str().unwrap_or("").to_string();
        if uid.is_empty() && row["phone"].as_str().unwrap_or("").trim().is_empty() {
            let fold = crate::text::normalize::fold(&name);
            let hits: Vec<_> = members
                .iter()
                .filter(|m| crate::text::normalize::fold(m["name"].as_str().unwrap_or("")) == fold)
                .collect();
            if hits.len() == 1 {
                uid = hits[0]["id"].as_str().unwrap_or("").to_string();
            }
        }
        if !uid.is_empty() {
            matched += 1;
        }
        let id = if uid.is_empty() {
            format!("n{}", crate::text::normalize::fold(&name).replace(' ', "_"))
        } else {
            uid.clone()
        };
        s.db.with_conn(|c| c.execute(
            "INSERT INTO bday_manual(id,name,uid,birthday,phone) VALUES(?1,?2,?3,?4,?5) ON CONFLICT(id) DO UPDATE SET name=?2,uid=CASE WHEN ?3<>'' THEN ?3 WHEN ?5<>'' AND ?5<>phone THEN '' ELSE uid END,birthday=?4,phone=COALESCE(NULLIF(?5,''),phone)",
            params![id, name, uid, bday, store::normalize_phone(row["phone"].as_str().unwrap_or(""))]))?;
        added += 1;
    }
    Ok(json!({"added": added, "matched": matched, "errors": errors}))
}

pub fn manual_delete(s: &Session, id: &str) -> Result<()> {
    ensure_manual(s);
    s.db.with_conn(|c| c.execute("DELETE FROM bday_manual WHERE id=?1", [id]))?;
    Ok(())
}

fn batch_status(s: &Session, day: &str) -> Option<String> {
    s.db.with_conn(|c| {
        c.query_row(
            "SELECT status FROM crm_bday_batch WHERE day=?1",
            [day],
            |r| r.get::<_, String>(0),
        )
        .optional()
    })
    .ok()
    .flatten()
}

fn set_status(s: &Session, day: &str, status: &str) {
    let _ = s.db.with_conn(|c| {
        c.execute(
            "UPDATE crm_bday_batch SET status=?2, decided_at=?3 WHERE day=?1",
            params![day, status, crate::util::now_ms()],
        )
    });
}

fn day_label(day: NaiveDate, now: i64) -> String {
    let today = local(now).date();
    let rel = match (day - today).num_days() {
        0 => "Hôm nay".to_string(),
        1 => "Ngày mai".to_string(),
        2 => "Ngày kia".to_string(),
        _ => String::new(),
    };
    if rel.is_empty() {
        day.format("%d/%m/%Y").to_string()
    } else {
        format!("{} ({})", rel, day.format("%d/%m/%Y"))
    }
}

/// Build the reminder batch for `day` (idempotent).
pub fn create_batch(s: &Session, day: NaiveDate, now: i64, cfg: &Value) -> Result<()> {
    let key = day.format("%Y-%m-%d").to_string();
    if let Some(st) = batch_status(s, &key) {
        let mode = cfg["mode"].as_str().unwrap_or("approve");
        let refresh = match st.as_str() {
            "pending" => mode != "approve",
            "manual" => mode != "manual",
            "approved" => {
                mode == "manual"
                    || (mode == "approve"
                        && s.db.with_conn(|c| {
                            c.query_row(
                                "SELECT decided_at IS NULL FROM crm_bday_batch WHERE day=?1",
                                [&key],
                                |r| r.get::<_, bool>(0),
                            )
                        })?)
            }
            "empty" => !people_on(s, day)?.is_empty(),
            _ => false,
        };
        if !refresh {
            return Ok(());
        }
    }
    let people = people_on(s, day)?;
    let mode = cfg["mode"].as_str().unwrap_or("approve");
    let status = if people.is_empty() {
        "empty"
    } else if mode == "auto" {
        "approved"
    } else if mode == "manual" {
        "manual"
    } else {
        "pending"
    };
    s.db.with_db(|c| {
        let tx = c.unchecked_transaction()?;
        tx.execute("DELETE FROM crm_bday_items WHERE day=?1", [&key])?;
        tx.execute("DELETE FROM crm_bday_batch WHERE day=?1", [&key])?;
        tx.execute("INSERT OR IGNORE INTO crm_bday_batch(day,status,created) VALUES(?1,?2,?3)", params![key, status, now])?;
        for p in &people {
            let conv = p["conv"].as_str();
            let reason = if conv.is_none() { "Chưa khớp Zalo — vẫn chúc trong nhóm theo tên" } else { "" };
            tx.execute(
                "INSERT OR IGNORE INTO crm_bday_items(day,key,person_id,conv,name,include,reason) VALUES(?1,?2,?3,?4,?5,?6,?7)",
                params![key, p["key"].as_str().unwrap_or(""), p["personId"].as_str(), conv, p["name"].as_str().unwrap_or(""), 1i64, reason],
            )?;
        }
        tx.commit()?;
        Ok(())
    })?;
    if people.is_empty() {
        return Ok(());
    }
    let names: Vec<String> = people
        .iter()
        .map(|p| p["name"].as_str().unwrap_or("").to_string())
        .collect();
    let time = cfg["time"].as_str().unwrap_or("");
    let tail = match mode {
        "auto" => format!("Giờ tự gửi: {}.", time),
        "manual" => "Chỉ nhắc. Mở Công cụ › Sinh nhật để gửi tay.".to_owned(),
        _ => format!("Cần duyệt trước khi gửi lúc {}.", time),
    };
    report::send_kind(
        s,
        &format!(
            "🎂 {} có {} người sinh nhật: {}. {}",
            day_label(day, now),
            people.len(),
            report::names(&names),
            tail
        ),
        "birthday",
    );
    Ok(())
}

/// Schedule approved birthdays through the end of the local day.
pub fn tick(s: &std::sync::Arc<Session>, now: i64) {
    let Some(_guard) = s.birthday_lock.try_lock() else {
        return;
    };
    if let Err(e) = reconcile(s, now) {
        record(
            s,
            &format!(
                "Lỗi kiểm tra tin sinh nhật: {}",
                crate::util::safe_err(&e.to_string())
            ),
        );
    }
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
        let last_check: i64 =
            s.db.kv_get("bday_notice_check")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
        if hour >= 7
            && now - last_check > 1_800_000
            && s.db.kv_get("bday_notice_day").as_deref() != Some(key.as_str())
        {
            let _ = s.db.kv_set("bday_notice_check", &now.to_string());
            if let Ok(people) = people_on(s, today) {
                if !people.is_empty() {
                    let _ = s.db.kv_set("bday_notice_day", &key);
                    let names: Vec<String> = people
                        .iter()
                        .map(|p| p["name"].as_str().unwrap_or("").to_string())
                        .collect();
                    report::send_kind(
                        s,
                        &format!(
                            "🎂 Hôm nay sinh nhật: {}. Vào Công cụ › Sinh nhật để gửi chúc.",
                            report::names(&names)
                        ),
                        "birthday",
                    );
                }
            }
        }
        return;
    }
    let last: i64 =
        s.db.kv_get("bday_tick")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
    if now - last < 30_000 {
        return;
    }
    let _ = s.db.kv_set("bday_tick", &now.to_string());
    remind_tick(s, now, &cfg);
    let lead = cfg["leadHours"].as_i64().unwrap_or(24) * 3_600_000;
    let today = local(now).date();
    for add in 0..=3 {
        let day = today + CDuration::days(add);
        let at = send_at(&cfg, day);
        if now >= at - lead {
            if let Err(e) = create_batch(s, day, now, &cfg) {
                record(
                    s,
                    &format!(
                        "Lỗi lập lịch {}: {}",
                        day,
                        crate::util::safe_err(&e.to_string())
                    ),
                );
            }
        }
    }
    let yesterday = (today - CDuration::days(1)).to_string();
    if matches!(
        batch_status(s, &yesterday).as_deref(),
        Some("approved" | "pending")
    ) {
        set_status(s, &yesterday, "expired");
        report::send_kind(
            s,
            &format!(
                "Sinh nhật {} đã qua ngày. Chưa gửi, có thể duyệt gửi bù.",
                yesterday
            ),
            "birthday",
        );
    }
    let key = today.to_string();
    if now >= send_at(&cfg, today) && batch_status(s, &key).as_deref() == Some("approved") {
        if let Err(e) = dispatch(s, &key, &cfg) {
            record(
                s,
                &format!("Lỗi gửi {}: {}", key, crate::util::safe_err(&e.to_string())),
            );
        }
    }
}

// Delivery status is updated asynchronously by the persistent conversation outbox.
// Keep the original report destination even if the user changes the schedule.
fn reconcile(s: &std::sync::Arc<Session>, now: i64) -> Result<()> {
    let watches = s.db.with_db(|c| {
        let mut query = c.prepare("SELECT k,v FROM kv WHERE k GLOB 'bday_watch:*'")?;
        let rows = query.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    })?;
    for (key, raw) in watches {
        let w: Value = serde_json::from_str(&raw)?;
        let mut lines = Vec::new();
        let mut pending = false;
        for entry in w["items"].as_array().into_iter().flatten() {
            let id = entry["id"].as_str().unwrap_or("");
            let state = s.db.with_db(|c| {
                let sql = if entry["queued"] == true {
                    "SELECT CASE WHEN q.status=1 THEN m.status ELSE q.status END FROM crm_queue q LEFT JOIN messages m ON m.id=q.msg_id WHERE q.job_id='bday' AND q.run_key=?2 AND q.conv_id=?1"
                } else { "SELECT status FROM messages WHERE id=?1 AND ?2 IS NOT NULL" };
                Ok(c.query_row(sql,params![id,w["day"].as_str().unwrap_or("")],|r|r.get::<_,Option<i64>>(0)).optional()?.flatten())
            })?;
            let label = match state {
                Some(-1) => "Gửi lỗi",
                Some(v) if v > 0 => "Máy chủ đã nhận",
                _ => {
                    pending = true;
                    "Chưa có xác nhận"
                }
            };
            lines.push(format!(
                "{} · {}",
                entry["label"].as_str().unwrap_or(""),
                label
            ));
        }
        if pending && now - w["at"].as_i64().unwrap_or(now) < 900_000 {
            continue;
        }
        let text = format!(
            "Kết quả sinh nhật {}\n{}",
            w["day"].as_str().unwrap_or(""),
            lines.join("\n")
        );
        let to = w["to"].as_str().unwrap_or("");
        if !to.is_empty() {
            s.send_text(to, &text, None)?;
        }
        s.db.kv_del(&key)?;
        let result_key = format!("bday_result:{}", w["day"].as_str().unwrap_or(""));
        let initial = w["initial"].as_str().unwrap_or("");
        s.db.kv_set(&result_key, &format!("{}\n{}", initial, text))?;
        report::send_kind(s, &text, "birthday");
    }
    Ok(())
}

fn record(s: &Session, text: &str) {
    let _ = s.db.kv_set(
        &format!("bday_result:{}", local(crate::util::now_ms()).date()),
        text,
    );
    report::send_kind(s, text, "birthday");
}

pub fn send_now(s: &std::sync::Arc<Session>) -> Result<Value> {
    let _guard = s.birthday_lock.lock();
    let cfg = config(s);
    if cfg["groupText"].as_str().unwrap_or("").trim().is_empty()
        && s.db
            .with_db(|c| store::template(c, cfg["templateId"].as_str().unwrap_or("")))?
            .is_none()
    {
        return Err(anyhow!("Soạn lời chúc hoặc chọn mẫu trước khi gửi"));
    }
    let now = crate::util::now_ms();
    let day = local(now).date();
    if people_on(s, day)?.is_empty() {
        record(s, "Hôm nay không có sinh nhật trong danh sách.");
        return Err(anyhow!("Hôm nay không có sinh nhật"));
    }
    create_batch(s, day, now, &cfg)?;
    let n = dispatch(s, &day.to_string(), &cfg)?;
    Ok(json!({"count":n}))
}

fn dispatch(s: &std::sync::Arc<Session>, day: &str, cfg: &Value) -> Result<i64> {
    let date = NaiveDate::parse_from_str(day, "%Y-%m-%d")?;
    let private = cfg["sendPrivate"].as_bool().unwrap_or(true)
        || !cfg["groupConv"].as_str().unwrap_or("").starts_with("g_");
    let mut people = people_on(s, date)?;
    if private {
        let phones: std::collections::BTreeSet<_> = people
            .iter()
            .filter(|p| p["conv"].is_null())
            .map(|p| store::normalize_phone(p["phone"].as_str().unwrap_or("")))
            .filter(|ph| !ph.is_empty())
            .collect();
        if !phones.is_empty() {
            if let Ok(result) = s.remote_wait("phones", json!({"phones":phones})) {
                for hit in result.as_array().into_iter().flatten() {
                    let ph = store::normalize_phone(hit["phone"].as_str().unwrap_or(""));
                    let uid = hit["uid"].as_str().unwrap_or("");
                    if uid.is_empty() || !phones.contains(&ph) {
                        continue;
                    }
                    for p in people.iter_mut().filter(|p| {
                        p["conv"].is_null()
                            && store::normalize_phone(p["phone"].as_str().unwrap_or("")) == ph
                    }) {
                        p["conv"] = json!(format!("u_{}", uid));
                        p["uid"] = json!(uid);
                    }
                }
            }
        }
    }
    // Keep explicit exclusions when refreshing an approved list.
    let allow_new = cfg["mode"] == "auto"
        || matches!(batch_status(s, day).as_deref(), Some("manual" | "empty"));
    s.db.with_db(|c| {
        let tx = c.unchecked_transaction()?;
        for p in &people {
            let key = p["key"].as_str().unwrap_or("");
            if allow_new {
                tx.execute("INSERT OR IGNORE INTO crm_bday_items(day,key,person_id,conv,name,include,reason) VALUES(?1,?2,?3,?4,?5,1,'')",params![day,key,p["personId"].as_str(),p["conv"].as_str(),p["name"].as_str()])?;
            }
            tx.execute("UPDATE crm_bday_items SET conv=?3,name=?4 WHERE day=?1 AND key=?2",params![day,key,p["conv"].as_str(),p["name"].as_str()])?;
        }
        tx.commit()?;
        Ok(())
    })?;
    let n = enqueue(s, day, cfg, &people)?;
    set_status(s, day, "queued");
    Ok(n)
}

/// Send the composed greeting (images + rich text) to one conversation.
/// `tag_uid` Some = group post tagging that person; None = private message.
fn send_greeting_card(
    s: &std::sync::Arc<Session>,
    conv: &str,
    name: &str,
    tag_uid: Option<&str>,
    cfg: &Value,
    card: Option<Vec<u8>>,
    image_key: &str,
) -> Result<String> {
    let tid = cfg["templateId"].as_str().unwrap_or("");
    let custom = cfg["groupText"].as_str().unwrap_or("").trim().to_string();
    if conv.starts_with("u_") {
        s.db.ensure_conversation(conv, name, 0)?;
    }
    let mut spans = cfg["groupFmt"].clone();
    let mut images = cfg["groupImages"].as_array().cloned().unwrap_or_default();
    let body_tpl = if !custom.is_empty() {
        custom
    } else {
        let tpl =
            s.db.with_db(|c| store::template(c, tid))?
                .ok_or_else(|| anyhow!("Chưa chọn mẫu"))?;
        for item in tpl["attach"].as_array().into_iter().flatten() {
            if item["kind"] == "fmt" {
                spans = item["spans"].clone();
            } else if item["kind"] == "image" {
                images.push(item.clone());
            }
        }
        tpl["body"]
            .as_str()
            .filter(|t| !t.trim().is_empty())
            .ok_or_else(|| anyhow!("Mẫu thiếu nội dung"))?
            .to_owned()
    };
    if s.db.kv_get(image_key).is_none() {
        let mut items = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut add = |bytes: Vec<u8>| -> Result<()> {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            bytes.hash(&mut h);
            if seen.insert(h.finish()) {
                let st = crate::media::store_image_q(&s.db, conv, &bytes, true)?;
                items.push(json!({"id":st.id,"w":st.width,"h":st.height,"size":st.size}));
            }
            Ok(())
        };
        if let Some(bytes) = card {
            add(bytes)?;
        } else {
            for image in images {
                let path = image["path"]
                    .as_str()
                    .ok_or_else(|| anyhow!("Thiếu đường dẫn ảnh"))?;
                add(std::fs::read(path).map_err(|_| anyhow!("Không đọc được ảnh đã chọn"))?)?;
            }
        }
        if !items.is_empty() {
            let msg = s.send(
                conv,
                crate::protocol::kind::IMAGE,
                String::new(),
                Value::Null,
                None,
                json!({"items": items}),
                None,
                None,
            )?;
            s.db.kv_set(image_key, msg["id"].as_str().unwrap_or("1"))?;
        }
    }
    let spans_in: Vec<crate::text::format::Span> =
        serde_json::from_value(spans).unwrap_or_default();
    let (mut text, mut spans) = super::render_rich(
        &body_tpl,
        &spans_in,
        name,
        cfg["birthday"].as_str().unwrap_or(""),
        crate::util::now_ms(),
    );
    let mut fmt_arr: Vec<Value> = Vec::new();
    if let Some(uid) = tag_uid {
        let tag = format!("@{}", name);
        let (tag_start, tag_len) = if let Some(pos) = text.find("{tag}") {
            let start16 = text[..pos].encode_utf16().count();
            let delta = tag.encode_utf16().count() as isize - 5;
            for sp in spans.iter_mut() {
                if sp.s >= start16 + 5 {
                    sp.s = (sp.s as isize + delta) as usize;
                }
                if sp.e >= start16 + 5 {
                    sp.e = (sp.e as isize + delta) as usize;
                }
            }
            text = text.replace("{tag}", &tag);
            (start16, tag.encode_utf16().count())
        } else {
            let shift = tag.encode_utf16().count() + 1;
            for sp in spans.iter_mut() {
                sp.s += shift;
                sp.e += shift;
            }
            text = format!("{} {}", tag, text);
            (0, tag.encode_utf16().count())
        };
        fmt_arr.push(json!({"s": tag_start, "e": tag_start + tag_len, "t": "mention", "v": uid}));
    } else {
        // Private: {tag} becomes the person's name, no mention.
        if let Some(pos) = text.find("{tag}") {
            let start16 = text[..pos].encode_utf16().count();
            let delta = name.encode_utf16().count() as isize - 5;
            for sp in spans.iter_mut() {
                if sp.s >= start16 + 5 {
                    sp.s = (sp.s as isize + delta) as usize;
                }
                if sp.e >= start16 + 5 {
                    sp.e = (sp.e as isize + delta) as usize;
                }
            }
            text = text.replace("{tag}", name);
        }
    }
    for sp in &spans {
        fmt_arr.push(json!({"s": sp.s, "e": sp.e, "t": sp.t, "v": sp.v}));
    }
    let msg = s.send_rich(conv, &text, Value::Array(fmt_arr), None)?;
    Ok(msg["id"].as_str().unwrap_or("1").to_owned())
}

fn enqueue(s: &std::sync::Arc<Session>, day: &str, cfg: &Value, people: &[Value]) -> Result<i64> {
    let group = cfg["groupConv"].as_str().unwrap_or("").to_string();
    let report_conv = cfg["reportConv"].as_str().unwrap_or("").to_string();
    let items: Vec<(String, Option<String>, String)> = s.db.with_db(|c| {
        let mut st =
            c.prepare("SELECT key, conv, name FROM crm_bday_items WHERE day=?1 AND include=1")?;
        let v = st
            .query_map([day], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .filter_map(|r| r.ok())
            .collect();
        Ok(v)
    })?;
    let mut n = 0;
    let mut done: Vec<String> = Vec::new();
    let mut skipped: Vec<String> = Vec::new();
    let mut watch = Vec::new();
    for (key, conv_opt, name) in items {
        let Some(person) = people
            .iter()
            .find(|p| p["key"].as_str() == Some(key.as_str()))
        else {
            continue;
        };
        let mut content = cfg.clone();
        content["birthday"] = person["birthday"].clone();
        let conv = conv_opt.clone().unwrap_or_default();
        if !conv.is_empty() && s.db.with_conn(|c| store::birthday_sent(c, &conv, day)) {
            continue;
        }
        let identity = if conv.is_empty() { &key } else { &conv };
        let uid = conv.strip_prefix("u_").unwrap_or("");
        let mut targets = Vec::new();
        if group.starts_with("g_") {
            let member = !uid.is_empty()
                && s.db
                    .conv_members(&group)
                    .iter()
                    .any(|m| m["id"].as_str() == Some(uid));
            targets.push((group.as_str(), member.then_some(uid), "nhóm"));
        }
        if cfg["sendPrivate"].as_bool().unwrap_or(true) || targets.is_empty() {
            if conv.is_empty() {
                skipped.push(format!("{} riêng (chưa tìm được Zalo theo SĐT)", name));
            } else {
                targets.push((conv.as_str(), None, "riêng"));
            }
        }
        let mut sent = false;
        let mut card = None;
        let mut fetched = false;
        for (dest, tag, label) in targets {
            let marker = format!("bday_ok:{}:{}:{}", day, identity, dest);
            let stable = format!("bday_key:{}:{}:{}", day, key, dest);
            if let Some(id) = s.db.kv_get(&marker).or_else(|| s.db.kv_get(&stable)) {
                if s.db.message(&id)?.is_some_and(|msg| msg["status"] == -1) {
                    match s.resend(&id) {
                        Ok(()) => {
                            watch.push(json!({"id":id,"label":format!("{} ({})",name,label)}));
                            done.push(format!("{} (gửi lại {})", name, label));
                            sent = true;
                        }
                        Err(_) => skipped.push(format!("{} (không gửi lại được)", name)),
                    }
                }
                continue;
            }
            if !fetched && !cfg["driveLink"].as_str().unwrap_or("").is_empty() {
                fetched = true;
                if let Some(f) =
                    super::drive::find_card(s, &name, day[8..10].parse()?, day[5..7].parse()?)
                {
                    match super::drive::download(f["id"].as_str().unwrap_or("")) {
                        Ok(bytes) => card = Some(bytes),
                        Err(_) => skipped.push(format!("{} (lỗi tải thiệp Drive)", name)),
                    }
                }
            }
            if !group.starts_with("g_")
                && cfg["groupText"].as_str().unwrap_or("").trim().is_empty()
                && card.is_none()
                && cfg["groupImages"].as_array().map_or(true, Vec::is_empty)
            {
                let tid = cfg["templateId"].as_str().unwrap_or("");
                if s.db.with_db(|c| store::template(c, tid))?.is_none() {
                    skipped.push(format!("{} (chưa chọn mẫu)", name));
                    continue;
                }
                let target = Target {
                    conv: conv.clone(),
                    person: person["personId"].as_str().map(String::from),
                    name: name.clone(),
                };
                if super::push(s, JOB, day, &target, "birthday", Some(tid), day)? {
                    watch.push(json!({"id":conv,"label":format!("{} (riêng)",name),"queued":true}));
                    done.push(format!("{} (riêng)", name));
                    sent = true;
                }
                continue;
            }
            match send_greeting_card(
                s,
                dest,
                &name,
                tag,
                &content,
                card.clone(),
                &format!("{}:img", stable),
            ) {
                Ok(id) => {
                    s.db.kv_set(&marker, &id)?;
                    s.db.kv_set(&stable, &id)?;
                    watch.push(json!({"id":id,"label":format!("{} ({})",name,label)}));
                    if let Some(image) = s.db.kv_get(&format!("{}:img", stable)) {
                        watch.push(json!({"id":image,"label":format!("{} (ảnh {})",name,label)}));
                    }
                    done.push(format!("{} ({})", name, label));
                    sent = true;
                }
                Err(e) => skipped.push(format!(
                    "{} {} ({})",
                    name,
                    label,
                    crate::util::safe_err(&e.to_string())
                )),
            }
        }
        if sent {
            n += 1;
        }
    }
    // Báo cáo luôn gửi sau lượt chúc (kể cả trùng/bỏ qua).

    {
        let time = cfg["time"].as_str().unwrap_or("");
        let custom = cfg["reportText"].as_str().unwrap_or("").trim().to_string();
        let text = if !custom.is_empty() {
            custom
                .replace("{ngay}", day)
                .replace("{gio}", time)
                .replace("{danh_sach}", &done.join(", "))
                .replace("{chua_gui}", &skipped.join(", "))
                .replace("{so_luong}", &done.len().to_string())
        } else {
            let mut lines = vec![format!("🎂 Báo cáo chúc sinh nhật {} ({}):", day, time)];
            if !done.is_empty() {
                lines.push(format!("Đã xếp gửi: {}", done.join(", ")));
            }
            if !skipped.is_empty() {
                lines.push(format!("⚠️ Chưa gửi: {}", skipped.join(", ")));
            }
            if done.is_empty() && skipped.is_empty() {
                lines.push("ℹ️ Không có lượt chúc mới (đã chúc trước đó hôm nay).".into());
            }
            lines.join("\n")
        };
        let mut result = text;
        if !custom.is_empty() && !skipped.is_empty() && !custom.contains("{chua_gui}") {
            result.push_str(&format!("\nChưa gửi: {}", skipped.join(", ")));
        }
        if !report_conv.is_empty() && s.send_text(&report_conv, &result, None).is_err() {
            result.push_str("\nKhông gửi được báo cáo đến nơi đã chọn.");
        }
        if !watch.is_empty() {
            let tracking = json!({"day":day,"items":watch,"at":crate::util::now_ms(),"to":report_conv,"initial":result});
            s.db.kv_set(
                &crate::crypto::random_id("bday_watch:"),
                &tracking.to_string(),
            )?;
        }
        record(s, &result);
    }
    Ok(n)
}

/// Pending/recent batches with their items, newest first.
pub fn batches(s: &Session) -> Result<Vec<Value>> {
    let cfg = config(s);
    let today = local(crate::util::now_ms())
        .date()
        .format("%Y-%m-%d")
        .to_string();
    let last_result =
        s.db.kv_get(&format!("bday_result:{}", today))
            .unwrap_or_default();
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
                "result": if day == today { last_result.as_str() } else { "" }, "sendAt": send_at(&cfg, d), "items": items}));
        }
        Ok(out)
    })
}

/// Owner approves a batch; `include` lists the item keys to send to.
pub fn approve(s: &std::sync::Arc<Session>, day: &str, include: Option<&[String]>) -> Result<()> {
    let _guard = s.birthday_lock.lock();
    let cfg = config(s);
    if cfg["groupText"].as_str().unwrap_or("").trim().is_empty()
        && s.db
            .with_db(|c| store::template(c, cfg["templateId"].as_str().unwrap_or("")))?
            .is_none()
    {
        return Err(anyhow!("Soạn câu chúc hoặc chọn mẫu tin trước"));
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
        set_status(s, day, "approved");
        let n = dispatch(s, day, &cfg)?;
        report::send_kind(
            s,
            &format!(
                "✅ Đã duyệt sinh nhật {} — đang gửi {} lời chúc.",
                d.format("%d/%m/%Y"),
                n
            ),
            "birthday",
        );
    } else {
        set_status(s, day, "approved");
        let n: i64 = s.db.with_conn(|c| {
            c.query_row(
                "SELECT COUNT(*) FROM crm_bday_items WHERE day=?1 AND include=1",
                [day],
                |r| r.get(0),
            )
        })?;
        report::send_kind(
            s,
            &format!(
                "✅ Đã duyệt: sẽ gửi {} lời chúc lúc {}.",
                n,
                local(at).format("%H:%M %d/%m/%Y")
            ),
            "birthday",
        );
    }
    Ok(())
}

pub fn cancel(s: &Session, day: &str) -> Result<()> {
    let _guard = s.birthday_lock.lock();
    set_status(s, day, "cancelled");
    s.db.with_conn(|c| c.execute("UPDATE crm_queue SET status=2, error='Đã huỷ' WHERE status=0 AND kind='birthday' AND day=?1", [day]))?;
    report::send_kind(
        s,
        &format!("🚫 Đã huỷ gửi chúc sinh nhật ngày {}.", day),
        "birthday",
    );
    Ok(())
}

/// Manual "Gửi chúc" for one person (roster key or uid), today.
pub fn send_one(s: &Session, key: &str, template_id: Option<&str>) -> Result<()> {
    let _guard = s.birthday_lock.lock();
    let cfg = config(s);
    let tid = template_id
        .filter(|t| !t.is_empty())
        .map(String::from)
        .unwrap_or_else(|| cfg["templateId"].as_str().unwrap_or("").to_string());
    if s.db.with_db(|c| store::template(c, &tid))?.is_none() {
        return Err(anyhow!("Chưa chọn mẫu tin chúc mừng sinh nhật"));
    }
    let p =
        s.db.with_db(store::recipients)?
            .into_iter()
            .find(|c| c["key"].as_str() == Some(key) || c["uid"].as_str() == Some(key))
            .ok_or_else(|| anyhow!("Không tìm thấy người này"))?;
    let conv = p["conv"]
        .as_str()
        .ok_or_else(|| anyhow!("Người này chưa khớp tài khoản Zalo"))?
        .to_string();
    let now = crate::util::now_ms();
    let day = local(now).format("%Y-%m-%d").to_string();
    if s.db
        .kv_get(&format!("bday_ok:{}:{}:{}", day, conv, conv))
        .is_some()
        || s.db.with_conn(|c| store::birthday_sent(c, &conv, &day))
    {
        return Err(anyhow!("Hôm nay đã gửi chúc người này rồi"));
    }
    let pending: bool = s.db.with_db(|c| {
        Ok(c.query_row(
            "SELECT 1 FROM crm_queue WHERE kind='birthday' AND status=0 AND conv_id=?1 AND day=?2",
            params![conv, day],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
    })?;
    if pending {
        return Err(anyhow!("Đang chờ gửi cho người này"));
    }
    let t = Target {
        conv,
        person: p["personId"].as_str().map(String::from),
        name: p["name"].as_str().unwrap_or("").to_string(),
    };
    super::push(
        s,
        JOB,
        &format!("manual-{}", now),
        &t,
        "birthday",
        Some(&tid),
        &day,
    )?;
    Ok(())
}

/// Parse "7d,3d,1d,12h,3h" into millisecond offsets before the birthday send time.
fn parse_offsets(raw: &str) -> Vec<(String, i64)> {
    raw.split(',')
        .filter_map(|p| {
            let p = p.trim().to_lowercase();
            if p.is_empty() {
                return None;
            }
            if !p.is_ascii() {
                return None;
            }
            let (num, unit) = p.split_at(p.len() - 1);
            let n: i64 = num.trim().parse().ok()?;
            if !(1..=44640).contains(&n) {
                return None;
            }
            let ms = match unit {
                "d" => n * 86_400_000,
                "h" => n * 3_600_000,
                "m" => n * 60_000,
                _ => return None,
            };
            (ms <= 31 * 86_400_000i64).then_some((p, ms))
        })
        .collect()
}

/// Remind a chosen group/person before birthdays, at each configured offset (repeatable).
fn remind_tick(s: &std::sync::Arc<Session>, now: i64, cfg: &Value) {
    let conv = cfg["remindConv"].as_str().unwrap_or("");
    if conv.is_empty() {
        return;
    }
    let offsets = parse_offsets(cfg["remindOffsets"].as_str().unwrap_or("1d"));
    if offsets.is_empty() {
        return;
    }
    let today = local(now).date();
    for add in 0..=31i64 {
        let day = today + CDuration::days(add);
        let at = send_at(cfg, day);
        for (label, off) in &offsets {
            let due = at - off;
            if now < due || now >= at || now > due + super::LATE_GRACE_MS {
                continue;
            }
            let key = format!("bday_remind_{}_{}", day.format("%Y-%m-%d"), label);
            if s.db.kv_get(&key).is_some() {
                continue;
            }
            let people = match people_on(s, day) {
                Ok(p) if !p.is_empty() => p,
                _ => continue,
            };
            let names: Vec<String> = people
                .iter()
                .map(|p| p["name"].as_str().unwrap_or("").to_string())
                .collect();
            let when = if *off >= 86_400_000 {
                format!("{} ngày nữa", off / 86_400_000)
            } else if *off >= 3_600_000 {
                format!("{} giờ nữa", off / 3_600_000)
            } else {
                format!("{} phút nữa", off / 60_000)
            };
            let custom = cfg["remindText"].as_str().unwrap_or("").trim().to_string();
            let text = if !custom.is_empty() {
                custom
                    .replace("{danh_sach}", &names.join(", "))
                    .replace("{ngay}", &day.format("%d/%m/%Y").to_string())
                    .replace("{con_lai}", &when)
                    .replace("{so_luong}", &names.len().to_string())
                    .replace("{gio}", cfg["time"].as_str().unwrap_or(""))
            } else {
                format!(
                    "🔔 Nhắc sinh nhật: {} ({}) có {} người: {}. Giờ hẹn: {}.",
                    day.format("%d/%m/%Y"),
                    when,
                    names.len(),
                    names.join(", "),
                    cfg["time"].as_str().unwrap_or("")
                )
            };
            match s.send_text(conv, &text, None) {
                Ok(_) => {
                    let _ = s.db.kv_set(&key, &now.to_string());
                }
                Err(e) => record(
                    s,
                    &format!(
                        "Lỗi nhắc sinh nhật: {}",
                        crate::util::safe_err(&e.to_string())
                    ),
                ),
            }
        }
    }
}

/// Everyone with a birthday in the next `days` days — the one-time setup preview.
pub fn upcoming(s: &Session, days: i64) -> Result<Value> {
    let today = local(crate::util::now_ms()).date();
    let mut out = Vec::new();
    for add in 0..days {
        let day = today + CDuration::days(add);
        if let Ok(people) = people_on(s, day) {
            for p in people {
                out.push(json!({"day": day.format("%d/%m/%Y").to_string(), "inDays": add, "name": p["name"]}));
            }
        }
    }
    Ok(json!(out))
}

/// Nhập Excel/CSV sinh nhật: cột Tên | Ngày sinh | SĐT (tiêu đề tự nhận, không có tiêu đề thì theo thứ tự).
pub fn manual_import_file(s: &Session, bytes: &[u8], name: &str, group: &str) -> Result<Value> {
    let sheets = super::people::read_rows(bytes, name)?;
    let mut rows = Vec::new();
    for (_, sheet) in sheets {
        for r in sheet {
            let cells: Vec<String> = r.iter().map(|c| c.trim().to_string()).collect();
            if cells.iter().all(|c| c.is_empty()) {
                continue;
            }
            let joined = crate::text::normalize::fold(&cells.join(" "));
            if joined.contains("ngay sinh") || joined.contains("ho ten") {
                continue;
            }
            // find birthday cell
            let bpos = cells.iter().position(|c| {
                super::people::normalize_birthday(c)
                    .map(|b| !b.is_empty())
                    .unwrap_or(false)
                    && c.chars().any(|ch| ch == '/' || ch == '-')
            });
            let Some(bpos) = bpos else { continue };
            let bday = super::people::normalize_birthday(&cells[bpos]).unwrap_or_default();
            let pname = cells
                .iter()
                .enumerate()
                .find(|(i, c)| {
                    *i != bpos && !c.is_empty() && c.chars().any(|ch| ch.is_alphabetic())
                })
                .map(|(_, c)| c.clone())
                .unwrap_or_default();
            let phone = cells
                .iter()
                .find(|c| {
                    c.chars().filter(|ch| ch.is_ascii_digit()).count() >= 9 && !c.contains('/')
                })
                .cloned()
                .unwrap_or_default();
            if !pname.is_empty() {
                rows.push(json!({"name": pname, "birthday": bday, "phone": phone}));
            }
        }
    }
    if rows.is_empty() {
        return Err(anyhow!("Không thấy dòng nào có Tên + Ngày sinh trong file"));
    }
    manual_save_many(s, &json!({"rows": rows, "groupConv": group}))
}

/// Quét lại: khớp tên với thành viên mọi nhóm + danh bạ (tên Zalo hay có tiền tố CLB...).
pub fn manual_rematch(s: &Session) -> Result<Value> {
    ensure_manual(s);
    let mut pool: Vec<(String, String)> = Vec::new(); // (uid, folded name)
    let convs: Vec<String> =
        s.db.with_conn(|c| {
            let mut st = c.prepare("SELECT id FROM conversations WHERE id LIKE 'g_%'")?;
            let v = st
                .query_map([], |r| r.get::<_, String>(0))?
                .filter_map(|r| r.ok())
                .collect();
            Ok::<_, anyhow::Error>(v)
        })
        .unwrap_or_default();
    // Tải thành viên thật từ server cho nhóm chúc + mọi nhóm (chưa kết bạn vẫn có trong nhóm).
    let cfg = config(s);
    let mut fetch: Vec<String> = Vec::new();
    if cfg["groupConv"].as_str().unwrap_or("").starts_with("g_") {
        fetch.push(cfg["groupConv"].as_str().unwrap().into());
    }
    for g in &convs {
        if !fetch.contains(g) {
            fetch.push(g.clone());
        }
    }
    for g in fetch.iter().take(40) {
        if let Ok(r) = s.remote_wait("group_members", json!({"gid": g})) {
            if let Some(mems) = r["members"].as_array() {
                for m in mems {
                    let n = m["name"].as_str().unwrap_or("");
                    if !n.is_empty() {
                        pool.push((
                            m["id"].as_str().unwrap_or("").into(),
                            crate::text::normalize::fold(n),
                        ));
                    }
                }
            }
        }
    }
    for g in &convs {
        for m in s.db.conv_members(g) {
            let n = m["name"].as_str().unwrap_or("");
            if !n.is_empty() {
                pool.push((
                    m["id"].as_str().unwrap_or("").into(),
                    crate::text::normalize::fold(n),
                ));
            }
        }
    }
    let contacts: Vec<(String, String)> =
        s.db.with_conn(|c| {
            let mut st = c.prepare("SELECT id,name FROM contacts WHERE name<>''")?;
            let v = st
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
                .filter_map(|r| r.ok())
                .collect();
            Ok::<_, anyhow::Error>(v)
        })
        .unwrap_or_default();
    for (id, n) in contacts {
        pool.push((id, crate::text::normalize::fold(&n)));
    }
    pool.sort();
    pool.dedup();
    let mut matched = 0;
    for m in manual_list(s)? {
        if !m["uid"].as_str().unwrap_or("").is_empty() {
            matched += 1;
            continue;
        }
        let fold = crate::text::normalize::fold(m["name"].as_str().unwrap_or(""));
        if !m["phone"].as_str().unwrap_or("").trim().is_empty() {
            continue;
        }
        let tokens: Vec<&str> = fold.split_whitespace().collect();
        let mut matches = pool.iter().filter(|(uid, n)| {
            !uid.is_empty()
                && (*n == fold
                    || (tokens.len() >= 2
                        && tokens
                            .iter()
                            .all(|tk| n.split(|c: char| !c.is_alphanumeric()).any(|w| w == *tk))))
        });
        let hit = matches.next();
        if matches.any(|m| Some(&m.0) != hit.map(|h| &h.0)) {
            continue;
        }
        if let Some((uid, _)) = hit {
            if !uid.is_empty() {
                let _ = s.db.with_conn(|c| {
                    c.execute(
                        "UPDATE bday_manual SET uid=?2 WHERE id=?1",
                        params![m["id"].as_str().unwrap_or(""), uid],
                    )
                });
                matched += 1;
            }
        }
    }
    // Chưa khớp tên mà có SĐT: tra Zalo theo số để chúc riêng + tag.
    let phones: Vec<String> = manual_list(s)?
        .iter()
        .filter(|m| m["uid"].as_str().unwrap_or("").is_empty())
        .filter_map(|m| {
            let p = m["phone"].as_str().unwrap_or("").trim().to_string();
            if p.is_empty() {
                None
            } else {
                Some(p)
            }
        })
        .collect();
    if !phones.is_empty() {
        if let Ok(r) = s.remote_wait("phones", json!({"phones": phones})) {
            if let Some(arr) = r.as_array() {
                for hit in arr {
                    let (ph, uid) = (
                        hit["phone"].as_str().unwrap_or(""),
                        hit["uid"].as_str().unwrap_or(""),
                    );
                    if !uid.is_empty() {
                        let n = s.db.with_conn(|c| c.execute(
                            "UPDATE bday_manual SET uid=?2 WHERE phone=?1 AND (uid='' OR uid IS NULL)", params![ph, uid])).unwrap_or(0);
                        matched += n;
                    }
                }
            }
        }
    }
    Ok(json!({"matched": matched, "total": manual_list(s)?.len()}))
}

/// Sửa 1 người trong lịch sinh nhật (tên/ngày-tháng/SĐT).
pub fn manual_update(s: &Session, a: &Value) -> Result<()> {
    ensure_manual(s);
    let id = a["id"].as_str().unwrap_or("");
    let name = a["name"].as_str().unwrap_or("").trim();
    if name.is_empty() {
        return Err(anyhow!("Nhập tên"));
    }
    let (d, m, _) = super::parse_birthday(a["birthday"].as_str().unwrap_or(""))
        .ok_or_else(|| anyhow!("Ngày sinh dạng dd/mm"))?;
    s.db.with_conn(|c| c.execute(
        "UPDATE bday_manual SET name=?2, birthday=?3, phone=?4, uid=CASE WHEN ?5<>'' THEN ?5 WHEN phone<>?4 THEN '' ELSE uid END WHERE id=?1",
        params![id, name, format!("{:02}/{:02}", d, m), store::normalize_phone(a["phone"].as_str().unwrap_or("")), a["uid"].as_str().unwrap_or("")]))?;
    let _ = manual_rematch(s);
    Ok(())
}

#[cfg(test)]
mod regression {
    use super::*;

    #[test]
    fn offsets_reject_bad_units_and_overflow() {
        assert_eq!(parse_offsets("1d,3h,30m").len(), 3);
        assert!(parse_offsets("0m,2đ,-3h,99999999999999999d,32d").is_empty());
    }

    #[test]
    fn demo_birthday_dispatch() {
        use crate::api::{call, init};
        let dir = std::env::temp_dir().join(crate::crypto::random_id("birthday_test_"));
        init(dir.to_str().unwrap(), &"11".repeat(32), "{}").unwrap();
        call("backend.set", &json!({"value":"demo"})).unwrap();
        let flow = call(
            "login.otp_request",
            &json!({"dbKey":"22".repeat(32),"phone":"0901234567"}),
        )
        .unwrap();
        let login = call(
            "login.otp_verify",
            &json!({"flow":flow["flow"],"phone":"0901234567","code":"123456"}),
        )
        .unwrap();
        let acc = &login["account"]["id"];
        std::thread::sleep(std::time::Duration::from_millis(1500));
        let group = "g_testbirthday";
        let session = crate::api::core()
            .unwrap()
            .session(acc.as_str().unwrap())
            .unwrap();
        session
            .db
            .ensure_conversation(group, "Nhóm thử", 1)
            .unwrap();
        let rows: Vec<_> = (0..100)
            .map(|i| json!({"title":format!("Việc {}",i),"date":"01/12/2030"}))
            .collect();
        crate::crm::calendar::save_many(&session, &json!({"rows":rows})).unwrap();
        assert_eq!(
            crate::crm::calendar::list(&session)
                .unwrap()
                .as_array()
                .unwrap()
                .len(),
            100
        );
        let now = crate::util::now_ms();
        let today = local(now).date();
        let name = "Sinh Nhật Ngoài Nhóm";
        call("crm.bday_manual_save",&json!({"acc":acc,"rows":[{"name":name,"birthday":today.format("%d/%m").to_string(),"uid":"987654321"}]})).unwrap();
        let upcoming = call("crm.birthdays", &json!({"acc":acc,"days":30})).unwrap();
        assert!(upcoming
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["name"] == name));
        let mut cfg = json!({"acc":acc,"enabled":false,"mode":"manual","time":"23:59","groupConv":group,"sendPrivate":false,"groupText":"Chúc {tag} {sinh_nhat}"});
        call("crm.bday_cfg_save", &cfg).unwrap();
        let send = || {
            call("crm.bday_now", &json!({"acc":acc})).unwrap()["count"]
                .as_i64()
                .unwrap()
        };
        assert!(send() > 0);
        assert_eq!(send(), 0);
        let page = call("msg.page", &json!({"acc":acc,"conv":group,"limit":100})).unwrap();
        let posts: Vec<_> = page
            .as_array()
            .unwrap()
            .iter()
            .filter(|m| m["body"].as_str().unwrap_or("").contains(name))
            .collect();
        assert_eq!(posts.len(), 1);
        assert!(posts[0]["body"]
            .as_str()
            .unwrap()
            .contains(&today.format("%d/%m").to_string()));
        cfg["sendPrivate"] = json!(true);
        call("crm.bday_cfg_save", &cfg).unwrap();
        assert!(send() > 0);
        assert_eq!(send(), 0);
        assert!(call(
            "conv.reminder",
            &json!({"acc":acc,"conv":group,"title":"Test","start":now-1000})
        )
        .is_err());
        assert!(call(
            "msg.location",
            &json!({"acc":acc,"conv":group,"lat":91,"lng":100})
        )
        .is_err());
        // Re-open the same demo day as an early manual batch, then switch to auto.
        set_status(&session, &today.to_string(), "manual");
        cfg["enabled"] = json!(true);
        cfg["mode"] = json!("auto");
        cfg["time"] = json!("00:00");
        call("crm.bday_cfg_save", &cfg).unwrap();
        tick(&session, now);
        assert_eq!(
            batch_status(&session, &today.to_string()).as_deref(),
            Some("queued")
        );
        let _guard = session.birthday_lock.lock();
        reconcile(&session, now + 1_000_000).unwrap();
        let reports = call("crm.report_log", &json!({"acc":acc})).unwrap();
        assert!(reports.as_array().unwrap().iter().any(|r| {
            let text = r["text"].as_str().unwrap_or("");
            text.contains(name) && text.contains("Kết quả sinh nhật")
        }));
    }
}
