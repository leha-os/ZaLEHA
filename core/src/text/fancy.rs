//! "Fancy" Unicode fonts (𝐛𝐨𝐥𝐝, 𝑖𝑡𝑎𝑙𝑖𝑐, 𝓈𝒸𝓇𝒾𝓅𝓉…) that show the same on every phone,
//! because the letters themselves are different code points. Vietnamese marks are
//! kept by decomposing (NFD) and re-attaching the combining marks.

use unicode_normalization::UnicodeNormalization;

pub struct Font {
    pub id: &'static str,
    pub name: &'static str,
}

pub const FONTS: &[Font] = &[
    Font { id: "bold", name: "Đậm" },
    Font { id: "italic", name: "Nghiêng" },
    Font { id: "bold_italic", name: "Đậm nghiêng" },
    Font { id: "sans_bold", name: "Đậm không chân" },
    Font { id: "sans_italic", name: "Nghiêng không chân" },
    Font { id: "sans_bold_italic", name: "Đậm nghiêng không chân" },
    Font { id: "script", name: "Viết tay" },
    Font { id: "fraktur", name: "Cổ điển" },
    Font { id: "double", name: "Viền đôi" },
    Font { id: "mono", name: "Đánh máy" },
    Font { id: "circled", name: "Vòng tròn" },
    Font { id: "squared", name: "Ô vuông" },
    Font { id: "small_caps", name: "Chữ hoa nhỏ" },
    Font { id: "wide", name: "Giãn rộng" },
    Font { id: "underline", name: "Gạch dưới" },
    Font { id: "strike", name: "Gạch ngang" },
];

fn off(c: char, upper: u32, lower: u32, digit: Option<u32>) -> Option<char> {
    let n = c as u32;
    let r = match c {
        'A'..='Z' => upper + (n - 'A' as u32),
        'a'..='z' => lower + (n - 'a' as u32),
        '0'..='9' => digit? + (n - '0' as u32),
        _ => return None,
    };
    char::from_u32(r)
}

const SMALL_CAPS: &str = "ᴀʙᴄᴅᴇꜰɢʜɪᴊᴋʟᴍɴᴏᴘǫʀꜱᴛᴜᴠᴡxʏᴢ";

fn map_char(font: &str, c: char) -> Option<char> {
    // Letters with a dedicated code point outside the math block.
    let special = |pairs: &[(char, char)]| pairs.iter().find(|(a, _)| *a == c).map(|(_, b)| *b);
    match font {
        "bold" => off(c, 0x1D400, 0x1D41A, Some(0x1D7CE)),
        "italic" => special(&[('h', 'ℎ')]).or_else(|| off(c, 0x1D434, 0x1D44E, None)),
        "bold_italic" => off(c, 0x1D468, 0x1D482, Some(0x1D7CE)),
        "sans_bold" => off(c, 0x1D5D4, 0x1D5EE, Some(0x1D7EC)),
        "sans_italic" => off(c, 0x1D608, 0x1D622, Some(0x1D7E2)),
        "sans_bold_italic" => off(c, 0x1D63C, 0x1D656, Some(0x1D7EC)),
        "script" => special(&[('B', 'ℬ'), ('E', 'ℰ'), ('F', 'ℱ'), ('H', 'ℋ'), ('I', 'ℐ'), ('L', 'ℒ'), ('M', 'ℳ'), ('R', 'ℛ'), ('e', 'ℯ'), ('g', 'ℊ'), ('o', 'ℴ')])
            .or_else(|| off(c, 0x1D49C, 0x1D4B6, None)),
        "fraktur" => special(&[('C', 'ℭ'), ('H', 'ℌ'), ('I', 'ℑ'), ('R', 'ℜ'), ('Z', 'ℨ')]).or_else(|| off(c, 0x1D504, 0x1D51E, None)),
        "double" => special(&[('C', 'ℂ'), ('H', 'ℍ'), ('N', 'ℕ'), ('P', 'ℙ'), ('Q', 'ℚ'), ('R', 'ℝ'), ('Z', 'ℤ')]).or_else(|| off(c, 0x1D538, 0x1D552, Some(0x1D7D8))),
        "mono" => off(c, 0x1D670, 0x1D68A, Some(0x1D7F6)),
        "circled" => match c {
            '0' => Some('⓪'),
            '1'..='9' => char::from_u32(0x2460 + (c as u32 - '1' as u32)),
            _ => off(c, 0x24B6, 0x24D0, None),
        },
        "squared" => match c {
            'a'..='z' | 'A'..='Z' => char::from_u32(0x1F130 + (c.to_ascii_uppercase() as u32 - 'A' as u32)),
            _ => None,
        },
        "small_caps" => match c {
            'a'..='z' => SMALL_CAPS.chars().nth((c as u32 - 'a' as u32) as usize),
            _ => None,
        },
        "wide" => match c {
            '!'..='~' => char::from_u32(0xFF01 + (c as u32 - '!' as u32)),
            ' ' => Some('\u{3000}'),
            _ => None,
        },
        _ => None,
    }
}

/// Undo any fancy font: map known code points back to plain ASCII (and recompose).
pub fn plain(text: &str) -> String {
    let mut back = std::collections::HashMap::new();
    for f in FONTS {
        for c in ('A'..='Z').chain('a'..='z').chain('0'..='9') {
            if let Some(m) = map_char(f.id, c) {
                back.entry(m).or_insert(c);
            }
        }
    }
    text.nfd()
        .filter(|c| *c != '\u{0332}' && *c != '\u{0336}')
        .map(|c| *back.get(&c).unwrap_or(&c))
        .collect::<String>()
        .nfc()
        .collect()
}

pub fn convert(text: &str, font: &str) -> String {
    let base = plain(text);
    match font {
        "plain" | "" => base,
        "underline" | "strike" => {
            let mark = if font == "underline" { '\u{0332}' } else { '\u{0336}' };
            let mut out = String::new();
            for c in base.chars() {
                out.push(c);
                if !c.is_whitespace() {
                    out.push(mark);
                }
            }
            out
        }
        _ => {
            let mut out = String::with_capacity(base.len() * 4);
            for c in base.nfd() {
                out.push(map_char(font, c).unwrap_or(c));
            }
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fonts_roundtrip() {
        assert_eq!(convert("Ab1", "bold"), "𝐀𝐛𝟏");
        assert_eq!(convert("he", "italic"), "ℎ𝑒");
        let v = convert("Việt Nam", "bold");
        assert!(v.contains('𝐕') && v.contains('\u{0323}'));
        assert_eq!(plain(&v), "Việt Nam");
        assert_eq!(convert("𝐀𝐛", "plain"), "Ab");
        assert_eq!(convert("ab", "underline"), "a\u{0332}b\u{0332}");
    }
}
