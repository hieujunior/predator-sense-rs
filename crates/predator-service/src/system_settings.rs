//! Windows Settings implementations for:
//! - Bluelight Shield™ (`SetDeviceGammaRamp`)
//! - Sticky Keys (`SystemParametersInfoW` `SPI_GETSTICKYKEYS` / `SPI_SETSTICKYKEYS`)
//! - 30s Idle Detection (`GetLastInputInfo` + `GetTickCount`)
//! - Boot Logo Customization (`mountvol` ESP `\EFI\OEM\AcerLogo.{jpg,gif}` + `C:\Recovery\OEM\BiosAnimation\`)

use std::path::Path;

use predator_core::BluelightMode;

use crate::ServiceError;

/// Returns `(r_scale, g_scale, b_scale)` multipliers for `BluelightMode` (`#72`).
pub fn bluelight_rgb_scales(mode: BluelightMode) -> (f32, f32, f32) {
    match mode {
        BluelightMode::Off => (1.0, 1.0, 1.0),
        BluelightMode::Low => (1.0, 0.94, 0.82),
        BluelightMode::Medium => (1.0, 0.88, 0.68),
        BluelightMode::High => (1.0, 0.80, 0.52),
        BluelightMode::LongHour => (1.0, 0.86, 0.62),
    }
}

/// Builds a 256-entry `[u16; 768]` (`R[256], G[256], B[256]`) gamma ramp for `SetDeviceGammaRamp`.
pub fn build_gamma_ramp(mode: BluelightMode) -> [u16; 768] {
    let (rs, gs, bs) = bluelight_rgb_scales(mode);
    let mut ramp = [0u16; 768];
    for i in 0..256 {
        let base = (i as f32) * 256.0;
        ramp[i] = (base * rs).round().clamp(0.0, 65535.0) as u16;
        ramp[256 + i] = (base * gs).round().clamp(0.0, 65535.0) as u16;
        ramp[512 + i] = (base * bs).round().clamp(0.0, 65535.0) as u16;
    }
    ramp
}

/// Applies `BluelightMode` via Win32 `GetDC(0)` + `SetDeviceGammaRamp` + `ReleaseDC`.
#[cfg(windows)]
pub fn apply_bluelight_shield(mode: BluelightMode) -> Result<(), ServiceError> {
    use windows::Win32::Graphics::Gdi::{GetDC, ReleaseDC};
    use windows::Win32::UI::ColorSystem::SetDeviceGammaRamp;

    let ramp = build_gamma_ramp(mode);
    unsafe {
        let hdc = GetDC(None);
        if hdc.is_invalid() {
            return Err(ServiceError::Hardware("GetDC(0) failed".to_string()));
        }
        let ok = SetDeviceGammaRamp(hdc, ramp.as_ptr().cast());
        let _ = ReleaseDC(None, hdc);
        if !ok.as_bool() {
            return Err(ServiceError::Hardware(
                "SetDeviceGammaRamp returned FALSE".to_string(),
            ));
        }
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn apply_bluelight_shield(_mode: BluelightMode) -> Result<(), ServiceError> {
    Err(ServiceError::LiveBackendUnavailable)
}

/// Reads Windows Sticky Keys enabled state via `SPI_GETSTICKYKEYS` (`0x003A`).
#[cfg(windows)]
pub fn get_sticky_keys() -> Result<bool, ServiceError> {
    use windows::Win32::UI::Accessibility::{SKF_STICKYKEYSON, STICKYKEYS, STICKYKEYS_FLAGS};
    use windows::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, SPI_GETSTICKYKEYS, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    };

    unsafe {
        let mut sk = STICKYKEYS {
            cbSize: std::mem::size_of::<STICKYKEYS>() as u32,
            dwFlags: STICKYKEYS_FLAGS(0),
        };
        SystemParametersInfoW(
            SPI_GETSTICKYKEYS,
            sk.cbSize,
            Some(std::ptr::addr_of_mut!(sk).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .map_err(|e| ServiceError::Hardware(format!("SPI_GETSTICKYKEYS failed: {e}")))?;
        Ok((sk.dwFlags & SKF_STICKYKEYSON).0 != 0)
    }
}

#[cfg(not(windows))]
pub fn get_sticky_keys() -> Result<bool, ServiceError> {
    Ok(false)
}

/// Sets Windows Sticky Keys enabled state via `SPI_SETSTICKYKEYS` (`0x003B`).
#[cfg(windows)]
pub fn set_sticky_keys(enabled: bool) -> Result<(), ServiceError> {
    use windows::Win32::UI::Accessibility::{SKF_STICKYKEYSON, STICKYKEYS, STICKYKEYS_FLAGS};
    use windows::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SPI_GETSTICKYKEYS,
        SPI_SETSTICKYKEYS, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    };

    unsafe {
        let mut sk = STICKYKEYS {
            cbSize: std::mem::size_of::<STICKYKEYS>() as u32,
            dwFlags: STICKYKEYS_FLAGS(0),
        };
        let _ = SystemParametersInfoW(
            SPI_GETSTICKYKEYS,
            sk.cbSize,
            Some(std::ptr::addr_of_mut!(sk).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        if enabled {
            sk.dwFlags |= SKF_STICKYKEYSON;
        } else {
            sk.dwFlags &= !SKF_STICKYKEYSON;
        }
        SystemParametersInfoW(
            SPI_SETSTICKYKEYS,
            sk.cbSize,
            Some(std::ptr::addr_of_mut!(sk).cast()),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )
        .map_err(|e| ServiceError::Hardware(format!("SPI_SETSTICKYKEYS failed: {e}")))?;
        Ok(())
    }
}

#[cfg(not(windows))]
pub fn set_sticky_keys(_enabled: bool) -> Result<(), ServiceError> {
    Err(ServiceError::LiveBackendUnavailable)
}

/// Returns milliseconds since last keyboard/mouse input (`GetLastInputInfo` + `GetTickCount`).
#[cfg(windows)]
pub fn windows_idle_ms() -> u32 {
    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

    unsafe {
        let mut info = LASTINPUTINFO {
            cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        if GetLastInputInfo(&mut info).as_bool() {
            GetTickCount().wrapping_sub(info.dwTime)
        } else {
            0
        }
    }
}

#[cfg(not(windows))]
pub fn windows_idle_ms() -> u32 {
    0
}

fn find_free_drive_letter() -> Option<char> {
    ('M'..='Z')
        .rev()
        .find(|&letter| !Path::new(&format!("{letter}:\\")).exists())
}

fn run_mountvol(args: &[&str]) -> Result<(), ServiceError> {
    let mut cmd = std::process::Command::new("mountvol");
    cmd.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd
        .output()
        .map_err(|e| ServiceError::Hardware(format!("mountvol {args:?} failed: {e}")))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(ServiceError::Hardware(format!(
            "mountvol {args:?} exited {}: {}",
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        )))
    }
}

/// Applies a custom `.jpg` or `.gif` boot logo to ESP `\EFI\OEM\AcerLogo.{jpg,gif}` and `C:\Recovery\OEM\BiosAnimation\`.
pub fn apply_boot_logo(source_path: &Path) -> Result<(), ServiceError> {
    if !source_path.exists() {
        return Err(ServiceError::Hardware(format!(
            "boot logo file not found: {}",
            source_path.display()
        )));
    }
    let ext = source_path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    let target_name = match ext.as_str() {
        "jpg" | "jpeg" => "AcerLogo.jpg",
        "gif" => "AcerLogo.gif",
        _ => {
            return Err(ServiceError::Hardware(
                "boot logo must be .jpg/.jpeg or .gif".to_string(),
            ))
        }
    };

    let recovery_dir = Path::new(r"C:\Recovery\OEM\BiosAnimation");
    if std::fs::create_dir_all(recovery_dir).is_ok() {
        let _ = std::fs::copy(source_path, recovery_dir.join(target_name));
    }

    let drive = find_free_drive_letter()
        .ok_or_else(|| ServiceError::Hardware("no free drive letter for ESP mount".to_string()))?;
    let mount_target = format!("{drive}:");
    run_mountvol(&[&mount_target, "/S"])?;

    let copy_res = (|| -> Result<(), ServiceError> {
        let oem_dir = std::path::PathBuf::from(format!("{drive}:\\EFI\\OEM"));
        std::fs::create_dir_all(&oem_dir)
            .map_err(|e| ServiceError::Hardware(format!("create ESP EFI\\OEM failed: {e}")))?;
        let _ = std::fs::remove_file(oem_dir.join("AcerLogo.jpg"));
        let _ = std::fs::remove_file(oem_dir.join("AcerLogo.gif"));
        std::fs::copy(source_path, oem_dir.join(target_name))
            .map_err(|e| ServiceError::Hardware(format!("copy boot logo to ESP failed: {e}")))?;
        Ok(())
    })();

    let _ = run_mountvol(&[&mount_target, "/D"]);
    copy_res
}

/// Restores default BIOS boot logo by deleting `\EFI\OEM\AcerLogo.{jpg,gif}` on the ESP.
pub fn restore_boot_logo() -> Result<(), ServiceError> {
    let drive = find_free_drive_letter()
        .ok_or_else(|| ServiceError::Hardware("no free drive letter for ESP mount".to_string()))?;
    let mount_target = format!("{drive}:");
    run_mountvol(&[&mount_target, "/S"])?;

    let oem_dir = std::path::PathBuf::from(format!("{drive}:\\EFI\\OEM"));
    let _ = std::fs::remove_file(oem_dir.join("AcerLogo.jpg"));
    let _ = std::fs::remove_file(oem_dir.join("AcerLogo.gif"));

    let _ = run_mountvol(&[&mount_target, "/D"]);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bluelight_gamma_ramp_scales_blue_channel() {
        let off = build_gamma_ramp(BluelightMode::Off);
        let high = build_gamma_ramp(BluelightMode::High);
        // At index 255: red is 255*256 = 65280 for both, blue is 65280 vs ~33946
        assert_eq!(off[255], 65280);
        assert_eq!(off[512 + 255], 65280);
        assert_eq!(high[255], 65280);
        assert!(high[512 + 255] < off[512 + 255] / 2 + 1500);
    }
}
