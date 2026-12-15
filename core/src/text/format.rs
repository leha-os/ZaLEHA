//! Lightweight rich-text markup used by the composer.
//!
//! Syntax (all optional, nesting allowed):
//!   *bold*  _italic_  __underline__  ~strike~  `code`  {red:colored}  "> " quote line
//! Links (http/https/www.) are detected automatically.
//! Output offsets are UTF-16 code units so the UI layer can apply them directly.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Span {
    pub s: usize,
    pub e: usize,
    pub t: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub v: Option<String>,
}

pub const COLORS: &[&str] = &["red", "orange", "yellow", "green", "blue", "purple", "pink", "gray"];
/// Text size markers: {big:...} / {small:...}
pub const SIZES: &[&str] = &["big", "small"];

struct Out {
    text: String,
    len16: usize,
    spans: Vec<Span>,
}

impl Out {
    fn push(&mut self, c: char) {
        self.text.push(c);
        self.len16 += c.len_utf16();
    }
}

/// Parse markup into plain text plus style spans.
pub fn parse(input: &str) -> (String, Vec<Span>) {
    let mut out = Out { text: String::with_capacity(input.len()), len16: 0, spans: Vec::new() };
    for (i, line) in input.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        let (is_quote, body) = match line.strip_prefix("> ") {
            Some(rest) => (true, rest),
            None => (false, line),
        };
        let start = out.len16;
        let chars: Vec<char> = body.chars().collect();
        parse_inline(&chars, &mut out);
        if is_quote {
            out.spans.push(Span { s: start, e: out.len16, t: "quote".into(), v: None });
        }
    }
    detect_links(&mut out);
    out.spans.sort_by_key(|s| (s.s, std::cmp::Reverse(s.e)));
    (out.text, out.spans)
}

fn find_close(chars: &[char], from: usize, marker: &[char]) -> Option<usize> {
    let mut j = from;
    while j + marker.len() <= chars.len() {
        if chars[j] == '\n' {
            return None;
        }
        if &chars[j..j + marker.len()] == marker && j > from {
            // Avoid treating "__" as two italic markers.
            if marker == ['_'] && j + 1 < chars.len() && chars[j + 1] == '_' {
                j += 2;
                continue;
            }
            return Some(j);
        }
        j += 1;
    }
    None
}

/// Matching `}` for a `{name:` opened just before `from` (nesting-aware, same line, may be empty).
fn find_brace(chars: &[char], from: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (j, &c) in chars.iter().enumerate().skip(from) {
        match c {
            '\n' => return None,
            '{' => depth += 1,
            '}' if depth == 0 => return Some(j),
            '}' => depth -= 1,
            _ => {}
        }
    }
    None
}

fn is_boundary(chars: &[char], i: usize) -> bool {
    i == 0 || !chars[i - 1].is_alphanumeric()
}

fn parse_inline(chars: &[char], out: &mut Out) {
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        // Code: literal content, no nesting.
        if c == '`' {
            if let Some(end) = find_close(chars, i + 1, &['`']) {
                let s = out.len16;
                for &ch in &chars[i + 1..end] {
                    out.push(ch);
                }
                out.spans.push(Span { s, e: out.len16, t: "code".into(), v: None });
                i = end + 1;
                continue;
            }
        }
        // Color: {name:content}
        if c == '{' {
            if let Some(colon) = chars[i + 1..].iter().take(8).position(|&x| x == ':') {
                let name: String = chars[i + 1..i + 1 + colon].iter().collect();
                if COLORS.contains(&name.as_str()) || SIZES.contains(&name.as_str()) {
                    let content_start = i + 2 + colon;
                    if let Some(end) = find_brace(chars, content_start) {
                        let s = out.len16;
                        parse_inline(&chars[content_start..end], out);
                        if SIZES.contains(&name.as_str()) {
                            out.spans.push(Span { s, e: out.len16, t: name, v: None });
                        } else {
                            out.spans.push(Span { s, e: out.len16, t: "color".into(), v: Some(name) });
                        }
                        i = end + 1;
                        continue;
                    }
                }
            }
        }
        let marker: Option<(&[char], &str)> = if c == '_' && i + 1 < chars.len() && chars[i + 1] == '_' {
            Some((&['_', '_'], "u"))
        } else if c == '*' {
            Some((&['*'], "b"))
        } else if c == '_' {
            Some((&['_'], "i"))
        } else if c == '~' {
            Some((&['~'], "s"))
        } else {
            None
        };
        if let Some((m, t)) = marker {
            if is_boundary(chars, i) {
                let from = i + m.len();
                if from < chars.len() && !chars[from].is_whitespace() {
                    if let Some(end) = find_close(chars, from, m) {
                        let s = out.len16;
                        parse_inline(&chars[from..end], out);
                        out.spans.push(Span { s, e: out.len16, t: t.into(), v: None });
                        i = end + m.len();
                        continue;
                    }
                }
            }
        }
        out.push(c);
        i += 1;
    }
}

fn detect_links(out: &mut Out) {
    let text = &out.text;
    let mut pos16 = 0usize;
    let mut idx = 0usize;
    let bytes = text.as_bytes();
    while idx < text.len() {
        let rest = &text[idx..];
        let starts = rest.starts_with("https://") || rest.starts_with("http://") || rest.starts_with("www.");
        let prev_ok = idx == 0 || !text[..idx].chars().last().map(|c| c.is_alphanumeric()).unwrap_or(false);
        if starts && prev_ok {
            let end_rel = rest.find(|c: char| c.is_whitespace()).unwrap_or(rest.len());
            let mut url = &rest[..end_rel];
            url = url.trim_end_matches(|c| matches!(c, '.' | ',' | ')' | '!' | '?' | ';' | ':'));
            let len16: usize = url.chars().map(|c| c.len_utf16()).sum();
            let href = if url.starts_with("www.") { format!("https://{}", url) } else { url.to_string() };
            out.spans.push(Span { s: pos16, e: pos16 + len16, t: "link".into(), v: Some(href) });
            pos16 += len16;
            idx += url.len();
            continue;
        }
        let ch = rest.chars().next().unwrap();
        pos16 += ch.len_utf16();
        idx += ch.len_utf8();
        let _ = bytes;
    }
}

/// First link in the text, if any (used for link previews).
pub fn first_link(spans: &[Span]) -> Option<String> {
    spans.iter().find(|s| s.t == "link").and_then(|s| s.v.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_markup() {
        let (t, s) = parse("*Chào* _bạn_ __nhé__ ~xoá~ `x=1` {red:đỏ}");
        assert_eq!(t, "Chào bạn nhé xoá x=1 đỏ");
        let types: Vec<&str> = s.iter().map(|x| x.t.as_str()).collect();
        assert_eq!(types, vec!["b", "i", "u", "s", "code", "color"]);
        let (t, s) = parse("> trích dẫn\nxem https://example.com/a.");
        assert_eq!(t, "trích dẫn\nxem https://example.com/a.");
        assert!(s.iter().any(|x| x.t == "quote"));
        assert_eq!(first_link(&s).unwrap(), "https://example.com/a");
        let (t, _) = parse("snake_case_name stays");
        assert_eq!(t, "snake_case_name stays");
    }

    #[test]
    fn nested_and_empty_tags() {
        let (t, sp) = parse("{small:{big:}}x");
        assert_eq!(t, "x");
        let (t, sp2) = parse("{red:a {big:b} c}");
        assert_eq!(t, "a b c");
        assert!(sp2.iter().any(|s| s.t == "big" && s.s == 2 && s.e == 3));
        assert!(sp2.iter().any(|s| s.t == "color" && s.s == 0 && s.e == 5));
        let _ = sp;
    }
}
