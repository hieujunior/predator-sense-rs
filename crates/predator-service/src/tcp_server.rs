//! Optional local TCP compatibility server (`127.0.0.1:46933` / `46753`)
//! speaking `"ACER" + u32le(PacketID) + JSON`.

use std::net::SocketAddr;

use predator_protocol::framing::{AcerPacket, ACER_MAGIC};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use crate::{HardwareBackend, ServiceError};

/// Handles a single `"ACER" + u32le(PacketID) + JSON` request against `HardwareBackend`.
pub fn dispatch_acer_packet<B: HardwareBackend>(
    backend: &B,
    packet: &AcerPacket,
) -> Result<Value, ServiceError> {
    let func = packet
        .body
        .get("Function")
        .and_then(Value::as_str)
        .unwrap_or("");

    match func {
        "Request_Challenge" => Ok(json!({
            "request": "Request_Challenge",
            "result": "1"
        })),
        "GET_MONITOR_DATA" | "" if packet.packet_id as u32 == 10 => {
            let t = backend.read_telemetry()?;
            Ok(json!({
                "request": "GET_MONITOR_DATA",
                "data": {
                    "CPU_TEMPERATURE": t.cpu_temp_c,
                    "GPU1_TEMPERATURE": t.gpu_temp_c,
                    "SYS1_TEMPERATURE": t.system_temp_c,
                    "CPU_USAGE": t.cpu_usage_percent,
                    "GPU1_USAGE": t.gpu_usage_percent,
                    "CPU_FREQUENCY": t.cpu_clock_mhz,
                    "GPU1_FREQUENCY": t.gpu_clock_mhz,
                    "CPU_FANSPEED": t.cpu_fan_rpm,
                    "GPU1_FANSPEED": t.gpu_fan_rpm,
                    "RAM_USAGE": t.ram_usage_percent,
                }
            }))
        }
        _ => Ok(json!({
            "request": func,
            "result": "0"
        })),
    }
}

/// Starts a local TCP listener on `127.0.0.1:<port>` for Phase 2 compatibility.
pub async fn serve_tcp_compat<B: HardwareBackend + 'static>(
    port: u16,
    backend: std::sync::Arc<B>,
) -> Result<(), ServiceError> {
    let addr: SocketAddr = ([127, 0, 0, 1], port).into();
    let listener = TcpListener::bind(addr)
        .await
        .map_err(|e| ServiceError::Hardware(e.to_string()))?;

    loop {
        let (mut stream, _) = listener
            .accept()
            .await
            .map_err(|e| ServiceError::Hardware(e.to_string()))?;
        let b = backend.clone();
        tokio::spawn(async move {
            let mut buf = [0u8; 8192];
            while let Ok(n) = stream.read(&mut buf).await {
                if n == 0 {
                    break;
                }
                if buf[..n].starts_with(ACER_MAGIC) {
                    if let Ok(pkt) = AcerPacket::decode(&buf[..n]) {
                        if let Ok(resp) = dispatch_acer_packet(b.as_ref(), &pkt) {
                            let mut out = serde_json::to_vec(&resp).unwrap_or_default();
                            out.push(b'\n');
                            let _ = stream.write_all(&out).await;
                        }
                    }
                }
            }
        });
    }
}
