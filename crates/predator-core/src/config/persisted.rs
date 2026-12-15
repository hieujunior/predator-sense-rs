//! Persistent user configuration (`C:\ProgramData\PredatorSenseRS\config.json`
//! with fallback to `%APPDATA%\PredatorSenseRS\config.json`).

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::config::json::JsonConfigError;
use crate::domain::{
    FanControlState, LightingConfig, ModeSwitchKey, PerformanceMode, SystemToggles,
};

/// Persisted PredatorSense RS settings restored on startup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PersistedConfig {
    pub performance_mode: PerformanceMode,
    pub fan_control: FanControlState,
    pub lighting: LightingConfig,
    pub toggles: SystemToggles,
    pub mode_switch_key: ModeSwitchKey,
}

impl PersistedConfig {
    /// Returns the preferred config path (`C:\ProgramData\PredatorSenseRS\config.json`
    /// if writable, else `%APPDATA%\PredatorSenseRS\config.json`).
    pub fn default_path() -> PathBuf {
        let program_data = PathBuf::from(r"C:\ProgramData\PredatorSenseRS");
        if ensure_writable_dir(&program_data) {
            return program_data.join("config.json");
        }
        if let Ok(appdata) = std::env::var("APPDATA") {
            let dir = PathBuf::from(appdata).join("PredatorSenseRS");
            let _ = fs::create_dir_all(&dir);
            return dir.join("config.json");
        }
        PathBuf::from("predator-sense-config.json")
    }

    pub fn load_from_file(path: impl AsRef<Path>) -> Result<Self, JsonConfigError> {
        let p = path.as_ref();
        let raw = fs::read_to_string(p).map_err(|source| JsonConfigError::Io {
            path: p.display().to_string(),
            source,
        })?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub fn save_to_file(&self, path: impl AsRef<Path>) -> Result<(), JsonConfigError> {
        let p = path.as_ref();
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).map_err(|source| JsonConfigError::Io {
                path: parent.display().to_string(),
                source,
            })?;
        }
        let raw = serde_json::to_string_pretty(self)?;
        fs::write(p, raw).map_err(|source| JsonConfigError::Io {
            path: p.display().to_string(),
            source,
        })?;
        Ok(())
    }
}

fn ensure_writable_dir(dir: &Path) -> bool {
    if fs::create_dir_all(dir).is_err() {
        return false;
    }
    let probe = dir.join(".write-probe");
    if fs::write(&probe, b"").is_ok() {
        let _ = fs::remove_file(&probe);
        true
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persisted_config_json_roundtrip() {
        let cfg = PersistedConfig {
            performance_mode: PerformanceMode::Turbo,
            mode_switch_key: ModeSwitchKey::ToggleTurbo,
            ..Default::default()
        };
        let raw = serde_json::to_string(&cfg).expect("serialize");
        let back: PersistedConfig = serde_json::from_str(&raw).expect("deserialize");
        assert_eq!(cfg, back);
    }

    #[test]
    fn persisted_config_backwards_compatible_defaults() {
        let legacy_json = r#"{
            "performance_mode": "Default",
            "fan_control": {
                "mode": "Auto",
                "cpu_duty_percent": 40,
                "gpu_duty_percent": 40,
                "cpu_curve": [],
                "gpu_curve": []
            },
            "lighting": {
                "effect": "Static",
                "brightness": 5,
                "speed": 5,
                "direction": 1,
                "zones": [{"r":0,"g":174,"b":199},{"r":0,"g":174,"b":199},{"r":0,"g":174,"b":199},{"r":0,"g":174,"b":199}],
                "lightbar_enabled": true
            },
            "toggles": {
                "mux_discrete_only": false,
                "acdc_mode": true,
                "boot_sound_enabled": true,
                "usb_power_off_charging": false,
                "lcd_overdrive": true,
                "true_harmony": "Auto"
            },
            "mode_switch_key": "CycleModes"
        }"#;
        let parsed: PersistedConfig =
            serde_json::from_str(legacy_json).expect("legacy json should parse");
        assert_eq!(parsed.toggles.bluelight, crate::BluelightMode::Off);
        assert_eq!(parsed.toggles.usb_charge_threshold, 20);
        assert!(!parsed.toggles.sticky_keys);
        assert!(!parsed.toggles.kb_backlight_timeout_30s);
        assert!(!parsed.toggles.battery_charge_limit_80);
    }
}
