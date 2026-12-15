//! Zalo Web request/response cryptography (ported from the open-source zca-js).
//!  - params:   AES-CBC, zero IV, PKCS7, key = base64-decoded session secret (zpw_enk)
//!  - login:    AES-CBC, zero IV, key = UTF-8 bytes of a derived 32-char key
//!  - signkey:  MD5("zsecure" + type + values sorted by key)
//!  - events:   base64 -> [AES-GCM (iv16|aad16|ct)] -> [zlib inflate] -> JSON

use aes::cipher::{block_padding::Pkcs7, BlockDecryptMut, BlockEncryptMut, KeyIvInit};
use aes_gcm::aead::{generic_array::GenericArray, Aead, Payload};
use aes_gcm::{aes::Aes128, aes::Aes256, AesGcm, KeyInit};
use anyhow::{anyhow, Result};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use md5::{Digest, Md5};
use rand::Rng;
use serde_json::Value;
use std::io::Read;

type U16 = aes_gcm::aead::consts::U16;

pub fn md5_hex(s: &str) -> String {
    hex::encode(Md5::digest(s.as_bytes()))
}

fn cbc_encrypt(key: &[u8], plain: &[u8]) -> Result<Vec<u8>> {
    let iv = [0u8; 16];
    Ok(match key.len() {
        16 => cbc::Encryptor::<aes::Aes128>::new_from_slices(key, &iv)?.encrypt_padded_vec_mut::<Pkcs7>(plain),
        24 => cbc::Encryptor::<aes::Aes192>::new_from_slices(key, &iv)?.encrypt_padded_vec_mut::<Pkcs7>(plain),
        32 => cbc::Encryptor::<aes::Aes256>::new_from_slices(key, &iv)?.encrypt_padded_vec_mut::<Pkcs7>(plain),
        n => return Err(anyhow!("bad AES key length {n}")),
    })
}

fn cbc_decrypt(key: &[u8], data: &[u8]) -> Result<Vec<u8>> {
    let iv = [0u8; 16];
    let r = match key.len() {
        16 => cbc::Decryptor::<aes::Aes128>::new_from_slices(key, &iv)?.decrypt_padded_vec_mut::<Pkcs7>(data),
        24 => cbc::Decryptor::<aes::Aes192>::new_from_slices(key, &iv)?.decrypt_padded_vec_mut::<Pkcs7>(data),
        32 => cbc::Decryptor::<aes::Aes256>::new_from_slices(key, &iv)?.decrypt_padded_vec_mut::<Pkcs7>(data),
        n => return Err(anyhow!("bad AES key length {n}")),
    };
    r.map_err(|_| anyhow!("decrypt failed"))
}

/// Encrypt request params with the session secret key (base64).
pub fn encode_aes(secret_b64: &str, data: &str) -> Result<String> {
    let key = B64.decode(secret_b64)?;
    Ok(B64.encode(cbc_encrypt(&key, data.as_bytes())?))
}

/// Decrypt a response `data` field with the session secret key.
pub fn decode_aes(secret_b64: &str, data: &str) -> Result<String> {
    let key = B64.decode(secret_b64)?;
    let raw = urlencoding::decode(data).map(|c| c.into_owned()).unwrap_or_else(|_| data.to_string());
    Ok(String::from_utf8(cbc_decrypt(&key, &B64.decode(raw.trim())?)?)?)
}

/// AES with a UTF-8 text key (login param encryption).
pub fn encode_aes_utf8(key: &str, msg: &str, hex_out: bool, upper: bool) -> Result<String> {
    let ct = cbc_encrypt(key.as_bytes(), msg.as_bytes())?;
    let s = if hex_out { hex::encode(ct) } else { B64.encode(ct) };
    Ok(if upper { s.to_uppercase() } else { s })
}

pub fn decode_aes_utf8(key: &str, data: &str) -> Result<String> {
    let raw = urlencoding::decode(data).map(|c| c.into_owned()).unwrap_or_else(|_| data.to_string());
    Ok(String::from_utf8(cbc_decrypt(key.as_bytes(), &B64.decode(raw.trim())?)?)?)
}

pub fn sign_key(kind: &str, params: &[(&str, String)]) -> String {
    let mut p: Vec<&(&str, String)> = params.iter().collect();
    p.sort_by(|a, b| a.0.cmp(b.0));
    let mut s = format!("zsecure{}", kind);
    for (_, v) in p {
        s.push_str(v);
    }
    md5_hex(&s)
}

pub fn random_hex(len: usize) -> String {
    let mut r = rand::thread_rng();
    (0..len).map(|_| format!("{:x}", r.gen_range(0..16))).collect()
}

/// Login parameter encryptor (zcid / encrypt key derivation).
pub struct ParamsEncryptor {
    pub zcid: String,
    pub zcid_ext: String,
    pub key: String,
}

impl ParamsEncryptor {
    pub fn new(api_type: i64, imei: &str, first_launch: i64) -> Result<Self> {
        Self::with_ext(api_type, imei, first_launch, random_hex(rand::thread_rng().gen_range(6..=12)))
    }

    pub fn with_ext(api_type: i64, imei: &str, first_launch: i64, zcid_ext: String) -> Result<Self> {
        let zcid = encode_aes_utf8("3FC4F0D2AB50057BCE0D90D9187A22B1", &format!("{},{},{}", api_type, imei, first_launch), true, true)?;
        let n = md5_hex(&zcid_ext).to_uppercase();
        let even = |s: &str| s.chars().step_by(2).collect::<Vec<_>>();
        let odd = |s: &str| s.chars().skip(1).step_by(2).collect::<Vec<_>>();
        let ne = even(&n);
        let ze = even(&zcid);
        let mut zo = odd(&zcid);
        zo.reverse();
        let key: String = ne.iter().take(8).chain(ze.iter().take(12)).chain(zo.iter().take(12)).collect();
        Ok(ParamsEncryptor { zcid, zcid_ext, key })
    }
}

/// Decode a websocket event payload `{data, encrypt}`.
pub fn decode_event(parsed: &Value, cipher_key: Option<&str>) -> Result<Value> {
    let data = parsed.get("data").and_then(|v| v.as_str()).ok_or_else(|| anyhow!("event data not string"))?;
    let enc = parsed.get("encrypt").and_then(|v| v.as_i64()).ok_or_else(|| anyhow!("missing encrypt"))?;
    if enc == 0 {
        return Ok(serde_json::from_str(data)?);
    }
    let raw = if enc == 1 { data.to_string() } else { urlencoding::decode(data)?.into_owned() };
    let buf = B64.decode(raw.trim())?;
    let decrypted = if enc != 1 {
        let key = B64.decode(cipher_key.ok_or_else(|| anyhow!("missing cipher key"))?)?;
        if buf.len() < 48 {
            return Err(anyhow!("event too short"));
        }
        let (iv, rest) = buf.split_at(16);
        let (aad, ct) = rest.split_at(16);
        let payload = Payload { msg: ct, aad };
        let nonce = GenericArray::from_slice(iv);
        match key.len() {
            32 => AesGcm::<Aes256, U16>::new_from_slice(&key)?.decrypt(nonce, payload),
            16 => AesGcm::<Aes128, U16>::new_from_slice(&key)?.decrypt(nonce, payload),
            _ => return Err(anyhow!("bad cipher key")),
        }
        .map_err(|_| anyhow!("event decrypt failed"))?
    } else {
        buf
    };
    let bytes = if enc == 3 { decrypted } else { inflate_any(&decrypted)? };
    if bytes.is_empty() {
        return Ok(Value::Null);
    }
    Ok(serde_json::from_slice(&bytes)?)
}

/// Inflate like pako.inflate (auto-detects gzip and zlib), plus raw deflate and
/// already-plain JSON for robustness: Zalo mixes these between event types.
pub fn inflate_any(buf: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    if buf.len() >= 2 && buf[0] == 0x1f && buf[1] == 0x8b {
        flate2::read::MultiGzDecoder::new(buf).read_to_end(&mut out)?;
        return Ok(out);
    }
    let zlib_header = buf.len() >= 2 && (buf[0] & 0x0f) == 8 && ((buf[0] as u16) << 8 | buf[1] as u16) % 31 == 0;
    if zlib_header && flate2::read::ZlibDecoder::new(buf).read_to_end(&mut out).is_ok() {
        return Ok(out);
    }
    out.clear();
    if matches!(buf.first(), Some(b'{') | Some(b'[')) && serde_json::from_slice::<Value>(buf).is_ok() {
        return Ok(buf.to_vec());
    }
    if flate2::read::DeflateDecoder::new(buf).read_to_end(&mut out).is_ok() && !out.is_empty() {
        return Ok(out);
    }
    Err(anyhow!("không giải nén được (đầu gói {:02x}{:02x}, {} byte)", buf.first().unwrap_or(&0), buf.get(1).unwrap_or(&0), buf.len()))
}

#[cfg(test)]
mod tests {
    use super::*;
    // Vectors generated with crypto-js / node crypto, mirroring zca-js.
    #[test]
    fn matches_reference() {
        let e = ParamsEncryptor::with_ext(30, "imei-123", 1_700_000_000_000, "a1b2c3d4e5".into()).unwrap();
        assert_eq!(e.zcid, "6725145B0669C0098B13E6EC19762A13B32A7F98B392C3ACAB7193490DF07899");
        assert_eq!(e.key, "C3A3B143621506C081EE980D931BC323");
        assert_eq!(encode_aes_utf8(&e.key, "{\"a\":\"Đà\"}", false, false).unwrap(), "MTntJ1VL9X/8d9eElfRxEA==");
        assert_eq!(decode_aes_utf8(&e.key, "MTntJ1VL9X/8d9eElfRxEA==").unwrap(), "{\"a\":\"Đà\"}");
        let sk = "BwcHBwcHBwcHBwcHBwcHBw==";
        assert_eq!(encode_aes(sk, "{\"toid\":\"1\",\"message\":\"chào\"}").unwrap(), "NeBDdxWXy7cfkg2PvnIqWZVDpWYCUW3ARsO+HjeSQwY=");
        assert_eq!(decode_aes(sk, "NeBDdxWXy7cfkg2PvnIqWZVDpWYCUW3ARsO%2BHjeSQwY%3D").unwrap(), "{\"toid\":\"1\",\"message\":\"chào\"}");
        let s = sign_key("getlogininfo", &[("zcid", "Z".into()), ("zcid_ext", "e".into()), ("enc_ver", "v2".into()), ("params", "P".into()), ("type", "30".into()), ("client_version", "695".into())]);
        assert_eq!(s, "42d57496627f0b9814d7d6c03a08420a");
        assert_eq!(md5_hex("UA"), "3943d8795e03e8e3307b5b71eac1b669");
        let ev = serde_json::json!({"encrypt": 2, "data": "bxP7ISVG80u%2BIqQvZL1P9HIVj5U%2F1bnhdZtSV7w41%2Fu35Idzr0eSWmA%2F%2BCZ%2FFF7cRyxe4qFVLUOQWQtsP3byO%2BlPXDMIeZkY7jf4q1r8MpoC8E7%2FLnoQpLpz3A1%2BX1utpVstCY3wWyppdEI0SZChabHVRf65S%2FE%3D"});
        let v = decode_event(&ev, Some("rOYa2TF9bmRmOiScl+lupdCskhkRxEvBPyCT5fpeHlc=")).unwrap();
        assert_eq!(v["data"]["msgs"][0]["content"], "Xin chào");
        assert_eq!(v["data"]["msgs"][0]["msgId"].to_string(), "\"123456789012345678901\"");
        // gzip / raw deflate / plain variants all decode.
        use std::io::Write;
        let json = br#"{"data":{"controls":[]}}"#;
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gz.write_all(json).unwrap();
        assert_eq!(inflate_any(&gz.finish().unwrap()).unwrap(), json);
        let mut raw = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        raw.write_all(json).unwrap();
        assert_eq!(inflate_any(&raw.finish().unwrap()).unwrap(), json);
        assert_eq!(inflate_any(json).unwrap(), json);
    }
}
