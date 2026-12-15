pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Accept only 64 hex chars as raw SQLCipher keys (prevents PRAGMA injection).
pub fn valid_key_hex(k: &str) -> bool {
    k.len() == 64 && k.chars().all(|c| c.is_ascii_hexdigit())
}

/// Error text safe to show/log: no URLs with query (session material lives there),
/// no long hex/base64 blobs. Network failures become a short Vietnamese line.
pub fn safe_err(e: &str) -> String {
    let low = e.to_lowercase();
    if low.contains("error sending request") || low.contains("connection") || low.contains("dns") || low.contains("timed out") || low.contains("timeout") {
        return "Mất mạng hoặc Zalo không phản hồi — tự thử lại".into();
    }
    let mut out = String::new();
    for tok in e.split_whitespace() {
        if tok.starts_with("http://") || tok.starts_with("https://") || tok.contains("zcid") || tok.contains("signkey") || tok.contains("params=") {
            continue;
        }
        let clean: String = tok.chars().filter(|c| *c != '(' && *c != ')').collect();
        if clean.len() >= 32 && clean.chars().all(|c| c.is_ascii_hexdigit()) { continue; }
        if !out.is_empty() { out.push(' '); }
        out.push_str(&clean);
    }
    let out = out.trim().trim_matches(|c| c == ':' || c == ' ').to_string();
    if out.is_empty() { "Lỗi kết nối Zalo — tự thử lại".into() } else { out.chars().take(200).collect() }
}
