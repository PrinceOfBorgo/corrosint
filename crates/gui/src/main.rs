use app::CorrosintApp;

mod app;
mod example;
mod graph;
mod style;
mod viewer;

fn main() -> eframe::Result<()> {
    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1200.0, 800.0])
            .with_min_inner_size([400.0, 300.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Corrosint",
        native_options,
        Box::new(|cx| Ok(Box::new(CorrosintApp::new(cx)))),
    )
}
