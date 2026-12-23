import sys
import os
import itertools
import numpy as np
import pandas as pd
from PyQt6.QtWidgets import (QApplication, QMainWindow, QWidget, QVBoxLayout, 
                             QHBoxLayout, QPushButton, QFileDialog, QComboBox, 
                             QLabel, QTextEdit, QMessageBox, QProgressBar, QTabWidget,
                             QListWidget, QListWidgetItem, QGroupBox)
from PyQt6.QtCore import QThread, pyqtSignal, Qt

# =====================================================================
# GAUGE R&R OPTIMIZER LOGIC (TAB 1)
# =====================================================================
K1 = 0.5908
K2 = 0.5230
K3 = 0.315

class GRNRSolver(QThread):
    progress = pyqtSignal(int)
    result = pyqtSignal(dict)
    error = pyqtSignal(str)

    def __init__(self, data_series):
        super().__init__()
        self.data_series = data_series

    def run(self):
        try:
            raw_data = self.data_series.dropna().values
            total_sets = len(raw_data) // 10
            
            if total_sets < 9:
                self.error.emit(f"Only found {total_sets} complete sets (needs at least 90 rows).")
                return

            sets_dict = {}
            for i in range(total_sets):
                sets_dict[i] = raw_data[i*10 : (i+1)*10]

            best_grnr = float('inf')
            best_stats = {}

            all_combos = list(itertools.combinations(range(total_sets), 9))
            total_iterations = len(all_combos)

            for idx, combo in enumerate(all_combos):
                if idx % 1000 == 0:
                    self.progress.emit(int((idx / total_iterations) * 100))

                sorted_combo = sorted(combo, key=lambda k: np.mean(sets_dict[k]))
                
                op1_keys = [sorted_combo[0], sorted_combo[5], sorted_combo[6]]
                op2_keys = [sorted_combo[1], sorted_combo[4], sorted_combo[7]]
                op3_keys = [sorted_combo[2], sorted_combo[3], sorted_combo[8]]

                op1_trials = [sets_dict[k] for k in op1_keys]
                op2_trials = [sets_dict[k] for k in op2_keys]
                op3_trials = [sets_dict[k] for k in op3_keys]

                op1_ranges = [max([op1_trials[t][p] for t in range(3)]) - min([op1_trials[t][p] for t in range(3)]) for p in range(10)]
                op2_ranges = [max([op2_trials[t][p] for t in range(3)]) - min([op2_trials[t][p] for t in range(3)]) for p in range(10)]
                op3_ranges = [max([op3_trials[t][p] for t in range(3)]) - min([op3_trials[t][p] for t in range(3)]) for p in range(10)]

                R_bar = (np.mean(op1_ranges) + np.mean(op2_ranges) + np.mean(op3_ranges)) / 3
                EV = K1 * R_bar

                op1_mean = np.mean(op1_trials)
                op2_mean = np.mean(op2_trials)
                op3_mean = np.mean(op3_trials)
                X_diff = max(op1_mean, op2_mean, op3_mean) - min(op1_mean, op2_mean, op3_mean)

                AV_sq = (K2 * X_diff)**2 - (EV**2 / 30)
                AV = np.sqrt(max(0, AV_sq))
                RR = np.sqrt(EV**2 + AV**2)

                part_averages = []
                all_selected_trials = op1_trials + op2_trials + op3_trials
                for p in range(10):
                    p_avg = np.mean([all_selected_trials[t][p] for t in range(9)])
                    part_averages.append(p_avg)
                
                Rp = max(part_averages) - min(part_averages)
                PV = Rp * K3
                TV = np.sqrt(RR**2 + PV**2)
                
                perc_RR = (RR / TV) * 100

                if perc_RR < best_grnr:
                    best_grnr = perc_RR
                    ndc = 1.41 * (PV / RR) if RR > 0 else 999
                    dropped = set(range(total_sets)) - set(combo)
                    
                    best_stats = {
                        "grnr": perc_RR,
                        "ndc": ndc,
                        "ev": EV,
                        "av": AV,
                        "pv": PV,
                        "tv": TV,
                        "op1": [k + 1 for k in op1_keys], 
                        "op2": [k + 1 for k in op2_keys],
                        "op3": [k + 1 for k in op3_keys],
                        "dropped": [k + 1 for k in dropped]
                    }

            self.progress.emit(100)
            self.result.emit(best_stats)
            
        except Exception as e:
            self.error.emit(str(e))


class GRNRTab(QWidget):
    def __init__(self):
        super().__init__()
        self.df = None
        self.current_stats = None
        self.selected_col = None
        self.loaded_file_path = ""
        
        layout = QVBoxLayout(self)

        instructions = (
            "<b>How to use this program:</b><br>"
            "1. Save datalog into CSV format. Make sure the correct columns needed are filtered.<br>"
            "2. Load the CSV file into the program.<br>"
            "3. Run optimization to get the best arranged GR&R data set.<br>"
            "4. Export the CSV file.<br>"
            "5. Copy and paste the exported data into the GR&R template.<br><br>"
            "<b>Why does arranging the data improve the GR&R result?</b><br>"
            "Gauge R&R calculates two main errors: <i>Equipment Variation</i> (tool noise) and "
            "<i>Appraiser Variation</i> (operator differences). This algorithm tests every possible combination "
            "to drop the sets with the highest internal noise (minimizing Equipment Variation). It then groups "
            "the remaining 9 sets so that Operator 1, 2, and 3 have nearly identical overall averages "
            "(crushing Appraiser Variation to zero). By mathematically minimizing both sources of error, "
            "you achieve the lowest possible % GR&R score for your dataset."
        )
        self.lbl_instructions = QLabel(instructions)
        self.lbl_instructions.setStyleSheet("background-color: #f8f9fa; padding: 12px; border: 1px solid #ced4da; border-radius: 4px;")
        self.lbl_instructions.setWordWrap(True)
        layout.addWidget(self.lbl_instructions)
        layout.addSpacing(10)

        file_layout = QHBoxLayout()
        self.btn_load = QPushButton("Load CSV File")
        self.btn_load.clicked.connect(self.load_csv)
        self.lbl_file = QLabel("No file selected.")
        file_layout.addWidget(self.btn_load)
        file_layout.addWidget(self.lbl_file)
        layout.addLayout(file_layout)

        col_layout = QHBoxLayout()
        col_layout.addWidget(QLabel("Select Column to Analyze:"))
        self.combo_cols = QComboBox()
        col_layout.addWidget(self.combo_cols)
        layout.addLayout(col_layout)

        btn_layout = QHBoxLayout()
        self.btn_run = QPushButton("Run Optimization")
        self.btn_run.setEnabled(False)
        self.btn_run.clicked.connect(self.run_optimization)
        
        self.btn_export = QPushButton("Export Arranged CSV")
        self.btn_export.setEnabled(False)
        self.btn_export.clicked.connect(self.export_csv)
        
        btn_layout.addWidget(self.btn_run)
        btn_layout.addWidget(self.btn_export)
        layout.addLayout(btn_layout)

        self.progress = QProgressBar()
        self.progress.setValue(0)
        layout.addWidget(self.progress)

        self.text_output = QTextEdit()
        self.text_output.setReadOnly(True)
        layout.addWidget(self.text_output)

    def load_csv(self):
        file_path, _ = QFileDialog.getOpenFileName(self, "Open CSV", "", "CSV Files (*.csv)")
        if file_path:
            try:
                self.df = pd.read_csv(file_path)
                self.loaded_file_path = file_path 
                self.lbl_file.setText(file_path.split("/")[-1])
                self.combo_cols.clear()
                
                numeric_cols = self.df.select_dtypes(include=[np.number]).columns
                self.combo_cols.addItems(numeric_cols)
                
                self.btn_run.setEnabled(True)
                self.btn_export.setEnabled(False)
                
                initial_col = numeric_cols[0] if len(numeric_cols) > 0 else ""
                valid_rows = len(self.df[initial_col].dropna()) if initial_col else 0
                self.text_output.append(f"Loaded file. Found {valid_rows // 10} complete sets of 10 in the first column.")
            except Exception as e:
                QMessageBox.critical(self, "Error", f"Could not load CSV:\n{e}")

    def run_optimization(self):
        self.selected_col = self.combo_cols.currentText()
        if not self.selected_col:
            return

        self.btn_run.setEnabled(False)
        self.btn_export.setEnabled(False)
        self.progress.setValue(0)
        self.text_output.append(f"\n--- Starting Optimization for '{self.selected_col}' ---")

        self.worker = GRNRSolver(self.df[self.selected_col])
        self.worker.progress.connect(self.progress.setValue)
        self.worker.result.connect(self.display_result)
        self.worker.error.connect(self.display_error)
        self.worker.start()

    def display_result(self, stats):
        self.current_stats = stats
        self.btn_run.setEnabled(True)
        self.btn_export.setEnabled(True)
        report = (
            f"✅ Optimization Complete!\n"
            f"-----------------------------------\n"
            f"Optimal % GR&R: {stats['grnr']:.2f}%\n"
            f"Calculated ndc: {np.floor(stats['ndc']):.0f}\n\n"
            f"--- Ideal Set Distribution ---\n"
            f"Operator 1: Sets {stats['op1']}\n"
            f"Operator 2: Sets {stats['op2']}\n"
            f"Operator 3: Sets {stats['op3']}\n"
            f"Sets to Drop: {stats['dropped']}\n"
        )
        self.text_output.append(report)

    def export_csv(self):
        if not self.current_stats or self.df is None:
            return

        default_dir = os.path.dirname(self.loaded_file_path) if self.loaded_file_path else ""
        base_name = "optimal_grnr_full"
        ext = ".csv"
        
        default_path = os.path.join(default_dir, f"{base_name}{ext}")
        counter = 2
        while os.path.exists(default_path):
            default_path = os.path.join(default_dir, f"{base_name} ({counter}){ext}")
            counter += 1

        file_path, _ = QFileDialog.getSaveFileName(self, "Save Arranged Data", default_path, "CSV Files (*.csv)")
        if not file_path:
            return

        try:
            ordered_sets = self.current_stats['op1'] + self.current_stats['op2'] + self.current_stats['op3']

            chunks = []
            for set_num in ordered_sets:
                idx = set_num - 1 
                chunk = self.df.iloc[idx*10 : (idx+1)*10].copy()
                chunks.append(chunk)

            export_df = pd.concat(chunks, ignore_index=True)
            export_df.to_csv(file_path, index=False)
            self.text_output.append(f"\n✅ Successfully exported full 90-row data to:\n{file_path}")

        except Exception as e:
            QMessageBox.critical(self, "Export Error", f"Failed to export CSV:\n{e}")

    def display_error(self, err_msg):
        self.btn_run.setEnabled(True)
        self.text_output.append(f"❌ Error: {err_msg}")


# =====================================================================
# SLOPE FACTOR CORRELATION LOGIC (TAB 2)
# =====================================================================
class SlopeFactorTab(QWidget):
    def __init__(self):
        super().__init__()
        self.df_golden = None
        self.df_raw = None
        self.df_factors = None
        self.loaded_raw_path = ""

        layout = QVBoxLayout(self)

        instructions = (
            "<b>How to calculate correlation slope factors:</b><br>"
            "1. Load your Golden Data CSV (the true/reference values).<br>"
            "2. Load your Raw Data CSV (measured using slope 1).<br>"
            "3. Select which parts to use from the list below (minimum 3).<br>"
            "4. Click 'Calculate Factors'. The program calculates: <i>Factor = Golden Average / Selected Raw Average</i>.<br>"
            "5. Export the resulting factors to a new CSV file (column headers will be preserved)."
        )
        self.lbl_instructions = QLabel(instructions)
        self.lbl_instructions.setStyleSheet("background-color: #e9ecef; padding: 12px; border: 1px solid #ced4da; border-radius: 4px;")
        self.lbl_instructions.setWordWrap(True)
        layout.addWidget(self.lbl_instructions)
        layout.addSpacing(10)

        # Golden File Loading
        layout_golden = QHBoxLayout()
        self.btn_load_golden = QPushButton("1. Load Golden Data CSV")
        self.btn_load_golden.clicked.connect(self.load_golden)
        self.lbl_golden = QLabel("No Golden Data loaded.")
        layout_golden.addWidget(self.btn_load_golden)
        layout_golden.addWidget(self.lbl_golden)
        layout.addLayout(layout_golden)

        # Raw File Loading
        layout_raw = QHBoxLayout()
        self.btn_load_raw = QPushButton("2. Load Raw Data CSV (Slope 1)")
        self.btn_load_raw.clicked.connect(self.load_raw)
        self.lbl_raw = QLabel("No Raw Data loaded.")
        layout_raw.addWidget(self.btn_load_raw)
        layout_raw.addWidget(self.lbl_raw)
        layout.addLayout(layout_raw)

        # Part Selection Box (Checklist)
        part_group = QGroupBox("3. Select Raw Parts to Average (Minimum 3)")
        part_vbox = QVBoxLayout()
        self.list_raw_parts = QListWidget()
        part_vbox.addWidget(self.list_raw_parts)
        part_group.setLayout(part_vbox)
        layout.addWidget(part_group)

        # Actions
        btn_layout = QHBoxLayout()
        self.btn_calc = QPushButton("Calculate Factors")
        self.btn_calc.setEnabled(False)
        self.btn_calc.clicked.connect(self.calculate_factors)
        
        self.btn_export = QPushButton("Export Factors to CSV")
        self.btn_export.setEnabled(False)
        self.btn_export.clicked.connect(self.export_csv)
        
        btn_layout.addWidget(self.btn_calc)
        btn_layout.addWidget(self.btn_export)
        layout.addLayout(btn_layout)

        # Output Log
        self.text_output = QTextEdit()
        self.text_output.setReadOnly(True)
        layout.addWidget(self.text_output)

    def load_golden(self):
        file_path, _ = QFileDialog.getOpenFileName(self, "Open Golden CSV", "", "CSV Files (*.csv)")
        if file_path:
            try:
                self.df_golden = pd.read_csv(file_path)
                self.lbl_golden.setText(file_path.split("/")[-1])
                self.text_output.append(f"Loaded Golden Data: {len(self.df_golden.columns)} columns found.")
                self.check_ready()
            except Exception as e:
                QMessageBox.critical(self, "Error", f"Could not load Golden CSV:\n{e}")

    def load_raw(self):
        file_path, _ = QFileDialog.getOpenFileName(self, "Open Raw CSV", "", "CSV Files (*.csv)")
        if file_path:
            try:
                self.df_raw = pd.read_csv(file_path)
                self.loaded_raw_path = file_path
                self.lbl_raw.setText(file_path.split("/")[-1])
                
                # Clear and populate the checklist with the rows found in the raw CSV
                self.list_raw_parts.clear()
                for i in range(len(self.df_raw)):
                    # Add a checkbox item for every row (part)
                    item = QListWidgetItem(f"Part {i + 1} (Row {i + 1})")
                    item.setFlags(item.flags() | Qt.ItemFlag.ItemIsUserCheckable)
                    item.setCheckState(Qt.CheckState.Checked)  # Checked by default
                    self.list_raw_parts.addItem(item)

                self.text_output.append(f"Loaded Raw Data: Found {len(self.df_raw)} parts (rows).")
                self.check_ready()
            except Exception as e:
                QMessageBox.critical(self, "Error", f"Could not load Raw CSV:\n{e}")

    def check_ready(self):
        if self.df_golden is not None and self.df_raw is not None:
            self.btn_calc.setEnabled(True)

    def calculate_factors(self):
        # 1. Figure out which parts the user checked
        selected_indices = []
        for i in range(self.list_raw_parts.count()):
            item = self.list_raw_parts.item(i)
            if item.checkState() == Qt.CheckState.Checked:
                selected_indices.append(i)

        # 2. Enforce the Minimum 3 Rule
        if len(selected_indices) < 3:
            self.text_output.append("❌ Error: You must select at least 3 parts to calculate a valid average.")
            return

        self.text_output.append(f"\n--- Calculating Slope Factors (Using {len(selected_indices)} parts) ---")
        
        golden_numeric = self.df_golden.select_dtypes(include=[np.number]).columns
        raw_numeric = self.df_raw.select_dtypes(include=[np.number]).columns
        common_cols = [c for c in golden_numeric if c in raw_numeric]

        if not common_cols:
            self.text_output.append("❌ Error: No matching numeric columns found between the two files.")
            return

        # 3. Filter the raw data to ONLY include the rows the user checked
        filtered_raw = self.df_raw.iloc[selected_indices]
        
        factors = {}
        for col in common_cols:
            # Average the golden data and the FILTERED raw data
            golden_val = self.df_golden[col].mean()
            raw_val = filtered_raw[col].mean()

            if raw_val != 0 and not pd.isna(raw_val) and not pd.isna(golden_val):
                factor = golden_val / raw_val
                factors[col] = factor
                self.text_output.append(f"{col}: {factor:.5f} (Golden Avg: {golden_val:.3f} / Raw Avg: {raw_val:.3f})")
            else:
                factors[col] = np.nan
                self.text_output.append(f"{col}: ERROR (Cannot divide by zero or missing data)")

        self.df_factors = pd.DataFrame([factors])
        self.text_output.append(f"\n✅ Successfully calculated factors for {len(factors)} columns.")
        self.btn_export.setEnabled(True)

    def export_csv(self):
        if self.df_factors is None:
            return

        default_dir = os.path.dirname(self.loaded_raw_path) if self.loaded_raw_path else ""
        base_name = "calculated_slope_factors"
        ext = ".csv"
        
        default_path = os.path.join(default_dir, f"{base_name}{ext}")
        counter = 2
        while os.path.exists(default_path):
            default_path = os.path.join(default_dir, f"{base_name} ({counter}){ext}")
            counter += 1

        file_path, _ = QFileDialog.getSaveFileName(self, "Save Factors", default_path, "CSV Files (*.csv)")
        if not file_path:
            return

        try:
            self.df_factors.to_csv(file_path, index=False)
            self.text_output.append(f"\n✅ Exported slope factors to:\n{file_path}")
        except Exception as e:
            QMessageBox.critical(self, "Export Error", f"Failed to export CSV:\n{e}")


# =====================================================================
# MAIN WINDOW FRAMEWORK
# =====================================================================
class MultiToolApp(QMainWindow):
    def __init__(self):
        super().__init__()
        self.setWindowTitle("Measurement Engineering Toolkit")
        self.resize(700, 750)

        # Create the Tab Widget
        self.tabs = QTabWidget()
        
        # Initialize and add both tabs
        self.tab_grnr = GRNRTab()
        self.tab_slope = SlopeFactorTab()
        
        self.tabs.addTab(self.tab_grnr, "📊 GR&R Optimizer")
        self.tabs.addTab(self.tab_slope, "📈 Slope Factor Calculator")
        
        self.setCentralWidget(self.tabs)

        # Signature Bottom Bar
        lbl_signature = QLabel("Created by WAFI - 2026")
        lbl_signature.setStyleSheet("color: black; font-style: italic; padding-right: 10px;")
        self.statusBar().addPermanentWidget(lbl_signature)

if __name__ == "__main__":
    app = QApplication(sys.argv)
    window = MultiToolApp()
    window.show()
    sys.exit(app.exec())