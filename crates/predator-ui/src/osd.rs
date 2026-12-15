//! Non-focus-stealing Win32 On-Screen Display (OSD) popup for Performance Mode switches.

use predator_core::PerformanceMode;

/// Formats the OSD banner text for a `PerformanceMode`.
pub fn format_mode_osd_text(mode: PerformanceMode) -> String {
    match mode {
        PerformanceMode::Turbo => "TURBO MODE  •  GPU +100 / +200 MHz".to_string(),
        PerformanceMode::Extreme => "EXTREME MODE".to_string(),
        PerformanceMode::Default => "DEFAULT MODE".to_string(),
        PerformanceMode::Quiet => "QUIET MODE".to_string(),
        PerformanceMode::Eco => "ECO MODE".to_string(),
    }
}

/// Returns a Win32 `COLORREF` (`0x00BBGGRR`) accent color for `mode`.
pub fn mode_accent_colorref(mode: PerformanceMode) -> u32 {
    match mode {
        PerformanceMode::Turbo => 0x0032_46FF,   // Red/Orange (#FF4632)
        PerformanceMode::Extreme => 0x0000_AFFF, // Amber (#FFAF00)
        PerformanceMode::Default => 0x00C7_AE00, // Predator Cyan (#00AEC7)
        PerformanceMode::Quiet | PerformanceMode::Eco => 0x006E_D232, // Green (#32D26E)
    }
}

/// Displays the non-focus-stealing OSD popup for `mode` (auto-hides after 1800ms).
#[cfg(windows)]
pub fn show_mode_osd(mode: PerformanceMode) {
    use std::sync::atomic::{AtomicIsize, Ordering};
    use std::sync::OnceLock;
    use windows::core::w;
    use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        BeginPaint, CreateFontW, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint, FillRect,
        InvalidateRect, SelectObject, SetBkMode, SetTextColor, CLEARTYPE_QUALITY,
        CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DT_CENTER, DT_SINGLELINE, DT_VCENTER,
        FF_SWISS, FW_BOLD, OUT_DEFAULT_PRECIS, PAINTSTRUCT, TRANSPARENT,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, GetSystemMetrics,
        KillTimer, PostMessageW, RegisterClassW, SetLayeredWindowAttributes, SetTimer, ShowWindow,
        TranslateMessage, LWA_ALPHA, MSG, SM_CXSCREEN, SW_HIDE, SW_SHOWNOACTIVATE, WM_APP,
        WM_PAINT, WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
        WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    };

    const OSD_W: i32 = 360;
    const OSD_H: i32 = 58;
    const OSD_TIMER_ID: usize = 1;
    const WM_APP_SHOW_OSD: u32 = WM_APP + 1;

    static OSD_HWND: AtomicIsize = AtomicIsize::new(0);
    static OSD_MODE: std::sync::Mutex<PerformanceMode> =
        std::sync::Mutex::new(PerformanceMode::Default);
    static OSD_INIT: OnceLock<()> = OnceLock::new();

    unsafe extern "system" fn osd_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_APP_SHOW_OSD => {
                if let Some(m) = PerformanceMode::from_u8(wparam.0 as u8) {
                    if let Ok(mut guard) = OSD_MODE.lock() {
                        *guard = m;
                    }
                }
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                let _ = InvalidateRect(hwnd, None, true);
                let _ = SetTimer(hwnd, OSD_TIMER_ID, 1800, None);
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == OSD_TIMER_ID => {
                let _ = KillTimer(hwnd, OSD_TIMER_ID);
                let _ = ShowWindow(hwnd, SW_HIDE);
                LRESULT(0)
            }
            WM_PAINT => {
                let mode = OSD_MODE
                    .lock()
                    .map(|g| *g)
                    .unwrap_or(PerformanceMode::Default);
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                if !hdc.is_invalid() {
                    let full = RECT {
                        left: 0,
                        top: 0,
                        right: OSD_W,
                        bottom: OSD_H,
                    };
                    let accent = mode_accent_colorref(mode);
                    let border_brush = CreateSolidBrush(COLORREF(accent));
                    FillRect(hdc, &full, border_brush);
                    let _ = DeleteObject(border_brush);

                    let inner = RECT {
                        left: 2,
                        top: 2,
                        right: OSD_W - 2,
                        bottom: OSD_H - 2,
                    };
                    let bg_brush = CreateSolidBrush(COLORREF(0x001C_1512)); // #12151C
                    FillRect(hdc, &inner, bg_brush);
                    let _ = DeleteObject(bg_brush);

                    let font = CreateFontW(
                        20,
                        0,
                        0,
                        0,
                        FW_BOLD.0 as i32,
                        0,
                        0,
                        0,
                        DEFAULT_CHARSET.0 as u32,
                        OUT_DEFAULT_PRECIS.0 as u32,
                        CLIP_DEFAULT_PRECIS.0 as u32,
                        CLEARTYPE_QUALITY.0 as u32,
                        (DEFAULT_PITCH.0 | FF_SWISS.0) as u32,
                        w!("Segoe UI"),
                    );
                    let old_font = SelectObject(hdc, font);
                    let _ = SetBkMode(hdc, TRANSPARENT);
                    let _ = SetTextColor(hdc, COLORREF(0x00F5_F5F5));

                    let text = format_mode_osd_text(mode);
                    let mut wide: Vec<u16> = text.encode_utf16().collect();
                    let mut text_rect = inner;
                    DrawTextW(
                        hdc,
                        &mut wide,
                        &mut text_rect,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    );

                    SelectObject(hdc, old_font);
                    let _ = DeleteObject(font);
                }
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    OSD_INIT.get_or_init(|| {
        std::thread::spawn(move || unsafe {
            let hinst: windows::Win32::Foundation::HINSTANCE =
                GetModuleHandleW(None).unwrap_or_default().into();
            let class_name = w!("PredatorSenseRsOsd");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(osd_wnd_proc),
                hInstance: hinst,
                lpszClassName: class_name,
                ..Default::default()
            };
            RegisterClassW(&wc);

            let screen_w = GetSystemMetrics(SM_CXSCREEN);
            let x = ((screen_w - OSD_W) / 2).max(0);
            let y = 44;

            if let Ok(hwnd) = CreateWindowExW(
                WS_EX_TOPMOST
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | WS_EX_TRANSPARENT
                    | WS_EX_LAYERED,
                class_name,
                w!("PredatorSense OSD"),
                WS_POPUP,
                x,
                y,
                OSD_W,
                OSD_H,
                None,
                None,
                hinst,
                None,
            ) {
                let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 230, LWA_ALPHA);
                OSD_HWND.store(hwnd.0 as isize, Ordering::Release);
                let _ = PostMessageW(hwnd, WM_APP_SHOW_OSD, WPARAM(mode.as_u8() as usize), LPARAM(0));

                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        });
    });

    let raw = OSD_HWND.load(Ordering::Acquire);
    if raw != 0 {
        unsafe {
            let hwnd = HWND(raw as *mut std::ffi::c_void);
            let _ = PostMessageW(
                hwnd,
                WM_APP_SHOW_OSD,
                WPARAM(mode.as_u8() as usize),
                LPARAM(0),
            );
        }
    }
}

#[cfg(not(windows))]
pub fn show_mode_osd(_mode: PerformanceMode) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn osd_text_formats_all_modes() {
        assert!(format_mode_osd_text(PerformanceMode::Turbo).contains("TURBO"));
        assert!(format_mode_osd_text(PerformanceMode::Quiet).contains("QUIET"));
        assert_ne!(
            mode_accent_colorref(PerformanceMode::Turbo),
            mode_accent_colorref(PerformanceMode::Default)
        );
    }
}
