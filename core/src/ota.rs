//! In-app update: fetch a version manifest, download the APK with progress and
//! verify its SHA-256 before handing it to the system installer.
//!
//! Manifest format: {"versionCode":2,"versionName":"1.1.0","apkUrl":"https://...","sha256":"...","notes":"..."}

use anyhow::{anyhow, Result};
use futures_util::StreamExt;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::Write;
use std::time::Duration;

fn client() -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder().timeout(Duration::from_secs(600)).connect_timeout(Duration::from_secs(10)).build()?)
}

pub async fn check(url: &str, current_code: i64) -> Result<Value> {
    if !url.starts_with("https://") {
        return Err(anyhow!("Địa chỉ cập nhật phải dùng https"));
    }
    let m: Value = client()?.get(url).timeout(Duration::from_secs(10)).send().await?.error_for_status()?.json().await?;
    let code = m.get("versionCode").and_then(|v| v.as_i64()).unwrap_or(0);
    Ok(json!({ "available": code > current_code, "manifest": m }))
}

pub async fn download(url: &str, sha256: &str, dest: &str) -> Result<()> {
    if !url.starts_with("https://") {
        return Err(anyhow!("Địa chỉ tải phải dùng https"));
    }
    let resp = client()?.get(url).send().await?.error_for_status()?;
    let total = resp.content_length().unwrap_or(0);
    let mut file = std::fs::File::create(dest)?;
    let mut hasher = Sha256::new();
    let mut got: u64 = 0;
    let mut last_pct = -1i64;
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        hasher.update(&chunk);
        file.write_all(&chunk)?;
        got += chunk.len() as u64;
        let pct = if total > 0 { (got * 100 / total) as i64 } else { -1 };
        if pct != last_pct {
            last_pct = pct;
            crate::events::emit(json!({"type": "ota_progress", "pct": pct, "bytes": got}));
        }
    }
    file.flush()?;
    let digest = hex::encode(hasher.finalize());
    if !sha256.is_empty() && !digest.eq_ignore_ascii_case(sha256) {
        let _ = std::fs::remove_file(dest);
        return Err(anyhow!("Tệp cập nhật không khớp mã kiểm tra"));
    }
    Ok(())
}
