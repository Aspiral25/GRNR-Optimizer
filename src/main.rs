#![windows_subsystem = "windows"]

mod app;
mod grnr;
mod slope;

fn main() -> eframe::Result {
    eframe::run_native(
        "Measurement Engineering Toolkit",
        eframe::NativeOptions::default(),
        Box::new(|_cc| Ok(Box::<app::App>::default())),
    )
}
