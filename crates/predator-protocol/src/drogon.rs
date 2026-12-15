//! Drogon HTTP/WebSocket endpoint types (AcerQAAgent / EZService).
//!
//! Placeholder scaffold awaiting `@re-electron` and `@re-services` endpoint details.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Represents an HTTP request/response pair for `rust-anything` capture parity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DrogonHttpExchange {
    pub method: String,
    pub path: String,
    pub status: u16,
    #[serde(default)]
    pub request_body: Value,
    #[serde(default)]
    pub response_body: Value,
}
