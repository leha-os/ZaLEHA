//! Encrypted storage. `master` holds the account registry and global settings;
//! every account has its own `db_{account_id}.db` with its own key.

pub mod account_db;
pub mod master;

use anyhow::{anyhow, Result};
use rusqlite::Connection;
use std::path::Path;

/// Open an SQLCipher database with a raw 256-bit key (no KDF => fast cold start).
pub fn open_encrypted(path: &Path, key_hex: &str) -> Result<Connection> {
    if !crate::util::valid_key_hex(key_hex) {
        return Err(anyhow!("invalid key"));
    }
    let c = Connection::open(path)?;
    c.execute_batch(&format!("PRAGMA key = \"x'{}'\";", key_hex))?;
    c.execute_batch(
        "PRAGMA cipher_memory_security = OFF;
         PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA temp_store = MEMORY;
         PRAGMA cache_size = -2048;
         PRAGMA foreign_keys = OFF;",
    )?;
    // Fails here when the key is wrong.
    c.query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get::<_, i64>(0))
        .map_err(|_| anyhow!("cannot decrypt database"))?;
    Ok(c)
}
