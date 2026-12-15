//! "Pro" helpers: cross-account inbox, 24 h unanswered report, per-conversation
//! notes & labels, and one-shot broadcast to many groups.

use crate::account_manager::AccountManager;
use crate::session::Session;
use anyhow::{anyhow, Result};
use serde_json::{json, Value};

pub const NOTE_PREFIX: &str = "cnote:";

/// Unread chats of every logged-in account, newest first, tagged with the account.
pub fn inbox(c: &AccountManager, limit: i64) -> Result<Value> {
    let mut all = Vec::new();
    for sess in c.sessions() {
        let label = sess.label.read().clone();
        for mut v in sess.db.unread_conversations(limit)? {
            v["acc"] = json!(sess.id);
            v["accLabel"] = json!(label);
            all.push(v);
        }
    }
    all.sort_by(|a, b| b["lastTs"].as_i64().cmp(&a["lastTs"].as_i64()));
    all.truncate(limit.clamp(1, 1000) as usize);
    Ok(json!(all))
}

/// Chats where the customer wrote last and nobody answered for `hours` (default 24 h),
/// looking back `days` (default 30), across every account.
pub fn unanswered(c: &AccountManager, hours: i64, days: i64, groups: bool) -> Result<Value> {
    let now = crate::util::now_ms();
    let older = now - hours.clamp(1, 24 * 30) * 3_600_000;
    let newer = now - days.clamp(1, 365) * 86_400_000;
    let mut all = Vec::new();
    for sess in c.sessions() {
        let label = sess.label.read().clone();
        for mut v in sess.db.unanswered(newer, older, groups, 500)? {
            v["acc"] = json!(sess.id);
            v["accLabel"] = json!(label);
            let waited = now - v["lastInTs"].as_i64().unwrap_or(now);
            v["waitHours"] = json!(waited / 3_600_000);
            all.push(v);
        }
    }
    // Longest wait first.
    all.sort_by(|a, b| a["lastInTs"].as_i64().cmp(&b["lastInTs"].as_i64()));
    Ok(json!(all))
}

// ---------------------------------------------------------------- notes & labels

fn clean_tags(v: &Value) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in v.as_array().cloned().unwrap_or_default() {
        let t = t.as_str().unwrap_or("").trim().chars().take(30).collect::<String>();
        if !t.is_empty() && !out.iter().any(|x| x.eq_ignore_ascii_case(&t)) {
            out.push(t);
        }
    }
    out.truncate(12);
    out
}

pub fn note_get(s: &Session, conv: &str) -> Value {
    s.db
        .kv_get(&format!("{NOTE_PREFIX}{conv}"))
        .and_then(|v| serde_json::from_str::<Value>(&v).ok())
        .unwrap_or_else(|| json!({"note": "", "tags": []}))
}

pub fn note_set(s: &Session, conv: &str, note: &str, tags: &Value) -> Result<Value> {
    if note.chars().count() > 4000 {
        return Err(anyhow!("Ghi chú tối đa 4000 ký tự"));
    }
    // Keep fields this call does not set (stage, AI labels).
    let mut v = note_get(s, conv);
    if !v.is_object() {
        v = json!({});
    }
    v["note"] = json!(note.trim());
    v["tags"] = json!(clean_tags(tags));
    v["updated"] = json!(crate::util::now_ms());
    s.db.kv_set(&format!("{NOTE_PREFIX}{conv}"), &v.to_string())?;
    Ok(v)
}

/// Sales pipeline stages a customer can be in.
pub const STAGES: &[&str] = &["Mới", "Đã trả lời", "Quan tâm", "Đang theo dõi", "Chốt đơn", "Từ chối"];

pub fn stage_set(s: &Session, conv: &str, stage: &str) -> Result<Value> {
    if !stage.is_empty() && !STAGES.contains(&stage) {
        return Err(anyhow!("Giai đoạn không hợp lệ"));
    }
    let mut v = note_get(s, conv);
    if !v.is_object() {
        v = json!({"note": "", "tags": []});
    }
    v["stage"] = json!(stage);
    v["stageAt"] = json!(crate::util::now_ms());
    s.db.kv_set(&format!("{NOTE_PREFIX}{conv}"), &v.to_string())?;
    Ok(v)
}

/// Customers per pipeline stage: [{stage, count, convs:[{id,title,ts}]}].
pub fn pipeline(s: &Session) -> Result<Value> {
    let rows: Vec<(String, String)> = s.db.with_db(|x| {
        let mut st = x.prepare("SELECT k, v FROM kv WHERE k LIKE 'cnote:%'")?;
        let v = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.filter_map(|r| r.ok()).collect();
        Ok(v)
    })?;
    let mut buckets: Vec<Vec<Value>> = vec![Vec::new(); STAGES.len()];
    for (k, v) in rows {
        let Ok(v) = serde_json::from_str::<Value>(&v) else { continue };
        let Some(i) = STAGES.iter().position(|x| Some(*x) == v["stage"].as_str()) else { continue };
        let conv = k.trim_start_matches(NOTE_PREFIX).to_string();
        let title = s.db.conv_title(&conv);
        buckets[i].push(json!({"id": conv, "title": title, "ts": v["stageAt"]}));
    }
    Ok(json!(STAGES
        .iter()
        .zip(buckets.into_iter())
        .map(|(st, mut l)| {
            l.sort_by_key(|x| -x["ts"].as_i64().unwrap_or(0));
            json!({"stage": st, "count": l.len(), "convs": l})
        })
        .collect::<Vec<_>>()))
}

/// Every label used in this account (for quick picking), most used first.
pub fn note_tags(s: &Session) -> Result<Value> {
    let rows: Vec<String> = s.db.with_db(|x| {
        let mut st = x.prepare("SELECT v FROM kv WHERE k LIKE 'cnote:%'")?;
        let v = st.query_map([], |r| r.get::<_, String>(0))?.filter_map(|r| r.ok()).collect();
        Ok(v)
    })?;
    let mut count: std::collections::HashMap<String, i64> = Default::default();
    for r in rows {
        if let Ok(v) = serde_json::from_str::<Value>(&r) {
            for t in clean_tags(&v["tags"]) {
                *count.entry(t).or_default() += 1;
            }
        }
    }
    let mut l: Vec<(String, i64)> = count.into_iter().collect();
    l.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    Ok(json!(l.into_iter().map(|x| json!({"tag": x.0, "count": x.1})).collect::<Vec<_>>()))
}

/// Conversations carrying a label (for filtering).
pub fn convs_with_tag(s: &Session, tag: &str) -> Result<Value> {
    let rows: Vec<(String, String)> = s.db.with_db(|x| {
        let mut st = x.prepare("SELECT k, v FROM kv WHERE k LIKE 'cnote:%'")?;
        let v = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.filter_map(|r| r.ok()).collect();
        Ok(v)
    })?;
    let mut out = Vec::new();
    for (k, v) in rows {
        let Ok(v) = serde_json::from_str::<Value>(&v) else { continue };
        if clean_tags(&v["tags"]).iter().any(|t| t.eq_ignore_ascii_case(tag)) {
            let conv = k.trim_start_matches(NOTE_PREFIX).to_string();
            if let Ok(Some(mut cv)) = s.db.conversation(&conv) {
                cv["note"] = v["note"].clone();
                cv["tags"] = v["tags"].clone();
                out.push(cv);
            }
        }
    }
    Ok(json!(out))
}

// ---------------------------------------------------------------- broadcast

/// One message to many chats: send now (through the rate-limited CRM queue) or schedule once.
/// Args: {text, convs:[..], when:"now"|"later", date:"DD/MM/YYYY", time:"HH:mm", name?}
pub fn broadcast(s: &Session, a: &Value) -> Result<Value> {
    // Messages: `parts` [{body, attach}] (several messages, each with files), or legacy `text`.
    // Each part: (plain text, WYSIWYG spans, files).
    let mut parts: Vec<(String, Vec<crate::text::format::Span>, Vec<Value>)> = a["parts"]
        .as_array()
        .map(|l| {
            l.iter()
                .map(|p| {
                    let spans: Vec<crate::text::format::Span> = serde_json::from_value(p["fmt"].clone()).unwrap_or_default();
                    let (b, sp) = crate::crm::trim_rich(p["body"].as_str().unwrap_or(""), &spans);
                    (b, sp, p["attach"].as_array().cloned().unwrap_or_default())
                })
                .collect()
        })
        .unwrap_or_default();
    if parts.is_empty() {
        parts.push((a["text"].as_str().unwrap_or("").trim().to_string(), vec![], vec![]));
    }
    parts.retain(|(b, _, at)| !b.is_empty() || !at.is_empty());
    if parts.is_empty() {
        return Err(anyhow!("Nhập nội dung tin hoặc chọn ảnh/tệp"));
    }
    if parts.len() > 10 {
        return Err(anyhow!("Tối đa 10 tin mỗi lần gửi"));
    }
    if parts.iter().any(|(b, _, _)| b.lines().any(|l| l.trim() == "---")) {
        return Err(anyhow!("Dòng \"---\" dùng để tách tin; hãy dùng nút Thêm tin"));
    }
    if parts.iter().any(|(b, _, _)| b.chars().count() > 5000) {
        return Err(anyhow!("Mỗi tin tối đa 5000 ký tự"));
    }
    let strs = |k: &str| -> Vec<String> { a["targets"][k].as_array().or(a[k].as_array()).map(|l| l.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default() };
    let convs = strs("convs");
    let contacts = strs("contacts");
    let tags = strs("tags");
    let all_friends = a["targets"]["allFriends"].as_bool().unwrap_or(false);
    if convs.is_empty() && contacts.is_empty() && tags.is_empty() && !all_friends {
        return Err(anyhow!("Chọn người nhận (bạn bè, nhóm hoặc nhãn)"));
    }
    if convs.len() + contacts.len() > 2000 {
        return Err(anyhow!("Tối đa 2000 người nhận mỗi lần"));
    }
    // Store files, tagging each with the message it belongs to.
    let mut items = Vec::new();
    for (i, (_, _, at)) in parts.iter().enumerate() {
        for it in at {
            let mut it = it.clone();
            it["part"] = json!(i);
            items.push(it);
        }
    }
    let mut attach = crate::api::store_attach(s, &items)?;
    // Formatting is kept as spans (shown exactly as typed), never as markup characters.
    for (i, (_, sp, _)) in parts.iter().enumerate() {
        attach.push(json!({"kind": "fmt", "part": i, "spans": sp}));
    }
    let body = parts.iter().map(|(b, _, _)| b.as_str()).collect::<Vec<_>>().join("\n---\n");
    let now_label = crate::crm::local(crate::util::now_ms()).format("%d/%m/%Y %H:%M").to_string();
    let name = a["name"].as_str().filter(|x| !x.trim().is_empty()).map(|x| x.trim().chars().take(60).collect()).unwrap_or_else(|| format!("Gửi hàng loạt {now_label}"));
    let tid = crate::crypto::random_id("tpl_");
    s.db.with_conn(|c| crate::crm::store::template_save(c, &tid, &name, &body, &json!(attach)))?;
    let targets = json!({"convs": convs, "contacts": contacts, "tags": tags, "allFriends": all_friends});
    let total = convs.len() + contacts.len();
    let when = a["when"].as_str().unwrap_or("now");
    let kind_ = match when {
        "later" | "once" => "once",
        "daily" | "weekly" | "monthly" => when,
        _ => "",
    };
    if !kind_.is_empty() {
        let job = json!({
            "name": name, "kind": kind_, "date": a["date"], "time": a["time"], "weekdays": a["weekdays"], "mday": a["mday"],
            "templateId": tid, "targets": targets, "enabled": true,
        });
        let r = crate::crm::save_job(s, &job)?;
        return Ok(json!({"scheduled": true, "job": r, "count": total}));
    }
    if tags.is_empty() && !all_friends {
        let n = crate::crm::send_now(s, &tid, &convs, &contacts)?;
        return Ok(json!({"scheduled": false, "queued": n}));
    }
    // Tags / all friends: resolve through a (disabled) job so the CRM recipient rules apply.
    let job = json!({"name": name, "kind": "daily", "time": "08:00", "templateId": tid, "targets": targets, "enabled": false});
    let r = crate::crm::save_job(s, &job)?;
    let n = crate::crm::run_job_now(s, r["id"].as_str().unwrap_or(""))?;
    Ok(json!({"scheduled": false, "queued": n}))
}

// ------------------------------------------------------------------ group members

/// Members of a group (from Zalo), with whether each is already a friend.
/// First Vietnamese mobile number in a text the sender wrote themselves.
pub fn extract_vn_phone(text: &str) -> Option<String> {
    let digits: Vec<(usize, char)> = text.char_indices().filter(|(_, c)| c.is_ascii_digit() || *c == '+').collect();
    let mut run = String::new();
    let mut last = 0usize;
    let check = |r: &str| -> Option<String> {
        let d: String = r.chars().filter(|c| c.is_ascii_digit()).collect();
        let d = if let Some(x) = d.strip_prefix("84") { if x.len() == 9 { format!("0{x}") } else { d.clone() } } else { d };
        if d.len() == 10 && d.starts_with('0') && matches!(d.as_bytes()[1], b'3' | b'5' | b'7' | b'8' | b'9') { Some(d) } else { None }
    };
    for (i, c) in digits {
        if i > last + 4 { if let Some(p) = check(&run) { return Some(p); } run.clear(); }
        run.push(c); last = i;
        if run.chars().filter(|c| c.is_ascii_digit()).count() > 11 { run.remove(0); }
    }
    check(&run)
}

pub fn group_members(s: &Session, gid: &str) -> Result<Value> {
    let mut r = s.remote_wait("group_members", json!({"gid": gid}))?;
    let friends: std::collections::HashSet<String> = s.db.with_db(|x| {
        let mut st = x.prepare("SELECT id FROM contacts WHERE is_friend=1")?;
        let v = st.query_map([], |r| r.get::<_, String>(0))?.filter_map(|r| r.ok()).collect();
        Ok(v)
    })?;
    // Multi-source phone enrichment (legitimate sources only): Zalo profile,
    // local contacts, CRM people, and a number the member themselves posted in
    // this group (signature / danh thiếp). A number Zalo hides and the member
    // never shared anywhere stays hidden — there is no lawful way around that.
    let mut known: std::collections::HashMap<String, (String, &'static str)> = std::collections::HashMap::new();
    let _ = s.db.with_db(|x| {
        if let Ok(mut st) = x.prepare("SELECT id, phone FROM contacts WHERE phone<>''") {
            if let Ok(rows) = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))) {
                for (id, ph) in rows.flatten() { known.entry(id).or_insert((ph, "Danh bạ")); }
            }
        }
        if let Ok(mut st) = x.prepare("SELECT uid, phone FROM crm_people WHERE uid IS NOT NULL AND phone<>'' AND is_deleted=0") {
            if let Ok(rows) = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))) {
                for (id, ph) in rows.flatten() { known.entry(id).or_insert((ph, "CRM")); }
            }
        }
        if let Ok(mut st) = x.prepare("SELECT sender_id, body FROM messages WHERE conv_id=?1 AND body LIKE '%0%' ORDER BY ts DESC LIMIT 4000") {
            if let Ok(rows) = st.query_map([gid], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))) {
                for (sid, body) in rows.flatten() {
                    if known.contains_key(&sid) { continue; }
                    if let Some(ph) = extract_vn_phone(&body) { known.insert(sid, (ph, "Tự gửi trong nhóm")); }
                }
            }
        }
        Ok(())
    });
    if let Some(l) = r["members"].as_array_mut() {
        for m in l.iter_mut() {
            let id = m["id"].as_str().unwrap_or("").to_string();
            let f = friends.contains(&id);
            m["friend"] = json!(f);
            if m["phone"].as_str().unwrap_or("").is_empty() {
                if let Some((ph, src)) = known.get(&id) {
                    m["phone"] = json!(ph);
                    m["phoneSource"] = json!(src);
                }
            } else if m["phoneSource"].as_str().unwrap_or("").is_empty() {
                m["phoneSource"] = json!("Hồ sơ Zalo");
            }
        }
    }
    if r["name"].as_str().unwrap_or("").is_empty() {
        r["name"] = json!(s.db.conv_title(gid));
    }
    Ok(r)
}

/// Excel list of a group's members.
pub fn group_members_xlsx(s: &Session, gid: &str, dest: &std::path::Path) -> Result<Value> {
    let r = group_members(s, gid)?;
    let name = r["name"].as_str().unwrap_or("Nhóm").to_string();
    let mut members: Vec<Value> = r["members"].as_array().cloned().unwrap_or_default();
    // Trưởng -> Phó -> thành viên, then by name; drop duplicate ids.
    let rank = |m: &Value| match m["role"].as_str().unwrap_or("") {
        r if r.contains("Trưởng") => 0,
        r if r.contains("Phó") => 1,
        _ => 2,
    };
    members.sort_by(|a, b| rank(a).cmp(&rank(b)).then(a["name"].as_str().unwrap_or("").cmp(b["name"].as_str().unwrap_or(""))));
    members.dedup_by(|a, b| a["id"] == b["id"] && !a["id"].as_str().unwrap_or("").is_empty());
    let with_phone = members.iter().filter(|m| !m["phone"].as_str().unwrap_or("").is_empty()).count();
    let rows: Vec<Vec<String>> = members
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let phone = m["phone"].as_str().unwrap_or("");
            vec![
                (i + 1).to_string(),
                {
                    let n = m["name"].as_str().unwrap_or("");
                    if n.is_empty() { m["id"].as_str().unwrap_or("").to_string() } else { n.to_string() }
                },
                // A hidden number stays hidden: Zalo does not return it, and
                // ZaLEHA does not work around the owner's privacy setting.
                if phone.is_empty() { "Ẩn số".to_string() } else { phone.to_string() },
                m["role"].as_str().unwrap_or("").to_string(),
                m["birthday"].as_str().unwrap_or("").to_string(),
                if m["friend"].as_bool().unwrap_or(false) { "Có" } else { "Không" }.to_string(),
                m["id"].as_str().unwrap_or("").to_string(),
                m["avatar"].as_str().unwrap_or("").to_string(),
                m["phoneSource"].as_str().unwrap_or("").to_string(),
            ]
        })
        .collect();
    let st = crate::export_xlsx::styles();
    let mut wb = rust_xlsxwriter::Workbook::new();
    let ws = wb.add_worksheet();
    ws.set_name("1. Thành viên nhóm")?;
    let company = format!("ZaLEHA — {}", s.label.read().clone());
    crate::export_xlsx::sheet(ws, &st, &company, &format!("Thành viên nhóm: {name}"),
        &format!("{} thành viên · {} người hiện số điện thoại · {} người ẩn số (Zalo không trả số đã ẩn).", rows.len(), with_phone, rows.len() - with_phone),
        &[("STT", 7.0), ("Họ tên", 30.0), ("Số điện thoại", 16.0), ("Vai trò", 14.0), ("Ngày sinh", 13.0), ("Bạn bè", 10.0), ("Mã Zalo", 22.0), ("Ảnh đại diện", 40.0), ("Nguồn SĐT", 18.0)], &rows)?;
    wb.save(dest)?;
    Ok(json!({"count": rows.len(), "withPhone": with_phone, "name": name}))
}

// ------------------------------------------------------------------ bulk friend requests

static BULK_STOP: once_cell::sync::Lazy<parking_lot::Mutex<std::collections::HashSet<String>>> = once_cell::sync::Lazy::new(Default::default);
static BULK_RUN: once_cell::sync::Lazy<parking_lot::Mutex<std::collections::HashSet<String>>> = once_cell::sync::Lazy::new(Default::default);

pub fn bulk_friend_stop(s: &Session) {
    BULK_STOP.lock().insert(s.id.clone());
}

pub fn bulk_friend_log(s: &Session) -> Value {
    s.db.kv_get("bulk_friend_log").and_then(|v| serde_json::from_str(&v).ok()).unwrap_or(json!([]))
}

/// Send friend requests to a list of phones and/or Zalo ids, slowly, in the background.
/// Progress: events {"type":"bulk_friend", acc, done, total, ok, fail, running}.
pub fn bulk_friend(s: &std::sync::Arc<Session>, a: &Value) -> Result<Value> {
    let raw = a["phones"].as_str().unwrap_or("");
    let mut phones: Vec<String> = Vec::new();
    for tok in raw.split(|c: char| c == '\n' || c == ',' || c == ';' || c == '\t') {
        let p = crate::crm::store::normalize_phone(tok);
        if p.len() >= 9 && !phones.contains(&p) {
            phones.push(p);
        }
    }
    let uids: Vec<String> = a["uids"].as_array().map(|l| l.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
    if phones.is_empty() && uids.is_empty() {
        return Err(anyhow!("Nhập ít nhất 1 số điện thoại hoặc chọn người"));
    }
    if phones.len() + uids.len() > 200 {
        return Err(anyhow!("Tối đa 200 người mỗi lượt (Zalo giới hạn lời mời kết bạn mỗi ngày)"));
    }
    let msg = a["msg"].as_str().unwrap_or("").trim().to_string();
    let msg = if msg.is_empty() { "Xin chào {ten}, mình kết bạn nhé!".to_string() } else { msg.chars().take(150).collect() };
    let delay = a["delaySec"].as_i64().unwrap_or(45).clamp(15, 600) as u64;
    if !BULK_RUN.lock().insert(s.id.clone()) {
        return Err(anyhow!("Đang có lượt kết bạn chạy, chờ xong hoặc bấm Dừng"));
    }
    BULK_STOP.lock().remove(&s.id);
    let total = phones.len() + uids.len();
    let me = s.clone();
    std::thread::spawn(move || {
        let mut targets: Vec<(String, String, String)> = uids.iter().map(|u| (String::new(), u.clone(), me.db.conv_title(&format!("u_{u}")))).collect();
        let mut fail = 0usize;
        let mut log: Vec<Value> = Vec::new();
        if !phones.is_empty() {
            match me.remote_wait("phones", json!({"phones": phones})) {
                Ok(v) => {
                    let found: Vec<Value> = v.as_array().cloned().unwrap_or_default();
                    for p in &phones {
                        match found.iter().find(|f| f["phone"].as_str() == Some(p.as_str())) {
                            Some(f) => targets.push((p.clone(), f["uid"].as_str().unwrap_or("").to_string(), f["name"].as_str().unwrap_or("").to_string())),
                            None => {
                                fail += 1;
                                log.push(json!({"phone": p, "ok": false, "text": "Không có Zalo hoặc ẩn tìm kiếm"}));
                            }
                        }
                    }
                }
                Err(e) => {
                    fail += phones.len();
                    log.push(json!({"ok": false, "text": format!("Không tra được số: {}", e.to_string().chars().take(80).collect::<String>())}));
                }
            }
        }
        let mut ok = 0usize;
        let mut done = fail;
        let ev = |done: usize, ok: usize, fail: usize, running: bool| {
            crate::events::emit(json!({"type": "bulk_friend", "acc": me.id, "done": done, "total": total, "ok": ok, "fail": fail, "running": running}));
        };
        ev(done, ok, fail, true);
        for (i, (phone, uid, name)) in targets.iter().enumerate() {
            if BULK_STOP.lock().contains(&me.id) {
                break;
            }
            let first = name.split_whitespace().last().unwrap_or("bạn");
            let text = msg.replace("{ten}", first).replace("{ho_ten}", name);
            let r = me.remote_wait("friendreq", json!({"uid": uid, "msg": text}));
            done += 1;
            match r {
                Ok(_) => {
                    ok += 1;
                    log.push(json!({"phone": phone, "name": name, "ok": true, "text": "Đã gửi lời mời"}));
                }
                Err(e) => {
                    fail += 1;
                    log.push(json!({"phone": phone, "name": name, "ok": false, "text": e.to_string().chars().take(80).collect::<String>()}));
                }
            }
            ev(done, ok, fail, true);
            if i + 1 < targets.len() {
                // Wait in small steps so "Dừng" reacts quickly.
                let jitter = (crate::util::now_ms() % 10) as u64;
                for _ in 0..(delay + jitter) {
                    if BULK_STOP.lock().contains(&me.id) {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_secs(1));
                }
            }
        }
        let mut all = bulk_friend_log(&me).as_array().cloned().unwrap_or_default();
        let ts = crate::util::now_ms();
        for mut l in log {
            l["ts"] = json!(ts);
            all.push(l);
        }
        let n = all.len();
        if n > 500 {
            all.drain(0..n - 500);
        }
        let _ = me.db.kv_set("bulk_friend_log", &Value::Array(all).to_string());
        BULK_RUN.lock().remove(&me.id);
        BULK_STOP.lock().remove(&me.id);
        ev(done, ok, fail, false);
    });
    Ok(json!({"total": total}))
}
