//! Simple, transparent readiness score (0-100) from recovery signals vs. the athlete's own baseline.
use serde::Serialize;
use serde_json::Value;

#[derive(Serialize, Debug, Clone)]
pub struct Readiness {
    pub score: i32,
    pub label: &'static str,
    pub reasons: Vec<String>,
}

fn vals(rows: &[Value], k: &str) -> Vec<f64> {
    rows.iter().filter_map(|r| r[k].as_f64()).collect()
}
fn mean(v: &[f64]) -> Option<f64> {
    (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
}
fn clamp(x: f64) -> f64 {
    x.clamp(0.0, 100.0)
}

/// `rows` oldest -> newest; the last row is "today". Needs >= 1 usable signal.
pub fn compute(rows: &[Value]) -> Option<Readiness> {
    let today = rows.last()?;
    let base = &rows[..rows.len().saturating_sub(1)];
    let base = &base[base.len().saturating_sub(14)..];
    let mut parts: Vec<f64> = vec![];
    let mut reasons = vec![];

    if let (Some(h), Some(b)) = (today["hrv_last_night"].as_f64(), mean(&vals(base, "hrv_last_night"))) {
        let ratio = h / b;
        parts.push(clamp(70.0 + (ratio - 1.0) * 150.0));
        reasons.push(format!("HRV {h:.0} ms vs {b:.0} baseline ({:+.0}%)", (ratio - 1.0) * 100.0));
    }
    if let (Some(r), Some(b)) = (today["resting_hr"].as_f64(), mean(&vals(base, "resting_hr"))) {
        parts.push(clamp(70.0 - (r - b) * 8.0));
        reasons.push(format!("Resting HR {r:.0} vs {b:.0} baseline"));
    }
    if let Some(s) = today["sleep_hours"].as_f64() {
        parts.push(clamp(s / 8.0 * 100.0));
        reasons.push(format!("Slept {}", crate::insights::hm(s)));
    }
    if let Some(bb) = today["body_battery_high"].as_f64() {
        parts.push(clamp(bb));
        reasons.push(format!("Body battery peaked at {bb:.0}"));
    }
    let score = mean(&parts)?.round() as i32;
    let label = match score {
        75..=100 => "Green light: good day for quality work",
        55..=74 => "Normal training",
        _ => "Go easy / prioritise recovery",
    };
    Some(Readiness { score, label, reasons })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn low_hrv_poor_sleep_scores_low() {
        let mut rows: Vec<Value> = (0..10).map(|_| json!({"hrv_last_night": 60.0, "resting_hr": 50.0, "sleep_hours": 8.0})).collect();
        rows.push(json!({"hrv_last_night": 40.0, "resting_hr": 58.0, "sleep_hours": 5.0}));
        let r = compute(&rows).unwrap();
        assert!(r.score < 55, "{r:?}");
    }
    #[test]
    fn normal_day_is_normal_or_better() {
        let rows: Vec<Value> = (0..11).map(|_| json!({"hrv_last_night": 60.0, "resting_hr": 50.0, "sleep_hours": 8.0})).collect();
        assert!(compute(&rows).unwrap().score >= 70);
    }
}
