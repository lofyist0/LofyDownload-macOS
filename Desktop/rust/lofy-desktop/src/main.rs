#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod effects;
mod runtime;
mod themes;
mod ui;

use std::sync::Arc;

use eframe::egui;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let pipe = lofy_bridge_core::Order::pipe()?;
    let Some(_single_instance) = runtime::SingleInstance::acquire(&pipe) else {
        return Ok(());
    };

    let args: Vec<String> = std::env::args().skip(1).collect();

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("LofyDownloader")
        .with_inner_size([760.0, 656.0])
        .with_min_inner_size([710.0, 550.0]);
    if let Some(icon) = themes::load_window_icon() {
        viewport = viewport.with_icon(Arc::new(icon));
    }

    let native_options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "LofyDownloader",
        native_options,
        Box::new(move |cc| Ok(Box::new(ui::LofyApp::new(cc, args)))),
    )?;

    Ok(())
}
