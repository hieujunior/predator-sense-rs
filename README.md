# PredatorSense RS (`predator-sense-rs`)

Lightweight native Rust replacement for Acer PredatorSense on **Acer Predator Helios Neo 16 (PHN16-71)**.

## Features

- **Performance Modes**: `Quiet (0)`, `Default (1)`, `Extreme (4)`, `Turbo (5)` via `ROOT\WMI` `AcerGamingFunction` (`SetGamingMiscSetting` `0x0B`), plus real NVIDIA GPU Turbo OC (`+100 MHz` Core / `+200 MHz` VRAM via `NvAPI_GPU_SetPstates20`).
- **Fan Control**: `Auto`, `Max`, and `Custom` (manual sliders or 4-point **Temperature Fan Curve** with automatic 2s interpolation).
- **4-Zone Keyboard RGB (`Helios`)**: `SetGamingLED` + `SetGamingKBBacklight` + `SetGamingRgbKb` per-zone colors, effects, presets, and brightness (`0..=5`).
- **Physical Keys & OSD**:
  - **Mode / Turbo Key** (`APGeEvent` `0x07`) with `Cycle Modes` / `Toggle Turbo` and non-focus-stealing Win32 OSD popup.
  - **PredatorSense Key** (`RegisterRawInputDevices` `0x0001:0x0006` `MakeCode 0x75` + `0x0088:0x0001` HID + `WH_KEYBOARD_LL`) restores the app from the System Tray.
- **System Settings**:
  - **Bluelight Shield™** (`Off`, `Low`, `Medium`, `High`, `Long Hour` via `SetDeviceGammaRamp`)
  - **Battery Charge Limit (80%)** (`ROOT\WMI` `BatteryControl::SetBatteryHealthControl`)
  - **MUX Switch** (`GPU_MODE`), **LCD Overdrive**, **Boot Animation & Sound** + **Boot Logo Customization**, **Sticky Keys**, **30s Keyboard Backlight Auto-Off**, and **Start with Windows (Admin Task)**.
- **Persistence & System Tray**: Saves settings to `C:\ProgramData\PredatorSenseRS\config.json` (fallback `%APPDATA%\PredatorSenseRS\config.json`), minimizes to System Tray on close, and supports `--minimized`.

## Requirements

- **Windows 11 / 10 x64** on Acer Predator PHN16-71.
- **Run as Administrator**: Required for `ROOT\WMI` (`AcerGamingFunction`, `BatteryControl`), `nvapi64.dll` OC, and ESP boot logo mounting.

## Side-by-Side Service Cutover & Rollback

Before running `predator-ui.exe` in full control, you can stop the stock Acer services (and restore them anytime):

```powershell
# Preview (Dry-Run)
.\scripts\cutover-to-rust.ps1 -DryRun

# Stop Acer services (requires Admin)
.\scripts\cutover-to-rust.ps1 -DryRun:$false

# One-click rollback to Acer services (requires Admin)
.\scripts\rollback-to-acer.ps1 -DryRun:$false
```

## Build, Test & Package

```powershell
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
.\scripts\verify-parity.ps1 -Mode all
.\scripts\package-release.ps1
```

Outputs in `dist/`:
- `PredatorSense-RS-Setup.exe` (native installer with `--uninstall` support)
- `PredatorSense-RS-v0.1.0-win64-portable.zip`
