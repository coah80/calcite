use aes_gcm::{Aes128Gcm, KeyInit, Nonce, aead::Aead};
use calcite_java_core::base64::encode;

pub fn hostname(key: &[u8], user: &str, forged: bool) -> Result<String, String> {
    let cipher = Aes128Gcm::new_from_slice(key).map_err(|_| "expected 16 bytes in key.pem")?;
    if key.iter().all(|&byte| byte == 0) {
        return Err("key.pem contains only zeroes".into());
    }
    let mut iv = [0; 12];
    getrandom::fill(&mut iv).map_err(|e| e.to_string())?;
    let data = [
        "1.26.0",
        user,
        "281474976710657",
        "7",
        "en_US",
        "0",
        "1",
        "192.0.2.42",
        "null",
        "0",
        "-1",
        "null",
    ]
    .join("\0");
    let mut encrypted = cipher
        .encrypt(&Nonce::from(iv), data.as_bytes())
        .map_err(|e| e.to_string())?;
    if forged {
        let tag = encrypted.last_mut().ok_or("missing authentication tag")?;
        *tag ^= 1;
    }
    Ok(format!(
        "localhost\0^Floodgate^>{}!{}",
        encode(&iv),
        encode(&encrypted)
    ))
}
