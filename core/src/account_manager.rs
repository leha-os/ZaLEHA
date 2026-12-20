//! Account manager: add / remove / switch / list accounts and own the sessions.

use crate::events::emit;
use crate::protocol::{self, LoginFlow, LoginResult, LoginStatus};
use crate::session::{privacy, Session};
use crate::storage::account_db::AccountDb;
use crate::storage::master::{AccountRow, MasterDb};
use anyhow::{anyhow, Result};
use parking_lot::{Mutex, RwLock};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tokio::runtime::Runtime;

pub const DEFAULT_MAX_ACCOUNTS: i64 = 5;
pub const HARD_MAX_ACCOUNTS: i64 = 10;

struct PendingLogin {
    flow: Arc<tokio::sync::Mutex<Box<dyn LoginFlow>>>,
    db_key: String,
    backend: String,
}

pub struct AccountManager {
    pub rt: Runtime,
    pub data_dir: PathBuf,
    pub master: MasterDb,
    sessions: RwLock<HashMap<String, Arc<Session>>>,
    active: RwLock<Option<String>>,
    flows: Mutex<HashMap<String, PendingLogin>>,
    broken: RwLock<Vec<String>>,
    keys: RwLock<HashMap<String, String>>,
}

impl AccountManager {
    pub fn init(data_dir: PathBuf, master_key: &str, keys: HashMap<String, String>) -> Result<Self> {
        std::fs::create_dir_all(data_dir.join("accounts"))?;
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).thread_name("zaleha-core").enable_all().build()?;
        let master = MasterDb::open(&data_dir.join("master.db"), master_key)?;
        let mgr = AccountManager {
            rt,
            data_dir,
            master,
            sessions: RwLock::new(HashMap::new()),
            active: RwLock::new(None),
            flows: Mutex::new(HashMap::new()),
            broken: RwLock::new(Vec::new()),
            keys: RwLock::new(HashMap::new()),
        };
        for row in mgr.master.accounts()? {
            match keys.get(&row.id) {
                Some(k) => {
                    if mgr.open_session(&row, k).is_err() {
                        mgr.broken.write().push(row.id.clone());
                    }
                }
                None => mgr.broken.write().push(row.id.clone()),
            }
        }
        let saved = mgr.master.get("active_account");
        let first = mgr.sessions.read().keys().next().cloned();
        *mgr.active.write() = saved.filter(|id| mgr.sessions.read().contains_key(id)).or(first);
        Ok(mgr)
    }

    fn account_dir(&self, id: &str) -> PathBuf {
        self.data_dir.join("accounts").join(id)
    }

    fn open_session(&self, row: &AccountRow, key: &str) -> Result<Arc<Session>> {
        let db = Arc::new(AccountDb::open(&self.account_dir(&row.id), &row.id, key)?);
        let creds = db.kv_get("credentials").unwrap_or_default();
        let conn = protocol::backend(&row.backend).connect(&row.uid, &creds);
        let label = if row.display_name.is_empty() { row.name.clone() } else { row.display_name.clone() };
        let s = Session::new(row.id.clone(), row.uid.clone(), db, conn, self.rt.handle().clone(), label, row.muted);
        s.start();
        self.keys.write().insert(row.id.clone(), key.to_string());
        self.sessions.write().insert(row.id.clone(), s.clone());
        Ok(s)
    }

    /// Drop and re-open one account's connection (manual "retry sync").
    pub fn reconnect(&self, id: &str) -> Result<()> {
        if self.sessions.read().get(id).is_some_and(|s| s.syncing_phone()) {
            return Err(anyhow!("Hãy dừng đồng bộ điện thoại trước khi kết nối lại"));
        }
        let row = self.master.accounts()?.into_iter().find(|r| r.id == id).ok_or_else(|| anyhow!("Tài khoản không tồn tại"))?;
        let key = self.keys.read().get(id).cloned().ok_or_else(|| anyhow!("Thiếu khoá tài khoản"))?;
        if let Some(old) = self.sessions.write().remove(id) {
            old.shutdown();
        }
        // The database must be released before it is opened again.
        std::thread::sleep(std::time::Duration::from_millis(300));
        self.open_session(&row, &key)?;
        emit(json!({"type": "accounts_changed"}));
        Ok(())
    }

    /// Network came back: reconnect accounts that are offline.
    pub fn reconnect_offline(&self) {
        let ids: Vec<String> = self.sessions.read().values().filter(|s| s.state.load(Ordering::Relaxed) == crate::session::OFFLINE).map(|s| s.id.clone()).collect();
        for id in ids {
            let _ = self.reconnect(&id);
        }
    }

    pub fn session(&self, id: &str) -> Result<Arc<Session>> {
        self.sessions.read().get(id).cloned().ok_or_else(|| anyhow!("Tài khoản không tồn tại"))
    }

    pub fn sessions(&self) -> Vec<Arc<Session>> {
        self.sessions.read().values().cloned().collect()
    }

    pub fn max_accounts(&self) -> i64 {
        self.master.get("max_accounts").and_then(|v| v.parse().ok()).unwrap_or(DEFAULT_MAX_ACCOUNTS).clamp(1, HARD_MAX_ACCOUNTS)
    }

    pub fn set_max_accounts(&self, n: i64) -> Result<()> {
        if !(1..=HARD_MAX_ACCOUNTS).contains(&n) {
            return Err(anyhow!("Giới hạn từ 1 đến {}", HARD_MAX_ACCOUNTS));
        }
        let count = self.sessions.read().len() as i64;
        if n < count {
            return Err(anyhow!("Đang có {} tài khoản, không thể đặt giới hạn thấp hơn", count));
        }
        self.master.set("max_accounts", &n.to_string())
    }

    pub fn active(&self) -> Option<String> {
        self.active.read().clone()
    }

    pub fn list(&self) -> Result<Value> {
        let active = self.active();
        let broken = self.broken.read().clone();
        let mut out = Vec::new();
        for row in self.master.accounts()? {
            let s = self.sessions.read().get(&row.id).cloned();
            let (state, unread, locked, bio) = match &s {
                Some(s) => (
                    s.state.load(Ordering::Relaxed),
                    s.db.unread_total(),
                    s.db.kv_get(privacy::APP_PIN).is_some(),
                    s.db.flag(privacy::APP_BIO, false),
                ),
                None => (0, 0, false, false),
            };
            out.push(json!({
                "id": row.id, "name": row.name, "displayName": row.display_name,
                "label": if row.display_name.is_empty() { row.name.clone() } else { row.display_name.clone() },
                "phone": row.phone, "avatar": row.avatar, "muted": row.muted, "state": state, "unread": unread,
                "locked": locked, "bio": bio, "active": active.as_deref() == Some(row.id.as_str()),
                "broken": broken.contains(&row.id), "backend": row.backend,
            }));
        }
        Ok(json!({ "accounts": out, "max": self.max_accounts(), "active": active }))
    }

    pub fn switch(&self, id: &str) -> Result<()> {
        self.session(id)?;
        *self.active.write() = Some(id.to_string());
        self.master.set("active_account", id)?;
        emit(json!({"type": "accounts_changed"}));
        Ok(())
    }

    pub fn rename(&self, id: &str, name: &str) -> Result<()> {
        let name = name.trim();
        if name.chars().count() > 40 {
            return Err(anyhow!("Tên tối đa 40 ký tự"));
        }
        self.master.update_field(id, "display_name", &name)?;
        if let Ok(s) = self.session(id) {
            let rows = self.master.accounts()?;
            let base = rows.iter().find(|r| r.id == id).map(|r| r.name.clone()).unwrap_or_default();
            *s.label.write() = if name.is_empty() { base } else { name.to_string() };
        }
        emit(json!({"type": "accounts_changed"}));
        Ok(())
    }

    pub fn set_muted(&self, id: &str, muted: bool) -> Result<()> {
        self.master.update_field(id, "muted", &(muted as i64))?;
        if let Ok(s) = self.session(id) {
            s.muted.store(muted, Ordering::Relaxed);
        }
        emit(json!({"type": "accounts_changed"}));
        Ok(())
    }

    /// Remove one account: stop its session and wipe only its DB, media and token.
    pub fn remove(&self, id: &str) -> Result<()> {
        if let Some(s) = self.sessions.write().remove(id) {
            s.shutdown();
        }
        self.master.delete(id)?;
        self.broken.write().retain(|x| x != id);
        let dir = self.account_dir(id);
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
        {
            let mut a = self.active.write();
            if a.as_deref() == Some(id) {
                *a = self.sessions.read().keys().next().cloned();
            }
        }
        if let Some(a) = self.active() {
            self.master.set("active_account", &a)?;
        }
        emit(json!({"type": "accounts_changed"}));
        Ok(())
    }

    // ---------------- login ----------------

    fn check_capacity(&self) -> Result<()> {
        if self.sessions.read().len() as i64 >= self.max_accounts() {
            return Err(anyhow!("Đã đạt tối đa {} tài khoản. Tăng giới hạn trong Cài đặt.", self.max_accounts()));
        }
        Ok(())
    }

    fn backend_mode(&self) -> String {
        self.master.get("backend").unwrap_or_else(|| "zalo".into())
    }

    fn new_flow(&self, db_key: &str) -> Result<(String, Arc<tokio::sync::Mutex<Box<dyn LoginFlow>>>)> {
        self.check_capacity()?;
        if !crate::util::valid_key_hex(db_key) {
            return Err(anyhow!("invalid key"));
        }
        let backend = self.backend_mode();
        let flow = Arc::new(tokio::sync::Mutex::new(protocol::backend(&backend).login()));
        let fid = crate::crypto::random_id("f_");
        self.flows.lock().insert(fid.clone(), PendingLogin { flow: flow.clone(), db_key: db_key.to_string(), backend });
        Ok((fid, flow))
    }

    pub fn qr_start(&self, db_key: &str) -> Result<Value> {
        let (fid, flow) = self.new_flow(db_key)?;
        let payload = self.rt.block_on(async { flow.lock().await.qr_generate().await })?;
        // Real Zalo returns a ready-made PNG; the demo returns a payload to encode.
        if let Some(png) = payload.strip_prefix("data:image/png;base64,") {
            return Ok(json!({ "flow": fid, "png": png }));
        }
        Ok(json!({ "flow": fid, "qr": crate::qr::matrix(&payload)? }))
    }

    pub fn qr_poll(&self, fid: &str) -> Result<Value> {
        let flow = self.flows.lock().get(fid).map(|p| p.flow.clone()).ok_or_else(|| anyhow!("Phiên đăng nhập đã hết hạn"))?;
        let st = self.rt.block_on(async { flow.lock().await.qr_poll().await })?;
        Ok(match st {
            LoginStatus::Waiting => json!({"status": "waiting"}),
            LoginStatus::Scanned { name } => json!({"status": "scanned", "name": name}),
            LoginStatus::Expired => {
                self.flows.lock().remove(fid);
                json!({"status": "expired"})
            }
            LoginStatus::Done(res) => json!({"status": "done", "account": self.finish(fid, res)?}),
        })
    }

    pub fn otp_request(&self, db_key: &str, phone: &str) -> Result<Value> {
        let (fid, flow) = self.new_flow(db_key)?;
        self.rt.block_on(async { flow.lock().await.otp_request(phone).await })?;
        Ok(json!({ "flow": fid }))
    }

    pub fn otp_verify(&self, fid: &str, phone: &str, code: &str) -> Result<Value> {
        let flow = self.flows.lock().get(fid).map(|p| p.flow.clone()).ok_or_else(|| anyhow!("Phiên đăng nhập đã hết hạn"))?;
        let res = self.rt.block_on(async { flow.lock().await.otp_verify(phone, code).await })?;
        Ok(json!({"status": "done", "account": self.finish(fid, res)?}))
    }

    pub fn import_session(&self, db_key: &str, raw: &str) -> Result<Value> {
        let (fid, flow) = self.new_flow(db_key)?;
        let res = self.rt.block_on(async { flow.lock().await.import_session(raw).await });
        match res {
            Ok(r) => Ok(json!({"status": "done", "account": self.finish(&fid, r)?})),
            Err(e) => {
                self.flows.lock().remove(&fid);
                Err(e)
            }
        }
    }

    pub fn cancel_flow(&self, fid: &str) {
        self.flows.lock().remove(fid);
    }

    /// New account from a backup (restore on another phone): DB keyed with `key`, session from `creds`.
    pub fn create_from_backup(&self, row: &AccountRow, key: &str, creds: &str) -> Result<Arc<Session>> {
        self.check_capacity()?;
        {
            let db = AccountDb::open(&self.account_dir(&row.id), &row.id, key)?;
            db.kv_set("credentials", creds)?;
        }
        let mut r = row.clone();
        r.muted = false;
        self.master.insert(&r)?;
        let s = self.open_session(&r, key)?;
        if self.active().is_none() {
            self.switch(&r.id)?;
        }
        Ok(s)
    }

    fn finish(&self, fid: &str, res: LoginResult) -> Result<Value> {
        let pending = self.flows.lock().remove(fid).ok_or_else(|| anyhow!("Phiên đăng nhập đã hết hạn"))?;
        if let Some(existing) = self.master.find_by_uid(&res.uid)? {
            // Logging in again on an account already here: refresh its session, keep its data
            // and its key (the app must not store the new key: "existing": true).
            let s = self.session(&existing)?;
            s.db.kv_set("credentials", &res.credentials)?;
            if pending.backend == "zalo" {
                // Like Zalo Web: every fresh login pulls the history from the phone.
                s.db.kv_set("auto_phonesync", "1")?;
            }
            self.reconnect(&existing)?;
            return Ok(json!({"id": existing, "name": res.name, "existing": true}));
        }
        self.check_capacity()?;
        let id = format!("a{}", &crate::crypto::sha256_hex(format!("{}/{}", pending.backend, res.uid).as_bytes())[..12]);
        let row = AccountRow {
            id: id.clone(),
            uid: res.uid.clone(),
            name: res.name.clone(),
            display_name: String::new(),
            phone: res.phone.clone(),
            avatar: res.avatar.clone(),
            muted: false,
            sort: 0,
            backend: pending.backend.clone(),
        };
        // Credentials go into the encrypted per-account DB before the session starts.
        {
            let db = AccountDb::open(&self.account_dir(&id), &id, &pending.db_key)?;
            db.kv_set("credentials", &res.credentials)?;
            if pending.backend == "zalo" {
                db.kv_set("auto_phonesync", "1")?;
            }
        }
        self.master.insert(&row)?;
        self.open_session(&row, &pending.db_key)?;
        if self.active().is_none() {
            self.switch(&id)?;
        }
        emit(json!({"type": "accounts_changed"}));
        Ok(json!({"id": id, "name": res.name}))
    }
}
