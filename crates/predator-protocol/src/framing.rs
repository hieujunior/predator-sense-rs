//! Binary wire framing (`"ACER" + u32le(PacketID) + UTF8(JSON)`), optional AES-256-ECB
//! transport encryption, and balanced-JSON stream splitting for ports `46933` & `46753`.

use aes::Aes256;
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use cipher::{block_padding::Pkcs7, BlockDecryptMut, BlockEncryptMut, KeyInit};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::ProtocolError;

/// 4-byte ASCII magic header on native Acer service TCP packets.
pub const ACER_MAGIC: &[u8; 4] = b"ACER";

/// `PacketID` values used by `PSSdkAdapter` (`46933`) and `SysMonitorAdaptor` (`46753`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u32)]
pub enum PacketId {
    Initialization = 0,
    GetMonitorData = 10,
    GetUpdatedData = 20,
    GetConnectedDevice = 30,
    GetLightingEffectCapability = 40,
    SetDeviceData = 100,
}

impl PacketId {
    pub fn from_u32(val: u32) -> Result<Self, ProtocolError> {
        match val {
            0 => Ok(Self::Initialization),
            10 => Ok(Self::GetMonitorData),
            20 => Ok(Self::GetUpdatedData),
            30 => Ok(Self::GetConnectedDevice),
            40 => Ok(Self::GetLightingEffectCapability),
            100 => Ok(Self::SetDeviceData),
            other => Err(ProtocolError::UnknownPacketId(other)),
        }
    }
}

/// Binary-framed TCP packet: `"ACER" + u32le(PacketID) + UTF8(JSON)`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AcerPacket {
    pub packet_id: PacketId,
    pub body: Value,
}

impl AcerPacket {
    pub fn new(packet_id: PacketId, body: Value) -> Self {
        Self { packet_id, body }
    }

    /// Encodes to exact wire bytes: `"ACER" || u32le(packet_id) || compact_json`.
    pub fn encode(&self) -> Result<Vec<u8>, ProtocolError> {
        let json_bytes = serde_json::to_vec(&self.body)?;
        let mut out = Vec::with_capacity(8 + json_bytes.len());
        out.extend_from_slice(ACER_MAGIC);
        out.extend_from_slice(&(self.packet_id as u32).to_le_bytes());
        out.extend_from_slice(&json_bytes);
        Ok(out)
    }

    /// Encodes and optionally wraps with AES-256-ECB + Base64 (when `SupportAES != 0`).
    pub fn encode_with_optional_aes(
        &self,
        aes_key_32: Option<&[u8]>,
    ) -> Result<Vec<u8>, ProtocolError> {
        let plain = self.encode()?;
        match aes_key_32 {
            Some(key) => Ok(encrypt_aes256_ecb_b64(&plain, key)?.into_bytes()),
            None => Ok(plain),
        }
    }

    /// Decodes an exact `"ACER" + u32le(PacketID) + UTF8(JSON)` byte slice.
    pub fn decode(bytes: &[u8]) -> Result<Self, ProtocolError> {
        if bytes.len() < 8 {
            return Err(ProtocolError::InvalidFrameLength {
                expected: 8,
                actual: bytes.len(),
            });
        }
        if &bytes[0..4] != ACER_MAGIC {
            return Err(ProtocolError::InvalidMagic);
        }
        let raw_id = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
        let packet_id = PacketId::from_u32(raw_id)?;
        let body: Value = serde_json::from_slice(&bytes[8..])?;
        Ok(Self { packet_id, body })
    }
}

/// Encrypts `plain` with AES-256-ECB (PKCS#7) and returns standard Base64.
pub fn encrypt_aes256_ecb_b64(plain: &[u8], key: &[u8]) -> Result<String, ProtocolError> {
    if key.len() != 32 {
        return Err(ProtocolError::InvalidKeyLength {
            expected: 32,
            actual: key.len(),
        });
    }
    let encryptor = ecb::Encryptor::<Aes256>::new_from_slice(key)
        .map_err(|_| ProtocolError::CryptoError)?;
    let encrypted = encryptor.encrypt_padded_vec_mut::<Pkcs7>(plain);
    Ok(B64.encode(encrypted))
}

/// Decodes Base64 and decrypts with AES-256-ECB (PKCS#7).
pub fn decrypt_aes256_ecb_b64(b64_text: &str, key: &[u8]) -> Result<Vec<u8>, ProtocolError> {
    if key.len() != 32 {
        return Err(ProtocolError::InvalidKeyLength {
            expected: 32,
            actual: key.len(),
        });
    }
    let raw = B64.decode(b64_text.trim())?;
    let decryptor = ecb::Decryptor::<Aes256>::new_from_slice(key)
        .map_err(|_| ProtocolError::CryptoError)?;
    decryptor
        .decrypt_padded_vec_mut::<Pkcs7>(&raw)
        .map_err(|_| ProtocolError::CryptoError)
}

/// Incremental stream splitter matching `PSSdkStreamReader`: extracts balanced `{ ... }`
/// JSON objects from a TCP byte stream.
#[derive(Debug, Default)]
pub struct AcerStreamReader {
    buf: String,
}

impl AcerStreamReader {
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends UTF-8 text and returns all complete JSON objects found so far.
    pub fn push_str(&mut self, chunk: &str) -> Vec<Result<Value, ProtocolError>> {
        self.buf.push_str(chunk);
        let mut results = Vec::new();

        loop {
            let trimmed_start = self.buf.find('{');
            let Some(start) = trimmed_start else {
                self.buf.clear();
                break;
            };
            if start > 0 {
                self.buf.drain(..start);
            }

            let mut depth: usize = 0;
            let mut in_string = false;
            let mut escaped = false;
            let mut end_idx: Option<usize> = None;

            for (idx, ch) in self.buf.char_indices() {
                if in_string {
                    if escaped {
                        escaped = false;
                    } else if ch == '\\' {
                        escaped = true;
                    } else if ch == '"' {
                        in_string = false;
                    }
                    continue;
                }
                match ch {
                    '"' => in_string = true,
                    '{' => depth += 1,
                    '}' => {
                        depth = depth.saturating_sub(1);
                        if depth == 0 {
                            end_idx = Some(idx + ch.len_utf8());
                            break;
                        }
                    }
                    _ => {}
                }
            }

            let Some(end) = end_idx else {
                break;
            };
            let json_slice = self.buf[..end].to_string();
            self.buf.drain(..end);
            results.push(serde_json::from_str::<Value>(&json_slice).map_err(ProtocolError::from));
        }

        results
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn acer_packet_binary_framing_parity() {
        let pkt = AcerPacket::new(
            PacketId::SetDeviceData,
            json!({"Function":"OPERATING_MODE","Parameter":{"mode":4}}),
        );
        let wire = pkt.encode().expect("encode");
        assert_eq!(&wire[0..4], b"ACER");
        assert_eq!(u32::from_le_bytes([wire[4], wire[5], wire[6], wire[7]]), 100);
        let decoded = AcerPacket::decode(&wire).expect("decode");
        assert_eq!(pkt, decoded);
    }

    #[test]
    fn aes256_ecb_b64_roundtrip() {
        let key = b"0123456789ABCDEF0123456789ABCDEF";
        let pkt = AcerPacket::new(PacketId::Initialization, json!({"Function":"Request_Challenge"}));
        let encrypted = pkt
            .encode_with_optional_aes(Some(key))
            .expect("encrypt");
        let b64_str = String::from_utf8(encrypted).expect("utf8");
        let decrypted = decrypt_aes256_ecb_b64(&b64_str, key).expect("decrypt");
        let decoded = AcerPacket::decode(&decrypted).expect("decode");
        assert_eq!(pkt, decoded);
    }

    #[test]
    fn stream_reader_splits_multiple_and_partial_json() {
        let mut reader = AcerStreamReader::new();
        let part1 = reader.push_str("{\"request\":\"A\",\"data\":{\"x\":\"}\"}} {\"req");
        assert_eq!(part1.len(), 1);
        assert_eq!(part1[0].as_ref().unwrap()["request"], "A");

        let part2 = reader.push_str("uest\":\"B\",\"result\":\"0\"}\n");
        assert_eq!(part2.len(), 1);
        assert_eq!(part2[0].as_ref().unwrap()["request"], "B");
    }
}
