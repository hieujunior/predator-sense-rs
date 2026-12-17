//! Live Windows hardware backend (`ROOT\WMI` `AcerGamingFunction`, RGB WMI, NVAPI/nvidia-smi).
//!
//! Only used when `ServiceMode::Live` is explicitly selected.

use predator_core::{
    FanControlState, FanMode, GpuMuxMode, HardwareTelemetry, LightingConfig, LightingEffect,
    PerformanceMode, RgbColor, SystemToggles,
};

use crate::nvapi::{apply_gpu_oc, validate_oc_offsets};
use crate::system_settings::{apply_bluelight_shield, get_sticky_keys, set_sticky_keys};
use crate::wmi_acer::{
    exec_acer_gaming_method, exec_acer_gaming_method_bytes, exec_acer_gaming_method_vec,
    exec_acer_generic_method, get_battery_charge_limit_80, methods, pack_boot_sound,
    pack_fan_speed, pack_gaming_led_enable_12, pack_gaming_led_enable_8, pack_kb_backlight_16,
    pack_lcd_overdrive, pack_misc_setting, pack_mux_mode, pack_rgb_kb_zone,
    read_acpi_thermal_zone_c, set_battery_charge_limit_80, FAN_BEHAVIOR_AUTO_CPU_GPU1,
    FAN_BEHAVIOR_MANUAL_CPU_GPU1, FAN_ID_CPU, FAN_ID_GPU1,
};
use crate::{HardwareBackend, ServiceError, StateSnapshot};

/// Live Windows backend calling `ROOT\WMI` (`AcerGamingFunction`) and validating OC bounds.
#[derive(Debug, Default)]
pub struct LiveWindowsBackend;

impl LiveWindowsBackend {
    pub fn new() -> Self {
        Self
    }

    /// Reads current `OPERATING_MODE` via `GetGamingMiscSetting(0x0B)` (`byte 1`).
    pub fn get_performance_mode(&self) -> Result<PerformanceMode, ServiceError> {
        let out = exec_acer_gaming_method(methods::GET_GAMING_MISC_SETTING, 0x0B)?;
        let raw_mode = ((out >> 8) & 0xFF) as u8;
        Ok(PerformanceMode::from_u8(raw_mode).unwrap_or(PerformanceMode::Default))
    }

    /// Reads `GetGamingFanBehavior(fan_id)` (`0x0100` = Auto, `0x0300` = Manual).
    pub fn get_fan_behavior(&self, fan_id: u64) -> Result<u64, ServiceError> {
        exec_acer_gaming_method(methods::GET_GAMING_FAN_BEHAVIOR, fan_id)
    }

    /// Reads `GetGamingKBBacklight(1)` raw bytes (`[mode, speed, brightness, 0, dir, R, G, B, ...]`).
    pub fn get_kb_backlight_raw(&self) -> Result<Vec<u8>, ServiceError> {
        exec_acer_gaming_method_vec(methods::GET_GAMING_KB_BACKLIGHT, 1)
    }

    /// Reads 3-way GPU Display / MUX mode via `GetGamingMiscSetting(0x02)`.
    pub fn get_gpu_mux_mode(&self) -> Result<GpuMuxMode, ServiceError> {
        let out = exec_acer_gaming_method(methods::GET_GAMING_MISC_SETTING, 0x02)?;
        Ok(GpuMuxMode::from_wmi_byte(((out >> 8) & 0xFF) as u8))
    }

    /// Reads MUX switch status via `GetGamingMiscSetting(0x02)` (`byte 1 == 3` -> dGPU-only).
    pub fn get_mux_discrete_only(&self) -> Result<bool, ServiceError> {
        Ok(self.get_gpu_mux_mode()? == GpuMuxMode::DiscreteOnly)
    }

    /// Reads misc feature capability bitmask via `GetGamingMiscSetting(0x0A)`.
    pub fn get_misc_capabilities(&self) -> Result<u64, ServiceError> {
        exec_acer_gaming_method(methods::GET_GAMING_MISC_SETTING, 0x0A)
    }

    /// Reads Boot Sound status via `GetGamingMiscSetting(0x06)` (`((out >> 8) & 3) != 0`).
    pub fn get_boot_sound_enabled(&self) -> Result<bool, ServiceError> {
        let out = exec_acer_gaming_method(methods::GET_GAMING_MISC_SETTING, 0x06)?;
        Ok(((out >> 8) & 3) != 0)
    }

    /// Fast per-zone update for software-driven RGB effects (`SetGamingRgbKb` only for changed zones).
    pub fn set_rgb_zones_fast(
        &self,
        prev: Option<[RgbColor; 4]>,
        next: [RgbColor; 4],
    ) -> Result<(), ServiceError> {
        for (idx, zone) in next.iter().enumerate() {
            if let Some(p) = prev {
                if p[idx] == *zone {
                    continue;
                }
            }
            let mask = 1u8 << idx;
            let packed = pack_rgb_kb_zone(mask, zone.r, zone.g, zone.b);
            exec_acer_gaming_method(methods::SET_GAMING_RGB_KB, packed)?;
        }
        Ok(())
    }

    /// Reads current hardware state from WMI so `predator-ui` can sync without overwriting.
    pub fn read_state_snapshot(&self) -> Result<StateSnapshot, ServiceError> {
        let performance_mode = self.get_performance_mode()?;

        let fan_beh = self.get_fan_behavior(FAN_ID_CPU as u64).unwrap_or(0x0100);
        let cpu_duty = exec_acer_gaming_method(methods::GET_GAMING_FAN_SPEED, FAN_ID_CPU as u64)
            .map(|v| ((v >> 8) & 0xFF) as u8)
            .unwrap_or(40);
        let gpu_duty = exec_acer_gaming_method(methods::GET_GAMING_FAN_SPEED, FAN_ID_GPU1 as u64)
            .map(|v| ((v >> 8) & 0xFF) as u8)
            .unwrap_or(40);

        let fan_mode = if (fan_beh & 0xFF00) == 0x0300 {
            if cpu_duty >= 100 && gpu_duty >= 100 {
                FanMode::Max
            } else {
                FanMode::Custom
            }
        } else {
            FanMode::Auto
        };

        let mut lighting = LightingConfig::default();
        if let Ok(kb) = self.get_kb_backlight_raw() {
            if kb.len() >= 8 {
                lighting.effect = kb_mode_to_effect(kb[0]);
                lighting.speed = kb[1].clamp(1, 9);
                lighting.brightness = (kb[2] / 20).min(5);
                lighting.direction = kb[4].max(1);
                let c = RgbColor {
                    r: kb[5],
                    g: kb[6],
                    b: kb[7],
                };
                lighting.zones = [c; 4];
            }
        }

        let gpu_mux_mode = self.get_gpu_mux_mode().unwrap_or(GpuMuxMode::Optimus);
        let mux_discrete_only = gpu_mux_mode == GpuMuxMode::DiscreteOnly;
        let boot_sound_enabled = self.get_boot_sound_enabled().unwrap_or(true);
        let sticky_keys = get_sticky_keys().unwrap_or(false);
        let battery_charge_limit_80 = get_battery_charge_limit_80().unwrap_or(false);

        Ok(StateSnapshot {
            performance_mode,
            fan_control: FanControlState {
                mode: fan_mode,
                cpu_duty_percent: cpu_duty,
                gpu_duty_percent: gpu_duty,
                ..Default::default()
            },
            lighting,
            toggles: SystemToggles {
                mux_discrete_only,
                gpu_mux_mode: Some(gpu_mux_mode),
                boot_sound_enabled,
                sticky_keys,
                battery_charge_limit_80,
                ..Default::default()
            },
        })
    }
}

/// Polls `nvidia-smi` (with `CREATE_NO_WINDOW` on Windows) for `(gpu_temp_c, gpu_clock_mhz, gpu_usage_percent)`.
pub fn query_nvidia_smi() -> Option<(f32, u32, f32)> {
    let mut cmd = std::process::Command::new("nvidia-smi");
    cmd.args([
        "--query-gpu=temperature.gpu,clocks.current.graphics,utilization.gpu",
        "--format=csv,noheader,nounits",
    ]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let first_line = text.lines().next()?.trim();
    let mut parts = first_line.split(',').map(|s| s.trim());
    let temp = parts.next()?.parse::<f32>().ok()?;
    let clock = parts.next()?.parse::<u32>().ok()?;
    let util = parts.next()?.parse::<f32>().ok()?;
    Some((temp, clock, util))
}

fn effect_to_kb_mode(effect: LightingEffect) -> u8 {
    match effect {
        LightingEffect::Static => 0,
        LightingEffect::Breathing => 1,
        LightingEffect::Neon => 2,
        LightingEffect::Wave => 3,
        LightingEffect::Zoom => 5,
        LightingEffect::Meteor => 6,
        LightingEffect::Ripple => 7,
        // All software-driven effects keep EC in Static (0) and animate via SetGamingRgbKb
        _ => 0,
    }
}

fn kb_mode_to_effect(mode: u8) -> LightingEffect {
    match mode {
        1 => LightingEffect::Breathing,
        2 => LightingEffect::Neon,
        3 => LightingEffect::Wave,
        5 => LightingEffect::Zoom,
        6 => LightingEffect::Meteor,
        7 => LightingEffect::Ripple,
        _ => LightingEffect::Static,
    }
}

impl HardwareBackend for LiveWindowsBackend {
    fn set_performance_mode(&self, mode: PerformanceMode) -> Result<(), ServiceError> {
        let (core, vram) = match mode {
            PerformanceMode::Turbo => (100, 200),
            _ => (0, 0),
        };
        validate_oc_offsets(core, vram)?;
        // `#42`: AcerHardwareService `kSvcCmdSetOperationMode` uses `SetGamingMiscSetting(((mode) << 8) | 0x0B)`.
        exec_acer_gaming_method(
            methods::SET_GAMING_MISC_SETTING,
            pack_misc_setting(mode.as_u8() as u32),
        )?;
        if let Err(err) = apply_gpu_oc(core, vram) {
            tracing::warn!("NvAPI_GPU_SetPstates20({core}, {vram}) skipped/failed: {err}");
        }
        Ok(())
    }

    fn set_fan_control(&self, fan: &FanControlState) -> Result<(), ServiceError> {
        match fan.mode {
            FanMode::Auto => {
                exec_acer_gaming_method(
                    methods::SET_GAMING_FAN_BEHAVIOR,
                    FAN_BEHAVIOR_AUTO_CPU_GPU1,
                )?;
            }
            FanMode::Max => {
                exec_acer_gaming_method(
                    methods::SET_GAMING_FAN_BEHAVIOR,
                    FAN_BEHAVIOR_MANUAL_CPU_GPU1,
                )?;
                exec_acer_gaming_method(
                    methods::SET_GAMING_FAN_SPEED,
                    pack_fan_speed(FAN_ID_CPU, 100),
                )?;
                exec_acer_gaming_method(
                    methods::SET_GAMING_FAN_SPEED,
                    pack_fan_speed(FAN_ID_GPU1, 100),
                )?;
            }
            FanMode::Custom => {
                exec_acer_gaming_method(
                    methods::SET_GAMING_FAN_BEHAVIOR,
                    FAN_BEHAVIOR_MANUAL_CPU_GPU1,
                )?;
                exec_acer_gaming_method(
                    methods::SET_GAMING_FAN_SPEED,
                    pack_fan_speed(FAN_ID_CPU, fan.cpu_duty_percent),
                )?;
                exec_acer_gaming_method(
                    methods::SET_GAMING_FAN_SPEED,
                    pack_fan_speed(FAN_ID_GPU1, fan.gpu_duty_percent),
                )?;
            }
        }
        Ok(())
    }

    fn set_lighting(&self, lighting: &LightingConfig) -> Result<(), ServiceError> {
        // Step 1: Enable zones 1..4 via SetGamingLED (12 bytes, fallback 8 bytes)
        if exec_acer_gaming_method_bytes(methods::SET_GAMING_LED, &pack_gaming_led_enable_12())
            .is_err()
        {
            if let Err(err) =
                exec_acer_gaming_method_bytes(methods::SET_GAMING_LED, &pack_gaming_led_enable_8())
            {
                tracing::warn!("SetGamingLED enable skipped/unsupported: {err}");
            }
        }

        // Step 2a: Apply mode/speed/brightness/direction/color via SetGamingKBBacklight (16 bytes)
        // BEFORE per-zone SetGamingRgbKb so Static/software modes are not overwritten by z0.
        // Per AcerECKeyboardController.dll (0x56c7..0x56ec), Static (mode 0) passes speed=0, dir=0, rgb=0.
        let brightness_pct = lighting.brightness.min(5) * 20;
        let mode = effect_to_kb_mode(lighting.effect);
        let z0 = lighting.zones[0];
        let payload = if mode == 0 {
            pack_kb_backlight_16(0, 0, brightness_pct, 0, 0, 0, 0)
        } else {
            pack_kb_backlight_16(
                mode,
                lighting.speed,
                brightness_pct,
                lighting.direction,
                z0.r,
                z0.g,
                z0.b,
            )
        };
        exec_acer_gaming_method_bytes(methods::SET_GAMING_KB_BACKLIGHT, &payload)?;

        // Step 2b: Set per-zone RGB via SetGamingRgbKb (u64 + 30ms sleep) for Static/software modes
        if lighting.effect == LightingEffect::Static || lighting.effect.is_software_driven() {
            for (idx, zone) in lighting.zones.iter().enumerate() {
                let mask = 1u8 << idx;
                let packed = pack_rgb_kb_zone(mask, zone.r, zone.g, zone.b);
                if let Err(err) = exec_acer_gaming_method(methods::SET_GAMING_RGB_KB, packed) {
                    tracing::warn!("SetGamingRgbKb zone {} skipped/unsupported: {err}", idx + 1);
                }
            }
        }
        Ok(())
    }

    fn set_toggles(&self, toggles: &SystemToggles) -> Result<(), ServiceError> {
        let target_mux = toggles.effective_mux_mode();
        if self.get_gpu_mux_mode().ok() != Some(target_mux) {
            exec_acer_gaming_method(
                methods::SET_GAMING_MISC_SETTING,
                pack_mux_mode(target_mux),
            )?;
        }
        exec_acer_gaming_method(
            methods::SET_GAMING_MISC_SETTING,
            pack_boot_sound(toggles.boot_sound_enabled),
        )?;
        exec_acer_gaming_method(
            methods::SET_GAMING_PROFILE,
            pack_lcd_overdrive(toggles.lcd_overdrive),
        )?;
        if let Err(err) = apply_bluelight_shield(toggles.bluelight) {
            tracing::warn!("apply_bluelight_shield skipped/failed: {err}");
        }
        if let Err(err) = set_sticky_keys(toggles.sticky_keys) {
            tracing::warn!("set_sticky_keys skipped/failed: {err}");
        }
        if let Err(err) = set_battery_charge_limit_80(toggles.battery_charge_limit_80) {
            tracing::warn!("BatteryControl 80% charge limit skipped/failed: {err}");
        }
        static USB_CHARGE_SUPPORTED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        let supported = *USB_CHARGE_SUPPORTED.get_or_init(|| {
            match exec_acer_generic_method("GetFunction", 0x0102) {
                Ok(v) if (v & 0xFF) == 0 => true,
                Ok(v) => {
                    tracing::debug!(
                        "AcerGenericMethod USBCharge not supported by this BIOS (0x{v:X})"
                    );
                    false
                }
                Err(err) => {
                    tracing::debug!("AcerGenericMethod USBCharge probe failed: {err}");
                    false
                }
            }
        });
        if supported {
            let usb_cmd = ((toggles.usb_charge_threshold as u64) << 24)
                | ((u64::from(toggles.usb_power_off_charging)) << 16)
                | 0x1103;
            if let Err(err) = exec_acer_generic_method("SetFunction", usb_cmd) {
                tracing::warn!("AcerGenericMethod USBCharge failed: {err}");
            }
        }
        Ok(())
    }

    fn read_telemetry(&self) -> Result<HardwareTelemetry, ServiceError> {
        let _sys_info = exec_acer_gaming_method(methods::GET_GAMING_SYS_INFO, 2).unwrap_or(0);
        let cpu_duty = exec_acer_gaming_method(methods::GET_GAMING_FAN_SPEED, FAN_ID_CPU as u64)
            .map(|v| ((v >> 8) & 0xFF) as u8)
            .unwrap_or(0);
        let gpu_duty = exec_acer_gaming_method(methods::GET_GAMING_FAN_SPEED, FAN_ID_GPU1 as u64)
            .map(|v| ((v >> 8) & 0xFF) as u8)
            .unwrap_or(0);
        let cpu_temp_c = read_acpi_thermal_zone_c().unwrap_or(0.0);
        let (gpu_temp_c, gpu_clock_mhz, gpu_usage_percent) =
            query_nvidia_smi().unwrap_or((0.0, 0, 0.0));

        Ok(HardwareTelemetry {
            cpu_temp_c,
            gpu_temp_c,
            gpu_clock_mhz,
            gpu_usage_percent,
            cpu_fan_duty_percent: cpu_duty,
            gpu_fan_duty_percent: gpu_duty,
            ..Default::default()
        })
    }
}
