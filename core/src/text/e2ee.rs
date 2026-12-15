//! Zalo end-to-end encrypted chats: the server only relays Signal-protocol ciphertext
//! (base64 of a WhisperMessage / PreKeyWhisperMessage, version byte 0x33). Those can only be
//! read on the devices that hold the chat keys, so show a clear note instead of the raw text.

use base64::Engine;

pub const PLACEHOLDER: &str = "🔒 Tin nhắn mã hoá đầu cuối — chỉ đọc được trên điện thoại/máy đã bật mã hoá cho cuộc trò chuyện này.";

pub fn is_ciphertext(body: &str) -> bool {
    let t = body.trim();
    if t.len() < 40 || t.len() > 20_000 || t.chars().any(|c| !(c.is_ascii_alphanumeric() || c == '+' || c == '/' || c == '=')) {
        return false;
    }
    let Ok(b) = base64::engine::general_purpose::STANDARD.decode(t) else { return false };
    b.len() >= 30 && (b[0] == 2 || b[0] == 3) && b[1] == 0x33
}

/// The text to show for a message body (placeholder for ciphertext).
pub fn display(body: &str) -> Option<&'static str> {
    is_ciphertext(body).then_some(PLACEHOLDER)
}

#[cfg(test)]
mod tests {
    #[test]
    fn detects_signal_ciphertext() {
        assert!(super::is_ciphertext("AjMKIQU2RS2H640WOF2q7nM/+ymldsDGZ2rZqUIAv1VHLnP3OxBXGAYiILHRyaxO3BWl2HADk5+7YMUEmpKx9rQK21dISP/kGtZ1c+aR8/agETc="));
        assert!(!super::is_ciphertext("Xin chào bạn, mai gọi lại nhé"));
        assert!(!super::is_ciphertext("aGVsbG8gd29ybGQgaGVsbG8gd29ybGQgaGVsbG8gd29ybGQ="));
    }
}
