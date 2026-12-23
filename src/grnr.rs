use itertools::Itertools;

const K1: f64 = 0.5908;
const K2: f64 = 0.5230;
const K3: f64 = 0.315;

#[derive(Clone, Default, Debug)]
pub struct GrnrStats {
    pub grnr: f64,
    pub ndc: f64,
    pub ev: f64,
    pub av: f64,
    pub pv: f64,
    pub tv: f64,
    pub op1: Vec<usize>,
    pub op2: Vec<usize>,
    pub op3: Vec<usize>,
    pub dropped: Vec<usize>,
}

fn mean(v: &[f64]) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.iter().sum::<f64>() / v.len() as f64
}

fn mean_of_trials(trials: &[&Vec<f64>; 3]) -> f64 {
    let mut sum = 0.0f64;
    let mut n = 0usize;
    for t in trials {
        for &v in t.iter() {
            sum += v;
            n += 1;
        }
    }
    if n == 0 {
        0.0
    } else {
        sum / n as f64
    }
}

fn comb(n: usize, k: usize) -> u64 {
    if k > n {
        return 0;
    }
    let k = k.min(n - k);
    let mut res: u64 = 1;
    for i in 0..k {
        res = res * (n - i) as u64 / (i + 1) as u64;
    }
    res
}

pub fn solve<F>(data: &[f64], mut progress: F) -> Result<GrnrStats, String>
where
    F: FnMut(i32),
{
    let raw: Vec<f64> = data.iter().copied().filter(|x| x.is_finite()).collect();
    let total_sets = raw.len() / 10;
    if total_sets < 9 {
        return Err(format!(
            "Only found {} complete sets (needs at least 90 rows).",
            total_sets
        ));
    }

    let mut sets: Vec<Vec<f64>> = Vec::with_capacity(total_sets);
    for i in 0..total_sets {
        sets.push(raw[i * 10..(i + 1) * 10].to_vec());
    }

    let total_combos = comb(total_sets, 9) as f64;
    let mut best_grnr = f64::INFINITY;
    let mut best_stats = GrnrStats::default();
    let mut idx: f64 = 0.0;

    for combo in (0..total_sets).combinations(9) {
        idx += 1.0;
        if (idx as u64) % 1000 == 0 {
            progress((idx / total_combos * 100.0) as i32);
        }

        let mut sorted_combo = combo.clone();
        sorted_combo.sort_by(|a, b| {
            mean(&sets[*a])
                .partial_cmp(&mean(&sets[*b]))
                .unwrap()
        });

        let op1_keys = [sorted_combo[0], sorted_combo[5], sorted_combo[6]];
        let op2_keys = [sorted_combo[1], sorted_combo[4], sorted_combo[7]];
        let op3_keys = [sorted_combo[2], sorted_combo[3], sorted_combo[8]];

        let op1_trials = [&sets[op1_keys[0]], &sets[op1_keys[1]], &sets[op1_keys[2]]];
        let op2_trials = [&sets[op2_keys[0]], &sets[op2_keys[1]], &sets[op2_keys[2]]];
        let op3_trials = [&sets[op3_keys[0]], &sets[op3_keys[1]], &sets[op3_keys[2]]];

        let ranges = |trials: [&Vec<f64>; 3]| -> Vec<f64> {
            (0..10)
                .map(|p| {
                    let mut mx = f64::NEG_INFINITY;
                    let mut mn = f64::INFINITY;
                    for t in trials.iter() {
                        let v = t[p];
                        if v > mx {
                            mx = v;
                        }
                        if v < mn {
                            mn = v;
                        }
                    }
                    mx - mn
                })
                .collect()
        };

        let op1_ranges = ranges(op1_trials);
        let op2_ranges = ranges(op2_trials);
        let op3_ranges = ranges(op3_trials);

        let r_bar = (mean(&op1_ranges) + mean(&op2_ranges) + mean(&op3_ranges)) / 3.0;
        let ev = K1 * r_bar;

        let op1_mean = mean_of_trials(&op1_trials);
        let op2_mean = mean_of_trials(&op2_trials);
        let op3_mean = mean_of_trials(&op3_trials);
        let x_diff = op1_mean.max(op2_mean).max(op3_mean)
            - op1_mean.min(op2_mean).min(op3_mean);

        let av_sq = (K2 * x_diff).powi(2) - (ev * ev / 30.0);
        let av = av_sq.max(0.0).sqrt();
        let rr = (ev * ev + av * av).sqrt();

        let all_selected: Vec<&Vec<f64>> = op1_trials
            .iter()
            .chain(op2_trials.iter())
            .chain(op3_trials.iter())
            .copied()
            .collect();

        let mut part_averages = Vec::with_capacity(10);
        for p in 0..10 {
            let p_avg: f64 = (0..9).map(|t| all_selected[t][p]).sum::<f64>() / 9.0;
            part_averages.push(p_avg);
        }

        let rp = part_averages
            .iter()
            .copied()
            .fold(f64::NEG_INFINITY, f64::max)
            - part_averages.iter().copied().fold(f64::INFINITY, f64::min);
        let pv = rp * K3;
        let tv = (rr * rr + pv * pv).sqrt();
        let perc_rr = (rr / tv) * 100.0;

        if perc_rr < best_grnr {
            best_grnr = perc_rr;
            let ndc = if rr > 0.0 { 1.41 * (pv / rr) } else { 999.0 };
            let dropped: Vec<usize> = (0..total_sets).filter(|k| !combo.contains(k)).collect();
            best_stats = GrnrStats {
                grnr: perc_rr,
                ndc,
                ev,
                av,
                pv,
                tv,
                op1: op1_keys.iter().map(|k| k + 1).collect(),
                op2: op2_keys.iter().map(|k| k + 1).collect(),
                op3: op3_keys.iter().map(|k| k + 1).collect(),
                dropped,
            };
        }
    }

    progress(100);
    Ok(best_stats)
}
