//! Domain logic and configuration loaders for Predator Helios Neo 16 (PHN16-71).

pub mod config;
pub mod domain;
pub mod game_sync;

pub use config::ini::{GpuOcEntry, GpuOcTable, IniConfigError, ModeOcOffsets};
pub use config::json::{JsonConfigError, ModelJsonConfig};
pub use config::oem::{OemLightingFlags, OemSettings};
pub use config::persisted::PersistedConfig;
pub use config::profile_pool::{ProfilePoolConfig, ScenarioEntry, ScenarioStore};
pub use domain::{
    interpolate_fan_curve, AppPreloadConfig, BluelightMode, FanControlState, FanCurvePoint,
    FanMode, GameSyncProfile, GpuMuxMode, HardwareTelemetry, LightingConfig, LightingEffect,
    ModeSwitchKey, PerformanceMode, RgbColor, ScenarioProfile, SystemToggles, ThermalFanSmoother,
    TrueHarmonyMode,
};
pub use game_sync::{match_scenario_for_process, GAME_SYNC_POLL_INTERVAL_MS};
