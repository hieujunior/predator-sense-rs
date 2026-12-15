//! Low-level keyboard hook (`WH_KEYBOARD_LL`) + `RegisterRawInputDevices` (`RIDEV_INPUTSINK`)
//! for the physical PredatorSense launch key (`MakeCode == 0x75` extended, `VK_LAUNCH_APP1`/`2`,
//! and Acer Vendor HID `0x0088:0x0001` `bRawData[1..=2] == [0x81, 0xFF]`).

use std::sync::mpsc::Sender;

use predator_service::wmi_acer::ApgeHardwareEvent;

/// Pure helper: checks whether a RawInput HID report matches `(u32_le & 0x00FF_FF00) == 0x00FF_8100`.
pub fn is_acer_vendor_hid_key(raw_data: &[u8]) -> bool {
    raw_data.len() >= 3 && raw_data[1] == 0x81 && raw_data[2] == 0xFF
}

/// Pure helper: checks whether a keyboard MakeCode/Flags match PredatorSense key (`0x75` extended key-down).
pub fn is_predator_keyboard_scancode(make_code: u32, is_extended: bool, is_break: bool) -> bool {
    !is_break && is_extended && matches!(make_code, 0x75 | 0x76 | 0xF5)
}

/// Restores and brings the PredatorSense RS window to the foreground asynchronously via Win32
/// (`ShowWindowAsync` avoids cross-thread `SendMessage` deadlocks with `winit`).
#[cfg(windows)]
pub fn bring_main_window_to_front() {
    use windows::core::w;
    use windows::Win32::UI::WindowsAndMessaging::{
        AllowSetForegroundWindow, FindWindowW, SetForegroundWindow, ShowWindowAsync, ASFW_ANY,
        SW_RESTORE, SW_SHOW,
    };

    unsafe {
        if let Ok(hwnd) = FindWindowW(None, w!("PredatorSense RS (PHN16-71)")) {
            if !hwnd.0.is_null() {
                let _ = AllowSetForegroundWindow(ASFW_ANY);
                let _ = ShowWindowAsync(hwnd, SW_SHOW);
                let _ = ShowWindowAsync(hwnd, SW_RESTORE);
                let _ = SetForegroundWindow(hwnd);
            }
        }
    }
}

#[cfg(not(windows))]
pub fn bring_main_window_to_front() {}

/// Spawns a background Win32 thread running both `WH_KEYBOARD_LL` and a hidden `HWND_MESSAGE`
/// `RegisterRawInputDevices` (`RIDEV_INPUTSINK`) listener for `(0x0001, 0x0006)` & `(0x0088, 0x0001)`.
#[cfg(windows)]
pub fn spawn_predator_key_hook(tx: Sender<ApgeHardwareEvent>) -> std::thread::JoinHandle<()> {
    use std::sync::OnceLock;
    use windows::core::w;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Input::{
        GetRawInputData, RegisterRawInputDevices, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE,
        RAWINPUTHEADER, RIDEV_INPUTSINK, RID_INPUT, RIM_TYPEHID, RIM_TYPEKEYBOARD,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW,
        RegisterClassW, SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, HWND_MESSAGE,
        KBDLLHOOKSTRUCT, LLKHF_EXTENDED, MSG, RI_KEY_BREAK, RI_KEY_E0, WH_KEYBOARD_LL,
        WINDOW_EX_STYLE, WINDOW_STYLE, WM_INPUT, WM_KEYDOWN, WM_SYSKEYDOWN, WNDCLASSW,
    };

    static KEY_TX: OnceLock<Sender<ApgeHardwareEvent>> = OnceLock::new();
    let _ = KEY_TX.set(tx);

    unsafe extern "system" fn ll_keyboard_proc(
        code: i32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if code >= 0 && (wparam.0 as u32 == WM_KEYDOWN || wparam.0 as u32 == WM_SYSKEYDOWN) {
            let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
            let is_extended = (kb.flags.0 & LLKHF_EXTENDED.0) != 0;
            let is_launch_vk = kb.vkCode == 0xB6 || kb.vkCode == 0xB7;
            if is_launch_vk || is_predator_keyboard_scancode(kb.scanCode, is_extended, false) {
                if let Some(sender) = KEY_TX.get() {
                    let _ = sender.send(ApgeHardwareEvent::PredatorSenseKey);
                }
            }
        }
        CallNextHookEx(None, code, wparam, lparam)
    }

    unsafe extern "system" fn raw_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_INPUT {
            let hraw = HRAWINPUT(lparam.0 as *mut std::ffi::c_void);
            let mut size = 0u32;
            let header_size = std::mem::size_of::<RAWINPUTHEADER>() as u32;
            if GetRawInputData(hraw, RID_INPUT, None, &mut size, header_size) == 0 && size > 0 {
                let mut buf = vec![0u8; size as usize];
                if GetRawInputData(
                    hraw,
                    RID_INPUT,
                    Some(buf.as_mut_ptr().cast()),
                    &mut size,
                    header_size,
                ) == size
                {
                    let raw = &*(buf.as_ptr().cast::<RAWINPUT>());
                    if raw.header.dwType == RIM_TYPEKEYBOARD.0 {
                        let kb = raw.data.keyboard;
                        let is_ext = (kb.Flags as u32 & RI_KEY_E0) != 0;
                        let is_brk = (kb.Flags as u32 & RI_KEY_BREAK) != 0;
                        if is_predator_keyboard_scancode(kb.MakeCode as u32, is_ext, is_brk) {
                            if let Some(sender) = KEY_TX.get() {
                                let _ = sender.send(ApgeHardwareEvent::PredatorSenseKey);
                            }
                        }
                    } else if raw.header.dwType == RIM_TYPEHID.0 {
                        let hid = &raw.data.hid;
                        let count = hid.dwCount as usize;
                        let item_size = hid.dwSizeHid as usize;
                        let total = count.saturating_mul(item_size);
                        let raw_ptr = std::ptr::addr_of!(hid.bRawData).cast::<u8>();
                        let header_offset = raw_ptr as usize - buf.as_ptr() as usize;
                        if header_offset + total <= buf.len() && total >= 3 {
                            let bytes = std::slice::from_raw_parts(raw_ptr, total);
                            if is_acer_vendor_hid_key(bytes) {
                                if let Some(sender) = KEY_TX.get() {
                                    let _ = sender.send(ApgeHardwareEvent::PredatorSenseKey);
                                }
                            }
                        }
                    }
                }
            }
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    std::thread::spawn(move || unsafe {
        let hinst = GetModuleHandleW(None).ok();
        let class_name = w!("PredatorSenseRsRawInput");
        let hinst_val: windows::Win32::Foundation::HINSTANCE =
            hinst.unwrap_or_default().into();
        let wc = WNDCLASSW {
            lpfnWndProc: Some(raw_wnd_proc),
            hInstance: hinst_val,
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassW(&wc);

        if let Ok(hwnd) = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            class_name,
            w!("PredatorSenseRsRawInput"),
            WINDOW_STYLE::default(),
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            None,
            hinst_val,
            None,
        ) {
            let devices = [
                RAWINPUTDEVICE {
                    usUsagePage: 0x0001,
                    usUsage: 0x0006,
                    dwFlags: RIDEV_INPUTSINK,
                    hwndTarget: hwnd,
                },
                RAWINPUTDEVICE {
                    usUsagePage: 0x0088,
                    usUsage: 0x0001,
                    dwFlags: RIDEV_INPUTSINK,
                    hwndTarget: hwnd,
                },
            ];
            let _ = RegisterRawInputDevices(&devices, std::mem::size_of::<RAWINPUTDEVICE>() as u32);
        }

        let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_keyboard_proc), None, 0).ok();
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        if let Some(h) = hook {
            let _ = UnhookWindowsHookEx(h);
        }
    })
}

#[cfg(not(windows))]
pub fn spawn_predator_key_hook(_tx: Sender<ApgeHardwareEvent>) -> std::thread::JoinHandle<()> {
    std::thread::spawn(|| {})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_acer_raw_input_and_scancode_0x75() {
        assert!(is_predator_keyboard_scancode(0x75, true, false));
        assert!(!is_predator_keyboard_scancode(0x75, true, true));
        assert!(!is_predator_keyboard_scancode(0x75, false, false));
        assert!(is_acer_vendor_hid_key(&[0x01, 0x81, 0xFF, 0x00]));
        assert!(!is_acer_vendor_hid_key(&[0x01, 0x80, 0xFF, 0x00]));
    }
}
