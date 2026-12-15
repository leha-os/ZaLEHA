//! Vietnamese-aware text folding used for diacritic-insensitive search.

use unicode_normalization::char::is_combining_mark;
use unicode_normalization::UnicodeNormalization;

/// Lowercase and strip all diacritics ("Đặng Thị Ánh" -> "dang thi anh").
pub fn fold(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for c in input.nfd() {
        if is_combining_mark(c) {
            continue;
        }
        match c {
            'đ' | 'Đ' => out.push('d'),
            _ => out.extend(c.to_lowercase()),
        }
    }
    out
}

/// Build an FTS5 MATCH expression: every token must match as a prefix.
pub fn fts_query(input: &str) -> Option<String> {
    let folded = fold(input);
    let tokens: Vec<String> = folded
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(|t| format!("\"{}\"*", t))
        .collect();
    if tokens.is_empty() {
        None
    } else {
        Some(tokens.join(" "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn folds_vietnamese() {
        assert_eq!(fold("Đặng Thị Ánh Tuyết"), "dang thi anh tuyet");
        assert_eq!(fold("Hôm nay trời đẹp quá!"), "hom nay troi dep qua!");
        assert_eq!(fts_query("trời Đẹp").unwrap(), "\"troi\"* \"dep\"*");
    }
}
