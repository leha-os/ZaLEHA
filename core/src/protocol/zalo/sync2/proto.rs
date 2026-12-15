//! Minimal protobuf decoder for Zalo's sync v2 chunks (conversation list and message batches).
//! 64-bit ids are kept as strings.

use anyhow::{anyhow, Result};
use serde_json::{json, Map, Value};

struct Reader<'a> {
    b: &'a [u8],
    p: usize,
}

impl<'a> Reader<'a> {
    fn varint(&mut self) -> Result<u64> {
        let mut r = 0u64;
        let mut s = 0;
        loop {
            let byte = *self.b.get(self.p).ok_or_else(|| anyhow!("sync: varint cụt"))?;
            self.p += 1;
            r |= ((byte & 0x7f) as u64) << s;
            if byte & 0x80 == 0 {
                return Ok(r);
            }
            s += 7;
            if s > 63 {
                return Err(anyhow!("sync: varint quá dài"));
            }
        }
    }
    fn bytes(&mut self) -> Result<&'a [u8]> {
        let n = self.varint()? as usize;
        let end = self.p.checked_add(n).filter(|e| *e <= self.b.len()).ok_or_else(|| anyhow!("sync: trường cụt"))?;
        let s = &self.b[self.p..end];
        self.p = end;
        Ok(s)
    }
    fn skip(&mut self, wt: u64) -> Result<()> {
        match wt {
            0 => {
                self.varint()?;
            }
            1 => self.p += 8,
            2 => {
                self.bytes()?;
            }
            5 => self.p += 4,
            _ => return Err(anyhow!("sync: wire type {wt}")),
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum K {
    Str,
    Num,
    Bool,
    U64,
    I64,
    I32,
    Msg(&'static [F]),
}

struct F(u32, &'static str, K, bool);

fn decode(fields: &'static [F], buf: &[u8]) -> Result<Value> {
    let mut r = Reader { b: buf, p: 0 };
    let mut out = Map::new();
    for f in fields {
        if f.3 {
            out.insert(f.1.into(), json!([]));
        }
    }
    while r.p < buf.len() {
        let tag = r.varint()?;
        let (num, wt) = ((tag >> 3) as u32, tag & 7);
        let Some(f) = fields.iter().find(|f| f.0 == num) else {
            r.skip(wt)?;
            continue;
        };
        let v = match f.2 {
            K::Msg(sub) => decode(sub, r.bytes()?)?,
            K::Str => {
                if wt != 2 {
                    r.skip(wt)?;
                    continue;
                }
                Value::String(String::from_utf8_lossy(r.bytes()?).into_owned())
            }
            k => {
                if wt != 0 {
                    r.skip(wt)?;
                    continue;
                }
                let raw = r.varint()?;
                match k {
                    K::Bool => json!(raw != 0),
                    K::U64 => json!(raw.to_string()),
                    K::I64 => json!((raw as i64).to_string()),
                    K::I32 => json!(raw as i64 as i32),
                    _ => json!(raw as i64),
                }
            }
        };
        if f.3 {
            if let Some(Value::Array(a)) = out.get_mut(f.1) {
                a.push(v);
            }
        } else {
            out.insert(f.1.into(), v);
        }
    }
    Ok(Value::Object(out))
}

const CONVERSATION: &[F] = &[
    F(1, "convId", K::Str, false),
    F(2, "convType", K::Num, false),
    F(3, "respondedByMe", K::Bool, false),
    F(4, "lastTs", K::Num, false),
    F(5, "lastGlobalId", K::U64, false),
    F(6, "lastClientId", K::U64, false),
];
const CONV_CHUNK: &[F] = &[F(1, "platform", K::Num, false), F(2, "conversations", K::Msg(CONVERSATION), true)];

const ATTACH: &[F] = &[
    F(1, "type", K::Str, false),
    F(2, "extInfo", K::Str, false),
    F(3, "action", K::Str, false),
    F(4, "params", K::Str, false),
    F(5, "title", K::Str, false),
    F(6, "href", K::Str, false),
    F(7, "thumb", K::Str, false),
    F(8, "description", K::Str, false),
    F(9, "catId", K::I32, false),
    F(10, "id", K::I32, false),
    F(11, "childNumber", K::I32, false),
    F(12, "remains", K::Str, false),
    F(13, "zinstantData", K::Str, false),
    F(14, "zinstantMsg", K::Str, false),
];
const MENTION: &[F] = &[F(1, "uid", K::Str, false), F(2, "pos", K::I32, false), F(3, "len", K::I32, false), F(4, "type", K::I32, false)];
const REFERENCE: &[F] = &[F(1, "type", K::I32, false), F(2, "data", K::Str, false)];
const QUOTE: &[F] = &[
    F(1, "attach", K::Str, false),
    F(2, "ownerId", K::Str, false),
    F(3, "ts", K::Num, false),
    F(4, "fromD", K::Str, false),
    F(5, "cliMsgId", K::U64, false),
    F(6, "globalMsgId", K::U64, false),
    F(7, "msg", K::Str, false),
    F(8, "cliMsgType", K::I32, false),
    F(9, "ttl", K::Num, false),
    F(10, "partialQuote", K::Str, false),
];
const PROPS: &[F] = &[F(1, "size", K::I32, false), F(2, "color", K::I32, false), F(3, "type", K::I32, false), F(4, "subType", K::I32, false), F(5, "ext", K::Str, false)];
const META: &[F] = &[
    F(1, "attachs", K::Msg(ATTACH), true),
    F(2, "mentions", K::Msg(MENTION), true),
    F(3, "reference", K::Msg(REFERENCE), false),
    F(4, "quote", K::Msg(QUOTE), false),
    F(5, "property", K::Msg(PROPS), false),
    F(6, "ttl", K::Num, false),
];
const MESSAGE: &[F] = &[
    F(1, "senderId", K::Str, false),
    F(2, "clientId", K::U64, false),
    F(3, "msgStatus", K::Num, false),
    F(4, "msgType", K::I32, false),
    F(5, "timestamp", K::Num, false),
    F(6, "globalId", K::I64, false),
    F(7, "content", K::Str, false),
    F(8, "meta", K::Msg(META), false),
];
const PARTITION: &[F] = &[F(1, "id", K::Str, false), F(2, "messages", K::Msg(MESSAGE), true)];
const MSG_CHUNK: &[F] = &[F(1, "platform", K::Num, false), F(2, "partitions", K::Msg(PARTITION), true)];

pub fn conversations(buf: &[u8]) -> Result<Value> {
    decode(CONV_CHUNK, buf)
}

pub fn messages(buf: &[u8]) -> Result<Value> {
    decode(MSG_CHUNK, buf)
}

#[cfg(test)]
mod tests {
    #[test]
    fn decodes_nested() {
        // partitions[0] = { id: "group/x", messages: [{ senderId: "s", msgType: 0, timestamp: 5, content: "hi" }] }
        let msg = [0x0a, 1, b's', 0x20, 0, 0x28, 5, 0x3a, 2, b'h', b'i'];
        let mut part = vec![0x0a, 7];
        part.extend_from_slice(b"group/x");
        part.push(0x12);
        part.push(msg.len() as u8);
        part.extend_from_slice(&msg);
        let mut chunk = vec![0x08, 1, 0x12, part.len() as u8];
        chunk.extend_from_slice(&part);
        let v = super::messages(&chunk).unwrap();
        assert_eq!(v["partitions"][0]["id"], "group/x");
        assert_eq!(v["partitions"][0]["messages"][0]["content"], "hi");
        assert_eq!(v["partitions"][0]["messages"][0]["timestamp"], 5);
    }
}
