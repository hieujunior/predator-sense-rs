//! Phase 2 consolidated background daemon/service for Predator PHN16-71.
//!
//! Defaults to `ServiceMode::DryRun` so no WMI/HID/NVAPI/MUX writes occur unless
//! explicitly enabled, and maintains a `StateSnapshot` for safe rollback.

pub mod hid_rgb;
pub mod live_windows;
pub mod nvapi;
pub mod rgb_effects;
pub mod system_settings;
pub mod tcp_server;
pub mod wmi_acer;

use std::sync::{Arc, Mutex};

use predator_core::{
    FanControlState, HardwareTelemetry, LightingConfig, PerformanceMode, SystemToggles,
};
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub use live_windows::LiveWindowsBackend;

/// Execution mode for hardware operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ServiceMode {
    /// Logs all hardware operations without touching WMI/HID/NVAPI/MUX.
    #[default]
    DryRun,
    /// Executes hardware writes against real OS/driver interfaces.
    Live,
}

/// Errors produced by `predator-service`.
#[derive(Debug, Error)]
pub enum ServiceError {
    #[error("live hardware backend is unavailable on this platform")]
    LiveBackendUnavailable,

    #[error("no previous state snapshot available for rollback")]
    NoRollbackSnapshot,

    #[error("hardware control error: {0}")]
    Hardware(String),
}

/// Snapshot of controllable hardware state for rollback.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct StateSnapshot {
    pub performance_mode: PerformanceMode,
    pub fan_control: FanControlState,
    pub lighting: LightingConfig,
    pub toggles: SystemToggles,
}

/// Abstraction over Phase 2 hardware control backends (WMI/ACPI, HID, NVAPI, MUX).
pub trait HardwareBackend: Send + Sync {
    fn set_performance_mode(&self, mode: PerformanceMode) -> Result<(), ServiceError>;
    fn set_fan_control(&self, fan: &FanControlState) -> Result<(), ServiceError>;
    fn set_lighting(&self, lighting: &LightingConfig) -> Result<(), ServiceError>;
    fn set_toggles(&self, toggles: &SystemToggles) -> Result<(), ServiceError>;
    fn read_telemetry(&self) -> Result<HardwareTelemetry, ServiceError>;
}

/// Safe dry-run backend that records every hardware write instead of touching hardware.
#[derive(Debug, Default)]
pub struct DryRunBackend {
    pub audit_log: Arc<Mutex<Vec<String>>>,
}

impl DryRunBackend {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns a copy of all recorded dry-run operations.
    pub fn recorded_operations(&self) -> Vec<String> {
        self.audit_log
            .lock()
            .expect("dry-run audit log lock")
            .clone()
    }

    fn record(&self, entry: String) {
        tracing::info!("{entry}");
        self.audit_log
            .lock()
            .expect("dry-run audit log lock")
            .push(entry);
    }
}

impl HardwareBackend for DryRunBackend {
    fn set_performance_mode(&self, mode: PerformanceMode) -> Result<(), ServiceError> {
        self.record(format!("DRY_RUN set_performance_mode({mode:?})"));
        Ok(())
    }

    fn set_fan_control(&self, fan: &FanControlState) -> Result<(), ServiceError> {
        self.record(format!("DRY_RUN set_fan_control(mode={:?})", fan.mode));
        Ok(())
    }

    fn set_lighting(&self, lighting: &LightingConfig) -> Result<(), ServiceError> {
        self.record(format!(
            "DRY_RUN set_lighting(effect={:?}, brightness={})",
            lighting.effect, lighting.brightness
        ));
        Ok(())
    }

    fn set_toggles(&self, toggles: &SystemToggles) -> Result<(), ServiceError> {
        self.record(format!(
            "DRY_RUN set_toggles(mux_discrete_only={}, acdc={})",
            toggles.mux_discrete_only, toggles.acdc_mode
        ));
        Ok(())
    }

    fn read_telemetry(&self) -> Result<HardwareTelemetry, ServiceError> {
        Ok(HardwareTelemetry {
            cpu_temp_c: 48.0,
            gpu_temp_c: 44.0,
            system_temp_c: 38.0,
            cpu_usage_percent: 12.5,
            gpu_usage_percent: 4.0,
            cpu_clock_mhz: 3200,
            gpu_clock_mhz: 210,
            cpu_fan_rpm: 2100,
            gpu_fan_rpm: 2000,
            cpu_fan_duty_percent: 40,
            gpu_fan_duty_percent: 40,
            ram_usage_percent: 42.0,
            on_ac_power: true,
        })
    }
}

/// Consolidated daemon coordinator with state tracking and rollback.
pub struct ServiceDaemon<B: HardwareBackend> {
    mode: ServiceMode,
    backend: B,
    current: StateSnapshot,
    previous: Option<StateSnapshot>,
}

impl<B: HardwareBackend> ServiceDaemon<B> {
    /// Creates a new daemon in the given `ServiceMode`.
    pub fn new(mode: ServiceMode, backend: B) -> Self {
        Self {
            mode,
            backend,
            current: StateSnapshot::default(),
            previous: None,
        }
    }

    pub fn mode(&self) -> ServiceMode {
        self.mode
    }

    pub fn current_state(&self) -> &StateSnapshot {
        &self.current
    }

    /// Applies a full `StateSnapshot`, saving the prior state for rollback.
    pub fn apply_snapshot(&mut self, next: StateSnapshot) -> Result<(), ServiceError> {
        self.previous = Some(self.current.clone());
        self.backend.set_performance_mode(next.performance_mode)?;
        self.backend.set_fan_control(&next.fan_control)?;
        self.backend.set_lighting(&next.lighting)?;
        self.backend.set_toggles(&next.toggles)?;
        self.current = next;
        Ok(())
    }

    /// Rolls back to the previous `StateSnapshot` if one exists.
    pub fn rollback(&mut self) -> Result<(), ServiceError> {
        let prev = self
            .previous
            .take()
            .ok_or(ServiceError::NoRollbackSnapshot)?;
        self.backend.set_performance_mode(prev.performance_mode)?;
        self.backend.set_fan_control(&prev.fan_control)?;
        self.backend.set_lighting(&prev.lighting)?;
        self.backend.set_toggles(&prev.toggles)?;
        self.current = prev;
        Ok(())
    }

    pub fn read_telemetry(&self) -> Result<HardwareTelemetry, ServiceError> {
        self.backend.read_telemetry()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dry_run_apply_and_rollback() {
        let backend = DryRunBackend::new();
        let mut daemon = ServiceDaemon::new(ServiceMode::DryRun, backend);
        assert_eq!(daemon.mode(), ServiceMode::DryRun);
        assert_eq!(daemon.current_state().performance_mode, PerformanceMode::Default);

        let turbo = StateSnapshot {
            performance_mode: PerformanceMode::Turbo,
            ..Default::default()
        };
        daemon.apply_snapshot(turbo).expect("apply turbo");
        assert_eq!(daemon.current_state().performance_mode, PerformanceMode::Turbo);

        daemon.rollback().expect("rollback to default");
        assert_eq!(daemon.current_state().performance_mode, PerformanceMode::Default);
    }
}
