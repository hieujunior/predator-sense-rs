//! Challenge-response authentication for TCP (`46933`/`46753`) and WebSocket (`5141`/`4343`/`4449`).

use aes::Aes128;
use base64::{
    engine::general_purpose::{STANDARD as B64, URL_SAFE_NO_PAD as B64_URL},
    Engine as _,
};
use cipher::{block_padding::Pkcs7, BlockDecryptMut, BlockEncryptMut, KeyInit};
use hmac::{Hmac, Mac};
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::ProtocolError;

type HmacSha256 = Hmac<Sha256>;

/// V1 WebSocket handshake encryption keys (`main.cb15e3fa9bfd098f.js`).
pub const WS_V1_KEY_A: &[u8; 16] = b"A6052DC8A6E44210";
pub const WS_V1_KEY_B: &[u8; 16] = b"AB252AB73BED1CDB";

/// Swaps ASCII lowercase `a-z` <-> uppercase `A-Z`.
pub fn invert_ascii_case(input: &str) -> String {
    input
        .chars()
        .map(|c| {
            if c.is_ascii_lowercase() {
                c.to_ascii_uppercase()
            } else if c.is_ascii_uppercase() {
                c.to_ascii_lowercase()
            } else {
                c
            }
        })
        .collect()
}

/// Computes the 18-char dynamic HMAC key for `Request_Challenge` / `Challenge`
/// (`src/sdk/host/adapter/auth-challenge.ts`).
///
/// - `hour`: local hour `0..=23` (`now.getHours()`)
/// - `day`: day of month `1..=31` (`now.getDate()`)
pub fn generate_challenge_key(product_name: &str, hour: u32, day: u32) -> String {
    let m = (hour + 21) * day;
    let inv = invert_ascii_case(product_name);
    let s1 = format!("{}{}", B64.encode(inv.as_bytes()), m);
    let s2 = B64.encode(s1.as_bytes());
    let mut hasher = Sha256::new();
    hasher.update(s2.as_bytes());
    let h = hex::encode(hasher.finalize());
    let part1 = &h[7..22];
    let part2: String = h[h.len() - 3..].chars().rev().collect();
    format!("{part1}{part2}")
}

/// Builds an HS256 JWT `{ iat, exp: iat + expire, nonce }` signed with `key`.
pub fn build_challenge_jwt(
    key: &str,
    nonce: &str,
    iat: u64,
    expire: u64,
) -> Result<String, ProtocolError> {
    let header = B64_URL.encode(br#"{"alg":"HS256","typ":"JWT"}"#);
    let payload_json = serde_json::to_vec(&json!({
        "iat": iat,
        "exp": iat + expire,
        "nonce": nonce,
    }))?;
    let payload = B64_URL.encode(payload_json);
    let signing_input = format!("{header}.{payload}");

    let mut mac = <HmacSha256 as Mac>::new_from_slice(key.as_bytes())
        .map_err(|_| ProtocolError::CryptoError)?;
    mac.update(signing_input.as_bytes());
    let sig = B64_URL.encode(mac.finalize().into_bytes());

    Ok(format!("{signing_input}.{sig}"))
}

/// Computes HMAC-SHA256 lowercase hex for WebSocket V2 AuthPacket.
pub fn hmac_sha256_hex(key: &str, message: &str) -> Result<String, ProtocolError> {
    let mut mac = <HmacSha256 as Mac>::new_from_slice(key.as_bytes())
        .map_err(|_| ProtocolError::CryptoError)?;
    mac.update(message.as_bytes());
    Ok(hex::encode(mac.finalize().into_bytes()))
}

/// Client AuthPacket V2 `Data` field (`"I3D Technology Inc. x Acer Inc."`).
pub fn ws_auth_v2_client_data(dynamic_key: &str) -> Result<String, ProtocolError> {
    hmac_sha256_hex(dynamic_key, "I3D Technology Inc. x Acer Inc.")
}

/// Expected server AuthPacket V2 `Data` field (`"Acer Inc. x I3D Technology Inc."`).
pub fn ws_auth_v2_server_data(dynamic_key: &str) -> Result<String, ProtocolError> {
    hmac_sha256_hex(dynamic_key, "Acer Inc. x I3D Technology Inc.")
}

/// Builds V1 AuthPacket `Data`: `AES_128_ECB_B64(JSON({Question, Key: KEY_B}), KEY_A)`.
pub fn ws_auth_v1_client_data(question: &str) -> Result<String, ProtocolError> {
    let payload = serde_json::to_vec(&json!({
        "Question": question,
        "Key": std::str::from_utf8(WS_V1_KEY_B).map_err(|_| ProtocolError::CryptoError)?,
    }))?;
    let encryptor = ecb::Encryptor::<Aes128>::new_from_slice(WS_V1_KEY_A)
        .map_err(|_| ProtocolError::CryptoError)?;
    Ok(B64.encode(encryptor.encrypt_padded_vec_mut::<Pkcs7>(&payload)))
}

/// Decrypts V1 AuthPacket server `Data` using `WS_V1_KEY_B`.
pub fn ws_auth_v1_decrypt_server_data(b64_data: &str) -> Result<String, ProtocolError> {
    let raw = B64.decode(b64_data.trim())?;
    let decryptor = ecb::Decryptor::<Aes128>::new_from_slice(WS_V1_KEY_B)
        .map_err(|_| ProtocolError::CryptoError)?;
    let plain = decryptor
        .decrypt_padded_vec_mut::<Pkcs7>(&raw)
        .map_err(|_| ProtocolError::CryptoError)?;
    Ok(String::from_utf8(plain)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn challenge_key_and_jwt_format() {
        let key = generate_challenge_key("Predator PHN16-71", 14, 15);
        assert_eq!(key.len(), 18);
        assert!(key.chars().all(|c| c.is_ascii_hexdigit()));

        let jwt = build_challenge_jwt(&key, "nonce-123", 1_700_000_000, 60).expect("jwt");
        let parts: Vec<&str> = jwt.split('.').collect();
        assert_eq!(parts.len(), 3);
    }

    #[test]
    fn ws_v1_encrypt_non_empty() {
        let data = ws_auth_v1_client_data("AcerQuickAccessFunctionalityTests_HandshakingQuestion")
            .expect("v1 data");
        assert!(!data.is_empty());
    }
}
