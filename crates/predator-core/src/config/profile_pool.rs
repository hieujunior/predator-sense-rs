//! `ProfilePool/config.json` (`Scenario` store) and `UserAppInfo.json` loaders
//! matching `docs/schemas/scenario-profile.json`.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config::json::JsonConfigError;

/// `Scenario` object inside `C:/ProgramData/OEM/PredatorSense/ProfilePool/config.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ScenarioStore {
    #[serde(default)]
    pub active: usize,
    #[serde(default)]
    pub select: usize,
    #[serde(default)]
    pub profiles: Vec<ScenarioEntry>,
}

/// Single entry in `Scenario.profiles`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScenarioEntry {
    pub name: String,
    #[serde(rename = "appNames", default)]
    pub app_names: Vec<String>,
    #[serde(default)]
    pub enabled: bool,
    #[serde(rename = "opMode", default)]
    pub op_mode: u8,
    #[serde(rename = "dcMode", default)]
    pub dc_mode: u8,
    #[serde(rename = "LastOpMode", default)]
    pub last_op_mode: u8,
    #[serde(rename = "fanControl", default)]
    pub fan_control: Value,
    #[serde(rename = "audioMode", default)]
    pub audio_mode: u8,
    #[serde(default)]
    pub lighting: Value,
    #[serde(rename = "EnableEco", default)]
    pub enable_eco: bool,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// Root of `ProfilePool/config.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ProfilePoolConfig {
    #[serde(rename = "Scenario", default)]
    pub scenario: ScenarioStore,
    #[serde(rename = "temperatureUnit", default)]
    pub temperature_unit: Option<String>,
    #[serde(rename = "MonitorPeriodTimes", default)]
    pub monitor_period_times: Option<u64>,
    #[serde(rename = "MonitorDataPeriod", default)]
    pub monitor_data_period: Option<u64>,
    #[serde(rename = "switchkey", default)]
    pub switch_key: Option<u8>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl ProfilePoolConfig {
    pub fn from_file(path: impl AsRef<Path>) -> Result<Self, JsonConfigError> {
        let p = path.as_ref();
        let raw = fs::read_to_string(p).map_err(|source| JsonConfigError::Io {
            path: p.display().to_string(),
            source,
        })?;
        Ok(serde_json::from_str(&raw)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_scenario_store_matches_schema() {
        let raw = r#"{
            "Scenario": {
                "active": 0,
                "select": 0,
                "profiles": [
                    {
                        "name": "MUI_DAILY_USE",
                        "appNames": ["cyberpunk2077.exe"],
                        "enabled": true,
                        "opMode": 1,
                        "dcMode": 1,
                        "LastOpMode": 1,
                        "audioMode": 0,
                        "EnableEco": false
                    }
                ]
            },
            "MonitorPeriodTimes": 10000,
            "MonitorDataPeriod": 3000
        }"#;
        let cfg: ProfilePoolConfig = serde_json::from_str(raw).expect("parse profile pool");
        assert_eq!(cfg.scenario.profiles.len(), 1);
        assert_eq!(cfg.scenario.profiles[0].name, "MUI_DAILY_USE");
        assert_eq!(cfg.monitor_data_period, Some(3000));
    }
}
