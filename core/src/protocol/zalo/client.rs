//! HTTP side of the Zalo Web protocol: session bootstrap and REST endpoints.

use super::crypto::{self, ParamsEncryptor};
use anyhow::{anyhow, Context, Result};
use parking_lot::Mutex;
use reqwest::header::{HeaderMap, HeaderValue};
use reqwest_cookie_store::{CookieStore, CookieStoreMutex};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::oneshot;

pub const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Safari/537.36";
pub const DEFAULT_API_TYPE: i64 = 30;
pub const DEFAULT_API_VERSION: i64 = 699;

pub fn now() -> i64 {
    crate::util::now_ms()
}

pub fn new_imei(ua: &str) -> String {
    let b = crate::crypto::random_bytes::<16>();
    let h = hex::encode(b);
    format!("{}-{}-4{}-a{}-{}-{}", &h[0..8], &h[8..12], &h[13..16], &h[17..20], &h[20..32], crypto::md5_hex(ua))
}

pub fn build_http(store: Arc<CookieStoreMutex>, ua: &str) -> Result<reqwest::Client> {
    let mut h = HeaderMap::new();
    h.insert("Accept", HeaderValue::from_static("application/json, text/plain, */*"));
    h.insert("Accept-Language", HeaderValue::from_static("vi-VN,vi;q=0.9,en-US;q=0.6,en;q=0.5"));
    h.insert("Origin", HeaderValue::from_static("https://chat.zalo.me"));
    h.insert("Referer", HeaderValue::from_static("https://chat.zalo.me/"));
    Ok(reqwest::Client::builder()
        .user_agent(ua)
        .default_headers(h)
        .cookie_provider(store)
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(60))
        .gzip(true)
        .build()?)
}

/// Persisted session credentials (stored only inside the encrypted account DB).
pub fn export_credentials(imei: &str, ua: &str, store: &CookieStoreMutex) -> Result<String> {
    let mut buf = Vec::new();
    #[allow(deprecated)]
    store.lock().map_err(|_| anyhow!("cookie lock"))?.save_incl_expired_and_nonpersistent_json(&mut buf).map_err(|e| anyhow!("{e}"))?;
    Ok(json!({"imei": imei, "ua": ua, "cookies": String::from_utf8(buf)?}).to_string())
}

pub fn import_cookies(cookies_json: &str) -> Arc<CookieStoreMutex> {
    #[allow(deprecated)]
    let store = CookieStore::load_json_all(cookies_json.as_bytes()).unwrap_or_default();
    Arc::new(CookieStoreMutex::new(store))
}

pub struct ThreadRef {
    pub group: bool,
    pub id: String,
}

/// "u_<uid>" / "g_<groupId>" conversation ids.
pub fn thread(conv: &str) -> Result<ThreadRef> {
    if let Some(id) = conv.strip_prefix("g_") {
        Ok(ThreadRef { group: true, id: id.to_string() })
    } else if let Some(id) = conv.strip_prefix("u_") {
        Ok(ThreadRef { group: false, id: id.to_string() })
    } else {
        Err(anyhow!("Hội thoại không hợp lệ"))
    }
}

pub struct ZaloClient {
    pub http: reqwest::Client,
    pub cookies: Arc<CookieStoreMutex>,
    pub imei: String,
    pub ua: String,
    pub api_type: i64,
    pub api_version: i64,
    pub secret: String,
    pub uid: String,
    pub services: Value,
    pub ws_urls: Vec<String>,
    pub settings: Value,
    pub phonebook_ver: i64,
    /// fileId -> waiter for the websocket "file_done" notification.
    pub upload_waiters: Mutex<HashMap<String, oneshot::Sender<String>>>,
    /// `file_done` notices that arrived before their waiter was registered.
    pub early_done: Mutex<HashMap<String, String>>,
    /// Outgoing frames for the live websocket (set by the listener while connected).
    pub ws_out: Mutex<Option<tokio::sync::mpsc::UnboundedSender<Vec<u8>>>>,
    /// Websocket frames other tasks wait for: (cmd, payload). Used by phone sync.
    pub ws_bus: tokio::sync::broadcast::Sender<(u16, Value)>,
    pub ws_seq: std::sync::atomic::AtomicU64,
    /// Bumped on every new realtime connection (events sent while down are lost).
    pub ws_epoch: std::sync::atomic::AtomicU64,
}

fn s(v: &Value) -> String {
    match v {
        Value::String(x) => x.clone(),
        Value::Null => String::new(),
        other => other.to_string().trim_matches('"').to_string(),
    }
}

/// Pulls online uids out of the `friend/onlines` payload. The shape has varied over
/// time (`onlines: [{userId,status}]`, `["uid_1"]`, nested JSON strings), so this
/// walks the whole value and accepts any of them.
pub fn collect_onlines(d: &Value) -> Vec<String> {
    fn id_of(x: &Value) -> String {
        match x {
            Value::String(s) => {
                if s.trim_start().starts_with('{') || s.trim_start().starts_with('[') {
                    return String::new();
                }
                s.split('_').next().unwrap_or("").trim().to_string()
            }
            Value::Number(n) => n.to_string(),
            v => {
                for k in ["userId", "uid", "id", "user_id"] {
                    let s = vstr(v, k);
                    if !s.is_empty() {
                        return s;
                    }
                }
                String::new()
            }
        }
    }
    fn walk(v: &Value, under_online: bool, out: &mut Vec<String>) {
        match v {
            Value::Object(m) => {
                for (k, x) in m {
                    let on = under_online || k.to_lowercase().contains("online");
                    if let Value::String(s) = x {
                        if let Ok(inner) = serde_json::from_str::<Value>(s) {
                            if inner.is_object() || inner.is_array() {
                                walk(&inner, on, out);
                                continue;
                            }
                        }
                    }
                    walk(x, on, out);
                }
            }
            Value::Array(l) if under_online => {
                for x in l {
                    let id = id_of(x);
                    if !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()) {
                        out.push(id);
                    } else if x.is_object() || x.is_array() {
                        walk(x, true, out);
                    }
                }
            }
            Value::Array(l) => l.iter().for_each(|x| walk(x, false, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(d, false, &mut out);
    out.sort();
    out.dedup();
    out
}

pub fn vstr(v: &Value, k: &str) -> String {
    v.get(k).map(s).unwrap_or_default()
}

impl ZaloClient {
    /// Restore a session from stored credentials and perform the login handshake.
    pub async fn connect(credentials: &str) -> Result<Self> {
        let c: Value = serde_json::from_str(credentials).context("credentials")?;
        let imei = vstr(&c, "imei");
        let ua = c.get("ua").and_then(|v| v.as_str()).unwrap_or(USER_AGENT).to_string();
        let cookies = import_cookies(c.get("cookies").and_then(|v| v.as_str()).unwrap_or("[]"));
        let http = build_http(cookies.clone(), &ua)?;
        let (api_type, api_version) = cached_api_version(&http).await;
        let mut me = ZaloClient {
            http,
            cookies,
            imei,
            ua,
            api_type,
            api_version,
            secret: String::new(),
            uid: String::new(),
            services: Value::Null,
            ws_urls: vec![],
            settings: Value::Null,
            phonebook_ver: 0,
            upload_waiters: Mutex::new(HashMap::new()),
            early_done: Mutex::new(HashMap::new()),
            ws_out: Mutex::new(None),
            ws_bus: tokio::sync::broadcast::channel(8192).0,
            ws_epoch: std::sync::atomic::AtomicU64::new(0),
            ws_seq: std::sync::atomic::AtomicU64::new(1),
        };
        me.login().await?;
        Ok(me)
    }

    pub fn credentials(&self) -> Result<String> {
        export_credentials(&self.imei, &self.ua, &self.cookies)
    }

    fn url(&self, base: &str, params: &[(&str, String)], version: bool) -> String {
        let mut q: Vec<String> = params.iter().map(|(k, v)| format!("{}={}", k, urlencoding::encode(v))).collect();
        if version {
            if !params.iter().any(|(k, _)| *k == "zpw_ver") {
                q.push(format!("zpw_ver={}", self.api_version));
            }
            if !params.iter().any(|(k, _)| *k == "zpw_type") {
                q.push(format!("zpw_type={}", self.api_type));
            }
        }
        let sep = if base.contains('?') { "&" } else { "?" };
        if q.is_empty() { base.to_string() } else { format!("{}{}{}", base, sep, q.join("&")) }
    }

    async fn login(&mut self) -> Result<()> {
        // getLoginInfo
        let data = json!({"computer_name": "Web", "imei": self.imei, "language": "vi", "ts": now()});
        let enc = ParamsEncryptor::new(self.api_type, &self.imei, now())?;
        let enc_data = crypto::encode_aes_utf8(&enc.key, &data.to_string(), false, false)?;
        let mut p: Vec<(&str, String)> = vec![
            ("zcid", enc.zcid.clone()),
            ("zcid_ext", enc.zcid_ext.clone()),
            ("enc_ver", "v2".into()),
            ("params", enc_data),
            ("type", self.api_type.to_string()),
            ("client_version", self.api_version.to_string()),
        ];
        let sign = crypto::sign_key("getlogininfo", &p);
        p.push(("signkey", sign));
        p.push(("nretry", "0".into()));
        let url = self.url("https://wpa.chat.zalo.me/api/login/getLoginInfo", &p, true);
        let mut resp: Option<Value> = None;
        let mut last_err: Option<anyhow::Error> = None;
        for attempt in 0..3 {
            match self.http.get(&url).timeout(std::time::Duration::from_secs(20)).send().await {
                Ok(r) => match r.error_for_status() {
                    Ok(r) => match r.json::<Value>().await { Ok(v) => { resp = Some(v); break; } Err(e) => last_err = Some(e.into()) },
                    Err(e) => last_err = Some(e.into()),
                },
                Err(e) => last_err = Some(e.into()),
            }
            if attempt < 2 { tokio::time::sleep(std::time::Duration::from_millis(500 << attempt)).await; }
        }
        let resp: Value = resp.ok_or_else(|| last_err.unwrap_or_else(|| anyhow!("Mất mạng khi đăng nhập Zalo")))?;
        let raw = resp.get("data").and_then(|v| v.as_str()).ok_or_else(|| anyhow!("Phiên Zalo đã hết hạn, hãy đăng nhập lại"))?;
        let dec: Value = serde_json::from_str(&crypto::decode_aes_utf8(&enc.key, raw)?)?;
        if dec.get("error_code").and_then(|v| v.as_i64()).unwrap_or(0) != 0 {
            return Err(anyhow!("Zalo: {}", vstr(&dec, "error_message")));
        }
        let info = dec.get("data").cloned().ok_or_else(|| anyhow!("Phiên Zalo đã hết hạn, hãy đăng nhập lại"))?;
        self.secret = vstr(&info, "zpw_enk");
        self.uid = vstr(&info, "uid");
        if self.secret.is_empty() || self.uid.is_empty() {
            return Err(anyhow!("Phiên Zalo đã hết hạn, hãy đăng nhập lại"));
        }
        self.services = info.get("zpw_service_map_v3").cloned().unwrap_or(Value::Null);
        self.ws_urls = info.get("zpw_ws").and_then(|v| v.as_array()).map(|a| a.iter().map(s).collect()).unwrap_or_default();

        // getServerInfo
        let sp: Vec<(&str, String)> = vec![
            ("imei", self.imei.clone()),
            ("type", self.api_type.to_string()),
            ("client_version", self.api_version.to_string()),
            ("computer_name", "Web".into()),
        ];
        let mut q = sp.clone();
        q.push(("signkey", crypto::sign_key("getserverinfo", &sp)));
        let url = self.url("https://wpa.chat.zalo.me/api/login/getServerInfo", &q, false);
        // Settings are optional: a network hiccup here must not kill a good session.
        let si: Value = match self.http.get(&url).timeout(std::time::Duration::from_secs(15)).send().await {
            Ok(r) => r.json().await.unwrap_or(Value::Null),
            Err(_) => Value::Null,
        };
        let d = si.get("data").cloned().unwrap_or(Value::Null);
        self.settings = d.get("setttings").or_else(|| d.get("settings")).cloned().unwrap_or(Value::Null);
        self.phonebook_ver = d.pointer("/extra_ver/phonebook").and_then(|v| v.as_i64()).unwrap_or(0);
        Ok(())
    }

    pub fn service(&self, name: &str) -> Result<String> {
        self.services
            .get(name)
            .and_then(|v| v.as_array())
            .and_then(|a| a.first())
            .map(s)
            .ok_or_else(|| anyhow!("missing service {name}"))
    }

    pub fn setting_i64(&self, ptr: &str, default: i64) -> i64 {
        self.settings.pointer(ptr).and_then(|v| v.as_i64()).unwrap_or(default)
    }

    async fn resolve(&self, resp: reqwest::Response) -> Result<Value> {
        let status = resp.status();
        let body: Value = resp.json().await.with_context(|| format!("HTTP {status}"))?;
        let code = body.get("error_code").and_then(|v| v.as_i64()).unwrap_or(0);
        if code != 0 {
            return Err(anyhow!("Zalo lỗi {}: {}", code, vstr(&body, "error_message")));
        }
        let data = body.get("data").and_then(|v| v.as_str()).ok_or_else(|| anyhow!("Phản hồi Zalo không hợp lệ"))?;
        let dec: Value = serde_json::from_str(&crypto::decode_aes(&self.secret, data)?)?;
        let code = dec.get("error_code").and_then(|v| v.as_i64()).unwrap_or(0);
        if code != 0 {
            return Err(anyhow!("Zalo lỗi {}: {}", code, vstr(&dec, "error_message")));
        }
        Ok(dec.get("data").cloned().unwrap_or(Value::Null))
    }

    fn enc(&self, params: &Value) -> Result<String> {
        crypto::encode_aes(&self.secret, &params.to_string())
    }

    pub async fn get(&self, base: &str, params: Value, extra: &[(&str, String)]) -> Result<Value> {
        let mut q: Vec<(&str, String)> = vec![("params", self.enc(&params)?)];
        q.extend_from_slice(extra);
        let url = self.url(base, &q, true);
        let r = self.http.get(url).send().await?;
        self.resolve(r).await
    }

    pub async fn post(&self, base: &str, params: Value, extra: &[(&str, String)]) -> Result<Value> {
        let url = self.url(base, extra, true);
        let body = format!("params={}", urlencoding::encode(&self.enc(&params)?));
        let r = self.http.post(url).header("content-type", "application/x-www-form-urlencoded").body(body).send().await?;
        self.resolve(r).await
    }

    // ---------------- contacts ----------------

    pub async fn friends(&self) -> Result<Vec<Value>> {
        let base = format!("{}/api/social/friend/getfriends", self.service("profile")?);
        let p = json!({"incInvalid": 1, "page": 1, "count": 20000, "avatar_size": 480, "actiontime": 0, "imei": self.imei});
        let d = self.get(&base, p, &[]).await?;
        Ok(d.as_array().cloned().unwrap_or_default())
    }

    pub async fn group_ids(&self) -> Result<Vec<String>> {
        let base = format!("{}/api/group/getlg/v4", self.service("group_poll")?);
        let url = self.url(&base, &[], true);
        let d = self.resolve(self.http.get(url).send().await?).await?;
        Ok(d.get("gridVerMap").and_then(|m| m.as_object()).map(|m| m.keys().cloned().collect()).unwrap_or_default())
    }

    pub async fn group_info(&self, ids: &[String]) -> Result<Map<String, Value>> {
        let base = format!("{}/api/group/getmg-v2", self.service("group")?);
        let mut out = Map::new();
        for chunk in ids.chunks(50) {
            let m: Map<String, Value> = chunk.iter().map(|i| (i.clone(), json!(0))).collect();
            let d = self.post(&base, json!({"gridVerMap": Value::Object(m).to_string()}), &[]).await?;
            if let Some(g) = d.get("gridInfoMap").and_then(|v| v.as_object()) {
                out.extend(g.clone());
            }
        }
        Ok(out)
    }

    pub async fn user_info(&self, ids: &[String]) -> Result<Map<String, Value>> {
        let base = format!("{}/api/social/friend/getprofiles/v2", self.service("profile")?);
        let mut out = Map::new();
        for chunk in ids.chunks(100) {
            let list: Vec<String> = chunk.iter().map(|i| if i.contains('_') { i.clone() } else { format!("{}_0", i) }).collect();
            let p = json!({"phonebook_version": self.phonebook_ver, "friend_pversion_map": list, "avatar_size": 480, "language": "vi", "show_online_status": 1, "imei": self.imei});
            let d = self.post(&base, p, &[]).await?;
            if let Some(m) = d.get("changed_profiles").and_then(|v| v.as_object()) {
                out.extend(m.clone());
            }
        }
        Ok(out)
    }

    // ---------------- messaging ----------------

    fn target(&self, t: &ThreadRef, p: &mut Map<String, Value>) {
        if t.group {
            p.insert("grid".into(), json!(t.id));
            p.insert("visibility".into(), json!(0));
        } else {
            p.insert("toid".into(), json!(t.id));
            p.insert("imei".into(), json!(self.imei));
        }
    }

    /// Text message with Zalo text styles; `quote` is the stored meta of the replied message.
    pub async fn send_text(&self, t: &ThreadRef, text: &str, styles: &[Value], mentions: &[Value], quote: Option<&Value>, client_id: i64) -> Result<Value> {
        let mut p = Map::new();
        let tagged = t.group && !mentions.is_empty();
        if tagged {
            p.insert("mentionInfo".into(), json!(serde_json::to_string(mentions)?));
        }
        p.insert("message".into(), json!(text));
        p.insert("clientId".into(), json!(client_id));
        p.insert("ttl".into(), json!(0));
        self.target(t, &mut p);
        if !styles.is_empty() {
            p.insert("textProperties".into(), json!(json!({"styles": styles, "ver": 0}).to_string()));
        }
        let path = if let Some(q) = quote {
            p.insert("qmsgOwner".into(), json!(vstr(q, "from")));
            p.insert("qmsgId".into(), json!(vstr(q, "gid")));
            p.insert("qmsgCliId".into(), json!(vstr(q, "cli")));
            p.insert("qmsgType".into(), json!(client_msg_type(&vstr(q, "mt"))));
            p.insert("qmsgTs".into(), json!(vstr(q, "ts")));
            p.insert("qmsg".into(), json!(vstr(q, "text")));
            p.insert("qmsgTTL".into(), json!(0));
            if t.group {
                p.insert("qmsgAttach".into(), json!("{}"));
            }
            "quote"
        } else if tagged {
            "mention"
        } else if t.group {
            "sendmsg"
        } else {
            "sms"
        };
        let base = if t.group { format!("{}/api/group/{}", self.service("group")?, path) } else { format!("{}/api/message/{}", self.service("chat")?, path) };
        self.post(&base, Value::Object(p), &[("nretry", "0".into())]).await
    }

    fn chunk_size(&self) -> usize {
        self.setting_i64("/features/sharefile/chunk_size_file", 2_097_152).max(65_536) as usize
    }

    /// Chunked upload streamed from `f` (constant memory). Returns the last server answer
    /// and the md5 of the whole plaintext.
    async fn upload_chunks(&self, url_kind: &str, t: &ThreadRef, name: &str, f: &crate::protocol::UploadFile, client_id: i64) -> Result<(Value, String)> {
        use md5::Digest;
        let chunk = self.chunk_size();
        let total = (f.size as usize).div_ceil(chunk).max(1);
        let base = format!("{}/api/{}/{}", self.service("file")?, if t.group { "group" } else { "message" }, url_kind);
        let mut reader = f.reader()?;
        let mut hasher = md5::Md5::new();
        let mut last = Value::Null;
        for i in 0..total {
            let piece = reader.next(chunk)?.unwrap_or_default();
            hasher.update(&piece);
            let mut p = Map::new();
            if t.group { p.insert("grid".into(), json!(t.id)); } else { p.insert("toid".into(), json!(t.id)); }
            p.insert("totalChunk".into(), json!(total));
            p.insert("fileName".into(), json!(name));
            p.insert("clientId".into(), json!(client_id));
            p.insert("totalSize".into(), json!(f.size));
            p.insert("imei".into(), json!(self.imei));
            p.insert("isE2EE".into(), json!(0));
            p.insert("jxl".into(), json!(0));
            p.insert("chunkId".into(), json!(i + 1));
            let url = self.url(&base, &[("type", if t.group { "11".into() } else { "2".into() }), ("params", self.enc(&Value::Object(p))?)], true);
            // Each chunk gets a few tries: one dropped request must not restart a 1GB upload.
            let mut tries = 0;
            last = loop {
                tries += 1;
                let part = reqwest::multipart::Part::bytes(piece.clone()).file_name(name.to_string()).mime_str("application/octet-stream")?;
                let form = reqwest::multipart::Form::new().part("chunkContent", part);
                let r = async { self.resolve(self.http.post(url.clone()).multipart(form).timeout(Duration::from_secs(240)).send().await?).await }.await;
                match r {
                    Ok(v) => break v,
                    Err(e) if tries >= 3 => return Err(e),
                    Err(_) => tokio::time::sleep(Duration::from_secs(2 * tries)).await,
                }
            };
        }
        Ok((last, hex::encode(hasher.finalize())))
    }

    /// Upload + send one or more photos at original quality (album when more than one).
    pub async fn send_images(&self, t: &ThreadRef, images: &[crate::protocol::UploadFile], caption: &str) -> Result<Value> {
        let layout = now().to_string();
        let multi = images.len() > 1;
        let mut last = Value::Null;
        let base = format!("{}/api/{}/photo_original/send", self.service("file")?, if t.group { "group" } else { "message" });
        for (idx, f) in images.iter().enumerate() {
            let cid = now() + idx as i64;
            let ext = f.name.rsplit('.').next().filter(|e| e.len() <= 4).unwrap_or("jpg").to_lowercase();
            let (up, _) = self.upload_chunks("photo_original/upload", t, &format!("image_{}.{}", cid, ext), f, cid).await?;
            let mut p = Map::new();
            p.insert("photoId".into(), up.get("photoId").cloned().unwrap_or(Value::Null));
            p.insert("clientId".into(), json!(cid.to_string()));
            p.insert("desc".into(), json!(if idx == 0 && !multi { caption } else { "" }));
            p.insert("width".into(), json!(f.width));
            p.insert("height".into(), json!(f.height));
            let original = ["oriUrl","originUrl","rawUrl","hdUrl","normalUrl"].iter()
                .find_map(|key| up.get(*key)?.as_str().filter(|u| !u.is_empty()))
                .ok_or_else(|| anyhow!("Máy chủ không trả liên kết ảnh"))?;
            if t.group { p.insert("grid".into(), json!(t.id)); p.insert("oriUrl".into(), json!(original)); }
            else { p.insert("toid".into(), json!(t.id)); p.insert("normalUrl".into(), up.get("normalUrl").cloned().unwrap_or(Value::Null)); }
            p.insert("rawUrl".into(), json!(original));
            p.insert("hdUrl".into(), up.get("hdUrl").cloned().unwrap_or(Value::Null));
            p.insert("thumbUrl".into(), up.get("thumbUrl").cloned().unwrap_or(Value::Null));
            p.insert("hdSize".into(), json!(f.size.to_string()));
            p.insert("zsource".into(), json!(-1));
            p.insert("ttl".into(), json!(0));
            p.insert("jcp".into(), json!("{\"convertible\":\"jxl\"}"));
            if multi {
                p.insert("groupLayoutId".into(), json!(layout));
                p.insert("isGroupLayout".into(), json!(1));
                p.insert("idInGroup".into(), json!(idx));
                p.insert("totalItemInGroup".into(), json!(images.len()));
                p.insert("extMsgProp".into(), json!(format!("{{\"groupMediaMsg\":{{\"groupLayoutId\":\"{}\"}}}}", layout)));
            }
            last = self.post(&base, Value::Object(p), &[("nretry", "0".into())]).await?;
        }
        Ok(last)
    }

    /// Upload a generic file and wait for the socket to confirm its URL.
    /// Returns (upload answer, fileId, url, md5).
    async fn upload_file(&self, t: &ThreadRef, name: &str, f: &crate::protocol::UploadFile) -> Result<(Value, String, String, String)> {
        let cid = now();
        let (tx, rx) = oneshot::channel();
        let (up, md5) = self.upload_chunks("asyncfile/upload", t, name, f, cid).await?;
        let file_id = vstr(&up, "fileId");
        if file_id.is_empty() || file_id == "-1" {
            return Err(anyhow!("Tải tệp lên Zalo thất bại"));
        }
        if let Some(url) = self.early_done.lock().remove(&file_id) {
            return Ok((up, file_id, url, md5));
        }
        self.upload_waiters.lock().insert(file_id.clone(), tx);
        if let Some(url) = self.early_done.lock().remove(&file_id) {
            self.upload_waiters.lock().remove(&file_id);
            return Ok((up, file_id, url, md5));
        }
        // Zalo processes large files (videos) for a while before confirming.
        let wait = 90 + f.size / (1 << 20) * 2;
        let url = tokio::time::timeout(Duration::from_secs(wait), rx).await.map_err(|_| {
            self.upload_waiters.lock().remove(&file_id);
            anyhow!("Zalo chưa xác nhận tệp")
        })??;
        Ok((up, file_id, url, md5))
    }

    pub async fn send_file(&self, t: &ThreadRef, f: &crate::protocol::UploadFile) -> Result<Value> {
        let name = f.name.as_str();
        let (up, file_id, url, md5) = self.upload_file(t, name, f).await?;
        let ext = name.rsplit('.').next().unwrap_or("").to_lowercase();
        let mut p = Map::new();
        p.insert("fileId".into(), json!(file_id));
        p.insert("checksum".into(), json!(md5));
        p.insert("checksumSha".into(), json!(""));
        p.insert("extention".into(), json!(ext));
        p.insert("totalSize".into(), json!(f.size));
        p.insert("fileName".into(), json!(name));
        p.insert("clientId".into(), up.get("clientFileId").cloned().unwrap_or(json!(now())));
        p.insert("fType".into(), json!(1));
        p.insert("fileCount".into(), json!(0));
        p.insert("fdata".into(), json!("{}"));
        if t.group { p.insert("grid".into(), json!(t.id)); } else { p.insert("toid".into(), json!(t.id)); }
        p.insert("fileUrl".into(), json!(url));
        p.insert("zsource".into(), json!(-1));
        p.insert("ttl".into(), json!(0));
        let base = format!("{}/api/{}/asyncfile/msg", self.service("file")?, if t.group { "group" } else { "message" });
        self.post(&base, Value::Object(p), &[("nretry", "0".into())]).await
    }

    /// Native Zalo video message (plays inline on phones): the video goes up as a file,
    /// its preview frame as a photo, then both URLs are forwarded as msgType 5.
    pub async fn send_video(&self, t: &ThreadRef, f: &crate::protocol::UploadFile, caption: &str) -> Result<Value> {
        let (_, _, url, _) = self.upload_file(t, &f.name, f).await?;
        let mut thumb_url = String::new();
        if let Some(tb) = &f.thumb {
            let tf = crate::protocol::UploadFile {
                name: "thumb.jpg".into(),
                mime: "image/jpeg".into(),
                size: tb.len() as u64,
                src: crate::protocol::UploadSrc::Bytes(tb.clone()),
                width: 0,
                height: 0,
                thumb: None,
                duration_ms: 0,
            };
            let cid = now();
            if let Ok((up, _)) = self.upload_chunks("photo_original/upload", t, &format!("thumb_{}.jpg", cid), &tf, cid).await {
                thumb_url = vstr(&up, "normalUrl");
                if thumb_url.is_empty() {
                    thumb_url = vstr(&up, "thumbUrl");
                }
            }
        }
        let mut p = Map::new();
        p.insert("clientId".into(), json!(now().to_string()));
        p.insert("ttl".into(), json!(0));
        p.insert("zsource".into(), json!(704));
        p.insert("msgType".into(), json!(5));
        p.insert("msgInfo".into(), json!(json!({
            "videoUrl": url, "thumbUrl": thumb_url, "duration": f.duration_ms, "width": f.width, "height": f.height,
            "fileSize": f.size,
            "properties": {"color": -1, "size": -1, "type": 1003, "subType": 0, "ext": {"sSrcType": -1, "sSrcStr": "", "msg_warning_type": 0}},
            "title": caption
        }).to_string()));
        p.insert("imei".into(), json!(self.imei));
        if t.group { p.insert("grid".into(), json!(t.id)); p.insert("visibility".into(), json!(0)); } else { p.insert("toId".into(), json!(t.id)); }
        let base = format!("{}/api/{}/forward", self.service("file")?, if t.group { "group" } else { "message" });
        self.post(&base, Value::Object(p), &[]).await
    }

    pub async fn send_voice(&self, t: &ThreadRef, f: &crate::protocol::UploadFile) -> Result<Value> {
        let (_, _, url, _) = self.upload_file(t, &f.name, f).await?;
        let mut p = Map::new();
        if t.group { p.insert("grid".into(), json!(t.id)); p.insert("visibility".into(), json!(0)); } else { p.insert("toId".into(), json!(t.id)); }
        p.insert("ttl".into(), json!(0));
        p.insert("zsource".into(), json!(-1));
        p.insert("msgType".into(), json!(3));
        p.insert("clientId".into(), json!(now().to_string()));
        p.insert("msgInfo".into(), json!(json!({"voiceUrl": url, "m4aUrl": url, "fileSize": f.size}).to_string()));
        p.insert("imei".into(), json!(self.imei));
        let base = format!("{}/api/{}/forward", self.service("file")?, if t.group { "group" } else { "message" });
        self.post(&base, Value::Object(p), &[]).await
    }

    pub async fn react(&self, t: &ThreadRef, meta: &Value, emoji: Option<&str>) -> Result<()> {
        let (icon, rtype) = emoji_to_zalo(emoji.unwrap_or(""));
        let msg = json!({"rMsg": [{"gMsgID": vstr(meta, "gid").parse::<i64>().unwrap_or(0), "cMsgID": vstr(meta, "cli").parse::<i64>().unwrap_or(0), "msgType": 1}],
                         "rIcon": icon, "rType": rtype, "source": 6});
        let mut p = Map::new();
        p.insert("react_list".into(), json!([{"message": msg.to_string(), "clientId": now()}]));
        if t.group { p.insert("grid".into(), json!(t.id)); p.insert("imei".into(), json!(self.imei)); } else { p.insert("toid".into(), json!(t.id)); }
        let base = format!("{}/api/{}/reaction", self.service("reaction")?, if t.group { "group" } else { "message" });
        self.post(&base, Value::Object(p), &[]).await.map(|_| ())
    }

    pub async fn undo(&self, t: &ThreadRef, meta: &Value) -> Result<()> {
        let mut p = Map::new();
        p.insert("msgId".into(), json!(vstr(meta, "gid")));
        p.insert("clientId".into(), json!(now()));
        p.insert("cliMsgIdUndo".into(), json!(vstr(meta, "cli")));
        if t.group { p.insert("grid".into(), json!(t.id)); p.insert("visibility".into(), json!(0)); p.insert("imei".into(), json!(self.imei)); } else { p.insert("toid".into(), json!(t.id)); }
        let base = if t.group { format!("{}/api/group/undomsg", self.service("group")?) } else { format!("{}/api/message/undo", self.service("chat")?) };
        self.post(&base, Value::Object(p), &[]).await.map(|_| ())
    }

    /// Delete messages on Zalo's side. `only_me`: hide them from this account on every
    /// device (no trace left in my chat). Group admins may delete others' messages for everyone.
    pub async fn delete_msg(&self, t: &ThreadRef, meta: &Value, only_me: bool) -> Result<()> {
        let mut p = Map::new();
        p.insert("cliMsgId".into(), json!(now()));
        p.insert("conversationId".into(), json!(t.id));
        p.insert("msgs".into(), json!([{ "cliMsgId": vstr(meta, "cli"), "globalMsgId": vstr(meta, "gid"), "ownerId": vstr(meta, "from"),
            "destId": t.id }]));
        p.insert("onlyMe".into(), json!(if only_me { 1 } else { 0 }));
        if t.group { p.insert("grid".into(), json!(t.id)); } else { p.insert("toid".into(), json!(t.id)); }
        p.insert("imei".into(), json!(self.imei));
        let base = if t.group { format!("{}/api/group/deletemsg", self.service("group")?) } else { format!("{}/api/message/delete", self.service("chat")?) };
        self.post(&base, Value::Object(p), &[]).await.map(|_| ())
    }

    /// Own account profile (name, dob, gender…).
    pub async fn me(&self) -> Result<Value> {
        let base = format!("{}/api/social/profile/me-v2", self.service("profile")?);
        let url = self.url(&base, &[], true);
        let d = self.resolve(self.http.get(url).send().await?).await?;
        Ok(d.get("profile").cloned().unwrap_or(d))
    }

    /// Change this account's Zalo display name (keeps birthday and gender).
    pub async fn rename_self(&self, name: &str) -> Result<()> {
        let me = self.me().await.unwrap_or(Value::Null);
        let gender = me.get("gender").and_then(|v| v.as_i64()).unwrap_or(0);
        let sdob = vstr(&me, "sdob");
        let dob = if let Some((d, rest)) = sdob.split_once('/') {
            let (m, y) = rest.split_once('/').unwrap_or(("01", "1990"));
            format!("{}-{:0>2}-{:0>2}", y, m, d)
        } else if sdob.len() == 10 {
            sdob
        } else if let Some(ts) = me.get("dob").and_then(|v| v.as_i64()).filter(|t| *t != 0) {
            chrono::DateTime::from_timestamp(ts, 0).map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_else(|| "1990-01-01".into())
        } else {
            "1990-01-01".into()
        };
        let base = format!("{}/api/social/profile/update", self.service("profile")?);
        let p = json!({"profile": json!({"name": name, "dob": dob, "gender": gender}).to_string(), "biz": "{}", "language": "vi"});
        self.post(&base, p, &[]).await.map(|_| ())
    }

    /// Private nickname for a friend (only this account sees it).
    pub async fn set_alias(&self, uid: &str, alias: &str) -> Result<()> {
        let base = format!("{}/api/alias/update", self.service("alias")?);
        self.get(&base, json!({"friendId": uid, "alias": alias, "imei": self.imei}), &[]).await.map(|_| ())
    }

    pub async fn rename_group(&self, gid: &str, name: &str) -> Result<()> {
        let base = format!("{}/api/group/updateinfo", self.service("group")?);
        self.post(&base, json!({"grid": gid, "gname": name, "imei": self.imei}), &[]).await.map(|_| ())
    }

    /// Zalo mute list -> (conv id, until ms or 1 = forever).
    pub async fn mutes(&self) -> Result<Vec<(String, i64)>> {
        let base = format!("{}/api/social/profile/getmute", self.service("profile")?);
        let d = self.get(&base, json!({"imei": self.imei}), &[]).await?;
        let mut out = Vec::new();
        // Zalo is loose with types: numbers often arrive as strings, ids under
        // several names. Parse flexibly or the whole mute list reads as empty.
        let num = |e: &Value, k: &str| -> i64 {
            e.get(k).and_then(|v| v.as_i64().or_else(|| v.as_str().and_then(|s| s.parse().ok()))).unwrap_or(-1)
        };
        for (key, prefix) in [("chatEntries", "u_"), ("groupChatEntries", "g_")] {
            for e in d.get(key).and_then(|v| v.as_array()).cloned().unwrap_or_default() {
                let id = ["id", "toid", "uid", "grid", "userId", "groupId"]
                    .iter().map(|k| vstr(&e, k)).find(|s| !s.is_empty()).unwrap_or_default();
                if id.is_empty() { continue; }
                let dur = num(&e, "duration");
                let start = num(&e, "startTime").max(0);
                let until = if dur < 0 { 1 } else { (start + dur) * 1000 };
                if until == 1 || until > now() { out.push((format!("{}{}", prefix, id), until)); }
            }
        }
        Ok(out)
    }

    /// minutes: -1 = until turned on, 0 = unmute, otherwise a duration.
    pub async fn set_mute(&self, t: &ThreadRef, seconds: i64, mute: bool) -> Result<()> {
        let base = format!("{}/api/social/profile/setmute", self.service("profile")?);
        let p = json!({"toid": t.id, "duration": if mute { seconds } else { -1 }, "action": if mute { 1 } else { 3 },
                       "startTime": now() / 1000, "muteType": if t.group { 2 } else { 1 }, "imei": self.imei});
        self.post(&base, p, &[]).await.map(|_| ())
    }

    pub async fn pinned_convs(&self) -> Result<Vec<String>> {
        let base = format!("{}/api/pinconvers/list", self.service("conversation")?);
        let d = self.get(&base, json!({"imei": self.imei}), &[]).await?;
        Ok(d.get("conversations").and_then(|v| v.as_array()).cloned().unwrap_or_default().iter()
            .filter_map(|x| x.as_str())
            .filter_map(|s| s.strip_prefix('g').map(|r| format!("g_{}", r)).or_else(|| s.strip_prefix('u').map(|r| format!("u_{}", r))))
            .collect())
    }

    pub async fn set_pinned(&self, t: &ThreadRef, pinned: bool) -> Result<()> {
        let base = format!("{}/api/pinconvers/updatev2", self.service("conversation")?);
        let id = format!("{}{}", if t.group { "g" } else { "u" }, t.id);
        self.post(&base, json!({"actionType": if pinned { 1 } else { 2 }, "conversations": [id]}), &[]).await.map(|_| ())
    }

    pub async fn add_unread_mark(&self, t: &ThreadRef) -> Result<()> {
        let base = format!("{}/api/conv/addUnreadMark", self.service("conversation")?);
        let ts = now();
        let entry = json!([{"id": t.id, "cliMsgId": ts.to_string(), "fromUid": "0", "ts": ts}]);
        let mut inner = Map::new();
        inner.insert(if t.group { "convsGroup".into() } else { "convsUser".into() }, entry);
        inner.insert(if t.group { "convsUser".into() } else { "convsGroup".into() }, json!([]));
        inner.insert("imei".into(), json!(self.imei));
        self.post(&base, json!({"param": Value::Object(inner).to_string()}), &[]).await.map(|_| ())
    }

    /// Contact card (Zalo "Danh thiếp") of `uid`.
    pub async fn send_card(&self, t: &ThreadRef, uid: &str, phone: &str) -> Result<Value> {
        let qr_base = format!("{}/api/friend/mget-qr", self.service("friend")?);
        let qr = self.post(&qr_base, json!({"fids": [uid]}), &[]).await.unwrap_or(Value::Null);
        let qr_url = qr.get(uid).map(|v| vstr(&json!({"v": v}), "v")).unwrap_or_default();
        let mut info = json!({"contactUid": uid, "qrCodeUrl": qr_url});
        if !phone.is_empty() { info["phone"] = json!(phone); }
        let mut p = Map::new();
        p.insert("ttl".into(), json!(0));
        p.insert("msgType".into(), json!(6));
        p.insert("clientId".into(), json!(now().to_string()));
        p.insert("msgInfo".into(), json!(info.to_string()));
        if t.group { p.insert("visibility".into(), json!(0)); p.insert("grid".into(), json!(t.id)); } else { p.insert("toId".into(), json!(t.id)); p.insert("imei".into(), json!(self.imei)); }
        let base = format!("{}/api/{}/forward", self.service("file")?, if t.group { "group" } else { "message" });
        self.post(&base, Value::Object(p), &[]).await
    }


    /// Native Zalo location message ("chat.location.new", quote type 43, phone-sync
    /// type 18) so stock Zalo shows its map card instead of a raw Maps link.
    ///
    /// Evidence for the payload shape: received locations parse from
    /// content.params.{latitude,longitude} + title/address (see parse.rs), and the
    /// other native cards this client already sends (voice msgType 3, video 5,
    /// contact card 6) go through `{file}/api/{group|message}/forward` with a
    /// JSON-string `msgInfo`. Zalo Web has no send-location UI, so neither route
    /// below is confirmed against a live account yet — coordinator MUST test with
    /// a second account and adjust LOCATION_FORWARD_MSG_TYPE if stock Zalo does
    /// not render the map card. Order matters for safety: the dedicated endpoint
    /// first (a wrong path 404s and creates nothing), then forward; the caller
    /// falls back to a text Maps link only if both are rejected, so a location
    /// is never silently lost and never sent twice on success.
    pub async fn send_location(&self, t: &ThreadRef, lat: f64, lng: f64, label: &str, address: &str) -> Result<Value> {
        const LOCATION_FORWARD_MSG_TYPE: i64 = 4; // unverified, see above
        let label = if label.is_empty() { "Vị trí của tôi" } else { label };
        let params = json!({
            "latitude": lat, "longitude": lng,
            "address": address, "label": label, "title": label,
        });
        // 1) Dedicated endpoint, mirroring /api/message/sticker's shape.
        let mut p = Map::new();
        p.insert("latitude".into(), json!(lat));
        p.insert("longitude".into(), json!(lng));
        p.insert("lat".into(), json!(lat));
        p.insert("lng".into(), json!(lng));
        p.insert("address".into(), json!(address));
        p.insert("title".into(), json!(label));
        p.insert("label".into(), json!(label));
        p.insert("params".into(), json!(params.to_string()));
        p.insert("clientId".into(), json!(now()));
        p.insert("ttl".into(), json!(0));
        p.insert("imei".into(), json!(self.imei));
        if t.group {
            p.insert("grid".into(), json!(t.id));
            p.insert("visibility".into(), json!(0));
        } else {
            p.insert("toid".into(), json!(t.id));
        }
        let base = if t.group {
            format!("{}/api/group/location", self.service("group")?)
        } else {
            format!("{}/api/message/location", self.service("chat")?)
        };
        match self.post(&base, Value::Object(p), &[("nretry", "0".into())]).await {
            Ok(r) => return Ok(r),
            Err(e) => {
                // Only fall through when the server clearly created nothing
                // (unknown endpoint / rejected params). A network timeout could
                // mean it DID land — re-sending would duplicate, so stop there.
                let msg = e.to_string();
                let rejected = msg.contains("Zalo lỗi") || msg.contains("HTTP 4") || msg.contains("không hợp lệ");
                if !rejected {
                    return Err(e);
                }
            }
        }
        // 2) Generic forward endpoint with location msgInfo (voice/video/card pattern).
        let info = json!({
            "title": label,
            "description": address,
            "address": address,
            "latitude": lat,
            "longitude": lng,
            "params": params.to_string(),
            "action": "chat.location.new",
        });
        let mut p = Map::new();
        p.insert("ttl".into(), json!(0));
        p.insert("zsource".into(), json!(-1));
        p.insert("msgType".into(), json!(LOCATION_FORWARD_MSG_TYPE));
        p.insert("clientId".into(), json!(now().to_string()));
        p.insert("msgInfo".into(), json!(info.to_string()));
        p.insert("imei".into(), json!(self.imei));
        if t.group {
            p.insert("grid".into(), json!(t.id));
            p.insert("visibility".into(), json!(0));
        } else {
            p.insert("toId".into(), json!(t.id));
        }
        let base = format!("{}/api/{}/forward", self.service("file")?, if t.group { "group" } else { "message" });
        self.post(&base, Value::Object(p), &[]).await
    }

    /// Zalo reminder ("Nhắc hẹn") shown to both sides / the whole group.
    pub async fn create_reminder(&self, t: &ThreadRef, title: &str, start_ms: i64, repeat: i64) -> Result<Value> {
        let svc = self.service("group_board")?;
        if t.group {
            let p = json!({"grid": t.id, "type": 0, "color": -16245706, "emoji": "⏰", "startTime": start_ms, "duration": -1,
                           "params": json!({"title": title}).to_string(), "repeat": repeat, "src": 1, "imei": self.imei, "pinAct": 0});
            self.post(&format!("{}/api/board/topic/createv2", svc), p, &[]).await
        } else {
            let obj = json!({"toUid": t.id, "type": 0, "color": -16245706, "emoji": "⏰", "startTime": start_ms, "duration": -1,
                             "params": {"title": title}, "needPin": false, "repeat": repeat, "creatorUid": self.uid, "src": 1});
            self.post(&format!("{}/api/board/oneone/create", svc), json!({"objectData": obj.to_string(), "imei": self.imei}), &[]).await
        }
    }

    // ---------------- stickers ----------------

    /// Sticker ids Zalo suggests for a keyword (what the phone shows above the keyboard).
    pub async fn sticker_suggest(&self, keyword: &str) -> Result<Vec<i64>> {
        let base = format!("{}/api/message/sticker/suggest/stickers", self.service("sticker")?);
        let d = self.get(&base, json!({"keyword": keyword, "gif": 1, "guggy": 0, "imei": self.imei}), &[]).await?;
        Ok(d.get("sugg_sticker").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|x| x.get("sticker_id").and_then(|i| i.as_i64())).collect()).unwrap_or_default())
    }

    pub async fn sticker_detail(&self, id: i64) -> Result<Value> {
        let base = format!("{}/api/message/sticker/sticker_detail", self.service("sticker")?);
        self.get(&base, json!({"sid": id}), &[]).await
    }

    pub async fn send_sticker(&self, t: &ThreadRef, id: i64, cate: i64, typ: i64, cli: i64) -> Result<Value> {
        let base = if t.group { format!("{}/api/group/sticker", self.service("group")?) } else { format!("{}/api/message/sticker", self.service("chat")?) };
        let mut p = Map::new();
        p.insert("stickerId".into(), json!(id));
        p.insert("cateId".into(), json!(cate));
        p.insert("type".into(), json!(typ));
        p.insert("clientId".into(), json!(cli));
        p.insert("imei".into(), json!(self.imei));
        p.insert("zsource".into(), json!(101));
        if t.group {
            p.insert("grid".into(), json!(t.id));
        } else {
            p.insert("toid".into(), json!(t.id));
        }
        self.post(&base, Value::Object(p), &[("nretry", "0".into())]).await
    }

    pub async fn typing(&self, t: &ThreadRef) -> Result<()> {
        let mut p = Map::new();
        if t.group { p.insert("grid".into(), json!(t.id)); } else { p.insert("toid".into(), json!(t.id)); p.insert("destType".into(), json!(3)); }
        p.insert("imei".into(), json!(self.imei));
        let base = if t.group { format!("{}/api/group/typing", self.service("group")?) } else { format!("{}/api/message/typing", self.service("chat")?) };
        self.post(&base, Value::Object(p), &[]).await.map(|_| ())
    }

    fn msg_infos(&self, metas: &[Value]) -> Vec<Value> {
        metas
            .iter()
            .map(|m| {
                let to = vstr(m, "to");
                json!({"cmi": vstr(m, "cli"), "gmi": vstr(m, "gid"), "si": vstr(m, "from"), "di": if to == self.uid { "0".to_string() } else { to },
                       "mt": vstr(m, "mt"), "st": 0, "at": 0, "cmd": 0, "ts": 0})
            })
            .collect()
    }

    pub async fn seen(&self, t: &ThreadRef, metas: &[Value]) -> Result<()> {
        if metas.is_empty() { return Ok(()); }
        let mut infos = Map::new();
        infos.insert("data".into(), json!(self.msg_infos(metas)));
        infos.insert(if t.group { "grid".into() } else { "senderId".into() }, json!(t.id));
        let mut p = Map::new();
        p.insert("msgInfos".into(), json!(Value::Object(infos).to_string()));
        if t.group { p.insert("imei".into(), json!(self.imei)); }
        let base = if t.group { format!("{}/api/group/seenv2", self.service("group")?) } else { format!("{}/api/message/seenv2", self.service("chat")?) };
        self.post(&base, Value::Object(p), &[("nretry", "0".into())]).await.map(|_| ())
    }

    pub async fn delivered(&self, t: &ThreadRef, metas: &[Value]) -> Result<()> {
        if metas.is_empty() { return Ok(()); }
        let mut infos = Map::new();
        infos.insert("seen".into(), json!(0));
        infos.insert("data".into(), json!(self.msg_infos(metas)));
        if t.group { infos.insert("grid".into(), json!(t.id)); }
        let mut p = Map::new();
        p.insert("msgInfos".into(), json!(Value::Object(infos).to_string()));
        if t.group { p.insert("imei".into(), json!(self.imei)); }
        let base = if t.group { format!("{}/api/group/deliveredv2", self.service("group")?) } else { format!("{}/api/message/deliveredv2", self.service("chat")?) };
        self.post(&base, Value::Object(p), &[]).await.map(|_| ())
    }

    pub async fn create_poll(&self, group_id: &str, question: &str, options: &[String], multi: bool) -> Result<Value> {
        let base = format!("{}/api/poll/create", self.service("group")?);
        let p = json!({"group_id": group_id, "question": question, "options": options, "expired_time": 0, "pinAct": false,
                       "allow_multi_choices": multi, "allow_add_new_option": false, "is_hide_vote_preview": false,
                       "is_anonymous": false, "poll_type": 0, "src": 1, "imei": self.imei});
        self.post(&base, p, &[]).await
    }

    pub async fn poll_detail(&self, poll_id: &str) -> Result<Value> {
        let base = format!("{}/api/poll/detail", self.service("group")?);
        self.post(&base, json!({"poll_id": poll_id.parse::<i64>().unwrap_or(0), "imei": self.imei}), &[]).await
    }

    pub async fn vote_poll(&self, poll_id: &str, option_ids: &[i64]) -> Result<()> {
        let base = format!("{}/api/poll/vote", self.service("group")?);
        self.post(&base, json!({"poll_id": poll_id.parse::<i64>().unwrap_or(0), "option_ids": option_ids, "imei": self.imei}), &[]).await.map(|_| ())
    }

    /// One page from Zalo's cloud message service. Returns (messages, lastMsgId, hasMore, isOld).
    pub async fn cloud_page(&self, group_id: &str, last_gid: Option<&str>, is_old: bool) -> Result<(Vec<Value>, String, bool, bool)> {
        let gid = group_id.trim_start_matches("g_").trim_start_matches('g');
        let svc = self.service("group_cloud_message")?;
        let base = format!("{}/api/cm/{}", svc, if is_old { "getoldv2" } else { "getrecentv2" });
        let p = json!({"groupId": gid, "globalMsgId": last_gid.unwrap_or("0"), "count": 50, "msgIds": [],
                       "imei": self.imei, "src": if last_gid.is_some() { 3 } else { 1 }});
        let d = self.get(&base, p, &[("nretry", "0".into())]).await?;
        let d = match d {
            Value::String(s) => serde_json::from_str(&s).unwrap_or(Value::Null),
            v => v,
        };
        let msgs = d.get("groupMsgs").and_then(|v| v.as_array()).cloned().unwrap_or_default();
        let truthy = |k: &str| d.get(k).map(|v| v.as_bool().unwrap_or(v.as_i64().unwrap_or(0) != 0)).unwrap_or(false);
        Ok((msgs, vstr(&d, "lastMsgId"), truthy("hasMore"), truthy("isOld")))
    }

    /// Recent group messages: cloud service first (following its cursor a few pages when the
    /// newest page is empty), then the plain group history API as a fallback.
    pub async fn cloud_messages(&self, group_id: &str, last_gid: Option<&str>) -> Result<Vec<Value>> {
        let mut first_err = None;
        match self.cloud_page(group_id, last_gid, last_gid.is_some()).await {
            Ok((mut msgs, mut cursor, mut more, mut old)) => {
                let mut guard = 0;
                while msgs.is_empty() && more && !cursor.is_empty() && guard < 3 {
                    guard += 1;
                    match self.cloud_page(group_id, Some(&cursor), old).await {
                        Ok((m, c, h, o)) => {
                            if c == cursor && m.is_empty() { break; }
                            msgs = m; cursor = c; more = h; old = o;
                        }
                        Err(e) => { first_err = Some(e); break; }
                    }
                }
                if !msgs.is_empty() { return Ok(msgs); }
            }
            Err(e) => first_err = Some(e),
        }
        // `/api/group/history` was removed by Zalo (404); older group history comes from the phone sync.
        match first_err { Some(e) => Err(e), None => Ok(Vec::new()) }
    }

    /// Latest messages of a group through the group service (zca-js getGroupChatHistory).
    pub async fn group_history(&self, group_id: &str) -> Result<Vec<Value>> {
        let gid = group_id.trim_start_matches("g_").trim_start_matches('g');
        let base = format!("{}/api/group/history", self.service("group")?);
        let d = self.get(&base, json!({"grid": gid, "count": 50}), &[]).await?;
        let d = match d {
            Value::String(s) => serde_json::from_str(&s).unwrap_or(Value::Null),
            v => v,
        };
        Ok(d.get("groupMsgs").and_then(|v| v.as_array()).cloned().unwrap_or_default())
    }

    /// Look up Zalo users by phone numbers ("0..." is converted to "84...").
    pub async fn users_by_phones(&self, phones: &[String]) -> Result<Vec<(String, String, String)>> {
        let base = format!("{}/api/friend/profile/multiget", self.service("friend")?);
        let mut out = Vec::new();
        for chunk in phones.chunks(50) {
            let conv: Vec<String> = chunk.iter().map(|p| if let Some(r) = p.strip_prefix('0') { format!("84{}", r) } else { p.clone() }).collect();
            let d = self.get(&base, json!({"phones": conv, "avatar_size": 480, "language": "vi"}), &[]).await?;
            if let Some(m) = d.as_object() {
                for (i, orig) in chunk.iter().enumerate() {
                    if let Some(u) = m.get(&conv[i]) {
                        let uid = vstr(u, "uid");
                        if !uid.is_empty() {
                            let dn = vstr(u, "display_name");
                            out.push((orig.clone(), uid, if dn.is_empty() { vstr(u, "zalo_name") } else { dn }));
                        }
                    }
                }
            }
        }
        Ok(out)
    }

    pub async fn keepalive(&self) -> Result<()> {
        let base = format!("{}/keepalive", self.service("chat")?);
        let url = self.url(&base, &[("imei", self.imei.clone())], true);
        self.http.get(url).send().await?;
        Ok(())
    }

    pub fn cookie_header(&self, url: &str) -> String {
        let Ok(u) = reqwest::Url::parse(url) else { return String::new() };
        let store = match self.cookies.lock() { Ok(s) => s, Err(_) => return String::new() };
        store.get_request_values(&u).map(|(k, v)| format!("{}={}", k, v)).collect::<Vec<_>>().join("; ")
    }

    /// Send `{data, reqId}` on the live websocket (zca-js `sendRequest`); returns the reqId.
    pub fn ws_request(&self, cmd: u16, data: Value) -> Result<String> {
        let id = format!("req_{}", self.ws_seq.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        let body = json!({"data": data, "reqId": id}).to_string();
        let mut f = Vec::with_capacity(4 + body.len());
        f.push(1u8);
        f.extend_from_slice(&cmd.to_le_bytes());
        f.push(0);
        f.extend_from_slice(body.as_bytes());
        let g = self.ws_out.lock();
        let tx = g.as_ref().ok_or_else(|| anyhow!("Chưa kết nối realtime — đợi trạng thái Đã kết nối rồi thử lại"))?;
        tx.send(f).map_err(|_| anyhow!("Mất kết nối realtime"))?;
        Ok(id)
    }

    pub fn socket_ready(&self) -> bool {
        self.ws_out.lock().as_ref().is_some_and(|t| !t.is_closed())
    }

    /// Require the same confirmed connection for three seconds before a phone transfer.
    pub async fn wait_ws(&self, secs: u64) -> bool {
        let mut since = None;
        for _ in 0..secs * 2 {
            let generation = self.ws_epoch.load(std::sync::atomic::Ordering::SeqCst);
            if !self.socket_ready() {
                since = None;
            } else {
                let (epoch, start) = *since.get_or_insert((generation, tokio::time::Instant::now()));
                if epoch != generation { since = None; }
                else if start.elapsed() >= std::time::Duration::from_secs(3) { return true; }
            }
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        }
        false
    }

    /// Resolve Zalo "noised" global ids (sync protocol) to real user/group ids.
    /// Last time a user was online, in ms (None when they hide their online status).
    pub async fn last_online(&self, uid: &str) -> Result<Option<i64>> {
        let base = format!("{}/api/social/profile/lastOnline", self.service("profile")?);
        let d = self.get(&base, json!({"uid": uid, "conv_type": 1, "imei": self.imei}), &[]).await?;
        let shown = d.pointer("/settings/show_online_status").map(|v| v.as_bool().unwrap_or_else(|| v.as_i64().unwrap_or(1) != 0)).unwrap_or(true);
        let ts = d.get("lastOnline").and_then(|v| v.as_i64().or_else(|| v.as_str().and_then(|x| x.parse().ok()))).unwrap_or(0);
        if !shown || ts <= 0 {
            return Ok(None);
        }
        Ok(Some(if ts < 100_000_000_000 { ts * 1000 } else { ts }))
    }

    /// Friends online right now (Zalo Web's green dots): `{onlines: [{userId, status}]}`.
    pub async fn friend_onlines(&self) -> Result<Vec<String>> {
        let base = format!("{}/api/social/friend/onlines", self.service("profile")?);
        let d = self.get(&base, json!({"imei": self.imei}), &[]).await?;
        Ok(collect_onlines(&d))
    }

    /// Sends a friend request (same call as Zalo Web's "Kết bạn").
    pub async fn send_friend_request(&self, uid: &str, msg: &str) -> Result<()> {
        let base = format!("{}/api/friend/sendreq", self.service("friend")?);
        let p = json!({"toid": uid, "msg": msg, "reqsrc": 30, "imei": self.imei, "language": "vi",
                       "srcParams": json!({"uidTo": uid}).to_string()});
        self.post(&base, p, &[]).await?;
        Ok(())
    }

    /// Incoming friend requests (recommendsv2, recommType=2).
    pub async fn friend_requests(&self) -> Result<Vec<Value>> {
        let base = format!("{}/api/friend/recommendsv2/list", self.service("friend")?);
        let d = self.get(&base, json!({"imei": self.imei}), &[]).await?;
        let items = d.get("recommItems").and_then(|v| v.as_array()).cloned().unwrap_or_default();
        Ok(items.into_iter().filter_map(|it| {
            let info = it.get("dataInfo")?;
            if info.get("recommType").and_then(|v| v.as_i64()) != Some(2) { return None; }
            Some(json!({"uid": info.get("userId").and_then(|v| v.as_str()).unwrap_or(""),
                "name": info.get("displayName").and_then(|v| v.as_str()).unwrap_or(""),
                "phone": info.get("phoneNumber").and_then(|v| v.as_str()).unwrap_or(""),
                "msg": info.pointer("/recommInfo/message").and_then(|v| v.as_str()).unwrap_or("")}))
        }).collect())
    }

    pub async fn accept_friend(&self, uid: &str) -> Result<()> {
        let base = format!("{}/api/friend/accept", self.service("friend")?);
        self.post(&base, json!({"fid": uid, "language": "vi", "imei": self.imei}), &[]).await?;
        Ok(())
    }

    /// Resolves the "noised" ids used by phone sync into real user/group ids.
    /// The endpoint answers `{data: {noised: realId}}` (one more `data` level than usual).
    /// Returns the map plus the number of chunks that failed (errors never abort the whole map).
    pub async fn decrypt_gids(&self, noised: &[String]) -> Result<(HashMap<String, String>, usize, Option<String>)> {
        let base = format!("{}/api/gid/decrypt", self.service("profile")?);
        let mut out = HashMap::new();
        let (mut failed, mut last_err) = (0usize, None);
        for chunk in noised.chunks(50) {
            let mut got = None;
            for attempt in 0..3 {
                match self.get(&base, json!({"globalUids": serde_json::to_string(chunk)?}), &[]).await {
                    Ok(d) => { got = Some(d); break; }
                    Err(e) => {
                        last_err = Some(e.to_string());
                        tokio::time::sleep(std::time::Duration::from_millis(400 * (attempt + 1))).await;
                    }
                }
            }
            let Some(d) = got else { failed += 1; continue };
            collect_gids(&d, &mut out);
        }
        Ok((out, failed, last_err))
    }

    pub fn ws_count(&self) -> usize {
        self.ws_urls.len().max(1)
    }

    pub fn ws_url(&self, idx: usize) -> Option<String> {
        let base = ws_path(self.ws_urls.get(idx % self.ws_urls.len().max(1))?);
        Some(self.url(&base, &[("t", now().to_string())], true))
    }
}


/// "wss://host?x" would make the request line "GET ?x" (Zalo answers 501): force a "/" path.
pub fn ws_path(url: &str) -> String {
    let mut base = url.to_string();
    if let Some(i) = base.find("://") {
        if !base[i + 3..].contains('/') {
            match base.find('?') {
                Some(q) => base.insert(q, '/'),
                None => base.push('/'),
            }
        }
    }
    base
}

#[cfg(test)]
mod ws_tests {
    #[test]
    fn ws_path() {
        assert_eq!(super::ws_path("wss://ws2-msg.chat.zalo.me"), "wss://ws2-msg.chat.zalo.me/");
        assert_eq!(super::ws_path("wss://ws2-msg.chat.zalo.me?a=1"), "wss://ws2-msg.chat.zalo.me/?a=1");
        assert_eq!(super::ws_path("wss://h/x?a=1"), "wss://h/x?a=1");
    }
}

pub fn client_msg_type(mt: &str) -> i64 {
    match mt {
        "chat.voice" => 31,
        "chat.photo" => 32,
        "chat.sticker" => 36,
        "chat.doodle" => 37,
        "chat.recommended" | "chat.link" => 38,
        "chat.video.msg" => 44,
        "share.file" => 46,
        "chat.gif" => 49,
        "chat.location.new" => 43,
        _ => 1,
    }
}

/// Map app emoji <-> Zalo reaction codes.
/// Every Zalo reaction: (emoji shown in ZaLEHA, Zalo icon code, Zalo rType). First 6 = quick bar.
pub const REACTIONS: &[(&str, &str, i64)] = &[
    ("❤️", "/-heart", 5), ("👍", "/-strong", 3), ("😂", ":')", 7), ("😍", ";xx", 29), ("😭", ":-((", 2), ("✅", "/-ok", 68),
    ("😘", ":-*", 8), ("💩", "/-shit", 66), ("🌹", "/-rose", 120), ("💔", "/-break", 65), ("👎", "/-weak", 4),
    ("😆", ":>", 0), ("😮", ":o", 32), ("😡", ":-h", 20), ("😕", ";-/", 51), ("😉", ";-)", 45), ("🥀", "/-fade", 121), ("☀️", "/-li", 67), ("🎂", "/-bd", 126),
    ("💣", "/-bome", 127), ("✌️", "/-v", 69), ("🫶", "/-thanks", 70), ("👊", "/-punch", 71), ("📤", "/-share", 72),
    ("🙏", "_()_", 73), ("🙅", "/-no", 131), ("😒", "/-bad", 132), ("🥰", "/-loveu", 133), ("😓", "--b", 1), ("😩", ":((", 16),
    ("😏", "x-)", 21), ("🤓", "8-)", 22), ("😁", ";-d", 23), ("😎", "b-)", 26), ("😐", ":--|", 30), ("☹️", "p-(", 35),
    ("👋", ":-bye", 36), ("😴", "|-)", 38), ("😅", ":wipe", 39), ("🤭", ":-dig", 42), ("😧", "&-(", 44), ("👏", ":handclap", 46),
    ("😠", ">-|", 47), ("🤪", ":-f", 48), ("🤨", ":-l", 49), ("🙄", ":-r", 50), ("🤐", ";-x", 52), ("😲", ":-o", 53),
    ("😳", ";-s", 54), ("😱", ";-a", 60), ("😞", ":-<", 61), ("🤣", ":))", 62), ("🤑", "$-)", 63), ("🍺", "/-beer", 99),
];

pub fn emoji_to_zalo(e: &str) -> (&'static str, i64) {
    if e.is_empty() {
        return ("", -1);
    }
    // Older ZaLEHA builds used these for haha / cry.
    let e = match e { "🥲" => "😂", "😢" => "😭", other => other };
    REACTIONS.iter().find(|r| r.0 == e).map(|r| (r.1, r.2)).unwrap_or(("/-heart", 5))
}

pub fn zalo_to_emoji(icon: &str) -> Option<&'static str> {
    if icon.is_empty() {
        return None;
    }
    Some(REACTIONS.iter().find(|r| r.1 == icon).map(|r| r.0).unwrap_or("👍"))
}

static API_VER: Mutex<Option<(std::time::Instant, (i64, i64))>> = Mutex::new(None);

/// apiType/apiVersion, re-detected at most every 6 hours.
pub async fn cached_api_version(http: &reqwest::Client) -> (i64, i64) {
    if let Some((at, v)) = *API_VER.lock() {
        if at.elapsed() < Duration::from_secs(6 * 3600) {
            return v;
        }
    }
    match detect_api_version(http).await {
        Some(v) => {
            *API_VER.lock() = Some((std::time::Instant::now(), v));
            v
        }
        None => API_VER.lock().map(|(_, v)| v).unwrap_or((DEFAULT_API_TYPE, DEFAULT_API_VERSION)),
    }
}

/// Read the current apiType/apiVersion from the Zalo Web bundle.
pub async fn detect_api_version(http: &reqwest::Client) -> Option<(i64, i64)> {
    let html = http.get("https://chat.zalo.me/").header("Accept", "text/html").send().await.ok()?.text().await.ok()?;
    let bundle_embed = html.contains("__ZaBUNDLENAME__") && html.to_lowercase().contains("'embed'");
    let mut urls: Vec<String> = Vec::new();
    let mut rest = html.as_str();
    while let Some(i) = rest.find("<script") {
        rest = &rest[i + 7..];
        let end = rest.find('>').unwrap_or(rest.len());
        let tag = &rest[..end];
        if let Some(sp) = tag.find("src=") {
            let q = tag[sp + 4..].chars().next().unwrap_or('"');
            let v = &tag[sp + 5..];
            if let Some(e) = v.find(q) {
                let u = &v[..e];
                if u.ends_with(".js") && u.contains("zalo-chat-static.") {
                    urls.push(if u.starts_with("//") { format!("https:{}", u) } else { u.to_string() });
                }
            }
        }
    }
    urls.sort_by_key(|u| !u.contains("default-embed-render"));
    for u in urls.iter().take(8) {
        let Ok(r) = http.get(u).send().await else { continue };
        let Ok(js) = r.text().await else { continue };
        let ver = js.find("apiVersion:").and_then(|i| js[i + 11..].split(|c: char| !c.is_ascii_digit()).next().and_then(|n| n.parse::<i64>().ok()));
        let typ = js.find("apiType:").and_then(|i| {
            let t = &js[i + 8..];
            if let Some(r) = t.strip_prefix("\"embed\"===__ZaBUNDLENAME__?") {
                let mut it = r.split(|c: char| !c.is_ascii_digit()).filter(|x| !x.is_empty());
                let embed = it.next()?.parse::<i64>().ok()?;
                let def = it.next()?.parse::<i64>().ok()?;
                Some(if bundle_embed { embed } else { def })
            } else {
                t.split(|c: char| !c.is_ascii_digit()).next()?.parse::<i64>().ok()
            }
        });
        if let (Some(v), Some(t)) = (ver, typ) {
            if v > 0 && t > 0 {
                return Some((t, v));
            }
        }
    }
    None
}

/// Accepts `{data:{n:id}}`, `{n:id}`, `{n:{uid|id|groupId:..}}` or `[{globalId, uid|id}]`.
pub fn collect_gids(d: &Value, out: &mut HashMap<String, String>) {
    fn idv(v: &Value) -> String {
        match v {
            Value::String(s) => s.clone(),
            Value::Number(n) => n.to_string(),
            Value::Object(o) => ["uid", "id", "userId", "groupId", "gid"].iter().find_map(|k| o.get(*k)).map(idv).unwrap_or_default(),
            _ => String::new(),
        }
    }
    match d {
        Value::Object(m) => {
            if let Some(inner) = m.get("data").filter(|v| v.is_object() || v.is_array()) {
                return collect_gids(inner, out);
            }
            for (k, v) in m {
                let id = idv(v);
                if !id.is_empty() && id != "0" {
                    out.insert(k.clone(), id);
                }
            }
        }
        Value::Array(a) => {
            for it in a {
                let k = ["globalId", "globalUid", "noisedId", "gid"].iter().find_map(|k| it.get(*k)).map(idv).unwrap_or_default();
                let id = ["uid", "id", "userId", "groupId"].iter().find_map(|k| it.get(*k)).map(idv).unwrap_or_default();
                if !k.is_empty() && !id.is_empty() && id != "0" {
                    out.insert(k, id);
                }
            }
        }
        _ => {}
    }
}
