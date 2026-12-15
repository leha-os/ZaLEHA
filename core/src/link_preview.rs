//! Link previews: fetch <title>/og tags with strict size and time limits.

use serde_json::{json, Value};
use std::time::Duration;

fn meta(html: &str, key: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let needle = format!("property=\"{}\"", key);
    let pos = lower.find(&needle).or_else(|| lower.find(&format!("name=\"{}\"", key)))?;
    let tag_start = lower[..pos].rfind('<')?;
    let tag_end = pos + lower[pos..].find('>')?;
    let tag = &html[tag_start..tag_end];
    let c = tag.to_ascii_lowercase().find("content=\"")? + 9;
    let end = tag[c..].find('"')?;
    Some(decode(&tag[c..c + end]))
}

fn decode(s: &str) -> String {
    s.replace("&amp;", "&").replace("&quot;", "\"").replace("&#39;", "'").replace("&lt;", "<").replace("&gt;", ">").trim().to_string()
}

pub async fn fetch(url: &str) -> Option<Value> {
    let client = reqwest::Client::builder().timeout(Duration::from_secs(6)).build().ok()?;
    let resp = client.get(url).header("User-Agent", "Mozilla/5.0 (Linux; Android) ZaLEHA").send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let ct = resp.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    if !ct.contains("text/html") {
        return None;
    }
    let bytes = resp.bytes().await.ok()?;
    let html = String::from_utf8_lossy(&bytes[..bytes.len().min(256 * 1024)]).to_string();
    let title = meta(&html, "og:title").or_else(|| {
        let l = html.to_ascii_lowercase();
        let s = l.find("<title")?;
        let s = s + l[s..].find('>')? + 1;
        let e = s + l[s..].find("</title>")?;
        Some(decode(&html[s..e]))
    })?;
    let image = meta(&html, "og:image").unwrap_or_default();
    let desc = meta(&html, "og:description").or_else(|| meta(&html, "description")).unwrap_or_default();
    let host = url.split("//").nth(1).and_then(|r| r.split('/').next()).unwrap_or("").to_string();
    Some(json!({ "url": url, "title": title.chars().take(140).collect::<String>(), "desc": desc.chars().take(200).collect::<String>(), "host": host, "image": image }))
}
