//! Exact protocol types, framing, cryptography, and async TCP/WebSocket clients
//! for PredatorSense 5.2.109.

pub mod auth;
pub mod drogon;
pub mod framing;
pub mod ipc;
pub mod mqtt;
pub mod tcp;
pub mod ws;

use thiserror::Error;

/// Errors produced when encoding, decoding, authenticating, or transporting PredatorSense frames.
#[derive(Debug, Error)]
pub enum ProtocolError {
    #[error("JSON serialization/deserialization failed: {0}")]
    Json(#[from] serde_json::Error),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("invalid frame length: expected at least {expected}, got {actual}")]
    InvalidFrameLength { expected: usize, actual: usize },

    #[error("invalid ACER frame magic header")]
    InvalidMagic,

    #[error("unknown PacketID: {0}")]
    UnknownPacketId(u32),

    #[error("invalid AES key length: expected {expected} bytes, got {actual}")]
    InvalidKeyLength { expected: usize, actual: usize },

    #[error("AES padding or decryption error")]
    CryptoError,

    #[error("base64 decode error: {0}")]
    Base64(#[from] base64::DecodeError),

    #[error("UTF-8 decode error: {0}")]
    Utf8(#[from] std::string::FromUtf8Error),

    #[error("authentication failed: {0}")]
    AuthFailed(String),

    #[error("websocket error: {0}")]
    WebSocket(String),

    #[error("unsupported protocol command: {0}")]
    UnsupportedCommand(String),
}
