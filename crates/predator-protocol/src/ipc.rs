//! Named Pipe / raw byte-frame IPC types.
//!
//! Placeholder scaffold awaiting `@re-services` binary protocol details.

use serde::{Deserialize, Serialize};

use crate::ProtocolError;

/// Raw byte-level hardware or named-pipe command envelope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ByteFrame {
    pub command_id: u16,
    pub payload: Vec<u8>,
}

impl ByteFrame {
    /// Encodes a `ByteFrame` as `[u16 little-endian command_id][u16 little-endian len][payload]`.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(4 + self.payload.len());
        out.extend_from_slice(&self.command_id.to_le_bytes());
        out.extend_from_slice(&(self.payload.len() as u16).to_le_bytes());
        out.extend_from_slice(&self.payload);
        out
    }

    /// Decodes a `ByteFrame` from its little-endian wire representation.
    pub fn decode(bytes: &[u8]) -> Result<Self, ProtocolError> {
        if bytes.len() < 4 {
            return Err(ProtocolError::InvalidFrameLength {
                expected: 4,
                actual: bytes.len(),
            });
        }
        let command_id = u16::from_le_bytes([bytes[0], bytes[1]]);
        let len = u16::from_le_bytes([bytes[2], bytes[3]]) as usize;
        if bytes.len() != 4 + len {
            return Err(ProtocolError::InvalidFrameLength {
                expected: 4 + len,
                actual: bytes.len(),
            });
        }
        Ok(Self {
            command_id,
            payload: bytes[4..].to_vec(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_frame_roundtrip() {
        let frame = ByteFrame {
            command_id: 0x0102,
            payload: vec![0xAA, 0xBB, 0xCC],
        };
        let encoded = frame.encode();
        let decoded = ByteFrame::decode(&encoded).expect("decode");
        assert_eq!(frame, decoded);
    }
}
