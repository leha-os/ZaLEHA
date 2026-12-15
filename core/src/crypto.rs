//! Small crypto helpers: PIN hashing and AES-GCM for the media cache.

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use anyhow::{anyhow, Result};
use rand::RngCore;
use sha2::{Digest, Sha256};

const PIN_ROUNDS: u32 = 120_000;

pub fn random_bytes<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    rand::thread_rng().fill_bytes(&mut b);
    b
}

pub fn random_id(prefix: &str) -> String {
    format!("{}{}", prefix, hex::encode(random_bytes::<8>()))
}

/// Hash a PIN as "salt_hex:hash_hex" using PBKDF2-HMAC-SHA256.
pub fn hash_pin(pin: &str) -> String {
    let salt = random_bytes::<16>();
    let mut out = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<Sha256>(pin.as_bytes(), &salt, PIN_ROUNDS, &mut out);
    format!("{}:{}", hex::encode(salt), hex::encode(out))
}

pub fn verify_pin(pin: &str, stored: &str) -> bool {
    let Some((salt_hex, hash_hex)) = stored.split_once(':') else { return false };
    let (Ok(salt), Ok(expected)) = (hex::decode(salt_hex), hex::decode(hash_hex)) else { return false };
    let mut out = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<Sha256>(pin.as_bytes(), &salt, PIN_ROUNDS, &mut out);
    // Constant-time comparison.
    out.len() == expected.len() && out.iter().zip(expected.iter()).fold(0u8, |acc, (a, b)| acc | (a ^ b)) == 0
}

/// Derive a purpose-specific sub key from an account master key.
pub fn derive_key(master: &[u8], purpose: &str) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"zaleha/");
    h.update(purpose.as_bytes());
    h.update(master);
    h.finalize().into()
}

pub fn encrypt(key: &[u8; 32], plain: &[u8]) -> Result<Vec<u8>> {
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| anyhow!("bad key"))?;
    let nonce = random_bytes::<12>();
    let mut out = nonce.to_vec();
    out.extend(cipher.encrypt(Nonce::from_slice(&nonce), plain).map_err(|_| anyhow!("encrypt failed"))?);
    Ok(out)
}

pub fn decrypt(key: &[u8; 32], data: &[u8]) -> Result<Vec<u8>> {
    if data.len() < 12 {
        return Err(anyhow!("ciphertext too short"));
    }
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| anyhow!("bad key"))?;
    cipher.decrypt(Nonce::from_slice(&data[..12]), &data[12..]).map_err(|_| anyhow!("decrypt failed"))
}

pub fn sha256_hex(data: &[u8]) -> String {
    hex::encode(Sha256::digest(data))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pin_roundtrip() {
        let h = hash_pin("1234");
        assert!(verify_pin("1234", &h));
        assert!(!verify_pin("1235", &h));
    }
    #[test]
    fn aes_roundtrip() {
        let k = random_bytes::<32>();
        let c = encrypt(&k, b"hello").unwrap();
        assert_eq!(decrypt(&k, &c).unwrap(), b"hello");
    }
}
