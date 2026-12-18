//! Customer roster: Excel/CSV import, manual entry, and matching phone
//! numbers to Zalo accounts (friends first, then a Zalo phone lookup).

use super::{parse_birthday, store};
use crate::session::Session;
use crate::text::normalize::fold;
use anyhow::{anyhow, Result};
use chrono::{Datelike, NaiveDate};
use rusqlite::params;
use serde_json::{json, Value};
use std::collections::HashMap;

/// match_status values
pub const UNMATCHED: i64 = 0;
pub const FRIEND: i64 = 1;
pub const ON_ZALO: i64 = 2;
pub const NOT_FOUND: i64 = 3;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Col {
    Name,
    Phone,
    Birthday,
    Segment,
    Note,
    Tags,
}

fn classify(h: &str) -> Option<Col> {
    let f = fold(h.trim());
    let f = f.trim_matches(|c: char| !c.is_alphanumeric());
    if f.is_empty() {
        return None;
    }
    let has = |ks: &[&str]| ks.iter().any(|k| f.contains(k));
    if has(&["sdt", "dien thoai", "phone", "mobile", "so dt", "di dong"]) || f == "dt" {
        Some(Col::Phone)
    } else if has(&["ngay sinh", "sinh nhat", "birth", "dob", "nam sinh"]) {
        Some(Col::Birthday)
    } else if has(&["ghi chu", "note", "mo ta"]) {
        Some(Col::Note)
    } else if has(&["nhom", "group", "phan loai", "segment", "doi tuong"]) {
        Some(Col::Segment)
    } else if ["the", "tag", "tags", "nhan", "the tag", "hashtag"].contains(&f) {
        Some(Col::Tags)
    } else if has(&["ho ten", "ho va ten", "ten", "name", "khach hang", "thanh vien"]) {
        Some(Col::Name)
    } else {
        None
    }
}

fn excel_serial_date(v: f64) -> Option<NaiveDate> {
    if !(1000.0..80000.0).contains(&v) {
        return None;
    }
    NaiveDate::from_ymd_opt(1899, 12, 30).map(|d| d + chrono::Duration::days(v.floor() as i64))
}

fn cell_text(d: &calamine::Data) -> String {
    use calamine::Data;
    match d {
        Data::Empty => String::new(),
        Data::String(s) => s.trim().to_string(),
        Data::Float(f) => {
            if f.fract() == 0.0 && f.abs() < 1e15 {
                format!("{}", *f as i64)
            } else {
                f.to_string()
            }
        }
        Data::Int(i) => i.to_string(),
        Data::Bool(b) => b.to_string(),
        Data::DateTime(dt) => dt.as_datetime().map(|x| x.date().format("%d/%m/%Y").to_string()).unwrap_or_default(),
        Data::DateTimeIso(s) => NaiveDate::parse_from_str(&s[..s.len().min(10)], "%Y-%m-%d").map(|d| d.format("%d/%m/%Y").to_string()).unwrap_or_else(|_| s.clone()),
        Data::DurationIso(s) => s.clone(),
        Data::Error(_) => String::new(),
    }
}

/// Parse CSV (`,` `;` or tab, quoted fields, UTF-8 with or without BOM).
fn parse_csv(bytes: &[u8]) -> Vec<Vec<String>> {
    let text = String::from_utf8_lossy(bytes);
    let text = text.trim_start_matches('\u{feff}');
    let first = text.lines().next().unwrap_or("");
    let delim = [',', ';', '\t'].into_iter().max_by_key(|d| first.matches(*d).count()).unwrap_or(',');
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut it = text.chars().peekable();
    while let Some(ch) = it.next() {
        if quoted {
            if ch == '"' {
                if it.peek() == Some(&'"') {
                    cur.push('"');
                    it.next();
                } else {
                    quoted = false;
                }
            } else {
                cur.push(ch);
            }
        } else if ch == '"' && cur.is_empty() {
            quoted = true;
        } else if ch == delim {
            row.push(std::mem::take(&mut cur).trim().to_string());
        } else if ch == '\n' || ch == '\r' {
            if ch == '\r' && it.peek() == Some(&'\n') {
                it.next();
            }
            row.push(std::mem::take(&mut cur).trim().to_string());
            rows.push(std::mem::take(&mut row));
        } else {
            cur.push(ch);
        }
    }
    if !cur.is_empty() || !row.is_empty() {
        row.push(cur.trim().to_string());
        rows.push(row);
    }
    rows
}

/// Read every sheet's rows as text. Returns (sheet name, rows).
pub fn read_rows(bytes: &[u8], file_name: &str) -> Result<Vec<(String, Vec<Vec<String>>)>> {
    let lower = file_name.to_lowercase();
    if lower.ends_with(".csv") || lower.ends_with(".txt") {
        return Ok(vec![("CSV".into(), parse_csv(bytes))]);
    }
    use calamine::Reader;
    let mut wb = calamine::open_workbook_auto_from_rs(std::io::Cursor::new(bytes.to_vec()))
        .map_err(|_| anyhow!("Không đọc được file. Hãy dùng Excel (.xlsx/.xls) hoặc CSV."))?;
    let mut out = Vec::new();
    for name in wb.sheet_names().to_vec() {
        if let Ok(range) = wb.worksheet_range(&name) {
            let rows: Vec<Vec<String>> = range.rows().map(|r| r.iter().map(cell_text).collect()).collect();
            out.push((name, rows));
        }
    }
    Ok(out)
}

fn detect_header(rows: &[Vec<String>]) -> Option<(usize, HashMap<usize, Col>)> {
    for (i, r) in rows.iter().enumerate().take(15) {
        let mut map = HashMap::new();
        for (j, h) in r.iter().enumerate() {
            if let Some(c) = classify(h) {
                if !map.values().any(|x| *x == c) {
                    map.insert(j, c);
                }
            }
        }
        if map.values().any(|c| *c == Col::Phone) && map.values().any(|c| *c == Col::Name) {
            return Some((i, map));
        }
    }
    None
}

/// Normalize any birthday text to "DD/MM/YYYY" (or "DD/MM" without year).
pub fn normalize_birthday(raw: &str) -> Option<String> {
    let t = raw.trim();
    if t.is_empty() {
        return Some(String::new());
    }
    if let Ok(v) = t.parse::<f64>() {
        if let Some(d) = excel_serial_date(v) {
            return Some(d.format("%d/%m/%Y").to_string());
        }
    }
    let t = t.split_whitespace().next().unwrap_or(t);
    let (d, m, y) = parse_birthday(t)?;
    let y = y.or_else(|| {
        // 2-digit year: 85 -> 1985, 05 -> 2005
        let p: Vec<&str> = t.split(['/', '-', '.']).collect();
        p.get(2).filter(|x| x.len() == 2).and_then(|x| x.parse::<i32>().ok()).map(|yy| {
            let cur = chrono::Utc::now().year() % 100;
            if yy > cur { 1900 + yy } else { 2000 + yy }
        })
    });
    Some(match y {
        Some(y) => NaiveDate::from_ymd_opt(y, m, d).map(|x| x.format("%d/%m/%Y").to_string()).unwrap_or(format!("{:02}/{:02}/{}", d, m, y)),
        None => format!("{:02}/{:02}", d, m),
    })
}

/// "#vip #golfer, doitac" -> ["vip","golfer","doitac"]
pub fn parse_tags(raw: &str) -> Vec<String> {
    raw.split(|c: char| c == ',' || c == ';' || c == '#' || c.is_whitespace())
        .map(|t| t.trim().to_lowercase())
        .filter(|t| !t.is_empty())
        .collect()
}

/// Import rows into the roster. Returns a summary with per-row problems.
pub fn import(s: &Session, bytes: &[u8], file_name: &str, default_segment: &str) -> Result<Value> {
    let sheets = read_rows(bytes, file_name)?;
    let (mut total, mut created, mut updated) = (0, 0, 0);
    let mut no_phone = 0usize;
    let mut problems = Vec::new();
    let mut ids = Vec::new();
    let mut used_sheets = Vec::new();
    for (sheet, rows) in &sheets {
        let (start, map) = match detect_header(rows) {
            Some((i, m)) => (i + 1, m),
            None if sheets.len() == 1 => {
                // No header: assume Họ tên, SĐT, Ngày sinh, Nhóm, Ghi chú.
                let m: HashMap<usize, Col> = [(0, Col::Name), (1, Col::Phone), (2, Col::Birthday), (3, Col::Segment), (4, Col::Note)].into_iter().collect();
                (0, m)
            }
            None => continue,
        };
        used_sheets.push(sheet.clone());
        for (ri, r) in rows.iter().enumerate().skip(start) {
            let get = |c: Col| map.iter().find(|(_, v)| **v == c).and_then(|(k, _)| r.get(*k)).map(|x| x.trim().to_string()).unwrap_or_default();
            let (name, phone) = (get(Col::Name), get(Col::Phone));
            if name.is_empty() && phone.is_empty() {
                continue;
            }
            if phone.trim().is_empty() {
                // Rows without a phone (hidden numbers in an exported address book) are skipped quietly.
                no_phone += 1;
                continue;
            }
            total += 1;
            let line = format!("{} dòng {}", sheet, ri + 1);
            let norm = store::normalize_phone(&phone);
            if norm.len() < 9 || norm.len() > 12 {
                problems.push(json!({"row": line, "name": name, "reason": format!("SĐT không hợp lệ: {}", if phone.is_empty() { "(trống)" } else { &phone })}));
                continue;
            }
            let bday_raw = get(Col::Birthday);
            let birthday = match normalize_birthday(&bday_raw) {
                Some(b) => b,
                None => {
                    problems.push(json!({"row": line, "name": name, "reason": format!("Ngày sinh không đọc được: {} (đã bỏ qua ngày sinh)", bday_raw)}));
                    String::new()
                }
            };
            let seg = get(Col::Segment);
            let p = store::PersonInput {
                id: None,
                name: if name.is_empty() { norm.clone() } else { name },
                phone: norm.clone(),
                birthday,
                segment: if seg.is_empty() { default_segment.to_string() } else { seg },
                tags: parse_tags(&get(Col::Tags)),
                note: get(Col::Note),
                opt_out: false,
                uid: None,
            };
            let (id, new) = s.db.with_db(|c| merge_upsert(c, p))?;
            if new {
                created += 1;
            } else {
                updated += 1;
            }
            ids.push(id);
        }
    }
    if used_sheets.is_empty() {
        return Err(anyhow!("Không tìm thấy cột \"Họ tên\" và \"SĐT\" trong file"));
    }
    Ok(json!({"total": total, "created": created, "updated": updated, "problems": problems, "ids": ids, "sheets": used_sheets, "noPhone": no_phone}))
}

/// Upsert keeping existing tags (merged) and non-empty old values when the import cell is blank.
fn merge_upsert(c: &rusqlite::Connection, mut p: store::PersonInput) -> Result<(String, bool)> {
    use rusqlite::OptionalExtension;
    let old: Option<(String, String, String, String)> = c
        .query_row("SELECT birthday, segment, tags, note FROM crm_people WHERE phone_norm=?1 AND is_deleted=0", [&p.phone], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })
        .optional()?;
    if let Some((b, sg, t, n)) = old {
        if p.birthday.is_empty() {
            p.birthday = b;
        }
        if p.segment.is_empty() {
            p.segment = sg;
        }
        if p.note.is_empty() {
            p.note = n;
        }
        p.tags.extend(store::split_tags(&t));
        // Keep the old opt-out choice.
        let oo: i64 = c.query_row("SELECT opt_out FROM crm_people WHERE phone_norm=?1 AND is_deleted=0", [&p.phone], |r| r.get(0)).unwrap_or(0);
        p.opt_out = oo != 0;
    }
    store::person_upsert(c, &p)
}

/// Save one person from the form (create or edit).
pub fn save(s: &Session, a: &Value) -> Result<Value> {
    let name = a["name"].as_str().unwrap_or("").trim().to_string();
    let phone = store::normalize_phone(a["phone"].as_str().unwrap_or(""));
    let uid = a["uid"].as_str().filter(|x| !x.is_empty()).map(String::from);
    if name.is_empty() {
        return Err(anyhow!("Nhập họ tên"));
    }
    if uid.is_none() && (phone.len() < 9 || phone.len() > 12) {
        return Err(anyhow!("SĐT không hợp lệ"));
    }
    let birthday = normalize_birthday(a["birthday"].as_str().unwrap_or("")).ok_or_else(|| anyhow!("Ngày sinh phải dạng DD/MM/YYYY"))?;
    let tags = match &a["tags"] {
        Value::Array(v) => v.iter().filter_map(|x| x.as_str()).flat_map(parse_tags).collect(),
        Value::String(t) => parse_tags(t),
        _ => vec![],
    };
    let id = a["id"].as_str().filter(|x| x.starts_with("p_")).map(String::from);
    let p = store::PersonInput {
        id,
        name,
        phone,
        birthday,
        segment: a["segment"].as_str().unwrap_or("").trim().to_string(),
        tags,
        note: a["note"].as_str().unwrap_or("").trim().to_string(),
        opt_out: a["optOut"].as_bool().unwrap_or(false),
        uid,
    };
    let (id, _) = s.db.with_db(|c| store::person_upsert(c, &p))?;
    Ok(json!({"id": id}))
}

/// Edit a roster entry from a Zalo friend that is not yet in the roster ("f_<uid>").
pub fn adopt_friend(s: &Session, uid: &str) -> Result<String> {
    use rusqlite::OptionalExtension;
    let existing: Option<String> =
        s.db.with_db(|c| Ok(c.query_row("SELECT id FROM crm_people WHERE uid=?1 AND is_deleted=0", [uid], |r| r.get(0)).optional()?))?;
    if let Some(id) = existing {
        return Ok(id);
    }
    let (name, phone, bday): (String, String, String) = s.db.with_db(|c| {
        Ok(c.query_row("SELECT name, phone, birthday FROM contacts WHERE id=?1", [uid], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?)
    })?;
    let p = store::PersonInput {
        id: None,
        name,
        phone: store::normalize_phone(&phone),
        birthday: normalize_birthday(&bday).unwrap_or_default(),
        segment: String::new(),
        tags: vec![],
        note: String::new(),
        opt_out: false,
        uid: Some(uid.to_string()),
    };
    let (id, _) = s.db.with_db(|c| store::person_upsert(c, &p))?;
    Ok(id)
}

pub fn delete(s: &Session, id: &str) -> Result<()> {
    s.db.with_conn(|c| c.execute("UPDATE crm_people SET is_deleted=1, updated=?2 WHERE id=?1", params![id, crate::util::now_ms()]))?;
    Ok(())
}

/// Match roster phones to Zalo: friends' phones first, then a Zalo phone lookup
/// (only when online). `only`: restrict to these person ids; `retry`: include "not found".
pub fn match_all(s: &Session, only: Option<&[String]>, retry: bool) -> Result<Value> {
    let rows: Vec<(String, String, String, Option<String>, i64)> = s.db.with_db(|c| {
        let mut st = c.prepare("SELECT id, name, phone_norm, uid, match_status FROM crm_people WHERE is_deleted=0")?;
        let v = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?.filter_map(|r| r.ok()).collect();
        Ok(v)
    })?;
    let friends: HashMap<String, (String, String)> = s.db.with_db(|c| {
        let mut st = c.prepare("SELECT id, name, phone FROM contacts WHERE phone<>''")?;
        let v = st
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
            .filter_map(|r| r.ok())
            .map(|(id, n, p)| (store::normalize_phone(&p), (id, n)))
            .collect();
        Ok(v)
    })?;
    let todo: Vec<_> = rows
        .into_iter()
        .filter(|r| only.map(|o| o.contains(&r.0)).unwrap_or(true))
        .filter(|r| r.3.is_none() || only.is_some())
        .filter(|r| retry || only.is_some() || r.4 != NOT_FOUND)
        .collect();
    let mut matched = 0;
    let mut lookup: Vec<(String, String, String)> = Vec::new();
    for (id, name, phone, _, _) in &todo {
        if let Some((uid, zn)) = friends.get(phone) {
            s.db.with_db(|c| store::set_match(c, id, Some(uid), zn, FRIEND))?;
            matched += 1;
        } else if !phone.is_empty() {
            lookup.push((id.clone(), name.clone(), phone.clone()));
        }
    }
    let mut on_zalo = 0;
    let mut unmatched = Vec::new();
    let mut lookup_error = Value::Null;
    if !lookup.is_empty() {
        let phones: Vec<String> = lookup.iter().map(|x| x.2.clone()).collect();
        match s.rt.block_on(s.lookup_phones(&phones)) {
            Ok(found) => {
                let map: HashMap<String, (String, String)> = found.into_iter().map(|(p, u, n)| (store::normalize_phone(&p), (u, n))).collect();
                for (id, name, phone) in &lookup {
                    match map.get(phone) {
                        Some((uid, zn)) => {
                            let is_friend = s.db.with_db(|c| {
                                Ok(c.query_row("SELECT is_friend FROM contacts WHERE id=?1", [uid], |r| r.get::<_, i64>(0)).unwrap_or(0))
                            })? != 0;
                            s.db.with_db(|c| store::set_match(c, id, Some(uid), zn, if is_friend { FRIEND } else { ON_ZALO }))?;
                            on_zalo += 1;
                        }
                        None => {
                            s.db.with_db(|c| store::set_match(c, id, None, "", NOT_FOUND))?;
                            unmatched.push(json!({"id": id, "name": name, "phone": phone}));
                        }
                    }
                }
            }
            Err(e) => {
                lookup_error = json!(format!("Không tra được SĐT trên Zalo: {}", e));
                for (id, name, phone) in &lookup {
                    unmatched.push(json!({"id": id, "name": name, "phone": phone}));
                    let _ = id;
                }
            }
        }
    }
    crate::events::emit(json!({"type": "crm_changed", "acc": s.id}));
    Ok(json!({"checked": todo.len(), "friends": matched, "onZalo": on_zalo, "unmatched": unmatched, "error": lookup_error}))
}

pub fn summary(s: &Session) -> Result<Value> {
    s.db.with_db(|c| {
        let q = |sql: &str| c.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap_or(0);
        Ok(json!({
            "total": q("SELECT COUNT(*) FROM crm_people WHERE is_deleted=0"),
            "friends": q("SELECT COUNT(*) FROM crm_people WHERE is_deleted=0 AND match_status=1"),
            "onZalo": q("SELECT COUNT(*) FROM crm_people WHERE is_deleted=0 AND match_status=2"),
            "notFound": q("SELECT COUNT(*) FROM crm_people WHERE is_deleted=0 AND match_status=3"),
            "pending": q("SELECT COUNT(*) FROM crm_people WHERE is_deleted=0 AND match_status=0"),
            "segments": store::segments(c)?,
        }))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn import_helpers() {
        assert_eq!(store::normalize_phone("+84 912.345.678"), "0912345678");
        assert_eq!(store::normalize_phone("912345678"), "0912345678");
        assert_eq!(normalize_birthday("5/3/1990").as_deref(), Some("05/03/1990"));
        assert_eq!(normalize_birthday("1990-03-05").as_deref(), Some("05/03/1990"));
        assert_eq!(normalize_birthday("32874").as_deref(), Some("01/01/1990"));
        assert_eq!(normalize_birthday("05/03").as_deref(), Some("05/03"));
        assert_eq!(parse_tags("#vip #golfer, doitac"), vec!["vip", "golfer", "doitac"]);
        assert_eq!(classify("Họ tên"), Some(Col::Name));
        assert_eq!(classify("SĐT"), Some(Col::Phone));
        assert_eq!(classify("Ngày sinh"), Some(Col::Birthday));
        assert_eq!(classify("Nhóm"), Some(Col::Segment));
        assert_eq!(classify("Ghi chú"), Some(Col::Note));
        let rows = parse_csv("Họ tên;SĐT;Ngày sinh\n\"Nguyễn A\";0912345678;01/02/1980\r\n".as_bytes());
        assert_eq!(rows[1], vec!["Nguyễn A", "0912345678", "01/02/1980"]);
    }
}
