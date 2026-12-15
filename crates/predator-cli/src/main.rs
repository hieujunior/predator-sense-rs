//! CLI and `rust-anything` protocol parity/replay harness for PredatorSense RS.

use std::fs;
use std::path::PathBuf;

use anyhow::Context;
use clap::{Parser, Subcommand};
use predator_core::{
    FanControlState, FanMode, GpuOcTable, LightingConfig, ModelJsonConfig, PerformanceMode,
    SystemToggles,
};
use predator_protocol::auth::generate_challenge_key;
use predator_protocol::framing::{AcerPacket, PacketId};
use predator_protocol::mqtt::MqttCallEnvelope;
use predator_service::nvapi::{apply_gpu_oc, get_gpu_oc};
use predator_service::wmi_acer::{
    exec_acer_gaming_method, get_battery_charge_limit_80, methods, pack_boot_sound,
    pack_lcd_overdrive, set_battery_charge_limit_80,
};
use predator_service::{
    DryRunBackend, HardwareBackend, LiveWindowsBackend, ServiceDaemon, ServiceMode, StateSnapshot,
};
use serde_json::Value;

#[derive(Debug, Parser)]
#[command(name = "predator-cli", about = "PredatorSense RS CLI & rust-anything parity harness")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Parse a `Predator PHN16-71.ini` file and emit JSON.
    InspectIni { path: PathBuf },
    /// Parse a `Predator PHN16-71.json` file and emit normalized JSON.
    InspectJson { path: PathBuf },
    /// Encode `"ACER" + u32le(PacketID) + JSON` and print lowercase hex.
    EncodeAcer {
        #[arg(long)]
        packet_id: u32,
        #[arg(long)]
        json: String,
    },
    /// Decode a hex-encoded `"ACER" + u32le(PacketID) + JSON` frame.
    DecodeAcer {
        #[arg(long)]
        hex: String,
    },
    /// Compute the 18-char `Request_Challenge` / `Challenge` dynamic HMAC key.
    ChallengeKey {
        #[arg(long)]
        product: String,
        #[arg(long)]
        hour: u32,
        #[arg(long)]
        day: u32,
    },
    /// Round-trip an MQTT `call_<Category>` JSON payload through `predator-protocol`.
    ReplayMqtt { input: PathBuf },
    /// Show Phase 2 service status (DryRun / Live).
    ServiceStatus,
    /// Exercise `LiveWindowsBackend` against real hardware and restore initial state.
    LiveTest,
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Commands::InspectIni { path } => {
            let table = GpuOcTable::from_file(&path)
                .with_context(|| format!("failed to parse INI {}", path.display()))?;
            println!("{}", serde_json::to_string_pretty(&table)?);
        }
        Commands::InspectJson { path } => {
            let cfg = ModelJsonConfig::from_file(&path)
                .with_context(|| format!("failed to parse JSON {}", path.display()))?;
            println!("{}", serde_json::to_string_pretty(&cfg)?);
        }
        Commands::EncodeAcer { packet_id, json } => {
            let pid = PacketId::from_u32(packet_id)?;
            let body: Value = serde_json::from_str(&json)?;
            let wire = AcerPacket::new(pid, body).encode()?;
            println!("{}", hex::encode(wire));
        }
        Commands::DecodeAcer { hex: hex_str } => {
            let bytes = hex::decode(hex_str.trim())?;
            let pkt = AcerPacket::decode(&bytes)?;
            println!(
                "{}",
                serde_json::to_string(&serde_json::json!({
                    "packet_id": pkt.packet_id as u32,
                    "body": pkt.body,
                }))?
            );
        }
        Commands::ChallengeKey { product, hour, day } => {
            println!("{}", generate_challenge_key(&product, hour, day));
        }
        Commands::ReplayMqtt { input } => {
            let bytes = fs::read(&input)
                .with_context(|| format!("failed to read MQTT payload {}", input.display()))?;
            let req = MqttCallEnvelope::from_json_bytes(&bytes)?;
            let out = req.to_json_bytes()?;
            println!("{}", String::from_utf8(out)?);
        }
        Commands::ServiceStatus => {
            let daemon = ServiceDaemon::new(ServiceMode::DryRun, DryRunBackend::new());
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "mode": format!("{:?}", daemon.mode()),
                    "state": daemon.current_state(),
                }))?
            );
        }
        Commands::LiveTest => {
            run_live_test()?;
        }
    }
    Ok(())
}

fn run_live_test() -> anyhow::Result<()> {
    let backend = LiveWindowsBackend::new();
    let mut all_ok = true;

    println!("[1/5] read_telemetry() (GetGamingSysInfo(2) + GetGamingFanSpeed(1,4) + ACPI + nvidia-smi)...");
    match backend.read_telemetry() {
        Ok(t) => println!(
            "  OK: cpu_temp={:.1}C, gpu_temp={:.1}C, gpu_clock={}MHz, cpu_fan={}%, gpu_fan={}%",
            t.cpu_temp_c, t.gpu_temp_c, t.gpu_clock_mhz, t.cpu_fan_duty_percent, t.gpu_fan_duty_percent
        ),
        Err(e) => {
            eprintln!("  FAIL: {e}");
            all_ok = false;
        }
    }

    println!("[2/5] PerformanceMode read-back test (Extreme=4 -> verify -> Default=1 -> verify)...");
    if let Err(e) = backend.set_performance_mode(PerformanceMode::Extreme) {
        eprintln!("  FAIL set Extreme: {e}");
        all_ok = false;
    } else {
        match backend.get_performance_mode() {
            Ok(PerformanceMode::Extreme) => println!("  OK: read back Extreme (4)"),
            Ok(m) => {
                eprintln!("  FAIL: expected Extreme (4), read back {m:?}");
                all_ok = false;
            }
            Err(e) => {
                eprintln!("  FAIL read-back Extreme: {e}");
                all_ok = false;
            }
        }
    }
    if let Err(e) = backend.set_performance_mode(PerformanceMode::Default) {
        eprintln!("  FAIL restore Default: {e}");
        all_ok = false;
    } else if let Ok(m) = backend.get_performance_mode() {
        if m == PerformanceMode::Default {
            println!("  OK: restored and read back Default (1)");
        } else {
            eprintln!("  FAIL: expected Default (1), read back {m:?}");
            all_ok = false;
        }
    }

    println!("[3/5] FanControl read-back test (Max=0x00C3_0009 -> verify 0x0300 -> Auto=0x0041_0009 -> verify 0x0100)...");
    let fan_max = FanControlState {
        mode: FanMode::Max,
        ..Default::default()
    };
    let fan_auto = FanControlState {
        mode: FanMode::Auto,
        ..Default::default()
    };
    if let Err(e) = backend.set_fan_control(&fan_max) {
        eprintln!("  FAIL set Max: {e}");
        all_ok = false;
    } else {
        match backend.get_fan_behavior(1) {
            Ok(v) if (v & 0xFF00) == 0x0300 => println!("  OK: GetGamingFanBehavior(1) = 0x{v:04X} (Manual)"),
            Ok(v) => {
                eprintln!("  FAIL: expected 0x0300, got 0x{v:04X}");
                all_ok = false;
            }
            Err(e) => {
                eprintln!("  FAIL read fan behavior: {e}");
                all_ok = false;
            }
        }
    }
    if let Err(e) = backend.set_fan_control(&fan_auto) {
        eprintln!("  FAIL restore Auto: {e}");
        all_ok = false;
    } else if let Ok(v) = backend.get_fan_behavior(1) {
        if (v & 0xFF00) == 0x0100 {
            println!("  OK: restored GetGamingFanBehavior(1) = 0x{v:04X} (Auto)");
        } else {
            eprintln!("  FAIL: expected 0x0100, got 0x{v:04X}");
            all_ok = false;
        }
    }

    println!("[4/5] 4-Zone RGB read-back test (SetGamingLED + SetGamingRgbKb + SetGamingKBBacklight -> verify)...");
    let rgb_cfg = LightingConfig::default();
    if let Err(e) = backend.set_lighting(&rgb_cfg) {
        eprintln!("  FAIL set_lighting: {e}");
        all_ok = false;
    } else {
        match backend.get_kb_backlight_raw() {
            Ok(bytes) if bytes.len() >= 8 => {
                let b = bytes[2];
                let r = bytes[5];
                let g = bytes[6];
                let bl = bytes[7];
                println!("  Read back GetGamingKBBacklight(1): len={}, mode={}, speed={}, brightness={b}, rgb=({r},{g},{bl})", bytes.len(), bytes[0], bytes[1]);
                if b != 100 || (r, g, bl) != (0, 174, 199) {
                    eprintln!("  FAIL: expected brightness=100 rgb=(0,174,199)");
                    all_ok = false;
                } else {
                    println!("  OK: RGB read-back matches!");
                }
            }
            Ok(bytes) => {
                eprintln!("  FAIL: GetGamingKBBacklight(1) returned too few bytes: {bytes:?}");
                all_ok = false;
            }
            Err(e) => {
                eprintln!("  FAIL GetGamingKBBacklight(1): {e}");
                all_ok = false;
            }
        }
    }

    println!("[5/6] MUX (0x02) & Capabilities (0x0A) read-only + LCD Overdrive toggle test...");
    match backend.get_misc_capabilities() {
        Ok(cap) => println!("  OK: GetGamingMiscSetting(0x0A) = 0x{cap:04X}"),
        Err(e) => {
            eprintln!("  FAIL GetGamingMiscSetting(0x0A): {e}");
            all_ok = false;
        }
    }
    let initial_mux = match backend.get_mux_discrete_only() {
        Ok(mux) => {
            println!("  OK: GetGamingMiscSetting(0x02) mux_discrete_only={mux}");
            mux
        }
        Err(e) => {
            eprintln!("  FAIL GetGamingMiscSetting(0x02): {e}");
            all_ok = false;
            false
        }
    };
    if let Err(e) = exec_acer_gaming_method(methods::SET_GAMING_PROFILE, pack_lcd_overdrive(true)) {
        eprintln!("  FAIL LCD Overdrive On: {e}");
        all_ok = false;
    } else if let Err(e) =
        exec_acer_gaming_method(methods::SET_GAMING_PROFILE, pack_lcd_overdrive(false))
    {
        eprintln!("  FAIL LCD Overdrive restore Off: {e}");
        all_ok = false;
    } else {
        println!("  OK: LCD Overdrive On -> Off restored");
    }

    let initial_boot_sound = match backend.get_boot_sound_enabled() {
        Ok(bs) => {
            println!("  OK: GetGamingMiscSetting(0x06) boot_sound_enabled={bs}");
            bs
        }
        Err(e) => {
            eprintln!("  FAIL GetGamingMiscSetting(0x06): {e}");
            all_ok = false;
            true
        }
    };
    if let Err(e) = exec_acer_gaming_method(
        methods::SET_GAMING_MISC_SETTING,
        pack_boot_sound(!initial_boot_sound),
    ) {
        eprintln!("  FAIL Boot Sound toggle: {e}");
        all_ok = false;
    } else if let Err(e) = exec_acer_gaming_method(
        methods::SET_GAMING_MISC_SETTING,
        pack_boot_sound(initial_boot_sound),
    ) {
        eprintln!("  FAIL Boot Sound restore: {e}");
        all_ok = false;
    } else {
        println!("  OK: Boot Sound toggled and restored ({initial_boot_sound})");
    }

    let initial_limit_80 = match get_battery_charge_limit_80() {
        Ok(lim) => {
            println!("  OK: BatteryControl::GetBatteryHealthControlStatus limit_80={lim}");
            lim
        }
        Err(e) => {
            eprintln!("  FAIL GetBatteryHealthControlStatus: {e}");
            all_ok = false;
            false
        }
    };
    if let Err(e) = set_battery_charge_limit_80(!initial_limit_80) {
        eprintln!("  FAIL SetBatteryHealthControl toggle: {e}");
        all_ok = false;
    } else {
        match get_battery_charge_limit_80() {
            Ok(val) if val == !initial_limit_80 => {
                println!("  OK: BatteryControl toggled to {val} and verified");
            }
            Ok(val) => {
                eprintln!("  FAIL: expected {}, got {val}", !initial_limit_80);
                all_ok = false;
            }
            Err(e) => {
                eprintln!("  FAIL read-back after toggle: {e}");
                all_ok = false;
            }
        }
        if let Err(e) = set_battery_charge_limit_80(initial_limit_80) {
            eprintln!("  FAIL restore SetBatteryHealthControl: {e}");
            all_ok = false;
        } else {
            println!("  OK: BatteryControl restored to {initial_limit_80}");
        }
    }

    println!("[6/7] NvAPI GPU OC test (+100/+200 MHz -> read back -> 0/0 MHz)...");
    if let Err(e) = apply_gpu_oc(100, 200) {
        eprintln!("  FAIL apply_gpu_oc(100, 200): {e}");
        all_ok = false;
    } else {
        match get_gpu_oc() {
            Ok((100, 200)) => println!("  OK: get_gpu_oc() read back (100, 200) MHz"),
            Ok((c, m)) => {
                eprintln!("  FAIL: expected (100, 200), got ({c}, {m})");
                all_ok = false;
            }
            Err(e) => {
                eprintln!("  FAIL get_gpu_oc(): {e}");
                all_ok = false;
            }
        }
    }
    if let Err(e) = apply_gpu_oc(0, 0) {
        eprintln!("  FAIL restore apply_gpu_oc(0, 0): {e}");
        all_ok = false;
    } else if let Ok((c, m)) = get_gpu_oc() {
        if (c, m) == (0, 0) {
            println!("  OK: restored get_gpu_oc() = (0, 0) MHz");
        } else {
            eprintln!("  FAIL: expected (0, 0), got ({c}, {m})");
            all_ok = false;
        }
    }

    println!("[7/7] apply_snapshot + rollback via ServiceDaemon...");
    let mut daemon = ServiceDaemon::new(ServiceMode::Live, backend);
    let target = StateSnapshot {
        performance_mode: PerformanceMode::Default,
        fan_control: fan_auto,
        lighting: rgb_cfg,
        toggles: SystemToggles {
            mux_discrete_only: initial_mux,
            boot_sound_enabled: initial_boot_sound,
            battery_charge_limit_80: initial_limit_80,
            ..Default::default()
        },
    };
    match daemon.apply_snapshot(target) {
        Ok(()) => {
            println!("  apply_snapshot OK");
            match daemon.rollback() {
                Ok(()) => println!("  rollback OK (initial state restored)"),
                Err(e) => {
                    eprintln!("  rollback FAIL: {e}");
                    all_ok = false;
                }
            }
        }
        Err(e) => {
            eprintln!("  apply_snapshot FAIL: {e}");
            all_ok = false;
        }
    }

    if !all_ok {
        anyhow::bail!("one or more required live WMI steps failed");
    }
    println!("ALL LIVE HARDWARE TESTS PASSED.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_parses_encode_acer() {
        let cli = Cli::try_parse_from([
            "predator-cli",
            "encode-acer",
            "--packet-id",
            "100",
            "--json",
            r#"{"Function":"OPERATING_MODE","Parameter":{"mode":4}}"#,
        ])
        .expect("parse args");
        assert!(matches!(cli.command, Commands::EncodeAcer { .. }));
    }
}
