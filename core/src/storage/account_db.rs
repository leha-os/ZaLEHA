//! Per-account encrypted database. One instance per account; nothing here is
//! shared between accounts, so messages can never leak from one to another.

use super::open_encrypted;
use crate::protocol::{kind, Op, PollDef, RemoteContact, RemoteConversation, RemoteMessage};
use crate::text::normalize::fold;
use anyhow::Result;
use parking_lot::Mutex;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const SCHEMA_VERSION: i64 = 8;
/// `muted` column: 0 = on, 1 = muted until turned back on, >1 = muted until that time (ms).
const MUTED_NOW: &str = "(muted=1 OR muted>CAST(strftime('%s','now') AS INTEGER)*1000)";
/// `folder` column: 0 = automatic, 1 = Ưu tiên, 2 = Khác.
const IS_FRIEND_CONV: &str = "EXISTS(SELECT 1 FROM contacts ct WHERE ct.id=substr(conversations.id,3) AND ct.is_friend=1)";

pub struct AccountDb {
    conn: Mutex<Connection>,
    pub dir: PathBuf,
    pub media_key: [u8; 32],
}

#[derive(Debug, Clone)]
pub struct NewMessage {
    pub id: String,
    pub server_id: Option<String>,
    pub conv_id: String,
    pub sender_id: String,
    pub sender_name: String,
    pub ts: i64,
    pub kind: i64,
    pub body: String,
    pub fmt: Value,
    pub reply_to: Option<String>,
    pub fwd_from: Option<String>,
    pub attach: Value,
    pub poll_id: Option<String>,
    pub status: i64,
    pub mine: bool,
    pub meta: Value,
}

impl NewMessage {
    pub fn from_remote(m: &RemoteMessage, my_uid: &str) -> Self {
        let mine = m.sender_id == my_uid;
        NewMessage {
            id: m.id.clone(),
            server_id: Some(m.id.clone()),
            conv_id: m.conv_id.clone(),
            sender_id: m.sender_id.clone(),
            sender_name: m.sender_name.clone(),
            ts: m.ts,
            kind: m.kind,
            body: m.body.clone(),
            fmt: m.fmt.clone(),
            reply_to: m.reply_to.clone(),
            fwd_from: None,
            attach: m.attach.clone(),
            poll_id: m.poll.as_ref().map(|p| p.id.clone()),
            status: if mine { 3 } else { 0 },
            mine,
            meta: m.meta.clone(),
        }
    }
}

pub fn preview(kind_: i64, body: &str, attach: &Value) -> String {
    if crate::text::e2ee::is_ciphertext(body) {
        return "🔒 Tin nhắn mã hoá đầu cuối".into();
    }
    match kind_ {
        kind::IMAGE => {
            let n = attach.get("items").and_then(|i| i.as_array()).map(|a| a.len()).unwrap_or(1);
            if n > 1 { format!("[Album {} ảnh]", n) } else { "[Hình ảnh]".into() }
        }
        kind::VIDEO => "[Video]".into(),
        kind::FILE => format!("[Tệp] {}", attach.get("name").and_then(|v| v.as_str()).unwrap_or("")),
        kind::VOICE => "[Tin nhắn thoại]".into(),
        kind::STICKER => format!("[Sticker] {}", body),
        kind::POLL => format!("[Bình chọn] {}", body),
        _ => {
            let one_line = body.replace('\n', " ");
            one_line.chars().take(90).collect()
        }
    }
}

fn json_or_null(s: Option<String>) -> Value {
    s.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null)
}

impl AccountDb {
    pub fn open(dir: &Path, account_id: &str, key_hex: &str) -> Result<Self> {
        std::fs::create_dir_all(dir.join("media"))?;
        let c = open_encrypted(&dir.join(format!("db_{}.db", account_id)), key_hex)?;
        let ver: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if ver < SCHEMA_VERSION {
            c.execute_batch(
                "CREATE TABLE IF NOT EXISTS kv(k TEXT PRIMARY KEY, v TEXT NOT NULL);
                 CREATE TABLE IF NOT EXISTS contacts(id TEXT PRIMARY KEY, name TEXT NOT NULL, phone TEXT NOT NULL DEFAULT '',
                    avatar TEXT NOT NULL DEFAULT '', is_friend INTEGER NOT NULL DEFAULT 1, conv_id TEXT);
                 CREATE TABLE IF NOT EXISTS conversations(id TEXT PRIMARY KEY, kind INTEGER NOT NULL, title TEXT NOT NULL,
                    title_norm TEXT NOT NULL DEFAULT '', avatar TEXT NOT NULL DEFAULT '', peer TEXT, members TEXT,
                    last_ts INTEGER NOT NULL DEFAULT 0, last_preview TEXT NOT NULL DEFAULT '', unread INTEGER NOT NULL DEFAULT 0,
                    pinned INTEGER NOT NULL DEFAULT 0, muted INTEGER NOT NULL DEFAULT 0, hidden INTEGER NOT NULL DEFAULT 0,
                    is_deleted INTEGER NOT NULL DEFAULT 0);
                 CREATE TABLE IF NOT EXISTS messages(rowid INTEGER PRIMARY KEY, id TEXT NOT NULL UNIQUE, server_id TEXT,
                    conv_id TEXT NOT NULL, sender_id TEXT NOT NULL, sender_name TEXT NOT NULL, ts INTEGER NOT NULL,
                    kind INTEGER NOT NULL, body TEXT NOT NULL, fmt TEXT, reply_to TEXT, fwd_from TEXT, attach TEXT,
                    poll_id TEXT, status INTEGER NOT NULL DEFAULT 0, recalled INTEGER NOT NULL DEFAULT 0,
                    mine INTEGER NOT NULL DEFAULT 0, is_deleted INTEGER NOT NULL DEFAULT 0);
                 CREATE INDEX IF NOT EXISTS msg_conv_ts ON messages(conv_id, ts, rowid);
                 CREATE INDEX IF NOT EXISTS msg_server ON messages(server_id);
                 CREATE VIRTUAL TABLE IF NOT EXISTS msg_fts USING fts5(norm, content='', contentless_delete=1,
                    tokenize='unicode61 remove_diacritics 2');
                 CREATE TABLE IF NOT EXISTS reactions(msg_id TEXT NOT NULL, user_id TEXT NOT NULL, emoji TEXT NOT NULL,
                    count INTEGER NOT NULL DEFAULT 1, PRIMARY KEY(msg_id, user_id, emoji));
                 CREATE TABLE IF NOT EXISTS reaction_events(action_id TEXT PRIMARY KEY);
                 CREATE TABLE IF NOT EXISTS pins(conv_id TEXT NOT NULL, msg_id TEXT NOT NULL, ts INTEGER NOT NULL,
                    PRIMARY KEY(conv_id, msg_id));
                 CREATE TABLE IF NOT EXISTS polls(id TEXT PRIMARY KEY, conv_id TEXT NOT NULL, question TEXT NOT NULL,
                    options TEXT NOT NULL, multi INTEGER NOT NULL DEFAULT 0);
                 CREATE TABLE IF NOT EXISTS poll_votes(poll_id TEXT NOT NULL, opt INTEGER NOT NULL, user_id TEXT NOT NULL,
                    PRIMARY KEY(poll_id, opt, user_id));
                 CREATE TABLE IF NOT EXISTS outbox(id INTEGER PRIMARY KEY AUTOINCREMENT, payload TEXT NOT NULL,
                    attempts INTEGER NOT NULL DEFAULT 0, created INTEGER NOT NULL);
                 CREATE TABLE IF NOT EXISTS media(id TEXT PRIMARY KEY, conv_id TEXT NOT NULL, kind INTEGER NOT NULL,
                    name TEXT NOT NULL DEFAULT '', mime TEXT NOT NULL DEFAULT '', size INTEGER NOT NULL DEFAULT 0,
                    cleared INTEGER NOT NULL DEFAULT 0, created INTEGER NOT NULL);
                 CREATE INDEX IF NOT EXISTS media_conv ON media(conv_id);",
            )?;
        }
        if ver < 2 {
            // v2: protocol meta, contact birthdays, remote media URLs, CRM.
            c.execute_batch(
                "ALTER TABLE messages ADD COLUMN meta TEXT;
                 ALTER TABLE contacts ADD COLUMN birthday TEXT NOT NULL DEFAULT '';
                 ALTER TABLE media ADD COLUMN url TEXT;
                 ALTER TABLE media ADD COLUMN thumb_url TEXT;",
            )?;
            crate::crm::store::migrate(&c)?;
        }
        if ver < 3 {
            crate::crm::store::migrate_v3(&c)?;
        }
        if ver < 4 {
            // v4: recall log (who recalled what, when) for CRM follow-up.
            c.execute_batch(
                "CREATE TABLE IF NOT EXISTS recall_log(id INTEGER PRIMARY KEY AUTOINCREMENT, conv TEXT NOT NULL, msg_id TEXT NOT NULL,
                    sender_id TEXT NOT NULL DEFAULT '', sender_name TEXT NOT NULL DEFAULT '', preview TEXT NOT NULL DEFAULT '',
                    msg_ts INTEGER NOT NULL DEFAULT 0, recalled_at INTEGER NOT NULL, mine INTEGER NOT NULL DEFAULT 0, UNIQUE(msg_id));
                 CREATE INDEX IF NOT EXISTS recall_log_ts ON recall_log(recalled_at);",
            )?;
        }
        if ver < 5 {
            // v5: Ưu tiên/Khác folders (timed mutes reuse the `muted` column).
            c.execute_batch("ALTER TABLE conversations ADD COLUMN folder INTEGER NOT NULL DEFAULT 0;")?;
        }
        if ver < 6 {
            // v6: list previews that show end-to-end encrypted ciphertext.
            let rows: Vec<(String, String)> = {
                let mut st = c.prepare("SELECT id, last_preview FROM conversations WHERE length(last_preview) >= 40 AND instr(last_preview, ' ') IN (0, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21)")?;
                let v = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.filter_map(|r| r.ok()).collect();
                v
            };
            for (id, pv) in rows {
                let (head, tail) = match pv.find(": ") { Some(i) => (&pv[..i + 2], &pv[i + 2..]), None => ("", pv.as_str()) };
                if crate::text::e2ee::is_ciphertext(tail) {
                    c.execute("UPDATE conversations SET last_preview=?2 WHERE id=?1", params![id, format!("{head}🔒 Tin nhắn mã hoá đầu cuối")])?;
                }
            }
        }
        if ver < 8 {
            // v8: alternate media URLs (fallback when the HD variant expires or is
            // an undecodable format), audit log, drip enrollments.
            let _ = c.execute_batch(
                "ALTER TABLE media ADD COLUMN alt_urls TEXT NOT NULL DEFAULT '[]';
                 CREATE TABLE IF NOT EXISTS audit_log(id INTEGER PRIMARY KEY AUTOINCREMENT, ts INTEGER NOT NULL,
                    actor TEXT NOT NULL, action TEXT NOT NULL, conv_id TEXT NOT NULL DEFAULT '', detail TEXT NOT NULL DEFAULT '', ok INTEGER NOT NULL DEFAULT 1);
                 CREATE TABLE IF NOT EXISTS drip_enroll(conv_id TEXT NOT NULL, seq_id TEXT NOT NULL, step INTEGER NOT NULL DEFAULT 0,
                    next_at INTEGER NOT NULL, status TEXT NOT NULL DEFAULT 'active', PRIMARY KEY(conv_id, seq_id));",
            );
        }
        if ver < 7 {
            // v7: server mute list kept apart from conversation rows, so a mute for a
            // 1-1 chat that has no local row yet is not lost (it rang again before).
            c.execute_batch(
                "CREATE TABLE IF NOT EXISTS conv_mutes(conv_id TEXT PRIMARY KEY, until INTEGER NOT NULL);
                 INSERT OR IGNORE INTO conv_mutes(conv_id, until) SELECT id, muted FROM conversations WHERE muted<>0;",
            )?;
        }
        if ver < SCHEMA_VERSION {
            c.execute_batch(&format!("PRAGMA user_version = {}", SCHEMA_VERSION))?;
        }
        let key = hex::decode(key_hex)?;
        Ok(AccountDb { conn: Mutex::new(c), dir: dir.to_path_buf(), media_key: crate::crypto::derive_key(&key, "media") })
    }

    // ---------- key/value ----------

    pub fn kv_get(&self, k: &str) -> Option<String> {
        self.conn.lock().query_row("SELECT v FROM kv WHERE k=?1", [k], |r| r.get(0)).optional().ok().flatten()
    }

    pub fn kv_set(&self, k: &str, v: &str) -> Result<()> {
        self.conn.lock().execute("INSERT INTO kv(k,v) VALUES(?1,?2) ON CONFLICT(k) DO UPDATE SET v=excluded.v", params![k, v])?;
        Ok(())
    }

    pub fn kv_del(&self, k: &str) -> Result<()> {
        self.conn.lock().execute("DELETE FROM kv WHERE k=?1", [k])?;
        Ok(())
    }

    pub fn flag(&self, k: &str, default: bool) -> bool {
        self.kv_get(k).map(|v| v == "1").unwrap_or(default)
    }

    // ---------- contacts & conversations ----------

    pub fn upsert_contacts(&self, list: &[RemoteContact]) -> Result<()> {
        let mut c = self.conn.lock();
        let tx = c.savepoint()?;
        {
            let mut st = tx.prepare(
                "INSERT INTO contacts(id,name,phone,avatar,is_friend,birthday) VALUES(?1,?2,?3,?4,?5,?6)
                 ON CONFLICT(id) DO UPDATE SET name=CASE WHEN excluded.name<>'' THEN excluded.name ELSE contacts.name END,
                 phone=CASE WHEN excluded.phone<>'' THEN excluded.phone ELSE contacts.phone END,
                 avatar=CASE WHEN excluded.avatar<>'' THEN excluded.avatar ELSE contacts.avatar END, is_friend=MAX(excluded.is_friend, contacts.is_friend),
                 birthday=CASE WHEN excluded.birthday<>'' THEN excluded.birthday ELSE contacts.birthday END",
            )?;
            for x in list {
                st.execute(params![x.id, x.name, x.phone, x.avatar, x.is_friend as i64, x.birthday])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn upsert_conversations(&self, list: &[RemoteConversation]) -> Result<()> {
        let mut c = self.conn.lock();
        let tx = c.savepoint()?;
        {
            let mut st = tx.prepare(
                "INSERT INTO conversations(id,kind,title,title_norm,avatar,peer,members) VALUES(?1,?2,?3,?4,?5,?6,?7)
                 ON CONFLICT(id) DO UPDATE SET title=excluded.title, title_norm=excluded.title_norm, avatar=excluded.avatar, members=excluded.members",
            )?;
            let mut link = tx.prepare("UPDATE contacts SET conv_id=?1 WHERE id=?2")?;
            for x in list {
                st.execute(params![x.id, x.kind, x.title, fold(&x.title), x.avatar, x.peer, serde_json::to_string(&x.members)?])?;
                if let Some(p) = &x.peer {
                    link.execute(params![x.id, p])?;
                }
            }
            drop(link);
            drop(st);
            tx.execute(
                "UPDATE conversations SET muted=COALESCE((SELECT until FROM conv_mutes WHERE conv_id=conversations.id), muted)",
                [],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn ensure_conversation(&self, id: &str, title: &str, kind_: i64) -> Result<()> {
        let c = self.conn.lock();
        c.execute(
            "INSERT OR IGNORE INTO conversations(id,kind,title,title_norm) VALUES(?1,?2,?3,?4)",
            params![id, kind_, title, fold(title)],
        )?;
        // A mute synced from Zalo before this chat existed locally applies now.
        c.execute(
            "UPDATE conversations SET muted=COALESCE((SELECT until FROM conv_mutes WHERE conv_id=?1), muted) WHERE id=?1",
            params![id],
        )?;
        Ok(())
    }

    fn conv_json(r: &rusqlite::Row) -> rusqlite::Result<Value> {
        let muted_until = r.get::<_, i64>(8)?;
        let muted = muted_until == 1 || muted_until > crate::util::now_ms();
        Ok(json!({
            "id": r.get::<_, String>(0)?,
            "kind": r.get::<_, i64>(1)?,
            "title": r.get::<_, String>(2)?,
            "avatar": r.get::<_, String>(3)?,
            "lastTs": r.get::<_, i64>(4)?,
            "lastPreview": r.get::<_, String>(5)?,
            "unread": r.get::<_, i64>(6)?,
            "pinned": r.get::<_, i64>(7)? != 0,
            "muted": muted,
            "mutedUntil": muted_until,
            "hidden": r.get::<_, i64>(9)? != 0,
            "folder": r.get::<_, i64>(10)?,
        }))
    }

    const CONV_COLS: &'static str = "id,kind,title,CASE WHEN avatar<>'' THEN avatar ELSE COALESCE((SELECT ct.avatar FROM contacts ct WHERE ct.id=substr(conversations.id,3)),'') END,last_ts,last_preview,unread,pinned,muted,hidden,
        CASE WHEN folder<>0 THEN folder WHEN kind=1 OR EXISTS(SELECT 1 FROM contacts ct WHERE ct.id=substr(conversations.id,3) AND ct.is_friend=1) THEN 1 ELSE 2 END";

    /// Conversations, newest first, paged. Groups show even before they have messages.
    pub fn list_conversations_page(&self, hidden_only: bool, offset: i64, limit: i64) -> Result<Vec<Value>> {
        self.list_conversations_filtered(hidden_only, "all", "", offset, limit)
    }

    /// `filter`: all | messages (any chat with messages, newest first) | groups | direct
    pub fn list_conversations_filtered(&self, hidden_only: bool, filter: &str, q: &str, offset: i64, limit: i64) -> Result<Vec<Value>> {
        let c = self.conn.lock();
        let cond: String = match filter {
            // Like Zalo: every chat with messages plus every group (groups sit below by recency).
            "messages" => "last_ts>0".into(),
            "groups" => "kind=1".into(),
            "direct" => "kind=0 AND last_ts>0".into(),
            "priority" => "last_ts>0 AND (folder=1 OR (folder=0 AND (kind=1 OR EXISTS(SELECT 1 FROM contacts ct WHERE ct.id=substr(conversations.id,3) AND ct.is_friend=1))))".into(),
            "other" => "last_ts>0 AND (folder=2 OR (folder=0 AND kind=0 AND NOT EXISTS(SELECT 1 FROM contacts ct WHERE ct.id=substr(conversations.id,3) AND ct.is_friend=1)))".into(),
            f if f.starts_with("folder:") => {
                // Custom tab (folder >= 3): exact assignment only.
                match f[7..].parse::<i64>() {
                    Ok(n) if n >= 3 => format!("last_ts>0 AND folder={n}"),
                    _ => "1=0".into(),
                }
            }
            _ => "(last_ts>0 OR kind=1)".into(),
        };
        let qn = crate::text::normalize::fold(q.trim());
        let qcond = if qn.is_empty() { String::new() } else { format!(" AND title_norm LIKE '%{}%'", qn.replace('\'', "''").replace('%', "")) };
        let order = if filter == "groups" { "last_ts DESC, title COLLATE NOCASE" } else { "pinned DESC, last_ts DESC, title COLLATE NOCASE" };
        let sql = format!(
            "SELECT {} FROM conversations WHERE is_deleted=0 AND hidden=?1 AND {}{} ORDER BY {} LIMIT ?2 OFFSET ?3",
            Self::CONV_COLS, cond, qcond, order
        );
        let mut st = c.prepare_cached(&sql)?;
        let rows = st.query_map(params![hidden_only as i64, limit.clamp(1, 500), offset.max(0)], Self::conv_json)?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Unread chats (not hidden, not deleted), newest first — for the cross-account inbox.
    pub fn unread_conversations(&self, limit: i64) -> Result<Vec<Value>> {
        let c = self.conn.lock();
        let sql = format!("SELECT {} FROM conversations WHERE is_deleted=0 AND hidden=0 AND unread>0 ORDER BY last_ts DESC LIMIT ?1", Self::CONV_COLS);
        let mut st = c.prepare_cached(&sql)?;
        let rows = st.query_map(params![limit.clamp(1, 500)], Self::conv_json)?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Chats whose newest real message came from the other side and has waited between
    /// `older_than` and `newer_than` (ms timestamps) — "chưa trả lời".
    pub fn unanswered(&self, newer_than: i64, older_than: i64, groups: bool, limit: i64) -> Result<Vec<Value>> {
        let c = self.conn.lock();
        let kind_cond = if groups { "" } else { " AND kind=0" };
        let sql = format!(
            "SELECT {}, (SELECT m.sender_name||char(31)||m.ts FROM messages m WHERE m.conv_id=conversations.id AND m.is_deleted=0 AND m.kind<>6 ORDER BY m.ts DESC, m.rowid DESC LIMIT 1),
                    (SELECT m.mine FROM messages m WHERE m.conv_id=conversations.id AND m.is_deleted=0 AND m.kind<>6 ORDER BY m.ts DESC, m.rowid DESC LIMIT 1)
             FROM conversations WHERE is_deleted=0 AND hidden=0{} AND last_ts>=?1 ORDER BY last_ts DESC LIMIT 2000",
            Self::CONV_COLS, kind_cond
        );
        let mut st = c.prepare_cached(&sql)?;
        let mut out = Vec::new();
        let rows = st.query_map(params![newer_than], |r| {
            let mut v = Self::conv_json(r)?;
            let last: Option<String> = r.get(11)?;
            let mine: Option<i64> = r.get(12)?;
            if let Some(l) = last {
                let mut it = l.split('\u{1f}');
                v["lastSender"] = json!(it.next().unwrap_or(""));
                v["lastInTs"] = json!(it.next().and_then(|x| x.parse::<i64>().ok()).unwrap_or(0));
            }
            v["lastMine"] = json!(mine.unwrap_or(1) != 0);
            Ok(v)
        })?;
        for v in rows.flatten() {
            let ts = v["lastInTs"].as_i64().unwrap_or(0);
            if !v["lastMine"].as_bool().unwrap_or(true) && ts > 0 && ts <= older_than && ts >= newer_than {
                out.push(v);
                if out.len() as i64 >= limit {
                    break;
                }
            }
        }
        Ok(out)
    }

    /// Last `n` messages of a conversation, oldest first, as (mine, sender, text) — AI context.
    pub fn recent_for_ai(&self, conv: &str, n: i64) -> Vec<(bool, String, String)> {
        let c = self.conn.lock();
        let mut out: Vec<(bool, String, String)> = c
            .prepare_cached("SELECT mine, sender_name, kind, body FROM messages WHERE conv_id=?1 AND is_deleted=0 AND recalled=0 ORDER BY ts DESC, rowid DESC LIMIT ?2")
            .and_then(|mut st| {
                let v = st
                    .query_map(params![conv, n], |r| {
                        let kind_: i64 = r.get(2)?;
                        let body: String = r.get(3)?;
                        let text = match kind_ {
                            0 => body,
                            1 => "[Hình ảnh]".into(),
                            2 => "[Tệp]".into(),
                            3 => "[Tin nhắn thoại]".into(),
                            4 => "[Sticker]".into(),
                            7 => "[Video]".into(),
                            _ => body,
                        };
                        Ok((r.get::<_, i64>(0)? != 0, r.get::<_, String>(1)?, text))
                    })?
                    .filter_map(|r| r.ok())
                    .collect::<Vec<_>>();
                Ok(v)
            })
            .unwrap_or_default();
        out.reverse();
        out
    }

    pub fn list_conversations(&self, hidden_only: bool) -> Result<Vec<Value>> {
        self.list_conversations_page(hidden_only, 0, 500)
    }

    pub fn conversation_count(&self) -> i64 {
        self.conn
            .lock()
            .query_row("SELECT COUNT(*) FROM conversations WHERE is_deleted=0 AND (last_ts>0 OR kind=1)", [], |r| r.get(0))
            .unwrap_or(0)
    }

    pub fn message_count(&self, conv: &str) -> i64 {
        self.conn.lock().query_row("SELECT COUNT(*) FROM messages WHERE conv_id=?1 AND is_deleted=0", [conv], |r| r.get(0)).unwrap_or(0)
    }

    /// Oldest server message id of a conversation (cursor for loading older history).
    pub fn oldest_server_id(&self, conv: &str) -> Option<String> {
        self.conn
            .lock()
            .query_row("SELECT server_id FROM messages WHERE conv_id=?1 AND server_id IS NOT NULL ORDER BY ts ASC LIMIT 1", [conv], |r| r.get(0))
            .optional()
            .ok()
            .flatten()
    }

    pub fn conversation(&self, id: &str) -> Result<Option<Value>> {
        let c = self.conn.lock();
        let sql = format!("SELECT {} FROM conversations WHERE id=?1", Self::CONV_COLS);
        Ok(c.query_row(&sql, [id], Self::conv_json).optional()?)
    }

    pub fn conv_flag(&self, conv: &str, field: &str, on: bool) -> Result<()> {
        let col = match field {
            "pinned" | "muted" | "hidden" => field,
            _ => return Ok(()),
        };
        self.conn.lock().execute(&format!("UPDATE conversations SET {}=?1 WHERE id=?2", col), params![on as i64, conv])?;
        Ok(())
    }

    /// 0 = notifications on, 1 = muted until turned on, otherwise muted until `until` (ms).
    pub fn set_muted(&self, conv: &str, until: i64) -> Result<()> {
        let c = self.conn.lock();
        if until == 0 {
            c.execute("DELETE FROM conv_mutes WHERE conv_id=?1", params![conv])?;
        } else {
            c.execute(
                "INSERT INTO conv_mutes(conv_id,until) VALUES(?1,?2) ON CONFLICT(conv_id) DO UPDATE SET until=excluded.until",
                params![conv, until],
            )?;
        }
        c.execute("UPDATE conversations SET muted=?1 WHERE id=?2", params![until, conv])?;
        Ok(())
    }

    pub fn set_folder(&self, conv: &str, folder: i64) -> Result<()> {
        self.conn.lock().execute("UPDATE conversations SET folder=?1 WHERE id=?2", params![folder.clamp(0, 99), conv])?;
        Ok(())
    }

    pub fn mark_unread(&self, conv: &str) -> Result<()> {
        self.conn.lock().execute("UPDATE conversations SET unread=MAX(unread,1) WHERE id=?1", [conv])?;
        Ok(())
    }

    /// Apply Zalo's own mute list (conv id -> until ms, 1 = forever); others are turned on.
    /// The list itself is stored (conv_mutes) so chats without a local row yet keep
    /// their mute when the first message creates the row.
    pub fn apply_mutes(&self, list: &[(String, i64)]) -> Result<()> {
        let mut c = self.conn.lock();
        let tx = c.savepoint()?;
        tx.execute("DELETE FROM conv_mutes", [])?;
        for (id, until) in list {
            tx.execute(
                "INSERT INTO conv_mutes(conv_id,until) VALUES(?1,?2) ON CONFLICT(conv_id) DO UPDATE SET until=excluded.until",
                params![id, until],
            )?;
        }
        tx.execute(
            "UPDATE conversations SET muted=COALESCE((SELECT until FROM conv_mutes WHERE conv_id=conversations.id), 0)",
            [],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Unread count of one custom tab (folder >= 3), muted chats excluded.
    pub fn folder_unread_one(&self, folder: i64) -> i64 {
        self.conn
            .lock()
            .query_row(
                &format!("SELECT COALESCE(SUM(unread),0) FROM conversations WHERE is_deleted=0 AND hidden=0 AND NOT {} AND folder=?1", MUTED_NOW),
                params![folder],
                |r| r.get(0),
            )
            .unwrap_or(0)
    }

    /// Move every chat of a deleted custom tab back to automatic (Ưu tiên/Khác).
    pub fn clear_folder(&self, folder: i64) -> Result<()> {
        self.conn.lock().execute("UPDATE conversations SET folder=0 WHERE folder=?1", params![folder])?;
        Ok(())
    }

    /// Apply Zalo's pinned conversation list.
    pub fn apply_pinned(&self, ids: &[String]) -> Result<()> {
        let mut c = self.conn.lock();
        let tx = c.savepoint()?;
        tx.execute("UPDATE conversations SET pinned=0 WHERE pinned<>0", [])?;
        for id in ids {
            tx.execute("UPDATE conversations SET pinned=1 WHERE id=?1", [id])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Unread totals of the Ưu tiên / Khác tabs (muted chats not counted).
    pub fn folder_unread(&self) -> (i64, i64) {
        let c = self.conn.lock();
        let q = |cond: &str| -> i64 {
            c.query_row(&format!("SELECT COALESCE(SUM(unread),0) FROM conversations WHERE is_deleted=0 AND hidden=0 AND NOT {} AND {}", MUTED_NOW, cond), [], |r| r.get(0))
                .unwrap_or(0)
        };
        (
            q(&format!("(folder=1 OR (folder=0 AND (kind=1 OR {})))", IS_FRIEND_CONV)),
            q(&format!("(folder=2 OR (folder=0 AND kind=0 AND NOT {}))", IS_FRIEND_CONV)),
        )
    }

    pub fn is_conv_flag(&self, conv: &str, field: &str) -> bool {
        let col = match field {
            "pinned" | "muted" | "hidden" => field,
            _ => return false,
        };
        let c = self.conn.lock();
        if col == "muted" {
            // The synced server list wins even before the conversation row exists.
            if let Ok(Some(until)) = c
                .query_row("SELECT until FROM conv_mutes WHERE conv_id=?1", [conv], |r| r.get::<_, i64>(0))
                .optional()
            {
                return until == 1 || until > crate::util::now_ms();
            }
        }
        c.query_row(&format!("SELECT {} FROM conversations WHERE id=?1", col), [conv], |r| r.get::<_, i64>(0))
            .map(|v| if col == "muted" { v == 1 || v > crate::util::now_ms() } else { v != 0 })
            .unwrap_or(false)
    }

    pub fn unread_total(&self) -> i64 {
        self.conn
            .lock()
            .query_row(&format!("SELECT COALESCE(SUM(unread),0) FROM conversations WHERE hidden=0 AND NOT {} AND is_deleted=0", MUTED_NOW), [], |r| r.get(0))
            .unwrap_or(0)
    }

    /// Reset unread; returns the latest incoming message id (to send a "seen" receipt).
    pub fn mark_read(&self, conv: &str) -> Result<Option<String>> {
        let c = self.conn.lock();
        c.execute("UPDATE conversations SET unread=0 WHERE id=?1", [conv])?;
        Ok(c.query_row(
            "SELECT id FROM messages WHERE conv_id=?1 AND mine=0 ORDER BY ts DESC, rowid DESC LIMIT 1",
            [conv],
            |r| r.get(0),
        )
        .optional()?)
    }

    // ---------- messages ----------

    /// Groups many single-statement writes into one transaction (bulk history import).
    pub fn begin_bulk(&self) {
        let c = self.conn.lock();
        if c.is_autocommit() {
            let _ = c.execute_batch("BEGIN");
        }
    }

    pub fn end_bulk(&self) {
        let c = self.conn.lock();
        if !c.is_autocommit() {
            let _ = c.execute_batch("COMMIT");
        }
    }

    /// Insert a message. Returns false if it already existed (idempotent sync).
    pub fn insert_message(&self, m: &NewMessage, bump_unread: bool) -> Result<bool> {
        let c = self.conn.lock();
        let n = c.execute(
            "INSERT OR IGNORE INTO messages(id,server_id,conv_id,sender_id,sender_name,ts,kind,body,fmt,reply_to,fwd_from,attach,poll_id,status,mine,meta)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16)",
            params![
                m.id,
                m.server_id,
                m.conv_id,
                m.sender_id,
                m.sender_name,
                m.ts,
                m.kind,
                m.body,
                if m.fmt.is_null() { None } else { Some(m.fmt.to_string()) },
                m.reply_to,
                m.fwd_from,
                if m.attach.is_null() { None } else { Some(m.attach.to_string()) },
                m.poll_id,
                m.status,
                m.mine as i64,
                if m.meta.is_null() { None } else { Some(m.meta.to_string()) }
            ],
        )?;
        if n == 0 {
            // Repair rows stored by older parsers: placeholder text or media without a usable URL.
            let new_ok = !m.body.starts_with("[Tin nhắn chưa hỗ trợ") && !m.attach.to_string().contains("\"url\":\"\"");
            if new_ok {
                let _ = c.execute(
                    "UPDATE messages SET body=?2, kind=?3, attach=?4 WHERE id=?1 AND is_deleted=0 AND
                       (body LIKE '[Tin nhắn chưa hỗ trợ%' OR (kind IN (1,2,3,7) AND (attach IS NULL OR attach LIKE '%\"url\":\"\"%')))",
                    params![m.id, m.body, m.kind, if m.attach.is_null() { None } else { Some(m.attach.to_string()) }],
                );
            }
            return Ok(false);
        }
        let rowid = c.last_insert_rowid();
        let mut norm = fold(&m.body);
        if let Some(name) = m.attach.get("name").and_then(|v| v.as_str()) {
            norm.push(' ');
            norm.push_str(&fold(name));
        }
        if !norm.trim().is_empty() {
            c.execute("INSERT INTO msg_fts(rowid,norm) VALUES(?1,?2)", params![rowid, norm])?;
        }
        let kind_: i64 = c.query_row("SELECT kind FROM conversations WHERE id=?1", [&m.conv_id], |r| r.get(0)).unwrap_or(0);
        let mut pv = preview(m.kind, &m.body, &m.attach);
        if m.mine {
            pv = format!("Bạn: {}", pv);
        } else if kind_ == 1 {
            let short = m.sender_name.split_whitespace().last().unwrap_or("").to_string();
            pv = format!("{}: {}", short, pv);
        }
        c.execute(
            "UPDATE conversations SET last_ts=?2, last_preview=?3, unread=unread+?4, is_deleted=0 WHERE id=?1 AND last_ts<=?2",
            params![m.conv_id, m.ts, pv, (bump_unread && !m.mine) as i64],
        )?;
        Ok(true)
    }

    pub fn resolve_id(&self, id_or_server: &str) -> Option<String> {
        self.conn
            .lock()
            .query_row("SELECT id FROM messages WHERE id=?1 OR server_id=?1 LIMIT 1", [id_or_server], |r| r.get(0))
            .optional()
            .ok()
            .flatten()
    }

    pub fn server_id(&self, id: &str) -> Option<String> {
        self.conn
            .lock()
            .query_row("SELECT COALESCE(server_id,id) FROM messages WHERE id=?1", [id], |r| r.get(0))
            .optional()
            .ok()
            .flatten()
    }

    pub fn set_server_id(&self, id: &str, server_id: &str) -> Result<()> {
        self.conn.lock().execute("UPDATE messages SET server_id=?2, status=MAX(status,1) WHERE id=?1", params![id, server_id])?;
        Ok(())
    }

    pub fn set_status(&self, id: &str, status: i64) -> Result<()> {
        self.conn.lock().execute("UPDATE messages SET status=MAX(status,?2) WHERE id=?1", params![id, status])?;
        Ok(())
    }

    pub fn force_status(&self, id: &str, status: i64) -> Result<()> {
        self.conn.lock().execute("UPDATE messages SET status=?2 WHERE id=?1", params![id, status])?;
        Ok(())
    }

    pub fn set_failed(&self, id: &str) -> Result<()> {
        self.conn.lock().execute("UPDATE messages SET status=-1 WHERE id=?1 AND status<=0", params![id])?;
        Ok(())
    }

    pub fn set_attach(&self, id: &str, attach: &Value) -> Result<()> {
        self.conn.lock().execute("UPDATE messages SET attach=?2 WHERE id=?1", params![id, attach.to_string()])?;
        Ok(())
    }

    pub fn conv_of(&self, id: &str) -> Option<String> {
        self.conn.lock().query_row("SELECT conv_id FROM messages WHERE id=?1", [id], |r| r.get(0)).optional().ok().flatten()
    }

    /// Remember a recall (content snapshot taken before the message is marked).
    pub fn log_recall(&self, conv: &str, id: Option<&str>, remote_id: &str) -> Result<()> {
        let c = self.conn.lock();
        let row: Option<(String, String, i64, String, String, i64)> = match id {
            Some(id) => c
                .query_row("SELECT sender_id, sender_name, kind, body, COALESCE(attach,''), ts FROM messages WHERE id=?1", [id], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))
                })
                .optional()?,
            None => None,
        };
        let mine: i64 = id.and_then(|id| c.query_row("SELECT mine FROM messages WHERE id=?1", [id], |r| r.get(0)).optional().ok().flatten()).unwrap_or(0);
        let (sid, sname, pv, ts) = match row {
            Some((sid, sn, k, body, at, ts)) => {
                let at: Value = serde_json::from_str(&at).unwrap_or(Value::Null);
                (sid, sn, preview(k, &body, &at), ts)
            }
            None => (String::new(), String::new(), "(tin chưa có bản lưu trên máy)".to_string(), 0),
        };
        c.execute(
            "INSERT OR IGNORE INTO recall_log(conv,msg_id,sender_id,sender_name,preview,msg_ts,recalled_at,mine) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
            params![conv, id.unwrap_or(remote_id), sid, sname, pv, ts, crate::util::now_ms(), mine],
        )?;
        Ok(())
    }

    pub fn recall_log(&self, q: &str, offset: i64, limit: i64) -> Result<Vec<Value>> {
        let c = self.conn.lock();
        let qn = format!("%{}%", q.trim());
        let mut st = c.prepare(
            "SELECT r.id, r.conv, r.msg_id, r.sender_id, r.sender_name, r.preview, r.msg_ts, r.recalled_at, r.mine, COALESCE(cv.title,'')
             FROM recall_log r LEFT JOIN conversations cv ON cv.id=r.conv
             WHERE ?1='%%' OR r.sender_name LIKE ?1 OR cv.title LIKE ?1 OR r.preview LIKE ?1
             ORDER BY r.recalled_at DESC LIMIT ?2 OFFSET ?3",
        )?;
        let rows = st
            .query_map(params![qn, limit.clamp(1, 500), offset.max(0)], |r| {
                Ok(json!({"id": r.get::<_, i64>(0)?, "conv": r.get::<_, String>(1)?, "msgId": r.get::<_, String>(2)?, "senderId": r.get::<_, String>(3)?,
                    "sender": r.get::<_, String>(4)?, "preview": r.get::<_, String>(5)?, "msgTs": r.get::<_, i64>(6)?, "recalledAt": r.get::<_, i64>(7)?,
                    "mine": r.get::<_, i64>(8)? != 0, "title": r.get::<_, String>(9)?}))
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Mark a message recalled. When `keep` is true the original content stays
    /// readable locally (privacy feature); otherwise it is wiped.
    pub fn recall(&self, id: &str, keep: bool) -> Result<()> {
        let c = self.conn.lock();
        if keep {
            c.execute("UPDATE messages SET recalled=2 WHERE id=?1", [id])?;
        } else {
            let rowid: Option<i64> = c.query_row("SELECT rowid FROM messages WHERE id=?1", [id], |r| r.get(0)).optional()?;
            c.execute("UPDATE messages SET recalled=1, body='', fmt=NULL, attach=NULL WHERE id=?1", [id])?;
            if let Some(r) = rowid {
                let _ = c.execute("DELETE FROM msg_fts WHERE rowid=?1", [r]);
            }
        }
        Ok(())
    }

    pub fn set_conv_title(&self, conv: &str, title: &str) -> Result<()> {
        self.conn.lock().execute("UPDATE conversations SET title=?2, title_norm=?3 WHERE id=?1", params![conv, title, fold(title)])?;
        Ok(())
    }

    /// Soft delete (local only).
    pub fn delete_local(&self, id: &str) -> Result<()> {
        let c = self.conn.lock();
        c.execute("UPDATE messages SET is_deleted=1 WHERE id=?1", [id])?;
        // The conversation list must not keep showing a deleted message as its preview.
        let conv: Option<String> = c.query_row("SELECT conv_id FROM messages WHERE id=?1", [id], |r| r.get(0)).optional()?;
        if let Some(conv) = conv {
            let last: Option<(i64, String, Option<String>, i64, i64)> = c
                .query_row(
                    "SELECT kind, body, attach, mine, ts FROM messages WHERE conv_id=?1 AND is_deleted=0 ORDER BY ts DESC, rowid DESC LIMIT 1",
                    [&conv],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
                )
                .optional()?;
            let pv = match &last {
                Some((k, b, a, mine, _)) => {
                    let att: Value = a.as_deref().and_then(|x| serde_json::from_str(x).ok()).unwrap_or(Value::Null);
                    let p = preview(*k, b, &att);
                    if *mine != 0 { format!("Bạn: {p}") } else { p }
                }
                None => String::new(),
            };
            c.execute("UPDATE conversations SET last_preview=?2 WHERE id=?1", params![conv, pv])?;
        }
        Ok(())
    }

    /// "No trace" delete: also drop this device's saved copy of the recalled message.
    pub fn scrub_recall_copy(&self, id: &str) {
        let c = self.conn.lock();
        let sid: Option<String> = c.query_row("SELECT server_id FROM messages WHERE id=?1", [id], |r| r.get(0)).optional().ok().flatten().flatten();
        let _ = c.execute("DELETE FROM recall_log WHERE msg_id=?1 OR msg_id=?2", params![id, sid.unwrap_or_default()]);
    }

    pub fn react(&self, msg_id: &str, user: &str, emoji: Option<&str>) -> Result<()> {
        self.react_count(msg_id, user, emoji, "")
    }

    /// One reaction tap. Counts accumulate per (message, user, emoji) like
    /// Zalo (442 from one person across types); action_id dedupes replays.
    pub fn react_count(&self, msg_id: &str, user: &str, emoji: Option<&str>, action_id: &str) -> Result<()> {
        let c = self.conn.lock();
        let _ = c.execute("CREATE TABLE IF NOT EXISTS reaction_events(action_id TEXT PRIMARY KEY)", []);
        if !action_id.is_empty() {
            let n = c.execute("INSERT OR IGNORE INTO reaction_events(action_id) VALUES(?1)", params![action_id])?;
            if n == 0 { return Ok(()); }
        }
        // Migrate legacy table (PK msg+user) if present.
        let legacy: i64 = c.query_row("SELECT COUNT(*) FROM pragma_table_info('reactions') WHERE name='count'", [], |r| r.get(0)).unwrap_or(0);
        if legacy == 0 {
            let _ = c.execute_batch("ALTER TABLE reactions RENAME TO reactions_old; CREATE TABLE reactions(msg_id TEXT NOT NULL, user_id TEXT NOT NULL, emoji TEXT NOT NULL, count INTEGER NOT NULL DEFAULT 1, PRIMARY KEY(msg_id,user_id,emoji)); INSERT OR IGNORE INTO reactions SELECT msg_id,user_id,emoji,1 FROM reactions_old; DROP TABLE reactions_old;");
        }
        match emoji {
            Some(e) => {
                let e = if e == "🥲" { "😂" } else { e };
                c.execute(
                    "INSERT INTO reactions(msg_id,user_id,emoji,count) VALUES(?1,?2,?3,1) ON CONFLICT(msg_id,user_id,emoji) DO UPDATE SET count=count+1",
                    params![msg_id, user, e],
                )?;
            }
            None => { c.execute("DELETE FROM reactions WHERE msg_id=?1 AND user_id=?2", params![msg_id, user])?; }
        };
        Ok(())
    }

    /// Optimistic local row without counting (server echo counts it).
    pub fn react_pending(&self, msg_id: &str, emoji: &str) {
        let c = self.conn.lock();
        let _ = c.execute("INSERT OR IGNORE INTO reactions(msg_id,user_id,emoji,count) VALUES(?1,'me',?2,0)", params![msg_id, emoji]);
    }

    /// Who reacted to a message: [{user, name, avatar, emoji}], me first.
    pub fn reaction_list(&self, msg_id: &str) -> Vec<Value> {
        let c = self.conn.lock();
        let Ok(mut st) = c.prepare(
            "SELECT r.user_id, r.emoji, COALESCE(ct.name,''), COALESCE(ct.avatar,''), r.count FROM reactions r
             LEFT JOIN contacts ct ON ct.id = r.user_id WHERE r.msg_id = ?1 ORDER BY (r.user_id='me') DESC, r.emoji",
        ) else { return vec![] };
        st.query_map([msg_id], |r| {
            let user: String = r.get(0)?;
            let name: String = r.get(2)?;
            Ok(json!({"user": user, "emoji": r.get::<_, String>(1)?, "name": if user == "me" { "Bạn".to_string() } else if name.is_empty() { user.clone() } else { name },
                      "avatar": r.get::<_, String>(3)?, "count": r.get::<_, i64>(4).unwrap_or(1)}))
        })
        .map(|rows| rows.flatten().collect())
        .unwrap_or_default()
    }

    /// Display name a user had in the conversation of `msg_id` (from their own messages).
    pub fn sender_name_in(&self, msg_id: &str, user: &str) -> Option<String> {
        self.conn
            .lock()
            .query_row(
                "SELECT m2.sender_name FROM messages m1 JOIN messages m2 ON m2.conv_id=m1.conv_id
                 WHERE m1.id=?1 AND m2.sender_id=?2 AND m2.sender_name<>'' ORDER BY m2.ts DESC LIMIT 1",
                params![msg_id, user],
                |r| r.get(0),
            )
            .optional()
            .ok()
            .flatten()
    }

    pub fn my_reaction(&self, msg_id: &str) -> Option<String> {
        self.conn
            .lock()
            .query_row("SELECT emoji FROM reactions WHERE msg_id=?1 AND user_id='me'", [msg_id], |r| r.get(0))
            .optional()
            .ok()
            .flatten()
    }

    pub fn pin(&self, conv: &str, msg: &str, pinned: bool) -> Result<()> {
        let c = self.conn.lock();
        if pinned {
            c.execute("INSERT OR REPLACE INTO pins(conv_id,msg_id,ts) VALUES(?1,?2,?3)", params![conv, msg, crate::util::now_ms()])?;
        } else {
            c.execute("DELETE FROM pins WHERE conv_id=?1 AND msg_id=?2", params![conv, msg])?;
        }
        Ok(())
    }

    pub fn pins(&self, conv: &str) -> Result<Vec<Value>> {
        let ids: Vec<String> = {
            let c = self.conn.lock();
            let mut st = c.prepare_cached("SELECT msg_id FROM pins WHERE conv_id=?1 ORDER BY ts DESC LIMIT 20")?;
            let v = st.query_map([conv], |r| r.get(0))?.collect::<Result<Vec<_>, _>>()?;
            v
        };
        Ok(ids.iter().filter_map(|id| self.message(id).ok().flatten()).collect())
    }

    pub fn poll_create(&self, conv: &str, p: &PollDef) -> Result<()> {
        self.conn.lock().execute(
            "INSERT OR IGNORE INTO polls(id,conv_id,question,options,multi) VALUES(?1,?2,?3,?4,?5)",
            params![p.id, conv, p.question, serde_json::to_string(&p.options)?, p.multi as i64],
        )?;
        Ok(())
    }

    pub fn poll_vote(&self, poll: &str, user: &str, options: &[i64]) -> Result<()> {
        let mut c = self.conn.lock();
        let tx = c.savepoint()?;
        tx.execute("DELETE FROM poll_votes WHERE poll_id=?1 AND user_id=?2", params![poll, user])?;
        for o in options {
            tx.execute("INSERT OR IGNORE INTO poll_votes(poll_id,opt,user_id) VALUES(?1,?2,?3)", params![poll, o, user])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn poll_message_id(&self, poll: &str) -> Option<String> {
        self.conn.lock().query_row("SELECT id FROM messages WHERE poll_id=?1", [poll], |r| r.get(0)).optional().ok().flatten()
    }

    fn poll_json(c: &Connection, poll: &str) -> Option<Value> {
        let (q, opts, multi): (String, String, i64) = c
            .query_row("SELECT question,options,multi FROM polls WHERE id=?1", [poll], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .ok()?;
        let options: Vec<String> = serde_json::from_str(&opts).unwrap_or_default();
        let mut st = c.prepare_cached("SELECT opt, COUNT(*), SUM(user_id='me') FROM poll_votes WHERE poll_id=?1 GROUP BY opt").ok()?;
        let mut counts = vec![(0i64, false); options.len()];
        let rows = st.query_map([poll], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))).ok()?;
        for row in rows.flatten() {
            if let Some(slot) = counts.get_mut(row.0 as usize) {
                *slot = (row.1, row.2 > 0);
            }
        }
        let voters: i64 = c.query_row("SELECT COUNT(DISTINCT user_id) FROM poll_votes WHERE poll_id=?1", [poll], |r| r.get(0)).unwrap_or(0);
        Some(json!({
            "id": poll, "question": q, "multi": multi != 0, "voters": voters,
            "options": options.iter().zip(counts.iter()).map(|(t, (n, mine))| json!({"text": t, "votes": n, "mine": mine})).collect::<Vec<_>>()
        }))
    }

    const MSG_COLS: &'static str =
        "rowid,id,conv_id,sender_id,sender_name,ts,kind,body,fmt,reply_to,fwd_from,attach,poll_id,status,recalled,mine";

    fn msg_from_row(c: &Connection, r: &rusqlite::Row) -> rusqlite::Result<Value> {
        let id: String = r.get(1)?;
        let reply_to: Option<String> = r.get(9)?;
        let poll_id: Option<String> = r.get(12)?;
        let reply = reply_to.as_ref().and_then(|rid| {
            c.query_row(
                "SELECT id,sender_name,kind,body,attach,recalled FROM messages WHERE id=?1 OR server_id=?1 LIMIT 1",
                [rid],
                |q| {
                    let recalled: i64 = q.get(5)?;
                    let attach = json_or_null(q.get(4)?);
                    let pv = if recalled == 1 { "Tin nhắn đã bị thu hồi".to_string() } else { preview(q.get(2)?, &q.get::<_, String>(3)?, &attach) };
                    Ok(json!({"id": q.get::<_, String>(0)?, "senderName": q.get::<_, String>(1)?, "preview": pv}))
                },
            )
            .ok()
        });
        let mut reactions = Vec::new();
        if let Ok(mut st) = c.prepare_cached("SELECT emoji, SUM(COALESCE(count,1)) FROM reactions WHERE msg_id=?1 GROUP BY emoji ORDER BY 2 DESC") {
            if let Ok(rows) = st.query_map([&id], |q| Ok(json!({"e": q.get::<_, String>(0)?, "n": q.get::<_, i64>(1)?}))) {
                reactions.extend(rows.flatten());
            }
        }
        let my_reaction: Option<String> =
            c.query_row("SELECT emoji FROM reactions WHERE msg_id=?1 AND user_id='me'", [&id], |q| q.get(0)).optional().ok().flatten();
        let pinned = c.query_row("SELECT 1 FROM pins WHERE msg_id=?1", [&id], |_| Ok(())).optional().ok().flatten().is_some();
        let sender_id: String = r.get(3)?;
        let sender_avatar: String = c
            .query_row("SELECT avatar FROM contacts WHERE id=?1", [&sender_id], |q| q.get(0))
            .optional()
            .ok()
            .flatten()
            .unwrap_or_default();
        Ok(json!({
            "senderAvatar": sender_avatar,
            "rowid": r.get::<_, i64>(0)?,
            "id": id,
            "conv": r.get::<_, String>(2)?,
            "sender": r.get::<_, String>(3)?,
            "senderName": r.get::<_, String>(4)?,
            "ts": r.get::<_, i64>(5)?,
            "kind": r.get::<_, i64>(6)?,
            "body": (|b: String| crate::text::e2ee::display(&b).map(String::from).unwrap_or(b))(r.get(7)?),
            "fmt": json_or_null(r.get(8)?),
            "reply": reply,
            "fwd": r.get::<_, Option<String>>(10)?,
            "attach": json_or_null(r.get(11)?),
            "poll": poll_id.as_ref().and_then(|p| Self::poll_json(c, p)),
            "status": r.get::<_, i64>(13)?,
            "recalled": r.get::<_, i64>(14)?,
            "mine": r.get::<_, i64>(15)? != 0,
            "reactions": reactions,
            "myReaction": my_reaction,
            "pinned": pinned,
        }))
    }

    pub fn message(&self, id: &str) -> Result<Option<Value>> {
        let c = self.conn.lock();
        let sql = format!("SELECT {} FROM messages WHERE id=?1 AND is_deleted=0", Self::MSG_COLS);
        Ok(c.query_row(&sql, [id], |r| Self::msg_from_row(&c, r)).optional()?)
    }

    /// Keyset pagination, newest first. Never loads a whole history into RAM.
    /// Recalled messages of one conversation whose content was kept (newest first).
    pub fn recalled_in(&self, conv: &str, limit: i64) -> Result<Vec<Value>> {
        let c = self.conn.lock();
        let sql = format!("SELECT {} FROM messages WHERE conv_id=?1 AND recalled=2 AND is_deleted=0 ORDER BY ts DESC LIMIT ?2", Self::MSG_COLS);
        let mut st = c.prepare_cached(&sql)?;
        let rows = st.query_map(params![conv, limit.clamp(1, 500)], |r| Self::msg_from_row(&c, r))?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Shared media of one conversation ("media" = photos/videos, "file" = files/voice, "link").
    pub fn conv_media(&self, conv: &str, what: &str, before_ts: Option<i64>, limit: i64) -> Result<Vec<Value>> {
        let cond = match what {
            "file" => "kind IN (2,3)",
            "link" => "kind=0 AND (body LIKE '%http://%' OR body LIKE '%https://%' OR body LIKE '%www.%')",
            _ => "kind IN (1,7)",
        };
        let c = self.conn.lock();
        let sql = format!(
            "SELECT {} FROM messages WHERE conv_id=?1 AND is_deleted=0 AND recalled<>1 AND {} AND ts<?2 ORDER BY ts DESC LIMIT ?3",
            Self::MSG_COLS, cond
        );
        let mut st = c.prepare(&sql)?;
        let rows = st
            .query_map(params![conv, before_ts.unwrap_or(i64::MAX), limit.clamp(1, 300)], |r| Self::msg_from_row(&c, r))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Counts for the info panel: (media, files, links).
    pub fn conv_media_counts(&self, conv: &str) -> (i64, i64, i64) {
        self.conn
            .lock()
            .query_row(
                "SELECT SUM(kind IN (1,7)), SUM(kind IN (2,3)),
                        SUM(kind=0 AND (body LIKE '%http://%' OR body LIKE '%https://%' OR body LIKE '%www.%'))
                 FROM messages WHERE conv_id=?1 AND is_deleted=0 AND recalled<>1",
                [conv],
                |r| Ok((r.get::<_, Option<i64>>(0)?.unwrap_or(0), r.get::<_, Option<i64>>(1)?.unwrap_or(0), r.get::<_, Option<i64>>(2)?.unwrap_or(0))),
            )
            .unwrap_or((0, 0, 0))
    }

    /// Group members with the best name/avatar we know locally.
    pub fn conv_members(&self, conv: &str) -> Vec<Value> {
        let c = self.conn.lock();
        let raw: String = c.query_row("SELECT COALESCE(members,'[]') FROM conversations WHERE id=?1", [conv], |r| r.get(0)).unwrap_or_default();
        let ids: Vec<String> = serde_json::from_str(&raw).unwrap_or_default();
        ids.iter()
            .map(|id| {
                let ct: Option<(String, String, i64, String, String)> = c
                    .query_row("SELECT name,avatar,is_friend,phone,birthday FROM contacts WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
                    .ok();
                let (phone, bday) = ct.as_ref().map(|x| (x.3.clone(), x.4.clone())).unwrap_or_default();
                let seen: Option<String> = c
                    .query_row("SELECT sender_name FROM messages WHERE sender_id=?1 AND sender_name<>'' ORDER BY ts DESC LIMIT 1", [id], |r| r.get(0))
                    .ok();
                let (name, avatar, friend) = match ct {
                    Some((n, a, f, _, _)) => (n, a, f != 0),
                    None => (seen.unwrap_or_default(), String::new(), false),
                };
                json!({"id": id, "name": if name.is_empty() { format!("Thành viên {}", &id[id.len().saturating_sub(4)..]) } else { name }, "avatar": avatar, "friend": friend, "phone": phone, "birthday": bday})
            })
            .collect()
    }

    /// Hide every message of a conversation on this device (soft delete).
    pub fn clear_history(&self, conv: &str) -> Result<i64> {
        let c = self.conn.lock();
        let n = c.execute("UPDATE messages SET is_deleted=1 WHERE conv_id=?1 AND is_deleted=0", [conv])?;
        c.execute("UPDATE conversations SET last_preview='', unread=0 WHERE id=?1", [conv])?;
        Ok(n as i64)
    }

    /// Phone number of the contact behind a 1-1 conversation (empty when unknown).
    pub fn conv_phone(&self, conv: &str) -> String {
        self.conn
            .lock()
            .query_row("SELECT phone FROM contacts WHERE (conv_id=?1 OR id=?1) AND phone<>'' LIMIT 1", [conv], |r| r.get(0))
            .unwrap_or_default()
    }

    pub fn recalled_count(&self, conv: &str) -> i64 {
        self.conn.lock().query_row("SELECT COUNT(*) FROM messages WHERE conv_id=?1 AND recalled=2 AND is_deleted=0", [conv], |r| r.get(0)).unwrap_or(0)
    }

    pub fn page(&self, conv: &str, before: Option<(i64, i64)>, limit: i64) -> Result<Vec<Value>> {
        let c = self.conn.lock();
        let (bts, brow) = before.unwrap_or((i64::MAX, i64::MAX));
        let sql = format!(
            "SELECT {} FROM messages WHERE conv_id=?1 AND is_deleted=0 AND (ts<?2 OR (ts=?2 AND rowid<?3)) ORDER BY ts DESC, rowid DESC LIMIT ?4",
            Self::MSG_COLS
        );
        let mut st = c.prepare_cached(&sql)?;
        let rows = st.query_map(params![conv, bts, brow, limit.clamp(1, 200)], |r| Self::msg_from_row(&c, r))?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Raw content used for forwarding.
    pub fn raw(&self, id: &str) -> Option<(i64, String, Value, Value, String)> {
        self.conn
            .lock()
            .query_row("SELECT kind,body,fmt,attach,sender_name FROM messages WHERE id=?1", [id], |r| {
                Ok((r.get(0)?, r.get(1)?, json_or_null(r.get(2)?), json_or_null(r.get(3)?), r.get(4)?))
            })
            .optional()
            .ok()
            .flatten()
    }

    // ---------- search ----------

    pub fn search_messages(&self, fts: &str, conv: Option<&str>, limit: i64) -> Result<Vec<Value>> {
        let c = self.conn.lock();
        let sql = format!(
            "SELECT {} FROM messages m WHERE m.rowid IN (SELECT rowid FROM msg_fts WHERE msg_fts MATCH ?1)
             AND m.is_deleted=0 AND (?2 IS NULL OR m.conv_id=?2)
             AND m.conv_id NOT IN (SELECT id FROM conversations WHERE hidden=1)
             ORDER BY m.ts DESC LIMIT ?3",
            Self::MSG_COLS.split(',').map(|x| format!("m.{}", x)).collect::<Vec<_>>().join(",")
        );
        let mut st = c.prepare_cached(&sql)?;
        let rows = st.query_map(params![fts, conv, limit], |r| Self::msg_from_row(&c, r))?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn search_conversations(&self, folded: &str, limit: i64) -> Result<Vec<Value>> {
        let c = self.conn.lock();
        let sql = format!(
            "SELECT {} FROM conversations WHERE is_deleted=0 AND hidden=0 AND title_norm LIKE ?1 ESCAPE '\\' ORDER BY last_ts DESC LIMIT ?2",
            Self::CONV_COLS
        );
        let pattern = format!("%{}%", folded.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
        let mut st = c.prepare_cached(&sql)?;
        let rows = st.query_map(params![pattern, limit], Self::conv_json)?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn conv_title(&self, conv: &str) -> String {
        self.conn.lock().query_row("SELECT title FROM conversations WHERE id=?1", [conv], |r| r.get(0)).unwrap_or_default()
    }

    // ---------- protocol meta ----------

    /// Stored protocol meta of a message; falls back to `{"id": server_id}`.
    pub fn message_meta(&self, id: &str) -> Value {
        self.conn
            .lock()
            .query_row("SELECT meta, COALESCE(server_id,id) FROM messages WHERE id=?1", [id], |r| {
                Ok((r.get::<_, Option<String>>(0)?, r.get::<_, String>(1)?))
            })
            .optional()
            .ok()
            .flatten()
            .map(|(m, sid)| {
                let v = json_or_null(m);
                if v.get("gid").is_some() { v } else { json!({"id": sid}) }
            })
            .unwrap_or(Value::Null)
    }

    /// Find our own local message by the client id used for sending (echo dedupe).
    pub fn find_mine_by_cli(&self, conv: &str, cli: &str) -> Option<String> {
        if cli.is_empty() {
            return None;
        }
        self.conn
            .lock()
            .query_row(
                "SELECT id FROM messages WHERE conv_id=?1 AND mine=1 AND json_extract(meta,'$.cli')=?2 ORDER BY rowid DESC LIMIT 1",
                params![conv, cli],
                |r| r.get(0),
            )
            .optional()
            .ok()
            .flatten()
    }

    pub fn set_sent(&self, id: &str, server_id: &str, meta: &Value) -> Result<()> {
        let c = self.conn.lock();
        c.execute("UPDATE messages SET server_id=?2, status=MAX(status,1) WHERE id=?1", params![id, server_id])?;
        if meta.is_object() {
            c.execute("UPDATE messages SET meta=?2 WHERE id=?1", params![id, meta.to_string()])?;
        }
        Ok(())
    }

    pub fn set_meta(&self, id: &str, meta: &Value) -> Result<()> {
        self.conn.lock().execute("UPDATE messages SET meta=?2 WHERE id=?1", params![id, meta.to_string()])?;
        Ok(())
    }

    // ---------- remote media ----------

    pub fn media_remote(&self, id: &str, conv: &str, kind_: i64, name: &str, mime: &str, size: i64, url: &str, thumb_url: &str) -> Result<()> {
        self.media_remote_alts(id, conv, kind_, name, mime, size, url, thumb_url, &[])
    }
    pub fn media_remote_alts(&self, id: &str, conv: &str, kind_: i64, name: &str, mime: &str, size: i64, url: &str, thumb_url: &str, alts: &[String]) -> Result<()> {
        let alts_json = serde_json::to_string(alts).unwrap_or_else(|_| "[]".into());
        self.conn.lock().execute(
            "INSERT INTO media(id,conv_id,kind,name,mime,size,created,url,thumb_url,cleared,alt_urls) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,1,?10)
             ON CONFLICT(id) DO UPDATE SET url=CASE WHEN excluded.url<>'' THEN excluded.url ELSE media.url END,
               thumb_url=CASE WHEN excluded.thumb_url<>'' THEN excluded.thumb_url ELSE media.thumb_url END,
               alt_urls=CASE WHEN excluded.alt_urls<>'[]' THEN excluded.alt_urls ELSE media.alt_urls END",
            params![id, conv, kind_, name, mime, size, crate::util::now_ms(), url, thumb_url, alts_json],
        )?;
        Ok(())
    }
    pub fn media_alt_urls(&self, id: &str) -> Vec<String> {
        let raw: Option<String> = self.conn.lock().query_row("SELECT COALESCE(alt_urls,'[]') FROM media WHERE id=?1", [id], |r| r.get(0)).optional().ok().flatten();
        raw.and_then(|s| serde_json::from_str::<Vec<String>>(&s).ok()).unwrap_or_default()
    }
    pub fn audit(&self, actor: &str, action: &str, conv: &str, detail: &str, ok: bool) {
        let _ = self.conn.lock().execute("INSERT INTO audit_log(ts,actor,action,conv_id,detail,ok) VALUES(?1,?2,?3,?4,?5,?6)",
            params![crate::util::now_ms(), actor, action, conv, detail.chars().take(300).collect::<String>(), ok as i64]);
    }
    pub fn audit_list(&self, limit: i64) -> Vec<Value> {
        let c = self.conn.lock();
        let mut st = match c.prepare("SELECT ts,actor,action,conv_id,detail,ok FROM audit_log ORDER BY id DESC LIMIT ?1") { Ok(s) => s, Err(_) => return vec![] };
        let rows = st.query_map([limit], |r| Ok(json!({"ts": r.get::<_,i64>(0)?, "actor": r.get::<_,String>(1)?, "action": r.get::<_,String>(2)?,
            "conv": r.get::<_,String>(3)?, "detail": r.get::<_,String>(4)?, "ok": r.get::<_,i64>(5)? != 0})));
        match rows { Ok(it) => it.filter_map(|r| r.ok()).collect(), Err(_) => vec![] }
    }

    /// (url, thumb_url) of a remote media object.
    pub fn media_urls(&self, id: &str) -> Option<(String, String)> {
        self.conn
            .lock()
            .query_row("SELECT COALESCE(url,''), COALESCE(thumb_url,'') FROM media WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()
            .ok()
            .flatten()
            .filter(|(u, _): &(String, String)| !u.is_empty())
    }

    pub fn media_cached(&self, id: &str, size: i64) -> Result<()> {
        self.conn.lock().execute("UPDATE media SET cleared=0, size=MAX(size,?2) WHERE id=?1", params![id, size])?;
        Ok(())
    }

    pub fn media_info(&self, id: &str) -> Option<(String, String)> {
        self.conn.lock().query_row("SELECT name, mime FROM media WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?))).optional().ok().flatten()
    }

    // ---------- contacts ----------

    pub fn contact_name(&self, id: &str) -> Option<String> {
        self.conn.lock().query_row("SELECT name FROM contacts WHERE id=?1", [id], |r| r.get(0)).optional().ok().flatten()
    }

    /// Profile of one user for the profile sheet (sender tap in groups).
    pub fn contact_info(&self, id: &str) -> Value {
        let c = self.conn.lock();
        let row: Option<(String, String, String, i64, String)> = c
            .query_row("SELECT name,phone,avatar,is_friend,birthday FROM contacts WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
            .optional()
            .ok()
            .flatten();
        let name = row.as_ref().map(|r| r.0.clone()).filter(|n| !n.is_empty()).or_else(|| {
            c.query_row("SELECT sender_name FROM messages WHERE sender_id=?1 AND sender_name<>'' ORDER BY ts DESC LIMIT 1", [id], |r| r.get(0)).optional().ok().flatten()
        });
        json!({"id": id, "conv": format!("u_{}", id), "name": name.unwrap_or_default(), "phone": row.as_ref().map(|r| r.1.clone()).unwrap_or_default(),
               "avatar": row.as_ref().map(|r| r.2.clone()).unwrap_or_default(), "birthday": row.as_ref().map(|r| r.4.clone()).unwrap_or_default(),
               "isFriend": row.map(|r| r.3 != 0).unwrap_or(false)})
    }

    pub fn conv_exists(&self, id: &str) -> bool {
        self.conn.lock().query_row("SELECT 1 FROM conversations WHERE id=?1", [id], |_| Ok(())).optional().ok().flatten().is_some()
    }

    /// Run a closure with the raw connection (used by feature modules such as the CRM).
    /// Like `with_conn` for closures returning `anyhow::Result`.
    /// Copy the whole database into a new SQLCipher file keyed with `key_hex` (backup).
    pub fn export_to(&self, path: &Path, key_hex: &str, include_login: bool) -> Result<()> {
        if !crate::util::valid_key_hex(key_hex) {
            return Err(anyhow::anyhow!("invalid key"));
        }
        let c = self.conn.lock();
        let p = path.to_string_lossy().replace('\'', "''");
        c.execute_batch(&format!("ATTACH DATABASE '{p}' AS bk KEY \"x'{key_hex}'\";"))?;
        let r = (|| -> Result<()> {
            c.query_row("SELECT sqlcipher_export('bk')", [], |_| Ok(()))?;
            c.execute_batch(&format!("PRAGMA bk.user_version = {SCHEMA_VERSION};"))?;
            if !include_login {
                c.execute("DELETE FROM bk.kv WHERE k='credentials'", [])?;
            }
            Ok(())
        })();
        let _ = c.execute_batch("DETACH DATABASE bk;");
        r
    }

    /// Read one kv value from a backup database file.
    pub fn read_kv(path: &Path, key_hex: &str, k: &str) -> Option<String> {
        let c = super::open_encrypted(path, key_hex).ok()?;
        c.query_row("SELECT v FROM kv WHERE k=?1", [k], |r| r.get(0)).optional().ok().flatten()
    }

    /// Merge a backup database into this one (rows already present are kept). Returns the
    /// number of messages added.
    pub fn merge_from(&self, path: &Path, key_hex: &str) -> Result<i64> {
        if !crate::util::valid_key_hex(key_hex) {
            return Err(anyhow::anyhow!("invalid key"));
        }
        let c = self.conn.lock();
        let before: i64 = c.query_row("SELECT COALESCE(MAX(rowid),0) FROM messages", [], |r| r.get(0))?;
        let p = path.to_string_lossy().replace('\'', "''");
        c.execute_batch(&format!("ATTACH DATABASE '{p}' AS bk KEY \"x'{key_hex}'\";"))
            .map_err(|_| anyhow::anyhow!("Không mở được dữ liệu trong bản sao lưu"))?;
        let r = (|| -> Result<i64> {
            let tables: Vec<String> = {
                let mut st = c.prepare("SELECT name FROM bk.sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' AND name NOT LIKE 'msg_fts%' AND name<>'kv'")?;
                let v = st.query_map([], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
                v
            };
            let cols = |db: &str, t: &str| -> Result<Vec<String>> {
                let mut st = c.prepare(&format!("PRAGMA {db}.table_info(\"{}\")", t.replace('"', "")))?;
                let v = st.query_map([], |r| r.get::<_, String>(1))?.collect::<Result<Vec<_>, _>>()?;
                Ok(v)
            };
            for t in tables {
                let main_cols = cols("main", &t)?;
                if main_cols.is_empty() {
                    continue;
                }
                let bk_cols = cols("bk", &t)?;
                let common: Vec<String> = main_cols.into_iter().filter(|x| bk_cols.contains(x)).map(|x| format!("\"{x}\"")).collect();
                if common.is_empty() {
                    continue;
                }
                let list = common.join(",");
                c.execute(&format!("INSERT OR IGNORE INTO main.\"{t}\"({list}) SELECT {list} FROM bk.\"{t}\""), [])?;
            }
            c.execute(
                "UPDATE conversations SET last_ts=MAX(last_ts, COALESCE((SELECT MAX(ts) FROM messages m WHERE m.conv_id=conversations.id AND m.is_deleted=0),0))",
                [],
            )?;
            // Search index for the merged messages.
            let rows: Vec<(i64, String, Option<String>)> = {
                let mut st = c.prepare("SELECT rowid, body, attach FROM messages WHERE rowid>?1")?;
                let v = st.query_map([before], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<Vec<_>, _>>()?;
                v
            };
            for (rowid, body, attach) in &rows {
                let mut norm = fold(body);
                if let Some(name) = attach.as_deref().and_then(|a| serde_json::from_str::<Value>(a).ok()).and_then(|a| a.get("name").and_then(|v| v.as_str()).map(|s| s.to_string())) {
                    norm.push(' ');
                    norm.push_str(&fold(&name));
                }
                if !norm.trim().is_empty() {
                    let _ = c.execute("INSERT INTO msg_fts(rowid,norm) VALUES(?1,?2)", params![rowid, norm]);
                }
            }
            Ok(rows.len() as i64)
        })();
        let _ = c.execute_batch("DETACH DATABASE bk;");
        r
    }

    pub fn with_db<R>(&self, f: impl FnOnce(&Connection) -> anyhow::Result<R>) -> anyhow::Result<R> {
        let c = self.conn.lock();
        f(&c)
    }

    pub fn with_conn<R>(&self, f: impl FnOnce(&Connection) -> R) -> R {
        let c = self.conn.lock();
        f(&c)
    }

    // ---------- outbox (sync queue) ----------

    pub fn outbox_push(&self, op: &Op) -> Result<()> {
        self.conn.lock().execute(
            "INSERT INTO outbox(payload,created) VALUES(?1,?2)",
            params![serde_json::to_string(op)?, crate::util::now_ms()],
        )?;
        Ok(())
    }

    pub fn outbox_batch(&self, limit: i64) -> Result<Vec<(i64, Op, i64)>> {
        let c = self.conn.lock();
        let mut st = c.prepare_cached("SELECT id,payload,attempts FROM outbox ORDER BY id LIMIT ?1")?;
        let rows = st
            .query_map([limit], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?)))?
            .filter_map(|r| r.ok())
            .filter_map(|(id, p, a)| serde_json::from_str::<Op>(&p).ok().map(|op| (id, op, a)))
            .collect();
        Ok(rows)
    }

    pub fn outbox_done(&self, id: i64) -> Result<()> {
        self.conn.lock().execute("DELETE FROM outbox WHERE id=?1", [id])?;
        Ok(())
    }

    pub fn outbox_retry(&self, id: i64) -> Result<()> {
        self.conn.lock().execute("UPDATE outbox SET attempts=attempts+1 WHERE id=?1", [id])?;
        Ok(())
    }

    // ---------- media ----------

    pub fn media_insert(&self, id: &str, conv: &str, kind_: i64, name: &str, mime: &str, size: i64) -> Result<()> {
        self.conn.lock().execute(
            "INSERT OR REPLACE INTO media(id,conv_id,kind,name,mime,size,created) VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![id, conv, kind_, name, mime, size, crate::util::now_ms()],
        )?;
        Ok(())
    }

    pub fn media_path(&self, id: &str, thumb: bool) -> PathBuf {
        let safe: String = id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
        self.dir.join("media").join(if thumb { format!("{}.thumb", safe) } else { format!("{}.bin", safe) })
    }

    pub fn cache_stats(&self) -> Result<Vec<Value>> {
        let c = self.conn.lock();
        let mut st = c.prepare(
            "SELECT m.conv_id, COALESCE(c.title, m.conv_id), SUM(m.size), COUNT(*) FROM media m
             LEFT JOIN conversations c ON c.id=m.conv_id WHERE m.cleared=0 GROUP BY m.conv_id ORDER BY SUM(m.size) DESC",
        )?;
        let rows = st
            .query_map([], |r| {
                Ok(json!({"conv": r.get::<_, String>(0)?, "title": r.get::<_, String>(1)?, "bytes": r.get::<_, i64>(2)?, "files": r.get::<_, i64>(3)?}))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Delete cached media files (for one conversation or all). Messages stay.
    pub fn media_clear(&self, conv: Option<&str>) -> Result<i64> {
        let ids: Vec<String> = {
            let c = self.conn.lock();
            // Clearing the cache must not wipe My Documents (the self-chat vault).
            let mut st = c.prepare(
                "SELECT id FROM media WHERE cleared=0 AND (?1 IS NULL OR conv_id=?1)
                 AND (?1 IS NOT NULL OR conv_id NOT IN (SELECT v FROM kv WHERE k='mydocs_conv'))",
            )?;
            let v = st.query_map([conv], |r| r.get(0))?.collect::<Result<Vec<_>, _>>()?;
            v
        };
        let mut freed = 0i64;
        for id in &ids {
            for thumb in [false, true] {
                let p = self.media_path(id, thumb);
                if let Ok(md) = std::fs::metadata(&p) {
                    freed += md.len() as i64;
                    let _ = std::fs::remove_file(&p);
                }
            }
        }
        self.conn.lock().execute(
            "UPDATE media SET cleared=1 WHERE (?1 IS NULL OR conv_id=?1)
             AND (?1 IS NOT NULL OR conv_id NOT IN (SELECT v FROM kv WHERE k='mydocs_conv'))",
            [conv],
        )?;
        Ok(freed)
    }

    // ---------- friends ----------

    pub fn inactive_friends(&self, days: i64) -> Result<Vec<Value>> {
        let cutoff = crate::util::now_ms() - days * 86_400_000;
        let c = self.conn.lock();
        let mut st = c.prepare(
            "SELECT id,name,phone,conv_id,last FROM (
               SELECT ct.id,ct.name,ct.phone,ct.conv_id,
                 COALESCE((SELECT MAX(ts) FROM messages m WHERE m.conv_id=ct.conv_id AND m.is_deleted=0),0) AS last
               FROM contacts ct WHERE ct.is_friend=1) WHERE last < ?1 ORDER BY last ASC",
        )?;
        let rows = st
            .query_map([cutoff], |r| {
                Ok(json!({"id": r.get::<_, String>(0)?, "name": r.get::<_, String>(1)?, "phone": r.get::<_, String>(2)?,
                          "conv": r.get::<_, Option<String>>(3)?, "lastTs": r.get::<_, i64>(4)?}))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    // ---------- performance test data ----------

    pub fn seed_bulk(&self, conv: &str, count: i64, my_uid: &str) -> Result<()> {
        const WORDS: &[&str] = &["Hôm nay", "trời đẹp", "đi cà phê", "họp dự án", "gửi báo cáo", "ăn trưa", "Đà Lạt", "Hà Nội", "Sài Gòn", "nhớ nhé", "cảm ơn", "tuyệt vời", "kế hoạch", "tuần sau", "khẩn cấp", "đặt vé"];
        let mut c = self.conn.lock();
        let tx = c.savepoint()?;
        let start = crate::util::now_ms() - count * 30_000;
        {
            let mut ins = tx.prepare(
                "INSERT INTO messages(id,server_id,conv_id,sender_id,sender_name,ts,kind,body,status,mine) VALUES(?1,?1,?2,?3,?4,?5,0,?6,3,?7)",
            )?;
            let mut fts = tx.prepare("INSERT INTO msg_fts(rowid,norm) VALUES(?1,?2)")?;
            for i in 0..count {
                let mine = i % 3 == 0;
                let body = format!(
                    "#{} {} {} {}",
                    i + 1,
                    WORDS[(i as usize * 7) % WORDS.len()],
                    WORDS[(i as usize * 13 + 3) % WORDS.len()],
                    WORDS[(i as usize * 5 + 1) % WORDS.len()]
                );
                ins.execute(params![
                    format!("perf_{}_{}", conv, i),
                    conv,
                    if mine { my_uid } else { "perf_bot" },
                    if mine { "Tôi" } else { "Máy kiểm thử" },
                    start + i * 30_000,
                    body,
                    mine as i64
                ])?;
                fts.execute(params![tx.last_insert_rowid(), fold(&body)])?;
            }
        }
        tx.execute(
            "UPDATE conversations SET last_ts=?2, last_preview=?3 WHERE id=?1",
            params![conv, start + (count - 1) * 30_000, format!("{} tin nhắn kiểm thử", count)],
        )?;
        tx.commit()?;
        Ok(())
    }
}
