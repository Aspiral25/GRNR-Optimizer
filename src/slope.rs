#[derive(Clone, Default, Debug)]
pub struct SlopeStats {
    pub factors: Vec<(String, f64)>,
    pub errors: Vec<(String, String)>,
}

#[derive(Clone, Default, Debug)]
pub struct CsvData {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<f64>>,
    pub path: String,
}

pub fn load_csv(path: &str) -> Result<CsvData, String> {
    let mut rdr = csv::Reader::from_path(path).map_err(|e| e.to_string())?;
    let headers: Vec<String> = rdr
        .headers()
        .map_err(|e| e.to_string())?
        .iter()
        .map(|s| s.to_string())
        .collect();
    let mut rows = Vec::new();
    for result in rdr.records() {
        let record = result.map_err(|e| e.to_string())?;
        let mut row = Vec::with_capacity(headers.len());
        for field in record.iter() {
            row.push(field.parse::<f64>().unwrap_or(0.0f64 / 0.0f64));
        }
        rows.push(row);
    }
    Ok(CsvData {
        headers,
        rows,
        path: path.to_string(),
    })
}

fn col_mean(rows: &[Vec<f64>], col: usize) -> f64 {
    let mut sum = 0.0f64;
    let mut n = 0usize;
    for r in rows.iter() {
        if let Some(&v) = r.get(col) {
            if v.is_finite() {
                sum += v;
                n += 1;
            }
        }
    }
    if n == 0 {
        0.0
    } else {
        sum / n as f64
    }
}

pub fn calculate_factors(
    golden: &CsvData,
    raw: &CsvData,
    selected: &[usize],
) -> Result<SlopeStats, String> {
    if selected.len() < 3 {
        return Err("You must select at least 3 parts to calculate a valid average.".into());
    }

    let mut factors = Vec::new();
    let mut errors = Vec::new();

    for (i, gname) in golden.headers.iter().enumerate() {
        let golden_numeric = golden.rows.iter().any(|r| r.get(i).map(|&v| v.is_finite()).unwrap_or(false));
        if !golden_numeric {
            continue;
        }
        let rpos = match raw.headers.iter().position(|h| h == gname) {
            Some(p) => p,
            None => continue,
        };
        let gval = col_mean(&golden.rows, i);
        let raw_subset: Vec<&Vec<f64>> = selected.iter().filter_map(|&s| raw.rows.get(s)).collect();
        let rval = col_mean_subset(&raw_subset, rpos);

        if rval != 0.0 && rval.is_finite() && gval.is_finite() {
            factors.push((gname.clone(), gval / rval));
        } else {
            errors.push((gname.clone(), "Cannot divide by zero or missing data".into()));
        }
    }

    Ok(SlopeStats { factors, errors })
}

fn col_mean_subset(subset: &[&Vec<f64>], col: usize) -> f64 {
    let mut sum = 0.0f64;
    let mut n = 0usize;
    for r in subset.iter() {
        if let Some(&v) = r.get(col) {
            if v.is_finite() {
                sum += v;
                n += 1;
            }
        }
    }
    if n == 0 {
        0.0
    } else {
        sum / n as f64
    }
}
