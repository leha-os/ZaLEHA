//! Pro pack 2.15: My Documents cloud vault (WebDAV, encrypted chunks),
//! drip sequences, group-admin stats, OCR/translate/voice-summary,
//! webhooks, duplicate-customer merge, per-conversation lock, audit log.

use crate::protocol::RemoteMessage;
use crate::session::Session;
use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use std::sync::Arc;

fn cfg(s: &Session, key: &str, defaults: Value) -> Value {
    let mut v = s.db.kv_get(key).and_then(|x| serde_json::from_str::<Value>(&x).ok()).unwrap_or(json!({}));
    if let Some(d) = defaults.as_object() {
        for (k, dv) in d {
            if v.get(k).is_none() { v[k] = dv.clone(); }
        }
    }
    v
}
fn save_cfg(s: &Session, key: &str, defaults: Value, a: &Value) -> Result<Value> {
    let mut c = cfg(s, key, defaults);
    if let Some(o) = a.as_object() {
        for (k, v) in o {
            if k != "acc" { c[k] = v.clone(); }
        }
    }
    s.db.kv_set(key, &c.to_string())?;
    Ok(c)
}

// ---------------------------------------------------------------- audit (11)
pub fn audit(s: &Session, actor: &str, action: &str, conv: &str, detail: &str, ok: bool) {
    s.db.audit(actor, action, conv, detail, ok);
}
pub fn audit_list(s: &Session) -> Value {
    json!({"items": s.db.audit_list(300)})
}

// ------------------------------------------------------- per-conv lock (11)
pub fn conv_lock_set(s: &Session, conv: &str, pin: &str) -> Result<Value> {
    if pin.is_empty() {
        s.db.kv_del(&format!("conv_lock_{conv}"))?;
        audit(s, "user", "conv.unlock_remove", conv, "", true);
        return Ok(json!({"locked": false}));
    }
    if pin.len() < 4 { return Err(anyhow!("PIN tối thiểu 4 ký tự")); }
    s.db.kv_set(&format!("conv_lock_{conv}"), &crate::crypto::hash_pin(pin))?;
    audit(s, "user", "conv.lock_set", conv, "", true);
    Ok(json!({"locked": true}))
}
pub fn conv_lock_state(s: &Session, conv: &str) -> Value {
    json!({"locked": s.db.kv_get(&format!("conv_lock_{conv}")).is_some()})
}
pub fn conv_unlock(s: &Session, conv: &str, pin: &str) -> Result<Value> {
    let stored = s.db.kv_get(&format!("conv_lock_{conv}")).ok_or_else(|| anyhow!("Hội thoại này không khoá"))?;
    if crate::crypto::verify_pin(pin, &stored) {
        Ok(json!({"ok": true}))
    } else {
        audit(s, "user", "conv.unlock_fail", conv, "", false);
        Err(anyhow!("PIN không đúng"))
    }
}

// ---------------------------------------------------------------- drip (4)
fn drip_defaults() -> Value { json!({"seqs": []}) }
pub fn drip_cfg(s: &Session) -> Value { cfg(s, "drip_cfg", drip_defaults()) }
pub fn drip_save(s: &Session, a: &Value) -> Result<Value> {
    let v = save_cfg(s, "drip_cfg", drip_defaults(), a)?;
    audit(s, "user", "drip.save", "", &format!("{} chuỗi", v["seqs"].as_array().map(|x| x.len()).unwrap_or(0)), true);
    Ok(v)
}
pub fn drip_enroll(s: &Session, conv: &str, seq_id: &str) -> Result<Value> {
    let c = drip_cfg(s);
    let seq = c["seqs"].as_array().cloned().unwrap_or_default().into_iter()
        .find(|x| x["id"].as_str() == Some(seq_id)).ok_or_else(|| anyhow!("Không thấy chuỗi drip"))?;
    let first_delay_h = seq["steps"].as_array().and_then(|x| x.first()).map(|x| x["delayHours"].as_f64().unwrap_or(0.0)).unwrap_or(0.0);
    let next = crate::util::now_ms() + (first_delay_h * 3_600_000.0) as i64;
    s.db.with_db(|x| {
        x.execute("INSERT INTO drip_enroll(conv_id,seq_id,step,next_at,status) VALUES(?1,?2,0,?3,'active')
                   ON CONFLICT(conv_id,seq_id) DO UPDATE SET step=0,next_at=?3,status='active'",
                  rusqlite::params![conv, seq_id, next])?;
        Ok(())
    })?;
    audit(s, "user", "drip.enroll", conv, seq_id, true);
    Ok(json!({"ok": true, "nextAt": next}))
}
pub fn drip_stop(s: &Session, conv: &str) -> Result<Value> {
    s.db.with_db(|x| { x.execute("UPDATE drip_enroll SET status='stopped' WHERE conv_id=?1 AND status='active'", [conv])?; Ok(()) })?;
    Ok(json!({"ok": true}))
}
pub fn drip_list(s: &Session) -> Value {
    let rows = s.db.with_db(|x| {
        let mut st = x.prepare("SELECT conv_id,seq_id,step,next_at,status FROM drip_enroll ORDER BY next_at LIMIT 200")?;
        let v = st.query_map([], |r| Ok(json!({"conv": r.get::<_, String>(0)?, "seq": r.get::<_, String>(1)?,
            "step": r.get::<_, i64>(2)?, "nextAt": r.get::<_, i64>(3)?, "status": r.get::<_, String>(4)?})))?
            .filter_map(|r| r.ok()).collect::<Vec<_>>();
        Ok(v)
    }).unwrap_or_default();
    json!({"cfg": drip_cfg(s), "enrollments": rows})
}
/// Called from the 5s tick: send due drip steps, advance or finish.
pub fn drip_tick(s: &Arc<Session>) {
    let now = crate::util::now_ms();
    let due: Vec<(String, String, i64)> = s.db.with_db(|x| {
        let mut st = x.prepare("SELECT conv_id,seq_id,step FROM drip_enroll WHERE status='active' AND next_at<=?1 LIMIT 5")?;
        let v = st.query_map([now], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?)))?
            .filter_map(|r| r.ok()).collect();
        Ok(v)
    }).unwrap_or_default();
    if due.is_empty() { return; }
    let c = drip_cfg(s);
    let seqs = c["seqs"].as_array().cloned().unwrap_or_default();
    for (conv, seq_id, step) in due {
        let Some(seq) = seqs.iter().find(|x| x["id"].as_str() == Some(seq_id.as_str())) else {
            let _ = s.db.with_db(|x| { x.execute("UPDATE drip_enroll SET status='stopped' WHERE conv_id=?1 AND seq_id=?2", rusqlite::params![conv, seq_id])?; Ok(()) });
            continue;
        };
        let steps = seq["steps"].as_array().cloned().unwrap_or_default();
        let Some(st) = steps.get(step as usize) else {
            let _ = s.db.with_db(|x| { x.execute("UPDATE drip_enroll SET status='done' WHERE conv_id=?1 AND seq_id=?2", rusqlite::params![conv, seq_id])?; Ok(()) });
            continue;
        };
        let text = st["text"].as_str().unwrap_or("").to_string();
        if !text.is_empty() {
            let _ = s.send_text(&conv, &text, None);
            audit(s, "drip", "drip.send", &conv, &format!("{seq_id} bước {}", step + 1), true);
        }
        let next_step = step + 1;
        if (next_step as usize) >= steps.len() {
            let _ = s.db.with_db(|x| { x.execute("UPDATE drip_enroll SET status='done',step=?3 WHERE conv_id=?1 AND seq_id=?2", rusqlite::params![conv, seq_id, next_step])?; Ok(()) });
        } else {
            let dh = steps[next_step as usize]["delayHours"].as_f64().unwrap_or(24.0);
            let next = now + (dh * 3_600_000.0) as i64;
            let _ = s.db.with_db(|x| { x.execute("UPDATE drip_enroll SET step=?3,next_at=?4 WHERE conv_id=?1 AND seq_id=?2", rusqlite::params![conv, seq_id, next_step, next])?; Ok(()) });
        }
    }
}
/// Customer replied: stop their drip (unless the sequence says keep going).
pub fn drip_on_reply(s: &Session, conv: &str) {
    let c = drip_cfg(s);
    let stop_ids: Vec<String> = c["seqs"].as_array().cloned().unwrap_or_default().iter()
        .filter(|x| x["stopOnReply"].as_bool().unwrap_or(true))
        .filter_map(|x| x["id"].as_str().map(String::from)).collect();
    for id in stop_ids {
        let _ = s.db.with_db(|x| {
            let n = x.execute("UPDATE drip_enroll SET status='replied' WHERE conv_id=?1 AND seq_id=?2 AND status='active'", rusqlite::params![conv, id])?;
            if n > 0 { s.db.audit("drip", "drip.stop_reply", conv, &id, true); }
            Ok(())
        });
    }
}

// ---------------------------------------------------------- group admin (5)
pub fn group_stats(s: &Session, conv: &str, days: i64) -> Result<Value> {
    let since = crate::util::now_ms() - days.max(1) * 86_400_000;
    let members = crate::pro::group_members(s, conv)?;
    let counts: std::collections::HashMap<String, (i64, i64)> = s.db.with_db(|x| {
        let mut st = x.prepare("SELECT sender_id, COUNT(*), MAX(ts) FROM messages WHERE conv_id=?1 AND ts>=?2 GROUP BY sender_id")?;
        let v = st.query_map(rusqlite::params![conv, since], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?)))?
            .filter_map(|r| r.ok()).map(|(a, b, c)| (a, (b, c))).collect();
        Ok(v)
    })?;
    let mut rows: Vec<Value> = members["members"].as_array().cloned().unwrap_or_default().into_iter().map(|mut m| {
        let id = m["id"].as_str().unwrap_or("").to_string();
        let (n, last) = counts.get(&id).cloned().unwrap_or((0, 0));
        m["msgCount"] = json!(n);
        m["lastTs"] = json!(last);
        m["silent"] = json!(n == 0);
        m
    }).collect();
    rows.sort_by_key(|m| m["msgCount"].as_i64().unwrap_or(0));
    let silent = rows.iter().filter(|m| m["silent"].as_bool().unwrap_or(false)).count();
    Ok(json!({"name": members["name"], "days": days, "total": rows.len(), "silent": silent, "members": rows}))
}
pub fn group_poll_xlsx(s: &Session, conv: &str, dest: &std::path::Path) -> Result<Value> {
    let polls: Vec<Value> = s.db.with_db(|x| {
        let mut st = x.prepare("SELECT p.question, p.options, v.opt, v.user_id FROM polls p LEFT JOIN poll_votes v ON v.poll_id=p.id WHERE p.conv_id=?1")?;
        let v = st.query_map([conv], |r| Ok(json!({"q": r.get::<_, String>(0)?, "opts": r.get::<_, String>(1)?,
            "opt": r.get::<_, Option<i64>>(2)?, "user": r.get::<_, Option<String>>(3)?})))?
            .filter_map(|r| r.ok()).collect();
        Ok(v)
    })?;
    let mut rows: Vec<Vec<String>> = Vec::new();
    for p in &polls {
        let opts: Vec<Value> = serde_json::from_str(p["opts"].as_str().unwrap_or("[]")).unwrap_or_default();
        let opt_text = p["opt"].as_i64().and_then(|i| opts.get(i as usize)).map(|o| {
            o.as_str().map(String::from).unwrap_or_else(|| o["text"].as_str().unwrap_or("").to_string())
        }).unwrap_or_default();
        let user = p["user"].as_str().unwrap_or("");
        let name = s.db.contact_name(user).unwrap_or_else(|| user.to_string());
        rows.push(vec![p["q"].as_str().unwrap_or("").into(), opt_text, name, user.into()]);
    }
    let st = crate::export_xlsx::styles();
    let mut wb = rust_xlsxwriter::Workbook::new();
    let ws = wb.add_worksheet();
    ws.set_name("Bình chọn")?;
    crate::export_xlsx::sheet(ws, &st, "ZaLEHA", &format!("Kết quả bình chọn — {}", s.db.conv_title(conv)),
        &format!("{} lượt bình chọn", rows.len()),
        &[("Câu hỏi", 40.0), ("Lựa chọn", 30.0), ("Người bình chọn", 28.0), ("Mã Zalo", 22.0)], &rows)?;
    wb.save(dest)?;
    Ok(json!({"count": rows.len()}))
}
fn group_cfg_defaults() -> Value { json!({"welcomeOn": false, "welcomeText": "Chào {ten} đã tham gia nhóm!", "antispamOn": false, "antispamWarn": "Nhóm không đăng link quảng cáo, cảm ơn bạn!"}) }
pub fn group_cfg(s: &Session) -> Value { cfg(s, "group_admin_cfg", group_cfg_defaults()) }
pub fn group_cfg_save(s: &Session, a: &Value) -> Result<Value> { save_cfg(s, "group_admin_cfg", group_cfg_defaults(), a) }

// ------------------------------------------------------------ OCR etc (6)
fn msg_image_bytes(s: &Session, msg_id: &str) -> Result<Vec<u8>> {
    let m = s.db.message(msg_id)?.ok_or_else(|| anyhow!("Không tìm thấy tin nhắn"))?;
    let id = m["attach"]["items"].as_array().and_then(|a| a.first()).and_then(|x| x["id"].as_str()).map(String::from)
        .ok_or_else(|| anyhow!("Tin này không có ảnh"))?;
    crate::api::core()?.rt.block_on(crate::media::fetch_remote(&s.db, &id, false))?;
    crate::media::read(&s.db, &id, false)
}
pub fn ocr_msg(s: &Session, msg_id: &str) -> Result<Value> {
    let key = format!("ocr_{msg_id}");
    if let Some(t) = s.db.kv_get(&key) { if !t.trim().is_empty() { return Ok(json!({"ok": true, "text": t, "cached": true})); } }
    let raw = msg_image_bytes(s, msg_id)?;
    if raw.len() > 12 * 1024 * 1024 { return Err(anyhow!("Ảnh quá lớn để OCR")); }
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD.encode(&raw);
    let text = crate::api::core()?.rt.block_on(crate::ai::gemini(
        "Bạn trích xuất toàn bộ chữ trong ảnh (OCR), giữ nguyên dòng và số liệu. Chỉ trả về văn bản trong ảnh, không bình luận.",
        vec![json!({"role": "user", "parts": [{"inline_data": {"mime_type": "image/jpeg", "data": b64}}, {"text": "Trích chữ trong ảnh này."}]})], false))?;
    let text = text.trim().to_string();
    let _ = s.db.kv_set(&key, &text);
    audit(s, "ai", "ai.ocr", "", msg_id, true);
    Ok(json!({"ok": true, "text": text, "cached": false}))
}
pub fn translate_msg(s: &Session, msg_id: &str, lang: &str) -> Result<Value> {
    let m = s.db.message(msg_id)?.ok_or_else(|| anyhow!("Không tìm thấy tin nhắn"))?;
    let body = m["body"].as_str().unwrap_or("").to_string();
    if body.trim().is_empty() { return Err(anyhow!("Tin này không có chữ để dịch")); }
    let target = if lang.is_empty() { "tiếng Việt" } else { lang };
    let key = format!("tr_{msg_id}_{target}");
    if let Some(t) = s.db.kv_get(&key) { if !t.trim().is_empty() { return Ok(json!({"ok": true, "text": t, "cached": true})); } }
    let text = crate::api::core()?.rt.block_on(crate::ai::gemini(
        &format!("Bạn là phiên dịch. Dịch đoạn sau sang {target}, giữ nguyên ý, tên riêng, số điện thoại, số tiền. Chỉ trả về bản dịch."),
        vec![json!({"role": "user", "parts": [{"text": body}]})], false))?;
    let text = text.trim().to_string();
    let _ = s.db.kv_set(&key, &text);
    Ok(json!({"ok": true, "text": text, "cached": false}))
}
pub fn voice_summary(s: &Session, msg_id: &str) -> Result<Value> {
    let tr = crate::auto::transcribe_msg(s, msg_id)?;
    let text = tr["text"].as_str().unwrap_or("").to_string();
    if !tr["ok"].as_bool().unwrap_or(false) || text.is_empty() { return Ok(tr); }
    let out = crate::api::core()?.rt.block_on(crate::ai::gemini(
        "Tóm tắt tin thoại sau bằng tiếng Việt: 1-3 gạch đầu dòng ý chính; nếu có việc cần làm, số điện thoại, địa chỉ, thời gian hẹn thì liệt kê riêng ở cuối. Ngắn gọn.",
        vec![json!({"role": "user", "parts": [{"text": text}]})], false))?;
    Ok(json!({"ok": true, "text": out.trim(), "transcript": text}))
}

// ------------------------------------------------------------- webhook (9)
fn webhook_defaults() -> Value { json!({"enabled": false, "url": "", "events": ["keyword"], "keyword": ""}) }
pub fn webhook_cfg(s: &Session) -> Value {
    let mut c = cfg(s, "webhook_cfg", webhook_defaults());
    // Never echo a secret-bearing URL back in full.
    if let Some(u) = c["url"].as_str() { if u.len() > 60 { c["url"] = json!(format!("{}…", &u[..60])); } }
    c
}
pub fn webhook_save(s: &Session, a: &Value) -> Result<Value> {
    let v = save_cfg(s, "webhook_cfg", webhook_defaults(), a)?;
    audit(s, "user", "webhook.save", "", if v["enabled"].as_bool().unwrap_or(false) { "bật" } else { "tắt" }, true);
    Ok(webhook_cfg(s))
}
fn host_allowed(url: &str) -> bool {
    let Ok(u) = reqwest::Url::parse(url) else { return false };
    if u.scheme() != "https" { return false; }
    let h = u.host_str().unwrap_or("");
    !(h == "localhost" || h.starts_with("127.") || h.starts_with("10.") || h.starts_with("192.168.") || h.ends_with(".local"))
}
pub fn webhook_fire(s: &Session, event: &str, payload: Value) {
    let c = cfg(s, "webhook_cfg", webhook_defaults());
    if !c["enabled"].as_bool().unwrap_or(false) { return; }
    let url = c["url"].as_str().unwrap_or("").to_string();
    if !host_allowed(&url) { return; }
    let events: Vec<String> = c["events"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
    if !events.is_empty() && !events.iter().any(|e| e == event) { return; }
    let db_audit = s.db.clone();
    let event = event.to_string();
    crate::api::core().map(|core| {
        core.rt.spawn(async move {
            let client = reqwest::Client::new();
            let r = client.post(&url).timeout(std::time::Duration::from_secs(10)).json(&payload).send().await;
            let ok = r.map(|x| x.status().is_success()).unwrap_or(false);
            db_audit.audit("webhook", "webhook.fire", "", &event, ok);
        });
    }).ok();
}
pub fn webhook_test(s: &Session) -> Result<Value> {
    let c = cfg(s, "webhook_cfg", webhook_defaults());
    let url = c["url"].as_str().unwrap_or("").to_string();
    if !host_allowed(&url) { return Err(anyhow!("URL webhook phải là https công khai")); }
    let r = crate::api::core()?.rt.block_on(async {
        reqwest::Client::new().post(&url).timeout(std::time::Duration::from_secs(10))
            .json(&json!({"event": "test", "app": "ZaLEHA", "ts": crate::util::now_ms()})).send().await
    });
    match r {
        Ok(resp) => Ok(json!({"ok": resp.status().is_success(), "status": resp.status().as_u16()})),
        Err(e) => Ok(json!({"ok": false, "error": crate::util::safe_err(&e.to_string())})),
    }
}
/// Reminders as an .ics file the phone calendar can import (9).
pub fn reminders_ics(s: &Session, dest: &std::path::Path) -> Result<Value> {
    let list = json!({"items": crate::auto::reminders(s)});
    let mut out = String::from("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//ZaLEHA//Reminders//VI\r\n");
    let mut n = 0;
    if let Some(items) = list["items"].as_array().or_else(|| list.as_array()) {
        for it in items {
            let at = it["at"].as_i64().or_else(|| it["ts"].as_i64()).unwrap_or(0);
            if at <= 0 { continue; }
            let title = it["text"].as_str().or_else(|| it["title"].as_str()).unwrap_or("Nhắc việc").replace('\n', " ");
            let dt = chrono::DateTime::from_timestamp_millis(at).map(|d| d.format("%Y%m%dT%H%M%SZ").to_string()).unwrap_or_default();
            out += &format!("BEGIN:VEVENT\r\nUID:zaleha-{at}-{n}@local\r\nDTSTAMP:{dt}\r\nDTSTART:{dt}\r\nSUMMARY:{title}\r\nEND:VEVENT\r\n");
            n += 1;
        }
    }
    out += "END:VCALENDAR\r\n";
    std::fs::write(dest, out)?;
    Ok(json!({"count": n}))
}

// ---------------------------------------------- duplicate customers (10)
pub fn dup_scan() -> Result<Value> {
    let core = crate::api::core()?;
    let mut by_phone: std::collections::HashMap<String, Vec<Value>> = std::collections::HashMap::new();
    for sess in core.sessions() {
        let label = sess.label.read().clone();
        let _ = sess.db.with_db(|x| {
            if let Ok(mut st) = x.prepare("SELECT id,name,phone,phone_norm,uid,segment,tags,note FROM crm_people WHERE is_deleted=0 AND (phone_norm<>'' OR uid IS NOT NULL)") {
                if let Ok(rows) = st.query_map([], |r| Ok(json!({"acc": sess.id, "accLabel": label, "id": r.get::<_, String>(0)?,
                    "name": r.get::<_, String>(1)?, "phone": r.get::<_, String>(2)?, "norm": r.get::<_, String>(3)?,
                    "uid": r.get::<_, Option<String>>(4)?, "segment": r.get::<_, String>(5)?, "tags": r.get::<_, String>(6)?, "note": r.get::<_, String>(7)?}))) {
                    for row in rows.flatten() {
                        let key = {
                            let norm = row["norm"].as_str().unwrap_or("");
                            if !norm.is_empty() { format!("p:{norm}") } else { format!("u:{}", row["uid"].as_str().unwrap_or("")) }
                        };
                        if key.len() > 2 { by_phone.entry(key).or_default().push(row); }
                    }
                }
            }
            Ok(())
        });
    }
    let groups: Vec<Value> = by_phone.into_iter().filter(|(_, v)| v.len() > 1)
        .map(|(k, v)| json!({"key": k, "people": v})).collect();
    Ok(json!({"groups": groups, "count": groups.len()}))
}
pub fn dup_merge(keep_acc: &str, keep_id: &str, drop_acc: &str, drop_id: &str) -> Result<Value> {
    let core = crate::api::core()?;
    let keep = core.session(keep_acc)?;
    let drop = core.session(drop_acc)?;
    let drow: Option<(String, String, String, String)> = drop.db.with_db(|x| {
        Ok(x.query_row("SELECT segment,tags,note,birthday FROM crm_people WHERE id=?1", [drop_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).ok())
    })?;
    let (seg, tags, note, bday) = drow.ok_or_else(|| anyhow!("Không thấy bản trùng"))?;
    keep.db.with_db(|x| {
        x.execute("UPDATE crm_people SET segment=CASE WHEN segment='' THEN ?2 ELSE segment END,
                   tags=CASE WHEN tags='' THEN ?3 WHEN ?3<>'' AND instr(tags,?3)=0 THEN tags||','||?3 ELSE tags END,
                   note=CASE WHEN note='' THEN ?4 WHEN ?4<>'' THEN note||char(10)||?4 ELSE note END,
                   birthday=CASE WHEN birthday='' THEN ?5 ELSE birthday END, updated=?6 WHERE id=?1",
                  rusqlite::params![keep_id, seg, tags, note, bday, crate::util::now_ms()])?;
        Ok(())
    })?;
    drop.db.with_db(|x| { x.execute("UPDATE crm_people SET is_deleted=1, updated=?2 WHERE id=?1", rusqlite::params![drop_id, crate::util::now_ms()])?; Ok(()) })?;
    audit(&keep, "user", "crm.dup_merge", "", &format!("{drop_acc}/{drop_id} -> {keep_id}"), true);
    Ok(json!({"ok": true}))
}

// ------------------------------------------- My Documents Pro cloud (1)
fn cloud_defaults() -> Value { json!({"enabled": false, "webdavUrl": "", "user": "", "pass": "", "folder": "ZaLEHA-MyDocuments"}) }
pub fn cloud_cfg(s: &Session) -> Value {
    let mut c = cfg(s, "cloud_cfg", cloud_defaults());
    if c["pass"].as_str().map(|p| !p.is_empty()).unwrap_or(false) { c["pass"] = json!("••••••"); }
    c
}
pub fn cloud_save(s: &Session, a: &Value) -> Result<Value> {
    // Keep the stored password when the UI sends the mask back.
    let mut a2 = a.clone();
    if a2["pass"].as_str() == Some("••••••") {
        if let Some(o) = a2.as_object_mut() { o.remove("pass"); }
    }
    save_cfg(s, "cloud_cfg", cloud_defaults(), &a2)?;
    audit(s, "user", "cloud.cfg", "", "", true);
    Ok(cloud_cfg(s))
}
fn cloud_key(s: &Session) -> [u8; 32] {
    crate::crypto::derive_key(&s.db.media_key, "mydocs-cloud")
}
const CHUNK: usize = 8 * 1024 * 1024;
/// Upload one local media file to WebDAV as encrypted 8MB chunks + manifest.
/// Resume: chunks already on the server (HEAD 200) are skipped.
pub fn cloud_upload(s: &Session, media_id: &str) -> Result<Value> {
    let c = cfg(s, "cloud_cfg", cloud_defaults());
    let base = c["webdavUrl"].as_str().unwrap_or("").trim_end_matches('/').to_string();
    if !host_allowed(&base) { return Err(anyhow!("Chưa cấu hình WebDAV https trong My Documents Pro")); }
    let user = c["user"].as_str().unwrap_or("").to_string();
    let pass = c["pass"].as_str().unwrap_or("").to_string();
    let folder = c["folder"].as_str().unwrap_or("ZaLEHA-MyDocuments").to_string();
    let (name, _mime) = s.db.media_info(media_id).unwrap_or_default();
    let raw = crate::media::read(&s.db, media_id, false)?;
    let sha = crate::crypto::sha256_hex(&raw);
    let key = cloud_key(s);
    let chunks: Vec<Vec<u8>> = raw.chunks(CHUNK).map(|x| crate::crypto::encrypt(&key, x)).collect::<Result<_>>()?;
    let total = chunks.len();
    let manifest = json!({"name": name, "size": raw.len(), "sha256": sha, "chunks": total, "chunkSize": CHUNK, "enc": "aes256gcm-per-chunk"});
    let sent = crate::api::core()?.rt.block_on(async {
        let client = reqwest::Client::new();
        let dir = format!("{base}/{folder}/{sha}");
        let _ = client.request(reqwest::Method::from_bytes(b"MKCOL").unwrap(), format!("{base}/{folder}")).basic_auth(&user, Some(&pass)).send().await;
        let _ = client.request(reqwest::Method::from_bytes(b"MKCOL").unwrap(), &dir).basic_auth(&user, Some(&pass)).send().await;
        let mut sent = 0usize;
        for (i, ch) in chunks.iter().enumerate() {
            let url = format!("{dir}/{i:05}.bin");
            let head = client.head(&url).basic_auth(&user, Some(&pass)).send().await;
            if head.map(|r| r.status().is_success()).unwrap_or(false) { continue; }
            let r = client.put(&url).basic_auth(&user, Some(&pass)).body(ch.clone()).send().await?;
            if !r.status().is_success() { return Err(anyhow!("WebDAV trả lỗi {}", r.status())); }
            sent += 1;
        }
        let r = client.put(format!("{dir}/manifest.json")).basic_auth(&user, Some(&pass)).body(manifest.to_string()).send().await?;
        if !r.status().is_success() { return Err(anyhow!("WebDAV trả lỗi {}", r.status())); }
        Ok::<usize, anyhow::Error>(sent)
    })?;
    audit(s, "cloud", "cloud.upload", "", &format!("{name} {total} phần, gửi mới {sent}"), true);
    Ok(json!({"ok": true, "name": name, "size": raw.len(), "sha256": sha, "chunks": total, "sent": sent, "resumed": total - sent}))
}
pub fn cloud_test(s: &Session) -> Result<Value> {
    let c = cfg(s, "cloud_cfg", cloud_defaults());
    let base = c["webdavUrl"].as_str().unwrap_or("").trim_end_matches('/').to_string();
    if !host_allowed(&base) { return Err(anyhow!("URL WebDAV phải là https công khai")); }
    let user = c["user"].as_str().unwrap_or("").to_string();
    let pass = c["pass"].as_str().unwrap_or("").to_string();
    let r = crate::api::core()?.rt.block_on(async {
        reqwest::Client::new().request(reqwest::Method::from_bytes(b"PROPFIND").unwrap(), &base)
            .basic_auth(&user, Some(&pass)).header("Depth", "0").timeout(std::time::Duration::from_secs(15)).send().await
    });
    match r {
        Ok(resp) => Ok(json!({"ok": resp.status().is_success() || resp.status().as_u16() == 207, "status": resp.status().as_u16()})),
        Err(e) => Ok(json!({"ok": false, "error": crate::util::safe_err(&e.to_string())})),
    }
}

// ------------------------------------------------- incoming hook (4,5,9)
pub fn on_incoming(s: &Arc<Session>, m: &RemoteMessage, mine: bool) {
    if mine { return; }
    drip_on_reply(s, &m.conv_id);
    let gc = group_cfg(s);
    if m.conv_id.starts_with("g_") {
        // Anti-spam: warn once per sender per hour on link posts.
        if gc["antispamOn"].as_bool().unwrap_or(false) && (m.body.contains("http://") || m.body.contains("https://")) {
            let key = format!("spam_warn_{}_{}", m.conv_id, m.sender_id);
            let last: i64 = s.db.kv_get(&key).and_then(|v| v.parse().ok()).unwrap_or(0);
            if crate::util::now_ms() - last > 3_600_000 {
                let _ = s.db.kv_set(&key, &crate::util::now_ms().to_string());
                let warn = gc["antispamWarn"].as_str().unwrap_or("").to_string();
                if !warn.is_empty() { let _ = s.send_text(&m.conv_id, &warn, None); }
                audit(s, "group", "group.antispam_warn", &m.conv_id, &m.sender_name, true);
            }
        }
    }
    // Webhook on keyword.
    let wc = cfg(s, "webhook_cfg", webhook_defaults());
    if wc["enabled"].as_bool().unwrap_or(false) {
        let kw = wc["keyword"].as_str().unwrap_or("").to_lowercase();
        if kw.is_empty() || m.body.to_lowercase().contains(&kw) {
            webhook_fire(s, "keyword", json!({"event": "keyword", "acc": s.id, "conv": m.conv_id,
                "sender": m.sender_name, "senderId": m.sender_id, "text": m.body.chars().take(500).collect::<String>(), "ts": m.ts}));
        }
    }
}
