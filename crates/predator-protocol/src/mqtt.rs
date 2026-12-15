//! MQTT-over-WebSocket (`wss://localhost:15150/mqtt`) compatibility envelopes
//! matching `primitive/mqttFunctionCall.ts` and `docs/schemas/mqtt-rpc.json`.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::ProtocolError;

/// Default local MQTT-over-WebSocket endpoint used by PredatorSense Electron UI.
pub const DEFAULT_MQTT_WS_URL: &str = "wss://localhost:15150/mqtt";
pub const MQTT_USERNAME: &str = "internal";
pub const MQTT_PASSWORD: &str = "qakUgrO1gGDzCwxKh80k80H0GSyZEN7Q";

/// Known `MqttFunctionCall` categories.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MqttCategory {
    #[serde(rename = "OSDWidgetHost")]
    OsdWidgetHost,
    #[serde(rename = "PWARuntime")]
    PwaRuntime,
    #[serde(rename = "XSenseApp")]
    XSenseApp,
    #[serde(rename = "XSenseService")]
    XSenseService,
}

impl MqttCategory {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OsdWidgetHost => "OSDWidgetHost",
            Self::PwaRuntime => "PWARuntime",
            Self::XSenseApp => "XSenseApp",
            Self::XSenseService => "XSenseService",
        }
    }

    pub fn call_topic(self) -> String {
        format!("call_{}", self.as_str())
    }

    pub fn reply_topic(self) -> String {
        format!("reply_{}", self.as_str())
    }

    pub fn broadcast_topic(self) -> String {
        format!("broadcast_{}", self.as_str())
    }
}

/// Request envelope on `call_<Category>`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MqttCallEnvelope {
    #[serde(rename = "callId")]
    pub call_id: String,
    #[serde(rename = "fnName")]
    pub fn_name: String,
    #[serde(default)]
    pub param: Vec<Value>,
}

/// Reply envelope on `reply_<Category>`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MqttReplyEnvelope {
    #[serde(rename = "callId")]
    pub call_id: String,
    pub reason: String,
    #[serde(default)]
    pub result: Value,
}

/// Broadcast envelope on `broadcast_<Category>`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MqttBroadcastEnvelope {
    #[serde(rename = "eventType")]
    pub event_type: String,
    #[serde(default)]
    pub param: Vec<Value>,
    #[serde(rename = "sourceClientId")]
    pub source_client_id: String,
}

impl MqttCallEnvelope {
    /// Constructs a `ddsc(module, func, args)` call matching `docs/schemas/mqtt-rpc.json`.
    pub fn ddsc(
        call_id: impl Into<String>,
        module: &str,
        func: &str,
        args: Vec<Value>,
    ) -> Self {
        Self {
            call_id: call_id.into(),
            fn_name: "ddsc".to_string(),
            param: vec![json!(module), json!(func), Value::Array(args)],
        }
    }

    /// Constructs a `getAllFuncs` call.
    pub fn get_all_funcs(call_id: impl Into<String>, href: &str) -> Self {
        Self {
            call_id: call_id.into(),
            fn_name: "getAllFuncs".to_string(),
            param: vec![json!({ "href": href })],
        }
    }

    pub fn to_json_bytes(&self) -> Result<Vec<u8>, ProtocolError> {
        Ok(serde_json::to_vec(self)?)
    }

    pub fn from_json_bytes(bytes: &[u8]) -> Result<Self, ProtocolError> {
        Ok(serde_json::from_slice(bytes)?)
    }
}

impl MqttReplyEnvelope {
    pub fn to_json_bytes(&self) -> Result<Vec<u8>, ProtocolError> {
        Ok(serde_json::to_vec(self)?)
    }

    pub fn from_json_bytes(bytes: &[u8]) -> Result<Self, ProtocolError> {
        Ok(serde_json::from_slice(bytes)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mqtt_ddsc_matches_schema() {
        let env = MqttCallEnvelope::ddsc(
            "1",
            "pssdk",
            "setDeviceData",
            vec![json!("OPERATING_MODE"), json!(4)],
        );
        let serialized = serde_json::to_string(&env).expect("serialize");
        assert_eq!(
            serialized,
            r#"{"callId":"1","fnName":"ddsc","param":["pssdk","setDeviceData",["OPERATING_MODE",4]]}"#
        );
        assert_eq!(MqttCategory::PwaRuntime.call_topic(), "call_PWARuntime");
        assert_eq!(MqttCategory::PwaRuntime.reply_topic(), "reply_PWARuntime");
    }
}
