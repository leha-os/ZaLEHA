//! QR rendering for the login screen (module matrix the UI draws) and QR scanning
//! (decode a photo/screenshot, then classify the content into an action).

use anyhow::{anyhow, Result};
use image::{DynamicImage, ImageReader};
use qrcode::{Color, EcLevel, QrCode};
use serde_json::{json, Value};

pub fn matrix(payload: &str) -> Result<Value> {
    let code = QrCode::with_error_correction_level(payload.as_bytes(), EcLevel::M)?;
    let size = code.width();
    let bits: String = code
        .to_colors()
        .iter()
        .map(|c| if *c == Color::Dark { '1' } else { '0' })
        .collect();
    Ok(json!({ "size": size, "bits": bits }))
}


/// Decode the first QR code found in an image file.
pub fn decode_file(path: &str) -> Result<String> {
    let img = ImageReader::open(path)?.with_guessed_format()?.decode()?;
    decode(&img)
}

pub fn decode(img: &DynamicImage) -> Result<String> {
    // Try full size, then smaller copies (big photos of a screen decode better downscaled).
    let mut tries = vec![img.clone()];
    for side in [1600u32, 1000, 700] {
        if img.width().max(img.height()) > side {
            tries.push(img.resize(side, side, image::imageops::FilterType::Triangle));
        }
    }
    for im in tries {
        let g = im.to_luma8();
        let mut p = rqrr::PreparedImage::prepare_from_greyscale(g.width() as usize, g.height() as usize, |x, y| g.get_pixel(x as u32, y as u32).0[0]);
        for grid in p.detect_grids() {
            if let Ok((_, content)) = grid.decode() {
                if !content.trim().is_empty() {
                    return Ok(content);
                }
            }
        }
    }
    Err(anyhow!("Không tìm thấy mã QR trong ảnh — chụp gần, rõ nét và đủ sáng hơn"))
}

/// Phone number (VN) found in a QR text or a zalo.me/<phone> link.
fn phone_of(text: &str) -> Option<String> {
    let t = text.trim();
    let tail = t.rsplit('/').next().unwrap_or(t).split('?').next().unwrap_or("");
    let digits: String = tail.chars().filter(|c| c.is_ascii_digit() || *c == '+').collect();
    if digits.len() != tail.trim().len() {
        return None;
    }
    let d = digits.trim_start_matches('+');
    let d = if let Some(r) = d.strip_prefix("84") { format!("0{}", r) } else { d.to_string() };
    (d.starts_with('0') && (10..=11).contains(&d.len())).then_some(d)
}

/// What a scanned QR means for the user.
pub fn classify(text: &str) -> Value {
    let t = text.trim();
    let low = t.to_lowercase();
    if low.contains("zalo.me/g/") || low.contains("zalo.me/group") {
        return json!({"kind": "group_link", "text": t});
    }
    if low.contains("id.zalo.me") || low.contains("chat.zalo.me") && low.contains("qr") || low.starts_with("zalo://login") {
        return json!({"kind": "login", "text": t});
    }
    if let Some(p) = phone_of(t) {
        return json!({"kind": "phone", "phone": p, "text": t});
    }
    if low.contains("zalo.me/") {
        return json!({"kind": "zalo_link", "text": t});
    }
    if low.starts_with("http://") || low.starts_with("https://") {
        return json!({"kind": "url", "text": t});
    }
    json!({"kind": "text", "text": t})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies() {
        assert_eq!(classify("https://zalo.me/0901234567")["phone"], "0901234567");
        assert_eq!(classify("84901234567")["phone"], "0901234567");
        assert_eq!(classify("https://zalo.me/g/abcxyz")["kind"], "group_link");
        assert_eq!(classify("https://example.com")["kind"], "url");
        assert_eq!(classify("xin chào")["kind"], "text");
    }

    #[test]
    fn decodes_generated_qr() {
        let code = QrCode::new("https://zalo.me/0901234567").unwrap();
        let w = code.width() as u32;
        let scale = 8;
        let colors = code.to_colors();
        let img = image::GrayImage::from_fn((w + 8) * scale, (w + 8) * scale, |x, y| {
            let (mx, my) = ((x / scale) as i64 - 4, (y / scale) as i64 - 4);
            let dark = mx >= 0 && my >= 0 && mx < w as i64 && my < w as i64 && colors[(my as u32 * w + mx as u32) as usize] == Color::Dark;
            image::Luma([if dark { 0 } else { 255 }])
        });
        assert_eq!(decode(&DynamicImage::ImageLuma8(img)).unwrap(), "https://zalo.me/0901234567");
        assert!(decode(&DynamicImage::new_luma8(200, 200)).is_err());
    }
}
