//! Modular Organizer Studio — parametryczny generator modułowych organizerów
//! pod druk FDM 3D, w stylu „Industrial Dark Mode”.

mod app;
mod checks;
mod db;
mod geometry;
mod params;
mod render;
mod stl;
mod theme;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Modular Organizer Studio")
            .with_app_id("modular-organizer-studio")
            .with_inner_size([1500.0, 920.0])
            .with_min_inner_size([1150.0, 700.0]),
        renderer: eframe::Renderer::Glow,
        depth_buffer: 24,
        multisampling: 4,
        ..Default::default()
    };
    eframe::run_native(
        "Modular Organizer Studio",
        options,
        Box::new(|cc| Ok(Box::new(app::StudioApp::new(cc)))),
    )
}
