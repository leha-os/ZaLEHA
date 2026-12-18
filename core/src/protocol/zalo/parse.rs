//! Convert Zalo wire messages into the core's RemoteMessage model.

use super::client::{vstr, zalo_to_emoji};
use crate::protocol::{kind, RemoteMessage};
use crate::text::format::Span;
use serde_json::{json, Value};

/// Zalo text style code -> our span style.
fn style_from_zalo(st: &str) -> Option<(&'static str, Option<&'static str>)> {
    Some(match st {
        "b" => ("b", None),
        "i" => ("i", None),
        "u" => ("u", None),
        "s" => ("s", None),
        "c_db342e" => ("color", Some("red")),
        "c_f27806" => ("color", Some("orange")),
        "c_f7b503" => ("color", Some("yellow")),
        "c_15a85f" => ("color", Some("green")),
        "f_18" => ("big", None),
        "f_13" => ("small", None),
        "lst_1" => ("ul", None),
        "lst_2" => ("ol", None),
        _ => return None,
    })
}

/// Our span -> Zalo style code (only styles Zalo can render).
pub fn style_to_zalo(sp: &Span) -> Option<String> {
    Some(match sp.t.as_str() {
        "b" | "i" | "u" | "s" => sp.t.clone(),
        "big" => "f_18".into(),
        "small" => "f_13".into(),
        "ul" => "lst_1".into(),
        "ol" => "lst_2".into(),
        "color" => match sp.v.as_deref().unwrap_or("") {
            "red" | "pink" | "purple" => "c_db342e".into(),
            "orange" => "c_f27806".into(),
            "yellow" => "c_f7b503".into(),
            "green" | "blue" => "c_15a85f".into(),
            _ => return None,
        },
        _ => return None,
    })
}

pub fn spans_to_styles(fmt: &Value) -> Vec<Value> {
    let spans: Vec<Span> = serde_json::from_value(fmt.clone()).unwrap_or_default();
    spans
        .iter()
        .filter_map(|sp| style_to_zalo(sp).map(|st| json!({"start": sp.s, "len": sp.e.saturating_sub(sp.s), "st": st})))
        .collect()
}

/// Zalo `mentions` ([{uid,pos,len,type}], array or JSON string) as "mention" spans (v = uid, "-1" = @All).
pub fn mentions_to_spans(m: &Value) -> Vec<Value> {
    let m = match m {
        Value::String(s) => serde_json::from_str(s).unwrap_or(Value::Null),
        v => v.clone(),
    };
    m.as_array()
        .map(|l| {
            l.iter()
                .filter_map(|x| {
                    let pos = num(x.get("pos")?);
                    let len = num(x.get("len")?);
                    let uid = vstr(x, "uid");
                    (len > 0 && !uid.is_empty()).then(|| json!({"s": pos, "e": pos + len, "t": "mention", "v": uid}))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// "mention" spans of an outgoing message in Zalo's format.
pub fn spans_to_mentions(fmt: &Value) -> Vec<Value> {
    fmt.as_array()
        .map(|l| {
            l.iter()
                .filter(|sp| vstr(sp, "t") == "mention")
                .map(|sp| {
                    let uid = vstr(sp, "v");
                    let s = num(sp.get("s").unwrap_or(&Value::Null));
                    let e = num(sp.get("e").unwrap_or(&Value::Null));
                    json!({"pos": s, "uid": uid, "len": e - s, "type": if uid == "-1" { 1 } else { 0 }})
                })
                .collect()
        })
        .unwrap_or_default()
}

fn styles_to_spans(props: &Value) -> Value {
    let props = match props {
        Value::String(s) => serde_json::from_str(s).unwrap_or(Value::Null),
        v => v.clone(),
    };
    let mut out = Vec::new();
    for s in props.get("styles").and_then(|v| v.as_array()).cloned().unwrap_or_default() {
        let start = s.get("start").and_then(|v| v.as_i64()).unwrap_or(0);
        let len = s.get("len").and_then(|v| v.as_i64()).unwrap_or(0);
        for code in vstr(&s, "st").split(',') {
            if let Some((style, val)) = style_from_zalo(code.trim()) {
                out.push(json!({"s": start, "e": start + len, "t": style, "v": val}));
            }
        }
    }
    if out.is_empty() { Value::Null } else { Value::Array(out) }
}

fn num(v: &Value) -> i64 {
    v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)).or_else(|| v.as_str().and_then(|s| s.trim().parse::<f64>().ok()).map(|f| f as i64)).unwrap_or(0)
}

/// MIME type from a file name (so received files open in the right app).
pub fn mime_of(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or("").to_lowercase().as_str() {
        "pdf" => "application/pdf",
        "doc" => "application/msword",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xls" => "application/vnd.ms-excel",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "ppt" => "application/vnd.ms-powerpoint",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "txt" => "text/plain",
        "zip" => "application/zip",
        "rar" => "application/vnd.rar",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "mp4" => "video/mp4",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "apk" => "application/vnd.android.package-archive",
        _ => "application/octet-stream",
    }
}

fn param(content: &Value, k: &str) -> Value {
    content
        .get("params")
        .and_then(|p| match p {
            Value::String(s) => serde_json::from_str::<Value>(s).ok(),
            v => Some(v.clone()),
        })
        .and_then(|p| p.get(k).cloned())
        .unwrap_or(Value::Null)
}


/// First http(s) URL among `keys`, looked up in the content and in its `params` (string or object).
/// Phone-sync attachments use other names (hdUrl, normalUrl, oriUrl, thumbUrl...) than the web.
fn url_of(content: &Value, keys: &[&str]) -> String {
    for k in keys {
        for v in [content.get(*k).cloned().unwrap_or(Value::Null), param(content, k)] {
            if let Value::String(s) = v {
                if s.starts_with("http") {
                    return s;
                }
            }
        }
    }
    String::new()
}

fn urls_of(content: &Value, keys: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for k in keys {
        for v in [content.get(*k).cloned().unwrap_or(Value::Null), param(content, k)] {
            if let Value::String(s) = v {
                if s.starts_with("http") && !out.contains(&s) { out.push(s); }
            }
        }
    }
    out
}
fn caption_of(content: &Value) -> String {
    for k in ["description", "desc", "title", "msg", "message", "text"] {
        let v = match content.get(k) { Some(Value::String(s)) => s.trim().to_string(), _ => String::new() };
        if !v.is_empty() && !v.starts_with("http") && !v.starts_with('{') { return v; }
        if let Value::String(s) = param(content, k) {
            let s = s.trim().to_string();
            if !s.is_empty() && !s.starts_with("http") && !s.starts_with('{') { return s; }
        }
    }
    String::new()
}
const FULL_KEYS: &[&str] = &["href", "hd", "hdUrl", "oriUrl", "originUrl", "normalUrl", "url", "rawUrl", "fileUrl"];
const THUMB_KEYS: &[&str] = &["thumb", "thumbUrl", "thumbnail", "normalUrl", "smallUrl"];

/// Best readable text of an unknown message object.
fn text_of(content: &Value) -> String {
    for k in ["title", "description", "desc", "msg", "message", "text", "content"] {
        let t = match content.get(k) { Some(Value::String(s)) => s.trim().to_string(), _ => String::new() };
        if !t.is_empty() && !t.starts_with('{') {
            return t;
        }
        if let Value::String(s) = param(content, k) {
            if !s.trim().is_empty() && !s.starts_with('{') { return s.trim().to_string(); }
        }
    }
    String::new()
}


/// Content as an object: it may be an object, a JSON string, or carry the real
/// fields inside `params` (object or JSON string).
fn content_obj(content: &Value) -> Value {
    match content {
        Value::String(x) if x.trim_start().starts_with('{') => serde_json::from_str::<Value>(x).unwrap_or(Value::Null),
        Value::Object(_) => content.clone(),
        _ => Value::Null,
    }
}

/// First non-empty string among `keys`, looked up in the content object and in
/// its `params` (both levels, either shape).
fn field_str(content: &Value, keys: &[&str]) -> String {
    let obj = content_obj(content);
    for k in keys {
        let v = vstr(&obj, k);
        if !v.trim().is_empty() && !v.trim_start().starts_with('{') { return v.trim().to_string(); }
        if let Value::String(x) = param(&obj, k) {
            if !x.trim().is_empty() && !x.trim_start().starts_with('{') { return x.trim().to_string(); }
        }
        // params may itself be the object holding the fields (board topics).
        let pv = param(&obj, "params");
        let v = vstr(&pv, k);
        if !v.trim().is_empty() { return v.trim().to_string(); }
    }
    String::new()
}

fn field_num(content: &Value, keys: &[&str]) -> i64 {
    let obj = content_obj(content);
    for k in keys {
        let n = num(&obj.get(*k).cloned().unwrap_or(Value::Null));
        if n != 0 { return n; }
        let n = num(&param(&obj, k));
        if n != 0 { return n; }
        let n = num(&param(&obj, "params").get(*k).cloned().unwrap_or(Value::Null));
        if n != 0 { return n; }
    }
    0
}

/// "Thứ Hai, 14 tháng 12 lúc 20:00" (Asia/Saigon, UTC+7) for a reminder start.
fn reminder_when(start_ms: i64) -> String {
    if start_ms <= 0 { return String::new(); }
    let ms = if start_ms < 10_000_000_000 { start_ms * 1000 } else { start_ms };
    let tz = chrono::FixedOffset::east_opt(7 * 3600).unwrap();
    match chrono::DateTime::from_timestamp_millis(ms) {
        Some(dt) => {
            let d = dt.with_timezone(&tz);
            let wd = ["Thứ Hai", "Thứ Ba", "Thứ Tư", "Thứ Năm", "Thứ Sáu", "Thứ Bảy", "Chủ Nhật"]
                [chrono::Datelike::weekday(&d).num_days_from_monday() as usize];
            format!("{}, {} tháng {} lúc {}", wd, chrono::Datelike::day(&d), chrono::Datelike::month(&d), d.format("%H:%M"))
        }
        None => String::new(),
    }
}

fn friendly_type(mt: &str) -> &'static str {
    match mt {
        m if m.contains("todo") => "Giao việc",
        m if m.contains("location") => "Vị trí",
        m if m.contains("ecard") => "Thiệp",
        m if m.contains("zinstant") => "Tin tương tác",
        m if m.contains("webcontent") => "Nội dung web",
        m if m.contains("contact") || m.contains("user") => "Danh thiếp",
        m if m.contains("bank") || m.contains("pay") || m.contains("transfer") => "Chuyển khoản",
        m if m.contains("call") => "Cuộc gọi",
        m if m.contains("note") => "Ghi chú",
        m if m.contains("remind") => "Nhắc hẹn",
        _ => "Tin nhắn đặc biệt",
    }
}

pub fn remote_attach_id(url: &str) -> String {
    format!("r_{}", &crate::crypto::sha256_hex(url.as_bytes())[..24])
}

/// Returns (conv_id, RemoteMessage). `group` selects the thread type.
pub fn message(my_uid: &str, d: &Value, group: bool) -> Option<RemoteMessage> {
    let mut from = vstr(d, "uidFrom");
    let mut to = vstr(d, "idTo");
    let is_self = from == "0" || from == my_uid;
    if from == "0" {
        from = my_uid.to_string();
    }
    if to == "0" {
        to = my_uid.to_string();
    }
    let conv_id = if group { format!("g_{}", to) } else if is_self { format!("u_{}", to) } else { format!("u_{}", from) };
    let gid = vstr(d, "msgId");
    if gid.is_empty() {
        return None;
    }
    let mt = vstr(d, "msgType");
    let content = d.get("content").cloned().unwrap_or(Value::Null);
    let ts = vstr(d, "ts").parse::<i64>().unwrap_or_else(|_| crate::util::now_ms());
    let mut body = String::new();
    let mut fmt = Value::Null;
    let mut attach = Value::Null;
    // Genuine protocol cards (reminder / birthday e-card) are identified ONLY by
    // msgType/action here, never by words in the body: an ordinary text that
    // merely mentions "kế hoạch" / "nhắc hẹn" stays a normal text bubble.
    let action = {
        let a = field_str(&content, &["action", "actionId"]);
        if a.is_empty() { vstr(d, "action") } else { a }
    };
    let mt_l = mt.to_lowercase();
    let act_l = action.to_lowercase();
    // Board topics also carry notes/polls: only a board message with a start
    // time or the ⏰ emoji is a reminder.
    let is_reminder = mt_l.contains("remind") || act_l.contains("remind")
        || ((mt_l.contains("board") || act_l.contains("board"))
            && (field_num(&content, &["startTime", "remindTime"]) > 0
                || field_str(&content, &["emoji"]).contains('⏰')));
    let is_ecard = mt_l.contains("ecard") || mt_l.contains("zinstant")
        || act_l.contains("ecard") || act_l.contains("birthday");
    let k = match mt.as_str() {
        "webchat" | "chat.text" => {
            body = match &content { Value::String(s) => s.clone(), v => vstr(v, "title") };
            if crate::text::e2ee::is_ciphertext(&body) {
                // End-to-end encrypted chat: keep the original body in the DB and let
                // the display layer show the placeholder. Replacing it here destroyed
                // the message forever if the heuristic ever mis-fired.
            } else {
                fmt = styles_to_spans(d.pointer("/propertyExt/textProperties").unwrap_or(&d.get("textProperties").cloned().unwrap_or(Value::Null)));
                let ments = mentions_to_spans(d.get("mentions").unwrap_or(&Value::Null));
                if !ments.is_empty() {
                    let mut all = fmt.as_array().cloned().unwrap_or_default();
                    all.extend(ments);
                    fmt = Value::Array(all);
                }
            }
            kind::TEXT
        }
        "chat.photo" | "chat.gif" | "chat.doodle" => {
            // Photos: the HD/original URL first — "href" is often only the normal
            // (blurry) variant, which made received photos look soft.
            let url = url_of(&content, &["hdUrl", "oriUrl", "originUrl", "rawUrl", "hd", "href", "normalUrl", "url", "fileUrl"]);
            let thumb = url_of(&content, THUMB_KEYS);
            let url = if url.is_empty() { thumb.clone() } else { url };
            let w = param(&content, "width").as_i64().unwrap_or(0);
            let h = param(&content, "height").as_i64().unwrap_or(0);
            body = caption_of(&content);
            let urls = urls_of(&content, &["hdUrl", "oriUrl", "originUrl", "rawUrl", "hd", "href", "normalUrl", "url", "fileUrl", "thumbUrl", "thumb"]);
            attach = json!({"items": [{"id": remote_attach_id(&url), "url": url, "thumb": thumb, "w": w, "h": h, "urls": urls}]});
            let ments = mentions_to_spans(d.get("mentions").unwrap_or(&Value::Null));
            if !ments.is_empty() { fmt = Value::Array(ments); }
            kind::IMAGE
        }
        "chat.video.msg" => {
            body = caption_of(&content);
            let url = url_of(&content, FULL_KEYS);
            attach = json!({"items": [{"id": remote_attach_id(&url), "url": url, "thumb": url_of(&content, THUMB_KEYS)}], "name": "video.mp4", "mime": "video/mp4",
                            "durationMs": num(&param(&content, "duration"))});
            kind::VIDEO
        }
        "chat.voice" => {
            let url = url_of(&content, FULL_KEYS);
            // Same attach shape as local media: the UI and the media cache read `items`.
            let ext = url.split('?').next().and_then(|u| u.rsplit('.').next()).filter(|e| e.len() <= 4).unwrap_or("m4a").to_lowercase();
            let mime = match ext.as_str() { "aac" => "audio/aac", "amr" => "audio/amr", "ogg" | "opus" => "audio/ogg", "mp3" => "audio/mpeg", _ => "audio/mp4" };
            attach = json!({"items": [{"id": remote_attach_id(&url), "url": url}], "name": format!("voice.{ext}"), "mime": mime,
                            "durationMs": num(&param(&content, "duration"))});
            kind::VOICE
        }
        "share.file" => {
            let url = url_of(&content, FULL_KEYS);
            let name = vstr(&content, "title");
            attach = json!({"items": [{"id": remote_attach_id(&url), "url": url}], "name": name, "size": num(&param(&content, "fileSize")), "mime": mime_of(&name)});
            kind::FILE
        }
        "chat.sticker" => {
            body = "Sticker".into();
            let id = content.get("id").and_then(|v| v.as_i64().or_else(|| v.as_str().and_then(|s| s.parse().ok()))).unwrap_or(0);
            let mut z = content.clone();
            if id > 0 && z.is_object() {
                z["url"] = json!(sticker_url(id));
            }
            attach = json!({"zaloSticker": z});
            kind::STICKER
        }
        _ if is_reminder && !act_l.contains("call") => {
            // Genuine Zalo "Nhắc hẹn" (board topic): distinct card attach the UI
            // keys on (card.title == "Nhắc hẹn"); body is just title + when.
            let title = {
                let t = field_str(&content, &["title", "name", "msg", "message", "text", "description", "desc"]);
                let t = t.trim_start_matches('⏰').trim().to_string();
                if t.is_empty() || t == "Nhắc hẹn" { text_of(&content_obj(&content)) } else { t }
            };
            let title = title.trim_start_matches('⏰').trim().to_string();
            let when = {
                let w = reminder_when(field_num(&content, &["startTime", "start", "time", "at", "remindTime"]));
                if w.is_empty() { field_str(&content, &["when", "date", "timeText"]) } else { w }
            };
            let desc = match (title.is_empty(), when.is_empty()) {
                (false, false) => format!("{title}\n{when}"),
                (false, true) => title.clone(),
                _ => "Nhắc hẹn".to_string(),
            };
            body = desc.clone();
            attach = json!({"card": {"title": "Nhắc hẹn", "desc": desc, "image": "", "href": "", "action": action}});
            kind::SYSTEM
        }
        _ if is_ecard => {
            // Birthday / greeting e-card: image card, no raw URL in the body.
            let obj = content_obj(&content);
            let raw_title = {
                let t = field_str(&content, &["title", "name"]);
                if t.is_empty() { text_of(&obj) } else { t }
            };
            // "12/12 Sinh nhật của Le Ha" -> title "Sinh nhật của Le Ha", desc "12/12".
            let (mut title, mut desc) = (raw_title.clone(), field_str(&content, &["description", "desc", "subtitle"]));
            if let Some((d0, rest)) = raw_title.split_once(' ') {
                let dp: Vec<&str> = d0.split('/').collect();
                if dp.len() == 2 && dp.iter().all(|x| !x.is_empty() && x.chars().all(|c| c.is_ascii_digit())) && !rest.trim().is_empty() {
                    title = rest.trim().to_string();
                    if desc.is_empty() { desc = d0.to_string(); }
                }
            }
            let href = url_of(&obj, &["href", "url", "actionUrl"]);
            let mut image = url_of(&obj, &["thumb", "thumbUrl", "thumbnail", "image", "imageUrl", "normalUrl"]);
            if image.is_empty() && [".png", ".jpg", ".jpeg", ".webp", ".gif"].iter().any(|e| href.to_lowercase().contains(e)) {
                image = href.clone();
            }
            if image.is_empty() { image = url_of(&obj, &["href", "url"]); }
            body = if desc.is_empty() || desc == title { title.clone() } else { format!("{title}\n{desc}") };
            if body.is_empty() { body = "Thiệp".into(); }
            attach = json!({"card": {"title": title, "desc": desc, "image": image, "href": href, "action": action},
                            "items": if image.is_empty() { json!([]) } else { json!([{"id": remote_attach_id(&image), "url": image, "thumb": image, "urls": [image]}]) }});
            kind::SYSTEM
        }
        "chat.recommended" if vstr(&content, "action").contains("call") => {
            // Call records (missed / finished voice or video calls) arrive as "recommended" cards.
            let action = vstr(&content, "action");
            let video = param(&content, "calltype").as_i64() == Some(1) || action.contains("video") || vstr(&content, "title").to_lowercase().contains("video");
            let secs = num(&param(&content, "duration"));
            let what = if video { "Cuộc gọi video" } else { "Cuộc gọi thoại" };
            body = if action.contains("miss") {
                format!("📞 {what} nhỡ")
            } else if secs > 0 {
                format!("📞 {what} · {} phút {} giây", secs / 60, secs % 60)
            } else {
                let t = vstr(&content, "title");
                if t.is_empty() { format!("📞 {what}") } else { format!("📞 {t}") }
            };
            kind::TEXT
        }
        "chat.recommended" | "chat.link" => {
            let href = vstr(&content, "href");
            let title = { let t = vstr(&content, "title"); if t.is_empty() { text_of(&content) } else { t } };
            let action = vstr(&content, "action");
            body = if action.contains("user") || action.contains("contact") {
                let phone = match param(&content, "phone") { Value::String(p) => p, _ => String::new() };
                format!("👤 Danh thiếp: {}{}", if title.is_empty() { "Người dùng Zalo".into() } else { title }, if phone.is_empty() { String::new() } else { format!(" · {phone}") })
            } else if title.is_empty() && href.is_empty() {
                "[Liên kết — mở Zalo để xem]".into()
            } else if title.is_empty() || title == href { href.clone() } else { format!("{}\n{}", title, href) };
            kind::TEXT
        }
        m if m.contains("location") => {
            // Native Zalo location (chat.location.new): coordinates live in
            // params.latitude/longitude (sometimes lat/lng, sometimes top level).
            let coord = |keys: &[&str]| -> Option<f64> {
                for k in keys {
                    for v in [param(&content, k), content.get(*k).cloned().unwrap_or(Value::Null), param(&content, "params").get(*k).cloned().unwrap_or(Value::Null)] {
                        if let Some(f) = v.as_f64().or_else(|| v.as_str().and_then(|x| x.trim().parse().ok())) {
                            if f != 0.0 { return Some(f); }
                        }
                    }
                }
                None
            };
            let (la, lo) = (coord(&["latitude", "lat"]), coord(&["longitude", "lng", "lon", "long"]));
            let address = field_str(&content, &["address", "addr", "description", "desc"]);
            let t = {
                let t = field_str(&content, &["title", "name", "label"]);
                if t.is_empty() { text_of(&content) } else { t }
            };
            let label = if !address.is_empty() && address != t { address.clone() } else if t.is_empty() { "Vị trí".to_string() } else { t };
            body = match (la, lo) {
                (Some(a), Some(b)) => format!("📍 {label}\nhttps://maps.google.com/?q={a:.6},{b:.6}"),
                _ => format!("📍 {label}"),
            };
            attach = json!({"location": {"lat": la, "lng": lo, "label": label, "address": address}});
            kind::TEXT
        }
        "group.poll" => {
            body = format!("Bình chọn: {}", vstr(&content, "title"));
            attach = json!({"zaloPoll": param(&content, "pollId")});
            kind::TEXT
        }
        _ => {
            let obj = match &content {
                Value::String(x) if x.trim_start().starts_with('{') => serde_json::from_str::<Value>(x).ok(),
                Value::Object(_) => Some(content.clone()),
                _ => None,
            };
            body = match (&content, obj) {
                (_, Some(v)) => {
                    let t = text_of(&v);
                    let link = url_of(&v, &["href", "url"]);
                    let label = friendly_type(&mt);
                    match (t.is_empty(), link.is_empty()) {
                        (false, true) => format!("[{label}] {t}"),
                        (false, false) => format!("[{label}] {t}\n{link}"),
                        (true, false) => format!("[{label}] {link}"),
                        (true, true) => format!("[{label} — mở Zalo để xem]"),
                    }
                }
                (Value::String(x), None) => x.clone(),
                _ => format!("[{} — mở Zalo để xem]", friendly_type(&mt)),
            };
            if mt.starts_with("chat.ecard") || mt == "chat.webcontent" { kind::SYSTEM } else { kind::TEXT }
        }
    };
    let reply_to = d.get("quote").filter(|q| q.is_object()).map(|q| vstr(q, "globalMsgId")).filter(|s| !s.is_empty() && s != "0");
    let meta = json!({"gid": gid, "cli": vstr(d, "cliMsgId"), "mt": mt, "from": from, "to": to, "ts": ts.to_string(), "text": body.chars().take(200).collect::<String>()});
    Some(RemoteMessage {
        id: gid,
        conv_id,
        sender_id: from,
        sender_name: if is_self { "Tôi".into() } else { vstr(d, "dName") },
        ts,
        kind: k,
        body,
        fmt,
        reply_to,
        attach,
        poll: None,
        meta,
    })
}

pub fn is_undo(d: &Value) -> bool {
    d.get("content").map(|c| c.is_object() && c.get("deleteMsg").is_some()).unwrap_or(false)
}

/// (conv_id, recalled global msg id)
pub fn undo(my_uid: &str, d: &Value, group: bool) -> Option<(String, String)> {
    let from = vstr(d, "uidFrom");
    let to = vstr(d, "idTo");
    let is_self = from == "0" || from == my_uid;
    let conv = if group || is_self { format!("{}_{}", if group { "g" } else { "u" }, to) } else { format!("u_{}", from) };
    let c = d.get("content")?;
    let id = vstr(c, "globalMsgId");
    let id = if id.is_empty() || id == "0" { vstr(c, "deleteMsg") } else { id };
    Some((conv, id))
}

/// (msg global id, user, emoji)
pub fn reaction(my_uid: &str, d: &Value) -> Vec<(String, String, Option<String>, String)> {
    let c = match d.get("content") {
        Some(Value::String(s)) => serde_json::from_str::<Value>(s).unwrap_or(Value::Null),
        Some(v) => v.clone(),
        None => return vec![],
    };
    let mut user = vstr(d, "uidFrom");
    if user == "0" || user == my_uid {
        user = "me".into();
    }
    let emoji = zalo_to_emoji(&vstr(&c, "rIcon")).map(|s| s.to_string());
    c.get("rMsg")
        .and_then(|v| v.as_array())
        .map(|a| a.iter().map(|m| (vstr(m, "gMsgID"), user.clone(), emoji.clone(), vstr(d, "actionId"))).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parse_mentions() {
        let d = json!({"msgId": "1", "msgType": "webchat", "uidFrom": "7", "idTo": "9", "ts": "1700000000000", "content": "@An chào",
                       "mentions": [{"uid": "42", "pos": 0, "len": 3, "type": 0}]});
        let m = message("555", &d, true).unwrap();
        assert_eq!(m.fmt[0]["t"], "mention");
        assert_eq!(m.fmt[0]["v"], "42");
        let back = spans_to_mentions(&m.fmt);
        assert_eq!(back[0]["len"], 3);
        assert!(spans_to_styles(&m.fmt).is_empty());
    }

    #[test]
    fn parse_reminder_and_ecard_cards() {
        // Genuine reminder: distinct card attach, body without keyword triggers.
        let d = json!({"msgId": "2", "msgType": "chat.board", "uidFrom": "7", "idTo": "9", "ts": "1700000000000",
                       "content": {"action": "board.remind", "params": "{\"title\":\"LẬP KẾ HOẠCH LẦN 2\",\"startTime\":1765717200000}"}});
        let m = message("555", &d, true).unwrap();
        assert_eq!(m.kind, kind::SYSTEM);
        assert_eq!(m.attach["card"]["title"], "Nhắc hẹn");
        assert!(m.body.starts_with("LẬP KẾ HOẠCH LẦN 2"));
        // Ordinary text mentioning kế hoạch stays plain text, no card.
        let d = json!({"msgId": "3", "msgType": "webchat", "uidFrom": "7", "idTo": "9", "ts": "1700000000000",
                       "content": "Kế hoạch công việc ngày mai, nhắc hẹn lúc 8h nhé"});
        let m = message("555", &d, true).unwrap();
        assert_eq!(m.kind, kind::TEXT);
        assert!(m.attach.is_null());
        // Birthday e-card: clean title/date, image attach, no raw URL in body.
        let d = json!({"msgId": "4", "msgType": "chat.ecard", "uidFrom": "7", "idTo": "9", "ts": "1700000000000",
                       "content": {"title": "12/12 Sinh nhật của Le Ha", "href": "https://res-zalo.zadn.vn/x.png"}});
        let m = message("555", &d, false).unwrap();
        assert_eq!(m.attach["card"]["title"], "Sinh nhật của Le Ha");
        assert_eq!(m.attach["card"]["desc"], "12/12");
        assert!(!m.body.contains("http"));
        // Native location params.
        let d = json!({"msgId": "5", "msgType": "chat.location.new", "uidFrom": "7", "idTo": "9", "ts": "1700000000000",
                       "content": {"title": "Vị trí của tôi", "params": "{\"latitude\":10.735701,\"longitude\":106.738062}"}});
        let m = message("555", &d, false).unwrap();
        assert!(m.body.contains("10.735701,106.738062"));
        assert_eq!(m.attach["location"]["lat"], 10.735701);
    }
    #[test]
    fn parse_text_with_styles() {
        let d = json!({"msgId": "111", "cliMsgId": "222", "msgType": "webchat", "uidFrom": "0", "idTo": "999", "ts": "1700000000000",
                       "content": "Chào bạn", "dName": "A",
                       "propertyExt": {"textProperties": "{\"styles\":[{\"start\":0,\"len\":4,\"st\":\"b,c_db342e\"}],\"ver\":0}"}});
        let m = message("555", &d, false).unwrap();
        assert_eq!(m.conv_id, "u_999");
        assert_eq!(m.sender_id, "555");
        assert_eq!(m.fmt.as_array().unwrap().len(), 2);
        assert_eq!(m.meta["cli"], "222");
        let styles = spans_to_styles(&m.fmt);
        assert_eq!(styles[1]["st"], "c_db342e");
    }
}

/// Public image of a Zalo sticker (static frame, 130 px).
pub fn sticker_url(id: i64) -> String {
    format!("https://zalo-api.zadn.vn/api/emoticon/sticker/webpc?eid={id}&size=130")
}
