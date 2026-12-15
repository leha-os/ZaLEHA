//! Master database: account registry + app-wide settings (theme, limits...).

use super::open_encrypted;
use anyhow::Result;
use parking_lot::Mutex;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountRow {
    pub id: String,
    pub uid: String,
    pub name: String,
    pub display_name: String,
    pub phone: String,
    pub avatar: String,
    pub muted: bool,
    pub sort: i64,
    pub backend: String,
}

pub struct MasterDb {
    conn: Mutex<Connection>,
}

impl MasterDb {
    pub fn open(path: &Path, key_hex: &str) -> Result<Self> {
        let c = open_encrypted(path, key_hex)?;
        c.execute_batch(
            "CREATE TABLE IF NOT EXISTS accounts(
                id TEXT PRIMARY KEY, uid TEXT NOT NULL, name TEXT NOT NULL, display_name TEXT NOT NULL DEFAULT '',
                phone TEXT NOT NULL DEFAULT '', avatar TEXT NOT NULL DEFAULT '', muted INTEGER NOT NULL DEFAULT 0,
                sort INTEGER NOT NULL DEFAULT 0, backend TEXT NOT NULL DEFAULT 'demo', created INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS settings(k TEXT PRIMARY KEY, v TEXT NOT NULL);",
        )?;
        Ok(MasterDb { conn: Mutex::new(c) })
    }

    pub fn accounts(&self) -> Result<Vec<AccountRow>> {
        let c = self.conn.lock();
        let mut st = c.prepare("SELECT id,uid,name,display_name,phone,avatar,muted,sort,backend FROM accounts ORDER BY sort, created")?;
        let rows = st
            .query_map([], |r| {
                Ok(AccountRow {
                    id: r.get(0)?,
                    uid: r.get(1)?,
                    name: r.get(2)?,
                    display_name: r.get(3)?,
                    phone: r.get(4)?,
                    avatar: r.get(5)?,
                    muted: r.get::<_, i64>(6)? != 0,
                    sort: r.get(7)?,
                    backend: r.get(8)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn find_by_uid(&self, uid: &str) -> Result<Option<String>> {
        let c = self.conn.lock();
        Ok(c.query_row("SELECT id FROM accounts WHERE uid=?1", [uid], |r| r.get(0)).optional()?)
    }

    pub fn insert(&self, a: &AccountRow) -> Result<()> {
        let c = self.conn.lock();
        c.execute(
            "INSERT INTO accounts(id,uid,name,display_name,phone,avatar,muted,sort,backend,created) VALUES(?1,?2,?3,?4,?5,?6,0,(SELECT COALESCE(MAX(sort),0)+1 FROM accounts),?7,?8)",
            params![a.id, a.uid, a.name, a.display_name, a.phone, a.avatar, a.backend, crate::util::now_ms()],
        )?;
        Ok(())
    }

    pub fn update_field(&self, id: &str, field: &str, value: &dyn rusqlite::ToSql) -> Result<()> {
        let col = match field {
            "display_name" | "muted" | "name" | "avatar" => field,
            _ => return Ok(()),
        };
        self.conn.lock().execute(&format!("UPDATE accounts SET {}=?1 WHERE id=?2", col), params![value, id])?;
        Ok(())
    }

    pub fn delete(&self, id: &str) -> Result<()> {
        self.conn.lock().execute("DELETE FROM accounts WHERE id=?1", [id])?;
        Ok(())
    }

    pub fn get(&self, k: &str) -> Option<String> {
        self.conn.lock().query_row("SELECT v FROM settings WHERE k=?1", [k], |r| r.get(0)).optional().ok().flatten()
    }

    pub fn set(&self, k: &str, v: &str) -> Result<()> {
        self.conn.lock().execute("INSERT INTO settings(k,v) VALUES(?1,?2) ON CONFLICT(k) DO UPDATE SET v=excluded.v", params![k, v])?;
        Ok(())
    }

    pub fn all_settings(&self) -> Result<Vec<(String, String)>> {
        let c = self.conn.lock();
        let mut st = c.prepare("SELECT k,v FROM settings")?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }
}
