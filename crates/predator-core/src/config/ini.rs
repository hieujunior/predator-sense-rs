//! Parser for `Predator PHN16-71.ini` (and sibling `Predator *.ini` GPU OC tables).

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::domain::PerformanceMode;

/// Errors returned when parsing a PredatorSense GPU OC `.ini` file.
#[derive(Debug, Error)]
pub enum IniConfigError {
    #[error("failed to read INI file {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },

    #[error("missing [OC_GPU] section in INI config")]
    MissingOcGpuSection,

    #[error("missing or invalid integer value for `{key}` in section [{section}]: {details}")]
    InvalidInteger {
        section: String,
        key: String,
        details: String,
    },

    #[error("missing GPU section [{gpu_id}] declared in [OC_GPU]")]
    MissingGpuSection { gpu_id: String },

    #[error("malformed INI line {line_number}: {content}")]
    MalformedLine { line_number: usize, content: String },
}

/// Core and memory (RAM) clock offsets in MHz for each performance mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ModeOcOffsets {
    pub quiet_core_mhz: i32,
    pub default_core_mhz: i32,
    pub extreme_core_mhz: i32,
    pub turbo_core_mhz: i32,
    pub quiet_ram_mhz: i32,
    pub default_ram_mhz: i32,
    pub extreme_ram_mhz: i32,
    pub turbo_ram_mhz: i32,
}

impl ModeOcOffsets {
    /// Returns `(core_offset_mhz, ram_offset_mhz)` for the given `PerformanceMode`.
    pub fn for_mode(&self, mode: PerformanceMode) -> (i32, i32) {
        match mode {
            PerformanceMode::Quiet => (self.quiet_core_mhz, self.quiet_ram_mhz),
            PerformanceMode::Default => (self.default_core_mhz, self.default_ram_mhz),
            PerformanceMode::Extreme => (self.extreme_core_mhz, self.extreme_ram_mhz),
            PerformanceMode::Turbo => (self.turbo_core_mhz, self.turbo_ram_mhz),
            PerformanceMode::Eco => (0, 0),
        }
    }
}

/// Single GPU hardware ID entry from `Predator PHN16-71.ini`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GpuOcEntry {
    pub hardware_id: String,
    pub offsets: ModeOcOffsets,
}

/// Parsed GPU OC configuration table from `Predator PHN16-71.ini`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GpuOcTable {
    pub entries: Vec<GpuOcEntry>,
}

impl GpuOcTable {
    /// Loads and parses a `Predator *.ini` file from disk.
    pub fn from_file(path: impl AsRef<Path>) -> Result<Self, IniConfigError> {
        let path_ref = path.as_ref();
        let raw = fs::read_to_string(path_ref).map_err(|source| IniConfigError::Io {
            path: path_ref.display().to_string(),
            source,
        })?;
        Self::parse(&raw)
    }

    /// Parses the raw INI text of `Predator PHN16-71.ini`.
    pub fn parse(raw: &str) -> Result<Self, IniConfigError> {
        let sections = parse_ini_sections(raw)?;
        let oc_gpu = sections
            .get("OC_GPU")
            .ok_or(IniConfigError::MissingOcGpuSection)?;

        let count_str = oc_gpu.get("Count").ok_or_else(|| IniConfigError::InvalidInteger {
            section: "OC_GPU".to_string(),
            key: "Count".to_string(),
            details: "key not found".to_string(),
        })?;
        let count: usize = count_str.parse().map_err(|e| IniConfigError::InvalidInteger {
            section: "OC_GPU".to_string(),
            key: "Count".to_string(),
            details: format!("{e}"),
        })?;

        let mut entries = Vec::with_capacity(count);
        for idx in 1..=count {
            let gpu_key = format!("GPUName{idx}");
            let gpu_id = oc_gpu
                .get(&gpu_key)
                .ok_or_else(|| IniConfigError::MissingGpuSection {
                    gpu_id: gpu_key.clone(),
                })?
                .clone();

            let gpu_sec = sections
                .get(&gpu_id)
                .ok_or_else(|| IniConfigError::MissingGpuSection {
                    gpu_id: gpu_id.clone(),
                })?;

            let offsets = ModeOcOffsets {
                quiet_core_mhz: parse_i32(gpu_sec, &gpu_id, "Quiet")?,
                default_core_mhz: parse_i32(gpu_sec, &gpu_id, "Default")?,
                extreme_core_mhz: parse_i32(gpu_sec, &gpu_id, "Extreme")?,
                turbo_core_mhz: parse_i32(gpu_sec, &gpu_id, "Turbo")?,
                quiet_ram_mhz: parse_i32(gpu_sec, &gpu_id, "RAM_Quiet")?,
                default_ram_mhz: parse_i32(gpu_sec, &gpu_id, "RAM_Default")?,
                extreme_ram_mhz: parse_i32(gpu_sec, &gpu_id, "RAM_Extreme")?,
                turbo_ram_mhz: parse_i32(gpu_sec, &gpu_id, "RAM_Turbo")?,
            };

            entries.push(GpuOcEntry {
                hardware_id: gpu_id,
                offsets,
            });
        }

        Ok(Self { entries })
    }

    /// Finds the OC offsets for a PCI hardware ID (case-insensitive).
    pub fn find_by_hardware_id(&self, hardware_id: &str) -> Option<&GpuOcEntry> {
        self.entries
            .iter()
            .find(|entry| entry.hardware_id.eq_ignore_ascii_case(hardware_id))
    }
}

fn parse_i32(
    section_map: &BTreeMap<String, String>,
    section_name: &str,
    key: &str,
) -> Result<i32, IniConfigError> {
    let val = section_map
        .get(key)
        .ok_or_else(|| IniConfigError::InvalidInteger {
            section: section_name.to_string(),
            key: key.to_string(),
            details: "key not found".to_string(),
        })?;
    val.parse::<i32>()
        .map_err(|e| IniConfigError::InvalidInteger {
            section: section_name.to_string(),
            key: key.to_string(),
            details: format!("{e}"),
        })
}

fn parse_ini_sections(
    raw: &str,
) -> Result<BTreeMap<String, BTreeMap<String, String>>, IniConfigError> {
    let mut sections: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    let mut current_section: Option<String> = None;

    for (idx, line) in raw.lines().enumerate() {
        let trimmed = line.trim().trim_start_matches('\u{feff}');
        if trimmed.is_empty() || trimmed.starts_with(';') || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') && trimmed.len() >= 2 {
            let name = trimmed[1..trimmed.len() - 1].trim().to_string();
            sections.entry(name.clone()).or_default();
            current_section = Some(name);
            continue;
        }
        let Some((k, v)) = trimmed.split_once('=') else {
            return Err(IniConfigError::MalformedLine {
                line_number: idx + 1,
                content: trimmed.to_string(),
            });
        };
        let Some(sec) = current_section.as_ref() else {
            return Err(IniConfigError::MalformedLine {
                line_number: idx + 1,
                content: trimmed.to_string(),
            });
        };
        if let Some(map) = sections.get_mut(sec) {
            map.insert(k.trim().to_string(), v.trim().to_string());
        }
    }

    Ok(sections)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    const SAMPLE_PHN16_71_INI: &str = "\
[OC_GPU]
Count=5
GPUName1=PCI\\VEN_10DE&DEV_28E1&SUBSYS_170F1025
GPUName2=PCI\\VEN_10DE&DEV_28A1&SUBSYS_170F1025
GPUName3=PCI\\VEN_10DE&DEV_28E0&SUBSYS_170F1025
GPUName4=PCI\\VEN_10DE&DEV_28A0&SUBSYS_170F1025
GPUName5=PCI\\VEN_10DE&DEV_2860&SUBSYS_170F1025
[PCI\\VEN_10DE&DEV_28E1&SUBSYS_170F1025]
Quiet=0
Default=0
Extreme=0
Turbo=100
RAM_Quiet=0
RAM_Default=0
RAM_Extreme=0
RAM_Turbo=200
[PCI\\VEN_10DE&DEV_28A1&SUBSYS_170F1025]
Quiet=0
Default=0
Extreme=0
Turbo=100
RAM_Quiet=0
RAM_Default=0
RAM_Extreme=0
RAM_Turbo=200
[PCI\\VEN_10DE&DEV_28E0&SUBSYS_170F1025]
Quiet=0
Default=0
Extreme=0
Turbo=100
RAM_Quiet=0
RAM_Default=0
RAM_Extreme=0
RAM_Turbo=200
[PCI\\VEN_10DE&DEV_28A0&SUBSYS_170F1025]
Quiet=0
Default=0
Extreme=0
Turbo=100
RAM_Quiet=0
RAM_Default=0
RAM_Extreme=0
RAM_Turbo=200
[PCI\\VEN_10DE&DEV_2860&SUBSYS_170F1025]
Quiet=0
Default=0
Extreme=0
Turbo=100
RAM_Quiet=0
RAM_Default=0
RAM_Extreme=0
RAM_Turbo=200";

    #[test]
    fn parse_sample_phn16_71_ini() {
        let table = GpuOcTable::parse(SAMPLE_PHN16_71_INI).expect("valid INI");
        assert_eq!(table.entries.len(), 5);
        let entry = table
            .find_by_hardware_id("PCI\\VEN_10DE&DEV_28E1&SUBSYS_170F1025")
            .expect("GPUName1 present");
        assert_eq!(entry.offsets.for_mode(PerformanceMode::Default), (0, 0));
        assert_eq!(entry.offsets.for_mode(PerformanceMode::Turbo), (100, 200));
    }

    #[test]
    fn load_real_phn16_71_ini_if_present() {
        let ini_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("..")
            .join("PredatorSense_Acer_5.2.109_W11x64")
            .join("AgentService")
            .join("driver")
            .join("x64")
            .join("Predator PHN16-71.ini");

        if ini_path.exists() {
            let table = GpuOcTable::from_file(&ini_path).expect("real PHN16-71.ini should parse");
            assert_eq!(table.entries.len(), 5);
            for entry in &table.entries {
                assert_eq!(entry.offsets.for_mode(PerformanceMode::Turbo), (100, 200));
            }
        }
    }
}
