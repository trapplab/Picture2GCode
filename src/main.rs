#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui::ViewportBuilder;
use picture2gcode::app::App;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title(concat!("Picture2GCode v", env!("CARGO_PKG_VERSION")))
            .with_inner_size([900.0, 640.0])
            .with_min_inner_size([740.0, 560.0]),
        ..Default::default()
    };
    let result = eframe::run_native(
        "picture2gcode",
        options,
        Box::new(|cc| Ok(Box::new(App::new(&cc.egui_ctx)))),
    );
    // The Windows release build has no console, so a failed start would go unnoticed.
    if let Err(error) = &result {
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("Picture2GCode")
            .set_description(format!("The window could not be opened: {error}"))
            .show();
    }
    result
}
