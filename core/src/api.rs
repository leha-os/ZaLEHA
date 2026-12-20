//! JSON command dispatcher: the single entry point the UI calls through JNI.

use crate::account_manager::AccountManager;
use crate::crypto;
use crate::events::emit;
use crate::protocol::{kind, PollDef};
use crate::session::privacy;
use crate::text::normalize;
use anyhow::{anyhow, Result};
use once_cell::sync::OnceCell;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::path::PathBuf;

static CORE: OnceCell<AccountManager> = OnceCell::new();

pub fn init(data_dir: &str, master_key: &str, keys_json: &str) -> Result<Value> {
    if CORE.get().is_none() {
        let keys: HashMap<String, String> = serde_json::from_str(keys_json).unwrap_or_default();
        let mgr = AccountManager::init(PathBuf::from(data_dir), master_key, keys)?;
        let _ = CORE.set(mgr);
    }
    core()?.list()
}

pub fn core() -> Result<&'static AccountManager> {
    CORE.get().ok_or_else(|| anyhow!("core not initialised"))
}

fn s<'a>(a: &'a Value, k: &str) -> Result<&'a str> {
    a.get(k).and_then(|v| v.as_str()).ok_or_else(|| anyhow!("missing argument: {}", k))
}
fn so(a: &Value, k: &str) -> Option<String> {
    a.get(k).and_then(|v| v.as_str()).filter(|x| !x.is_empty()).map(|x| x.to_string())
}
fn b(a: &Value, k: &str) -> bool {
    a.get(k).and_then(|v| v.as_bool()).unwrap_or(false)
}
fn i(a: &Value, k: &str, d: i64) -> i64 {
    a.get(k).and_then(|v| v.as_i64()).unwrap_or(d)
}
fn strs(a: &Value, k: &str) -> Vec<String> {
    a.get(k).and_then(|v| v.as_array()).map(|x| x.iter().filter_map(|y| y.as_str().map(String::from)).collect()).unwrap_or_default()
}

const THEME_KEYS: &[&str] = &["theme_mode", "accent", "bubble_color", "font_scale", "bubble_radius", "ota_url", "notify_preview", "chat_text_scale", "chat_density", "night_from", "night_to", "ui_scale", "mask_avatar", "mask_name", "mask_preview", "hide_tabs", "secure_screen"];

pub fn call(method: &str, a: &Value) -> Result<Value> {
    let c = core()?;
    match method {
        // ---------- accounts ----------
        "accounts.list" => c.list(),
        "accounts.switch" => c.switch(s(a, "acc")?).map(|_| Value::Null),
        "accounts.rename" => c.rename(s(a, "acc")?, s(a, "name")?).map(|_| Value::Null),
        "accounts.mute" => c.set_muted(s(a, "acc")?, b(a, "muted")).map(|_| Value::Null),
        "accounts.remove" => c.remove(s(a, "acc")?).map(|_| Value::Null),
        "accounts.set_max" => c.set_max_accounts(i(a, "max", 5)).map(|_| Value::Null),

        // ---------- login ----------
        "login.qr_start" => c.qr_start(s(a, "dbKey")?),
        "login.qr_poll" => c.qr_poll(s(a, "flow")?),
        "login.otp_request" => c.otp_request(s(a, "dbKey")?, s(a, "phone")?),
        "login.otp_verify" => c.otp_verify(s(a, "flow")?, s(a, "phone")?, s(a, "code")?),
        "login.cancel" => {
            c.cancel_flow(s(a, "flow")?);
            Ok(Value::Null)
        }

        // ---------- conversations ----------
        "conv.list" => {
            let sess = c.session(s(a, "acc")?)?;
            let hidden = b(a, "hidden");
            if hidden && !sess.hidden_unlocked.load(std::sync::atomic::Ordering::Relaxed) {
                return Err(anyhow!("Cần mở khoá hội thoại ẩn"));
            }
            let filter = so(a, "filter").unwrap_or_else(|| "all".into());
            let q = so(a, "q").unwrap_or_default();
            Ok(json!(sess.db.list_conversations_filtered(hidden, &filter, &q, i(a, "offset", 0), i(a, "limit", 50))?))
        }
        "conv.fetch_older" => {
            let sess = c.session(s(a, "acc")?)?;
            let conv = s(a, "conv")?.to_string();
            Ok(json!(c.rt.block_on(sess.fetch_history(&conv))?))
        }
        "friends.list" => {
            let sess = c.session(s(a, "acc")?)?;
            let q = crate::text::normalize::fold(so(a, "q").unwrap_or_default().trim());
            let qd: String = so(a, "q").unwrap_or_default().chars().filter(|c| c.is_ascii_digit()).collect();
            let rows: Vec<Value> = sess.db.with_db(|x| {
                let mut st = x.prepare("SELECT id, name, phone, avatar, COALESCE(conv_id,''), birthday FROM contacts WHERE is_friend=1")?;
                let v = st
                    .query_map([], |r| {
                        Ok(json!({"id": r.get::<_, String>(0)?, "name": r.get::<_, String>(1)?, "phone": r.get::<_, String>(2)?,
                            "avatar": r.get::<_, String>(3)?, "conv": r.get::<_, String>(4)?, "birthday": r.get::<_, String>(5)?}))
                    })?
                    .filter_map(|r| r.ok())
                    .collect();
                Ok(v)
            })?;
            let mut rows: Vec<Value> = rows
                .into_iter()
                .filter(|v| {
                    q.is_empty()
                        || crate::text::normalize::fold(v["name"].as_str().unwrap_or("")).contains(&q)
                        || (!qd.is_empty() && v["phone"].as_str().unwrap_or("").contains(&qd))
                })
                .collect();
            rows.sort_by_key(|v| crate::text::normalize::fold(v["name"].as_str().unwrap_or("")));
            Ok(json!(rows))
        }
        "recall.log" => {
            let sess = c.session(s(a, "acc")?)?;
            Ok(json!(sess.db.recall_log(&so(a, "q").unwrap_or_default(), i(a, "offset", 0), i(a, "limit", 100))?))
        }
        "react.icons" => Ok(json!(crate::protocol::zalo::client::REACTIONS.iter().map(|r| r.0).collect::<Vec<_>>())),
        "backup.export" => crate::backup::export(c, Path::new(s(a, "dest")?), s(a, "password")?, a.get("login").and_then(|v| v.as_bool()).unwrap_or(true)),
        "backup.inspect" => crate::backup::inspect(Path::new(s(a, "path")?), s(a, "password")?),
        "backup.restore" => crate::backup::restore(c, Path::new(s(a, "path")?), s(a, "password")?),
        "conv.recalled" => {
            let sess = c.session(s(a, "acc")?)?;
            Ok(json!(sess.db.recalled_in(s(a, "conv")?, i(a, "limit", 200))?))
        }
        "ext.list" => Ok(json!(crate::ext::list(&*c.session(s(a, "acc")?)?))),
        "ext.save" => crate::ext::save(&*c.session(s(a, "acc")?)?, a),
        "ext.enable" => crate::ext::set_enabled(&*c.session(s(a, "acc")?)?, s(a, "id")?, b(a, "on")).map(|_| Value::Null),
        "ext.delete" => crate::ext::delete(&*c.session(s(a, "acc")?)?, s(a, "id")?).map(|_| Value::Null),
        "ext.test" => Ok(crate::ext::test(s(a, "code")?, so(a, "text").as_deref().unwrap_or(""), b(a, "group"))),
        "ext.templates" => Ok(crate::ext::templates()),
        "ext.log" => Ok(json!(crate::ext::log(&*c.session(s(a, "acc")?)?))),
        "conv.media" => {
            let sess = c.session(s(a, "acc")?)?;
            let before = a.get("beforeTs").and_then(|v| v.as_i64());
            Ok(json!(sess.db.conv_media(s(a, "conv")?, so(a, "what").as_deref().unwrap_or("media"), before, i(a, "limit", 60))?))
        }
        "conv.info" => {
            let sess = c.session(s(a, "acc")?)?;
            let conv = s(a, "conv")?;
            let (m, f, l) = sess.db.conv_media_counts(conv);
            Ok(json!({
                "conv": sess.db.conversation(conv)?.unwrap_or(Value::Null),
                "media": m, "files": f, "links": l,
                "members": sess.db.conv_members(conv),
                "phone": sess.db.conv_phone(conv),
                "recalled": sess.db.recalled_count(conv),
                "pins": sess.db.pins(conv)?.len(),
            }))
        }
        "conv.clear_history" => {
            let sess = c.session(s(a, "acc")?)?;
            let n = sess.db.clear_history(s(a, "conv")?)?;
            crate::events::emit(json!({"type": "conv_changed", "acc": sess.id}));
            Ok(json!(n))
        }
        "conv.phone" => Ok(json!(c.session(s(a, "acc")?)?.db.conv_phone(s(a, "conv")?))),
        "conv.recalled_count" => Ok(json!(c.session(s(a, "acc")?)?.db.recalled_count(s(a, "conv")?))),
        "sync.status" => {
            let sess = c.session(s(a, "acc")?)?;
            let st = sess.sync_status.lock().clone();
            Ok(st)
        }
        "sync.log" => {
            let sess = c.session(s(a, "acc")?)?;
            Ok(sess.db.kv_get("sync_log").and_then(|v| serde_json::from_str(&v).ok()).unwrap_or(json!([])))
        }
        "sync.retry" => {
            c.reconnect(s(a, "acc")?)?;
            Ok(Value::Null)
        }
        "sync.phone_cancel" => {
            c.session(s(a, "acc")?)?.cancel_phone_sync();
            Ok(Value::Null)
        }
        "sync.phone" => {
            c.session(s(a, "acc")?)?.sync_from_phone(a.get("days").and_then(|v| v.as_i64()).unwrap_or(90))?;
            Ok(Value::Null)
        }
        "app.foreground" => {
            crate::protocol::zalo::FOREGROUND.notify_waiters();
            Ok(Value::Null)
        }
        "net.changed" => {
            c.reconnect_offline();
            Ok(Value::Null)
        }
        "conv.get" => Ok(c.session(s(a, "acc")?)?.db.conversation(s(a, "conv")?)?.unwrap_or(Value::Null)),
        "conv.open" => c.session(s(a, "acc")?)?.open_conversation(s(a, "conv")?).map(|_| Value::Null),
        "conv.close" => {
            c.session(s(a, "acc")?)?.close_conversation();
            Ok(Value::Null)
        }
        "conv.set" => {
            let sess = c.session(s(a, "acc")?)?;
            let field = s(a, "field")?;
            if field == "hidden" && sess.db.kv_get(privacy::HIDDEN_PIN).is_none() {
                return Err(anyhow!("Hãy đặt mã PIN cho hội thoại ẩn trước"));
            }
            sess.db.conv_flag(s(a, "conv")?, field, b(a, "on"))?;
            crate::events::emit(json!({"type": "conv_changed", "acc": sess.id}));
            crate::events::emit(json!({"type": "unread", "acc": sess.id, "n": sess.db.unread_total()}));
            Ok(Value::Null)
        }
        "conv.mute" => {
            // minutes: 0 = turn notifications back on, -1 = until turned on, "8am" handled by the UI.
            let sess = c.session(s(a, "acc")?)?;
            let conv = s(a, "conv")?;
            let minutes = i(a, "minutes", -1);
            let until = match minutes { 0 => 0, m if m < 0 => 1, m => crate::util::now_ms() + m * 60_000 };
            sess.db.set_muted(conv, until)?;
            sess.remote("mute", json!({"conv": conv, "on": minutes != 0, "seconds": if minutes > 0 { minutes * 60 } else { -1 }}));
            crate::events::emit(json!({"type": "conv_changed", "acc": sess.id}));
            crate::events::emit(json!({"type": "unread", "acc": sess.id, "n": sess.db.unread_total()}));
            Ok(Value::Null)
        }
        "conv.pin" => {
            let sess = c.session(s(a, "acc")?)?;
            let conv = s(a, "conv")?;
            sess.db.conv_flag(conv, "pinned", b(a, "on"))?;
            sess.remote("pin", json!({"conv": conv, "on": b(a, "on")}));
            crate::events::emit(json!({"type": "conv_changed", "acc": sess.id}));
            Ok(Value::Null)
        }
        "conv.folder" => {
            let sess = c.session(s(a, "acc")?)?;
            sess.db.set_folder(s(a, "conv")?, i(a, "folder", 0))?;
            crate::events::emit(json!({"type": "conv_changed", "acc": sess.id}));
            Ok(Value::Null)
        }
        "conv.mark_unread" => {
            let sess = c.session(s(a, "acc")?)?;
            let conv = s(a, "conv")?;
            sess.db.mark_unread(conv)?;
            sess.remote("unread", json!({"conv": conv}));
            crate::events::emit(json!({"type": "conv_changed", "acc": sess.id}));
            crate::events::emit(json!({"type": "unread", "acc": sess.id, "n": sess.db.unread_total()}));
            Ok(Value::Null)
        }
        "conv.folder_unread" => {
            let sess = c.session(s(a, "acc")?)?;
            let (p, o) = sess.db.folder_unread();
            let custom: Vec<Value> = custom_tabs(&sess)
                .into_iter()
                .map(|t| json!({"id": t["id"], "name": t["name"], "unread": sess.db.folder_unread_one(t["id"].as_i64().unwrap_or(0))}))
                .collect();
            Ok(json!({"priority": p, "other": o, "custom": custom}))
        }
        // Custom chat tabs beyond Ưu tiên/Khác (folder >= 3, names in kv).
        "conv.tabs" => {
            let sess = c.session(s(a, "acc")?)?;
            let tabs: Vec<Value> = custom_tabs(&sess)
                .into_iter()
                .map(|t| json!({"id": t["id"], "name": t["name"], "unread": sess.db.folder_unread_one(t["id"].as_i64().unwrap_or(0))}))
                .collect();
            Ok(json!(tabs))
        }
        "conv.tab_create" => {
            let sess = c.session(s(a, "acc")?)?;
            let name = s(a, "name")?.trim().chars().take(24).collect::<String>();
            if name.is_empty() {
                return Err(anyhow!("Nhập tên tab"));
            }
            let mut tabs = custom_tabs(&sess);
            if tabs.len() >= 12 {
                return Err(anyhow!("Tối đa 12 tab tuỳ chỉnh"));
            }
            let next: i64 = sess.db.kv_get("chat_tabs_next").and_then(|v| v.parse().ok()).unwrap_or(3).max(3);
            let _ = sess.db.kv_set("chat_tabs_next", &(next + 1).to_string());
            tabs.push(json!({"id": next, "name": name}));
            save_custom_tabs(&sess, &tabs)?;
            Ok(json!({"id": next, "name": name}))
        }
        "conv.tab_rename" => {
            let sess = c.session(s(a, "acc")?)?;
            let id = i(a, "id", 0);
            let name = s(a, "name")?.trim().chars().take(24).collect::<String>();
            if name.is_empty() {
                return Err(anyhow!("Nhập tên tab"));
            }
            let mut tabs = custom_tabs(&sess);
            for t in tabs.iter_mut() {
                if t["id"].as_i64() == Some(id) {
                    t["name"] = json!(name);
                }
            }
            save_custom_tabs(&sess, &tabs)?;
            Ok(Value::Null)
        }
        "conv.tab_delete" => {
            let sess = c.session(s(a, "acc")?)?;
            let id = i(a, "id", 0);
            sess.db.clear_folder(id)?;
            let tabs: Vec<Value> = custom_tabs(&sess).into_iter().filter(|t| t["id"].as_i64() != Some(id)).collect();
            save_custom_tabs(&sess, &tabs)?;
            crate::events::emit(json!({"type": "conv_changed", "acc": sess.id}));
            Ok(Value::Null)
        }
        // My Documents: the self chat as a personal file vault (Zalo stores the
        // files, up to 1GB each; ZaLEHA never auto-processes or cache-clears it).
        "mydocs.open" => {
            let sess = c.session(s(a, "acc")?)?;
            let conv = format!("u_{}", sess.uid);
            sess.db.ensure_conversation(&conv, "My Documents", 0)?;
            let _ = sess.db.kv_set("mydocs_conv", &conv);
            Ok(json!({"conv": conv, "title": "My Documents"}))
        }
        "contact.info" => {
            let sess = c.session(s(a, "acc")?)?;
            let uid = s(a, "uid")?;
            let mut info = sess.db.contact_info(uid);
            // Group members / strangers: ask Zalo for the profile (phone, avatar, birthday).
            if info["phone"].as_str().unwrap_or("").is_empty() || info["name"].as_str().unwrap_or("").is_empty() {
                if let Ok(Value::Array(list)) = sess.remote_wait("profiles", json!({"ids": [uid]})) {
                    let rc: Vec<crate::protocol::RemoteContact> = list
                        .iter()
                        .map(|p| crate::protocol::RemoteContact {
                            id: p["id"].as_str().unwrap_or(uid).to_string(),
                            name: p["name"].as_str().unwrap_or("").to_string(),
                            phone: p["phone"].as_str().unwrap_or("").to_string(),
                            avatar: p["avatar"].as_str().unwrap_or("").to_string(),
                            is_friend: false,
                            birthday: p["birthday"].as_str().unwrap_or("").to_string(),
                        })
                        .collect();
                    if !rc.is_empty() {
                        let _ = sess.db.upsert_contacts(&rc);
                        info = sess.db.contact_info(uid);
                    }
                }
            }
            Ok(info)
        }
        "conv.fix_titles" => {
            // 1-1 chats whose title is still a bare uid / "?" / empty (we wrote first,
            // or a stranger): look the profiles up once and store real names.
            let sess = c.session(s(a, "acc")?)?;
            let rows: Vec<(String, String)> = sess.db.with_db(|x| {
                let mut st = x.prepare(
                    "SELECT id, title FROM conversations WHERE is_deleted=0 AND kind=0 AND id LIKE 'u\\_%' ESCAPE '\\'
                     AND (title='' OR title='?' OR title=substr(id,3) OR (length(title)>=9 AND title NOT GLOB '*[^0-9]*'))
                     ORDER BY last_ts DESC LIMIT 60",
                )?;
                let v = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.filter_map(|r| r.ok()).collect();
                Ok(v)
            })?;
            if rows.is_empty() {
                return Ok(json!(0));
            }
            let ids: Vec<String> = rows.iter().map(|(id, _)| id[2..].to_string()).collect();
            let list = match sess.remote_wait("profiles", json!({"ids": ids})) { Ok(Value::Array(l)) => l, _ => Vec::new() };
            let rc: Vec<crate::protocol::RemoteContact> = list
                .iter()
                .map(|p| crate::protocol::RemoteContact {
                    id: p["id"].as_str().unwrap_or("").to_string(),
                    name: p["name"].as_str().unwrap_or("").to_string(),
                    phone: p["phone"].as_str().unwrap_or("").to_string(),
                    avatar: p["avatar"].as_str().unwrap_or("").to_string(),
                    is_friend: false,
                    birthday: p["birthday"].as_str().unwrap_or("").to_string(),
                })
                .filter(|x| !x.id.is_empty())
                .collect();
            let _ = sess.db.upsert_contacts(&rc);
            let mut fixed = 0;
            for p in &rc {
                if !p.name.trim().is_empty() {
                    let _ = sess.db.set_conv_title(&format!("u_{}", p.id), p.name.trim());
                    if !p.avatar.is_empty() {
                        let _ = sess.db.with_db(|x| Ok(x.execute("UPDATE conversations SET avatar=?2 WHERE id=?1 AND avatar=''", rusqlite::params![format!("u_{}", p.id), p.avatar])?));
                    }
                    fixed += 1;
                }
            }
            if fixed > 0 {
                emit(json!({"type": "conv_changed", "acc": sess.id}));
            }
            Ok(json!(fixed))
        }
        "contact.profiles" => {
            // Phones/birthdays of many users at once (group member list).
            let sess = c.session(s(a, "acc")?)?;
            let ids: Vec<String> = a.get("ids").and_then(|v| v.as_array()).map(|l| l.iter().filter_map(|x| x.as_str().map(String::from)).take(500).collect()).unwrap_or_default();
            let list = match sess.remote_wait("profiles", json!({"ids": ids})) { Ok(Value::Array(l)) => l, _ => Vec::new() };
            let rc: Vec<crate::protocol::RemoteContact> = list
                .iter()
                .map(|p| crate::protocol::RemoteContact {
                    id: p["id"].as_str().unwrap_or("").to_string(),
                    name: p["name"].as_str().unwrap_or("").to_string(),
                    phone: p["phone"].as_str().unwrap_or("").to_string(),
                    avatar: p["avatar"].as_str().unwrap_or("").to_string(),
                    is_friend: false,
                    birthday: p["birthday"].as_str().unwrap_or("").to_string(),
                })
                .filter(|x| !x.id.is_empty())
                .collect();
            let _ = sess.db.upsert_contacts(&rc);
            Ok(Value::Array(list))
        }
        "contact.last_online" => {
            // {uid: {ts} | {hidden}} with a 60 s memory cache per account+uid.
            let acc = s(a, "acc")?.to_string();
            let sess = c.session(&acc)?;
            let ids: Vec<String> = a.get("ids").and_then(|v| v.as_array()).map(|l| l.iter().filter_map(|x| x.as_str().map(String::from)).take(300).collect()).unwrap_or_default();
            let now = crate::util::now_ms();
            let mut out = serde_json::Map::new();
            let mut todo = Vec::new();
            {
                let cache = LAST_ONLINE.lock();
                for id in &ids {
                    match cache.get(&(acc.clone(), id.clone())) {
                        Some((t, v)) if now - t < 60_000 => { out.insert(id.clone(), v.clone()); }
                        _ => todo.push(id.clone()),
                    }
                }
            }
            if !todo.is_empty() {
                if let Ok(Value::Object(m)) = sess.remote_wait("lastonline", json!({"ids": todo})) {
                    let mut cache = LAST_ONLINE.lock();
                    for (k, v) in m {
                        cache.insert((acc.clone(), k.clone()), (now, v.clone()));
                        out.insert(k, v);
                    }
                }
            }
            Ok(Value::Object(out))
        }
        "media.avatar_full" => {
            let url = s(a, "url")?.to_string();
            let dest = s(a, "dest")?.to_string();
            c.rt.block_on(crate::media::avatar_full(&url, Path::new(&dest)))?;
            Ok(Value::Null)
        }
        "contact.add_friend" => {
            let sess = c.session(s(a, "acc")?)?;
            let msg = so(a, "msg").filter(|m| !m.trim().is_empty()).unwrap_or_else(|| "Xin chào, mình kết bạn nhé!".into());
            sess.remote_wait("friendreq", json!({"uid": s(a, "uid")?, "msg": msg}))
        }
        "backup.excel" => {
            let sess = c.session(s(a, "acc")?)?;
            crate::export_xlsx::export(&sess, Path::new(s(a, "dest")?), b(a, "messages"), &so(a, "label").unwrap_or_default())
        }
        "msg.card" => {
            let sess = c.session(s(a, "acc")?)?;
            sess.remote_wait("card", json!({"conv": s(a, "conv")?, "uid": s(a, "uid")?, "phone": so(a, "phone").unwrap_or_default()}))
        }
        "conv.reminder" => {
            let sess = c.session(s(a, "acc")?)?;
            let title = s(a, "title")?.trim().to_string();
            if title.is_empty() {
                return Err(anyhow!("Nhập nội dung nhắc hẹn"));
            }
            let conv = s(a, "conv")?.to_string();
            let start = i(a, "start", 0);
            if start <= crate::util::now_ms() { return Err(anyhow!("Chọn giờ nhắc hẹn trong tương lai")); }
            let r = sess.remote_wait("reminder", json!({"conv": conv, "title": title, "start": start, "repeat": i(a, "repeat", 0)}))?;
            // Also arm a local alarm: ZaLEHA itself must remind, not only Zalo.
            if start > crate::util::now_ms() {
                crate::auto::add_reminder(&sess, &conv, start, &title, "zalo");
            }
            Ok(r)
        }
        "msg.location" => {
            // Native Zalo location first (stock Zalo map card, not a raw link).
            // Requires the coordinator's one-line dispatch in protocol/zalo/mod.rs
            // extra():  "location" => c.send_location(&t, lat, lng, label, address)
            // (that file is another worker's). Only if Zalo rejects the native
            // payload do we fall back to the old text Maps link, and we say so in
            // the result so the UI can tell the user instead of pretending.
            let sess = c.session(s(a, "acc")?)?;
            let conv = s(a, "conv")?.to_string();
            let (lat, lng) = (a.get("lat").and_then(|v| v.as_f64()).unwrap_or(0.0), a.get("lng").and_then(|v| v.as_f64()).unwrap_or(0.0));
            if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lng) || (lat == 0.0 && lng == 0.0) || a["lat"].as_f64().is_none() || a["lng"].as_f64().is_none() {
                return Err(anyhow!("Chưa lấy được vị trí"));
            }
            let label = so(a, "label").unwrap_or_else(|| "Vị trí của tôi".into());
            let address = so(a, "address").unwrap_or_default();
            match sess.remote_wait("location", json!({"conv": conv, "lat": lat, "lng": lng, "label": label, "address": address})) {
                Ok(r) => {
                    // Show my own map card immediately when Zalo returns the
                    // server id; the realtime echo then dedupes on that id.
                    // Without an id we rely on the echo (like card/reminder).
                    let gid = r.get("msgId").and_then(|v| v.as_str().map(|x| x.to_string()).or_else(|| v.as_i64().map(|x| x.to_string()))).unwrap_or_default();
                    if !gid.is_empty() && gid != "0" {
                        let shown = if address.is_empty() { label.clone() } else { address.clone() };
                        let nm = crate::storage::account_db::NewMessage {
                            id: gid.clone(),
                            server_id: Some(gid),
                            conv_id: conv.clone(),
                            sender_id: sess.uid.clone(),
                            sender_name: "Tôi".into(),
                            ts: crate::util::now_ms(),
                            kind: kind::TEXT,
                            body: format!("📍 {shown}\nhttps://maps.google.com/?q={lat:.6},{lng:.6}"),
                            fmt: Value::Null,
                            reply_to: None,
                            fwd_from: None,
                            attach: json!({"location": {"lat": lat, "lng": lng, "label": label, "address": address}}),
                            poll_id: None,
                            status: 1,
                            mine: true,
                            meta: json!({"mt": "chat.location.new", "from": sess.uid}),
                        };
                        let _ = sess.db.insert_message(&nm, false);
                        emit(json!({"type": "conv_changed", "acc": sess.id}));
                    }
                    Ok(json!({"native": true, "result": r}))
                }
                Err(e) => {
                    let reason = e.to_string();
                    if !reason.contains("Zalo lỗi") && !reason.contains("HTTP 4") && !reason.contains("không hợp lệ") {
                        return Err(anyhow!("Chưa xác nhận được vị trí. Kiểm tra cuộc trò chuyện trước khi gửi lại."));
                    }
                    let text = format!("📍 {label}\nhttps://maps.google.com/?q={lat:.6},{lng:.6}");
                    let sent = sess.send_text(&conv, &text, None)?;
                    Ok(json!({"native": false, "error": e.to_string(), "result": sent}))
                }
            }
        }
        "quick.list" => {
            let sess = c.session(s(a, "acc")?)?;
            Ok(sess.db.kv_get("quick_msgs").and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_else(|| json!([])))
        }
        "quick.save" => {
            // Whole list: [{"key": "/chao", "text": "…"}]
            let sess = c.session(s(a, "acc")?)?;
            let list = a.get("list").cloned().unwrap_or_else(|| json!([]));
            sess.db.kv_set("quick_msgs", &list.to_string())?;
            Ok(Value::Null)
        }
        "conv.pins" => Ok(json!(c.session(s(a, "acc")?)?.db.pins(s(a, "conv")?)?)),
        "conv.typing" => {
            c.session(s(a, "acc")?)?.typing(s(a, "conv")?);
            Ok(Value::Null)
        }

        // ---------- hidden conversations & app lock ----------
        "hidden.unlock" => {
            let sess = c.session(s(a, "acc")?)?;
            let ok = b(a, "biometric") && sess.db.flag(privacy::HIDDEN_BIO, false)
                || sess.db.kv_get(privacy::HIDDEN_PIN).map(|h| crypto::verify_pin(&so(a, "pin").unwrap_or_default(), &h)).unwrap_or(false);
            sess.hidden_unlocked.store(ok, std::sync::atomic::Ordering::Relaxed);
            Ok(json!(ok))
        }
        "hidden.lock" => {
            c.session(s(a, "acc")?)?.hidden_unlocked.store(false, std::sync::atomic::Ordering::Relaxed);
            Ok(Value::Null)
        }
        "pin.set" => {
            // which: "app" | "hidden"; pin null => remove
            let sess = c.session(s(a, "acc")?)?;
            let key = if s(a, "which")? == "hidden" { privacy::HIDDEN_PIN } else { privacy::APP_PIN };
            if let Some(old) = sess.db.kv_get(key) {
                if !crypto::verify_pin(&so(a, "old").unwrap_or_default(), &old) {
                    return Err(anyhow!("Mã PIN hiện tại không đúng"));
                }
            }
            match so(a, "pin") {
                Some(p) => {
                    if p.len() < 4 || p.len() > 8 || !p.chars().all(|c| c.is_ascii_digit()) {
                        return Err(anyhow!("Mã PIN gồm 4–8 chữ số"));
                    }
                    sess.db.kv_set(key, &crypto::hash_pin(&p))?;
                }
                None => sess.db.kv_del(key)?,
            }
            crate::events::emit(json!({"type": "accounts_changed"}));
            Ok(Value::Null)
        }
        "pin.verify" => {
            let sess = c.session(s(a, "acc")?)?;
            let key = if s(a, "which")? == "hidden" { privacy::HIDDEN_PIN } else { privacy::APP_PIN };
            Ok(json!(sess.db.kv_get(key).map(|h| crypto::verify_pin(s(a, "pin").unwrap_or(""), &h)).unwrap_or(true)))
        }

        // ---------- privacy ----------
        "privacy.get" => {
            let db = &*c.session(s(a, "acc")?)?.db;
            Ok(json!({
                "blockTyping": db.flag(privacy::BLOCK_TYPING, false),
                "blockDelivered": db.flag(privacy::BLOCK_DELIVERED, false),
                "blockSeen": db.flag(privacy::BLOCK_SEEN, false),
                "keepRecalled": db.flag(privacy::KEEP_RECALLED, true),
                "linkPreview": db.flag(privacy::LINK_PREVIEW, true),
                "appPin": db.kv_get(privacy::APP_PIN).is_some(),
                "appBio": db.flag(privacy::APP_BIO, false),
                "hiddenPin": db.kv_get(privacy::HIDDEN_PIN).is_some(),
                "hiddenBio": db.flag(privacy::HIDDEN_BIO, false),
            }))
        }
        "privacy.set" => {
            let db = &*c.session(s(a, "acc")?)?.db;
            let key = match s(a, "key")? {
                "blockTyping" => privacy::BLOCK_TYPING,
                "blockDelivered" => privacy::BLOCK_DELIVERED,
                "blockSeen" => privacy::BLOCK_SEEN,
                "keepRecalled" => privacy::KEEP_RECALLED,
                "linkPreview" => privacy::LINK_PREVIEW,
                "appBio" => privacy::APP_BIO,
                "hiddenBio" => privacy::HIDDEN_BIO,
                _ => return Err(anyhow!("unknown privacy key")),
            };
            db.kv_set(key, if b(a, "on") { "1" } else { "0" })?;
            crate::events::emit(json!({"type": "accounts_changed"}));
            Ok(Value::Null)
        }

        // ---------- messages ----------
        "msg.page" => {
            let db = &*c.session(s(a, "acc")?)?.db;
            let before = match (a.get("beforeTs").and_then(|v| v.as_i64()), a.get("beforeRow").and_then(|v| v.as_i64())) {
                (Some(t), Some(r)) => Some((t, r)),
                _ => None,
            };
            Ok(json!(db.page(s(a, "conv")?, before, i(a, "limit", 50))?))
        }
        "msg.get" => Ok(c.session(s(a, "acc")?)?.db.message(s(a, "msg")?)?.unwrap_or(Value::Null)),
        "msg.send" => {
            let sess = c.session(s(a, "acc")?)?;
            let r = sess.send_text(s(a, "conv")?, s(a, "text")?, so(a, "replyTo"))?;
            crate::auto::remind_on_text(&sess, s(a, "conv")?, s(a, "text")?, true, crate::util::now_ms());
            Ok(r)
        }
        "sticker.suggest" => {
            let sess = c.session(s(a, "acc")?)?;
            let q = s(a, "q")?.trim().to_string();
            if q.is_empty() {
                return Ok(json!([]));
            }
            sess.remote_wait("stickers", json!({"q": q}))
        }
        "msg.zsticker" => {
            // Real Zalo sticker {id, catId, type, url}.
            let sess = c.session(s(a, "acc")?)?;
            let st = a.get("sticker").cloned().unwrap_or(Value::Null);
            if st.get("id").and_then(|v| v.as_i64()).unwrap_or(0) <= 0 {
                return Err(anyhow!("Sticker không hợp lệ"));
            }
            sess.send(s(a, "conv")?, kind::STICKER, "Sticker".into(), Value::Null, so(a, "replyTo"), json!({"zaloSticker": st}), None, None)
        }
        "msg.sticker" => {
            let sess = c.session(s(a, "acc")?)?;
            sess.send(s(a, "conv")?, kind::STICKER, s(a, "sticker")?.to_string(), Value::Null, so(a, "replyTo"), Value::Null, None, None)
        }
        "msg.send_media" => send_media(c, a),
        "msg.send_rich" => {
            let sess = c.session(s(a, "acc")?)?;
            let r = sess.send_rich(s(a, "conv")?, s(a, "text")?, a.get("fmt").cloned().unwrap_or(Value::Null), so(a, "replyTo"))?;
            crate::auto::remind_on_text(&sess, s(a, "conv")?, s(a, "text")?, true, crate::util::now_ms());
            Ok(r)
        }
        "text.fancy" => Ok(json!(crate::text::fancy::convert(s(a, "text")?, s(a, "font")?))),
        "text.fonts" => {
            let sample = so(a, "text").filter(|t| !t.trim().is_empty()).unwrap_or_else(|| "Xin chào ZaLEHA".into());
            let sample: String = sample.chars().take(40).collect();
            Ok(json!(crate::text::fancy::FONTS
                .iter()
                .map(|f| json!({"id": f.id, "name": f.name, "sample": crate::text::fancy::convert(&sample, f.id)}))
                .collect::<Vec<_>>()))
        }
        "msg.retry" => c.session(s(a, "acc")?)?.resend(s(a, "msg")?).map(|_| Value::Null),
        "msg.reactions" => {
            let sess = c.session(s(a, "acc")?)?;
            let id = s(a, "msg")?;
            let mut l = sess.db.reaction_list(id);
            // Group senders not in contacts: use the name they show in the group.
            for r in l.iter_mut() {
                if r["name"] == r["user"] {
                    if let Some(n) = sess.db.sender_name_in(id, r["user"].as_str().unwrap_or("")) {
                        r["name"] = json!(n);
                    }
                }
            }
            Ok(json!(l))
        }
        "msg.react" => c.session(s(a, "acc")?)?.react(s(a, "msg")?, so(a, "emoji")).map(|_| Value::Null),
        "msg.react_bulk" => {
            // Bulk reactions: expand icon x count and send each from this account.
            let src = c.session(s(a, "acc")?)?;
            let msg = s(a, "msg")?;
            let sid = src.db.server_id(msg).unwrap_or_else(|| msg.to_string());
            let conv_id = src.db.conv_of(msg).unwrap_or_default();
            let meta = src.db.message_meta(msg);
            let mut seq: Vec<String> = Vec::new();
            if let Some(items) = a["items"].as_array() {
                for it in items {
                    let e = it["emoji"].as_str().unwrap_or("");
                    let n = it["count"].as_i64().unwrap_or(0).clamp(0, 999);
                    for _ in 0..n { if !e.is_empty() { seq.push(e.to_string()); } }
                }
            }
            if seq.is_empty() { return Err(anyhow!("Chưa chọn cảm xúc/số lượng")); }
            // One account can react many times on Zalo: send each one.
            for e in &seq {
                let _ = src.react_raw(&sid, &conv_id, &meta, e);
                src.db.react_pending(msg, e);
            }
            src.emit_msg_updated(msg);
            Ok(json!({"requested": seq.len(), "sent": seq.len()}))
        }
        "msg.recall" => c.session(s(a, "acc")?)?.recall(s(a, "msg")?).map(|_| Value::Null),
        "msg.delete" => {
            let sess = c.session(s(a, "acc")?)?;
            sess.db.delete_local(s(a, "msg")?)?;
            Ok(Value::Null)
        }
        "msg.delete_remote" => c.session(s(a, "acc")?)?.delete_remote(s(a, "msg")?, b(a, "forAll")).map(|_| Value::Null),
        "msg.recall_delete" => c.session(s(a, "acc")?)?.recall_and_delete(s(a, "msg")?).map(|_| Value::Null),
        "zalo.rename" => {
            let sess = c.session(s(a, "acc")?)?;
            let what = s(a, "what")?;
            sess.rename_remote(what, so(a, "target").as_deref().unwrap_or(""), s(a, "name")?)?;
            if what == "self" {
                // Keep the account label in step with the new Zalo name.
                let _ = c.rename(s(a, "acc")?, s(a, "name")?);
            }
            Ok(Value::Null)
        }
        "msg.pin" => c.session(s(a, "acc")?)?.pin(s(a, "conv")?, s(a, "msg")?, b(a, "pinned")).map(|_| Value::Null),
        "msg.forward" => forward(c, a),
        "poll.create" => {
            let options: Vec<String> = strs(a, "options").into_iter().map(|o| o.trim().to_string()).filter(|o| !o.is_empty()).collect();
            let q = s(a, "question")?.trim().to_string();
            if q.is_empty() || options.len() < 2 || options.len() > 10 {
                return Err(anyhow!("Cần câu hỏi và từ 2 đến 10 lựa chọn"));
            }
            let poll = PollDef { id: crypto::random_id("poll_"), question: q.clone(), options, multi: b(a, "multi") };
            c.session(s(a, "acc")?)?.send(s(a, "conv")?, kind::POLL, q, Value::Null, None, Value::Null, Some(poll), None)
        }
        "poll.vote" => {
            let opts: Vec<i64> = a.get("options").and_then(|v| v.as_array()).map(|x| x.iter().filter_map(|y| y.as_i64()).collect()).unwrap_or_default();
            c.session(s(a, "acc")?)?.vote(s(a, "poll")?, opts).map(|_| Value::Null)
        }
        "media.stream_url" => {
            // Remote CDN URL for in-app video streaming (nothing decrypted to disk); null when only a local copy exists.
            let sess = c.session(s(a, "acc")?)?;
            let id = s(a, "media")?;
            if sess.db.media_path(id, false).exists() {
                return Ok(Value::Null);
            }
            Ok(match sess.db.media_urls(id) {
                Some((url, _)) if url.starts_with("https://") || url.starts_with("http://") => json!(url),
                _ => Value::Null,
            })
        }
        "contact.onlines" => {
            // uids of friends online right now (30 s cache per account).
            let acc = s(a, "acc")?.to_string();
            let sess = c.session(&acc)?;
            let now = crate::util::now_ms();
            if let Some((t, v)) = ONLINES.lock().get(&acc) {
                if now - t < 60_000 { return Ok(v.clone()); }
            }
            let mut ids: Vec<String> = sess
                .remote_wait("onlines", json!({}))
                .ok()
                .and_then(|v| v.as_array().cloned())
                .unwrap_or_default()
                .into_iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect();
            if ids.is_empty() {
                // Fallback: Zalo sometimes answers the bulk call with an empty list.
                // Ask "last online" for the friends we talk to most and count anyone
                // active in the last 5 minutes as online.
                let friends: Vec<String> = sess
                    .db
                    .with_db(|x| {
                        let mut st = x.prepare(
                            "SELECT ct.id FROM contacts ct LEFT JOIN conversations cv ON cv.id='u_'||ct.id
                             WHERE ct.is_friend=1 ORDER BY COALESCE(cv.last_ts,0) DESC LIMIT 120",
                        )?;
                        let v = st.query_map([], |r| r.get::<_, String>(0))?.filter_map(|r| r.ok()).collect();
                        Ok(v)
                    })
                    .unwrap_or_default();
                if !friends.is_empty() {
                    if let Ok(Value::Object(m)) = sess.remote_wait("lastonline", json!({"ids": friends})) {
                        let mut cache = LAST_ONLINE.lock();
                        for (k, v) in m {
                            if v["ts"].as_i64().map(|t| now - t < 300_000).unwrap_or(false) {
                                ids.push(k.clone());
                            }
                            cache.insert((acc.clone(), k), (now, v));
                        }
                    }
                }
            }
            let v = json!(ids);
            ONLINES.lock().insert(acc, (now, v.clone()));
            Ok(v)
        }
        "media.export" => {
            let sess = c.session(s(a, "acc")?)?;
            // Received media lives on Zalo's CDN until first opened: download into the encrypted cache.
            c.rt.block_on(crate::media::fetch_remote(&sess.db, s(a, "media")?, false))?;
            crate::media::export_to(&sess.db, s(a, "media")?, s(a, "dest")?)?;
            Ok(Value::Null)
        }

        // ---------- search ----------
        "search" => search(c, a),

        // ---------- settings (global, shared by all accounts) ----------
        "settings.get" => {
            let mut m = serde_json::Map::new();
            for (k, v) in c.master.all_settings()? {
                if THEME_KEYS.contains(&k.as_str()) {
                    m.insert(k, Value::String(v));
                }
            }
            m.insert("max_accounts".into(), json!(c.max_accounts()));
            m.insert("backend".into(), json!(c.master.get("backend").unwrap_or_else(|| "zalo".into())));
            Ok(Value::Object(m))
        }
        "settings.set" => {
            let k = s(a, "key")?;
            if !THEME_KEYS.contains(&k) {
                return Err(anyhow!("unknown setting"));
            }
            c.master.set(k, s(a, "value")?)?;
            Ok(Value::Null)
        }

        "backend.set" => {
            let v = s(a, "value")?;
            if v != "zalo" && v != "demo" {
                return Err(anyhow!("Chế độ không hợp lệ"));
            }
            c.master.set("backend", v)?;
            Ok(Value::Null)
        }
        "sys.tz" => {
            crate::crm::set_tz_offset(i(a, "offsetMin", 420) as i32);
            Ok(Value::Null)
        }
        "login.import" => c.import_session(s(a, "dbKey")?, s(a, "data")?),

        // ---------- contacts ----------
        "contacts.list" => {
            let sess = c.session(s(a, "acc")?)?;
            let q = so(a, "q").unwrap_or_default();
            let tag = so(a, "tag").unwrap_or_default();
            Ok(json!(sess.db.with_conn(|x| crate::crm::store::contacts(x, &q, &tag))?))
        }
        // ---------- QR scan ----------
        "qr.scan" => {
            let path = s(a, "path")?;
            let res = crate::qr::decode_file(path);
            if b(a, "temp") {
                let _ = std::fs::remove_file(path);
            }
            let text = res?;
            let mut out = crate::qr::classify(&text);
            if out["kind"] == "phone" {
                if let Ok(sess) = c.session(s(a, "acc")?) {
                    let phone = out["phone"].as_str().unwrap_or("").to_string();
                    let found = c.rt.block_on(async { tokio::time::timeout(std::time::Duration::from_secs(15), sess.lookup_phones(&[phone])).await });
                    if let Ok(Ok(list)) = found {
                        if let Some((_, uid, name)) = list.into_iter().next() {
                            out["conv"] = json!(format!("u_{}", uid));
                            out["name"] = json!(name);
                        }
                    }
                }
            }
            Ok(out)
        }
        "conv.start" => {
            let sess = c.session(s(a, "acc")?)?;
            let conv = s(a, "conv")?;
            let title = so(a, "title").unwrap_or_default();
            sess.db.ensure_conversation(conv, &title, if conv.starts_with('g') { 1 } else { 0 })?;
            Ok(json!(conv))
        }

        // ---------- CRM ----------
        // ---------- pro ----------
        "inbox.unread" => crate::pro::inbox(c, i(a, "limit", 300)),
        "report.unanswered" => crate::pro::unanswered(c, i(a, "hours", 24), i(a, "days", 30), b(a, "groups")),
        "conv.note_get" => Ok(crate::pro::note_get(&*c.session(s(a, "acc")?)?, s(a, "conv")?)),
        "conv.note_set" => {
            let sess = c.session(s(a, "acc")?)?;
            let conv = s(a, "conv")?;
            let r = crate::pro::note_set(&sess, conv, so(a, "note").as_deref().unwrap_or(""), a.get("tags").unwrap_or(&Value::Null))?;
            emit(json!({"type": "note_changed", "acc": sess.id, "conv": conv}));
            Ok(r)
        }
        "conv.stage_set" => {
            let sess = c.session(s(a, "acc")?)?;
            let conv = s(a, "conv")?;
            let r = crate::pro::stage_set(&sess, conv, so(a, "stage").as_deref().unwrap_or(""))?;
            emit(json!({"type": "note_changed", "acc": sess.id, "conv": conv}));
            Ok(r)
        }
        "crm.stages" => Ok(json!(crate::pro::STAGES)),
        "crm.pipeline" => crate::pro::pipeline(&*c.session(s(a, "acc")?)?),
        "group.members" => crate::pro::group_members(&*c.session(s(a, "acc")?)?, s(a, "conv")?),
        "group.members_xlsx" => crate::pro::group_members_xlsx(&*c.session(s(a, "acc")?)?, s(a, "conv")?, Path::new(s(a, "dest")?)),
        // ---------- pro 2.15 ----------
        "group.stats" => crate::pro2::group_stats(&*c.session(s(a, "acc")?)?, s(a, "conv")?, i(a, "days", 30)),
        "group.poll_xlsx" => crate::pro2::group_poll_xlsx(&*c.session(s(a, "acc")?)?, s(a, "conv")?, Path::new(s(a, "dest")?)),
        "group.cfg" => Ok(crate::pro2::group_cfg(&*c.session(s(a, "acc")?)?)),
        "group.cfg_save" => crate::pro2::group_cfg_save(&*c.session(s(a, "acc")?)?, a),
        "drip.list" => Ok(crate::pro2::drip_list(&*c.session(s(a, "acc")?)?)),
        "drip.save" => crate::pro2::drip_save(&*c.session(s(a, "acc")?)?, a),
        "drip.enroll" => crate::pro2::drip_enroll(&*c.session(s(a, "acc")?)?, s(a, "conv")?, s(a, "seq")?),
        "drip.stop" => crate::pro2::drip_stop(&*c.session(s(a, "acc")?)?, s(a, "conv")?),
        "ai.ocr" => crate::pro2::ocr_msg(&*c.session(s(a, "acc")?)?, s(a, "msg")?),
        "ai.translate" => crate::pro2::translate_msg(&*c.session(s(a, "acc")?)?, s(a, "msg")?, so(a, "lang").as_deref().unwrap_or("")),
        "ai.voice_summary" => crate::pro2::voice_summary(&*c.session(s(a, "acc")?)?, s(a, "msg")?),
        "webhook.cfg" => Ok(crate::pro2::webhook_cfg(&*c.session(s(a, "acc")?)?)),
        "webhook.save" => crate::pro2::webhook_save(&*c.session(s(a, "acc")?)?, a),
        "webhook.test" => crate::pro2::webhook_test(&*c.session(s(a, "acc")?)?),
        "remind.ics" => crate::pro2::reminders_ics(&*c.session(s(a, "acc")?)?, Path::new(s(a, "dest")?)),
        "crm.dup_scan" => crate::pro2::dup_scan(),
        "crm.dup_merge" => crate::pro2::dup_merge(s(a, "keepAcc")?, s(a, "keepId")?, s(a, "dropAcc")?, s(a, "dropId")?),
        "conv.lock_set" => crate::pro2::conv_lock_set(&*c.session(s(a, "acc")?)?, s(a, "conv")?, so(a, "pin").as_deref().unwrap_or("")),
        "conv.lock_state" => Ok(crate::pro2::conv_lock_state(&*c.session(s(a, "acc")?)?, s(a, "conv")?)),
        "conv.unlock" => crate::pro2::conv_unlock(&*c.session(s(a, "acc")?)?, s(a, "conv")?, s(a, "pin")?),
        "audit.list" => Ok(crate::pro2::audit_list(&*c.session(s(a, "acc")?)?)),
        "cloud.cfg" => Ok(crate::pro2::cloud_cfg(&*c.session(s(a, "acc")?)?)),
        "cloud.save" => crate::pro2::cloud_save(&*c.session(s(a, "acc")?)?, a),
        "cloud.test" => crate::pro2::cloud_test(&*c.session(s(a, "acc")?)?),
        "cloud.upload" => crate::pro2::cloud_upload(&*c.session(s(a, "acc")?)?, s(a, "media")?),
        "friend.bulk" => crate::pro::bulk_friend(&c.session(s(a, "acc")?)?, a),
        "friend.bulk_stop" => {
            crate::pro::bulk_friend_stop(&*c.session(s(a, "acc")?)?);
            Ok(Value::Null)
        }
        "friend.bulk_log" => Ok(crate::pro::bulk_friend_log(&*c.session(s(a, "acc")?)?)),
        "conv.note_tags" => crate::pro::note_tags(&*c.session(s(a, "acc")?)?),
        "conv.by_tag" => crate::pro::convs_with_tag(&*c.session(s(a, "acc")?)?, s(a, "tag")?),
        "crm.broadcast" => {
            let sess = c.session(s(a, "acc")?)?;
            let r = crate::pro::broadcast(&sess, a)?;
            emit(json!({"type": "crm_changed", "acc": sess.id}));
            Ok(r)
        }
        "ai.models" => crate::ai::list_models(),
        "ai.label_cfg" => Ok(crate::auto::label_cfg(&*c.session(s(a, "acc")?)?)),
        "ai.label_cfg_save" => crate::auto::label_cfg_save(&*c.session(s(a, "acc")?)?, a),
        "ai.label_now" => Ok(json!(crate::auto::label_now(&*c.session(s(a, "acc")?)?, s(a, "conv")?)?)),
        "ai.summary" => Ok(json!(crate::auto::summarize(&*c.session(s(a, "acc")?)?, s(a, "conv")?, a.get("count").and_then(|v| v.as_i64()))?)),
        "ai.receipt_cfg" => Ok(crate::auto::receipt_cfg(&*c.session(s(a, "acc")?)?)),
        "ai.receipt_cfg_save" => crate::auto::receipt_cfg_save(&*c.session(s(a, "acc")?)?, a),
        "ai.read_receipt" => crate::auto::read_receipt_msg(&*c.session(s(a, "acc")?)?, s(a, "msg")?),
        "ai.transcribe" => crate::auto::transcribe_msg(&*c.session(s(a, "acc")?)?, s(a, "msg")?),
        "quick.cfg" => {
            let sess = c.session(s(a, "acc")?)?;
            let mut v = crate::auto::quick_cfg(&sess);
            v["builtin"] = json!(crate::auto::BUILTIN.iter().map(|(n, d)| json!({"name": n, "desc": d})).collect::<Vec<_>>());
            Ok(v)
        }
        "quick.cfg_save" => crate::auto::quick_cfg_save(&*c.session(s(a, "acc")?)?, a),
        "quick.render" => Ok(json!(crate::auto::quick_render(&*c.session(s(a, "acc")?)?, s(a, "conv")?, s(a, "text")?))),
        "remind.cfg" => Ok(crate::auto::remind_cfg(&*c.session(s(a, "acc")?)?)),
        "remind.cfg_save" => crate::auto::remind_cfg_save(&*c.session(s(a, "acc")?)?, a),
        "remind.list" => Ok(crate::auto::all_reminders(c, b(a, "pending"))),
        "remind.add" => {
            let sess = c.session(s(a, "acc")?)?;
            Ok(crate::auto::add_reminder(&sess, s(a, "conv")?, a.get("at").and_then(|v| v.as_i64()).ok_or_else(|| anyhow!("missing argument: at"))?, s(a, "text")?, "manual"))
        }
        "remind.update" => crate::auto::update_reminder(&*c.session(s(a, "acc")?)?, s(a, "id")?, a),
        "remind.parse" => {
            let sess = c.session(s(a, "acc")?)?;
            let cfg = crate::auto::remind_cfg(&sess);
            let now = crate::crm::local(crate::util::now_ms());
            Ok(crate::auto::parse_when(s(a, "text")?, now, &cfg).map(|t| json!(t.format("%d/%m/%Y %H:%M").to_string())).unwrap_or(Value::Null))
        }
        "ai.key_status" => Ok(crate::ai::key_status()),
        "ai.set_key" => crate::ai::set_key(so(a, "key").as_deref().unwrap_or("")).map(|_| crate::ai::key_status()),
        "ai.set_model" => crate::ai::set_model(s(a, "model")?).map(|_| crate::ai::key_status()),
        "ai.cfg" => Ok(crate::ai::config(&*c.session(s(a, "acc")?)?)),
        "ai.cfg_save" => crate::ai::save_config(&*c.session(s(a, "acc")?)?, a),
        "ai.log" => Ok(crate::ai::log(&*c.session(s(a, "acc")?)?)),
        "ai.suggest" => Ok(json!(crate::ai::suggest(&*c.session(s(a, "acc")?)?, s(a, "conv")?)?)),
        "crm.tags" => {
            let sess = c.session(s(a, "acc")?)?;
            Ok(json!(sess.db.with_conn(crate::crm::store::all_tags)?))
        }
        "crm.contact_set" => {
            // Legacy: tags/note/birthday/opt-out for a friend or roster person.
            let sess = c.session(s(a, "acc")?)?;
            let id = s(a, "id")?.to_string();
            let pid = if id.starts_with("p_") { id } else { crate::crm::people::adopt_friend(&sess, id.trim_start_matches("f_"))? };
            let cur = sess.db.with_conn(crate::crm::store::recipients)?.into_iter().find(|x| x["key"].as_str() == Some(pid.as_str())).unwrap_or(Value::Null);
            let mut body = json!({"id": pid, "name": cur["name"], "phone": cur["phone"], "uid": cur["uid"], "segment": cur["segment"]});
            body["tags"] = a.get("tags").cloned().unwrap_or(Value::Null);
            body["note"] = json!(so(a, "note").unwrap_or_default());
            body["birthday"] = json!(so(a, "birthday").unwrap_or_default());
            body["optOut"] = json!(b(a, "optOut"));
            Ok(crate::crm::people::save(&sess, &body)?)
        }
        "crm.people" => {
            let sess = c.session(s(a, "acc")?)?;
            let (q, tag, view) = (so(a, "q").unwrap_or_default(), so(a, "tag").unwrap_or_default(), so(a, "view").unwrap_or_else(|| "all".into()));
            Ok(json!(sess.db.with_conn(|x| crate::crm::store::people_view(x, &q, &tag, &view))?))
        }
        "crm.people_summary" => {
            let sess = c.session(s(a, "acc")?)?;
            Ok(crate::crm::people::summary(&sess)?)
        }
        "crm.person_save" => {
            let sess = c.session(s(a, "acc")?)?;
            let r = crate::crm::people::save(&sess, a)?;
            if b(a, "match") {
                let id = r["id"].as_str().unwrap_or("").to_string();
                let m = crate::crm::people::match_all(&sess, Some(&[id]), true)?;
                return Ok(json!({"id": r["id"], "match": m}));
            }
            Ok(r)
        }
        "crm.person_delete" => {
            let sess = c.session(s(a, "acc")?)?;
            crate::crm::people::delete(&sess, s(a, "id")?)?;
            Ok(Value::Null)
        }
        "crm.import" => {
            let sess = c.session(s(a, "acc")?)?;
            let path = s(a, "path")?.to_string();
            let bytes = std::fs::read(&path).map_err(|_| anyhow!("Không đọc được file"))?;
            let _ = std::fs::remove_file(&path);
            let name = so(a, "name").unwrap_or_else(|| path.clone());
            let mut r = crate::crm::people::import(&sess, &bytes, &name, &so(a, "segment").unwrap_or_default())?;
            if b(a, "match") {
                let ids: Vec<String> = r["ids"].as_array().map(|x| x.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default();
                r["match"] = crate::crm::people::match_all(&sess, Some(&ids), false)?;
            }
            Ok(r)
        }
        "crm.match" => {
            let sess = c.session(s(a, "acc")?)?;
            let ids = strs(a, "ids");
            Ok(crate::crm::people::match_all(&sess, if ids.is_empty() { None } else { Some(&ids) }, b(a, "retry"))?)
        }
        "crm.bday_cfg" => Ok(crate::crm::birthday::config(&*c.session(s(a, "acc")?)?)),
        "crm.bday_cfg_save" => Ok(crate::crm::birthday::save_config(&*c.session(s(a, "acc")?)?, a)?),
        "crm.bday_now" => crate::crm::birthday::send_now(&c.session(s(a, "acc")?)?),
        "crm.bday_batches" => {
            let sess = c.session(s(a, "acc")?)?;

            crate::crm::birthday::tick(&sess, crate::util::now_ms());
            Ok(json!(crate::crm::birthday::batches(&sess)?))
        }
        "crm.bday_manual" => Ok(json!(crate::crm::birthday::manual_list(&*c.session(s(a, "acc")?)?)?)),
        "crm.bday_manual_save" => Ok(crate::crm::birthday::manual_save_many(&*c.session(s(a, "acc")?)?, a)?),
        "crm.bday_manual_rematch" => Ok(crate::crm::birthday::manual_rematch(&*c.session(s(a, "acc")?)?)?),
        "crm.bday_manual_delete" => { crate::crm::birthday::manual_delete(&*c.session(s(a, "acc")?)?, s(a, "id")?)?; Ok(Value::Null) }
        "crm.cal_list" => Ok(crate::crm::calendar::list(&*c.session(s(a, "acc")?)?)?),
        "crm.cal_save" => Ok(crate::crm::calendar::save(&*c.session(s(a, "acc")?)?, a)?),
        "crm.cal_save_many" => Ok(crate::crm::calendar::save_many(&*c.session(s(a, "acc")?)?, a)?),
        "crm.cal_send_now" => { crate::crm::calendar::send_now(&c.session(s(a, "acc")?)?, s(a, "id")?)?; Ok(Value::Null) }
        "crm.cal_delete" => { crate::crm::calendar::delete(&*c.session(s(a, "acc")?)?, s(a, "id")?)?; Ok(Value::Null) }
        "crm.bday_manual_import" => {
            let sess = c.session(s(a, "acc")?)?;
            let path = s(a, "path")?.to_string();
            let bytes = std::fs::read(&path).map_err(|_| anyhow!("Không đọc được file"))?;
            let _ = std::fs::remove_file(&path);
            Ok(crate::crm::birthday::manual_import_file(&sess, &bytes, &so(a, "name").unwrap_or_default(), &so(a, "groupConv").unwrap_or_default())?)
        }
        "crm.cal_import" => {
            let sess = c.session(s(a, "acc")?)?;
            let path = s(a, "path")?.to_string();
            let bytes = std::fs::read(&path).map_err(|_| anyhow!("Không đọc được file"))?;
            let _ = std::fs::remove_file(&path);
            Ok(crate::crm::calendar::import_file(&sess, &bytes, &so(a, "name").unwrap_or_default(), a)?)
        }
        "crm.bday_manual_update" => { crate::crm::birthday::manual_update(&*c.session(s(a, "acc")?)?, a)?; Ok(Value::Null) }
        "crm.friend_cfg" => Ok(crate::crm::friend::config(&*c.session(s(a, "acc")?)?)),
        "crm.friend_cfg_save" => Ok(crate::crm::friend::save_config(&*c.session(s(a, "acc")?)?, a)?),
        "crm.friend_run" => Ok(crate::crm::friend::run(&c.session(s(a, "acc")?)?)?),
        "crm.friend_requests" => Ok(c.session(s(a, "acc")?)?.remote_wait("friend_requests", json!({}))?),
        "crm.bday_drive_scan" => Ok(crate::crm::drive::scan(&*c.session(s(a, "acc")?)?, so(a, "link").as_deref().unwrap_or(""))?),
        "crm.bday_upcoming" => Ok(crate::crm::birthday::upcoming(&*c.session(s(a, "acc")?)?, i(a, "days", 90))?),
        "crm.bday_approve" => {
            let sess = c.session(s(a, "acc")?)?;
            let inc = a.get("include").map(|_| strs(a, "include"));
            crate::crm::birthday::approve(&sess, s(a, "day")?, inc.as_deref())?;
            Ok(Value::Null)
        }
        "crm.bday_cancel" => {
            crate::crm::birthday::cancel(&*c.session(s(a, "acc")?)?, s(a, "day")?)?;
            Ok(Value::Null)
        }
        "crm.bday_send" => {
            let sess = c.session(s(a, "acc")?)?;
            crate::crm::birthday::send_one(&sess, s(a, "key")?, so(a, "templateId").as_deref())?;
            Ok(Value::Null)
        }
        "crm.relay_cfg" => Ok(crate::crm::relay::config(&*c.session(s(a, "acc")?)?)),
        "crm.relay_cfg_save" => Ok(crate::crm::relay::save_config(&*c.session(s(a, "acc")?)?, a)?),
        "crm.relay_inbox" => {
            let sess = c.session(s(a, "acc")?)?;
            Ok(json!(crate::crm::relay::inbox(&sess, &so(a, "filter").unwrap_or_default(), i(a, "limit", 200))?))
        }
        "crm.report_cfg" => Ok(crate::crm::report::config(&*c.session(s(a, "acc")?)?)),
        "crm.report_cfg_save" => Ok(crate::crm::report::save_config(&*c.session(s(a, "acc")?)?, a)?),
        "crm.report_log" => Ok(json!(crate::crm::report::history(&*c.session(s(a, "acc")?)?))),
        "crm.birthdays" => {
            let sess = c.session(s(a, "acc")?)?;
            Ok(json!(crate::crm::upcoming_birthdays(&sess, i(a, "days", 30).clamp(0, 366))?))
        }
        "crm.templates" => {
            let sess = c.session(s(a, "acc")?)?;
            Ok(json!(sess.db.with_conn(crate::crm::store::templates)?))
        }
        "crm.template_save" => crm_template_save(c, a),
        "crm.template_delete" => {
            let sess = c.session(s(a, "acc")?)?;
            let id = s(a, "id")?;
            sess.db.with_conn(|x| x.execute("UPDATE crm_templates SET is_deleted=1, updated=?2 WHERE id=?1", rusqlite::params![id, crate::util::now_ms()]))?;
            Ok(Value::Null)
        }
        "crm.preview" => {
            let sess = c.session(s(a, "acc")?)?;
            let body = crate::crm::render(s(a, "body")?, &so(a, "name").unwrap_or_else(|| "Nguyễn Văn An".into()), &so(a, "birthday").unwrap_or_else(|| "10/12/1990".into()), crate::util::now_ms());
            let _ = sess;
            let (text, spans) = crate::text::format::parse(&body);
            Ok(json!({"body": text, "fmt": spans}))
        }
        "crm.jobs" => {
            let sess = c.session(s(a, "acc")?)?;
            Ok(json!(sess.db.with_conn(crate::crm::store::jobs)?))
        }
        "crm.job_save" => {
            let sess = c.session(s(a, "acc")?)?;
            let r = crate::crm::save_job(&sess, a)?;
            emit(json!({"type": "crm_changed", "acc": sess.id}));
            Ok(r)
        }
        "crm.job_delete" => {
            let sess = c.session(s(a, "acc")?)?;
            let id = s(a, "id")?;
            sess.db.with_conn(|x| x.execute("UPDATE crm_jobs SET is_deleted=1, enabled=0 WHERE id=?1", [id]))?;
            Ok(Value::Null)
        }
        "crm.job_toggle" => {
            let sess = c.session(s(a, "acc")?)?;
            let id = s(a, "id")?;
            let job = sess.db.with_conn(|x| crate::crm::store::job(x, id))?.ok_or_else(|| anyhow!("Không tìm thấy lịch"))?;
            let on = b(a, "enabled");
            let next = if on { crate::crm::compute_next(&job, crate::util::now_ms()) } else { job["nextRun"].as_i64() };
            sess.db.with_conn(|x| x.execute("UPDATE crm_jobs SET enabled=?2, next_run=?3 WHERE id=?1", rusqlite::params![id, on as i64, next]))?;
            Ok(Value::Null)
        }
        "crm.job_run" => {
            let sess = c.session(s(a, "acc")?)?;
            Ok(json!(crate::crm::run_job_now(&sess, s(a, "id")?)?))
        }
        "crm.send_now" => {
            let sess = c.session(s(a, "acc")?)?;
            Ok(json!(crate::crm::send_now(&sess, s(a, "templateId")?, &strs(a, "convs"), &strs(a, "contacts"))?))
        }
        "crm.log" => {
            let sess = c.session(s(a, "acc")?)?;
            let pending = sess.db.with_conn(|x| crate::crm::store::pending_count(x));
            Ok(json!({"items": sess.db.with_conn(|x| crate::crm::store::log(x, i(a, "limit", 100).clamp(1, 500)))?, "pending": pending}))
        }
        "crm.queue_clear" => {
            let sess = c.session(s(a, "acc")?)?;
            sess.db.with_conn(|x| x.execute("UPDATE crm_queue SET status=2, error='Đã huỷ' WHERE status=0", []))?;
            Ok(Value::Null)
        }
        "crm.settings" => {
            let sess = c.session(s(a, "acc")?)?;
            if a.get("intervalSec").is_some() {
                let iv = i(a, "intervalSec", crate::crm::DEFAULT_INTERVAL_SEC);
                let cap = i(a, "dailyCap", crate::crm::DEFAULT_DAILY_CAP);
                if !(3..=3600).contains(&iv) || !(1..=1000).contains(&cap) {
                    return Err(anyhow!("Khoảng cách 3–3600 giây, giới hạn 1–1000 tin/ngày"));
                }
                sess.db.kv_set("crm_interval", &iv.to_string())?;
                sess.db.kv_set("crm_daily_cap", &cap.to_string())?;
            }
            let (iv, cap) = crate::crm::settings(&sess);
            Ok(json!({"intervalSec": iv, "dailyCap": cap}))
        }

        // ---------- storage ----------
        "cache.stats" => {
            let mut out = Vec::new();
            for sess in c.sessions() {
                let convs = sess.db.cache_stats()?;
                let total: i64 = convs.iter().filter_map(|x| x["bytes"].as_i64()).sum();
                let dbsize = std::fs::metadata(sess.db.dir.join(format!("db_{}.db", sess.id))).map(|m| m.len()).unwrap_or(0);
                out.push(json!({"acc": sess.id, "label": *sess.label.read(), "bytes": total, "dbBytes": dbsize, "convs": convs}));
            }
            Ok(json!(out))
        }
        "cache.clear" => {
            let sess = c.session(s(a, "acc")?)?;
            Ok(json!(sess.db.media_clear(so(a, "conv").as_deref())?))
        }

        // ---------- friends ----------
        "friends.inactive" => Ok(json!(c.session(s(a, "acc")?)?.db.inactive_friends(i(a, "days", 30))?)),

        // ---------- OTA ----------
        "ota.check" => {
            let url = so(a, "url").or_else(|| c.master.get("ota_url")).ok_or_else(|| anyhow!("Chưa cấu hình địa chỉ cập nhật"))?;
            let cur = i(a, "current", 0);
            c.rt.block_on(crate::ota::check(&url, cur))
        }
        "ota.download" => {
            let (url, sha, dest) = (s(a, "url")?.to_string(), so(a, "sha256").unwrap_or_default(), s(a, "dest")?.to_string());
            c.rt.block_on(crate::ota::download(&url, &sha, &dest))?;
            Ok(Value::Null)
        }

        // ---------- developer ----------
        "dev.seed" => {
            let sess = c.session(s(a, "acc")?)?;
            let n = i(a, "count", 100_000).clamp(1, 500_000);
            let conv = format!("perf_{}", crypto::random_id(""));
            sess.db.ensure_conversation(&conv, &format!("Kiểm thử {} tin", n), 0)?;
            let t = std::time::Instant::now();
            sess.db.seed_bulk(&conv, n, &sess.uid)?;
            crate::events::emit(json!({"type": "conv_changed", "acc": sess.id}));
            Ok(json!({"conv": conv, "ms": t.elapsed().as_millis() as i64}))
        }
        "dev.fold" => Ok(json!(normalize::fold(s(a, "text")?))),
        _ => Err(anyhow!("unknown method: {}", method)),
    }
}

/// Save a CRM template. `attach` items are either kept media `{id,...}` or new
/// files `{path,name,mime,kind}` that get stored encrypted in the account.
/// Store picked files of a template in the encrypted media store (keeps already stored ones).
pub fn store_attach(sess: &crate::session::Session, items: &[Value]) -> Result<Vec<Value>> {
    let mut out = Vec::new();
    for it in items.iter().take(60) {
        let part = it.get("part").cloned().unwrap_or(Value::Null);
        if it.get("id").and_then(|v| v.as_str()).is_some() || it["kind"] == "fmt" {
            out.push(it.clone());
            continue;
        }
        let path = it.get("path").and_then(|v| v.as_str()).ok_or_else(|| anyhow!("Thiếu tệp"))?;
        let fname = it.get("name").and_then(|v| v.as_str()).unwrap_or("tep").to_string();
        let mime = it.get("mime").and_then(|v| v.as_str()).unwrap_or("application/octet-stream").to_string();
        let k = it.get("kind").and_then(|v| v.as_str()).unwrap_or("file");
        let mut v = if k == "image" {
            let st = crate::media::store_image(&sess.db, "crm", &std::fs::read(path)?)?;
            json!({"id": st.id, "kind": "image", "name": fname, "mime": "image/jpeg", "w": st.width, "h": st.height, "size": st.size})
        } else {
            let kk = if k == "video" { kind::VIDEO } else { kind::FILE };
            let st = crate::media::store_file(&sess.db, "crm", kk, path, &fname, &mime)?;
            json!({"id": st.id, "kind": k, "name": fname, "mime": mime, "size": st.size})
        };
        if !part.is_null() {
            v["part"] = part;
        }
        out.push(v);
    }
    Ok(out)
}

fn crm_template_save(c: &AccountManager, a: &Value) -> Result<Value> {
    let sess = c.session(s(a, "acc")?)?;
    let name = s(a, "name")?.trim().to_string();
    let body = s(a, "body")?.to_string();
    if name.is_empty() {
        return Err(anyhow!("Nhập tên mẫu"));
    }
    let items = a.get("attach").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    if body.trim().is_empty() && items.is_empty() {
        return Err(anyhow!("Mẫu cần nội dung hoặc tệp đính kèm"));
    }
    if body.chars().count() > 20000 {
        return Err(anyhow!("Nội dung tối đa 20000 ký tự"));
    }
    let out = store_attach(&sess, &items)?;
    let id = so(a, "id").filter(|x| !x.is_empty()).unwrap_or_else(|| crypto::random_id("tpl_"));
    sess.db.with_conn(|x| crate::crm::store::template_save(x, &id, &name, &body, &json!(out)))?;
    Ok(sess.db.with_conn(|x| crate::crm::store::template(x, &id))?.unwrap_or(Value::Null))
}

fn custom_tabs(sess: &crate::session::Session) -> Vec<Value> {
    sess.db.kv_get("chat_tabs").and_then(|v| serde_json::from_str::<Vec<Value>>(&v).ok()).unwrap_or_default()
}

fn save_custom_tabs(sess: &crate::session::Session, tabs: &[Value]) -> Result<()> {
    sess.db.kv_set("chat_tabs", &Value::Array(tabs.to_vec()).to_string())
}

fn send_media(c: &AccountManager, a: &Value) -> Result<Value> {
    let sess = c.session(s(a, "acc")?)?;
    let conv = s(a, "conv")?;
    let paths = strs(a, "paths");
    let names = strs(a, "names");
    let mimes = strs(a, "mimes");
    if paths.is_empty() {
        return Err(anyhow!("Chưa chọn tệp"));
    }
    let kind_s = s(a, "kind")?;
    let result = (|| -> Result<Value> {
        match kind_s {
            "image" => {
                let mut items = Vec::new();
                let mut odd = Vec::new();
                for (idx, p) in paths.iter().take(30).enumerate() {
                    let bytes = std::fs::read(p)?;
                    let original = so(a, "quality").as_deref() != Some("hd");
                    match crate::media::store_image_q(&sess.db, conv, &bytes, original) {
                        Ok(st) => items.push(json!({"id": st.id, "w": st.width, "h": st.height, "size": st.size})),
                        // Formats the decoder does not know (HEIC, RAW…) still go out, as a file.
                        Err(_) => odd.push(idx),
                    }
                }
                let mut last = Value::Null;
                if !items.is_empty() {
                    last = sess.send(conv, kind::IMAGE, String::new(), Value::Null, so(a, "replyTo"), json!({"items": items}), None, None)?;
                }
                for idx in odd {
                    let name = names.get(idx).cloned().unwrap_or_else(|| "anh".into());
                    let mime = mimes.get(idx).cloned().unwrap_or_else(|| "application/octet-stream".into());
                    let st = crate::media::store_file(&sess.db, conv, kind::FILE, &paths[idx], &name, &mime)?;
                    let attach = json!({"items": [{"id": st.id}], "name": name, "size": st.size, "mime": mime});
                    last = sess.send(conv, kind::FILE, String::new(), Value::Null, None, attach, None, None)?;
                }
                Ok(last)
            }
            "file" | "video" | "voice" => {
                let k = match kind_s {
                    "video" => kind::VIDEO,
                    "voice" => kind::VOICE,
                    _ => kind::FILE,
                };
                let mut last = Value::Null;
                for (idx, p) in paths.iter().enumerate() {
                    let name = names.get(idx).cloned().unwrap_or_else(|| "tep".into());
                    let mime = mimes.get(idx).cloned().unwrap_or_else(|| "application/octet-stream".into());
                    let st = crate::media::store_file(&sess.db, conv, k, p, &name, &mime)?;
                    let mut item = json!({"id": st.id});
                    if k == kind::VIDEO {
                        // Preview frame + metadata extracted by the UI (MediaMetadataRetriever).
                        if let Some(tp) = so(a, "thumbPath") {
                            if let Ok(jpeg) = std::fs::read(&tp) {
                                let _ = crate::media::store_thumb(&sess.db, &st.id, &jpeg);
                            }
                            let _ = std::fs::remove_file(&tp);
                        }
                        item["w"] = json!(i(a, "width", 0));
                        item["h"] = json!(i(a, "height", 0));
                    }
                    let attach = json!({"items": [item], "name": name, "size": st.size, "mime": mime, "durationMs": i(a, "durationMs", 0)});
                    last = sess.send(conv, k, String::new(), Value::Null, so(a, "replyTo"), attach, None, None)?;
                }
                Ok(last)
            }
            _ => Err(anyhow!("unknown media kind")),
        }
    })();
    // Temp copies made by the UI are always removed.
    for p in &paths {
        let _ = std::fs::remove_file(p);
    }
    result
}

fn forward(c: &AccountManager, a: &Value) -> Result<Value> {
    let src = c.session(s(a, "acc")?)?;
    let dst = c.session(s(a, "dstAcc")?)?;
    let dst_conv = s(a, "dstConv")?;
    let (k, body, fmt, mut attach, sender) = src.db.raw(s(a, "msg")?).ok_or_else(|| anyhow!("Không tìm thấy tin nhắn"))?;
    if k == kind::POLL {
        return Err(anyhow!("Không thể chuyển tiếp bình chọn"));
    }
    if let Some(items) = attach.get_mut("items").and_then(|v| v.as_array_mut()) {
        let name = String::new();
        for it in items.iter_mut() {
            if let Some(id) = it.get("id").and_then(|v| v.as_str()).map(String::from) {
                let new_id = crate::media::copy_between(&src.db, &dst.db, &id, dst_conv, k, &name, "")?;
                it["id"] = json!(new_id);
            }
        }
    }
    if let Some(o) = attach.as_object_mut() {
        o.remove("preview");
    }
    let from = if src.id == dst.id { sender } else { format!("{} ({})", sender, src.label.read()) };
    dst.send(dst_conv, k, body, fmt, None, attach, None, Some(from))
}

fn search(c: &AccountManager, a: &Value) -> Result<Value> {
    let q = s(a, "q")?;
    let scope = s(a, "scope")?; // conv | acc | all
    let Some(fts) = normalize::fts_query(q) else { return Ok(json!({"convs": [], "msgs": []})) };
    let folded = normalize::fold(q.trim());
    let sessions = if scope == "all" { c.sessions() } else { vec![c.session(s(a, "acc")?)?] };
    let conv_filter = if scope == "conv" { so(a, "conv") } else { None };
    let mut convs = Vec::new();
    let mut msgs = Vec::new();
    for sess in sessions {
        let label = sess.label.read().clone();
        if conv_filter.is_none() {
            for mut cv in sess.db.search_conversations(&folded, 20)? {
                cv["acc"] = json!(sess.id);
                cv["accLabel"] = json!(label);
                convs.push(cv);
            }
        }
        for mut m in sess.db.search_messages(&fts, conv_filter.as_deref(), 100)? {
            let conv = m["conv"].as_str().unwrap_or("").to_string();
            m["acc"] = json!(sess.id);
            m["accLabel"] = json!(label);
            m["convTitle"] = json!(sess.db.conv_title(&conv));
            msgs.push(m);
        }
    }
    msgs.sort_by(|x, y| y["ts"].as_i64().cmp(&x["ts"].as_i64()));
    msgs.truncate(150);
    Ok(json!({"convs": convs, "msgs": msgs}))
}

static ONLINES: once_cell::sync::Lazy<parking_lot::Mutex<std::collections::HashMap<String, (i64, Value)>>> = once_cell::sync::Lazy::new(Default::default);
static LAST_ONLINE: once_cell::sync::Lazy<parking_lot::Mutex<std::collections::HashMap<(String, String), (i64, Value)>>> =
    once_cell::sync::Lazy::new(|| parking_lot::Mutex::new(std::collections::HashMap::new()));
