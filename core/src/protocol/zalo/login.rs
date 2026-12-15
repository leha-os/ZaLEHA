//! QR login against id.zalo.me (the same flow Zalo Web uses), plus a cookie
//! import path for users who already have a logged-in Zalo Web session.

use super::client::{self, ZaloClient, USER_AGENT};
use crate::protocol::{LoginFlow, LoginResult, LoginStatus};
use anyhow::{anyhow, Result};
use async_trait::async_trait;
use reqwest_cookie_store::CookieStoreMutex;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::{Duration, Instant};

const QR_TTL: Duration = Duration::from_secs(100);
const ID_REFERER: &str = "https://id.zalo.me/account?continue=https%3A%2F%2Fchat.zalo.me%2F";
const PC_REFERER: &str = "https://id.zalo.me/account?continue=https%3A%2F%2Fzalo.me%2Fpc";

#[derive(PartialEq)]
enum Stage {
    Idle,
    Scan,
    Confirm,
}

pub struct ZaloLogin {
    ua: String,
    imei: String,
    cookies: Arc<CookieStoreMutex>,
    http: Option<reqwest::Client>,
    version: String,
    code: String,
    started: Instant,
    stage: Stage,
    scanned_name: String,
}

impl ZaloLogin {
    pub fn new() -> Self {
        let ua = USER_AGENT.to_string();
        ZaloLogin {
            imei: client::new_imei(&ua),
            ua,
            cookies: Arc::new(CookieStoreMutex::default()),
            http: None,
            version: String::new(),
            code: String::new(),
            started: Instant::now(),
            stage: Stage::Idle,
            scanned_name: String::new(),
        }
    }

    fn http(&self) -> Result<&reqwest::Client> {
        self.http.as_ref().ok_or_else(|| anyhow!("Chưa tạo mã QR"))
    }

    async fn form(&self, url: &str, referer: &str, form: &[(&str, &str)], timeout: Duration) -> Result<Value> {
        let r = self
            .http()?
            .post(url)
            .header("Referer", referer)
            .header("Origin", "https://id.zalo.me")
            .header("sec-fetch-site", "same-origin")
            .header("sec-fetch-mode", "cors")
            .header("sec-fetch-dest", "empty")
            .form(form)
            .timeout(timeout)
            .send()
            .await?;
        Ok(r.json().await?)
    }

    async fn finish(&mut self) -> Result<LoginResult> {
        let http = self.http()?.clone();
        // Follows redirects and collects the chat.zalo.me session cookies.
        let _ = http
            .get("https://id.zalo.me/account/checksession?continue=https%3A%2F%2Fchat.zalo.me%2Findex.html")
            .header("Referer", ID_REFERER)
            .send()
            .await?;
        let info: Value = http.get("https://jr.chat.zalo.me/jr/userinfo").header("Referer", "https://chat.zalo.me/").send().await?.json().await?;
        let data = info.get("data").cloned().unwrap_or(Value::Null);
        if !data.get("logged").and_then(|v| v.as_bool()).unwrap_or(false) {
            return Err(anyhow!("Zalo không xác nhận đăng nhập, hãy thử lại"));
        }
        let creds = client::export_credentials(&self.imei, &self.ua, &self.cookies)?;
        // Validate the session end-to-end (getLoginInfo) before saving it.
        let zc = ZaloClient::connect(&creds).await?;
        let i = data.get("info").cloned().unwrap_or(Value::Null);
        let mut name = client::vstr(&i, "name");
        if name.is_empty() {
            name = if self.scanned_name.is_empty() { format!("Zalo {}", &zc.uid) } else { self.scanned_name.clone() };
        }
        Ok(LoginResult { uid: zc.uid.clone(), name, phone: client::vstr(&i, "phone"), avatar: client::vstr(&i, "avatar"), credentials: zc.credentials()? })
    }
}

#[async_trait]
impl LoginFlow for ZaloLogin {
    async fn qr_generate(&mut self) -> Result<String> {
        self.cookies = Arc::new(CookieStoreMutex::default());
        let http = client::build_http(self.cookies.clone(), &self.ua)?;
        let html = http
            .get("https://id.zalo.me/account?continue=https%3A%2F%2Fchat.zalo.me%2F")
            .header("Accept", "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8")
            .header("Referer", "https://chat.zalo.me/")
            .send()
            .await
            .map_err(|_| anyhow!("Không kết nối được Zalo, kiểm tra mạng"))?
            .text()
            .await?;
        let marker = "stc-zlogin.zdn.vn/main-";
        let version = html
            .find(marker)
            .map(|i| html[i + marker.len()..].chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect::<String>())
            .map(|v| v.trim_end_matches('.').to_string())
            .filter(|v| !v.is_empty())
            .ok_or_else(|| anyhow!("Không đọc được phiên bản đăng nhập Zalo"))?;
        self.http = Some(http);
        self.version = version;
        let v = self.version.clone();
        let t = Duration::from_secs(20);
        let _ = self.form("https://id.zalo.me/account/logininfo", PC_REFERER, &[("continue", "https://zalo.me/pc"), ("v", &v)], t).await;
        let _ = self.form("https://id.zalo.me/account/verify-client", PC_REFERER, &[("type", "device"), ("continue", "https://zalo.me/pc"), ("v", &v)], t).await;
        let r = self.form("https://id.zalo.me/account/authen/qr/generate", PC_REFERER, &[("continue", "https://zalo.me/pc"), ("v", &v)], t).await?;
        let data = r.get("data").ok_or_else(|| anyhow!("Zalo không tạo được mã QR"))?;
        self.code = client::vstr(data, "code");
        let image = client::vstr(data, "image");
        if self.code.is_empty() || image.is_empty() {
            return Err(anyhow!("Zalo không tạo được mã QR"));
        }
        self.started = Instant::now();
        self.stage = Stage::Scan;
        self.scanned_name.clear();
        Ok(if image.starts_with("data:") { image } else { format!("data:image/png;base64,{}", image) })
    }

    async fn qr_poll(&mut self) -> Result<LoginStatus> {
        if self.started.elapsed() > QR_TTL && self.stage != Stage::Confirm {
            self.stage = Stage::Idle;
            return Ok(LoginStatus::Expired);
        }
        let code = self.code.clone();
        let v = self.version.clone();
        let t = Duration::from_secs(25);
        match self.stage {
            Stage::Idle => Ok(LoginStatus::Expired),
            Stage::Scan => {
                let r = match self.form("https://id.zalo.me/account/authen/qr/waiting-scan", ID_REFERER, &[("code", &code), ("continue", "https://chat.zalo.me/"), ("v", &v)], t).await {
                    Ok(r) => r,
                    Err(e) if e.downcast_ref::<reqwest::Error>().map(|x| x.is_timeout()).unwrap_or(false) => return Ok(LoginStatus::Waiting),
                    Err(e) => return Err(e),
                };
                let ec = r.get("error_code").and_then(|v| v.as_i64()).unwrap_or(0);
                if ec == 8 {
                    return Ok(LoginStatus::Waiting);
                }
                if ec != 0 {
                    self.stage = Stage::Idle;
                    return Ok(LoginStatus::Expired);
                }
                self.scanned_name = r.get("data").map(|d| client::vstr(d, "display_name")).unwrap_or_default();
                self.stage = Stage::Confirm;
                Ok(LoginStatus::Scanned { name: self.scanned_name.clone() })
            }
            Stage::Confirm => {
                let form = [("code", code.as_str()), ("gToken", ""), ("gAction", "CONFIRM_QR"), ("continue", "https://chat.zalo.me/"), ("v", v.as_str())];
                let r = match self.form("https://id.zalo.me/account/authen/qr/waiting-confirm", ID_REFERER, &form, t).await {
                    Ok(r) => r,
                    Err(e) if e.downcast_ref::<reqwest::Error>().map(|x| x.is_timeout()).unwrap_or(false) => {
                        return Ok(LoginStatus::Scanned { name: self.scanned_name.clone() })
                    }
                    Err(e) => return Err(e),
                };
                match r.get("error_code").and_then(|v| v.as_i64()).unwrap_or(0) {
                    8 => Ok(LoginStatus::Scanned { name: self.scanned_name.clone() }),
                    -13 => {
                        self.stage = Stage::Idle;
                        Err(anyhow!("Bạn đã từ chối đăng nhập trên điện thoại"))
                    }
                    0 => {
                        self.stage = Stage::Idle;
                        Ok(LoginStatus::Done(self.finish().await?))
                    }
                    _ => {
                        self.stage = Stage::Idle;
                        Ok(LoginStatus::Expired)
                    }
                }
            }
        }
    }

    async fn otp_request(&mut self, _phone: &str) -> Result<()> {
        Err(anyhow!("Zalo không cho ứng dụng bên ngoài đăng nhập bằng OTP. Hãy dùng mã QR."))
    }

    async fn otp_verify(&mut self, _phone: &str, _code: &str) -> Result<LoginResult> {
        Err(anyhow!("Zalo không cho ứng dụng bên ngoài đăng nhập bằng OTP. Hãy dùng mã QR."))
    }

    /// Import an existing Zalo Web session: `{"imei": "...", "cookies": <array or cookie-header string>, "ua": "..."}`.
    async fn import_session(&mut self, raw: &str) -> Result<LoginResult> {
        let v: Value = serde_json::from_str(raw).map_err(|_| anyhow!("Dữ liệu phiên không đúng định dạng JSON"))?;
        let imei = client::vstr(&v, "imei");
        if imei.is_empty() {
            return Err(anyhow!("Thiếu imei (z_uuid trong localStorage của chat.zalo.me)"));
        }
        let ua = v.get("ua").or_else(|| v.get("userAgent")).and_then(|x| x.as_str()).unwrap_or(USER_AGENT).to_string();
        let store = CookieStoreMutex::default();
        {
            let mut s = store.lock().map_err(|_| anyhow!("cookie lock"))?;
            let base = reqwest::Url::parse("https://chat.zalo.me/")?;
            let mut add = |name: &str, value: &str, domain: &str| {
                let d = domain.trim_start_matches('.');
                let url = reqwest::Url::parse(&format!("https://{}/", if d.is_empty() { "chat.zalo.me" } else { d })).unwrap_or(base.clone());
                let c = format!("{}={}; Domain=.zalo.me; Path=/", name, value);
                let _ = s.parse(&c, &url);
            };
            match v.get("cookies").or_else(|| v.get("cookie")) {
                Some(Value::String(h)) => {
                    for part in h.split(';') {
                        if let Some((k, val)) = part.trim().split_once('=') {
                            add(k.trim(), val.trim(), "chat.zalo.me");
                        }
                    }
                }
                Some(Value::Array(a)) => {
                    for c in a {
                        add(&client::vstr(c, "name"), &client::vstr(c, "value"), &client::vstr(c, "domain"));
                    }
                }
                Some(Value::Object(o)) if o.contains_key("cookies") => {
                    for c in o["cookies"].as_array().cloned().unwrap_or_default() {
                        add(&client::vstr(&c, "key"), &client::vstr(&c, "value"), &client::vstr(&c, "domain"));
                    }
                }
                _ => return Err(anyhow!("Thiếu cookies")),
            }
        }
        let creds = client::export_credentials(&imei, &ua, &store)?;
        let zc = ZaloClient::connect(&creds).await?;
        let info = zc.user_info(&[zc.uid.clone()]).await.unwrap_or_default();
        let me = info.values().next().cloned().unwrap_or(json!({}));
        let name = client::vstr(&me, "displayName");
        Ok(LoginResult {
            uid: zc.uid.clone(),
            name: if name.is_empty() { format!("Zalo {}", zc.uid) } else { name },
            phone: client::vstr(&me, "phoneNumber"),
            avatar: client::vstr(&me, "avatar"),
            credentials: zc.credentials()?,
        })
    }
}
