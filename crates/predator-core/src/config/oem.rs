//! OEM Settings loader (`C:/ProgramData/OEM/PredatorSense/{Common/Settings.json, Models/<Product>.json}`).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config::json::JsonConfigError;

/// Default PredatorSense OEM data root on Windows.
pub const DEFAULT_OEM_ROOT: &str = "C:/ProgramData/OEM/PredatorSense";

/// `Lighting` block from `Settings.json` / `Models/<Product>.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct OemLightingFlags {
    #[serde(default)]
    pub keyboard: bool,
    #[serde(default)]
    pub keyboard_device: String,
    #[serde(default)]
    pub eclogo: bool,
    #[serde(default)]
    pub lightbar: bool,
    #[serde(default)]
    pub logo: bool,
    #[serde(default)]
    pub lightbar_rear: bool,
    #[serde(default)]
    pub lightbar_rear_device: String,
    #[serde(default)]
    pub mculogo: bool,
    #[serde(default)]
    pub interactive: bool,
    #[serde(rename = "DynamicLighting", default)]
    pub dynamic_lighting: bool,
    #[serde(default)]
    pub infinitering: bool,
    #[serde(default)]
    pub milkyway: bool,
    #[serde(rename = "hidAlogo", default)]
    pub hid_alogo: bool,
    #[serde(rename = "hidClogo", default)]
    pub hid_clogo: bool,
    #[serde(rename = "isCoverlogoActive", default)]
    pub is_coverlogo_active: bool,
}

/// Merged OEM settings matching `docs/schemas/oem-settings.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct OemSettings {
    #[serde(rename = "Lighting", default)]
    pub lighting: OemLightingFlags,
    #[serde(rename = "Features", default)]
    pub features: BTreeMap<String, Value>,
    #[serde(rename = "PreloadList", default)]
    pub preload_list: Vec<Value>,
    #[serde(rename = "EnableAvatarVideo", default)]
    pub enable_avatar_video: bool,
    #[serde(rename = "EnableAvatarApng", default)]
    pub enable_avatar_apng: bool,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl OemSettings {
    /// Loads and merges `Common/Settings.json`, `Models/<product>.json`, and optional `win32/Settings.json`.
    pub fn load_merged(
        oem_root: impl AsRef<Path>,
        product_name: &str,
        win32_settings: Option<&Path>,
    ) -> Result<Self, JsonConfigError> {
        let root = oem_root.as_ref();
        let mut merged = serde_json::Map::new();

        let common_path = root.join("Common").join("Settings.json");
        merge_json_file_into(&common_path, &mut merged)?;

        let model_candidates = [
            root.join("Models").join(format!("{product_name}.json")),
            root.join("Models").join(product_name).join("Settings.json"),
        ];
        for candidate in &model_candidates {
            if candidate.exists() {
                merge_json_file_into(candidate, &mut merged)?;
                break;
            }
        }

        if let Some(w32) = win32_settings {
            if w32.exists() {
                merge_json_file_into(w32, &mut merged)?;
            }
        }

        Ok(serde_json::from_value(Value::Object(merged))?)
    }

    pub fn default_model_path(product_name: &str) -> PathBuf {
        PathBuf::from(DEFAULT_OEM_ROOT)
            .join("Models")
            .join(format!("{product_name}.json"))
    }
}

fn merge_json_file_into(
    path: &Path,
    target: &mut serde_json::Map<String, Value>,
) -> Result<(), JsonConfigError> {
    if !path.exists() {
        return Ok(());
    }
    let raw = fs::read_to_string(path).map_err(|source| JsonConfigError::Io {
        path: path.display().to_string(),
        source,
    })?;
    let val: Value = serde_json::from_str(&raw)?;
    if let Value::Object(map) = val {
        for (k, v) in map {
            target.insert(k, v);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_oem_settings_schema() {
        let raw = r#"{
            "Lighting": { "keyboard": true, "lightbar": true, "DynamicLighting": false },
            "Features": { "Planet9": true },
            "PreloadList": [],
            "EnableAvatarVideo": false,
            "EnableAvatarApng": false
        }"#;
        let parsed: OemSettings = serde_json::from_str(raw).expect("parse oem");
        assert!(parsed.lighting.keyboard);
        assert!(parsed.lighting.lightbar);
        assert_eq!(parsed.features.get("Planet9"), Some(&Value::Bool(true)));
    }
}
