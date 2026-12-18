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
    let has_own = !a["groupText"].as_str().unwrap_or("").trim().is_empty();
    if enabled && mode != "manual" && !has_own && s.db.with_db(|c| store::template(c, tid))?.is_none() {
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
    let mut out: Vec<Value> = s.db.with_db(store::recipients)?
        .into_iter()
        .filter(|c| !c["optOut"].as_bool().unwrap_or(false))
        .filter(|c| super::born_on(c["birthday"].as_str().unwrap_or(""), day))
        .collect();
    // Manual entries (typed / Excel): people in the group who are not friends.
    for m in manual_list(s).unwrap_or_default() {
        if !super::born_on(m["birthday"].as_str().unwrap_or(""), day) { continue; }
        let uid = m["uid"].as_str().unwrap_or("").to_string();
        if !uid.is_empty() && out.iter().any(|c| c["uid"].as_str() == Some(uid.as_str())) { continue; }
        out.push(json!({"key": format!("m_{}", m["id"].as_str().unwrap_or("")),
            "personId": null, "name": m["name"], "uid": if uid.is_empty() { Value::Null } else { json!(uid) },
            "conv": if uid.is_empty() { Value::Null } else { json!(format!("u_{}", uid)) },
            "birthday": m["birthday"], "optOut": false}));
    }
    Ok(out)
}

fn ensure_manual(s: &Session) {
    let _ = s.db.with_conn(|c| c.execute_batch(
        "CREATE TABLE IF NOT EXISTS bday_manual(id TEXT PRIMARY KEY, name TEXT, uid TEXT, birthday TEXT, phone TEXT)"));
}

pub fn manual_list(s: &Session) -> Result<Vec<Value>> {
    ensure_manual(s);
    // Bỏ năm khỏi dữ liệu cũ: chỉ giữ dd/mm.
    let _ = s.db.with_conn(|c| c.execute(
        "UPDATE bday_manual SET birthday=substr(birthday,1,5) WHERE length(birthday)>5", []));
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
    let members = if group.starts_with("g_") { s.db.conv_members(group) } else { vec![] };
    let mut added = 0; let mut matched = 0; let mut errors = Vec::new();
    for (i, row) in a["rows"].as_array().cloned().unwrap_or_default().iter().enumerate() {
        let name = row["name"].as_str().unwrap_or("").trim().to_string();
        let bday_raw = row["birthday"].as_str().unwrap_or("").trim().to_string();
        // Chỉ lấy ngày/tháng, bỏ năm.
        let bday = super::parse_birthday(&bday_raw).map(|(d, m, _)| format!("{:02}/{:02}", d, m)).unwrap_or(bday_raw);
        if name.is_empty() || super::parse_birthday(&bday).is_none() {
            errors.push(format!("Dòng {}: cần tên + ngày sinh dd/mm[/yyyy]", i + 1)); continue;
        }
        let mut uid = row["uid"].as_str().unwrap_or("").to_string();
        if uid.is_empty() {
            let fold = crate::text::normalize::fold(&name);
            if let Some(m) = members.iter().find(|m| crate::text::normalize::fold(m["name"].as_str().unwrap_or("")) == fold) {
                uid = m["id"].as_str().unwrap_or("").to_string();
            }
        }
        if !uid.is_empty() { matched += 1; }
        let id = if uid.is_empty() { format!("n{}", crate::text::normalize::fold(&name).replace(' ', "_")) } else { uid.clone() };
        let _ = s.db.with_conn(|c| c.execute(
            "INSERT INTO bday_manual(id,name,uid,birthday,phone) VALUES(?1,?2,?3,?4,?5) ON CONFLICT(id) DO UPDATE SET name=?2,uid=?3,birthday=?4,phone=?5",
            params![id, name, uid, bday, row["phone"].as_str().unwrap_or("")]));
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
        if (st != "empty" && st != "pending") || people_on(s, day)?.is_empty() {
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
pub fn tick(s: &std::sync::Arc<Session>, now: i64) {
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
    remind_tick(s, now, &cfg);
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


/// Send the composed greeting (images + rich text) to one conversation.
/// `tag_uid` Some = group post tagging that person; None = private message.
fn send_greeting(s: &std::sync::Arc<Session>, conv: &str, name: &str, tag_uid: Option<&str>, cfg: &Value) -> Result<()> {
    let tid = cfg["templateId"].as_str().unwrap_or("");
    let custom = cfg["groupText"].as_str().unwrap_or("").trim().to_string();
    let body_tpl = if !custom.is_empty() { custom } else {
        let tpl = s.db.with_db(|c| store::template(c, tid)).ok().flatten();
        tpl.as_ref().and_then(|x| x["body"].as_str()).unwrap_or("Chúc mừng sinh nhật {ten}!").to_string()
    };
    if let Some(imgs) = cfg["groupImages"].as_array() {
        let mut items = Vec::new();
        let mut seen: Vec<u64> = Vec::new();
        for im in imgs {
            if let Some(p) = im["path"].as_str() {
                if let Ok(bytes) = std::fs::read(p) {
                    // Bỏ ảnh trùng nội dung (cùng file thêm 2 lần).
                    use std::collections::hash_map::DefaultHasher;
                    use std::hash::{Hash, Hasher};
                    let mut h = DefaultHasher::new(); bytes.hash(&mut h);
                    let key = h.finish();
                    if seen.contains(&key) { continue; }
                    seen.push(key);
                    if let Ok(st) = crate::media::store_image_q(&s.db, conv, &bytes, true) {
                        items.push(json!({"id": st.id, "w": st.width, "h": st.height, "size": st.size}));
                    }
                }
            }
        }
        if !items.is_empty() {
            let _ = s.send(conv, crate::protocol::kind::IMAGE, String::new(), Value::Null, None, json!({"items": items}), None, None);
        }
    }
    let spans_in: Vec<crate::text::format::Span> = serde_json::from_value(cfg["groupFmt"].clone()).unwrap_or_default();
    let (mut text, mut spans) = super::render_rich(&body_tpl, &spans_in, name, "", crate::util::now_ms());
    let mut fmt_arr: Vec<Value> = Vec::new();
    if let Some(uid) = tag_uid {
        let tag = format!("@{}", name);
        let (tag_start, tag_len) = if let Some(pos) = text.find("{tag}") {
            let start16 = text[..pos].encode_utf16().count();
            let delta = tag.encode_utf16().count() as isize - 5;
            for sp in spans.iter_mut() {
                if sp.s >= start16 + 5 { sp.s = (sp.s as isize + delta) as usize; }
                if sp.e >= start16 + 5 { sp.e = (sp.e as isize + delta) as usize; }
            }
            text = text.replace("{tag}", &tag);
            (start16, tag.encode_utf16().count())
        } else {
            let shift = tag.encode_utf16().count() + 1;
            for sp in spans.iter_mut() { sp.s += shift; sp.e += shift; }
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
                if sp.s >= start16 + 5 { sp.s = (sp.s as isize + delta) as usize; }
                if sp.e >= start16 + 5 { sp.e = (sp.e as isize + delta) as usize; }
            }
            text = text.replace("{tag}", name);
        }
    }
    for sp in &spans { fmt_arr.push(json!({"s": sp.s, "e": sp.e, "t": sp.t, "v": sp.v})); }
    s.send_rich(conv, &text, Value::Array(fmt_arr), None)?;
    Ok(())
}

fn enqueue(s: &std::sync::Arc<Session>, day: &str, cfg: &Value) -> Result<i64> {
    let tid = cfg["templateId"].as_str().unwrap_or("").to_string();
    let group = cfg["groupConv"].as_str().unwrap_or("").to_string();
    let report_conv = cfg["reportConv"].as_str().unwrap_or("").to_string();
    let items: Vec<(Option<String>, Option<String>, String)> = s.db.with_db(|c| {
        let mut st = c.prepare("SELECT person_id, conv, name FROM crm_bday_items WHERE day=?1 AND include=1")?;
        let v = st.query_map([day], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.filter_map(|r| r.ok()).collect();
        Ok(v)
    })?;
    let mut n = 0;
    let mut done: Vec<String> = Vec::new();
    let mut skipped: Vec<String> = Vec::new();
    for (person, conv_opt, name) in items {
        let conv = conv_opt.clone().unwrap_or_default();
        if !conv.is_empty() && s.db.with_conn(|c| store::birthday_sent(c, &conv, day)) {
            continue;
        }
        // Chống gửi trùng: mỗi người 1 lượt chúc/ngày (hẹn giờ + Gửi ngay cùng chạy).
        let dedupe_key = format!("bday_sent:{}:{}", day, crate::text::normalize::fold(&name));
        if s.db.kv_get(&dedupe_key).is_some() { continue; }
        let _ = s.db.kv_set(&dedupe_key, "1");
        let mut sent_any = false;
        if group.starts_with("g_") {
            let uid = conv.strip_prefix("u_").unwrap_or("").to_string();
            let member = !uid.is_empty() && s.db.conv_members(&group).iter().any(|m| m["id"].as_str() == Some(uid.as_str()));
            if conv.is_empty() {
                // Chưa khớp Zalo: vẫn đăng chúc trong nhóm theo tên, không tag.
                match send_greeting(s, &group, &name, None, cfg) {
                    Ok(_) => { sent_any = true; }
                    Err(e) => skipped.push(format!("{} nhóm ({})", name, crate::util::safe_err(&e.to_string()))),
                }
            } else if !member {
                skipped.push(format!("{} (không có trong nhóm chúc)", name));
            } else {
                match send_greeting(s, &group, &name, Some(&uid), cfg) {
                    Ok(_) => { sent_any = true; }
                    Err(e) => skipped.push(format!("{} nhóm ({})", name, crate::util::safe_err(&e.to_string()))),
                }
            }
        }
        let want_private = !conv.is_empty() && (cfg["sendPrivate"].as_bool().unwrap_or(true) || !group.starts_with("g_"));
        if want_private {
            if cfg["groupText"].as_str().unwrap_or("").trim().is_empty() && !group.starts_with("g_") {
                let t = Target { conv: conv.clone(), person: person.clone(), name: name.clone() };
                if super::push(s, JOB, day, &t, "birthday", Some(&tid), day)? { sent_any = true; }
            } else {
                match send_greeting(s, &conv, &name, None, cfg) {
                    Ok(_) => { sent_any = true; }
                    Err(e) => skipped.push(format!("{} riêng ({})", name, crate::util::safe_err(&e.to_string()))),
                }
            }
        }
        if sent_any { n += 1; done.push(name); }
    }
    // Auto-report into the designated group after sending.
    if report_conv.starts_with("g_") && (!done.is_empty() || !skipped.is_empty()) {
        let time = cfg["time"].as_str().unwrap_or("");
        let custom = cfg["reportText"].as_str().unwrap_or("").trim().to_string();
        let text = if !custom.is_empty() {
            custom.replace("{ngay}", day).replace("{gio}", time)
                .replace("{danh_sach}", &done.join(", "))
                .replace("{chua_gui}", &skipped.join(", "))
                .replace("{so_luong}", &done.len().to_string())
        } else {
            let mut lines = vec![format!("🎂 Báo cáo chúc sinh nhật {} ({}):", day, time)];
            if !done.is_empty() { lines.push(format!("✅ Đã gửi chúc: {}", done.join(", "))); }
            if !skipped.is_empty() { lines.push(format!("⚠️ Chưa gửi: {}", skipped.join(", "))); }
            lines.join("\n")
        };
        let _ = s.send_text(&report_conv, &text, None);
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
pub fn approve(s: &std::sync::Arc<Session>, day: &str, include: Option<&[String]>) -> Result<()> {
    let cfg = config(s);
    if cfg["groupText"].as_str().unwrap_or("").trim().is_empty()
        && s.db.with_db(|c| store::template(c, cfg["templateId"].as_str().unwrap_or("")))?.is_none() {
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

/// Parse "7d,3d,1d,12h,3h" into millisecond offsets before the birthday send time.
fn parse_offsets(raw: &str) -> Vec<(String, i64)> {
    raw.split(',').filter_map(|p| {
        let p = p.trim().to_lowercase();
        if p.is_empty() { return None; }
        let (num, unit) = p.split_at(p.len() - 1);
        let n: i64 = num.trim().parse().ok()?;
        let ms = match unit { "d" => n * 86_400_000, "h" => n * 3_600_000, "m" => n * 60_000, _ => return None };
        Some((p, ms))
    }).collect()
}

/// Remind a chosen group/person before birthdays, at each configured offset (repeatable).
fn remind_tick(s: &std::sync::Arc<Session>, now: i64, cfg: &Value) {
    let conv = cfg["remindConv"].as_str().unwrap_or("");
    if conv.is_empty() { return; }
    let offsets = parse_offsets(cfg["remindOffsets"].as_str().unwrap_or("1d"));
    if offsets.is_empty() { return; }
    let today = local(now).date();
    for add in 0..=31i64 {
        let day = today + CDuration::days(add);
        let at = send_at(cfg, day);
        for (label, off) in &offsets {
            let due = at - off;
            if now < due || now > due + super::LATE_GRACE_MS { continue; }
            let key = format!("bday_remind_{}_{}", day.format("%Y-%m-%d"), label);
            if s.db.kv_get(&key).is_some() { continue; }
            let people = match people_on(s, day) { Ok(p) if !p.is_empty() => p, _ => continue };
            let _ = s.db.kv_set(&key, &now.to_string());
            let names: Vec<String> = people.iter().map(|p| p["name"].as_str().unwrap_or("").to_string()).collect();
            let when = if *off >= 86_400_000 { format!("{} ngày nữa", off / 86_400_000) }
                else if *off >= 3_600_000 { format!("{} giờ nữa", off / 3_600_000) }
                else { format!("{} phút nữa", off / 60_000) };
            let custom = cfg["remindText"].as_str().unwrap_or("").trim().to_string();
            let text = if !custom.is_empty() {
                custom.replace("{danh_sach}", &names.join(", ")).replace("{ngay}", &day.format("%d/%m/%Y").to_string())
                    .replace("{con_lai}", &when).replace("{so_luong}", &names.len().to_string())
                    .replace("{gio}", cfg["time"].as_str().unwrap_or(""))
            } else {
                format!("🔔 Nhắc sinh nhật: {} ({}) có {} người: {}. App sẽ tự chúc lúc {} ngày đó.",
                    day.format("%d/%m/%Y"), when, names.len(), names.join(", "), cfg["time"].as_str().unwrap_or(""))
            };
            let _ = s.send_text(conv, &text, None);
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
            if cells.iter().all(|c| c.is_empty()) { continue; }
            let joined = crate::text::normalize::fold(&cells.join(" "));
            if joined.contains("ngay sinh") || joined.contains("ho ten") { continue; }
            // find birthday cell
            let bpos = cells.iter().position(|c| super::people::normalize_birthday(c).map(|b| !b.is_empty()).unwrap_or(false)
                && c.chars().any(|ch| ch == '/' || ch == '-'));
            let Some(bpos) = bpos else { continue };
            let bday = super::people::normalize_birthday(&cells[bpos]).unwrap_or_default();
            let pname = cells.iter().enumerate().find(|(i, c)| *i != bpos && !c.is_empty()
                && c.chars().any(|ch| ch.is_alphabetic())).map(|(_, c)| c.clone()).unwrap_or_default();
            let phone = cells.iter().find(|c| c.chars().filter(|ch| ch.is_ascii_digit()).count() >= 9
                && !c.contains('/')).cloned().unwrap_or_default();
            if !pname.is_empty() { rows.push(json!({"name": pname, "birthday": bday, "phone": phone})); }
        }
    }
    if rows.is_empty() { return Err(anyhow!("Không thấy dòng nào có Tên + Ngày sinh trong file")); }
    manual_save_many(s, &json!({"rows": rows, "groupConv": group}))
}

/// Quét lại: khớp tên với thành viên mọi nhóm + danh bạ (tên Zalo hay có tiền tố CLB...).
pub fn manual_rematch(s: &Session) -> Result<Value> {
    ensure_manual(s);
    let mut pool: Vec<(String, String)> = Vec::new(); // (uid, folded name)
    let convs: Vec<String> = s.db.with_conn(|c| {
        let mut st = c.prepare("SELECT id FROM conversations WHERE id LIKE 'g_%'")?;
        let v = st.query_map([], |r| r.get::<_, String>(0))?.filter_map(|r| r.ok()).collect();
        Ok::<_, anyhow::Error>(v)
    }).unwrap_or_default();
    for g in &convs {
        for m in s.db.conv_members(g) {
            let n = m["name"].as_str().unwrap_or("");
            if !n.is_empty() { pool.push((m["id"].as_str().unwrap_or("").into(), crate::text::normalize::fold(n))); }
        }
    }
    let contacts: Vec<(String, String)> = s.db.with_conn(|c| {
        let mut st = c.prepare("SELECT id,name FROM contacts WHERE name<>''")?;
        let v = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?.filter_map(|r| r.ok()).collect();
        Ok::<_, anyhow::Error>(v)
    }).unwrap_or_default();
    for (id, n) in contacts { pool.push((id, crate::text::normalize::fold(&n))); }
    pool.sort(); pool.dedup();
    let mut matched = 0;
    for m in manual_list(s)? {
        if !m["uid"].as_str().unwrap_or("").is_empty() { matched += 1; continue; }
        let fold = crate::text::normalize::fold(m["name"].as_str().unwrap_or(""));
        let tokens: Vec<&str> = fold.split_whitespace().collect();
        let hit = pool.iter().find(|(_, n)| *n == fold)
            .or_else(|| pool.iter().find(|(_, n)| n.contains(&fold) || fold.contains(n.as_str())))
            .or_else(|| pool.iter().find(|(_, n)| tokens.len() >= 2 && tokens.iter().all(|tk| n.split(|c: char| !c.is_alphanumeric()).any(|w| w == *tk))));
        if let Some((uid, _)) = hit {
            if !uid.is_empty() {
                let _ = s.db.with_conn(|c| c.execute("UPDATE bday_manual SET uid=?2 WHERE id=?1",
                    params![m["id"].as_str().unwrap_or(""), uid]));
                matched += 1;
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
    let (d, m, _) = super::parse_birthday(a["birthday"].as_str().unwrap_or(""))
        .ok_or_else(|| anyhow!("Ngày sinh dạng dd/mm"))?;
    s.db.with_conn(|c| c.execute(
        "UPDATE bday_manual SET name=?2, birthday=?3, phone=?4, uid=CASE WHEN ?5<>'' THEN ?5 ELSE uid END WHERE id=?1",
        params![id, name, format!("{:02}/{:02}", d, m), a["phone"].as_str().unwrap_or(""), a["uid"].as_str().unwrap_or("")]))?;
    let _ = manual_rematch(s);
    Ok(())
}
