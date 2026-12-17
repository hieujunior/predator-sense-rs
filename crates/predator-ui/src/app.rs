//! Main `egui`/`eframe` dashboard and background coordinator for PredatorSense RS (PHN16-71).

use std::path::PathBuf;
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

use eframe::egui;
use predator_core::{
    interpolate_fan_curve, BluelightMode, FanMode, GpuMuxMode, HardwareTelemetry, LightingEffect,
    ModeSwitchKey, PerformanceMode, PersistedConfig, RgbColor,
};
use predator_service::system_settings::{apply_boot_logo, restore_boot_logo, windows_idle_ms};
use predator_service::wmi_acer::ApgeHardwareEvent;
use predator_service::{
    HardwareBackend, LiveWindowsBackend, ServiceDaemon, ServiceMode, StateSnapshot,
};
use tray_icon::menu::MenuEvent;
use tray_icon::{MouseButton, TrayIconEvent};

use crate::hotkey::bring_main_window_to_front;
use crate::osd::show_mode_osd;
use crate::tray::{TrayIdStrings, TrayState};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NavTab {
    Home,
    Fans,
    Lighting,
    Settings,
}

struct SharedState {
    daemon: ServiceDaemon<LiveWindowsBackend>,
    draft: StateSnapshot,
    mode_switch_key: ModeSwitchKey,
    pre_turbo_mode: PerformanceMode,
    telemetry: HardwareTelemetry,
    last_curve_cpu_duty: Option<u8>,
    last_curve_gpu_duty: Option<u8>,
    kb_dimmed_by_idle: bool,
    config_path: PathBuf,
    last_cfg_mtime: Option<std::time::SystemTime>,
    admin_warning: Option<String>,
    status_line: String,
    allow_close: bool,
}

impl SharedState {
    fn persist_current(&mut self) {
        if let Err(err) = save_persisted(&self.config_path, &self.draft, self.mode_switch_key) {
            tracing::warn!("Failed to save config {}: {err}", self.config_path.display());
        } else {
            self.last_cfg_mtime = std::fs::metadata(&self.config_path)
                .and_then(|m| m.modified())
                .ok();
        }
    }

    fn apply_draft(&mut self) {
        self.persist_current();
        match self.daemon.apply_snapshot(self.draft.clone()) {
            Ok(()) => {
                self.admin_warning = None;
                self.status_line = format!(
                    "Applied {:?} | Fan: {:?} | Brightness: {}/5",
                    self.draft.performance_mode,
                    self.draft.fan_control.mode,
                    self.draft.lighting.brightness,
                );
            }
            Err(err) => {
                self.status_line = format!("Apply failed: {err}");
            }
        }
    }

    fn handle_apge_event(&mut self, ev: ApgeHardwareEvent, ctx: Option<&egui::Context>) -> bool {
        let mut need_show = false;
        match ev {
            ApgeHardwareEvent::TurboKey => match self.mode_switch_key {
                ModeSwitchKey::CycleModes => {
                    self.draft.performance_mode = self.draft.performance_mode.next_cycled();
                    self.apply_draft();
                    show_mode_osd(self.draft.performance_mode);
                    if let Some(c) = ctx {
                        c.request_repaint();
                    }
                }
                ModeSwitchKey::ToggleTurbo => {
                    if self.draft.performance_mode == PerformanceMode::Turbo {
                        self.draft.performance_mode = self.pre_turbo_mode;
                    } else {
                        self.pre_turbo_mode = self.draft.performance_mode;
                        self.draft.performance_mode = PerformanceMode::Turbo;
                    }
                    self.apply_draft();
                    show_mode_osd(self.draft.performance_mode);
                    if let Some(c) = ctx {
                        c.request_repaint();
                    }
                }
                ModeSwitchKey::Disabled => {}
            },
            ApgeHardwareEvent::PredatorSenseKey => {
                self.status_line = "PredatorSense key pressed".to_string();
                need_show = true;
            }
            ApgeHardwareEvent::AcStatus(on_ac) => {
                self.telemetry.on_ac_power = on_ac;
            }
            ApgeHardwareEvent::BatteryBoost(_) => {}
        }
        need_show
    }

    fn handle_telemetry(&mut self, sample: HardwareTelemetry) {
        self.telemetry = sample;
        // Fan Curve hardware writes are handled exclusively by `--daemon` (`set_fan_control` only,
        // without re-applying lighting) so the keyboard never flashes while the GUI is open.
        if self.draft.fan_control.mode == FanMode::Custom && self.draft.fan_control.use_curve {
            self.draft.fan_control.cpu_duty_percent = interpolate_fan_curve(
                &self.draft.fan_control.cpu_curve,
                self.telemetry.cpu_temp_c,
            );
            self.draft.fan_control.gpu_duty_percent = interpolate_fan_curve(
                &self.draft.fan_control.gpu_curve,
                self.telemetry.gpu_temp_c,
            );
        }
    }
}

pub struct PredatorApp {
    active_tab: NavTab,
    shared: Arc<Mutex<SharedState>>,
    _tray: Option<TrayState>,
    autostart_enabled: bool,
    boot_logo_path: String,
    hide_on_first_frame: bool,
}

impl PredatorApp {
    pub fn new_with_ctx(ctx: Option<egui::Context>, start_minimized: bool) -> Self {
        Self::init(true, ctx, start_minimized)
    }

    fn init(spawn_workers: bool, ctx: Option<egui::Context>, start_minimized: bool) -> Self {
        let live = LiveWindowsBackend::new();
        let config_path = PersistedConfig::default_path();

        let (mut draft, mode_switch_key, loaded_persisted) =
            match PersistedConfig::load_from_file(&config_path) {
                Ok(cfg) => (
                    StateSnapshot {
                        performance_mode: cfg.performance_mode,
                        fan_control: cfg.fan_control,
                        lighting: cfg.lighting,
                        toggles: cfg.toggles,
                    },
                    cfg.mode_switch_key,
                    true,
                ),
                Err(_) => (StateSnapshot::default(), ModeSwitchKey::CycleModes, false),
            };

        let mut admin_warning = None;
        let status_line;
        let mut daemon = ServiceDaemon::new(ServiceMode::Live, live);

        if loaded_persisted {
            // Never silently overwrite BIOS MUX Switch from saved config on startup.
            let wmi_ok = match LiveWindowsBackend::new().get_gpu_mux_mode() {
                Ok(hw_mux) => {
                    draft.toggles.gpu_mux_mode = Some(hw_mux);
                    draft.toggles.mux_discrete_only = hw_mux == GpuMuxMode::DiscreteOnly;
                    true
                }
                Err(err) => {
                    admin_warning = Some(format!(
                        "Run as Administrator for live hardware control ({err})"
                    ));
                    false
                }
            };

            // If `--daemon` is already running, it owns the live hardware state — skip
            // `apply_snapshot` so opening the GUI via PredatorSense key never flashes the keyboard.
            if spawn_workers && crate::daemon::is_daemon_running() {
                status_line = if wmi_ok {
                    format!(
                        "Ready: {:?} | Fan: {:?}",
                        draft.performance_mode, draft.fan_control.mode
                    )
                } else {
                    "WMI unavailable — run as Administrator".to_string()
                };
            } else {
                match daemon.apply_snapshot(draft.clone()) {
                    Ok(()) => {
                        status_line = format!(
                            "Loaded saved config: {:?} | Fan: {:?}",
                            draft.performance_mode, draft.fan_control.mode
                        );
                    }
                    Err(err) => {
                        admin_warning = Some(format!(
                            "Run as Administrator for live hardware control ({err})"
                        ));
                        status_line = "WMI unavailable — run as Administrator".to_string();
                    }
                }
            }
        } else {
            match LiveWindowsBackend::new().read_state_snapshot() {
                Ok(hw_state) => {
                    draft = hw_state;
                    status_line = format!(
                        "Synced: {:?} | Fan: {:?} ({}%/{}%)",
                        draft.performance_mode,
                        draft.fan_control.mode,
                        draft.fan_control.cpu_duty_percent,
                        draft.fan_control.gpu_duty_percent,
                    );
                    let _ = save_persisted(&config_path, &draft, mode_switch_key);
                }
                Err(err) => {
                    admin_warning = Some(format!(
                        "Run as Administrator for live hardware control ({err})"
                    ));
                    status_line = "WMI unavailable — run as Administrator".to_string();
                }
            }
        }

        let pre_turbo_mode = if draft.performance_mode == PerformanceMode::Turbo {
            PerformanceMode::Default
        } else {
            draft.performance_mode
        };

        let last_cfg_mtime = std::fs::metadata(&config_path)
            .and_then(|m| m.modified())
            .ok();

        let shared = Arc::new(Mutex::new(SharedState {
            daemon,
            draft,
            mode_switch_key,
            pre_turbo_mode,
            telemetry: HardwareTelemetry::default(),
            last_curve_cpu_duty: None,
            last_curve_gpu_duty: None,
            kb_dimmed_by_idle: false,
            config_path,
            last_cfg_mtime,
            admin_warning,
            status_line,
            allow_close: false,
        }));

        // Tray, hotkeys, APGeEvent, Fan Curve & 30s Backlight are owned by the lightweight `--daemon` process.
        // Only spawn telemetry poller for live UI display.
        if spawn_workers {
            let telemetry_rx = spawn_telemetry_poller();
            spawn_coordinator_loop(shared.clone(), None, telemetry_rx, mpsc::channel().1, ctx);
        }

        let autostart_enabled = if spawn_workers {
            is_autostart_enabled()
        } else {
            false
        };

        Self {
            active_tab: NavTab::Home,
            shared,
            _tray: None,
            autostart_enabled,
            boot_logo_path: String::new(),
            hide_on_first_frame: start_minimized,
        }
    }

    fn render_home_dashboard(&mut self, ui: &mut egui::Ui, state: &mut SharedState) {
        ui.heading("Performance Mode (PHN16-71)");
        ui.add_space(4.0);

        let mut mode_changed = false;
        ui.columns(4, |cols| {
            for (idx, mode) in PerformanceMode::ALL.iter().enumerate() {
                let selected = state.draft.performance_mode == *mode;
                let subtitle = if *mode == PerformanceMode::Turbo {
                    "GPU +100 / +200 MHz"
                } else {
                    "Stock Clocks"
                };
                let label = format!("{}\n({}) • {}", mode.as_str(), mode.as_u8(), subtitle);
                if cols[idx]
                    .add_sized([0.0, 56.0], egui::Button::new(label).selected(selected))
                    .clicked()
                {
                    if *mode != PerformanceMode::Turbo {
                        state.pre_turbo_mode = *mode;
                    }
                    state.draft.performance_mode = *mode;
                    mode_changed = true;
                }
            }
        });
        if mode_changed {
            state
                .draft
                .fan_control
                .sync_custom_curve_for_mode(state.draft.performance_mode);
            state.last_curve_cpu_duty = None;
            state.last_curve_gpu_duty = None;
            state.apply_draft();
        }

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label("Physical Mode Key Action:");
            let mut key_changed = false;
            key_changed |= ui
                .selectable_value(
                    &mut state.mode_switch_key,
                    ModeSwitchKey::CycleModes,
                    "Cycle Modes",
                )
                .changed();
            key_changed |= ui
                .selectable_value(
                    &mut state.mode_switch_key,
                    ModeSwitchKey::ToggleTurbo,
                    "Toggle Turbo",
                )
                .changed();
            key_changed |= ui
                .selectable_value(
                    &mut state.mode_switch_key,
                    ModeSwitchKey::Disabled,
                    "Disabled",
                )
                .changed();
            if key_changed {
                state.persist_current();
            }
        });

        ui.separator();
        ui.heading("Live Telemetry");
        ui.columns(4, |cols| {
            cols[0].group(|ui| {
                ui.label("CPU Temp");
                ui.heading(format!("{:.1}°C", state.telemetry.cpu_temp_c));
            });
            cols[1].group(|ui| {
                ui.label("GPU Temp / Clock");
                ui.heading(format!("{:.0}°C", state.telemetry.gpu_temp_c));
                ui.label(format!("{} MHz", state.telemetry.gpu_clock_mhz));
            });
            cols[2].group(|ui| {
                ui.label("CPU Fan Target");
                ui.heading(format!("{}%", state.telemetry.cpu_fan_duty_percent));
            });
            cols[3].group(|ui| {
                ui.label("GPU Fan Target");
                ui.heading(format!("{}%", state.telemetry.gpu_fan_duty_percent));
            });
        });

        ui.separator();
        ui.heading("Quick 4-Zone Keyboard RGB");
        let mut rgb_changed = false;
        ui.horizontal(|ui| {
            for (idx, zone) in state.draft.lighting.zones.iter_mut().enumerate() {
                let mut rgb = [zone.r, zone.g, zone.b];
                ui.label(format!("Z{}", idx + 1));
                if ui.color_edit_button_srgb(&mut rgb).changed() {
                    zone.r = rgb[0];
                    zone.g = rgb[1];
                    zone.b = rgb[2];
                    rgb_changed = true;
                }
            }
            ui.separator();
            if ui
                .add(
                    egui::Slider::new(&mut state.draft.lighting.brightness, 0..=5)
                        .text("Brightness"),
                )
                .changed()
            {
                rgb_changed = true;
            }
        });
        if rgb_changed {
            state.apply_draft();
        }
    }

    fn render_fans_tab(&mut self, ui: &mut egui::Ui, state: &mut SharedState) {
        ui.heading("Fan Control");
        let mut changed = false;
        let mut fan_mode_or_curve_toggled = false;
        ui.horizontal(|ui| {
            fan_mode_or_curve_toggled |= ui
                .selectable_value(&mut state.draft.fan_control.mode, FanMode::Auto, "Auto (0)")
                .changed();
            fan_mode_or_curve_toggled |= ui
                .selectable_value(&mut state.draft.fan_control.mode, FanMode::Max, "Max (1)")
                .changed();
            fan_mode_or_curve_toggled |= ui
                .selectable_value(
                    &mut state.draft.fan_control.mode,
                    FanMode::Custom,
                    "Custom (2)",
                )
                .changed();
        });
        changed |= fan_mode_or_curve_toggled;
        if state.draft.fan_control.mode == FanMode::Custom {
            let curve_toggled = ui
                .checkbox(
                    &mut state.draft.fan_control.use_curve,
                    "Use Temperature Curve (auto: Extreme=Daily, Turbo=Try-hard)",
                )
                .changed();
            fan_mode_or_curve_toggled |= curve_toggled;
            changed |= curve_toggled;
            if fan_mode_or_curve_toggled {
                state
                    .draft
                    .fan_control
                    .sync_custom_curve_for_mode(state.draft.performance_mode);
                state.last_curve_cpu_duty = None;
                state.last_curve_gpu_duty = None;
            }

            if state.draft.fan_control.use_curve {
                ui.separator();
                ui.columns(2, |cols| {
                    cols[0].label("CPU Fan Curve (Temp °C -> Duty %):");
                    for (idx, pt) in state.draft.fan_control.cpu_curve.iter_mut().enumerate() {
                        cols[0].horizontal(|ui| {
                            ui.label(format!("P{}", idx + 1));
                            changed |= ui
                                .add(egui::DragValue::new(&mut pt.temp_c).range(20..=105).suffix("°C"))
                                .changed();
                            changed |= ui
                                .add(egui::DragValue::new(&mut pt.duty_percent).range(0..=100).suffix("%"))
                                .changed();
                        });
                    }
                    cols[1].label("GPU Fan Curve (Temp °C -> Duty %):");
                    for (idx, pt) in state.draft.fan_control.gpu_curve.iter_mut().enumerate() {
                        cols[1].horizontal(|ui| {
                            ui.label(format!("P{}", idx + 1));
                            changed |= ui
                                .add(egui::DragValue::new(&mut pt.temp_c).range(20..=105).suffix("°C"))
                                .changed();
                            changed |= ui
                                .add(egui::DragValue::new(&mut pt.duty_percent).range(0..=100).suffix("%"))
                                .changed();
                        });
                    }
                });
            } else {
                changed |= ui
                    .add(
                        egui::Slider::new(&mut state.draft.fan_control.cpu_duty_percent, 0..=100)
                            .text("CPU Fan %"),
                    )
                    .changed();
                changed |= ui
                    .add(
                        egui::Slider::new(&mut state.draft.fan_control.gpu_duty_percent, 0..=100)
                            .text("GPU Fan %"),
                    )
                    .changed();
            }
        }
        if changed {
            state.apply_draft();
        }
    }

    fn render_lighting_tab(&mut self, ui: &mut egui::Ui, state: &mut SharedState) {
        ui.heading("Helios 4-Zone Keyboard RGB");
        let mut changed = false;

        ui.label(egui::RichText::new("Hardware EC Effects").strong());
        ui.horizontal_wrapped(|ui| {
            for eff in LightingEffect::HARDWARE_ALL {
                changed |= ui
                    .selectable_value(
                        &mut state.draft.lighting.effect,
                        eff,
                        eff.display_name(),
                    )
                    .changed();
            }
        });

        ui.add_space(4.0);
        ui.label(egui::RichText::new("Smart & Reactive Effects (Daemon-Driven)").strong());
        ui.horizontal_wrapped(|ui| {
            for eff in LightingEffect::SMART_ALL {
                changed |= ui
                    .selectable_value(
                        &mut state.draft.lighting.effect,
                        eff,
                        eff.display_name(),
                    )
                    .changed();
            }
        });

        let hint = match state.draft.lighting.effect {
            LightingEffect::ThermalReactive => {
                "Zones 1-2 follow CPU temp, Zones 3-4 follow GPU temp (Green -> Yellow -> Orange -> Red)."
            }
            LightingEffect::AudioVisualizer => {
                "4 zones pulse in real time with Windows audio output (WASAPI peak meter)."
            }
            LightingEffect::ModeSync => {
                "Automatically matches keyboard color to active Performance Mode (Quiet/Default/Extreme/Turbo)."
            }
            LightingEffect::KnightRider => {
                "Scanning light pulse bouncing across the 4 zones using Zone 1 color."
            }
            LightingEffect::Fire => "Warm flickering campfire embers across all 4 zones.",
            LightingEffect::GradientWave => {
                "Smooth shifting wave cycling through your 4 zone colors below."
            }
            LightingEffect::Ambilight => {
                "Samples primary monitor colors in real time onto the 4 keyboard zones."
            }
            _ => "Hardware EC effect — select brightness, speed, and zone colors below.",
        };
        ui.small(hint);
        ui.add_space(4.0);
        changed |= ui
            .add(
                egui::Slider::new(&mut state.draft.lighting.brightness, 0..=5)
                    .text("Brightness (0-5)"),
            )
            .changed();
        changed |= ui
            .add(egui::Slider::new(&mut state.draft.lighting.speed, 1..=9).text("Speed"))
            .changed();
        if matches!(
            state.draft.lighting.effect,
            LightingEffect::Wave | LightingEffect::GradientWave
        ) {
            ui.horizontal(|ui| {
                ui.label("Direction:");
                changed |= ui
                    .selectable_value(&mut state.draft.lighting.direction, 1, "Left -> Right")
                    .changed();
                changed |= ui
                    .selectable_value(&mut state.draft.lighting.direction, 2, "Right -> Left")
                    .changed();
            });
        }

        ui.separator();
        ui.horizontal(|ui| {
            ui.label("Presets:");
            for (name, color) in [
                ("Predator Cyan", RgbColor { r: 0, g: 174, b: 199 }),
                ("Crimson", RgbColor { r: 220, g: 20, b: 40 }),
                ("Emerald", RgbColor { r: 0, g: 200, b: 90 }),
                ("White", RgbColor { r: 255, g: 255, b: 255 }),
            ] {
                if ui.button(name).clicked() {
                    state.draft.lighting.zones = [color; 4];
                    changed = true;
                }
            }
        });

        ui.separator();
        ui.label("Individual Zones:");
        ui.horizontal(|ui| {
            for (idx, zone) in state.draft.lighting.zones.iter_mut().enumerate() {
                let mut rgb = [zone.r, zone.g, zone.b];
                ui.label(format!("Zone {}", idx + 1));
                if ui.color_edit_button_srgb(&mut rgb).changed() {
                    zone.r = rgb[0];
                    zone.g = rgb[1];
                    zone.b = rgb[2];
                    changed = true;
                }
            }
        });
        if changed {
            state.apply_draft();
        }
    }

    fn render_settings_tab(&mut self, ui: &mut egui::Ui, state: &mut SharedState) {
        ui.heading("System Settings (PHN16-71)");
        let mut changed = false;

        ui.group(|ui| {
            ui.label(egui::RichText::new("Screen").strong());
            ui.horizontal(|ui| {
                ui.label("Bluelight Shield™:");
                for mode in BluelightMode::ALL {
                    changed |= ui
                        .selectable_value(
                            &mut state.draft.toggles.bluelight,
                            mode,
                            mode.as_str(),
                        )
                        .changed();
                }
            });
            changed |= ui
                .checkbox(&mut state.draft.toggles.lcd_overdrive, "LCD Overdrive")
                .changed();
        });

        ui.add_space(4.0);
        ui.group(|ui| {
            ui.label(egui::RichText::new("Keyboard").strong());
            changed |= ui
                .checkbox(&mut state.draft.toggles.sticky_keys, "Sticky keys")
                .changed();
            changed |= ui
                .checkbox(
                    &mut state.draft.toggles.kb_backlight_timeout_30s,
                    "Backlight off after 30 seconds",
                )
                .changed();
            ui.horizontal(|ui| {
                ui.label("Physical Mode Key Action:");
                let mut key_changed = false;
                key_changed |= ui
                    .selectable_value(
                        &mut state.mode_switch_key,
                        ModeSwitchKey::CycleModes,
                        "Cycle Modes",
                    )
                    .changed();
                key_changed |= ui
                    .selectable_value(
                        &mut state.mode_switch_key,
                        ModeSwitchKey::ToggleTurbo,
                        "Toggle Turbo",
                    )
                    .changed();
                key_changed |= ui
                    .selectable_value(
                        &mut state.mode_switch_key,
                        ModeSwitchKey::Disabled,
                        "Disabled",
                    )
                    .changed();
                if key_changed {
                    state.persist_current();
                }
            });
        });

        ui.add_space(4.0);
        ui.group(|ui| {
            ui.label(egui::RichText::new("Battery & Charge").strong());
            changed |= ui
                .checkbox(
                    &mut state.draft.toggles.battery_charge_limit_80,
                    "Battery Charge Limit (80%) — Optimized Battery Charging",
                )
                .changed();
            changed |= ui
                .checkbox(
                    &mut state.draft.toggles.usb_power_off_charging,
                    "Power-off USB Charger",
                )
                .changed();
            if state.draft.toggles.usb_power_off_charging {
                ui.horizontal(|ui| {
                    ui.label("Stop charging at battery level:");
                    for pct in [10u8, 20u8, 30u8] {
                        changed |= ui
                            .selectable_value(
                                &mut state.draft.toggles.usb_charge_threshold,
                                pct,
                                format!("{pct}%"),
                            )
                            .changed();
                    }
                });
            }
        });

        ui.add_space(4.0);
        ui.group(|ui| {
            ui.label(egui::RichText::new("Boot").strong());
            changed |= ui
                .checkbox(
                    &mut state.draft.toggles.boot_sound_enabled,
                    "Boot Animation & Sound",
                )
                .changed();
            ui.add_enabled_ui(state.draft.toggles.boot_sound_enabled, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Boot Logo (.jpg / .gif):");
                    ui.text_edit_singleline(&mut self.boot_logo_path);
                    if ui.button("Apply Boot Logo").clicked() {
                        match apply_boot_logo(std::path::Path::new(self.boot_logo_path.trim())) {
                            Ok(()) => {
                                state.status_line = "Applied custom BIOS boot logo".to_string();
                            }
                            Err(err) => {
                                state.status_line = format!("Boot logo failed: {err}");
                            }
                        }
                    }
                    if ui.button("Restore Default").clicked() {
                        match restore_boot_logo() {
                            Ok(()) => {
                                state.status_line = "Restored default BIOS boot logo".to_string();
                            }
                            Err(err) => {
                                state.status_line = format!("Restore logo failed: {err}");
                            }
                        }
                    }
                });
            });
            if !state.draft.toggles.boot_sound_enabled {
                ui.weak("Turn on Boot Animation & Sound to enable Boot Logo Customization");
            }
        });

        ui.add_space(4.0);
        ui.group(|ui| {
            ui.label(
                egui::RichText::new("System & Display Mode (MUX Switch — requires reboot)")
                    .strong(),
            );
            let mut cur_mux = state.draft.toggles.effective_mux_mode();
            ui.horizontal(|ui| {
                for mode in GpuMuxMode::ALL {
                    if ui
                        .selectable_value(&mut cur_mux, mode, mode.as_str())
                        .clicked()
                    {
                        state.draft.toggles.gpu_mux_mode = Some(mode);
                        state.draft.toggles.mux_discrete_only = mode == GpuMuxMode::DiscreteOnly;
                        changed = true;
                    }
                }
            });

            if ui
                .checkbox(
                    &mut self.autostart_enabled,
                    "Start with Windows (Admin Task, minimized to tray)",
                )
                .changed()
            {
                match set_autostart_task(self.autostart_enabled) {
                    Ok(()) => {
                        state.status_line = if self.autostart_enabled {
                            "Enabled Windows logon task (PredatorSenseRS)".to_string()
                        } else {
                            "Removed Windows logon task (PredatorSenseRS)".to_string()
                        };
                    }
                    Err(err) => {
                        self.autostart_enabled = !self.autostart_enabled;
                        state.status_line = format!("Autostart update failed: {err}");
                    }
                }
            }
            ui.label(format!("Config file: {}", state.config_path.display()));
        });

        if changed {
            state.apply_draft();
        }
    }
}

fn spawn_coordinator_loop(
    shared: Arc<Mutex<SharedState>>,
    tray_ids: Option<TrayIdStrings>,
    telemetry_rx: mpsc::Receiver<HardwareTelemetry>,
    apge_rx: mpsc::Receiver<ApgeHardwareEvent>,
    ctx: Option<egui::Context>,
) {
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(80));

        let mut should_exit = false;
        let mut need_show = false;
        {
            let Ok(mut st) = shared.lock() else {
                continue;
            };

            if let Ok(meta) = std::fs::metadata(&st.config_path) {
                if let Ok(mtime) = meta.modified() {
                    if st.last_cfg_mtime != Some(mtime) {
                        st.last_cfg_mtime = Some(mtime);
                        if let Ok(cfg) = PersistedConfig::load_from_file(&st.config_path) {
                            st.draft = StateSnapshot {
                                performance_mode: cfg.performance_mode,
                                fan_control: cfg.fan_control,
                                lighting: cfg.lighting,
                                toggles: cfg.toggles,
                            };
                            st.mode_switch_key = cfg.mode_switch_key;
                            if st.draft.performance_mode != PerformanceMode::Turbo {
                                st.pre_turbo_mode = st.draft.performance_mode;
                            }
                            st.status_line = format!(
                                "Synced: {:?} | Fan: {:?}",
                                st.draft.performance_mode, st.draft.fan_control.mode
                            );
                            if let Some(c) = &ctx {
                                c.request_repaint();
                            }
                        }
                    }
                }
            }

            while let Ok(ev) = apge_rx.try_recv() {
                if st.handle_apge_event(ev, ctx.as_ref()) {
                    need_show = true;
                }
            }

            while let Ok(sample) = telemetry_rx.try_recv() {
                st.handle_telemetry(sample);
            }

            if st.draft.toggles.kb_backlight_timeout_30s {
                let idle_ms = windows_idle_ms();
                if idle_ms >= 30_000 && !st.kb_dimmed_by_idle {
                    st.kb_dimmed_by_idle = true;
                    let mut dimmed = st.draft.lighting.clone();
                    dimmed.brightness = 0;
                    let _ = LiveWindowsBackend::new().set_lighting(&dimmed);
                } else if idle_ms < 30_000 && st.kb_dimmed_by_idle {
                    st.kb_dimmed_by_idle = false;
                    let _ = LiveWindowsBackend::new().set_lighting(&st.draft.lighting);
                }
            } else if st.kb_dimmed_by_idle {
                st.kb_dimmed_by_idle = false;
                let _ = LiveWindowsBackend::new().set_lighting(&st.draft.lighting);
            }

            while let Ok(ev) = TrayIconEvent::receiver().try_recv() {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    ..
                }
                | TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                } = ev
                {
                    need_show = true;
                }
            }

            while let Ok(ev) = MenuEvent::receiver().try_recv() {
                let Some(ids) = &tray_ids else {
                    continue;
                };
                if ev.id.0 == ids.show_window {
                    need_show = true;
                } else if ev.id.0 == ids.mode_quiet {
                    st.draft.performance_mode = PerformanceMode::Quiet;
                    st.pre_turbo_mode = PerformanceMode::Quiet;
                    st.apply_draft();
                    show_mode_osd(st.draft.performance_mode);
                } else if ev.id.0 == ids.mode_default {
                    st.draft.performance_mode = PerformanceMode::Default;
                    st.pre_turbo_mode = PerformanceMode::Default;
                    st.apply_draft();
                    show_mode_osd(st.draft.performance_mode);
                } else if ev.id.0 == ids.mode_extreme {
                    st.draft.performance_mode = PerformanceMode::Extreme;
                    st.pre_turbo_mode = PerformanceMode::Extreme;
                    st.apply_draft();
                    show_mode_osd(st.draft.performance_mode);
                } else if ev.id.0 == ids.mode_turbo {
                    st.draft.performance_mode = PerformanceMode::Turbo;
                    st.apply_draft();
                    show_mode_osd(st.draft.performance_mode);
                } else if ev.id.0 == ids.quit {
                    st.persist_current();
                    st.allow_close = true;
                    should_exit = true;
                    if let Some(c) = &ctx {
                        c.send_viewport_cmd(egui::ViewportCommand::Close);
                        c.request_repaint();
                    }
                }
            }
        }

        if need_show && !should_exit {
            show_and_focus_window(ctx.as_ref());
        }

        if should_exit {
            std::thread::sleep(Duration::from_millis(200));
            std::process::exit(0);
        }
    });
}

fn show_and_focus_window(ctx: Option<&egui::Context>) {
    if let Some(c) = ctx {
        c.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        c.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        c.send_viewport_cmd(egui::ViewportCommand::Focus);
        c.request_repaint();
    }
    bring_main_window_to_front();
}

fn save_persisted(
    path: &PathBuf,
    snap: &StateSnapshot,
    mode_switch_key: ModeSwitchKey,
) -> Result<(), String> {
    let cfg = PersistedConfig {
        performance_mode: snap.performance_mode,
        fan_control: snap.fan_control.clone(),
        lighting: snap.lighting.clone(),
        toggles: snap.toggles.clone(),
        mode_switch_key,
    };
    cfg.save_to_file(path).map_err(|e| e.to_string())
}

fn is_autostart_enabled() -> bool {
    let mut cmd = std::process::Command::new("schtasks");
    cmd.args(["/Query", "/TN", "PredatorSenseRS"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd.output().map(|o| o.status.success()).unwrap_or(false)
}

fn set_autostart_task(enable: bool) -> Result<(), String> {
    let mut cmd = std::process::Command::new("powershell");
    if enable {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let dir = exe
            .parent()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| r"C:\Program Files\PredatorSense RS".to_string());
        let ps = format!(
            "$a=New-ScheduledTaskAction -Execute '{}' -Argument '--minimized' -WorkingDirectory '{}'; \
             $t=New-ScheduledTaskTrigger -AtLogOn; \
             $s=New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero) -StartWhenAvailable; \
             $p=New-ScheduledTaskPrincipal -UserId $env:USERNAME -LogonType Interactive -RunLevel Highest; \
             Register-ScheduledTask -TaskName 'PredatorSenseRS' -Action $a -Trigger $t -Settings $s -Principal $p -Force | Out-Null",
            exe.display(),
            dir
        );
        cmd.args(["-NoProfile", "-Command", &ps]);
    } else {
        cmd.args([
            "-NoProfile",
            "-Command",
            "Unregister-ScheduledTask -TaskName 'PredatorSenseRS' -Confirm:$false -ErrorAction SilentlyContinue",
        ]);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

fn spawn_telemetry_poller() -> mpsc::Receiver<HardwareTelemetry> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let live = LiveWindowsBackend::new();
        loop {
            let sample = live.read_telemetry().unwrap_or_default();
            if tx.send(sample).is_err() {
                break;
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    });
    rx
}

impl eframe::App for PredatorApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.hide_on_first_frame {
            self.hide_on_first_frame = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }

        let shared = self.shared.clone();
        let Ok(mut state) = shared.lock() else {
            return;
        };

        ctx.request_repaint_after(Duration::from_secs(1));

        egui::TopBottomPanel::top("top_bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("PREDATORSENSE RS");
                ui.separator();
                ui.selectable_value(&mut self.active_tab, NavTab::Home, "Home");
                ui.selectable_value(&mut self.active_tab, NavTab::Fans, "Fan");
                ui.selectable_value(&mut self.active_tab, NavTab::Lighting, "RGB Lighting");
                ui.selectable_value(&mut self.active_tab, NavTab::Settings, "Settings");
            });
            if let Some(warn) = &state.admin_warning {
                ui.colored_label(egui::Color32::from_rgb(255, 80, 80), warn);
            }
        });

        egui::TopBottomPanel::bottom("status_bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(&state.status_line);
            });
        });

        egui::CentralPanel::default().show(ctx, |ui| match self.active_tab {
            NavTab::Home => self.render_home_dashboard(ui, &mut state),
            NavTab::Fans => self.render_fans_tab(ui, &mut state),
            NavTab::Lighting => self.render_lighting_tab(ui, &mut state),
            NavTab::Settings => self.render_settings_tab(ui, &mut state),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_initializes_in_live_mode() {
        let app = PredatorApp::init(false, None, false);
        let st = app.shared.lock().expect("lock");
        assert_eq!(st.daemon.mode(), ServiceMode::Live);
    }
}
