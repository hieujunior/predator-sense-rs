//! System tray icon & menu builder using `tray-icon`.

use tray_icon::menu::{Menu, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

/// `Send + Sync` string copies of the menu IDs for the background coordinator thread.
#[derive(Debug, Clone)]
pub struct TrayIdStrings {
    pub show_window: String,
    pub mode_quiet: String,
    pub mode_default: String,
    pub mode_extreme: String,
    pub mode_turbo: String,
    pub quit: String,
}

/// Active tray icon + menu handles (must stay alive on the main thread).
pub struct TrayState {
    pub _tray: TrayIcon,
    pub id_strings: TrayIdStrings,
}

/// Generates a crisp 32x32 Predator cyan-on-dark RGBA icon without external asset dependencies.
fn make_predator_icon() -> Result<Icon, tray_icon::BadIcon> {
    const W: u32 = 32;
    const H: u32 = 32;
    let mut rgba = Vec::with_capacity((W * H * 4) as usize);
    for y in 0..H {
        for x in 0..W {
            let dx = (x as i32 - 16).abs();
            let dy = (y as i32 - 16).abs();
            let border = x <= 1 || x >= W - 2 || y <= 1 || y >= H - 2;
            let diamond = dx + dy <= 10 && dx + dy >= 6;
            let core = dx <= 2 && dy <= 4;
            if border || diamond || core {
                // Predator Cyan (#00AEC7)
                rgba.extend_from_slice(&[0x00, 0xAE, 0xC7, 0xFF]);
            } else {
                // Dark slate background
                rgba.extend_from_slice(&[0x12, 0x16, 0x1F, 0xFF]);
            }
        }
    }
    Icon::from_rgba(rgba, W, H)
}

/// Builds the system tray icon and menu.
pub fn build_tray_state() -> Result<TrayState, Box<dyn std::error::Error>> {
    let menu = Menu::new();
    let show_window = MenuItem::new("Show PredatorSense", true, None);
    let mode_quiet = MenuItem::new("Mode: Quiet", true, None);
    let mode_default = MenuItem::new("Mode: Default", true, None);
    let mode_extreme = MenuItem::new("Mode: Extreme", true, None);
    let mode_turbo = MenuItem::new("Mode: Turbo", true, None);
    let quit = MenuItem::new("Quit", true, None);

    menu.append(&show_window)?;
    menu.append(&PredefinedMenuItem::separator())?;
    menu.append(&mode_quiet)?;
    menu.append(&mode_default)?;
    menu.append(&mode_extreme)?;
    menu.append(&mode_turbo)?;
    menu.append(&PredefinedMenuItem::separator())?;
    menu.append(&quit)?;

    let icon = make_predator_icon()?;
    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("PredatorSense RS (PHN16-71)")
        .with_icon(icon)
        .build()?;

    let id_strings = TrayIdStrings {
        show_window: show_window.id().0.clone(),
        mode_quiet: mode_quiet.id().0.clone(),
        mode_default: mode_default.id().0.clone(),
        mode_extreme: mode_extreme.id().0.clone(),
        mode_turbo: mode_turbo.id().0.clone(),
        quit: quit.id().0.clone(),
    };

    Ok(TrayState {
        _tray: tray,
        id_strings,
    })
}
