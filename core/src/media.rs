//! Media pipeline: image compression + thumbnails, encrypted on-disk cache.
//! Files are always stored encrypted with the owning account's media key.

use crate::crypto;
use crate::storage::account_db::AccountDb;
use anyhow::{anyhow, Result};
use image::{DynamicImage, ImageDecoder, ImageReader};
use std::io::Cursor;

const THUMB_SIDE: u32 = 720;
/// Same ceiling as Zalo itself.
pub const MAX_FILE: u64 = 1024 * 1024 * 1024;
/// Above this size media is stored as independently encrypted 4 MB pieces, so a
/// long video is never held in memory at once (upload/export stream it).
const CHUNKED_FROM: u64 = 12 * 1024 * 1024;
const PIECE: usize = 4 * 1024 * 1024;
const MAGIC: &[u8; 4] = b"ZLC1";
/// A single photo above this is re-encoded (Zalo refuses huge originals).
const MAX_PHOTO: usize = 25 * 1024 * 1024;

/// Fill `buf` from `src` as far as possible; returns bytes read (0 = EOF).
fn read_full(src: &mut impl std::io::Read, buf: &mut [u8]) -> Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        let r = src.read(&mut buf[n..])?;
        if r == 0 {
            break;
        }
        n += r;
    }
    Ok(n)
}

/// Encrypt a plaintext stream into the chunked format at `dst`; returns the plaintext size.
fn write_chunked(key: &[u8; 32], mut src: impl std::io::Read, dst: &std::path::Path) -> Result<u64> {
    use std::io::Write;
    let tmp = dst.with_extension("part");
    let mut out = std::io::BufWriter::new(std::fs::File::create(&tmp)?);
    out.write_all(MAGIC)?;
    let mut buf = vec![0u8; PIECE];
    let mut total = 0u64;
    loop {
        let n = read_full(&mut src, &mut buf)?;
        if n == 0 {
            break;
        }
        let enc = crypto::encrypt(key, &buf[..n])?;
        out.write_all(&(enc.len() as u32).to_le_bytes())?;
        out.write_all(&enc)?;
        total += n as u64;
        if total > MAX_FILE {
            drop(out);
            let _ = std::fs::remove_file(&tmp);
            return Err(anyhow!("Tệp vượt quá 1GB"));
        }
        if n < PIECE {
            break;
        }
    }
    out.flush()?;
    drop(out);
    std::fs::rename(&tmp, dst)?;
    Ok(total)
}

/// Sequential plaintext reader over a stored media file (chunked or single-blob).
pub struct PieceReader {
    file: Option<std::io::BufReader<std::fs::File>>,
    key: [u8; 32],
    buf: Vec<u8>,
    pos: usize,
}

impl PieceReader {
    pub fn from_bytes(b: Vec<u8>) -> Self {
        PieceReader { file: None, key: [0u8; 32], buf: b, pos: 0 }
    }

    pub fn open(path: &std::path::Path, key: &[u8; 32]) -> Result<Self> {
        use std::io::Read;
        let mut f = std::io::BufReader::new(std::fs::File::open(path).map_err(|_| anyhow!("Tệp đã bị xoá khỏi bộ nhớ đệm"))?);
        let mut head = [0u8; 4];
        let n = read_full(&mut f, &mut head)?;
        if n == 4 && &head == MAGIC {
            return Ok(PieceReader { file: Some(f), key: *key, buf: Vec::new(), pos: 0 });
        }
        // Legacy single blob: decrypt at once.
        let mut all = head[..n].to_vec();
        f.read_to_end(&mut all)?;
        Ok(PieceReader { file: None, key: *key, buf: crypto::decrypt(key, &all)?, pos: 0 })
    }

    /// Next `n` plaintext bytes (fewer at the end); None when done.
    pub fn next(&mut self, n: usize) -> Result<Option<Vec<u8>>> {
        use std::io::Read;
        while self.buf.len() - self.pos < n {
            let Some(f) = self.file.as_mut() else { break };
            let mut len = [0u8; 4];
            if read_full(f, &mut len)? < 4 {
                self.file = None;
                break;
            }
            let mut enc = vec![0u8; u32::from_le_bytes(len) as usize];
            f.read_exact(&mut enc)?;
            let plain = crypto::decrypt(&self.key, &enc)?;
            self.buf.drain(..self.pos);
            self.pos = 0;
            self.buf.extend_from_slice(&plain);
        }
        if self.pos >= self.buf.len() {
            return Ok(None);
        }
        let end = (self.pos + n).min(self.buf.len());
        let out = self.buf[self.pos..end].to_vec();
        self.pos = end;
        Ok(Some(out))
    }
}

/// Plaintext size of a stored media file without decrypting it.
pub fn plain_size(path: &std::path::Path) -> Result<u64> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path)?;
    let mut head = [0u8; 4];
    if read_full(&mut f, &mut head)? == 4 && &head == MAGIC {
        let mut total = 0u64;
        let mut len = [0u8; 4];
        while read_full(&mut f, &mut len)? == 4 {
            let l = u32::from_le_bytes(len) as u64;
            total += l.saturating_sub(28); // 12-byte nonce + 16-byte tag
            f.seek(SeekFrom::Current(l as i64))?;
        }
        return Ok(total);
    }
    let _ = f.read(&mut [0u8; 0]);
    Ok(std::fs::metadata(path)?.len().saturating_sub(28))
}

pub fn is_chunked(path: &std::path::Path) -> bool {
    let mut head = [0u8; 4];
    std::fs::File::open(path).ok().and_then(|mut f| read_full(&mut f, &mut head).ok()).map(|n| n == 4 && &head == MAGIC).unwrap_or(false)
}

/// Stream a stored media object into a plain file (open/share/save), constant memory.
pub fn export_to(db: &AccountDb, id: &str, dest: &str) -> Result<()> {
    use std::io::Write;
    let mut r = PieceReader::open(&db.media_path(id, false), &db.media_key)?;
    let mut out = std::io::BufWriter::new(std::fs::File::create(dest)?);
    while let Some(p) = r.next(PIECE)? {
        out.write_all(&p)?;
    }
    out.flush()?;
    Ok(())
}

/// Store an encrypted thumbnail for a media object (e.g. a video frame from the UI).
pub fn store_thumb(db: &AccountDb, id: &str, jpeg: &[u8]) -> Result<()> {
    std::fs::write(db.media_path(id, true), crypto::encrypt(&db.media_key, jpeg)?)?;
    Ok(())
}

pub struct Stored {
    pub id: String,
    pub size: i64,
    pub width: u32,
    pub height: u32,
}

fn encode_jpeg(img: &DynamicImage, quality: u8) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let rgb = img.to_rgb8();
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality);
    enc.encode_image(&rgb)?;
    Ok(out)
}

fn fit(img: DynamicImage, side: u32) -> DynamicImage {
    if img.width().max(img.height()) <= side {
        img
    } else {
        img.resize(side, side, image::imageops::FilterType::Triangle)
    }
}

/// Store a photo at original quality: the original bytes are kept untouched
/// (JPEG/PNG/WebP/GIF, upright). Only rotated-by-EXIF or oversized photos are
/// re-encoded, at full resolution and quality 95. A small thumbnail is added.
pub fn store_image(db: &AccountDb, conv: &str, bytes: &[u8]) -> Result<Stored> {
    store_image_q(db, conv, bytes, true)
}

/// `original` = keep the exact bytes (Zalo "Original"); otherwise a sharp HD
/// copy (longest side 2048, JPEG 88) for saving data.
pub fn store_image_q(db: &AccountDb, conv: &str, bytes: &[u8], original: bool) -> Result<Stored> {
    let reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    let format = reader.format();
    let mut decoder = reader.into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut img = DynamicImage::from_decoder(decoder)?;
    let upright = orientation == image::metadata::Orientation::NoTransforms;
    img.apply_orientation(orientation);
    let keep = original && upright
        && bytes.len() <= MAX_PHOTO
        && matches!(format, Some(image::ImageFormat::Jpeg) | Some(image::ImageFormat::Png) | Some(image::ImageFormat::WebP) | Some(image::ImageFormat::Gif));
    let (full, name, mime) = if keep {
        let (n, m) = match format {
            Some(image::ImageFormat::Png) => ("image.png", "image/png"),
            Some(image::ImageFormat::WebP) => ("image.webp", "image/webp"),
            Some(image::ImageFormat::Gif) => ("image.gif", "image/gif"),
            _ => ("image.jpg", "image/jpeg"),
        };
        (bytes.to_vec(), n, m)
    } else if !original {
        // Metadata, thumbnail and upload must all describe the resized bitmap.
        if img.width().max(img.height()) > 2048 {
            img = img.resize(2048, 2048, image::imageops::FilterType::Lanczos3);
        }
        (encode_jpeg(&img, 88)?, "image.jpg", "image/jpeg")
    } else {
        let mut q = 95;
        let mut out = encode_jpeg(&img, q)?;
        while out.len() > MAX_PHOTO && q > 70 {
            q -= 8;
            out = encode_jpeg(&img, q)?;
        }
        (out, "image.jpg", "image/jpeg")
    };
    let thumb = encode_jpeg(&fit(img.clone(), THUMB_SIDE), 85)?;
    let id = crypto::random_id("m_");
    std::fs::write(db.media_path(&id, false), crypto::encrypt(&db.media_key, &full)?)?;
    std::fs::write(db.media_path(&id, true), crypto::encrypt(&db.media_key, &thumb)?)?;
    db.media_insert(&id, conv, crate::protocol::kind::IMAGE, name, mime, (full.len() + thumb.len()) as i64)?;
    Ok(Stored { id, size: full.len() as i64, width: img.width(), height: img.height() })
}

/// Store any file as-is (files, voice notes, videos), encrypted.
pub fn store_file(db: &AccountDb, conv: &str, kind: i64, path: &str, name: &str, mime: &str) -> Result<Stored> {
    let md = std::fs::metadata(path)?;
    if md.len() > MAX_FILE {
        return Err(anyhow!("Tệp vượt quá 1GB (giới hạn của Zalo)"));
    }
    if md.len() > CHUNKED_FROM {
        let id = crypto::random_id("m_");
        let size = write_chunked(&db.media_key, std::fs::File::open(path)?, &db.media_path(&id, false))?;
        db.media_insert(&id, conv, kind, name, mime, size as i64)?;
        return Ok(Stored { id, size: size as i64, width: 0, height: 0 });
    }
    let bytes = std::fs::read(path)?;
    store_bytes(db, conv, kind, &bytes, name, mime)
}

pub fn store_bytes(db: &AccountDb, conv: &str, kind: i64, bytes: &[u8], name: &str, mime: &str) -> Result<Stored> {
    let id = crypto::random_id("m_");
    std::fs::write(db.media_path(&id, false), crypto::encrypt(&db.media_key, bytes)?)?;
    db.media_insert(&id, conv, kind, name, mime, bytes.len() as i64)?;
    Ok(Stored { id, size: bytes.len() as i64, width: 0, height: 0 })
}

pub fn read(db: &AccountDb, id: &str, thumb: bool) -> Result<Vec<u8>> {
    let p = db.media_path(id, thumb);
    if is_chunked(&p) {
        let mut r = PieceReader::open(&p, &db.media_key)?;
        let mut out = Vec::new();
        while let Some(x) = r.next(PIECE)? {
            out.extend_from_slice(&x);
        }
        return Ok(out);
    }
    let data = match std::fs::read(&p) {
        Ok(d) => d,
        Err(_) if thumb => std::fs::read(db.media_path(id, false)).map_err(|_| anyhow!("Ảnh đã bị xoá khỏi bộ nhớ đệm"))?,
        Err(_) => return Err(anyhow!("Tệp đã bị xoá khỏi bộ nhớ đệm")),
    };
    crypto::decrypt(&db.media_key, &data)
}

/// Re-encrypt a media object from one account into another (cross-account forward).
pub fn copy_between(src: &AccountDb, dst: &AccountDb, id: &str, dst_conv: &str, kind: i64, name: &str, mime: &str) -> Result<String> {
    let new_id = crypto::random_id("m_");
    let sp = src.media_path(id, false);
    if is_chunked(&sp) {
        let tmp = dst.media_path(&new_id, false).with_extension("plain");
        export_to(src, id, tmp.to_str().unwrap_or_default())?;
        let size = write_chunked(&dst.media_key, std::fs::File::open(&tmp)?, &dst.media_path(&new_id, false));
        let _ = std::fs::remove_file(&tmp);
        let size = size?;
        if let Ok(t) = read(src, id, true) {
            std::fs::write(dst.media_path(&new_id, true), crypto::encrypt(&dst.media_key, &t)?)?;
        }
        dst.media_insert(&new_id, dst_conv, kind, name, mime, size as i64)?;
        return Ok(new_id);
    }
    let full = read(src, id, false)?;
    std::fs::write(dst.media_path(&new_id, false), crypto::encrypt(&dst.media_key, &full)?)?;
    if let Ok(t) = read(src, id, true) {
        std::fs::write(dst.media_path(&new_id, true), crypto::encrypt(&dst.media_key, &t)?)?;
    }
    dst.media_insert(&new_id, dst_conv, kind, name, mime, full.len() as i64)?;
    Ok(new_id)
}

static HTTP: once_cell::sync::Lazy<reqwest::Client> = once_cell::sync::Lazy::new(|| {
    reqwest::Client::builder()
        .user_agent(crate::protocol::zalo::client::USER_AGENT)
        .connect_timeout(std::time::Duration::from_secs(10))
        .timeout(std::time::Duration::from_secs(120))
        .build()
        .unwrap_or_default()
});

async fn download(url: &str) -> Result<Vec<u8>> {
    let r = HTTP.get(url).send().await?.error_for_status()?;
    if r.content_length().unwrap_or(0) > MAX_FILE {
        return Err(anyhow!("Tệp quá lớn"));
    }
    Ok(r.bytes().await?.to_vec())
}

async fn download_chunked(key: &[u8; 32], url: &str, dst: &std::path::Path) -> Result<u64> {
    use std::io::Write;
    let mut r = HTTP.get(url).timeout(std::time::Duration::from_secs(3600)).send().await?.error_for_status()?;
    let tmp = dst.with_extension("part");
    let mut out = std::io::BufWriter::new(std::fs::File::create(&tmp)?);
    out.write_all(MAGIC)?;
    let mut buf: Vec<u8> = Vec::with_capacity(PIECE);
    let mut total = 0u64;
    let flush = |buf: &mut Vec<u8>, out: &mut std::io::BufWriter<std::fs::File>| -> Result<()> {
        let enc = crypto::encrypt(key, buf)?;
        out.write_all(&(enc.len() as u32).to_le_bytes())?;
        out.write_all(&enc)?;
        buf.clear();
        Ok(())
    };
    while let Some(c) = r.chunk().await? {
        total += c.len() as u64;
        if total > MAX_FILE {
            drop(out);
            let _ = std::fs::remove_file(&tmp);
            return Err(anyhow!("Tệp quá lớn"));
        }
        let mut rest: &[u8] = &c;
        while !rest.is_empty() {
            let take = (PIECE - buf.len()).min(rest.len());
            buf.extend_from_slice(&rest[..take]);
            rest = &rest[take..];
            if buf.len() == PIECE {
                flush(&mut buf, &mut out)?;
            }
        }
    }
    if !buf.is_empty() {
        flush(&mut buf, &mut out)?;
    }
    out.flush()?;
    drop(out);
    std::fs::rename(&tmp, dst)?;
    Ok(total)
}

/// Make sure a remote media object is in the encrypted cache, downloading it
/// (and its thumbnail) if needed. Local media is returned untouched.
/// One download per media file at a time (a chat often asks for the same thumbnail repeatedly).
static INFLIGHT: once_cell::sync::Lazy<parking_lot::Mutex<std::collections::HashMap<String, std::sync::Arc<tokio::sync::Mutex<()>>>>> =
    once_cell::sync::Lazy::new(Default::default);

async fn download_timeout(url: &str, secs: u64) -> Result<Vec<u8>> {
    let r = HTTP.get(url).timeout(std::time::Duration::from_secs(secs)).send().await?.error_for_status()?;
    if r.content_length().unwrap_or(0) > MAX_FILE {
        return Err(anyhow!("Tệp quá lớn"));
    }
    Ok(r.bytes().await?.to_vec())
}

fn looks_like_image(b: &[u8]) -> bool {
    image::load_from_memory(b).is_ok()
}
async fn download_first_image(urls: &[String], secs: u64) -> Result<Vec<u8>> {
    let mut last: Option<anyhow::Error> = None;
    for u in urls {
        match download_timeout(u, secs).await {
            Ok(b) if !b.is_empty() && looks_like_image(&b) => return Ok(b),
            Ok(_) => last = Some(anyhow!("ảnh không đọc được (định dạng lạ/hết hạn)")),
            Err(e) => last = Some(e),
        }
    }
    Err(last.unwrap_or_else(|| anyhow!("không có URL ảnh")))
}

pub async fn fetch_remote(db: &AccountDb, id: &str, thumb: bool) -> Result<()> {
    let wanted = db.media_path(id, thumb);
    // Evict a cached file that is not a decodable image (expired-CDN error page or
    // JPEG-XL variant cached by older builds) so it can be fetched again.
    let mime0 = db.media_info(id).map(|(_, m)| m).unwrap_or_default();
    if mime0.starts_with("image/") || mime0.is_empty() {
        for p in [db.media_path(id, false), db.media_path(id, true)] {
            if p.exists() {
                if let Ok(b) = read(db, id, p == db.media_path(id, true)) {
                    if !b.is_empty() && !looks_like_image(&b) { let _ = std::fs::remove_file(&p); }
                }
            }
        }
    }
    // A thumbnail request is also served by an already downloaded full image.
    if wanted.exists() || db.media_path(id, false).exists() {
        return Ok(());
    }
    let gate = {
        let mut m = INFLIGHT.lock();
        if m.len() > 2000 {
            m.retain(|_, v| std::sync::Arc::strong_count(v) > 1);
        }
        m.entry(format!("{id}/{thumb}")).or_default().clone()
    };
    let _g = gate.lock().await;
    // Another caller may have finished it while we waited.
    if db.media_path(id, thumb).exists() || (!thumb && db.media_path(id, false).exists()) {
        return Ok(());
    }
    let Some((url, thumb_url)) = db.media_urls(id) else { return Ok(()) };
    let mut candidates: Vec<String> = Vec::new();
    for u in db.media_alt_urls(id) { if !candidates.contains(&u) { candidates.push(u); } }
    if !candidates.contains(&url) { candidates.insert(0, url.clone()); }
    if thumb && !thumb_url.is_empty() {
        let mut tc = vec![thumb_url.clone()];
        for u in candidates.iter().rev() { if !tc.contains(u) { tc.push(u.clone()); } }
        for attempt in 0..2 {
            match download_first_image(&tc, if attempt == 0 { 15 } else { 30 }).await {
                Ok(b) if !b.is_empty() => {
                    std::fs::write(db.media_path(id, true), crypto::encrypt(&db.media_key, &b)?)?;
                    db.media_cached(id, b.len() as i64)?;
                    return Ok(());
                }
                _ => {}
            }
        }
    }
    let is_image = db.media_info(id).map(|(_, mime)| mime.starts_with("image/") || mime.is_empty()).unwrap_or(true);
    if thumb && is_image {
        // Thumbnail of a picture without a server thumbnail: fetch the picture once (no HEAD round trip).
        let full = match download_first_image(&candidates, 30).await {
            Ok(b) => b,
            Err(_) => download_first_image(&candidates, 60).await?,
        };
        std::fs::write(db.media_path(id, false), crypto::encrypt(&db.media_key, &full)?)?;
        if let Ok(img) = image::load_from_memory(&full) {
            if let Ok(t) = encode_jpeg(&fit(img, THUMB_SIDE), 85) {
                std::fs::write(db.media_path(id, true), crypto::encrypt(&db.media_key, &t)?)?;
            }
        }
        db.media_cached(id, full.len() as i64)?;
        return Ok(());
    }
    if thumb {
        // Video/file without a thumbnail: never pull the whole file just for a preview.
        return Err(anyhow!("không có ảnh xem trước"));
    }
    // Big remote files (videos) are streamed into the chunked format.
    let head_len = HTTP.head(&url).send().await.ok().and_then(|r| r.content_length()).unwrap_or(0);
    if head_len > CHUNKED_FROM {
        if head_len > MAX_FILE {
            return Err(anyhow!("Tệp quá lớn"));
        }
        let size = download_chunked(&db.media_key, &url, &db.media_path(id, false)).await?;
        db.media_cached(id, size as i64)?;
        return Ok(());
    }
    let full = if is_image { download_first_image(&candidates, 60).await? } else { download(&url).await? };
    std::fs::write(db.media_path(id, false), crypto::encrypt(&db.media_key, &full)?)?;
    if thumb {
        // Build a local thumbnail for images when the server gave none.
        if let Ok(img) = image::load_from_memory(&full) {
            if let Ok(t) = encode_jpeg(&fit(img, THUMB_SIDE), 85) {
                std::fs::write(db.media_path(id, true), crypto::encrypt(&db.media_key, &t)?)?;
            }
        }
    }
    db.media_cached(id, full.len() as i64)?;
    Ok(())
}

const AVATAR_SIDE: u32 = 384;

/// Only Zalo CDN avatar hosts are fetched (no arbitrary URLs from message content).
fn avatar_host_ok(url: &str) -> bool {
    let Ok(u) = reqwest::Url::parse(url) else { return false };
    if u.scheme() != "https" {
        return false;
    }
    let h = u.host_str().unwrap_or("");
    ["zadn.vn", "zdn.vn", "zalo.me", "zaloapp.com"].iter().any(|d| h == *d || h.ends_with(&format!(".{d}")))
}

/// Avatar for an URL: small JPEG kept in the account's encrypted media cache.
pub async fn avatar(db: &AccountDb, url: &str) -> Result<Vec<u8>> {
    use md5::{Digest, Md5};
    if !avatar_host_ok(url) {
        return Err(anyhow!("avatar host not allowed"));
    }
    let id = format!("av2_{}", hex::encode(Md5::digest(url.as_bytes())));
    let p = db.media_path(&id, true);
    if let Ok(d) = std::fs::read(&p) {
        if let Ok(b) = crypto::decrypt(&db.media_key, &d) {
            return Ok(b);
        }
    }
    // The URL Zalo hands out is usually the 120px variant: fetch a bigger CDN
    // variant first so list/profile avatars stay sharp on high-density screens.
    let mut raw = Vec::new();
    for cand in avatar_candidates(url) {
        if let Ok(b) = download(&cand).await {
            if let Ok(img) = image::load_from_memory(&b) {
                let side = img.width().max(img.height());
                if raw.is_empty() || side >= 384 {
                    raw = b;
                }
                if side >= 384 {
                    break;
                }
            }
        }
    }
    if raw.is_empty() {
        raw = download(url).await?;
    }
    let small = match image::load_from_memory(&raw) {
        // Stickers keep their transparency.
        Ok(img) if url.contains("/emoticon/") => {
            let mut out = std::io::Cursor::new(Vec::new());
            fit(img, 160).write_to(&mut out, image::ImageFormat::Png)?;
            out.into_inner()
        }
        Ok(img) => encode_jpeg(&fit(img, AVATAR_SIDE), 90)?,
        Err(_) => return Err(anyhow!("avatar decode failed")),
    };
    std::fs::write(&p, crypto::encrypt(&db.media_key, &small)?)?;
    Ok(small)
}

/// Bigger variants of a Zalo avatar URL ("s120-ava…/…/120/x.jpg" -> 640/original), best first.
pub fn avatar_candidates(url: &str) -> Vec<String> {
    let mut out = Vec::new();
    let Ok(u) = reqwest::Url::parse(url) else { return vec![url.to_string()] };
    let host = u.host_str().unwrap_or("").to_string();
    let small = host.split('-').next().filter(|p| p.len() > 1 && p.starts_with('s') && p[1..].chars().all(|c| c.is_ascii_digit())).map(String::from);
    if let Some(sz) = &small {
        let n = &sz[1..];
        for big in ["1080", "960", "720", "640", "480", "240"] {
            let mut v = u.clone();
            let _ = v.set_host(Some(&host.replacen(sz.as_str(), &format!("s{big}"), 1)));
            let path = v.path().replace(&format!("/{n}/"), &format!("/{big}/"));
            v.set_path(&path);
            out.push(v.to_string());
        }
    }
    // Host without the sNNN- prefix (group avatars): still try a bigger path segment.
    if small.is_none() {
        for n in ["120", "240"] {
            if u.path().contains(&format!("/{n}/")) {
                for big in ["1080", "720", "640", "480"] {
                    let mut v = u.clone();
                    v.set_path(&u.path().replace(&format!("/{n}/"), &format!("/{big}/")));
                    out.push(v.to_string());
                }
                break;
            }
        }
    }
    out.push(url.to_string());
    out.dedup();
    out
}

/// Full-size avatar to a file (viewer/download). Tries bigger CDN variants first.
pub async fn avatar_full(url: &str, dest: &std::path::Path) -> Result<()> {
    if !avatar_host_ok(url) {
        return Err(anyhow!("Ảnh đại diện không hợp lệ"));
    }
    // Sharpest possible: try every CDN size variant (and the bare original),
    // keep the one with the most pixels — never settle for the 120px thumb.
    let mut cands = avatar_candidates(url);
    if let Ok(mut u) = reqwest::Url::parse(url) {
        u.set_query(None);
        let bare = u.to_string();
        if !cands.contains(&bare) { cands.push(bare); }
    }
    let mut best: Option<(u64, Vec<u8>)> = None;
    for cand in cands {
        if let Ok(b) = download(&cand).await {
            if let Ok(img) = image::load_from_memory(&b) {
                let px = img.width() as u64 * img.height() as u64;
                if best.as_ref().map(|(s, _)| px > *s).unwrap_or(true) {
                    best = Some((px, b));
                }
            }
        }
    }
    let (_, b) = best.ok_or_else(|| anyhow!("Không tải được ảnh đại diện"))?;
    std::fs::write(dest, b)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn original_png_and_document_preserve_every_byte() -> anyhow::Result<()> {
        let dir = std::env::temp_dir().join(crate::crypto::random_id("zaleha_media_test_"));
        let db = super::AccountDb::open(&dir,"demo",&"44".repeat(32))?;
        let src = dir.join("original.png");
        image::RgbImage::from_fn(2400,32, |x,y| image::Rgb([(x%256) as u8,y as u8,173])).save(&src)?;
        let bytes = std::fs::read(&src)?;
        let original = super::store_image_q(&db,"u_test",&bytes,true)?;
        let hd = super::store_image_q(&db,"u_test",&bytes,false)?;
        assert_eq!((original.width,hd.width),(2400,2048));
        let decoded = image::load_from_memory(&super::read(&db,&hd.id,false)?)?;
        assert_eq!((decoded.width(),decoded.height()),(hd.width,hd.height));
        assert_eq!(super::read(&db,&original.id,false)?,bytes);
        let doc = super::store_file(&db,"u_test",crate::protocol::kind::FILE,src.to_str().unwrap(),"original.png","image/png")?;
        let exported = dir.join("export.png");
        super::export_to(&db,&doc.id,exported.to_str().unwrap())?;
        assert_eq!(std::fs::read(exported)?,bytes);
        drop(db);
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn avatar_variants() {
        let v = super::avatar_candidates("https://s120-ava-talk.zadn.vn/1/2/3/4/5/120/abc.jpg");
        assert_eq!(v[0], "https://s1080-ava-talk.zadn.vn/1/2/3/4/5/1080/abc.jpg");
        assert_eq!(v.last().unwrap(), "https://s120-ava-talk.zadn.vn/1/2/3/4/5/120/abc.jpg");
        assert_eq!(super::avatar_candidates("https://ava-grp-talk.zadn.vn/x.jpg").len(), 1);
    }

    #[test]
    fn avatar_hosts() {
        assert!(super::avatar_host_ok("https://s120-ava-talk.zadn.vn/a/b.jpg"));
        assert!(super::avatar_host_ok("https://ava-grp-talk.zadn.vn/x.jpg"));
        assert!(!super::avatar_host_ok("http://s120-ava-talk.zadn.vn/a.jpg"));
        assert!(!super::avatar_host_ok("https://evil.com/zadn.vn.jpg"));
        assert!(!super::avatar_host_ok("https://zadn.vn.evil.com/a.jpg"));
    }
}
