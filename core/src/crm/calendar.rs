//! Lịch cá nhân: việc/thông tin riêng, set 1 lần nhiều mục cả năm.
//! Mỗi mục: ngày+giờ, lặp (không/tháng/năm), nhắc trước (vd 1d,3h),
//! gửi vào nhóm/người chỉ định kèm tag, tin định dạng màu/đậm/nghiêng + nhiều ảnh.

use super::{local, parse_date, to_ms};
use crate::session::Session;
use anyhow::{anyhow, Result};
use chrono::{Datelike, Duration as CDuration, NaiveDate, NaiveTime};
use rusqlite::params;
use serde_json::{json, Value};
use std::sync::Arc;

fn ensure(s: &Session) {
    let _ = s.db.with_conn(|c| c.execute_batch(
        "CREATE TABLE IF NOT EXISTS personal_events(id TEXT PRIMARY KEY, title TEXT, note TEXT, date TEXT, time TEXT,
         repeat TEXT, remind TEXT, conv TEXT, conv_title TEXT, tag_uid TEXT, tag_name TEXT,
         text TEXT, fmt TEXT, images TEXT, enabled INTEGER DEFAULT 1, created INTEGER);
         CREATE TABLE IF NOT EXISTS personal_sent(k TEXT PRIMARY KEY);"));
}

pub fn list(s: &Session) -> Result<Value> {
    ensure(s);
    let rows = s.db.with_conn(|c| {
        let mut st = c.prepare("SELECT id,title,note,date,time,repeat,remind,conv,conv_title,tag_uid,tag_name,text,fmt,images,enabled FROM personal_events ORDER BY date,time")?;
        let v = st.query_map([], |r| Ok(json!({
            "id": r.get::<_,String>(0)?, "title": r.get::<_,String>(1)?, "note": r.get::<_,String>(2)?,
            "date": r.get::<_,String>(3)?, "time": r.get::<_,String>(4)?, "repeat": r.get::<_,String>(5)?,
            "remind": r.get::<_,String>(6)?, "conv": r.get::<_,String>(7)?, "convTitle": r.get::<_,String>(8)?,
            "tagUid": r.get::<_,String>(9)?, "tagName": r.get::<_,String>(10)?, "text": r.get::<_,String>(11)?,
            "fmt": serde_json::from_str::<Value>(&r.get::<_,String>(12)?).unwrap_or(Value::Null),
            "images": serde_json::from_str::<Value>(&r.get::<_,String>(13)?).unwrap_or(json!([])),
            "enabled": r.get::<_,i64>(14)? != 0,
        })))?.filter_map(|r| r.ok()).collect::<Vec<_>>();
        Ok::<_, anyhow::Error>(v)
    })?;
    Ok(json!(rows))
}

pub fn save(s: &Session, a: &Value) -> Result<Value> {
    ensure(s);
    let title = a["title"].as_str().unwrap_or("").trim().to_string();
    if title.is_empty() {
        return Err(anyhow!("Nhập tên việc"));
    }
    let date = a["date"].as_str().unwrap_or("");
    if parse_date(date).is_none() {
        return Err(anyhow!("Ngày dạng dd/mm/yyyy"));
    }
    NaiveTime::parse_from_str(a["time"].as_str().unwrap_or("08:00"), "%H:%M")
        .map_err(|_| anyhow!("Giờ không hợp lệ, nhập HH:mm"))?;
    let raw = a["remind"].as_str().unwrap_or("1d,3h");
    if !raw.trim().is_empty() && offsets(raw).len() != raw.split(',').count() {
        return Err(anyhow!("Mốc nhắc không hợp lệ, ví dụ 1d,3h"));
    }
    let id = a["id"]
        .as_str()
        .filter(|x| !x.is_empty())
        .map(String::from)
        .unwrap_or_else(|| crate::crypto::random_id("ev"));
    s.db.with_conn(|c| c.execute(
        "INSERT INTO personal_events(id,title,note,date,time,repeat,remind,conv,conv_title,tag_uid,tag_name,text,fmt,images,enabled,created)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16)
         ON CONFLICT(id) DO UPDATE SET title=?2,note=?3,date=?4,time=?5,repeat=?6,remind=?7,conv=?8,conv_title=?9,tag_uid=?10,tag_name=?11,text=?12,fmt=?13,images=?14,enabled=?15",
        params![id, title, a["note"].as_str().unwrap_or(""), date,
            a["time"].as_str().unwrap_or("08:00"), a["repeat"].as_str().unwrap_or("none"),
            a["remind"].as_str().unwrap_or("1d,3h"), a["conv"].as_str().unwrap_or(""),
            a["convTitle"].as_str().unwrap_or(""), a["tagUid"].as_str().unwrap_or(""),
            a["tagName"].as_str().unwrap_or(""), a["text"].as_str().unwrap_or(""),
            a["fmt"].to_string(), a["images"].to_string(),
            a["enabled"].as_bool().unwrap_or(true) as i64, crate::util::now_ms()]))?;
    Ok(json!({"id": id}))
}

/// Bulk add many at once (paste/Excel rows): [{title,date,time,note}]
pub fn save_many(s: &Session, a: &Value) -> Result<Value> {
    let mut n = 0;
    let mut bad = Vec::new();
    for (i, row) in a["rows"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .enumerate()
    {
        let mut v = row.clone();
        for k in [
            "conv",
            "convTitle",
            "tagUid",
            "tagName",
            "text",
            "fmt",
            "images",
            "remind",
            "repeat",
        ] {
            if v.get(k).is_none() && a.get(k).is_some() {
                v[k] = a[k].clone();
            }
        }
        match save(s, &v) {
            Ok(_) => n += 1,
            Err(e) => bad.push(format!("Dòng {}: {}", i + 1, e)),
        }
    }
    Ok(json!({"added": n, "errors": bad}))
}

pub fn delete(s: &Session, id: &str) -> Result<()> {
    ensure(s);
    s.db.with_conn(|c| c.execute("DELETE FROM personal_events WHERE id=?1", [id]))?;
    Ok(())
}

fn offsets(spec: &str) -> Vec<(String, i64)> {
    spec.split(',')
        .filter_map(|p| {
            let p = p.trim().to_lowercase();
            if !p.is_ascii() {
                return None;
            }
            let (num, unit) = p.split_at(p.len().saturating_sub(1));
            let n: i64 = num.trim().parse().ok()?;
            if !(1..=532800).contains(&n) {
                return None;
            }
            let ms = match unit {
                "d" => n * 86_400_000,
                "h" => n * 3_600_000,
                "m" => n * 60_000,
                _ => return None,
            };
            (ms <= 370 * 86_400_000i64).then_some((p, ms))
        })
        .collect()
}

fn occurrences(date: NaiveDate, repeat: &str, today: NaiveDate) -> Vec<NaiveDate> {
    let mut out = Vec::new();
    for add in -2..=370 {
        let d = today + CDuration::days(add);
        if d < date {
            continue;
        }
        let hit = match repeat {
            "monthly" => d.day() == date.day(),
            "yearly" => d.day() == date.day() && d.month() == date.month(),
            _ => d == date,
        };
        if hit {
            out.push(d);
        }
    }
    out
}

fn send_rich(s: &Arc<Session>, ev: &Value, prefix: &str) -> Result<()> {
    let conv = ev["conv"].as_str().unwrap_or("");
    if conv.is_empty() {
        let text = format!(
            "{}{} · {}",
            prefix,
            ev["title"].as_str().unwrap_or(""),
            ev["note"].as_str().unwrap_or("")
        );
        crate::events::emit(
            json!({"type":"crm_notify","acc":s.id,"accLabel":*s.label.read(),"kind":"calendar","text":text}),
        );
        return Ok(());
    }
    if let Some(imgs) = ev["images"].as_array() {
        let mut items = Vec::new();
        for im in imgs {
            if let Some(p) = im["path"].as_str() {
                if let Ok(bytes) = std::fs::read(p) {
                    if let Ok(st) = crate::media::store_image_q(&s.db, conv, &bytes, true) {
                        items.push(
                            json!({"id": st.id, "w": st.width, "h": st.height, "size": st.size}),
                        );
                    }
                }
            }
        }
        if !items.is_empty() {
            let _ = s.send(
                conv,
                crate::protocol::kind::IMAGE,
                String::new(),
                Value::Null,
                None,
                json!({"items": items}),
                None,
                None,
            );
        }
    }
    let mut text = ev["text"].as_str().unwrap_or("").trim().to_string();
    if text.is_empty() {
        text = format!(
            "{}{}",
            ev["title"].as_str().unwrap_or(""),
            if ev["note"].as_str().unwrap_or("").is_empty() {
                String::new()
            } else {
                format!("\n{}", ev["note"].as_str().unwrap())
            }
        );
    }
    text = format!("{}{}", prefix, text);
    let mut fmt: Vec<Value> = Vec::new();
    let tag_uid = ev["tagUid"].as_str().unwrap_or("");
    let tag_name = ev["tagName"].as_str().unwrap_or("");
    if conv.starts_with("g_") && !tag_uid.is_empty() && !tag_name.is_empty() {
        let tag = format!("@{}", tag_name);
        if let Some(pos) = text.find("{tag}") {
            let start = text[..pos].encode_utf16().count();
            text = text.replace("{tag}", &tag);
            fmt.push(json!({"s": start, "e": start + tag.encode_utf16().count(), "t": "mention", "v": tag_uid}));
        } else {
            fmt.push(
                json!({"s": 0, "e": tag.encode_utf16().count(), "t": "mention", "v": tag_uid}),
            );
            text = format!("{} {}", tag, text);
        }
    } else {
        text = text.replace("{tag}", tag_name);
    }
    if let Some(spans) = ev["fmt"].as_array() {
        // Spans were composed on the raw text; prefix/tag shift makes exact
        // alignment best-effort, so only keep them when no prefix/tag added.
        if prefix.is_empty() && tag_uid.is_empty() {
            fmt.extend(spans.iter().cloned());
        }
    }
    s.send_rich(conv, &text, Value::Array(fmt), None)?;
    Ok(())
}

pub fn tick(s: &Arc<Session>, now: i64) {
    ensure(s);
    let last: i64 =
        s.db.kv_get("cal_tick")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
    if now - last < 30_000 {
        return;
    }
    let _ = s.db.kv_set("cal_tick", &now.to_string());
    let Ok(events) = list(s) else { return };
    let today = local(now).date();
    for ev in events.as_array().cloned().unwrap_or_default() {
        if !ev["enabled"].as_bool().unwrap_or(true) {
            continue;
        }
        let Some(date) = parse_date(ev["date"].as_str().unwrap_or("")) else {
            continue;
        };
        let time = NaiveTime::parse_from_str(ev["time"].as_str().unwrap_or("08:00"), "%H:%M")
            .unwrap_or_default();
        for occ in occurrences(date, ev["repeat"].as_str().unwrap_or("none"), today) {
            let at = to_ms(occ.and_time(time));
            // Reminders
            for (label, off) in offsets(ev["remind"].as_str().unwrap_or("1d,3h")) {
                let when = at - off;
                if now >= when && now < at && now <= when + super::LATE_GRACE_MS {
                    let key = format!("rem_{}_{}_{}", ev["id"].as_str().unwrap_or(""), occ, label);
                    let fresh =
                        s.db.with_conn(|c| {
                            c.execute("INSERT OR IGNORE INTO personal_sent(k) VALUES(?1)", [&key])
                        })
                        .unwrap_or(0);
                    if fresh > 0 {
                        if let Err(e) = send_rich(
                            s,
                            &ev,
                            &format!(
                                "🔔 Nhắc trước {} — {} lúc {} {}: ",
                                label
                                    .replace('d', " ngày")
                                    .replace('h', " giờ")
                                    .replace('m', " phút"),
                                ev["title"].as_str().unwrap_or(""),
                                ev["time"].as_str().unwrap_or(""),
                                occ.format("%d/%m/%Y")
                            ),
                        ) {
                            super::report::send(
                                s,
                                &format!(
                                    "Lỗi nhắc lịch: {}",
                                    crate::util::safe_err(&e.to_string())
                                ),
                            );
                        }
                    }
                }
            }
            // Main send at date+time
            if now >= at && now <= at + super::LATE_GRACE_MS {
                let key = format!("send_{}_{}", ev["id"].as_str().unwrap_or(""), occ);
                let fresh =
                    s.db.with_conn(|c| {
                        c.execute("INSERT OR IGNORE INTO personal_sent(k) VALUES(?1)", [&key])
                    })
                    .unwrap_or(0);
                if fresh > 0 {
                    if let Err(e) = send_rich(s, &ev, "") {
                        super::report::send(
                            s,
                            &format!("Lỗi gửi lịch: {}", crate::util::safe_err(&e.to_string())),
                        );
                    }
                }
            }
        }
    }
}

/// Gửi ngay 1 mục lịch (không chờ giờ hẹn).
pub fn send_now(s: &Arc<Session>, id: &str) -> Result<()> {
    let events = list(s)?;
    let ev = events
        .as_array()
        .and_then(|a| a.iter().find(|e| e["id"].as_str() == Some(id)).cloned())
        .ok_or_else(|| anyhow!("Không thấy mục lịch"))?;
    if ev["conv"].as_str().unwrap_or("").is_empty() {
        return Err(anyhow!("Chưa chọn nhóm/người nhận"));
    }
    send_rich(s, &ev, "")
}

/// Nhập Excel/CSV lịch: cột Việc | Ngày | Giờ | Ghi chú.
pub fn import_file(s: &Session, bytes: &[u8], name: &str, shared: &Value) -> Result<Value> {
    let sheets = super::people::read_rows(bytes, name)?;
    let mut rows = Vec::new();
    for (_, sheet) in sheets {
        for r in sheet {
            let cells: Vec<String> = r.iter().map(|c| c.trim().to_string()).collect();
            if cells.iter().all(|c| c.is_empty()) {
                continue;
            }
            let joined = crate::text::normalize::fold(&cells.join(" "));
            if joined.contains("ngay") && (joined.contains("viec") || joined.contains("noi dung")) {
                continue;
            }
            let dpos = cells.iter().position(|c| {
                parse_date(c).is_some()
                    || super::people::normalize_birthday(c)
                        .map(|b| parse_date(&b).is_some())
                        .unwrap_or(false)
            });
            let Some(dpos) = dpos else { continue };
            let date = parse_date(&cells[dpos])
                .map(|d| d.format("%d/%m/%Y").to_string())
                .unwrap_or_else(|| {
                    super::people::normalize_birthday(&cells[dpos]).unwrap_or_default()
                });
            let title = cells
                .iter()
                .enumerate()
                .find(|(i, c)| {
                    *i != dpos && !c.is_empty() && NaiveTime::parse_from_str(c, "%H:%M").is_err()
                })
                .map(|(_, c)| c.clone())
                .unwrap_or_default();
            let time = cells
                .iter()
                .find(|c| NaiveTime::parse_from_str(c, "%H:%M").is_ok())
                .cloned()
                .unwrap_or_else(|| "08:00".into());
            let note = cells
                .iter()
                .enumerate()
                .filter(|(i, c)| *i != dpos && !c.is_empty() && *c != &title && *c != &time)
                .map(|(_, c)| c.clone())
                .collect::<Vec<_>>()
                .join(" · ");
            if !title.is_empty() {
                rows.push(json!({"title": title, "date": date, "time": time, "note": note}));
            }
        }
    }
    if rows.is_empty() {
        return Err(anyhow!("Không thấy dòng nào có Việc + Ngày trong file"));
    }
    let mut a = shared.clone();
    a["rows"] = json!(rows);
    save_many(s, &a)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recurring_events_respect_first_date() {
        let today = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        let first = NaiveDate::from_ymd_opt(2026, 4, 12).unwrap();
        assert_eq!(occurrences(first, "monthly", today).first(), Some(&first));
        assert!(offsets("0h,2đ,99999999999999999d,-1h").is_empty());
    }
}
