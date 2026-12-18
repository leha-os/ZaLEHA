//! CRM tables, stored inside each account's encrypted database.

use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

pub fn migrate(c: &Connection) -> Result<()> {
    c.execute_batch(
        "CREATE TABLE IF NOT EXISTS crm_contacts(contact_id TEXT PRIMARY KEY, tags TEXT NOT NULL DEFAULT '',
            note TEXT NOT NULL DEFAULT '', birthday TEXT NOT NULL DEFAULT '', opt_out INTEGER NOT NULL DEFAULT 0,
            updated INTEGER NOT NULL DEFAULT 0);
         CREATE TABLE IF NOT EXISTS crm_templates(id TEXT PRIMARY KEY, name TEXT NOT NULL, body TEXT NOT NULL,
            attach TEXT NOT NULL DEFAULT '[]', is_deleted INTEGER NOT NULL DEFAULT 0, updated INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS crm_jobs(id TEXT PRIMARY KEY, name TEXT NOT NULL, kind TEXT NOT NULL,
            time TEXT NOT NULL DEFAULT '08:00', date TEXT NOT NULL DEFAULT '', weekdays TEXT NOT NULL DEFAULT '',
            mday INTEGER NOT NULL DEFAULT 1, template_id TEXT NOT NULL, targets TEXT NOT NULL DEFAULT '{}',
            enabled INTEGER NOT NULL DEFAULT 1, next_run INTEGER, last_run INTEGER, is_deleted INTEGER NOT NULL DEFAULT 0,
            created INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS crm_queue(id INTEGER PRIMARY KEY AUTOINCREMENT, job_id TEXT NOT NULL, run_key TEXT NOT NULL,
            conv_id TEXT NOT NULL, contact_id TEXT, name TEXT NOT NULL DEFAULT '', status INTEGER NOT NULL DEFAULT 0,
            msg_id TEXT, error TEXT, created INTEGER NOT NULL, sent_at INTEGER, UNIQUE(job_id, run_key, conv_id));
         CREATE INDEX IF NOT EXISTS crm_queue_status ON crm_queue(status, id);",
    )?;
    Ok(())
}

pub fn template_json(r: &rusqlite::Row) -> rusqlite::Result<Value> {
    Ok(json!({
        "id": r.get::<_, String>(0)?, "name": r.get::<_, String>(1)?, "body": r.get::<_, String>(2)?,
        "attach": serde_json::from_str::<Value>(&r.get::<_, String>(3)?).unwrap_or(json!([])), "updated": r.get::<_, i64>(4)?,
    }))
}

pub fn templates(c: &Connection) -> Result<Vec<Value>> {
    let mut st = c.prepare("SELECT id,name,body,attach,updated FROM crm_templates WHERE is_deleted=0 ORDER BY updated DESC")?;
    let v = st.query_map([], template_json)?.collect::<Result<Vec<_>, _>>()?;
    Ok(v)
}

pub fn template(c: &Connection, id: &str) -> Result<Option<Value>> {
    Ok(c.query_row("SELECT id,name,body,attach,updated FROM crm_templates WHERE id=?1 AND is_deleted=0", [id], template_json).optional()?)
}

pub fn template_save(c: &Connection, id: &str, name: &str, body: &str, attach: &Value) -> Result<()> {
    c.execute(
        "INSERT INTO crm_templates(id,name,body,attach,updated) VALUES(?1,?2,?3,?4,?5)
         ON CONFLICT(id) DO UPDATE SET name=excluded.name, body=excluded.body, attach=excluded.attach, updated=excluded.updated, is_deleted=0",
        params![id, name, body, attach.to_string(), crate::util::now_ms()],
    )?;
    Ok(())
}

pub fn job_json(r: &rusqlite::Row) -> rusqlite::Result<Value> {
    Ok(json!({
        "id": r.get::<_, String>(0)?, "name": r.get::<_, String>(1)?, "kind": r.get::<_, String>(2)?,
        "time": r.get::<_, String>(3)?, "date": r.get::<_, String>(4)?,
        "weekdays": r.get::<_, String>(5)?.split(',').filter_map(|x| x.trim().parse::<i64>().ok()).collect::<Vec<_>>(),
        "mday": r.get::<_, i64>(6)?, "templateId": r.get::<_, String>(7)?,
        "targets": serde_json::from_str::<Value>(&r.get::<_, String>(8)?).unwrap_or(json!({})),
        "enabled": r.get::<_, i64>(9)? != 0, "nextRun": r.get::<_, Option<i64>>(10)?, "lastRun": r.get::<_, Option<i64>>(11)?,
    }))
}

pub const JOB_COLS: &str = "id,name,kind,time,date,weekdays,mday,template_id,targets,enabled,next_run,last_run";

pub fn jobs(c: &Connection) -> Result<Vec<Value>> {
    let mut st = c.prepare(&format!("SELECT {} FROM crm_jobs WHERE is_deleted=0 ORDER BY created DESC", JOB_COLS))?;
    let v = st.query_map([], job_json)?.collect::<Result<Vec<_>, _>>()?;
    Ok(v)
}

pub fn job(c: &Connection, id: &str) -> Result<Option<Value>> {
    Ok(c.query_row(&format!("SELECT {} FROM crm_jobs WHERE id=?1 AND is_deleted=0", JOB_COLS), [id], job_json).optional()?)
}

pub fn due_jobs(c: &Connection, now: i64) -> Result<Vec<Value>> {
    let mut st = c.prepare(&format!(
        "SELECT {} FROM crm_jobs WHERE is_deleted=0 AND enabled=1 AND next_run IS NOT NULL AND next_run<=?1",
        JOB_COLS
    ))?;
    let v = st.query_map([now], job_json)?.collect::<Result<Vec<_>, _>>()?;
    Ok(v)
}

/// Everyone the CRM can address: roster people (imported/manual, matched or not)
/// plus Zalo friends not yet in the roster. Birthday prefers the roster value.
pub fn recipients(c: &Connection) -> Result<Vec<Value>> {
    let mut out = Vec::new();
    let mut st = c.prepare(
        "SELECT p.id, p.name, p.phone, p.birthday, ct.birthday, p.segment, p.tags, p.note, p.opt_out, p.uid, p.zalo_name,
                p.match_status, ct.id IS NOT NULL, ct.conv_id, ct.avatar
         FROM crm_people p LEFT JOIN contacts ct ON ct.id=p.uid WHERE p.is_deleted=0",
    )?;
    let rows = st.query_map([], |r| {
        let bday: String = r.get(3)?;
        let zb: Option<String> = r.get(4)?;
        let uid: Option<String> = r.get(9)?;
        let conv: Option<String> = r.get(13)?;
        let segment: String = r.get(5)?;
        let mut tags = split_tags(&r.get::<_, String>(6)?);
        if !segment.is_empty() {
            tags.push(crate::text::normalize::fold(&segment));
        }
        Ok(json!({
            "key": r.get::<_, String>(0)?, "personId": r.get::<_, String>(0)?, "name": r.get::<_, String>(1)?,
            "phone": r.get::<_, String>(2)?, "birthday": if bday.is_empty() { zb.unwrap_or_default() } else { bday },
            "segment": segment, "tags": split_tags(&r.get::<_, String>(6)?), "filterTags": tags, "note": r.get::<_, String>(7)?,
            "optOut": r.get::<_, i64>(8)? != 0, "uid": uid, "zaloName": r.get::<_, String>(10)?,
            "match": r.get::<_, i64>(11)?, "friend": r.get::<_, bool>(12)?, "inRoster": true,
            "conv": conv.or_else(|| uid.as_ref().map(|u| format!("u_{}", u))), "avatar": r.get::<_, Option<String>>(14)?.unwrap_or_default(),
        }))
    })?;
    out.extend(rows.filter_map(|r| r.ok()));
    let mut st = c.prepare(
        "SELECT ct.id, ct.name, ct.phone, ct.birthday, ct.conv_id, ct.avatar FROM contacts ct
         WHERE (ct.is_friend=1 OR ct.birthday<>'') AND ct.id NOT IN (SELECT uid FROM crm_people WHERE uid IS NOT NULL AND is_deleted=0)",
    )?;
    let rows = st.query_map([], |r| {
        let id: String = r.get(0)?;
        Ok(json!({
            "key": format!("f_{}", id), "personId": null, "name": r.get::<_, String>(1)?, "phone": r.get::<_, String>(2)?,
            "birthday": r.get::<_, String>(3)?, "segment": "", "tags": [], "filterTags": [], "note": "", "optOut": false,
            "uid": id.clone(), "zaloName": r.get::<_, String>(1)?, "match": 1, "friend": true, "inRoster": false,
            "conv": r.get::<_, Option<String>>(4)?.unwrap_or_else(|| format!("u_{}", id)), "avatar": r.get::<_, String>(5)?,
        }))
    })?;
    out.extend(rows.filter_map(|r| r.ok()));
    for v in out.iter_mut() {
        v["id"] = v["key"].clone();
    }
    out.sort_by_key(|v| crate::text::normalize::fold(v["name"].as_str().unwrap_or("")));
    Ok(out)
}

/// Filtered recipients for the UI. `view`: all | roster | unmatched | friends
pub fn contacts(c: &Connection, q: &str, tag: &str) -> Result<Vec<Value>> {
    people_view(c, q, tag, "all")
}

pub fn people_view(c: &Connection, q: &str, tag: &str, view: &str) -> Result<Vec<Value>> {
    let qf = crate::text::normalize::fold(q.trim());
    let qd: String = q.chars().filter(|c| c.is_ascii_digit()).collect();
    let tag = crate::text::normalize::fold(tag.trim());
    Ok(recipients(c)?
        .into_iter()
        .filter(|v| match view {
            "roster" => v["inRoster"].as_bool().unwrap_or(false),
            "unmatched" => v["inRoster"].as_bool().unwrap_or(false) && v["uid"].is_null(),
            "friends" => !v["inRoster"].as_bool().unwrap_or(true),
            _ => true,
        })
        .filter(|v| {
            qf.is_empty()
                || crate::text::normalize::fold(v["name"].as_str().unwrap_or("")).contains(&qf)
                || (!qd.is_empty() && normalize_phone(v["phone"].as_str().unwrap_or("")).contains(&qd))
        })
        .filter(|v| tag.is_empty() || v["filterTags"].as_array().map(|a| a.iter().any(|t| t.as_str() == Some(tag.as_str()))).unwrap_or(false))
        .collect())
}

/// "+84 912 345 678" / "84912345678" / "0912.345.678" -> "0912345678"
pub fn normalize_phone(p: &str) -> String {
    let d: String = p.chars().filter(|c| c.is_ascii_digit()).collect();
    if let Some(r) = d.strip_prefix("84") {
        if r.len() >= 9 {
            return format!("0{}", r);
        }
    }
    if d.len() == 9 && !d.starts_with('0') {
        return format!("0{}", d);
    }
    d
}

pub struct PersonInput {
    pub id: Option<String>,
    pub name: String,
    pub phone: String,
    pub birthday: String,
    pub segment: String,
    pub tags: Vec<String>,
    pub note: String,
    pub opt_out: bool,
    pub uid: Option<String>,
}

/// Insert or update a roster person (matched by id, then phone, then uid). Returns (id, created).
pub fn person_upsert(c: &Connection, p: &PersonInput) -> Result<(String, bool)> {
    let now = crate::util::now_ms();
    let norm = normalize_phone(&p.phone);
    let existing: Option<String> = match &p.id {
        Some(id) => Some(id.clone()),
        None => {
            let by_phone = if norm.is_empty() {
                None
            } else {
                c.query_row("SELECT id FROM crm_people WHERE phone_norm=?1 AND is_deleted=0", [&norm], |r| r.get(0)).optional()?
            };
            match (by_phone, &p.uid) {
                (Some(x), _) => Some(x),
                (None, Some(u)) => c.query_row("SELECT id FROM crm_people WHERE uid=?1 AND is_deleted=0", [u], |r| r.get(0)).optional()?,
                _ => None,
            }
        }
    };
    let tags = split_tags(&p.tags.join(",")).join(",");
    match existing {
        Some(id) => {
            c.execute(
                "UPDATE crm_people SET name=?2, phone=?3, phone_norm=?4, birthday=?5, segment=?6, tags=?7, note=?8, opt_out=?9,
                 uid=COALESCE(?10, uid), match_status=CASE WHEN ?10 IS NOT NULL THEN MAX(match_status,1) ELSE match_status END,
                 is_deleted=0, updated=?11 WHERE id=?1",
                params![id, p.name, p.phone, norm, p.birthday, p.segment, tags, p.note, p.opt_out as i64, p.uid, now],
            )?;
            Ok((id, false))
        }
        None => {
            let id = crate::crypto::random_id("p_");
            c.execute(
                "INSERT INTO crm_people(id,name,phone,phone_norm,birthday,segment,tags,note,opt_out,uid,match_status,created,updated)
                 VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?12)",
                params![id, p.name, p.phone, norm, p.birthday, p.segment, tags, p.note, p.opt_out as i64, p.uid, if p.uid.is_some() { 1 } else { 0 }, now],
            )?;
            Ok((id, true))
        }
    }
}

pub fn set_match(c: &Connection, id: &str, uid: Option<&str>, zalo_name: &str, status: i64) -> Result<()> {
    c.execute(
        "UPDATE crm_people SET uid=COALESCE(?2,uid), zalo_name=CASE WHEN ?3<>'' THEN ?3 ELSE zalo_name END, match_status=?4, updated=?5 WHERE id=?1",
        params![id, uid, zalo_name, status, crate::util::now_ms()],
    )?;
    Ok(())
}

pub fn segments(c: &Connection) -> Result<Vec<String>> {
    let mut st = c.prepare("SELECT DISTINCT segment FROM crm_people WHERE segment<>'' AND is_deleted=0 ORDER BY segment")?;
    let v = st.query_map([], |r| r.get::<_, String>(0))?.filter_map(|r| r.ok()).collect();
    Ok(v)
}

pub fn split_tags(s: &str) -> Vec<String> {
    let mut v: Vec<String> = s.split(',').map(|t| t.trim().to_lowercase()).filter(|t| !t.is_empty()).collect();
    v.sort();
    v.dedup();
    v
}

pub fn all_tags(c: &Connection) -> Result<Vec<String>> {
    let mut st = c.prepare("SELECT tags FROM crm_people WHERE tags<>'' AND is_deleted=0")?;
    let mut all: Vec<String> = st.query_map([], |r| r.get::<_, String>(0))?.filter_map(|r| r.ok()).flat_map(|t| split_tags(&t)).collect();
    all.sort();
    all.dedup();
    Ok(all)
}

pub struct QueueItem<'a> {
    pub job: &'a str,
    pub run_key: &'a str,
    pub conv: &'a str,
    pub person: Option<&'a str>,
    pub name: &'a str,
    pub kind: &'a str,
    pub template: Option<&'a str>,
    pub day: &'a str,
}

pub fn queue_push(c: &Connection, q: &QueueItem) -> Result<bool> {
    Ok(c.execute(
        "INSERT OR IGNORE INTO crm_queue(job_id,run_key,conv_id,contact_id,person_id,name,kind,template_id,day,created)
         VALUES(?1,?2,?3,?4,?4,?5,?6,?7,?8,?9)",
        params![q.job, q.run_key, q.conv, q.person, q.name, q.kind, q.template, q.day, crate::util::now_ms()],
    )? > 0)
}

pub struct Queued {
    pub id: i64,
    pub job: String,
    pub run_key: String,
    pub conv: String,
    pub person: Option<String>,
    pub name: String,
    pub kind: String,
    pub template: Option<String>,
    pub day: String,
}

pub fn queue_next(c: &Connection) -> Result<Option<Queued>> {
    Ok(c.query_row(
        "SELECT id,job_id,run_key,conv_id,person_id,name,kind,template_id,day FROM crm_queue WHERE status=0 ORDER BY id LIMIT 1",
        [],
        |r| {
            Ok(Queued {
                id: r.get(0)?,
                job: r.get(1)?,
                run_key: r.get(2)?,
                conv: r.get(3)?,
                person: r.get(4)?,
                name: r.get(5)?,
                kind: r.get(6)?,
                template: r.get(7)?,
                day: r.get(8)?,
            })
        },
    )
    .optional()?)
}

pub fn queue_mark(c: &Connection, id: i64, status: i64, msg: Option<&str>, err: Option<&str>) -> Result<()> {
    c.execute(
        "UPDATE crm_queue SET status=?2, msg_id=?3, error=?4, sent_at=?5 WHERE id=?1",
        params![id, status, msg, err, crate::util::now_ms()],
    )?;
    Ok(())
}

/// A birthday greeting already went to this conversation on this day.
pub fn birthday_sent(c: &Connection, conv: &str, day: &str) -> bool {
    c.query_row("SELECT 1 FROM crm_queue WHERE kind='birthday' AND status=1 AND conv_id=?1 AND day=?2", params![conv, day], |_| Ok(()))
        .optional()
        .ok()
        .flatten()
        .is_some()
}

pub fn run_pending(c: &Connection, job: &str, run_key: &str) -> i64 {
    c.query_row("SELECT COUNT(*) FROM crm_queue WHERE status=0 AND job_id=?1 AND run_key=?2", params![job, run_key], |r| r.get(0)).unwrap_or(0)
}

/// (sent names, failed names with reason) of one run.
pub fn run_result(c: &Connection, job: &str, run_key: &str) -> (Vec<String>, Vec<String>) {
    let mut ok = Vec::new();
    let mut bad = Vec::new();
    if let Ok(mut st) = c.prepare("SELECT name, status, COALESCE(error,'') FROM crm_queue WHERE job_id=?1 AND run_key=?2 ORDER BY id") {
        if let Ok(rows) = st.query_map(params![job, run_key], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?))) {
            for (n, s, e) in rows.flatten() {
                match s {
                    1 => ok.push(n),
                    -1 | 2 => bad.push(format!("{} ({})", n, e)),
                    _ => {}
                }
            }
        }
    }
    (ok, bad)
}

pub fn sent_since(c: &Connection, since: i64) -> i64 {
    c.query_row("SELECT COUNT(*) FROM crm_queue WHERE status=1 AND sent_at>=?1", [since], |r| r.get(0)).unwrap_or(0)
}

pub fn log(c: &Connection, limit: i64) -> Result<Vec<Value>> {
    let mut st = c.prepare(
        "SELECT q.id, q.job_id, COALESCE(j.name, CASE q.kind WHEN 'birthday' THEN 'Chúc mừng sinh nhật' WHEN 'relay' THEN 'Trả lời tự động' ELSE '' END),
                q.conv_id, q.name, q.status, q.error, q.created, q.sent_at, q.kind, COALESCE(t.name,'')
         FROM crm_queue q LEFT JOIN crm_jobs j ON j.id=q.job_id
         LEFT JOIN crm_templates t ON t.id=COALESCE(q.template_id, j.template_id) ORDER BY q.id DESC LIMIT ?1",
    )?;
    let v = st
        .query_map([limit], |r| {
            Ok(json!({
                "id": r.get::<_, i64>(0)?, "job": r.get::<_, String>(1)?, "jobName": r.get::<_, String>(2)?,
                "conv": r.get::<_, String>(3)?, "name": r.get::<_, String>(4)?, "status": r.get::<_, i64>(5)?,
                "error": r.get::<_, Option<String>>(6)?, "created": r.get::<_, i64>(7)?, "sentAt": r.get::<_, Option<i64>>(8)?,
                "kind": r.get::<_, String>(9)?, "template": r.get::<_, String>(10)?,
            }))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(v)
}

pub fn pending_count(c: &Connection) -> i64 {
    c.query_row("SELECT COUNT(*) FROM crm_queue WHERE status=0", [], |r| r.get(0)).unwrap_or(0)
}

/// v3: CRM people roster (imported/manual), birthday approval batches, relay log.
pub fn migrate_v3(c: &Connection) -> Result<()> {
    c.execute_batch(
        "CREATE TABLE IF NOT EXISTS crm_people(id TEXT PRIMARY KEY, name TEXT NOT NULL, phone TEXT NOT NULL DEFAULT '',
            phone_norm TEXT NOT NULL DEFAULT '', birthday TEXT NOT NULL DEFAULT '', segment TEXT NOT NULL DEFAULT '',
            tags TEXT NOT NULL DEFAULT '', note TEXT NOT NULL DEFAULT '', opt_out INTEGER NOT NULL DEFAULT 0,
            uid TEXT, zalo_name TEXT NOT NULL DEFAULT '', match_status INTEGER NOT NULL DEFAULT 0,
            is_deleted INTEGER NOT NULL DEFAULT 0, created INTEGER NOT NULL, updated INTEGER NOT NULL);
         CREATE INDEX IF NOT EXISTS crm_people_phone ON crm_people(phone_norm);
         CREATE INDEX IF NOT EXISTS crm_people_uid ON crm_people(uid);
         ALTER TABLE crm_queue ADD COLUMN kind TEXT NOT NULL DEFAULT 'job';
         ALTER TABLE crm_queue ADD COLUMN template_id TEXT;
         ALTER TABLE crm_queue ADD COLUMN person_id TEXT;
         ALTER TABLE crm_queue ADD COLUMN day TEXT NOT NULL DEFAULT '';
         CREATE TABLE IF NOT EXISTS crm_bday_batch(day TEXT PRIMARY KEY, status TEXT NOT NULL DEFAULT 'pending',
            created INTEGER NOT NULL, decided_at INTEGER, note TEXT NOT NULL DEFAULT '');
         CREATE TABLE IF NOT EXISTS crm_bday_items(day TEXT NOT NULL, key TEXT NOT NULL, person_id TEXT, conv TEXT,
            name TEXT NOT NULL, include INTEGER NOT NULL DEFAULT 1, reason TEXT NOT NULL DEFAULT '', PRIMARY KEY(day, key));
         CREATE TABLE IF NOT EXISTS relay_log(id INTEGER PRIMARY KEY AUTOINCREMENT, conv TEXT NOT NULL, sender_id TEXT NOT NULL,
            sender_name TEXT NOT NULL, preview TEXT NOT NULL, msg_id TEXT, msg_ts INTEGER NOT NULL,
            forwarded INTEGER NOT NULL DEFAULT 0, auto_replied INTEGER NOT NULL DEFAULT 0, error TEXT, created INTEGER NOT NULL);
         CREATE INDEX IF NOT EXISTS relay_pending ON relay_log(forwarded, id);",
    )?;
    // Move v2 per-friend CRM data into the roster.
    let now = crate::util::now_ms();
    c.execute(
        "INSERT OR IGNORE INTO crm_people(id,name,phone,phone_norm,birthday,tags,note,opt_out,uid,zalo_name,match_status,created,updated)
         SELECT 'p_'||ct.id, ct.name, ct.phone, ct.phone, x.birthday, x.tags, x.note, x.opt_out, ct.id, ct.name, 1, ?1, ?1
         FROM crm_contacts x JOIN contacts ct ON ct.id=x.contact_id",
        [now],
    )?;
    Ok(())
}
