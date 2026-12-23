use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use eframe::egui;
use csv::WriterBuilder;

use crate::grnr::{GrnrStats, solve};
use crate::slope::{self, CsvData, SlopeStats};

#[derive(Default, Clone, Copy, PartialEq)]
enum Tab {
    #[default]
    Grnr,
    Slope,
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

impl App {
    fn log_grnr(&mut self, s: &str) {
        self.grnr_log.push_str(s);
        self.grnr_log.push('\n');
    }

    fn log_slope(&mut self, s: &str) {
        self.slope_log.push_str(s);
        self.slope_log.push('\n');
    }

    fn ui_grnr(&mut self, ui: &mut egui::Ui) {
        ui.label("Arrange GR&R data to minimize % GR&R by testing every combination of dropped sets.");
        ui.separator();

        if ui.button("Load CSV File").clicked() {
            if let Some(path) = rfd::FileDialog::new().add_filter("CSV", &["csv"]).pick_file() {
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
            ui.label(format!("File: {}", data.path.split('/').last().unwrap_or(&data.path)));
        }

        ui.horizontal(|ui| {
            ui.label("Select Column to Analyze:");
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

        ui.horizontal(|ui| {
            let run_enabled = !self.grnr_running && self.grnr_selected.is_some() && self.grnr_data.is_some();
            if ui.add_enabled(run_enabled, egui::Button::new("Run Optimization")).clicked() {
                self.start_grnr();
            }
            if ui
                .add_enabled(self.grnr_stats.is_some(), egui::Button::new("Export Arranged CSV"))
                .clicked()
            {
                self.export_grnr();
            }
        });

        ui.add(
            egui::ProgressBar::new(self.grnr_progress / 100.0).text(format!("{:.0}%", self.grnr_progress)),
        );

        egui::ScrollArea::vertical()
            .auto_shrink([false; 2])
            .show(ui, |ui| {
                let log = egui::TextEdit::multiline(&mut self.grnr_log)
                    .desired_width(f32::INFINITY)
                    .desired_rows(12);
                ui.add(log);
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
        let mut rx = match self.grnr_rx.take() {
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

    fn display_grnr_stats(&self, ui: &mut egui::Ui) {
        let stats = match &self.grnr_stats {
            Some(s) => s,
            None => return,
        };
        ui.separator();
        ui.label("✅ Optimization Complete!");
        ui.label(format!("Optimal % GR&R: {:.2}%", stats.grnr));
        ui.label(format!("Calculated ndc: {:.0}", stats.ndc.floor()));
        ui.label("--- Ideal Set Distribution ---");
        ui.label(format!("Operator 1: Sets {:?}", stats.op1));
        ui.label(format!("Operator 2: Sets {:?}", stats.op2));
        ui.label(format!("Operator 3: Sets {:?}", stats.op3));
        ui.label(format!("Sets to Drop: {:?}", stats.dropped));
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
        ui.label("Calculate correlation slope factors: Factor = Golden Average / Selected Raw Average.");
        ui.separator();

        ui.horizontal(|ui| {
            if ui.button("1. Load Golden Data CSV").clicked() {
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
        });
        if let Some(d) = &self.slope_golden {
            ui.label(format!("Golden: {}", d.path.split('/').last().unwrap_or(&d.path)));
        }

        ui.horizontal(|ui| {
            if ui.button("2. Load Raw Data CSV (Slope 1)").clicked() {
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
        });
        if let Some(d) = &self.slope_raw {
            ui.label(format!("Raw: {}", d.path.split('/').last().unwrap_or(&d.path)));
        }

        ui.separator();
        ui.label("3. Select Raw Parts to Average (Minimum 3)");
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

        ui.horizontal(|ui| {
            let selected_count = self.slope_selected.iter().filter(|&&x| x).count();
            let ready = self.slope_golden.is_some()
                && self.slope_raw.is_some()
                && selected_count >= 3;
            if ui.add_enabled(ready, egui::Button::new("Calculate Factors")).clicked() {
                self.calculate_factors();
            }
            if ui
                .add_enabled(self.slope_factors.is_some(), egui::Button::new("Export Factors to CSV"))
                .clicked()
            {
                self.export_slope();
            }
        });

        egui::ScrollArea::vertical()
            .auto_shrink([false; 2])
            .show(ui, |ui| {
                let log = egui::TextEdit::multiline(&mut self.slope_log)
                    .desired_width(f32::INFINITY)
                    .desired_rows(12);
                ui.add(log);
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

        egui::TopBottomPanel::top("menu").show(ctx, |ui| {
            ui.horizontal(|ui| {
                if ui.selectable_label(self.tab == Tab::Grnr, "📊 GR&R Optimizer").clicked() {
                    self.tab = Tab::Grnr;
                }
                if ui.selectable_label(self.tab == Tab::Slope, "📈 Slope Factor Calculator").clicked() {
                    self.tab = Tab::Slope;
                }
            });
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            match self.tab {
                Tab::Grnr => self.ui_grnr(ui),
                Tab::Slope => self.ui_slope(ui),
            }
            match self.tab {
                Tab::Grnr => self.display_grnr_stats(ui),
                Tab::Slope => {}
            }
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
