//! Core domain types for Predator PHN16-71 aligned with PredatorSense 5.2.109 protocol IDs.

use serde::{Deserialize, Serialize};

/// PredatorSense performance modes (`OPERATING_MODE` values from `re-electron-protocol.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[repr(u8)]
pub enum PerformanceMode {
    Quiet = 0,
    #[default]
    Default = 1,
    Extreme = 4,
    Turbo = 5,
    Eco = 6,
}

impl PerformanceMode {
    /// Primary AC performance modes in UI order.
    pub const ALL: [Self; 4] = [Self::Quiet, Self::Default, Self::Extreme, Self::Turbo];
    /// All modes including Eco.
    pub const ALL_WITH_ECO: [Self; 5] =
        [Self::Quiet, Self::Default, Self::Extreme, Self::Turbo, Self::Eco];

    pub fn as_u8(self) -> u8 {
        self as u8
    }

    pub fn from_u8(val: u8) -> Option<Self> {
        match val {
            0 => Some(Self::Quiet),
            1 => Some(Self::Default),
            4 => Some(Self::Extreme),
            5 => Some(Self::Turbo),
            6 => Some(Self::Eco),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Quiet => "Quiet",
            Self::Default => "Default",
            Self::Extreme => "Extreme",
            Self::Turbo => "Turbo",
            Self::Eco => "Eco",
        }
    }

    /// Cycles through the 4 primary AC performance modes: Quiet -> Default -> Extreme -> Turbo -> Quiet.
    pub fn next_cycled(self) -> Self {
        match self {
            Self::Quiet => Self::Default,
            Self::Default => Self::Extreme,
            Self::Extreme => Self::Turbo,
            Self::Turbo | Self::Eco => Self::Quiet,
        }
    }
}

/// Physical Mode/Turbo key behavior (`ModeSwitchKey` in `re-electron-protocol.md` / `#34`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[repr(u8)]
pub enum ModeSwitchKey {
    #[default]
    CycleModes = 0,
    ToggleTurbo = 1,
    Disabled = 2,
}

impl ModeSwitchKey {
    pub fn as_u8(self) -> u8 {
        self as u8
    }

    pub fn from_u8(val: u8) -> Self {
        match val {
            1 => Self::ToggleTurbo,
            2 => Self::Disabled,
            _ => Self::CycleModes,
        }
    }
}

/// Fan control mode (`FAN_CONTROL` `mode` values: `Auto=0`, `Max=1`, `Custom=2`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[repr(u8)]
pub enum FanMode {
    #[default]
    Auto = 0,
    Max = 1,
    Custom = 2,
}

impl FanMode {
    pub fn as_u8(self) -> u8 {
        self as u8
    }
}

/// Single point on a custom fan curve (temperature in Celsius -> fan duty %).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FanCurvePoint {
    pub temp_c: u8,
    pub duty_percent: u8,
}

/// Fan control state for CPU and GPU fans.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FanControlState {
    pub mode: FanMode,
    #[serde(default)]
    pub use_curve: bool,
    pub cpu_duty_percent: u8,
    pub gpu_duty_percent: u8,
    pub cpu_curve: Vec<FanCurvePoint>,
    pub gpu_curve: Vec<FanCurvePoint>,
}

impl Default for FanControlState {
    fn default() -> Self {
        Self {
            mode: FanMode::Auto,
            use_curve: false,
            cpu_duty_percent: 40,
            gpu_duty_percent: 40,
            cpu_curve: Self::daily_cpu_curve(),
            gpu_curve: Self::daily_gpu_curve(),
        }
    }
}

impl FanControlState {
    /// Daily balanced curve (quiet for coding/IDA, cool for gaming — used on Extreme/Default/Quiet).
    pub fn daily_cpu_curve() -> Vec<FanCurvePoint> {
        vec![
            FanCurvePoint { temp_c: 45, duty_percent: 20 },
            FanCurvePoint { temp_c: 65, duty_percent: 45 },
            FanCurvePoint { temp_c: 78, duty_percent: 75 },
            FanCurvePoint { temp_c: 88, duty_percent: 100 },
        ]
    }

    pub fn daily_gpu_curve() -> Vec<FanCurvePoint> {
        vec![
            FanCurvePoint { temp_c: 45, duty_percent: 20 },
            FanCurvePoint { temp_c: 60, duty_percent: 45 },
            FanCurvePoint { temp_c: 72, duty_percent: 75 },
            FanCurvePoint { temp_c: 82, duty_percent: 100 },
        ]
    }

    /// Try-hard / Max FPS curve (aggressive cooling for sustained Turbo gaming).
    pub fn tryhard_cpu_curve() -> Vec<FanCurvePoint> {
        vec![
            FanCurvePoint { temp_c: 45, duty_percent: 30 },
            FanCurvePoint { temp_c: 60, duty_percent: 55 },
            FanCurvePoint { temp_c: 72, duty_percent: 85 },
            FanCurvePoint { temp_c: 82, duty_percent: 100 },
        ]
    }

    pub fn tryhard_gpu_curve() -> Vec<FanCurvePoint> {
        vec![
            FanCurvePoint { temp_c: 45, duty_percent: 30 },
            FanCurvePoint { temp_c: 58, duty_percent: 55 },
            FanCurvePoint { temp_c: 68, duty_percent: 85 },
            FanCurvePoint { temp_c: 78, duty_percent: 100 },
        ]
    }

    /// When `mode == Custom` and `use_curve == true`, selects the Daily curve for `Extreme`
    /// (and `Default`/`Quiet`/`Eco`) or the Try-hard curve for `Turbo`. Leaves `Auto`/`Max` untouched.
    pub fn sync_custom_curve_for_mode(&mut self, perf: PerformanceMode) {
        if self.mode != FanMode::Custom || !self.use_curve {
            return;
        }
        match perf {
            PerformanceMode::Turbo => {
                self.cpu_curve = Self::tryhard_cpu_curve();
                self.gpu_curve = Self::tryhard_gpu_curve();
            }
            PerformanceMode::Extreme
            | PerformanceMode::Default
            | PerformanceMode::Quiet
            | PerformanceMode::Eco => {
                self.cpu_curve = Self::daily_cpu_curve();
                self.gpu_curve = Self::daily_gpu_curve();
            }
        }
    }
}

/// Linearly interpolates a fan duty percentage (`0..=100`) from `points` for `temp_c`.
pub fn interpolate_fan_curve(points: &[FanCurvePoint], temp_c: f32) -> u8 {
    if points.is_empty() {
        return 40;
    }
    let mut sorted = points.to_vec();
    sorted.sort_by_key(|p| p.temp_c);

    if temp_c <= sorted[0].temp_c as f32 {
        return sorted[0].duty_percent.min(100);
    }
    let last = sorted[sorted.len() - 1];
    if temp_c >= last.temp_c as f32 {
        return last.duty_percent.min(100);
    }

    for pair in sorted.windows(2) {
        let a = pair[0];
        let b = pair[1];
        if temp_c >= a.temp_c as f32 && temp_c <= b.temp_c as f32 {
            let span = (b.temp_c as f32) - (a.temp_c as f32);
            if span <= f32::EPSILON {
                return b.duty_percent.min(100);
            }
            let ratio = (temp_c - a.temp_c as f32) / span;
            let duty = (a.duty_percent as f32) + ratio * ((b.duty_percent as f32) - (a.duty_percent as f32));
            return duty.round().clamp(0.0, 100.0) as u8;
        }
    }
    last.duty_percent.min(100)
}

/// Asymmetric EMA + hysteresis fan controller that prevents rapid fan hunting and RGB flicker.
#[derive(Debug, Clone, Default)]
pub struct ThermalFanSmoother {
    smoothed_temp_c: Option<f32>,
    current_duty: Option<u8>,
    cooldown_secs: f32,
}

impl ThermalFanSmoother {
    /// Clears the held fan duty (e.g. after a mode or curve change) while keeping EMA temperature.
    pub fn reset_duty(&mut self) {
        self.current_duty = None;
        self.cooldown_secs = 0.0;
    }

    /// Updates smoothed temperature and returns `(smoothed_temp_c, target_duty_percent)`.
    pub fn update(&mut self, curve: &[FanCurvePoint], raw_temp_c: f32, elapsed_secs: f32) -> (f32, u8) {
        let ema = match self.smoothed_temp_c {
            None => raw_temp_c,
            Some(prev) => {
                // Fast reaction when heating up, slower decay on brief 1-2s CPU dips.
                let alpha = if raw_temp_c >= prev { 0.45 } else { 0.15 };
                prev + alpha * (raw_temp_c - prev)
            }
        };
        self.smoothed_temp_c = Some(ema);

        let desired = interpolate_fan_curve(curve, ema);
        let next_duty = match self.current_duty {
            None => {
                self.cooldown_secs = 0.0;
                desired
            }
            Some(cur) if desired > cur => {
                if desired - cur >= 4 || (desired >= 95 && cur < 95) {
                    self.cooldown_secs = 0.0;
                    desired
                } else {
                    cur
                }
            }
            Some(cur) if desired < cur => {
                self.cooldown_secs += elapsed_secs.max(0.0);
                // Hold high fan speed for at least 6s, then step down gradually (max 5% per step).
                if cur - desired >= 5 && self.cooldown_secs >= 6.0 {
                    let step = (cur - desired).min(5);
                    self.cooldown_secs = 4.0;
                    cur - step
                } else {
                    cur
                }
            }
            Some(cur) => {
                self.cooldown_secs = 0.0;
                cur
            }
        };
        self.current_duty = Some(next_duty);
        (ema, next_duty)
    }

    /// Updates only the smoothed temperature (used when Custom fan curve is disabled).
    pub fn update_temp_only(&mut self, raw_temp_c: f32) -> f32 {
        let ema = match self.smoothed_temp_c {
            None => raw_temp_c,
            Some(prev) => {
                let alpha = if raw_temp_c >= prev { 0.45 } else { 0.15 };
                prev + alpha * (raw_temp_c - prev)
            }
        };
        self.smoothed_temp_c = Some(ema);
        ema
    }
}

/// RGB color triplet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RgbColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl RgbColor {
    /// Formats as `#rrggbb` lowercase hex matching `LIGHTING` JSON payloads.
    pub fn to_hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }
}

/// Helios / 4-zone keyboard RGB lighting effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum LightingEffect {
    #[default]
    Static,
    Breathing,
    Wave,
    Neon,
    Zoom,
    Meteor,
    Ripple,
    /// Software-driven: CPU (zones 1-2) & GPU (zones 3-4) temperature gradient.
    ThermalReactive,
    /// Software-driven: Windows audio peak visualizer.
    AudioVisualizer,
    /// Software-driven: syncs keyboard color to PerformanceMode.
    ModeSync,
    /// Software-driven: Knight Rider scanning pulse across 4 zones.
    KnightRider,
    /// Software-driven: flickering campfire embers across 4 zones.
    Fire,
    /// Software-driven: smooth multi-color gradient wave across 4 zones.
    GradientWave,
    /// Software-driven: samples screen colors onto the 4 zones.
    Ambilight,
}

impl LightingEffect {
    pub const HARDWARE_ALL: [Self; 7] = [
        Self::Static,
        Self::Breathing,
        Self::Wave,
        Self::Neon,
        Self::Zoom,
        Self::Meteor,
        Self::Ripple,
    ];

    pub const SMART_ALL: [Self; 7] = [
        Self::ThermalReactive,
        Self::AudioVisualizer,
        Self::ModeSync,
        Self::KnightRider,
        Self::Fire,
        Self::GradientWave,
        Self::Ambilight,
    ];

    pub const ALL: [Self; 14] = [
        Self::Static,
        Self::Breathing,
        Self::Wave,
        Self::Neon,
        Self::Zoom,
        Self::Meteor,
        Self::Ripple,
        Self::ThermalReactive,
        Self::AudioVisualizer,
        Self::ModeSync,
        Self::KnightRider,
        Self::Fire,
        Self::GradientWave,
        Self::Ambilight,
    ];

    /// Returns `true` when the effect is animated in real time by the Rust daemon via `SetGamingRgbKb`.
    pub fn is_software_driven(self) -> bool {
        matches!(
            self,
            Self::ThermalReactive
                | Self::AudioVisualizer
                | Self::ModeSync
                | Self::KnightRider
                | Self::Fire
                | Self::GradientWave
                | Self::Ambilight
        )
    }

    /// Protocol string sent in `LIGHTING` `Parameter.effect`.
    pub fn as_protocol_str(self) -> &'static str {
        match self {
            Self::Static => "STATIC",
            Self::Breathing => "BREATHING",
            Self::Wave => "WAVE",
            Self::Neon => "NEON",
            Self::Zoom => "ZOOM",
            Self::Meteor => "METEOR",
            Self::Ripple => "RIPPLE",
            Self::ThermalReactive => "THERMAL_REACTIVE",
            Self::AudioVisualizer => "AUDIO_VISUALIZER",
            Self::ModeSync => "MODE_SYNC",
            Self::KnightRider => "KNIGHT_RIDER",
            Self::Fire => "FIRE",
            Self::GradientWave => "GRADIENT_WAVE",
            Self::Ambilight => "AMBILIGHT",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Static => "Static",
            Self::Breathing => "Breathing",
            Self::Wave => "Wave",
            Self::Neon => "Neon",
            Self::Zoom => "Zoom",
            Self::Meteor => "Meteor",
            Self::Ripple => "Ripple",
            Self::ThermalReactive => "Thermal Reactive",
            Self::AudioVisualizer => "Audio Visualizer",
            Self::ModeSync => "Mode Sync",
            Self::KnightRider => "Knight Rider",
            Self::Fire => "Fire",
            Self::GradientWave => "Gradient Wave",
            Self::Ambilight => "Ambilight",
        }
    }
}

/// Keyboard 4-zone RGB & Helios lighting configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LightingConfig {
    pub effect: LightingEffect,
    pub brightness: u8,
    pub speed: u8,
    pub direction: u8,
    pub zones: [RgbColor; 4],
    pub lightbar_enabled: bool,
}

impl Default for LightingConfig {
    fn default() -> Self {
        let cyan = RgbColor { r: 0, g: 174, b: 199 };
        Self {
            effect: LightingEffect::Static,
            brightness: 5,
            speed: 5,
            direction: 1,
            zones: [cyan; 4],
            lightbar_enabled: true,
        }
    }
}

/// Acer TrueHarmony / DTS audio profile (`SOUND_MODE` `mode` values).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[repr(u8)]
pub enum TrueHarmonyMode {
    #[default]
    Auto = 0,
    Music = 1,
    Movie = 2,
    Game = 3,
    Voice = 4,
    Shooter = 5,
    Rpg = 6,
    Strategy = 10,
}

impl TrueHarmonyMode {
    pub fn as_u8(self) -> u8 {
        self as u8
    }
}

/// Bluelight Shield™ preset (`#70` / `#72`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum BluelightMode {
    #[default]
    Off,
    Low,
    Medium,
    High,
    LongHour,
}

impl BluelightMode {
    pub const ALL: [Self; 5] = [
        Self::Off,
        Self::Low,
        Self::Medium,
        Self::High,
        Self::LongHour,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
            Self::LongHour => "Long Hour",
        }
    }
}

/// GPU Display / MUX Switch mode (`SetGamingMiscSetting` sub-command `0x02`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[repr(u8)]
pub enum GpuMuxMode {
    /// Automatic Select (NVIDIA Advanced Optimus / DDS, WMI value `1`).
    AutomaticSelect = 1,
    /// Optimus / Hybrid Graphics (`2`).
    #[default]
    Optimus = 2,
    /// Discrete NVIDIA GPU Only (`3`).
    DiscreteOnly = 3,
}

impl GpuMuxMode {
    pub const ALL: [Self; 3] = [Self::AutomaticSelect, Self::Optimus, Self::DiscreteOnly];

    pub fn from_wmi_byte(b: u8) -> Self {
        match b {
            1 => Self::AutomaticSelect,
            3 => Self::DiscreteOnly,
            _ => Self::Optimus,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::AutomaticSelect => "Automatic Select",
            Self::Optimus => "Optimus",
            Self::DiscreteOnly => "Discrete GPU Only",
        }
    }
}

/// Hardware/OS feature toggles for PHN16-71.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SystemToggles {
    /// Discrete GPU only (MUX switch `GPU_MODE`) vs MSHybrid.
    pub mux_discrete_only: bool,
    /// Explicit 3-way GPU Display / MUX mode (`AutomaticSelect`, `Optimus`, `DiscreteOnly`).
    #[serde(default)]
    pub gpu_mux_mode: Option<GpuMuxMode>,
    /// AC/DC mode / power behavior toggle.
    pub acdc_mode: bool,
    /// Boot animation & sound enabled (`BOOT_SOUND`).
    pub boot_sound_enabled: bool,
    /// USB power-off charging enabled (`USBCharge`).
    pub usb_power_off_charging: bool,
    /// USB power-off charging battery stop threshold (`10`, `20`, `30`).
    #[serde(default = "default_usb_charge_threshold")]
    pub usb_charge_threshold: u8,
    /// LCD Overdrive enabled.
    pub lcd_overdrive: bool,
    /// Bluelight Shield™ preset.
    #[serde(default)]
    pub bluelight: BluelightMode,
    /// Windows Sticky Keys enabled.
    #[serde(default)]
    pub sticky_keys: bool,
    /// Keyboard backlight auto-off after 30s idle.
    #[serde(default)]
    pub kb_backlight_timeout_30s: bool,
    /// Battery charge limit (80% Optimized Battery Charging).
    #[serde(default)]
    pub battery_charge_limit_80: bool,
    /// TrueHarmony / DTS audio preset (`SOUND_MODE`).
    pub true_harmony: TrueHarmonyMode,
}

fn default_usb_charge_threshold() -> u8 {
    20
}

impl SystemToggles {
    pub fn effective_mux_mode(&self) -> GpuMuxMode {
        self.gpu_mux_mode.unwrap_or(if self.mux_discrete_only {
            GpuMuxMode::DiscreteOnly
        } else {
            GpuMuxMode::Optimus
        })
    }
}

impl Default for SystemToggles {
    fn default() -> Self {
        Self {
            mux_discrete_only: false,
            gpu_mux_mode: None,
            acdc_mode: true,
            boot_sound_enabled: true,
            usb_power_off_charging: false,
            usb_charge_threshold: 20,
            lcd_overdrive: true,
            bluelight: BluelightMode::Off,
            sticky_keys: false,
            kb_backlight_timeout_30s: false,
            battery_charge_limit_80: false,
            true_harmony: TrueHarmonyMode::Auto,
        }
    }
}

/// Scenario profile bundling performance, fan, lighting, and system toggles.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScenarioProfile {
    pub name: String,
    pub performance_mode: PerformanceMode,
    pub dc_mode: PerformanceMode,
    pub fan_control: FanControlState,
    pub lighting: LightingConfig,
    pub toggles: SystemToggles,
    pub app_names: Vec<String>,
    pub enabled: bool,
}

/// Game Sync binding (executable path -> scenario profile name).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameSyncProfile {
    pub game_name: String,
    pub exe_path: String,
    pub scenario_name: String,
    pub enabled: bool,
}

/// App Preload entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppPreloadConfig {
    pub app_name: String,
    pub exe_path: String,
    pub enabled: bool,
}

/// Live hardware monitoring telemetry snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct HardwareTelemetry {
    pub cpu_temp_c: f32,
    pub gpu_temp_c: f32,
    pub system_temp_c: f32,
    pub cpu_usage_percent: f32,
    pub gpu_usage_percent: f32,
    pub cpu_clock_mhz: u32,
    pub gpu_clock_mhz: u32,
    pub cpu_fan_rpm: u32,
    pub gpu_fan_rpm: u32,
    pub cpu_fan_duty_percent: u8,
    pub gpu_fan_duty_percent: u8,
    pub ram_usage_percent: f32,
    pub on_ac_power: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fan_curve_interpolates_and_clamps() {
        let curve = [
            FanCurvePoint { temp_c: 40, duty_percent: 20 },
            FanCurvePoint { temp_c: 60, duty_percent: 50 },
            FanCurvePoint { temp_c: 80, duty_percent: 80 },
            FanCurvePoint { temp_c: 90, duty_percent: 100 },
        ];
        assert_eq!(interpolate_fan_curve(&curve, 30.0), 20);
        assert_eq!(interpolate_fan_curve(&curve, 50.0), 35);
        assert_eq!(interpolate_fan_curve(&curve, 85.0), 90);
        assert_eq!(interpolate_fan_curve(&curve, 100.0), 100);
    }

    #[test]
    fn custom_curve_syncs_for_extreme_and_turbo_only_when_custom_curve_enabled() {
        let mut fc = FanControlState {
            mode: FanMode::Auto,
            use_curve: true,
            ..Default::default()
        };
        fc.sync_custom_curve_for_mode(PerformanceMode::Turbo);
        assert_eq!(fc.cpu_curve, FanControlState::daily_cpu_curve()); // untouched in Auto

        fc.mode = FanMode::Custom;
        fc.sync_custom_curve_for_mode(PerformanceMode::Turbo);
        assert_eq!(fc.cpu_curve, FanControlState::tryhard_cpu_curve());
        assert_eq!(fc.gpu_curve, FanControlState::tryhard_gpu_curve());

        fc.sync_custom_curve_for_mode(PerformanceMode::Extreme);
        assert_eq!(fc.cpu_curve, FanControlState::daily_cpu_curve());
        assert_eq!(fc.gpu_curve, FanControlState::daily_gpu_curve());
    }

    #[test]
    fn thermal_fan_smoother_holds_before_ramping_down() {
        let curve = FanControlState::daily_cpu_curve();
        let mut s = ThermalFanSmoother::default();
        let (_, d0) = s.update(&curve, 85.0, 2.0);
        assert_eq!(d0, 93);

        // Brief dip to 60C should not immediately drop fan speed.
        let (t1, d1) = s.update(&curve, 60.0, 2.0);
        assert!(t1 > 75.0);
        assert_eq!(d1, 93);

        // After sustained cool temps >= 6s, fan steps down gradually (at most 5% per step).
        for _ in 0..4 {
            let _ = s.update(&curve, 50.0, 2.0);
        }
        let (_, d_cool) = s.update(&curve, 50.0, 2.0);
        assert!((65..93).contains(&d_cool));
    }
}
