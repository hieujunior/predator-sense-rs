//! Phase 1/2 lightweight native `egui`/`eframe` + `tray-icon` UI for Predator PHN16-71.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod daemon;
mod hotkey;
mod osd;
mod tray;

use app::PredatorApp;

fn log_diagnostic(msg: &str) {
    let dir = std::env::var("APPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir())
        .join("PredatorSenseRS");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("predator-ui.log");
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        use std::io::Write;
        let _ = writeln!(f, "{msg}");
    }
}

fn main() -> eframe::Result<()> {
    std::panic::set_hook(Box::new(|info| {
        log_diagnostic(&format!("PANIC: {info}"));
    }));

    tracing_subscriber::fmt()
        .with_env_filter("predator_ui=info,predator_service=info")
        .init();

    let start_daemon = std::env::args().any(|a| a == "--minimized" || a == "--daemon");
    if start_daemon {
        daemon::run_daemon();
        return Ok(());
    }

    let Some(_window_mutex) = daemon::acquire_window_mutex() else {
        hotkey::bring_main_window_to_front();
        return Ok(());
    };

    daemon::ensure_daemon_running();

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([920.0, 620.0])
            .with_min_inner_size([720.0, 480.0])
            .with_visible(true)
            .with_title("PredatorSense RS (PHN16-71)"),
        ..Default::default()
    };

    let res = eframe::run_native(
        "PredatorSense RS",
        options,
        Box::new(move |cc| {
            Ok(Box::new(PredatorApp::new_with_ctx(
                Some(cc.egui_ctx.clone()),
                false,
            )))
        }),
    );
    if let Err(ref err) = res {
        log_diagnostic(&format!("eframe error: {err}"));
    }
    res
}
