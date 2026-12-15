//! Loader for `Predator PHN16-71.json` capability/model configuration.
//!
//! Includes `#[serde(flatten)]` `extra` map so additional fields discovered by `@re-electron`
//! are preserved without breaking deserialization.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

/// Errors returned when loading a PredatorSense model `.json` file.
#[derive(Debug, Error)]
pub enum JsonConfigError {
    #[error("failed to read JSON config {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },

    #[error("failed to parse JSON config: {0}")]
    Parse(#[from] serde_json::Error),
}

/// Model-level feature flags and hardware capabilities from `Predator PHN16-71.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelJsonConfig {
    #[serde(default = "default_model_name")]
    pub model_name: String,

    #[serde(default = "default_performance_modes")]
    pub performance_modes: Vec<String>,

    #[serde(default)]
    pub features: ModelFeatureFlags,

    /// Unmapped fields from the upstream `Predator PHN16-71.json` / `Settings.json`.
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// Hardware/UI capability flags for PHN16-71.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelFeatureFlags {
    #[serde(default = "default_true")]
    pub gpu_oc: bool,
    #[serde(default = "default_true")]
    pub custom_fan_curve: bool,
    #[serde(default = "default_true")]
    pub four_zone_rgb: bool,
    #[serde(default = "default_true")]
    pub mux_switch: bool,
    #[serde(default = "default_true")]
    pub acdc_mode: bool,
    #[serde(default = "default_true")]
    pub boot_sound: bool,
    #[serde(default = "default_true")]
    pub true_harmony: bool,
    #[serde(default = "default_true")]
    pub game_sync: bool,
    #[serde(default = "default_true")]
    pub app_preload: bool,
}

impl Default for ModelFeatureFlags {
    fn default() -> Self {
        Self {
            gpu_oc: true,
            custom_fan_curve: true,
            four_zone_rgb: true,
            mux_switch: true,
            acdc_mode: true,
            boot_sound: true,
            true_harmony: true,
            game_sync: true,
            app_preload: true,
        }
    }
}

impl Default for ModelJsonConfig {
    fn default() -> Self {
        Self {
            model_name: default_model_name(),
            performance_modes: default_performance_modes(),
            features: ModelFeatureFlags::default(),
            extra: BTreeMap::new(),
        }
    }
}

impl ModelJsonConfig {
    /// Loads a model JSON configuration from disk.
    pub fn from_file(path: impl AsRef<Path>) -> Result<Self, JsonConfigError> {
        let path_ref = path.as_ref();
        let raw = fs::read_to_string(path_ref).map_err(|source| JsonConfigError::Io {
            path: path_ref.display().to_string(),
            source,
        })?;
        Self::parse(&raw)
    }

    /// Parses a model JSON configuration from a string.
    pub fn parse(raw: &str) -> Result<Self, JsonConfigError> {
        Ok(serde_json::from_str(raw)?)
    }
}

fn default_model_name() -> String {
    "Predator PHN16-71".to_string()
}

fn default_performance_modes() -> Vec<String> {
    vec![
        "Quiet".to_string(),
        "Default".to_string(),
        "Extreme".to_string(),
        "Turbo".to_string(),
    ]
}

fn default_true() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_phn16_71_json_preserves_unknown_fields() {
        let raw = r#"{
            "model_name": "Predator PHN16-71",
            "performance_modes": ["Quiet", "Default", "Extreme", "Turbo"],
            "features": {
                "gpu_oc": true,
                "mux_switch": true,
                "four_zone_rgb": true
            },
            "ZoneCount": 4,
            "MaxFanRpm": 6200
        }"#;

        let cfg = ModelJsonConfig::parse(raw).expect("parse json");
        assert_eq!(cfg.model_name, "Predator PHN16-71");
        assert_eq!(cfg.performance_modes.len(), 4);
        assert!(cfg.features.gpu_oc);
        assert_eq!(cfg.extra.get("ZoneCount"), Some(&Value::from(4)));
        assert_eq!(cfg.extra.get("MaxFanRpm"), Some(&Value::from(6200)));
    }
}
