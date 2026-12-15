//! Direct Renderer WebSocket service protocols:
//! - `QuickAccess` (`wss://localhost:5141`)
//! - `CareCenter` (`wss://localhost:4343`)
//! - `DeviceInfoI3d` (`wss://localhost:4449`)
//! - `DynamicLighting` (`ws://localhost:55995..55999`, `"ACER" + JSON`)
//! - `PixartTouchpad` (`ws://localhost:52353..52357`)

use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio_tungstenite::{
    connect_async_tls_with_config, tungstenite::Message, Connector, MaybeTlsStream,
    WebSocketStream,
};
use uuid::Uuid;

use crate::auth::{ws_auth_v1_client_data, ws_auth_v2_client_data};
use crate::ProtocolError;

pub const QUICK_ACCESS_PORT: u16 = 5141;
pub const CARE_CENTER_PORT: u16 = 4343;
pub const DEVICE_INFO_I3D_PORT: u16 = 4449;
pub const DYNAMIC_LIGHTING_PORTS: [u16; 6] = [55995, 55997, 55996, 55995, 55998, 55999];
pub const PIXART_TOUCHPAD_PORTS: [u16; 5] = [52353, 52354, 52355, 52356, 52357];

pub const QUICK_ACCESS_QUESTION: &str = "AcerQuickAccessFunctionalityTests_HandshakingQuestion";
pub const CARE_CENTER_QUESTION: &str = "AcerCareCenterFunctionalityTests_HandshakingQuestion";

/// WebSocket packet type constants (`Vs` enum in renderer).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum WsPacketType {
    Auth = 1,
    Request = 2,
    Response = 3,
    Error = 9,
}

/// Request packet for `QuickAccess`, `CareCenter`, and `DeviceInfoI3d`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WsCommandPacket {
    #[serde(rename = "PacketType")]
    pub packet_type: u8,
    #[serde(rename = "Version")]
    pub version: u8,
    #[serde(rename = "Session")]
    pub session: String,
    #[serde(rename = "Command")]
    pub command: String,
    #[serde(rename = "Action", skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
    #[serde(rename = "Param1", skip_serializing_if = "Option::is_none")]
    pub param1: Option<Value>,
}

impl WsCommandPacket {
    pub fn function_query(session: &str) -> Self {
        Self {
            packet_type: WsPacketType::Request as u8,
            version: 1,
            session: session.to_string(),
            command: "FunctionQuery".to_string(),
            action: None,
            param1: None,
        }
    }

    pub fn get(session: &str, command: &str) -> Self {
        Self {
            packet_type: WsPacketType::Request as u8,
            version: 1,
            session: session.to_string(),
            command: command.to_string(),
            action: Some("Get".to_string()),
            param1: None,
        }
    }

    pub fn set(session: &str, command: &str, param1: Value) -> Self {
        Self {
            packet_type: WsPacketType::Request as u8,
            version: 1,
            session: session.to_string(),
            command: command.to_string(),
            action: Some("Set".to_string()),
            param1: Some(param1),
        }
    }
}

/// Builds a `DynamicLighting` wire frame (`"ACER" + JSON`).
pub fn encode_dynamic_lighting_frame(payload: &Value) -> Result<String, ProtocolError> {
    Ok(format!("ACER{}", serde_json::to_string(payload)?))
}

/// Parses an inbound `DynamicLighting` message (strips trailing `\0`).
pub fn decode_dynamic_lighting_frame(raw: &str) -> Result<Value, ProtocolError> {
    let clean = raw.trim_end_matches('\0').trim();
    Ok(serde_json::from_str(clean)?)
}

/// Async `wss://localhost:<port>` client for QuickAccess / CareCenter / DeviceInfoI3d.
pub struct AcerWsClient {
    ws: WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>,
    pub session: String,
}

impl AcerWsClient {
    /// Connects to `wss://localhost:<port>` accepting self-signed local certificates.
    pub async fn connect_wss(port: u16) -> Result<Self, ProtocolError> {
        let url = format!("wss://localhost:{port}");
        let tls = native_tls::TlsConnector::builder()
            .danger_accept_invalid_certs(true)
            .build()
            .map_err(|e| ProtocolError::WebSocket(e.to_string()))?;
        let connector = Connector::NativeTls(tls);

        let (ws, _) = connect_async_tls_with_config(&url, None, false, Some(connector))
            .await
            .map_err(|e| ProtocolError::WebSocket(e.to_string()))?;
        Ok(Self {
            ws,
            session: Uuid::new_v4().to_string(),
        })
    }

    /// Sends AuthPacket V2 (`HMAC-SHA256`), falling back to V1 (`AES-128-ECB`) if needed.
    pub async fn authenticate_v2(&mut self, dynamic_key: &str) -> Result<Value, ProtocolError> {
        let data = ws_auth_v2_client_data(dynamic_key)?;
        let pkt = json!({
            "PacketType": WsPacketType::Auth as u8,
            "Session": self.session,
            "Version": 2,
            "Data": data,
        });
        self.send_json(&pkt).await?;
        self.recv_json().await
    }

    /// Sends AuthPacket V1 (`AES-128-ECB` with `WS_V1_KEY_A`).
    pub async fn authenticate_v1(&mut self, question: &str) -> Result<Value, ProtocolError> {
        let data = ws_auth_v1_client_data(question)?;
        let pkt = json!({
            "PacketType": WsPacketType::Auth as u8,
            "Session": self.session,
            "Version": 1,
            "Data": data,
        });
        self.send_json(&pkt).await?;
        self.recv_json().await
    }

    pub async fn send_command(&mut self, cmd: &WsCommandPacket) -> Result<Value, ProtocolError> {
        self.send_json(&serde_json::to_value(cmd)?).await?;
        self.recv_json().await
    }

    async fn send_json(&mut self, value: &Value) -> Result<(), ProtocolError> {
        let txt = serde_json::to_string(value)?;
        self.ws
            .send(Message::Text(txt.into()))
            .await
            .map_err(|e| ProtocolError::WebSocket(e.to_string()))
    }

    async fn recv_json(&mut self) -> Result<Value, ProtocolError> {
        while let Some(msg) = self.ws.next().await {
            let msg = msg.map_err(|e| ProtocolError::WebSocket(e.to_string()))?;
            if let Message::Text(txt) = msg {
                return Ok(serde_json::from_str(&txt)?);
            }
        }
        Err(ProtocolError::WebSocket("WebSocket closed".to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dynamic_lighting_frame_roundtrip() {
        let payload = json!({ "Function": "GET_CAPABILITY" });
        let wire = encode_dynamic_lighting_frame(&payload).expect("encode");
        assert!(wire.starts_with("ACER{"));
        let decoded = decode_dynamic_lighting_frame(&format!("{}\0", &wire[4..])).expect("decode");
        assert_eq!(decoded, payload);
    }
}
