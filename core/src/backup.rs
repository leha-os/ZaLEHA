//! Password-protected backup of every account (messages, contacts, CRM, media and optionally
//! the login session), used to move ZaLEHA to another phone or to keep a copy in a synced
//! folder. Restore merges into accounts that already exist, so nothing local is lost.
//!
//! Layout (zip, stored): manifest.json (no personal data), accounts.bin (AES-GCM),
//! <id>/db.bin (SQLCipher with a backup-derived key), <id>/media/<file> (AES-GCM).

use crate::account_manager::AccountManager;
use crate::crypto::{decrypt, derive_key, encrypt, random_bytes};
use crate::events::emit;
use crate::storage::account_db::AccountDb;
use crate::storage::master::AccountRow;
use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use sha2::Sha256;
use std::io::{Read, Write};
use std::path::Path;

const FORMAT: i64 = 1;
const ROUNDS: u32 = 200_000;
const CHECK: &[u8] = b"ZALEHA-BACKUP-OK";

fn password_key(password: &str, salt: &[u8]) -> [u8; 32] {
    let mut out = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<Sha256>(password.as_bytes(), salt, ROUNDS, &mut out);
    out
}

fn db_key_hex(bk: &[u8; 32], id: &str) -> String {
    hex::encode(derive_key(bk, &format!("backup/{id}/db")))
}

fn media_key(bk: &[u8; 32], id: &str) -> [u8; 32] {
    derive_key(bk, &format!("backup/{id}/media"))
}

fn stored() -> zip::write::SimpleFileOptions {
    zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored).large_file(true)
}

/// Write a backup of all open accounts to `out`.
pub fn export(m: &AccountManager, out: &Path, password: &str, include_login: bool) -> Result<Value> {
    if password.chars().count() < 6 {
        return Err(anyhow!("Mật khẩu sao lưu cần ít nhất 6 ký tự"));
    }
    let tmp_dir = m.data_dir.join("tmp");
    std::fs::create_dir_all(&tmp_dir)?;
    let salt = random_bytes::<16>();
    let bk = password_key(password, &salt);
    let part = out.with_extension("part");
    let mut z = zip::ZipWriter::new(std::fs::File::create(&part)?);

    let rows: Vec<AccountRow> = m.master.accounts()?.into_iter().filter(|r| m.session(&r.id).is_ok()).collect();
    if rows.is_empty() {
        return Err(anyhow!("Chưa có tài khoản nào để sao lưu"));
    }
    z.start_file("manifest.json", stored())?;
    z.write_all(
        json!({"format": FORMAT, "app": "ZaLEHA", "created": crate::util::now_ms(), "salt": hex::encode(salt),
               "check": hex::encode(encrypt(&bk, CHECK)?), "accounts": rows.len(), "login": include_login})
        .to_string()
        .as_bytes(),
    )?;
    z.start_file("accounts.bin", stored())?;
    z.write_all(&encrypt(&derive_key(&bk, "accounts"), serde_json::to_string(&rows)?.as_bytes())?)?;

    let (mut msgs, mut media) = (0i64, 0i64);
    for r in &rows {
        let s = m.session(&r.id)?;
        let tmp = tmp_dir.join(format!("bk_{}.db", r.id));
        let _ = std::fs::remove_file(&tmp);
        s.db.export_to(&tmp, &db_key_hex(&bk, &r.id), include_login)?;
        msgs += s.db.with_conn(|c| c.query_row("SELECT COUNT(*) FROM messages", [], |x| x.get::<_, i64>(0))).unwrap_or(0);
        z.start_file(format!("{}/db.bin", r.id), stored())?;
        std::io::copy(&mut std::fs::File::open(&tmp)?, &mut z)?;
        let _ = std::fs::remove_file(&tmp);

        let mk = media_key(&bk, &r.id);
        if let Ok(rd) = std::fs::read_dir(s.db.dir.join("media")) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                let Ok(raw) = std::fs::read(e.path()) else { continue };
                // Files that no longer decrypt (stale cache) are skipped.
                let Ok(plain) = decrypt(&s.db.media_key, &raw) else { continue };
                z.start_file(format!("{}/media/{}", r.id, name), stored())?;
                z.write_all(&encrypt(&mk, &plain)?)?;
                media += 1;
            }
        }
    }
    z.finish()?;

    // Integrity check before replacing the previous backup.
    let check = inspect(&part, password)?;
    if check["accounts"].as_array().map(|a| a.len()).unwrap_or(0) != rows.len() {
        let _ = std::fs::remove_file(&part);
        return Err(anyhow!("Kiểm tra tệp sao lưu thất bại"));
    }
    std::fs::rename(&part, out)?;
    let bytes = std::fs::metadata(out).map(|x| x.len()).unwrap_or(0);
    Ok(json!({"accounts": rows.len(), "messages": msgs, "media": media, "bytes": bytes, "login": include_login}))
}

fn open_zip(path: &Path) -> Result<zip::ZipArchive<std::fs::File>> {
    zip::ZipArchive::new(std::fs::File::open(path)?).map_err(|_| anyhow!("Tệp không phải bản sao lưu ZaLEHA"))
}

fn read_entry(z: &mut zip::ZipArchive<std::fs::File>, name: &str) -> Result<Vec<u8>> {
    let mut f = z.by_name(name).map_err(|_| anyhow!("Bản sao lưu thiếu {name}"))?;
    let mut b = Vec::new();
    f.read_to_end(&mut b)?;
    Ok(b)
}

/// Verify the password and list the accounts inside a backup.
fn unlock(z: &mut zip::ZipArchive<std::fs::File>, password: &str) -> Result<([u8; 32], Value, Vec<AccountRow>)> {
    let man: Value = serde_json::from_slice(&read_entry(z, "manifest.json")?)?;
    if man["app"] != "ZaLEHA" || man["format"].as_i64().unwrap_or(0) > FORMAT {
        return Err(anyhow!("Bản sao lưu không hợp lệ hoặc từ phiên bản mới hơn"));
    }
    let salt = hex::decode(man["salt"].as_str().unwrap_or(""))?;
    let bk = password_key(password, &salt);
    let check = hex::decode(man["check"].as_str().unwrap_or(""))?;
    if decrypt(&bk, &check).ok().as_deref() != Some(CHECK) {
        return Err(anyhow!("Sai mật khẩu sao lưu"));
    }
    let rows: Vec<AccountRow> = serde_json::from_slice(&decrypt(&derive_key(&bk, "accounts"), &read_entry(z, "accounts.bin")?)?)?;
    Ok((bk, man, rows))
}

pub fn inspect(path: &Path, password: &str) -> Result<Value> {
    let mut z = open_zip(path)?;
    let (_, man, rows) = unlock(&mut z, password)?;
    Ok(json!({"created": man["created"], "login": man["login"],
              "accounts": rows.iter().map(|r| json!({"id": r.id, "uid": r.uid, "name": if r.display_name.is_empty() { &r.name } else { &r.display_name }})).collect::<Vec<_>>()}))
}

/// Restore a backup. Existing accounts (same Zalo uid) get the old messages merged in; new
/// accounts are created when the backup carries their login. Returns `keys` (account id ->
/// new database key) for the app to store in the Android Keystore vault.
pub fn restore(m: &AccountManager, path: &Path, password: &str) -> Result<Value> {
    let mut z = open_zip(path)?;
    let (bk, _, rows) = unlock(&mut z, password)?;
    let tmp_dir = m.data_dir.join("tmp");
    std::fs::create_dir_all(&tmp_dir)?;
    let mut keys = serde_json::Map::new();
    let mut report = Vec::new();
    for r in rows {
        let tmp = tmp_dir.join(format!("rs_{}.db", r.id));
        {
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(&read_entry(&mut z, &format!("{}/db.bin", r.id))?)?;
        }
        let bkey = db_key_hex(&bk, &r.id);
        let local_id = m.master.find_by_uid(&r.uid)?;
        let (target, created) = match local_id.and_then(|id| m.session(&id).ok()) {
            Some(s) => (s, false),
            None => {
                let creds = AccountDb::read_kv(&tmp, &bkey, "credentials").unwrap_or_default();
                if creds.is_empty() {
                    report.push(json!({"name": r.name, "status": "skipped", "text": "Bản sao lưu không kèm đăng nhập — hãy đăng nhập tài khoản này trước rồi khôi phục lại"}));
                    let _ = std::fs::remove_file(&tmp);
                    continue;
                }
                let key = hex::encode(random_bytes::<32>());
                let s = m.create_from_backup(&r, &key, &creds)?;
                keys.insert(r.id.clone(), json!(key));
                (s, true)
            }
        };
        let added = target.db.merge_from(&tmp, &bkey)?;
        let _ = std::fs::remove_file(&tmp);
        // Media: re-encrypt with the target account's key.
        let mk = media_key(&bk, &r.id);
        let prefix = format!("{}/media/", r.id);
        let names: Vec<String> = z.file_names().filter(|n| n.starts_with(&prefix)).map(|s| s.to_string()).collect();
        let mut files = 0;
        for n in names {
            let fname = &n[prefix.len()..];
            let dst = target.db.dir.join("media").join(fname);
            if dst.exists() || fname.contains('/') || fname.contains("..") {
                continue;
            }
            if let Ok(plain) = decrypt(&mk, &read_entry(&mut z, &n)?) {
                std::fs::write(&dst, encrypt(&target.db.media_key, &plain)?)?;
                files += 1;
            }
        }
        emit(json!({"type": "conv_changed", "acc": target.id}));
        report.push(json!({"name": r.name, "status": if created { "created" } else { "merged" }, "messages": added, "media": files}));
    }
    emit(json!({"type": "accounts_changed"}));
    Ok(json!({"keys": keys, "accounts": report}))
}
