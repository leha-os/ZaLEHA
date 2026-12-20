//! CRM: tagged contacts, rich message templates (formatting, colors, images,
//! files) and scheduled sending (one-off, daily, weekly, monthly, yearly and
//! birthdays). Runs inside each account's session; data stays in that
//! account's encrypted database.
//!
//! Sending is deliberately throttled (interval + daily cap) to behave like a
//! person and to limit the risk of the account being restricted.

pub mod birthday;
pub mod calendar;
pub mod drive;
pub mod friend;
pub mod people;
pub mod relay;
pub mod report;
pub mod store;

use crate::protocol::kind;
use crate::session::{Session, ONLINE};
use anyhow::{anyhow, Result};
use chrono::{Datelike, Duration as CDuration, NaiveDate, NaiveDateTime, NaiveTime, Timelike};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::Arc;

/// Local time zone offset in minutes (set by the app; Vietnam = +420).
static TZ_MIN: AtomicI32 = AtomicI32::new(420);

pub fn set_tz_offset(minutes: i32) {
    TZ_MIN.store(minutes.clamp(-720, 840), Ordering::Relaxed);
}

fn offset_ms() -> i64 {
    TZ_MIN.load(Ordering::Relaxed) as i64 * 60_000
}

pub fn local(ms: i64) -> NaiveDateTime {
    chrono::DateTime::from_timestamp_millis(ms + offset_ms()).map(|d| d.naive_utc()).unwrap_or_default()
}

pub fn to_ms(dt: NaiveDateTime) -> i64 {
    dt.and_utc().timestamp_millis() - offset_ms()
}

pub const DEFAULT_INTERVAL_SEC: i64 = 8;
pub const DEFAULT_DAILY_CAP: i64 = 150;
/// A job missed by more than this (app was closed) is skipped, not sent late.
pub const LATE_GRACE_MS: i64 = 6 * 3_600_000;
pub const KINDS: &[&str] = &["once", "daily", "weekly", "monthly", "yearly", "birthday"];

/// "DD/MM/YYYY" or "YYYY-MM-DD" -> NaiveDate.
pub fn parse_date(s: &str) -> Option<NaiveDate> {
    let s = s.trim();
    NaiveDate::parse_from_str(s, "%d/%m/%Y").or_else(|_| NaiveDate::parse_from_str(s, "%Y-%m-%d")).ok()
}

/// Birthday "DD/MM[/YYYY]" -> (day, month, year?)
pub fn parse_birthday(s: &str) -> Option<(u32, u32, Option<i32>)> {
    let p: Vec<&str> = s.trim().split(['/', '-', '.']).collect();
    if p.len() < 2 {
        return None;
    }
    let (d, m, y) = if p[0].len() == 4 && p.len() == 3 {
        (p[2].parse().ok()?, p[1].parse().ok()?, p[0].parse().ok())
    } else {
        (p[0].parse().ok()?, p[1].parse().ok()?, p.get(2).and_then(|y| y.parse().ok()).filter(|y: &i32| *y > 1900))
    };
    if !(1..=31).contains(&d) || !(1..=12).contains(&m) {
        return None;
    }
    Some((d, m, y))
}

fn days_in_month(y: i32, m: u32) -> u32 {
    let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    NaiveDate::from_ymd_opt(ny, nm, 1).and_then(|d| d.pred_opt()).map(|d| d.day()).unwrap_or(28)
}

/// Next run time (UTC ms) strictly after `after`, or None when finished.
pub fn compute_next(job: &Value, after: i64) -> Option<i64> {
    let time = NaiveTime::parse_from_str(job["time"].as_str().unwrap_or("08:00"), "%H:%M").ok()?;
    let kind_ = job["kind"].as_str().unwrap_or("");
    let anchor = parse_date(job["date"].as_str().unwrap_or(""));
    let weekdays: Vec<u32> = job["weekdays"].as_array().map(|a| a.iter().filter_map(|x| x.as_u64().map(|v| v as u32)).collect()).unwrap_or_default();
    let mday = job["mday"].as_i64().unwrap_or(1).clamp(1, 31) as u32;
    let today = local(after).date();
    for d in 0..=400i64 {
        let date = today + CDuration::days(d);
        let at = to_ms(date.and_time(time));
        if at <= after {
            continue;
        }
        let ok = match kind_ {
            "once" => match anchor {
                Some(a) if date == a => true,
                Some(a) if date > a => return None,
                _ => false,
            },
            "daily" | "birthday" => true,
            "weekly" => weekdays.contains(&date.weekday().number_from_monday()),
            "monthly" => date.day() == mday.min(days_in_month(date.year(), date.month())),
            "yearly" => match anchor {
                Some(a) => {
                    let dd = a.day().min(days_in_month(date.year(), a.month()));
                    date.month() == a.month() && date.day() == dd
                }
                None => false,
            },
            _ => return None,
        };
        if ok {
            return Some(at);
        }
    }
    None
}

/// Fill template variables for one recipient.
pub fn render(body: &str, name: &str, birthday: &str, now: i64) -> String {
    let body_owned = strip_markers(body);
    let body = body_owned.as_str();
    let today = local(now).date();
    let short = name.split_whitespace().last().unwrap_or(name);
    let age = parse_birthday(birthday).and_then(|(_, _, y)| y).map(|y| (today.year() - y).to_string()).unwrap_or_default();
    let bday = parse_birthday(birthday).map(|(d, m, _)| format!("{:02}/{:02}", d, m)).unwrap_or_default();
    body.replace("{ten_day_du}", name)
        .replace("{ten}", short)
        .replace("{tuoi}", &age)
        .replace("{sinh_nhat}", &bday)
        .replace("{ngay}", &today.format("%d/%m/%Y").to_string())
}

/// Like `render`, for text that comes with WYSIWYG style spans (UTF-16 offsets): variables are
/// replaced and the spans moved so they still cover the same words.
fn strip_markers(body: &str) -> String {
    // Không lộ code ** __ {red:} khi gửi: bỏ dấu, giữ chữ.
    let mut s = body.to_string();
    for pat in ["**", "__", "~~"] { s = s.replace(pat, ""); }
    // *đậm* _nghiêng_ ~gạch~ -> chữ
    let re_strip = |s: &str, m: char| -> String {
        let mut out = String::new(); let mut inside = false;
        for c in s.chars() {
            if c == m { inside = !inside; continue; }
            out.push(c);
        }
        out
    };
    s = re_strip(&s, '*');
    // {red:chữ} {big:chữ} -> chữ
    loop {
        let Some(a) = s.find('{') else { break };
        let Some(b) = s[a..].find('}') else { break };
        let inner = &s[a + 1..a + b];
        if let Some((_, txt)) = inner.split_once(':') {
            if ["red","blue","green","orange","big","small"].contains(&inner.split(':').next().unwrap_or("")) {
                let txt = txt.to_string();
                s = format!("{}{}{}", &s[..a], txt, &s[a + b + 1..]);
                continue;
            }
        }
        break;
    }
    s
}

pub fn render_rich(body_in: &str, spans: &[crate::text::format::Span], name: &str, birthday: &str, now: i64) -> (String, Vec<crate::text::format::Span>) {
    let body_owned = strip_markers(body_in);
    let body = body_owned.as_str();
    let today = local(now).date();
    let short = name.split_whitespace().last().unwrap_or(name).to_string();
    let age = parse_birthday(birthday).and_then(|(_, _, y)| y).map(|y| (today.year() - y).to_string()).unwrap_or_default();
    let bday = parse_birthday(birthday).map(|(d, m, _)| format!("{:02}/{:02}", d, m)).unwrap_or_default();
    let vars: [(&str, String); 5] = [
        ("{ten_day_du}", name.to_string()),
        ("{ten}", short),
        ("{tuoi}", age),
        ("{sinh_nhat}", bday),
        ("{ngay}", today.format("%d/%m/%Y").to_string()),
    ];
    let mut out = String::with_capacity(body.len());
    // (old start, old end, new start, new end) of each replaced token, UTF-16
    let mut marks: Vec<(usize, usize, usize, usize)> = Vec::new();
    let (mut i, mut o16, mut n16) = (0usize, 0usize, 0usize);
    while i < body.len() {
        if let Some((tok, val)) = vars.iter().find(|(t, _)| body[i..].starts_with(t)) {
            let vl = val.encode_utf16().count();
            marks.push((o16, o16 + tok.len(), n16, n16 + vl));
            out.push_str(val);
            o16 += tok.len();
            n16 += vl;
            i += tok.len();
            continue;
        }
        let c = body[i..].chars().next().unwrap();
        out.push(c);
        o16 += c.len_utf16();
        n16 += c.len_utf16();
        i += c.len_utf8();
    }
    let map = |p: usize| -> usize {
        let mut delta: isize = 0;
        for &(os, oe, ns, ne) in &marks {
            if p >= oe {
                delta += (ne - ns) as isize - (oe - os) as isize;
            } else if p > os {
                return ne; // inside a token: snap to the end of its value
            } else {
                break;
            }
        }
        (p as isize + delta).max(0) as usize
    };
    let n = out.encode_utf16().count();
    let spans = spans
        .iter()
        .map(|sp| {
            let mut x = sp.clone();
            x.s = map(sp.s).min(n);
            x.e = map(sp.e).min(n);
            x
        })
        .filter(|x| x.e > x.s)
        .collect();
    (out, spans)
}

/// Trim surrounding whitespace of WYSIWYG text, keeping the spans aligned.
pub fn trim_rich(body: &str, spans: &[crate::text::format::Span]) -> (String, Vec<crate::text::format::Span>) {
    let lead: usize = body.chars().take_while(|c| c.is_whitespace()).map(|c| c.len_utf16()).sum();
    let t = body.trim().to_string();
    let n = t.encode_utf16().count();
    let spans = spans
        .iter()
        .filter_map(|sp| {
            let mut x = sp.clone();
            x.s = sp.s.saturating_sub(lead).min(n);
            x.e = sp.e.saturating_sub(lead).min(n);
            (x.e > x.s).then_some(x)
        })
        .collect();
    (t, spans)
}

pub(crate) struct Target {
    pub conv: String,
    pub person: Option<String>,
    pub name: String,
}

/// Resolve a job's targets. Birthday jobs keep only people born today.
/// `contacts` entries may be roster keys (p_…/f_…) or raw Zalo uids.
fn targets(s: &Session, job: &Value, now: i64) -> Result<Vec<Target>> {
    let t = &job["targets"];
    let all_friends = t["allFriends"].as_bool().unwrap_or(false);
    let tags: Vec<String> = t["tags"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(|s| crate::text::normalize::fold(s.trim()))).collect()).unwrap_or_default();
    let ids: Vec<String> = t["contacts"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
    let convs: Vec<String> = t["convs"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
    let birthday = job["kind"] == "birthday";
    let today = local(now).date();
    let people = s.db.with_conn(store::recipients)?;
    let pick_all = all_friends || (birthday && tags.is_empty() && ids.is_empty() && convs.is_empty());
    let mut out: Vec<Target> = Vec::new();
    for c in &people {
        if c["optOut"].as_bool().unwrap_or(false) {
            continue;
        }
        let Some(conv) = c["conv"].as_str().filter(|x| !x.is_empty()) else { continue };
        let key = c["key"].as_str().unwrap_or("");
        let uid = c["uid"].as_str().unwrap_or("");
        let selected = (pick_all && (c["friend"].as_bool().unwrap_or(false) || c["inRoster"].as_bool().unwrap_or(false)))
            || ids.iter().any(|x| x == key || (!uid.is_empty() && x == uid))
            || c["filterTags"].as_array().map(|a| a.iter().any(|x| x.as_str().map(|x| tags.iter().any(|t| crate::text::normalize::fold(x) == *t)).unwrap_or(false))).unwrap_or(false);
        if !selected || out.iter().any(|t| t.conv == conv) {
            continue;
        }
        if birthday && !born_on(c["birthday"].as_str().unwrap_or(""), today) {
            continue;
        }
        out.push(Target { conv: conv.to_string(), person: c["personId"].as_str().map(String::from), name: c["name"].as_str().unwrap_or("").to_string() });
    }
    if !birthday {
        for cv in convs {
            if out.iter().any(|t| t.conv == cv) {
                continue;
            }
            let name = s.db.conv_title(&cv);
            out.push(Target { conv: cv, person: None, name });
        }
    }
    Ok(out)
}

pub fn born_on(birthday: &str, date: NaiveDate) -> bool {
    match parse_birthday(birthday) {
        Some((d, m, _)) => date.month() == m && date.day() == d.min(days_in_month(date.year(), m)),
        None => false,
    }
}

pub(crate) fn push(s: &Session, job: &str, run_key: &str, t: &Target, kind_: &str, template: Option<&str>, day: &str) -> Result<bool> {
    s.db.with_conn(|c| {
        store::queue_push(
            c,
            &store::QueueItem { job, run_key, conv: &t.conv, person: t.person.as_deref(), name: &t.name, kind: kind_, template, day },
        )
    })
}

/// Turn due jobs into queue rows and advance their schedule.
fn expand_due(s: &Session, now: i64) -> Result<()> {
    let due = s.db.with_conn(|c| store::due_jobs(c, now))?;
    for job in due {
        let id = job["id"].as_str().unwrap_or("").to_string();
        let at = job["nextRun"].as_i64().unwrap_or(now);
        let next = if job["kind"] == "once" { None } else { compute_next(&job, now.max(at)) };
        s.db.with_conn(|c| c.execute("UPDATE crm_jobs SET last_run=?2, next_run=?3 WHERE id=?1", rusqlite::params![id, now, next]))?;
        let run_key = local(at).format("%Y-%m-%d %H:%M").to_string();
        let name = job["name"].as_str().unwrap_or("");
        if now - at > LATE_GRACE_MS {
            report::send(s, &format!("⏭️ Bỏ qua lịch \"{}\" ({}) vì trễ quá 6 giờ (máy tắt/mất mạng).", name, local(at).format("%H:%M %d/%m/%Y")));
            continue;
        }
        let bday = job["kind"] == "birthday";
        let day = local(at).format("%Y-%m-%d").to_string();
        let mut n = 0;
        for t in targets(s, &job, now)? {
            if push(s, &id, &run_key, &t, if bday { "birthday" } else { "job" }, None, if bday { &day } else { "" })? {
                n += 1;
            }
        }
        if n == 0 {
            report::send(s, &format!("ℹ️ Lịch \"{}\" đến giờ nhưng không có người nhận phù hợp.", name));
        }
    }
    Ok(())
}

pub fn settings(s: &Session) -> (i64, i64) {
    let interval = s.db.kv_get("crm_interval").and_then(|v| v.parse().ok()).unwrap_or(DEFAULT_INTERVAL_SEC).clamp(3, 3600);
    let cap = s.db.kv_get("crm_daily_cap").and_then(|v| v.parse().ok()).unwrap_or(DEFAULT_DAILY_CAP).clamp(1, 1000);
    (interval, cap)
}

/// Send the template of a queued item to its recipient. Returns the first message id.
pub fn send_template(s: &Arc<Session>, template: &Value, conv: &str, name: &str, birthday: &str) -> Result<String> {
    let now = crate::util::now_ms();
    if !s.db.conv_exists(conv) {
        let k = if conv.starts_with("g") { 1 } else { 0 };
        s.db.ensure_conversation(conv, name, k)?;
    }
    let mut first: Option<String> = None;
    let body = render(template["body"].as_str().unwrap_or(""), name, birthday, now);
    let attach = template["attach"].as_array().cloned().unwrap_or_default();
    // A line "---" splits the body into several messages; attachments go after the part
    // given by their "part" index (no index: after the last part).
    let parts = split_parts(&body);
    let last = parts.len().saturating_sub(1);
    // Raw (unrendered) parts, for messages composed in the WYSIWYG editor ("fmt" items).
    let raw_parts = split_parts(template["body"].as_str().unwrap_or(""));
    for (i, text) in parts.iter().enumerate() {
        let fmt_item = attach.iter().find(|a| a["kind"] == "fmt" && a["part"].as_u64() == Some(i as u64));
        if let (Some(fi), Some(raw)) = (fmt_item, raw_parts.get(i)) {
            if !raw.trim().is_empty() {
                let spans: Vec<crate::text::format::Span> = serde_json::from_value(fi["spans"].clone()).unwrap_or_default();
                let (b, sp) = render_rich(raw, &spans, name, birthday, now);
                let m = s.send_rich(conv, &b, serde_json::to_value(sp)?, None)?;
                first = first.or_else(|| m["id"].as_str().map(String::from));
            }
        } else if !text.trim().is_empty() {
            let m = s.send_text(conv, text, None)?;
            first = first.or_else(|| m["id"].as_str().map(String::from));
        }
        let mine: Vec<&Value> = attach.iter().filter(|a| a["kind"] != "fmt").filter(|a| a["part"].as_u64().map(|p| (p as usize).min(last)).unwrap_or(last) == i).collect();
        let images: Vec<Value> = mine.iter().filter(|a| a["kind"] == "image").map(|a| json!({"id": a["id"], "w": a["w"], "h": a["h"], "size": a["size"]})).collect();
        if !images.is_empty() {
            let m = s.send(conv, kind::IMAGE, String::new(), Value::Null, None, json!({"items": images}), None, None)?;
            first = first.or_else(|| m["id"].as_str().map(String::from));
        }
        for a in mine.iter().filter(|a| a["kind"] != "image") {
            let k = if a["kind"] == "video" { kind::VIDEO } else { kind::FILE };
            let at = json!({"items": [{"id": a["id"]}], "name": a["name"], "size": a["size"], "mime": a["mime"]});
            let m = s.send(conv, k, String::new(), Value::Null, None, at, None, None)?;
            first = first.or_else(|| m["id"].as_str().map(String::from));
        }
    }
    first.ok_or_else(|| anyhow!("Mẫu tin trống"))
}

/// Split a template body on lines that are exactly "---" (several messages per send).
pub fn split_parts(body: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    for line in body.split('\n') {
        if line.trim() == "---" {
            out.push(String::new());
            continue;
        }
        let cur = out.last_mut().unwrap();
        if !cur.is_empty() {
            cur.push('\n');
        }
        cur.push_str(line);
    }
    // Empty parts are kept so attachment "part" indices stay aligned.
    out.into_iter().map(|p| p.trim_matches('\n').to_string()).collect()
}

fn birthday_of(s: &Session, person: Option<&str>, conv: &str) -> String {
    s.db.with_conn(|c| {
        let mut b = String::new();
        if let Some(p) = person {
            b = c.query_row("SELECT birthday FROM crm_people WHERE id=?1", [p], |r| r.get::<_, String>(0)).unwrap_or_default();
        }
        if b.is_empty() {
            if let Some(uid) = conv.strip_prefix("u_") {
                b = c.query_row("SELECT birthday FROM contacts WHERE id=?1", [uid], |r| r.get::<_, String>(0)).unwrap_or_default();
            }
        }
        b
    })
}

fn template_for(s: &Session, q: &store::Queued) -> Option<Value> {
    let id = q
        .template
        .clone()
        .or_else(|| s.db.with_conn(|c| store::job(c, &q.job)).ok().flatten().and_then(|j| j["templateId"].as_str().map(String::from)))
        .or_else(|| q.job.strip_prefix("manual:").map(String::from))?;
    s.db.with_conn(|c| store::template(c, &id)).ok().flatten()
}

/// Called periodically by the session loop.
pub fn tick(s: &Arc<Session>) {
    let now = crate::util::now_ms();
    if let Err(_e) = expand_due(s, now) {
        // Errors are not logged: they may contain message content.
    }
    // Drive and phone lookup use synchronous network facades. Keep them off
    // the async session loop (nested Runtime::block_on panics).
    let birthday_session = s.clone();
    tokio::task::spawn_blocking(move || birthday::tick(&birthday_session, now));
    calendar::tick(s, now);
    friend::tick(s, now);
    crate::pro2::drip_tick(s);
    if s.state.load(Ordering::Relaxed) != ONLINE {
        return;
    }
    relay::tick(s, now);
    report::flush(s);
    let (interval, cap) = settings(s);
    let last: i64 = s.db.kv_get("crm_last_send").and_then(|v| v.parse().ok()).unwrap_or(0);
    if now - last < interval * 1000 {
        return;
    }
    let midnight = to_ms(local(now).date().and_hms_opt(0, 0, 0).unwrap_or_default());
    let Ok(Some(q)) = s.db.with_conn(store::queue_next) else { return };
    if s.db.with_conn(|c| store::sent_since(c, midnight)) >= cap {
        if s.db.kv_get("crm_cap_hit").as_deref() != Some(&midnight.to_string()) {
            let _ = s.db.kv_set("crm_cap_hit", &midnight.to_string());
            report::send(s, &format!("⛔ Đã đạt giới hạn {} tin tự động/ngày. Phần còn lại sẽ gửi tiếp vào ngày mai.", cap));
        }
        return;
    }
    if q.kind == "birthday" && !q.day.is_empty() && s.db.with_conn(|c| store::birthday_sent(c, &q.conv, &q.day)) {
        let _ = s.db.with_conn(|c| store::queue_mark(c, q.id, 2, None, Some("Đã gửi chúc hôm nay, bỏ qua")));
        finish_run(s, &q);
        return;
    }
    let _ = s.db.kv_set("crm_last_send", &now.to_string());
    let res = match template_for(s, &q) {
        Some(t) => send_template(s, &t, &q.conv, &q.name, &birthday_of(s, q.person.as_deref(), &q.conv)),
        None => Err(anyhow!("Mẫu tin đã bị xoá")),
    };
    let _ = match res {
        Ok(mid) => s.db.with_conn(|c| store::queue_mark(c, q.id, 1, Some(&mid), None)),
        Err(e) => s.db.with_conn(|c| store::queue_mark(c, q.id, -1, None, Some(&e.to_string()))),
    };
    finish_run(s, &q);
    crate::events::emit(json!({"type": "crm_changed", "acc": s.id}));
}

/// When the last queued item of a run is processed, report the outcome.
fn finish_run(s: &Session, q: &store::Queued) {
    if s.db.with_conn(|c| store::run_pending(c, &q.job, &q.run_key)) > 0 {
        return;
    }
    let (ok, bad) = s.db.with_conn(|c| store::run_result(c, &q.job, &q.run_key));
    let title = match q.kind.as_str() {
        "birthday" => "🎂 Chúc mừng sinh nhật".to_string(),
        _ => s
            .db
            .with_conn(|c| store::job(c, &q.job))
            .ok()
            .flatten()
            .and_then(|j| j["name"].as_str().map(|n| format!("📅 Lịch \"{}\"", n)))
            .unwrap_or_else(|| "📤 Gửi ngay".to_string()),
    };
    let mut t = format!("{} — xong lúc {}\n✅ Đã gửi {}", title, local(crate::util::now_ms()).format("%H:%M %d/%m/%Y"), ok.len());
    if !ok.is_empty() {
        t.push_str(&format!(": {}", report::names(&ok)));
    }
    if !bad.is_empty() {
        t.push_str(&format!("\n❌ Lỗi/bỏ qua {}: {}", bad.len(), report::names(&bad)));
    }
    report::send(s, &t);
}

/// Queue a template for immediate (throttled) sending to explicit recipients.
/// `contacts` are roster keys or uids.
pub fn send_now(s: &Session, template_id: &str, convs: &[String], contacts: &[String]) -> Result<i64> {
    let key = format!("now-{}", crate::util::now_ms());
    let job = format!("manual:{}", template_id);
    let mut n = 0;
    let all = s.db.with_conn(store::recipients)?;
    for id in contacts {
        if let Some(c) = all.iter().find(|c| c["key"].as_str() == Some(id) || c["uid"].as_str() == Some(id)) {
            if c["optOut"].as_bool().unwrap_or(false) {
                continue;
            }
            let Some(conv) = c["conv"].as_str() else { continue };
            let t = Target { conv: conv.to_string(), person: c["personId"].as_str().map(String::from), name: c["name"].as_str().unwrap_or("").to_string() };
            if push(s, &job, &key, &t, "job", Some(template_id), "")? {
                n += 1;
            }
        }
    }
    for cv in convs {
        let t = Target { conv: cv.clone(), person: None, name: s.db.conv_title(cv) };
        if push(s, &job, &key, &t, "job", Some(template_id), "")? {
            n += 1;
        }
    }
    Ok(n)
}

/// Run a scheduled job right now (outside its schedule).
pub fn run_job_now(s: &Session, id: &str) -> Result<i64> {
    let job = s.db.with_conn(|c| store::job(c, id))?.ok_or_else(|| anyhow!("Không tìm thấy lịch"))?;
    let now = crate::util::now_ms();
    let key = format!("now-{}", now);
    let bday = job["kind"] == "birthday";
    let day = local(now).format("%Y-%m-%d").to_string();
    let mut n = 0;
    for t in targets(s, &job, now)? {
        if push(s, id, &key, &t, if bday { "birthday" } else { "job" }, None, if bday { &day } else { "" })? {
            n += 1;
        }
    }
    Ok(n)
}

/// Contacts with a birthday within the next `days` days (today included).
pub fn upcoming_birthdays(s: &Session, days: i64) -> Result<Vec<Value>> {
    let today = local(crate::util::now_ms()).date();
    let mut out = Vec::new();
    for mut c in birthday::birthday_people(s)? {
        if c["conv"].is_null() && !c["inRoster"].as_bool().unwrap_or(false) {
            continue;
        }
        let Some((d, m, y)) = parse_birthday(c["birthday"].as_str().unwrap_or("")) else { continue };
        for add in 0..=days {
            let date = today + CDuration::days(add);
            if date.month() == m && date.day() == d.min(days_in_month(date.year(), m)) {
                c["inDays"] = json!(add);
                c["date"] = json!(date.format("%d/%m/%Y").to_string());
                c["age"] = json!(y.map(|y| date.year() - y));
                out.push(c);
                break;
            }
        }
    }
    out.sort_by_key(|c| c["inDays"].as_i64().unwrap_or(0));
    Ok(out)
}

/// Validate + normalize a job definition coming from the UI and save it.
pub fn save_job(s: &Session, a: &Value) -> Result<Value> {
    let id = a["id"].as_str().filter(|x| !x.is_empty()).map(String::from).unwrap_or_else(|| crate::crypto::random_id("job_"));
    let name = a["name"].as_str().unwrap_or("").trim().to_string();
    let kind_ = a["kind"].as_str().unwrap_or("");
    if name.is_empty() {
        return Err(anyhow!("Nhập tên lịch gửi"));
    }
    if !KINDS.contains(&kind_) {
        return Err(anyhow!("Loại lịch không hợp lệ"));
    }
    let time = a["time"].as_str().unwrap_or("08:00").trim().to_string();
    let t = NaiveTime::parse_from_str(&time, "%H:%M").map_err(|_| anyhow!("Giờ gửi phải dạng HH:mm"))?;
    let time = format!("{:02}:{:02}", t.hour(), t.minute());
    let date = match kind_ {
        "once" | "yearly" => parse_date(a["date"].as_str().unwrap_or("")).ok_or_else(|| anyhow!("Ngày phải dạng DD/MM/YYYY"))?.format("%Y-%m-%d").to_string(),
        _ => String::new(),
    };
    let weekdays: Vec<i64> = a["weekdays"].as_array().map(|x| x.iter().filter_map(|v| v.as_i64()).filter(|v| (1..=7).contains(v)).collect()).unwrap_or_default();
    if kind_ == "weekly" && weekdays.is_empty() {
        return Err(anyhow!("Chọn ít nhất 1 ngày trong tuần"));
    }
    let mday = a["mday"].as_i64().unwrap_or(1).clamp(1, 31);
    let template_id = a["templateId"].as_str().unwrap_or("");
    if s.db.with_conn(|c| store::template(c, template_id))?.is_none() {
        return Err(anyhow!("Chọn mẫu tin"));
    }
    let targets = a.get("targets").cloned().unwrap_or(json!({}));
    let has_target = targets["allFriends"].as_bool().unwrap_or(false)
        || ["tags", "contacts", "convs"].iter().any(|k| targets[*k].as_array().map(|x| !x.is_empty()).unwrap_or(false));
    if !has_target && kind_ != "birthday" {
        return Err(anyhow!("Chọn người nhận"));
    }
    let enabled = a["enabled"].as_bool().unwrap_or(true);
    let wd = weekdays.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
    let probe = json!({"kind": kind_, "time": time, "date": date, "weekdays": weekdays, "mday": mday});
    let next = compute_next(&probe, crate::util::now_ms());
    if kind_ == "once" && next.is_none() {
        return Err(anyhow!("Thời điểm gửi đã qua"));
    }
    s.db.with_conn(|c| {
        c.execute(
            "INSERT INTO crm_jobs(id,name,kind,time,date,weekdays,mday,template_id,targets,enabled,next_run,created)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)
             ON CONFLICT(id) DO UPDATE SET name=excluded.name, kind=excluded.kind, time=excluded.time, date=excluded.date,
             weekdays=excluded.weekdays, mday=excluded.mday, template_id=excluded.template_id, targets=excluded.targets,
             enabled=excluded.enabled, next_run=excluded.next_run, is_deleted=0",
            rusqlite::params![id, name, kind_, time, date, wd, mday, template_id, targets.to_string(), enabled as i64, next, crate::util::now_ms()],
        )
    })?;
    Ok(s.db.with_conn(|c| store::job(c, &id))?.unwrap_or(Value::Null))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn schedules() {
        set_tz_offset(420);
        // 2026-12-10 00:00 local (+7) = 2026-12-09T17:00Z
        let base = to_ms(NaiveDate::from_ymd_opt(2026, 12, 10).unwrap().and_hms_opt(0, 0, 0).unwrap());
        let daily = json!({"kind": "daily", "time": "08:30"});
        let n = compute_next(&daily, base).unwrap();
        assert_eq!(local(n).format("%d/%m/%Y %H:%M").to_string(), "10/12/2026 08:30");
        let n2 = compute_next(&daily, n).unwrap();
        assert_eq!(local(n2).format("%d/%m/%Y %H:%M").to_string(), "11/12/2026 08:30");
        let weekly = json!({"kind": "weekly", "time": "09:00", "weekdays": [1]});
        assert_eq!(local(compute_next(&weekly, base).unwrap()).format("%d/%m/%Y").to_string(), "14/12/2026");
        let monthly = json!({"kind": "monthly", "time": "09:00", "mday": 31});
        assert_eq!(local(compute_next(&monthly, base).unwrap()).format("%d/%m/%Y").to_string(), "31/12/2026");
        let once = json!({"kind": "once", "time": "07:00", "date": "2026-12-09"});
        assert!(compute_next(&once, base).is_none());
        let yearly = json!({"kind": "yearly", "time": "07:00", "date": "2024-02-29"});
        assert_eq!(local(compute_next(&yearly, base).unwrap()).format("%d/%m/%Y").to_string(), "28/02/2027");
        assert_eq!(render("Chúc mừng sinh nhật {ten}, {tuoi} tuổi!", "Nguyễn Văn An", "10/12/1990", base), "Chúc mừng sinh nhật An, 36 tuổi!");
        assert_eq!(parse_birthday("05/03"), Some((5, 3, None)));
    }
}

#[cfg(test)]
mod rich_tests {
    use super::*;
    use crate::text::format::Span;
    #[test]
    fn render_rich_moves_spans() {
        // "Chào {ten} nhé" with "Chào" bold and "nhé" red
        let spans = vec![Span { s: 0, e: 4, t: "b".into(), v: None }, Span { s: 11, e: 14, t: "color".into(), v: Some("red".into()) }];
        let (b, sp) = render_rich("Chào {ten} nhé", &spans, "Nguyễn Văn An", "", 0);
        assert_eq!(b, "Chào An nhé");
        assert_eq!((sp[0].s, sp[0].e), (0, 4));
        assert_eq!((sp[1].s, sp[1].e), (8, 11));
        let (t, sp2) = trim_rich("  ab", &[Span { s: 2, e: 4, t: "i".into(), v: None }]);
        assert_eq!(t, "ab");
        assert_eq!((sp2[0].s, sp2[0].e), (0, 2));
        assert_eq!(split_parts("a\n---\n\nb"), vec!["a".to_string(), "b".to_string()]);
    }
}
