//! Software-driven Helios 4-zone keyboard RGB effects (`SetGamingRgbKb`),
//! including Thermal Reactive, WASAPI Audio Visualizer, Mode Sync, Knight Rider,
//! Fire, Gradient Wave, and Screen Ambilight.

use predator_core::{PerformanceMode, RgbColor};

fn lerp_u8(a: u8, b: u8, t: f32) -> u8 {
    let t = t.clamp(0.0, 1.0);
    ((a as f32) + ((b as f32) - (a as f32)) * t)
        .round()
        .clamp(0.0, 255.0) as u8
}

fn lerp_color(a: RgbColor, b: RgbColor, t: f32) -> RgbColor {
    RgbColor {
        r: lerp_u8(a.r, b.r, t),
        g: lerp_u8(a.g, b.g, t),
        b: lerp_u8(a.b, b.b, t),
    }
}

fn scale_color(c: RgbColor, factor: f32) -> RgbColor {
    let f = factor.clamp(0.0, 1.0);
    RgbColor {
        r: ((c.r as f32) * f).round().clamp(0.0, 255.0) as u8,
        g: ((c.g as f32) * f).round().clamp(0.0, 255.0) as u8,
        b: ((c.b as f32) * f).round().clamp(0.0, 255.0) as u8,
    }
}

/// Maps temperature in °C (`<=45°C` Green -> `65°C` Yellow -> `80°C` Orange -> `>=92°C` Red).
pub fn temp_to_rgb(temp_c: f32) -> RgbColor {
    let green = RgbColor { r: 0, g: 220, b: 70 };
    let yellow = RgbColor { r: 245, g: 215, b: 0 };
    let orange = RgbColor { r: 255, g: 110, b: 0 };
    let red = RgbColor { r: 255, g: 15, b: 20 };

    if temp_c <= 45.0 {
        green
    } else if temp_c < 65.0 {
        lerp_color(green, yellow, (temp_c - 45.0) / 20.0)
    } else if temp_c < 80.0 {
        lerp_color(yellow, orange, (temp_c - 65.0) / 15.0)
    } else if temp_c < 92.0 {
        lerp_color(orange, red, (temp_c - 80.0) / 12.0)
    } else {
        red
    }
}

/// Thermal Reactive: Zones 1-2 track CPU temp, Zones 3-4 track GPU temp.
pub fn thermal_reactive_zones(cpu_temp_c: f32, gpu_temp_c: f32) -> [RgbColor; 4] {
    let cpu = temp_to_rgb(cpu_temp_c);
    let gpu = temp_to_rgb(gpu_temp_c);
    [cpu, cpu, gpu, gpu]
}

/// Mode Sync: maps active PerformanceMode to signature Predator colors.
pub fn mode_sync_zones(mode: PerformanceMode) -> [RgbColor; 4] {
    let c = match mode {
        PerformanceMode::Quiet | PerformanceMode::Eco => RgbColor { r: 0, g: 210, b: 95 },
        PerformanceMode::Default => RgbColor { r: 0, g: 174, b: 199 },
        PerformanceMode::Extreme => RgbColor { r: 255, g: 145, b: 0 },
        PerformanceMode::Turbo => RgbColor { r: 255, g: 20, b: 35 },
    };
    [c; 4]
}

/// Knight Rider / Scanner: smooth bouncing pulse across zones 0..=3 with fading trail.
pub fn knight_rider_zones(phase: f32, base: RgbColor) -> [RgbColor; 4] {
    let cycle = phase.rem_euclid(2.0);
    let pos = if cycle <= 1.0 {
        cycle * 3.0
    } else {
        (2.0 - cycle) * 3.0
    };
    let mut out = [RgbColor::default(); 4];
    for (idx, slot) in out.iter_mut().enumerate() {
        let dist = ((idx as f32) - pos).abs();
        let intensity = (1.0 - dist * 0.72).clamp(0.06, 1.0);
        *slot = scale_color(base, intensity);
    }
    out
}

/// Fire / Campfire: warm flickering embers across 4 zones.
pub fn fire_zones(tick: u64) -> [RgbColor; 4] {
    let mut out = [RgbColor::default(); 4];
    for (idx, slot) in out.iter_mut().enumerate() {
        let seed = tick
            .wrapping_mul(6364136223846793005)
            .wrapping_add((idx as u64 + 1).wrapping_mul(1442695040888963407));
        let h = ((seed >> 32) & 0xFF) as f32 / 255.0;
        let red = RgbColor { r: 255, g: 35, b: 0 };
        let amber = RgbColor { r: 255, g: 145, b: 10 };
        let ember = lerp_color(red, amber, h);
        *slot = scale_color(ember, 0.45 + 0.55 * h);
    }
    out
}

/// Gradient Wave: smooth shifting wave cycling through the 4 user zone colors.
pub fn gradient_wave_zones(phase: f32, palette: &[RgbColor; 4]) -> [RgbColor; 4] {
    let mut out = [RgbColor::default(); 4];
    for (idx, slot) in out.iter_mut().enumerate() {
        let p = (phase + (idx as f32) * 0.25).rem_euclid(1.0) * 4.0;
        let i0 = (p.floor() as usize) % 4;
        let i1 = (i0 + 1) % 4;
        let frac = p.fract();
        *slot = lerp_color(palette[i0], palette[i1], frac);
    }
    out
}

/// Audio Visualizer: reactive 4-zone VU meter + peak color shift.
pub fn audio_visualizer_zones(peak: f32, base: RgbColor) -> [RgbColor; 4] {
    let level = (peak * 1.45).clamp(0.0, 1.0);
    let hot = RgbColor { r: 255, g: 30, b: 70 };
    let mid = RgbColor { r: 0, g: 220, b: 180 };
    let mut out = [RgbColor::default(); 4];
    for (idx, slot) in out.iter_mut().enumerate() {
        let threshold = (idx as f32) * 0.22;
        let zone_amp = ((level - threshold) / 0.28).clamp(0.08, 1.0);
        let tone = if level > 0.72 && idx >= 2 {
            lerp_color(base, hot, (level - 0.65) * 2.5)
        } else {
            lerp_color(base, mid, level * 0.4)
        };
        *slot = scale_color(tone, zone_amp);
    }
    out
}

/// Windows WASAPI `IAudioMeterInformation` peak reader (`0.0..=1.0`).
#[cfg(windows)]
pub struct AudioPeakMeter {
    meter: windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation,
    should_uninit: bool,
}

#[cfg(windows)]
impl AudioPeakMeter {
    pub fn new() -> Option<Self> {
        use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
        use windows::Win32::Media::Audio::{
            eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator,
        };
        use windows::Win32::System::Com::{
            CoCreateInstance, CoInitializeEx, CLSCTX_ALL, CLSCTX_INPROC_SERVER,
            COINIT_MULTITHREADED,
        };

        unsafe {
            let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
            let should_uninit = hr.is_ok();
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER).ok()?;
            let device = enumerator
                .GetDefaultAudioEndpoint(eRender, eConsole)
                .ok()?;
            let meter: IAudioMeterInformation = device.Activate(CLSCTX_ALL, None).ok()?;
            Some(Self {
                meter,
                should_uninit,
            })
        }
    }

    pub fn peak_value(&self) -> f32 {
        unsafe { self.meter.GetPeakValue().unwrap_or(0.0).clamp(0.0, 1.0) }
    }
}

#[cfg(windows)]
impl Drop for AudioPeakMeter {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe {
                windows::Win32::System::Com::CoUninitialize();
            }
        }
    }
}

#[cfg(not(windows))]
pub struct AudioPeakMeter;

#[cfg(not(windows))]
impl AudioPeakMeter {
    pub fn new() -> Option<Self> {
        None
    }
    pub fn peak_value(&self) -> f32 {
        0.0
    }
}

/// Samples the primary monitor into 4 horizontal zone colors via Win32 GDI `StretchBlt` (`4x1`).
#[cfg(windows)]
pub fn sample_screen_ambilight_zones() -> Option<[RgbColor; 4]> {
    use std::ffi::c_void;
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC,
        SelectObject, SetStretchBltMode, StretchBlt, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
        DIB_RGB_COLORS, HALFTONE, SRCCOPY,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};

    unsafe {
        let w = GetSystemMetrics(SM_CXSCREEN);
        let h = GetSystemMetrics(SM_CYSCREEN);
        if w <= 0 || h <= 0 {
            return None;
        }
        let screen_dc = GetDC(None);
        if screen_dc.0.is_null() {
            return None;
        }
        let mem_dc = CreateCompatibleDC(screen_dc);
        if mem_dc.0.is_null() {
            let _ = ReleaseDC(None, screen_dc);
            return None;
        }

        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = 4;
        bmi.bmiHeader.biHeight = -1; // top-down 4x1 BGRA
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB.0;

        let mut bits: *mut c_void = std::ptr::null_mut();
        let Ok(hbmp) = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(mem_dc);
            let _ = ReleaseDC(None, screen_dc);
            return None;
        };

        let old_obj = SelectObject(mem_dc, hbmp);
        let _ = SetStretchBltMode(mem_dc, HALFTONE);
        let y_start = (h as f32 * 0.20) as i32;
        let sample_h = (h - y_start).max(1);
        let ok = StretchBlt(mem_dc, 0, 0, 4, 1, screen_dc, 0, y_start, w, sample_h, SRCCOPY)
            .as_bool();

        let result = if ok && !bits.is_null() {
            let px = std::slice::from_raw_parts(bits.cast::<u8>(), 16);
            let mut zones = [RgbColor::default(); 4];
            for i in 0..4 {
                let b = px[i * 4];
                let g = px[i * 4 + 1];
                let r = px[i * 4 + 2];
                // Boost slightly so dark scenes stay readable on keyboard LEDs
                zones[i] = RgbColor { r, g, b };
            }
            Some(zones)
        } else {
            None
        };

        let _ = SelectObject(mem_dc, old_obj);
        let _ = DeleteObject(hbmp);
        let _ = DeleteDC(mem_dc);
        let _ = ReleaseDC(None, screen_dc);
        result
    }
}

#[cfg(not(windows))]
pub fn sample_screen_ambilight_zones() -> Option<[RgbColor; 4]> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thermal_reactive_maps_cool_cpu_and_hot_gpu() {
        let zones = thermal_reactive_zones(40.0, 95.0);
        assert!(zones[0].g > zones[0].r); // cool green
        assert!(zones[2].r > zones[2].g); // hot red
        assert_eq!(zones[0], zones[1]);
        assert_eq!(zones[2], zones[3]);
    }

    #[test]
    fn knight_rider_and_gradient_wave_produce_valid_frames() {
        let kr = knight_rider_zones(0.0, RgbColor { r: 255, g: 0, b: 0 });
        assert_eq!(kr[0].r, 255);
        assert!(kr[3].r < kr[0].r);

        let palette = [
            RgbColor { r: 255, g: 0, b: 0 },
            RgbColor { r: 0, g: 255, b: 0 },
            RgbColor { r: 0, g: 0, b: 255 },
            RgbColor { r: 255, g: 255, b: 0 },
        ];
        let gw = gradient_wave_zones(0.0, &palette);
        assert_eq!(gw, palette);
    }

    #[test]
    fn fire_and_audio_visualizer_scale_within_bounds() {
        let fire = fire_zones(42);
        assert!(fire.iter().any(|c| c.r > 100));
        let av = audio_visualizer_zones(0.8, RgbColor { r: 0, g: 174, b: 199 });
        assert!(av[0].g > 0 || av[0].b > 0 || av[0].r > 0);
    }
}
