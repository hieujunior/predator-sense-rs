//! Async TCP client for `PSSdkAdapter` (`127.0.0.1:46933`) and
//! `SysMonitorAdaptor` (`127.0.0.1:46753`).

use std::net::SocketAddr;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::auth::{build_challenge_jwt, generate_challenge_key};
use crate::framing::{
    decrypt_aes256_ecb_b64, AcerPacket, AcerStreamReader, PacketId,
};
use crate::ProtocolError;

pub const PSSDK_PORT: u16 = 46933;
pub const SYSMON_PORT: u16 = 46753;

/// Custom fan entry matching `FAN_CONTROL` `custom_fan_data`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomFanData {
    pub fan_custom_auto: u8,
    pub fan_custom_speed: u8,
    pub fan_index: u8,
    pub fan_name: String,
}

/// LED zone entry matching `LIGHTING` `LEDs` array.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LightingLed {
    #[serde(rename = "LED_id")]
    pub led_id: u8,
    pub color: String,
    pub status: u8,
}

/// Request payload for `SET_DEVICE_DATA` `LIGHTING`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LightingCommand {
    pub device: u8,
    pub effect: String,
    pub speed: u8,
    pub direction: u8,
    pub brightness: u8,
    pub duration: u8,
    pub color: String,
    #[serde(rename = "LEDs")]
    pub leds: Vec<LightingLed>,
}

/// Async TCP client speaking `"ACER" + u32le(PacketID) + JSON`.
pub struct AcerTcpClient {
    stream: TcpStream,
    reader: AcerStreamReader,
    aes_key_32: Option<[u8; 32]>,
}

impl AcerTcpClient {
    /// Connects to `127.0.0.1:<port>` (`PSSDK_PORT` or `SYSMON_PORT`).
    pub async fn connect(port: u16, aes_key_32: Option<[u8; 32]>) -> Result<Self, ProtocolError> {
        let addr: SocketAddr = ([127, 0, 0, 1], port).into();
        let stream = TcpStream::connect(addr).await?;
        Ok(Self {
            stream,
            reader: AcerStreamReader::new(),
            aes_key_32,
        })
    }

    /// Performs `Request_Challenge` -> `Challenge` HS256 JWT authentication.
    pub async fn authenticate(
        &mut self,
        product_name: &str,
        hour: u32,
        day: u32,
        now_epoch_secs: u64,
    ) -> Result<(), ProtocolError> {
        let req = AcerPacket::new(
            PacketId::Initialization,
            json!({ "Function": "Request_Challenge" }),
        );
        let resp = self.send_and_recv(&req).await?;
        if resp.get("result").and_then(Value::as_str) != Some("0") {
            // Per re-electron-protocol.md §3.3: if result !== "0", auth is skipped (old service).
            return Ok(());
        }
        let nonce = resp
            .get("Nonce")
            .and_then(Value::as_str)
            .ok_or_else(|| ProtocolError::AuthFailed("missing Nonce".to_string()))?;
        let expire = resp
            .get("Expire")
            .and_then(Value::as_u64)
            .unwrap_or(60);

        let key = generate_challenge_key(product_name, hour, day);
        let token = build_challenge_jwt(&key, nonce, now_epoch_secs, expire)?;
        let verify = AcerPacket::new(
            PacketId::Initialization,
            json!({
                "Function": "Challenge",
                "Nonce": nonce,
                "Token": token,
            }),
        );
        let verify_resp = self.send_and_recv(&verify).await?;
        if verify_resp.get("result").and_then(Value::as_str) != Some("0") {
            return Err(ProtocolError::AuthFailed(format!(
                "Challenge rejected: {verify_resp}"
            )));
        }
        Ok(())
    }

    /// Sends an `AcerPacket` and waits for the next JSON response object.
    pub async fn send_and_recv(&mut self, packet: &AcerPacket) -> Result<Value, ProtocolError> {
        let wire = packet.encode_with_optional_aes(self.aes_key_32.as_ref().map(|k| k.as_slice()))?;
        self.stream.write_all(&wire).await?;
        self.stream.flush().await?;

        let mut buf = [0u8; 8192];
        loop {
            let n = self.stream.read(&mut buf).await?;
            if n == 0 {
                return Err(ProtocolError::Io(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "TCP stream closed by Acer service",
                )));
            }
            let text = match &self.aes_key_32 {
                Some(key) => {
                    let b64 = std::str::from_utf8(&buf[..n])
                        .map_err(|_| ProtocolError::CryptoError)?;
                    let plain = decrypt_aes256_ecb_b64(b64, key)?;
                    String::from_utf8(plain)?
                }
                None => String::from_utf8(buf[..n].to_vec())?,
            };
            let items = self.reader.push_str(&text);
            if let Some(first) = items.into_iter().next() {
                return first;
            }
        }
    }

    pub async fn set_operating_mode(&mut self, mode: u8) -> Result<Value, ProtocolError> {
        let pkt = AcerPacket::new(
            PacketId::SetDeviceData,
            json!({ "Function": "OPERATING_MODE", "Parameter": { "mode": mode } }),
        );
        self.send_and_recv(&pkt).await
    }

    pub async fn set_fan_control(
        &mut self,
        mode: u8,
        custom_fan_data: &[CustomFanData],
    ) -> Result<Value, ProtocolError> {
        let pkt = AcerPacket::new(
            PacketId::SetDeviceData,
            json!({
                "Function": "FAN_CONTROL",
                "Parameter": {
                    "mode": mode,
                    "custom_fan_data": custom_fan_data,
                }
            }),
        );
        self.send_and_recv(&pkt).await
    }

    pub async fn set_lighting(&mut self, cmd: &LightingCommand) -> Result<Value, ProtocolError> {
        let pkt = AcerPacket::new(
            PacketId::SetDeviceData,
            json!({
                "Function": "LIGHTING",
                "Parameter": cmd
            }),
        );
        self.send_and_recv(&pkt).await
    }

    pub async fn set_gpu_mode(&mut self, mode: u8) -> Result<Value, ProtocolError> {
        let pkt = AcerPacket::new(
            PacketId::SetDeviceData,
            json!({ "Function": "GPU_MODE", "Parameter": { "mode": mode } }),
        );
        self.send_and_recv(&pkt).await
    }

    pub async fn set_boot_sound(&mut self, status: u8) -> Result<Value, ProtocolError> {
        let pkt = AcerPacket::new(
            PacketId::SetDeviceData,
            json!({ "Function": "BOOT_SOUND", "Parameter": { "status": status } }),
        );
        self.send_and_recv(&pkt).await
    }

    pub async fn set_sound_mode(&mut self, mode: u8) -> Result<Value, ProtocolError> {
        let pkt = AcerPacket::new(
            PacketId::SetDeviceData,
            json!({ "Function": "SOUND_MODE", "Parameter": { "mode": mode, "function": "DTS" } }),
        );
        self.send_and_recv(&pkt).await
    }

    pub async fn get_monitor_data(&mut self) -> Result<Value, ProtocolError> {
        let pkt = AcerPacket::new(PacketId::GetMonitorData, json!({}));
        self.send_and_recv(&pkt).await
    }

    pub async fn get_updated_data(&mut self, function: &str) -> Result<Value, ProtocolError> {
        let pkt = AcerPacket::new(
            PacketId::GetUpdatedData,
            json!({ "Function": function }),
        );
        self.send_and_recv(&pkt).await
    }
}
