//! Ultra-lightweight headless System Tray + Hotkey + Fan Curve + OSD daemon (~5-12 MB RAM, zero GPU).

use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime};

use predator_core::{
    FanMode, LightingEffect, ModeSwitchKey, PerformanceMode, PersistedConfig, RgbColor,
    ThermalFanSmoother,
};
use predator_service::rgb_effects::{
    audio_visualizer_zones, fire_zones, gradient_wave_zones, knight_rider_zones, mode_sync_zones,
    sample_screen_ambilight_zones, thermal_reactive_zones, AudioPeakMeter,
};
use predator_service::system_settings::windows_idle_ms;
use predator_service::wmi_acer::{
    spawn_acer_generic_event_listener, spawn_apge_event_listener, ApgeHardwareEvent,
};
use predator_service::{HardwareBackend, LiveWindowsBackend, ServiceDaemon, ServiceMode, StateSnapshot};
use tray_icon::menu::MenuEvent;
use tray_icon::{MouseButton, TrayIconEvent};

use crate::hotkey::{bring_main_window_to_front, spawn_predator_key_hook};
use crate::osd::show_mode_osd;
use crate::tray::build_tray_state;

const DAEMON_MUTEX_NAME: &str = "Local\\PredatorSenseRS_Daemon_Mutex";
const WINDOW_MUTEX_NAME: &str = "Local\\PredatorSenseRS_Window_Mutex";

/// Returns `true` if the background daemon is already running.
#[cfg(windows)]
pub fn is_daemon_running() -> bool {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS};
    use windows::Win32::System::Threading::CreateMutexW;

    let name: Vec<u16> = DAEMON_MUTEX_NAME
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        if let Ok(h) = CreateMutexW(None, false, PCWSTR(name.as_ptr())) {
            let exists = GetLastError() == ERROR_ALREADY_EXISTS;
            let _ = CloseHandle(h);
            exists
        } else {
            false
        }
    }
}

#[cfg(not(windows))]
pub fn is_daemon_running() -> bool {
    false
}

/// Acquires the single-instance mutex for the GUI window; returns `None` if a window is already open.
#[cfg(windows)]
pub fn acquire_window_mutex() -> Option<isize> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS};
    use windows::Win32::System::Threading::CreateMutexW;

    let name: Vec<u16> = WINDOW_MUTEX_NAME
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let h = CreateMutexW(None, true, PCWSTR(name.as_ptr())).ok()?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(h);
            return None;
        }
        Some(h.0 as isize)
    }
}

#[cfg(not(windows))]
pub fn acquire_window_mutex() -> Option<isize> {
    Some(1)
}

#[cfg(windows)]
fn acquire_daemon_mutex() -> Option<isize> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS};
    use windows::Win32::System::Threading::CreateMutexW;

    let name: Vec<u16> = DAEMON_MUTEX_NAME
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let h = CreateMutexW(None, true, PCWSTR(name.as_ptr())).ok()?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(h);
            return None;
        }
        Some(h.0 as isize)
    }
}

#[cfg(not(windows))]
fn acquire_daemon_mutex() -> Option<isize> {
    Some(1)
}

/// Spawns `predator-ui.exe --daemon` if not already running.
pub fn ensure_daemon_running() {
    if is_daemon_running() {
        return;
    }
    if let Ok(exe) = std::env::current_exe() {
        let _ = Command::new(exe).arg("--daemon").spawn();
    }
}

fn open_or_focus_gui_window() {
    if window_exists() {
        bring_main_window_to_front();
    } else if let Ok(exe) = std::env::current_exe() {
        let _ = Command::new(exe).arg("--window").spawn();
    }
}

#[cfg(windows)]
fn window_exists() -> bool {
    use windows::core::w;
    use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
    unsafe {
        FindWindowW(None, w!("PredatorSense RS (PHN16-71)"))
            .map(|h| !h.0.is_null())
            .unwrap_or(false)
    }
}

#[cfg(not(windows))]
fn window_exists() -> bool {
    false
}

fn load_or_sync_state(config_path: &PathBuf) -> (StateSnapshot, ModeSwitchKey) {
    let live = LiveWindowsBackend::new();
    match PersistedConfig::load_from_file(config_path) {
        Ok(cfg) => {
            let mut snap = StateSnapshot {
                performance_mode: cfg.performance_mode,
                fan_control: cfg.fan_control,
                lighting: cfg.lighting,
                toggles: cfg.toggles,
            };
            if let Ok(hw_mux) = live.get_gpu_mux_mode() {
                snap.toggles.gpu_mux_mode = Some(hw_mux);
                snap.toggles.mux_discrete_only = hw_mux == predator_core::GpuMuxMode::DiscreteOnly;
            }
            (snap, cfg.mode_switch_key)
        }
        Err(_) => {
            let snap = live.read_state_snapshot().unwrap_or_default();
            (snap, ModeSwitchKey::CycleModes)
        }
    }
}

fn save_state(path: &PathBuf, snap: &StateSnapshot, mode_switch_key: ModeSwitchKey) {
    let cfg = PersistedConfig {
        performance_mode: snap.performance_mode,
        fan_control: snap.fan_control.clone(),
        lighting: snap.lighting.clone(),
        toggles: snap.toggles.clone(),
        mode_switch_key,
    };
    let _ = cfg.save_to_file(path);
}

/// Runs the headless background daemon (Tray + Hotkeys + Fan Curve + 30s Backlight + OSD).
pub fn run_daemon() {
    let Some(_mutex_guard) = acquire_daemon_mutex() else {
        return;
    };

    let config_path = PersistedConfig::default_path();
    let (mut snap, mut mode_switch_key) = load_or_sync_state(&config_path);
    let mut daemon = ServiceDaemon::new(ServiceMode::Live, LiveWindowsBackend::new());
    let _ = daemon.apply_snapshot(snap.clone());

    let mut pre_turbo_mode = if snap.performance_mode == PerformanceMode::Turbo {
        PerformanceMode::Default
    } else {
        snap.performance_mode
    };
    let mut last_cfg_mtime: Option<SystemTime> = std::fs::metadata(&config_path)
        .and_then(|m| m.modified())
        .ok();

    let tray = build_tray_state().ok();
    let tray_ids = tray.as_ref().map(|t| t.id_strings.clone());

    let (apge_tx, apge_rx) = mpsc::channel();
    let _ = spawn_apge_event_listener(apge_tx.clone());
    let _ = spawn_acer_generic_event_listener(apge_tx.clone());
    let _ = spawn_predator_key_hook(apge_tx);

    let (telem_tx, telem_rx) = mpsc::channel();
    std::thread::spawn(move || {
        let live = LiveWindowsBackend::new();
        loop {
            let sample = live.read_telemetry().unwrap_or_default();
            if telem_tx.send(sample).is_err() {
                break;
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    });

    let mut cpu_smoother = ThermalFanSmoother::default();
    let mut gpu_smoother = ThermalFanSmoother::default();
    let mut last_applied_cpu_duty: Option<u8> = None;
    let mut last_applied_gpu_duty: Option<u8> = None;
    let mut last_telem_at = Instant::now();
    let mut kb_dimmed_by_idle = false;
    let mut last_predator_key_at: Option<Instant> = None;
    let mut last_cpu_temp_c: f32 = 50.0;
    let mut last_gpu_temp_c: f32 = 45.0;
    let mut rgb_tick: u64 = 0;
    let mut rgb_phase: f32 = 0.0;
    let mut prev_soft_zones: Option<[RgbColor; 4]> = None;
    let mut audio_meter: Option<AudioPeakMeter> = None;

    loop {
        pump_win32_messages();

        // Reload persisted config if the GUI window modified it.
        if let Ok(meta) = std::fs::metadata(&config_path) {
            if let Ok(mtime) = meta.modified() {
                if last_cfg_mtime != Some(mtime) {
                    last_cfg_mtime = Some(mtime);
                    if let Ok(cfg) = PersistedConfig::load_from_file(&config_path) {
                        let effect_changed = cfg.lighting.effect != snap.lighting.effect
                            || cfg.lighting.brightness != snap.lighting.brightness;
                        snap = StateSnapshot {
                            performance_mode: cfg.performance_mode,
                            fan_control: cfg.fan_control,
                            lighting: cfg.lighting,
                            toggles: cfg.toggles,
                        };
                        mode_switch_key = cfg.mode_switch_key;
                        if snap.performance_mode != PerformanceMode::Turbo {
                            pre_turbo_mode = snap.performance_mode;
                        }
                        cpu_smoother.reset_duty();
                        gpu_smoother.reset_duty();
                        last_applied_cpu_duty = None;
                        last_applied_gpu_duty = None;
                        prev_soft_zones = None;
                        if effect_changed && snap.lighting.effect.is_software_driven() {
                            let _ = LiveWindowsBackend::new().set_lighting(&snap.lighting);
                        }
                    }
                }
            }
        }

        while let Ok(ev) = apge_rx.try_recv() {
            match ev {
                ApgeHardwareEvent::TurboKey => match mode_switch_key {
                    ModeSwitchKey::CycleModes => {
                        snap.performance_mode = snap.performance_mode.next_cycled();
                        snap.fan_control.sync_custom_curve_for_mode(snap.performance_mode);
                        cpu_smoother.reset_duty();
                        gpu_smoother.reset_duty();
                        last_applied_cpu_duty = None;
                        last_applied_gpu_duty = None;
                        let _ = daemon.apply_snapshot(snap.clone());
                        save_state(&config_path, &snap, mode_switch_key);
                        last_cfg_mtime = std::fs::metadata(&config_path)
                            .and_then(|m| m.modified())
                            .ok();
                        show_mode_osd(snap.performance_mode);
                    }
                    ModeSwitchKey::ToggleTurbo => {
                        if snap.performance_mode == PerformanceMode::Turbo {
                            snap.performance_mode = pre_turbo_mode;
                        } else {
                            pre_turbo_mode = snap.performance_mode;
                            snap.performance_mode = PerformanceMode::Turbo;
                        }
                        snap.fan_control.sync_custom_curve_for_mode(snap.performance_mode);
                        cpu_smoother.reset_duty();
                        gpu_smoother.reset_duty();
                        last_applied_cpu_duty = None;
                        last_applied_gpu_duty = None;
                        let _ = daemon.apply_snapshot(snap.clone());
                        save_state(&config_path, &snap, mode_switch_key);
                        last_cfg_mtime = std::fs::metadata(&config_path)
                            .and_then(|m| m.modified())
                            .ok();
                        show_mode_osd(snap.performance_mode);
                    }
                    ModeSwitchKey::Disabled => {}
                },
                ApgeHardwareEvent::PredatorSenseKey => {
                    let now = Instant::now();
                    let debounced = last_predator_key_at
                        .map(|t| now.duration_since(t) < Duration::from_millis(500))
                        .unwrap_or(false);
                    if !debounced {
                        last_predator_key_at = Some(now);
                        open_or_focus_gui_window();
                    }
                }
                ApgeHardwareEvent::AcStatus(_) | ApgeHardwareEvent::BatteryBoost(_) => {}
            }
        }

        while let Ok(sample) = telem_rx.try_recv() {
            let elapsed_secs = last_telem_at.elapsed().as_secs_f32().clamp(0.2, 10.0);
            last_telem_at = Instant::now();
            if snap.fan_control.mode == FanMode::Custom && snap.fan_control.use_curve {
                let (smooth_cpu, target_cpu) = cpu_smoother.update(
                    &snap.fan_control.cpu_curve,
                    sample.cpu_temp_c,
                    elapsed_secs,
                );
                let (smooth_gpu, target_gpu) = gpu_smoother.update(
                    &snap.fan_control.gpu_curve,
                    sample.gpu_temp_c,
                    elapsed_secs,
                );
                last_cpu_temp_c = smooth_cpu;
                last_gpu_temp_c = smooth_gpu;
                if last_applied_cpu_duty != Some(target_cpu)
                    || last_applied_gpu_duty != Some(target_gpu)
                {
                    snap.fan_control.cpu_duty_percent = target_cpu;
                    snap.fan_control.gpu_duty_percent = target_gpu;
                    last_applied_cpu_duty = Some(target_cpu);
                    last_applied_gpu_duty = Some(target_gpu);
                    let _ = LiveWindowsBackend::new().set_fan_control(&snap.fan_control);
                }
            } else {
                last_cpu_temp_c = cpu_smoother.update_temp_only(sample.cpu_temp_c);
                last_gpu_temp_c = gpu_smoother.update_temp_only(sample.gpu_temp_c);
            }
        }

        // 30s Keyboard Backlight Auto-Off
        if snap.toggles.kb_backlight_timeout_30s {
            let idle = windows_idle_ms();
            if idle >= 30_000 && !kb_dimmed_by_idle && snap.lighting.brightness > 0 {
                let mut dimmed = snap.lighting.clone();
                dimmed.brightness = 0;
                let _ = LiveWindowsBackend::new().set_lighting(&dimmed);
                kb_dimmed_by_idle = true;
            } else if idle < 30_000 && kb_dimmed_by_idle {
                let _ = LiveWindowsBackend::new().set_lighting(&snap.lighting);
                kb_dimmed_by_idle = false;
            }
        } else if kb_dimmed_by_idle {
            let _ = LiveWindowsBackend::new().set_lighting(&snap.lighting);
            kb_dimmed_by_idle = false;
        }

        // Software-driven 4-zone RGB effects (Thermal, Audio, ModeSync, KnightRider, Fire, GradientWave, Ambilight)
        if !kb_dimmed_by_idle && snap.lighting.effect.is_software_driven() && snap.lighting.brightness > 0 {
            if snap.lighting.effect == LightingEffect::AudioVisualizer {
                if audio_meter.is_none() {
                    audio_meter = AudioPeakMeter::new();
                }
            } else {
                audio_meter = None;
            }

            let speed_step = (snap.lighting.speed.clamp(1, 9) as f32) * 0.015;
            rgb_phase = (rgb_phase + speed_step) % 2.0;
            rgb_tick = rgb_tick.wrapping_add(1);

            let next_zones = match snap.lighting.effect {
                LightingEffect::ThermalReactive => {
                    thermal_reactive_zones(last_cpu_temp_c, last_gpu_temp_c)
                }
                LightingEffect::AudioVisualizer => {
                    let peak = audio_meter.as_ref().map(|m| m.peak_value()).unwrap_or(0.0);
                    audio_visualizer_zones(peak, snap.lighting.zones[0])
                }
                LightingEffect::ModeSync => mode_sync_zones(snap.performance_mode),
                LightingEffect::KnightRider => {
                    knight_rider_zones(rgb_phase, snap.lighting.zones[0])
                }
                LightingEffect::Fire => fire_zones(rgb_tick),
                LightingEffect::GradientWave => {
                    let phase = if snap.lighting.direction == 2 {
                        -rgb_phase * 0.5
                    } else {
                        rgb_phase * 0.5
                    };
                    gradient_wave_zones(phase, &snap.lighting.zones)
                }
                LightingEffect::Ambilight => sample_screen_ambilight_zones()
                    .unwrap_or(snap.lighting.zones),
                _ => snap.lighting.zones,
            };

            let changed_enough = match prev_soft_zones {
                None => true,
                Some(prev) => prev.iter().zip(next_zones.iter()).any(|(a, b)| {
                    a.r.abs_diff(b.r) >= 4 || a.g.abs_diff(b.g) >= 4 || a.b.abs_diff(b.b) >= 4
                }),
            };

            if changed_enough
                && LiveWindowsBackend::new()
                    .set_rgb_zones_fast(prev_soft_zones, next_zones)
                    .is_ok()
            {
                prev_soft_zones = Some(next_zones);
            }
        } else {
            prev_soft_zones = None;
            audio_meter = None;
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
                open_or_focus_gui_window();
            }
        }

        while let Ok(ev) = MenuEvent::receiver().try_recv() {
            let Some(ids) = &tray_ids else {
                continue;
            };
            if ev.id.0 == ids.show_window {
                open_or_focus_gui_window();
            } else if ev.id.0 == ids.mode_quiet {
                snap.performance_mode = PerformanceMode::Quiet;
                pre_turbo_mode = PerformanceMode::Quiet;
                snap.fan_control.sync_custom_curve_for_mode(snap.performance_mode);
                cpu_smoother.reset_duty();
                gpu_smoother.reset_duty();
                last_applied_cpu_duty = None;
                last_applied_gpu_duty = None;
                let _ = daemon.apply_snapshot(snap.clone());
                save_state(&config_path, &snap, mode_switch_key);
                show_mode_osd(snap.performance_mode);
            } else if ev.id.0 == ids.mode_default {
                snap.performance_mode = PerformanceMode::Default;
                pre_turbo_mode = PerformanceMode::Default;
                snap.fan_control.sync_custom_curve_for_mode(snap.performance_mode);
                cpu_smoother.reset_duty();
                gpu_smoother.reset_duty();
                last_applied_cpu_duty = None;
                last_applied_gpu_duty = None;
                let _ = daemon.apply_snapshot(snap.clone());
                save_state(&config_path, &snap, mode_switch_key);
                show_mode_osd(snap.performance_mode);
            } else if ev.id.0 == ids.mode_extreme {
                snap.performance_mode = PerformanceMode::Extreme;
                pre_turbo_mode = PerformanceMode::Extreme;
                snap.fan_control.sync_custom_curve_for_mode(snap.performance_mode);
                cpu_smoother.reset_duty();
                gpu_smoother.reset_duty();
                last_applied_cpu_duty = None;
                last_applied_gpu_duty = None;
                let _ = daemon.apply_snapshot(snap.clone());
                save_state(&config_path, &snap, mode_switch_key);
                show_mode_osd(snap.performance_mode);
            } else if ev.id.0 == ids.mode_turbo {
                snap.performance_mode = PerformanceMode::Turbo;
                snap.fan_control.sync_custom_curve_for_mode(snap.performance_mode);
                cpu_smoother.reset_duty();
                gpu_smoother.reset_duty();
                last_applied_cpu_duty = None;
                last_applied_gpu_duty = None;
                let _ = daemon.apply_snapshot(snap.clone());
                save_state(&config_path, &snap, mode_switch_key);
                show_mode_osd(snap.performance_mode);
            } else if ev.id.0 == ids.quit {
                save_state(&config_path, &snap, mode_switch_key);
                std::process::exit(0);
            }
        }

        std::thread::sleep(Duration::from_millis(80));
    }
}

#[cfg(windows)]
fn pump_win32_messages() {
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE,
    };
    unsafe {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

#[cfg(not(windows))]
fn pump_win32_messages() {}
