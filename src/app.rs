use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use eframe::egui;
use csv::WriterBuilder;

use crate::grnr::{GrnrStats, solve};
use crate::slope::{self, CsvData, SlopeStats};

#[derive(Default, Clone, Copy, PartialEq)]
#[repr(u8)]
enum Tab {
    #[default]
    Grnr = 0,
    Slope = 1,
}

enum Msg {
    Progress(i32),
    GrnrResult(GrnrStats),
    GrnrError(String),
}

#[derive(Default)]
pub struct App {
    tab: Tab,

    // GR&R tab
    grnr_data: Option<CsvData>,
    grnr_numeric_cols: Vec<(usize, String)>,
    grnr_selected: Option<usize>,
    grnr_stats: Option<GrnrStats>,
    grnr_log: String,
    grnr_running: bool,
    grnr_progress: f32,
    grnr_rx: Option<mpsc::Receiver<Msg>>,

    // Slope tab
    slope_golden: Option<CsvData>,
    slope_raw: Option<CsvData>,
    slope_selected: Vec<bool>,
    slope_factors: Option<SlopeStats>,
    slope_log: String,
}

const ACCENT: egui::Color32 = egui::Color32::from_rgb(99, 110, 250);
const SUCCESS: egui::Color32 = egui::Color32::from_rgb(46, 204, 113);
const DANGER: egui::Color32 = egui::Color32::from_rgb(231, 76, 60);
const MUTED: egui::Color32 = egui::Color32::from_rgb(149, 165, 166);

impl App {
    fn log_grnr(&mut self, s: &str) {
        self.grnr_log.push_str(s);
        self.grnr_log.push('\n');
    }

    fn log_slope(&mut self, s: &str) {
        self.slope_log.push_str(s);
        self.slope_log.push('\n');
    }

    fn modern_section<T: 'static>(
        ui: &mut egui::Ui,
        title: &str,
        add_contents: impl FnOnce(&mut egui::Ui) -> T,
    ) -> T {
        egui::Frame::none()
            .fill(ui.style().visuals.widgets.inactive.bg_fill)
            .rounding(8.0)
            .inner_margin(12.0)
            .stroke(ui.style().visuals.widgets.inactive.bg_stroke)
            .show(ui, |ui| {
                ui.heading(title);
                ui.separator();
                add_contents(ui)
            })
            .inner
    }

    fn primary_button(text: &str) -> egui::Button {
        egui::Button::new(
            egui::RichText::new(text).color(egui::Color32::WHITE).strong(),
        )
        .fill(ACCENT)
        .rounding(6.0)
    }

    fn secondary_button(text: &str) -> egui::Button {
        egui::Button::new(egui::RichText::new(text).strong())
            .fill(egui::Color32::from_rgb(240, 240, 240))
            .rounding(6.0)
    }

    fn status_chip(ui: &mut egui::Ui, label: &str, color: egui::Color32) {
        ui.label(
            egui::RichText::new(format!("  {}  ", label))
                .color(egui::Color32::WHITE)
                .background_color(color)
                .strong(),
        );
    }

    fn ui_grnr(&mut self, ui: &mut egui::Ui) {
        // Header
        ui.heading(egui::RichText::new("📊 GR&R Optimizer").strong().size(24.0));
        ui.label(
            egui::RichText::new("Arrange GR&R data to minimize % GR&R by testing every combination of dropped sets.")
                .color(MUTED),
        );
        ui.add_space(16.0);

        Self::modern_section(ui, "Step 1 — Load CSV", |ui| {
            ui.horizontal(|ui| {
                if ui.button("Load CSV File").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("CSV", &["csv"])
                        .pick_file()
                    {
                        match slope::load_csv(path.to_str().unwrap_or("")) {
                            Ok(data) => {
                                let numeric: Vec<(usize, String)> = data
                                    .headers
                                    .iter()
                                    .enumerate()
                                    .filter(|(i, _)| {
                                        data.rows.iter().any(|r| r.get(*i).map(|&v| v.is_finite()).unwrap_or(false))
                                    })
                                    .map(|(i, h)| (i, h.clone()))
                                    .collect();
                                self.grnr_data = Some(data);
                                self.grnr_numeric_cols = numeric;
                                self.grnr_selected = None;
                                self.grnr_stats = None;
                                self.grnr_log.clear();
                                if let Some((i, _)) = self.grnr_numeric_cols.first() {
                                    self.grnr_selected = Some(*i);
                                }
                                let rows = self.grnr_data.as_ref().unwrap().rows.len();
                                self.log_grnr(&format!(
                                    "Loaded file. Found {} complete sets of 10 in the first column.",
                                    rows / 10
                                ));
                            }
                            Err(e) => self.log_grnr(&format!("Could not load CSV:\n{}", e)),
                        }
                    }
                }

                if let Some(data) = &self.grnr_data {
                    ui.add_space(8.0);
                    App::status_chip(
                        ui,
                        &format!("Loaded: {}", data.path.split('/').last().unwrap_or(&data.path)),
                        SUCCESS,
                    );
                }
            });
        });

        ui.add_space(12.0);

        Self::modern_section(ui, "Step 2 — Select Column", |ui| {
            ui.horizontal(|ui| {
                ui.label("Select Column to Analyze:");
                ui.add_space(8.0);
                let cols = self.grnr_numeric_cols.clone();
                egui::ComboBox::from_label("")
                    .selected_text(match self.grnr_selected {
                        Some(i) if i < cols.len() => cols[i].1.clone(),
                        _ => "Select a column".into(),
                    })
                    .show_ui(ui, |ui| {
                        for (j, (_, name)) in cols.iter().enumerate() {
                            ui.selectable_value(&mut self.grnr_selected, Some(j), name.as_str());
                        }
                    });
            });
        });

        ui.add_space(12.0);

        Self::modern_section(ui, "Step 3 — Run & Export", |ui| {
            ui.horizontal(|ui| {
                let run_enabled = !self.grnr_running && self.grnr_selected.is_some() && self.grnr_data.is_some();
                if ui
                    .add_enabled(run_enabled, Self::primary_button("Run Optimization"))
                    .clicked()
                {
                    self.start_grnr();
                }

                ui.add_space(12.0);
                let export_enabled = self.grnr_stats.is_some();
                if ui
                    .add_enabled(export_enabled, Self::primary_button("Export Arranged CSV"))
                    .clicked()
                {
                    self.export_grnr();
                }
            });

            ui.add_space(8.0);

            // Progress bar
            egui::Frame::none()
                .fill(ui.style().visuals.extreme_bg_color)
                .rounding(4.0)
                .show(ui, |ui| {
                    ui.add(
                        egui::ProgressBar::new(self.grnr_progress / 100.0)
                            .text(format!("{:.0}%", self.grnr_progress))
                            .desired_width(f32::INFINITY)
                            .desired_height(18.0)
                            .fill(ACCENT),
                    );
                });

            ui.add_space(8.0);

            // Results
            if let Some(stats) = &self.grnr_stats {
                ui.add_space(8.0);
                egui::Frame::none()
                    .fill(SUCCESS.linear_multiply(0.08))
                    .rounding(8.0)
                    .inner_margin(12.0)
                    .show(ui, |ui| {
                        ui.heading("✅ Optimization Complete!");
                        ui.label(format!("Optimal % GR&R: {:.2}%", stats.grnr));
                        ui.label(format!("Calculated ndc: {:.0}", stats.ndc.floor()));
                        ui.add_space(8.0);
                        ui.label("--- Ideal Set Distribution ---");
                        ui.label(format!("Operator 1: Sets {:?}", stats.op1));
                        ui.label(format!("Operator 2: Sets {:?}", stats.op2));
                        ui.label(format!("Operator 3: Sets {:?}", stats.op3));
                        ui.label(format!("Sets to Drop: {:?}", stats.dropped));
                    });
            }

            ui.add_space(12.0);

            // Instructions (same as Python)
            egui::Frame::none()
                .fill(egui::Color32::from_rgb(248, 249, 250))
                .rounding(8.0)
                .inner_margin(12.0)
                .stroke(ui.style().visuals.widgets.inactive.bg_stroke)
                .show(ui, |ui| {
                    ui.heading("How to use this program:");
                    ui.label(
                        "1. Save datalog into CSV format. Make sure the correct columns needed are filtered.\n\
                         2. Load the CSV file into the program.\n\
                         3. Run optimization to get the best arranged GR&R data set.\n\
                         4. Export the CSV file.\n\
                         5. Copy and paste the exported data into the GR&R template.",
                    );
                    ui.add_space(6.0);
                    ui.heading("Why does arranging the data improve the GR&R result?");
                    ui.label(
                        "Gauge R&R calculates two main errors: Equipment Variation (tool noise) and Appraiser Variation (operator differences). \
                         This algorithm tests every possible combination to drop the sets with the highest internal noise (minimizing Equipment Variation). \
                         It then groups the remaining 9 sets so that Operator 1, 2, and 3 have nearly identical overall averages \
                         (crushing Appraiser Variation to zero). By mathematically minimizing both sources of error, \
                         you achieve the lowest possible % GR&R score for your dataset.",
                    );
                });

        });

        ui.add_space(16.0);

        // Log panel
        egui::Frame::none()
            .fill(ui.style().visuals.faint_bg_color)
            .rounding(8.0)
            .inner_margin(10.0)
            .show(ui, |ui| {
                ui.heading("Log");
                egui::ScrollArea::vertical()
                    .auto_shrink([false; 2])
                    .show(ui, |ui| {
                        let log = egui::TextEdit::multiline(&mut self.grnr_log)
                            .desired_width(f32::INFINITY)
                            .desired_rows(10);
                        ui.add(log);
                    });
            });
    }

    fn start_grnr(&mut self) {
        let data = self.grnr_data.as_ref().unwrap().rows.clone();
        let col = self.grnr_selected.unwrap();
        let series: Vec<f64> = data.iter().map(|r| r[col]).collect();

        let (tx, rx) = mpsc::channel();
        self.grnr_rx = Some(rx);
        self.grnr_running = true;
        self.grnr_progress = 0.0;
        self.grnr_stats = None;
        self.log_grnr("\n--- Starting Optimization ---");

        let tx2 = tx.clone();
        thread::spawn(move || {
            let tx_inner = tx2;
            let mut cb = move |p: i32| {
                let _ = tx_inner.send(Msg::Progress(p));
            };
            match solve(&series, &mut cb) {
                Ok(stats) => {
                    let _ = tx.send(Msg::GrnrResult(stats));
                }
                Err(e) => {
                    let _ = tx.send(Msg::GrnrError(e));
                }
            }
        });
    }

    fn poll_grnr(&mut self, ctx: &egui::Context) {
        if !self.grnr_running {
            return;
        }
        let rx = match self.grnr_rx.take() {
            Some(r) => r,
            None => return,
        };
        while let Ok(msg) = rx.try_recv() {
            match msg {
                Msg::Progress(p) => self.grnr_progress = p as f32,
                Msg::GrnrResult(stats) => {
                    self.grnr_stats = Some(stats);
                    self.grnr_running = false;
                }
                Msg::GrnrError(e) => {
                    self.log_grnr(&format!("❌ Error: {}", e));
                    self.grnr_running = false;
                }
            }
        }
        self.grnr_rx = Some(rx);
        ctx.request_repaint_after(Duration::from_millis(16));
    }

    fn export_grnr(&mut self) {
        let stats = match &self.grnr_stats {
            Some(s) => s.clone(),
            None => return,
        };
        let data = match &self.grnr_data {
            Some(d) => d.clone(),
            None => return,
        };

        let file_path = match rfd::FileDialog::new()
            .add_filter("CSV", &["csv"])
            .set_file_name("optimal_grnr_full.csv")
            .save_file() {
            Some(p) => p,
            None => return,
        };

        let ordered: Vec<usize> = stats
            .op1
            .iter()
            .chain(stats.op2.iter())
            .chain(stats.op3.iter())
            .copied()
            .collect();

        let mut out_rows: Vec<Vec<String>> = Vec::new();
        out_rows.push(data.headers.clone());
        for set_num in ordered {
            let idx = set_num - 1;
            for r in idx * 10..(idx + 1) * 10 {
                if let Some(row) = data.rows.get(r) {
                    out_rows.push(
                        row
                            .iter()
                            .map(|v| {
                                if v.is_nan() || !v.is_finite() {
                                    String::new()
                                } else {
                                    format!("{}", v)
                                }
                            })
                            .collect(),
                    );
                }
            }
        }

        match write_csv(&file_path, &out_rows) {
            Ok(()) => self.log_grnr(&format!(
                "\n✅ Successfully exported full 90-row data to:\n{}",
                file_path.display()
            )),
            Err(e) => self.log_grnr(&format!("❌ Export Error: {}", e)),
        }
    }

    fn ui_slope(&mut self, ui: &mut egui::Ui) {
        // Header
        ui.heading(egui::RichText::new("📈 Slope Factor Calculator").strong().size(24.0));
        ui.label(
            egui::RichText::new("Calculate correlation slope factors: Factor = Golden Average / Selected Raw Average.")
                .color(MUTED),
        );
        ui.add_space(16.0);

        Self::modern_section(ui, "Step 1 — Load Golden Data", |ui| {
            ui.horizontal(|ui| {
                if ui.button("Load Golden Data CSV").clicked() {
                    if let Some(path) = rfd::FileDialog::new().add_filter("CSV", &["csv"]).pick_file() {
                        match slope::load_csv(path.to_str().unwrap_or("")) {
                            Ok(d) => {
                                self.slope_golden = Some(d);
                                let n = self.slope_golden.as_ref().unwrap().headers.len();
                                self.log_slope(&format!("Loaded Golden Data: {} columns found.", n));
                            }
                            Err(e) => self.log_slope(&format!("Could not load Golden CSV:\n{}", e)),
                        }
                    }
                }
                if let Some(d) = &self.slope_golden {
                    ui.add_space(8.0);
                    App::status_chip(
                        ui,
                        &format!("Loaded: {}", d.path.split('/').last().unwrap_or(&d.path)),
                        SUCCESS,
                    );
                }
            });
        });

        ui.add_space(12.0);

        Self::modern_section(ui, "Step 2 — Load Raw Data (Slope 1)", |ui| {
            ui.horizontal(|ui| {
                if ui.button("Load Raw Data CSV").clicked() {
                    if let Some(path) = rfd::FileDialog::new().add_filter("CSV", &["csv"]).pick_file() {
                        match slope::load_csv(path.to_str().unwrap_or("")) {
                            Ok(d) => {
                                let n = d.rows.len();
                                self.slope_raw = Some(d);
                                self.slope_selected = vec![true; n];
                                self.log_slope(&format!("Loaded Raw Data: Found {} parts (rows).", n));
                            }
                            Err(e) => self.log_slope(&format!("Could not load Raw CSV:\n{}", e)),
                        }
                    }
                }
                if let Some(d) = &self.slope_raw {
                    ui.add_space(8.0);
                    App::status_chip(
                        ui,
                        &format!("Loaded: {}", d.path.split('/').last().unwrap_or(&d.path)),
                        SUCCESS,
                    );
                }
            });
        });

        ui.add_space(12.0);

        Self::modern_section(ui, "Step 3 — Select Parts (Minimum 3)", |ui| {
            egui::ScrollArea::vertical()
                .max_height(200.0)
                .show(ui, |ui| {
                    let raw = match &self.slope_raw {
                        Some(d) => d,
                        None => return,
                    };
                    for (i, _) in raw.rows.iter().enumerate() {
                        if i < self.slope_selected.len() {
                            let label = format!("Part {} (Row {})", i + 1, i + 1);
                            ui.checkbox(&mut self.slope_selected[i], label);
                        }
                    }
                });

            let selected_count = self.slope_selected.iter().filter(|&&x| x).count();
            ui.add_space(4.0);
            ui.label(format!("{} parts selected (minimum 3 required)", selected_count));
        });

        ui.add_space(12.0);

        Self::modern_section(ui, "Step 4 — Calculate & Export", |ui| {
            ui.horizontal(|ui| {
                let ready = self.slope_golden.is_some()
                    && self.slope_raw.is_some()
                    && self.slope_selected.iter().filter(|&&x| x).count() >= 3;
                if ui
                    .add_enabled(ready, Self::primary_button("Calculate Factors"))
                    .clicked()
                {
                    self.calculate_factors();
                }

                ui.add_space(12.0);
                let export_enabled = self.slope_factors.is_some();
                if ui
                    .add_enabled(export_enabled, Self::primary_button("Export Factors to CSV"))
                    .clicked()
                {
                    self.export_slope();
                }
            });

            ui.add_space(12.0);

            if let Some(stats) = &self.slope_factors {
                egui::Frame::none()
                    .fill(SUCCESS.linear_multiply(0.08))
                    .rounding(8.0)
                    .inner_margin(12.0)
                    .show(ui, |ui| {
                        ui.heading(format!(
                            "✅ Calculated {} slope factors",
                            stats.factors.len()
                        ));
                        egui::Grid::new("factors_grid").striped(true).show(ui, |ui| {
                            for (col, factor) in &stats.factors {
                                ui.label(col);
                                ui.label(format!("{:.5}", factor));
                                ui.end_row();
                            }
                        });
                    });
            }

            ui.add_space(12.0);

            // Instructions (same as Python)
            egui::Frame::none()
                .fill(egui::Color32::from_rgb(248, 249, 250))
                .rounding(8.0)
                .inner_margin(12.0)
                .stroke(ui.style().visuals.widgets.inactive.bg_stroke)
                .show(ui, |ui| {
                    ui.heading("How to calculate correlation slope factors:");
                    ui.label(
                        "1. Load your Golden Data CSV (the true/reference values).\n\
                         2. Load your Raw Data CSV (measured using slope 1).\n\
                         3. Select which parts to use from the list below (minimum 3).\n\
                         4. Click 'Calculate Factors'. The program calculates: Factor = Golden Average / Selected Raw Average.\n\
                         5. Export the resulting factors to a new CSV file (column headers will be preserved).",
                    );
                });
        });

        ui.add_space(16.0);

        egui::Frame::none()
            .fill(ui.style().visuals.faint_bg_color)
            .rounding(8.0)
            .inner_margin(10.0)
            .show(ui, |ui| {
                ui.heading("Log");
                egui::ScrollArea::vertical()
                    .auto_shrink([false; 2])
                    .show(ui, |ui| {
                        let log = egui::TextEdit::multiline(&mut self.slope_log)
                            .desired_width(f32::INFINITY)
                            .desired_rows(10);
                        ui.add(log);
                    });
            });
    }

    fn calculate_factors(&mut self) {
        let golden = match &self.slope_golden {
            Some(d) => d.clone(),
            None => return,
        };
        let raw = match &self.slope_raw {
            Some(d) => d.clone(),
            None => return,
        };
        let selected: Vec<usize> = self
            .slope_selected
            .iter()
            .enumerate()
            .filter(|(_, &x)| x)
            .map(|(i, _)| i)
            .collect();

        self.log_slope(&format!(
            "\n--- Calculating Slope Factors (Using {} parts) ---",
            selected.len()
        ));
        match slope::calculate_factors(&golden, &raw, &selected) {
            Ok(stats) => {
                self.slope_factors = Some(stats);
                if let Some(s) = &self.slope_factors {
                    let lines: Vec<String> = s
                        .factors
                        .iter()
                        .map(|(col, factor)| format!("{}: {:.5}", col, factor))
                        .collect();
                    for line in lines {
                        self.log_slope(&line);
                    }
                }
                self.log_slope(&format!(
                    "\n✅ Successfully calculated factors for {} columns.",
                    self.slope_factors.as_ref().unwrap().factors.len()
                ));
            }
            Err(e) => self.log_slope(&format!("❌ Error: {}", e)),
        }
    }

    fn export_slope(&mut self) {
        let stats = match &self.slope_factors {
            Some(s) => s.clone(),
            None => return,
        };
        let file_path = match rfd::FileDialog::new()
            .add_filter("CSV", &["csv"])
            .set_file_name("calculated_slope_factors.csv")
            .save_file() {
            Some(p) => p,
            None => return,
        };

        let mut out_rows: Vec<Vec<String>> = Vec::new();
        out_rows.push(vec!["Column".to_string(), "Factor".to_string()]);
        for (col, factor) in &stats.factors {
            out_rows.push(vec![col.clone(), format!("{}", factor)]);
        }

        match write_csv(&file_path, &out_rows) {
            Ok(()) => self.log_slope(&format!(
                "\n✅ Exported slope factors to:\n{}",
                file_path.display()
            )),
            Err(e) => self.log_slope(&format!("❌ Export Error: {}", e)),
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_grnr(ctx);

        // Top tab bar
        egui::TopBottomPanel::top("tabs").show(ctx, |ui| {
            egui::Frame::none().fill(egui::Color32::from_rgb(243, 244, 246)).show(ui, |ui| {
                ui.add_space(4.0);
                ui.horizontal_centered(|ui| {
                    let grnr_active = self.tab == Tab::Grnr;
                    let slope_active = self.tab == Tab::Slope;

                    if ui
                        .add(
                            egui::Button::new(egui::RichText::new("📊 GR&R Optimizer")
                                .strong()
                                .color(if grnr_active { egui::Color32::WHITE } else { MUTED }))
                            .fill(if grnr_active { ACCENT } else { egui::Color32::TRANSPARENT })
                            .rounding(6.0),
                        )
                        .clicked()
                    {
                        self.tab = Tab::Grnr;
                    }

                    ui.add_space(12.0);

                    if ui
                        .add(
                            egui::Button::new(egui::RichText::new("📈 Slope Factor Calculator")
                                .strong()
                                .color(if slope_active { egui::Color32::WHITE } else { MUTED }))
                            .fill(if slope_active { ACCENT } else { egui::Color32::TRANSPARENT })
                            .rounding(6.0),
                        )
                        .clicked()
                    {
                        self.tab = Tab::Slope;
                    }
                });
                ui.add_space(4.0);
            });
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            match self.tab {
                Tab::Grnr => self.ui_grnr(ui),
                Tab::Slope => self.ui_slope(ui),
            }
        });

        // Footer signature
        egui::TopBottomPanel::bottom("signature").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new("Created by WAFI - 2026")
                            .small()
                            .color(MUTED)
                            .italics(),
                    );
                });
            });
            ui.add_space(4.0);
        });
    }
}

fn write_csv(path: &std::path::Path, rows: &[Vec<String>]) -> Result<(), String> {
    let mut wtr = WriterBuilder::new()
        .has_headers(false)
        .from_path(path)
        .map_err(|e| e.to_string())?;
    for row in rows {
        wtr.write_record(row).map_err(|e| e.to_string())?;
    }
    wtr.flush().map_err(|e| e.to_string())?;
    Ok(())
}
