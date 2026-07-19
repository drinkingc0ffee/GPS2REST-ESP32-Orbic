//! Rayhunter-compatible JWT secret derivation (host-side).
//!
//! Same recipe as firmware / tools/mint_jwt.py:
//! PBKDF2-HMAC-SHA256(pin, salt, 100_000 iters, dkLen=256) → lowercase hex.

use pbkdf2::pbkdf2_hmac;
use sha2::Sha256;

const SALT: &[u8] = b"rayhunter_enhanced_default_salt_2024";
const ITERS: u32 = 100_000;
const KEY_BYTES: usize = 256;

/// Derive the HMAC secret hex from an 8-digit PIN. Does not store anything.
pub fn derive_secret_hex(pin: &str) -> Result<String, String> {
    if pin.len() != 8 || !pin.chars().all(|c| c.is_ascii_digit()) {
        return Err("PIN must be exactly 8 digits.".into());
    }
    let mut key = [0u8; KEY_BYTES];
    pbkdf2_hmac::<Sha256>(pin.as_bytes(), SALT, ITERS, &mut key);
    Ok(hex_encode(&key))
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0xf) as usize] as char);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derives_512_hex_chars() {
        let hex = derive_secret_hex("12345678").unwrap();
        assert_eq!(hex.len(), 512);
        assert!(hex.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')));
    }

    #[test]
    fn matches_mint_jwt_python_recipe() {
        // hashlib.pbkdf2_hmac('sha256', b'12345678', salt, 100000, dklen=256).hex()
        let hex = derive_secret_hex("12345678").unwrap();
        assert_eq!(&hex[..16], "ab98e15f01c4f87e");
        assert_eq!(hex.len(), 512);
    }
}
