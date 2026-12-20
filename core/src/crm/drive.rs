//! Thiệp sinh nhật trên Google Drive: quét thư mục công khai (link chia sẻ),
//! file dạng "DD.MM - Ten.png" trong thư mục năm/tháng. Tới ngày tự tải đúng
//! thiệp của người đó. Khớp tên mờ: Bùi Thu Hiền = Bùi Thị Thu Hiền.

use crate::session::Session;
use anyhow::{anyhow, Result};
use serde_json::{json, Value};

pub fn folder_id(link: &str) -> String {
    let l = link.trim();
    if let Some(p) = l.find("/folders/") {
        return l[p + 9..].chars().take_while(|c| c.is_alphanumeric() || *c == '-' || *c == '_').collect();
    }
    if let Some(p) = l.find("id=") {
        return l[p + 3..].chars().take_while(|c| c.is_alphanumeric() || *c == '-' || *c == '_').collect();
    }
    l.to_string()
}

async fn list_folder(id: &str) -> Result<Vec<(String, String, bool)>> {
    let url = format!("https://drive.google.com/embeddedfolderview?id={}#list", id);
    let html = reqwest::Client::builder().timeout(std::time::Duration::from_secs(30)).build()?
        .get(&url).header("User-Agent", "Mozilla/5.0").send().await?.text().await?;
    let mut out = Vec::new();
    for part in html.split("flip-entry\" id=\"entry-").skip(1) {
        let fid: String = part.chars().take_while(|c| c.is_alphanumeric() || *c == '-' || *c == '_').collect();
        let is_folder = part.contains("/drive/folders/");
        if let Some(tp) = part.find("flip-entry-title\">") {
            let rest = &part[tp + 18..];
            if let Some(end) = rest.find('<') {
                out.push((fid, rest[..end].trim().to_string(), is_folder));
            }
        }
    }
    Ok(out)
}

async fn scan_async(root: &str) -> Result<Vec<Value>> {
    let mut files = Vec::new();
    let mut stack = vec![(root.to_string(), String::new(), 0usize)];
    while let Some((id, path, depth)) = stack.pop() {
        if depth > 3 { continue; }
        for (fid, name, is_folder) in list_folder(&id).await? {
            let p = if path.is_empty() { name.clone() } else { format!("{}/{}", path, name) };
            if is_folder {
                stack.push((fid, p, depth + 1));
            } else if name.to_lowercase().ends_with(".png") || name.to_lowercase().ends_with(".jpg")
                || name.to_lowercase().ends_with(".jpeg") || name.to_lowercase().ends_with(".webp") {
                files.push(json!({"id": fid, "name": name, "path": p}));
            }
        }
        if files.len() > 2000 { break; }
    }
    Ok(files)
}

/// Quét Drive, lưu chỉ mục, nhập người từ tên file vào lịch sinh nhật.
pub fn scan(s: &Session, link: &str) -> Result<Value> {
    let root = folder_id(link);
    if root.is_empty() { return Err(anyhow!("Dán link thư mục Drive trước")); }
    let files = crate::api::core()?.rt.block_on(scan_async(&root))?;
    if files.is_empty() {
        return Err(anyhow!("Không thấy ảnh nào — thư mục Drive phải chia sẻ 'Bất kỳ ai có liên kết'"));
    }
    s.db.kv_set("bday_drive_index", &json!({"at": crate::util::now_ms(), "files": files}).to_string())?;
    // Nhập người: "DD.MM - Ten.png" -> lịch sinh nhật dd/mm.
    let mut rows = Vec::new();
    for f in &files {
        if let Some((d, m, name)) = parse_filename(f["name"].as_str().unwrap_or("")) {
            rows.push(json!({"name": name, "birthday": format!("{:02}/{:02}", d, m)}));
        }
    }
    let imported = super::birthday::manual_save_many(s, &json!({"rows": rows}))?;
    Ok(json!({"files": files.len(), "people": imported, "sample": files.iter().take(5).map(|f| f["path"].clone()).collect::<Vec<_>>()}))
}

pub fn parse_filename(name: &str) -> Option<(u32, u32, String)> {
    let stem = name.rsplit('.').nth(1).unwrap_or(name);
    let (date, person) = stem.split_once('-')?;
    let date = date.trim().replace('.', "/");
    let (d, m, _) = super::parse_birthday(&date)?;
    let person = person.trim().to_string();
    if person.is_empty() { return None; }
    Some((d, m, person))
}

fn name_tokens(name: &str) -> Vec<String> {
    crate::text::normalize::fold(name).split_whitespace()
        .filter(|t| !["thi", "van", "mr", "ms", "mrs"].contains(t))
        .map(String::from).collect()
}

/// Tìm thiệp của 1 người: ưu tiên trùng ngày/tháng + tên khớp mờ.
pub fn find_card(s: &Session, person: &str, day: u32, month: u32) -> Option<Value> {
    let idx: Value = s.db.kv_get("bday_drive_index").and_then(|v| serde_json::from_str(&v).ok())?;
    let files = idx["files"].as_array()?;
    let want = name_tokens(person);
    let mut best: Option<(i32, Value)> = None;
    for f in files {
        let Some((d, m, fname)) = parse_filename(f["name"].as_str().unwrap_or("")) else { continue };
        let have = name_tokens(&fname);
        let common = want.iter().filter(|t| have.contains(t)).count() as i32;
        let mut score = common * 10;
        if d == day && m == month { score += 50; }
        if have == want { score += 30; }
        // Họ + tên cuối trùng là đủ nhận (Bùi Thu Hiền ~ Bùi Thị Thu Hiền).
        let first_last = want.first() == have.first() && want.last() == have.last();
        if first_last && common >= 2 && score >= 70 {
            if best.as_ref().map(|(b, _)| score > *b).unwrap_or(true) {
                best = Some((score, f.clone()));
            }
        }
    }
    best.map(|(_, f)| f)
}

pub fn download(file_id: &str) -> Result<Vec<u8>> {
    let url = format!("https://drive.usercontent.google.com/download?id={}&export=download&confirm=t", file_id);
    let bytes = crate::api::core()?.rt.block_on(async {
        reqwest::Client::builder().timeout(std::time::Duration::from_secs(60)).build()?
            .get(&url).header("User-Agent", "Mozilla/5.0").send().await?
            .error_for_status()?.bytes().await
    })?;
    if bytes.len() < 1000 { return Err(anyhow!("Tải thiệp Drive lỗi ({} byte)", bytes.len())); }
    Ok(bytes.to_vec())
}
