//! Planwright desktop app.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> eframe::Result {
    env_logger::init();
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title(pw_ui::PRODUCT_NAME)
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([900.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native(
        pw_ui::PRODUCT_NAME,
        options,
        Box::new(|cc| Ok(Box::new(pw_ui::PlanwrightApp::new(cc)))),
    )
}
