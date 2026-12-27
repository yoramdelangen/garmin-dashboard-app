//! Tiny trend/prediction helpers: least-squares line and "when do I reach the target?".
use serde::Serialize;

#[derive(Serialize, Debug, Clone)]
pub struct Projection {
    pub slope_per_day: f64,
    pub current: f64,
    pub days_to_target: Option<f64>,
    pub on_track: Option<bool>,
}

pub fn linear_fit(points: &[(f64, f64)]) -> Option<(f64, f64)> {
    let n = points.len() as f64;
    if points.len() < 3 {
        return None;
    }
    let sx: f64 = points.iter().map(|p| p.0).sum();
    let sy: f64 = points.iter().map(|p| p.1).sum();
    let sxx: f64 = points.iter().map(|p| p.0 * p.0).sum();
    let sxy: f64 = points.iter().map(|p| p.0 * p.1).sum();
    let d = n * sxx - sx * sx;
    if d.abs() < f64::EPSILON {
        return None;
    }
    let slope = (n * sxy - sx * sy) / d;
    Some((slope, (sy - slope * sx) / n))
}

/// `series`: (day index, value) oldest -> newest. `deadline_in_days` is relative to the last point.
pub fn project(series: &[(f64, f64)], target: f64, deadline_in_days: Option<f64>) -> Option<Projection> {
    let (slope, intercept) = linear_fit(series)?;
    let last_x = series.last()?.0;
    let current = slope * last_x + intercept;
    let days_to_target = if slope.abs() > 1e-9 {
        let d = (target - current) / slope;
        (d >= 0.0).then_some(d)
    } else {
        None
    };
    let on_track = match (days_to_target, deadline_in_days) {
        (Some(d), Some(dl)) => Some(d <= dl),
        _ => None,
    };
    Some(Projection { slope_per_day: slope, current, days_to_target, on_track })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rising_line_reaches_target() {
        let s: Vec<(f64, f64)> = (0..10).map(|i| (i as f64, 50.0 + i as f64)).collect();
        let p = project(&s, 70.0, Some(30.0)).unwrap();
        assert!((p.slope_per_day - 1.0).abs() < 1e-9);
        assert!((p.days_to_target.unwrap() - 11.0).abs() < 1e-6);
        assert_eq!(p.on_track, Some(true));
    }
}
