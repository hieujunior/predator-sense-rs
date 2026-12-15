//! Phase 1/2 lightweight native `egui`/`eframe` + `tray-icon` UI for Predator PHN16-71.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod hotkey;
mod osd;
mod tray;

use app::PredatorApp;

fn main() -> eframe::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter("predator_ui=info,predator_service=info")
        .init();

    let start_minimized = std::env::args().any(|a| a == "--minimized");

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([920.0, 620.0])
            .with_min_inner_size([720.0, 480.0])
            .with_visible(true)
            .with_title("PredatorSense RS (PHN16-71)"),
        ..Default::default()
    };

    eframe::run_native(
        "PredatorSense RS",
        options,
        Box::new(move |cc| {
            Ok(Box::new(PredatorApp::new_with_ctx(
                Some(cc.egui_ctx.clone()),
                start_minimized,
            )))
        }),
    )
}
