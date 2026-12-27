//! Running analytics over the `activity` + `run` + `split` rows. Pure functions, no I/O.
//! Windows are calendar-day based; "previous" is the equally long window right before.
use chrono::{Datelike, Duration, NaiveDate};
use serde::Serialize;
use serde_json::{json, Value};

fn g(r: &Value, k: &str) -> Option<f64> {
    r[k].as_f64()
}
pub fn date_of(r: &Value) -> Option<NaiveDate> {
    r["start"].as_str().and_then(|s| s.get(..10)).and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok())
}
fn usable(r: &Value) -> bool {
    g(r, "distance_m").unwrap_or(0.0) > 0.0 && g(r, "duration_s").unwrap_or(0.0) > 0.0
}
/// Seconds per km.
pub fn pace(dist_m: f64, dur_s: f64) -> Option<f64> {
    (dist_m > 0.0 && dur_s > 0.0).then(|| dur_s / (dist_m / 1000.0))
}
pub fn fmt_pace(sec_per_km: Option<f64>) -> String {
    match sec_per_km {
        Some(p) if p.is_finite() && p > 0.0 => {
            let t = p.round() as i64;
            format!("{}:{:02}", t / 60, t % 60)
        }
        _ => "–".into(),
    }
}
pub fn fmt_dur(secs: f64) -> String {
    let t = secs.round() as i64;
    if t >= 3600 {
        format!("{}:{:02}:{:02}", t / 3600, (t % 3600) / 60, t % 60)
    } else {
        format!("{}:{:02}", t / 60, t % 60)
    }
}

#[derive(Serialize, Debug, Clone, Default, PartialEq)]
pub struct Period {
    pub runs: usize,
    pub km: f64,
    pub secs: f64,
    pub pace_s_per_km: Option<f64>,
    pub avg_hr: Option<f64>,
    pub longest_km: f64,
    pub elev_m: f64,
    pub load: f64,
    pub cadence: Option<f64>,
    pub stride_cm: Option<f64>,
    pub gct_ms: Option<f64>,
    pub vo2max: Option<f64>,
    /// seconds per HR zone Z1..Z5
    pub zones_s: [f64; 5],
    /// share of zone time spent in Z1-Z2 (0..1)
    pub easy_share: Option<f64>,
    /// metres per heartbeat (speed*60/HR), higher = more efficient
    pub efficiency: Option<f64>,
}

fn wavg(rows: &[&Value], k: &str) -> Option<f64> {
    let (mut s, mut w) = (0.0, 0.0);
    for r in rows {
        if let (Some(v), Some(d)) = (g(r, k), g(r, "duration_s")) {
            s += v * d;
            w += d;
        }
    }
    (w > 0.0).then(|| s / w)
}

pub fn period(runs: &[Value]) -> Period {
    let rs: Vec<&Value> = runs.iter().filter(|r| usable(r)).collect();
    let km: f64 = rs.iter().filter_map(|r| g(r, "distance_m")).sum::<f64>() / 1000.0;
    let secs: f64 = rs.iter().filter_map(|r| g(r, "duration_s")).sum();
    let mut zones = [0.0; 5];
    for r in &rs {
        for (i, z) in zones.iter_mut().enumerate() {
            *z += g(r, &format!("z{}", i + 1)).unwrap_or(0.0);
        }
    }
    let ztot: f64 = zones.iter().sum();
    let eff = {
        let v: Vec<f64> = rs.iter().filter_map(|r| run_efficiency(r)).collect();
        (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
    };
    Period {
        runs: rs.len(),
        km: km + 0.0, // + 0.0 turns an empty sum's -0.0 into 0.0
        secs: secs + 0.0,
        pace_s_per_km: pace(km * 1000.0, secs),
        avg_hr: wavg(&rs, "avg_hr"),
        longest_km: rs.iter().filter_map(|r| g(r, "distance_m")).fold(0.0, f64::max) / 1000.0,
        elev_m: rs.iter().filter_map(|r| g(r, "elev_gain")).sum::<f64>() + 0.0,
        load: rs.iter().filter_map(|r| g(r, "load")).sum::<f64>() + 0.0,
        cadence: wavg(&rs, "cadence"),
        stride_cm: wavg(&rs, "stride_cm"),
        gct_ms: wavg(&rs, "gct_ms"),
        vo2max: rs.iter().rev().find_map(|r| g(r, "vo2max")),
        zones_s: zones,
        easy_share: (ztot > 0.0).then(|| (zones[0] + zones[1]) / ztot),
        efficiency: eff,
    }
}

pub fn run_efficiency(r: &Value) -> Option<f64> {
    let hr = g(r, "avg_hr").filter(|h| *h > 40.0)?;
    let speed = g(r, "avg_speed").or_else(|| Some(g(r, "distance_m")? / g(r, "duration_s")?))?;
    Some(speed * 60.0 / hr)
}

/// Runs whose date lies in [from, to).
pub fn between(runs: &[Value], from: NaiveDate, to: NaiveDate) -> Vec<Value> {
    runs.iter().filter(|r| date_of(r).map(|d| d >= from && d < to).unwrap_or(false)).cloned().collect()
}

/// (current window, previous window of equal length) ending today (inclusive).
pub fn windows(runs: &[Value], days: i64, today: NaiveDate) -> (Period, Period) {
    let end = today + Duration::days(1);
    let cur = between(runs, end - Duration::days(days), end);
    let prev = between(runs, end - Duration::days(2 * days), end - Duration::days(days));
    (period(&cur), period(&prev))
}

/// Percent change; None when the previous value is missing/zero.
pub fn delta_pct(cur: f64, prev: f64) -> Option<f64> {
    (prev.abs() > 1e-9).then(|| (cur - prev) / prev * 100.0)
}

#[derive(Serialize, Debug, Clone)]
pub struct Week {
    pub start: NaiveDate,
    pub runs: usize,
    pub km: f64,
    pub load: f64,
    pub pace_s_per_km: Option<f64>,
}

/// Last `n` ISO weeks (Mon-Sun), oldest first, current week last.
pub fn weekly(runs: &[Value], n: i64, today: NaiveDate) -> Vec<Week> {
    let this_mon = today - Duration::days(today.weekday().num_days_from_monday() as i64);
    (0..n)
        .rev()
        .map(|i| {
            let s = this_mon - Duration::days(7 * i);
            let p = period(&between(runs, s, s + Duration::days(7)));
            Week { start: s, runs: p.runs, km: p.km, load: p.load, pace_s_per_km: p.pace_s_per_km }
        })
        .collect()
}

/// This (partial) week's km vs the mean of the 4 full weeks before it. Returns (ratio, mean4).
pub fn ramp(weeks: &[Week]) -> Option<(f64, f64)> {
    if weeks.len() < 5 {
        return None;
    }
    let n = weeks.len();
    let base: f64 = weeks[n - 5..n - 1].iter().map(|w| w.km).sum::<f64>() / 4.0;
    (base > 0.0).then(|| (weeks[n - 1].km / base, base))
}

#[derive(Serialize, Debug, Clone)]
pub struct Best {
    pub label: String,
    pub value: String,
    pub date: String,
    pub id: i64,
}

/// "Best" fields that can be derived honestly from summaries: fastest average pace over runs of at
/// least 5 / 10 / 21.1 km, longest run, and fastest single km split (needs laps).
pub fn bests(runs: &[Value], splits_best: Option<(f64, i64, String)>) -> Vec<Best> {
    let mut out = vec![];
    for (label, min_km) in [("Fastest run ≥ 5 km", 5.0), ("Fastest run ≥ 10 km", 10.0), ("Fastest run ≥ 21.1 km", 21.0975)] {
        let best = runs
            .iter()
            .filter(|r| usable(r) && g(r, "distance_m").unwrap_or(0.0) >= min_km * 1000.0)
            .filter_map(|r| Some((pace(g(r, "distance_m")?, g(r, "duration_s")?)?, r)))
            .min_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        if let Some((p, r)) = best {
            out.push(Best {
                label: label.into(),
                value: format!("{}/km · {}", fmt_pace(Some(p)), fmt_dur(g(r, "duration_s").unwrap_or(0.0))),
                date: r["start"].as_str().unwrap_or("").get(..10).unwrap_or("").into(),
                id: r["garmin_id"].as_i64().unwrap_or(0),
            });
        }
    }
    if let Some(r) = runs.iter().filter(|r| usable(r)).max_by(|a, b| g(a, "distance_m").partial_cmp(&g(b, "distance_m")).unwrap()) {
        out.push(Best {
            label: "Longest run".into(),
            value: format!("{:.1} km", g(r, "distance_m").unwrap_or(0.0) / 1000.0),
            date: r["start"].as_str().unwrap_or("").get(..10).unwrap_or("").into(),
            id: r["garmin_id"].as_i64().unwrap_or(0),
        });
    }
    if let Some((p, id, date)) = splits_best {
        out.push(Best { label: "Fastest 1 km lap".into(), value: format!("{}/km", fmt_pace(Some(p))), date, id });
    }
    out
}

/// Metres-per-beat per run, oldest first (efficiency trend).
pub fn efficiency_series(runs: &[Value]) -> Vec<f64> {
    runs.iter().filter_map(run_efficiency).collect()
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Intervals {
    pub reps: usize,
    pub rest_laps: usize,
    pub work_m: f64,
    pub avg_pace: Option<f64>,
    pub best_pace: Option<f64>,
    pub first_pace: Option<f64>,
    pub last_pace: Option<f64>,
    /// last rep vs first rep, percent slower (+) / faster (-)
    pub fade_pct: Option<f64>,
    pub avg_hr: Option<f64>,
}

fn is_work(k: &str) -> bool {
    matches!(k, "interval" | "active")
}
fn is_rest(k: &str) -> bool {
    matches!(k, "rest" | "recovery")
}

/// Detects an interval session: at least 2 work laps AND at least 1 rest/recovery lap.
pub fn intervals(splits: &[Value]) -> Option<Intervals> {
    let kind = |s: &Value| s["kind"].as_str().unwrap_or("lap").to_string();
    let work: Vec<&Value> = splits.iter().filter(|s| is_work(&kind(s)) && g(s, "distance_m").unwrap_or(0.0) > 0.0).collect();
    let rest = splits.iter().filter(|s| is_rest(&kind(s))).count();
    if work.len() < 2 || rest == 0 {
        return None;
    }
    let paces: Vec<f64> = work.iter().filter_map(|s| pace(g(s, "distance_m")?, g(s, "duration_s")?)).collect();
    let dist: f64 = work.iter().filter_map(|s| g(s, "distance_m")).sum();
    let dur: f64 = work.iter().filter_map(|s| g(s, "duration_s")).sum();
    let hrs: Vec<f64> = work.iter().filter_map(|s| g(s, "avg_hr")).collect();
    let (first, last) = (paces.first().copied(), paces.last().copied());
    Some(Intervals {
        reps: work.len(),
        rest_laps: rest,
        work_m: dist,
        avg_pace: pace(dist, dur),
        best_pace: paces.iter().cloned().fold(None, |a: Option<f64>, p| Some(a.map_or(p, |x| x.min(p)))),
        first_pace: first,
        last_pace: last,
        fade_pct: first.zip(last).map(|(f, l)| (l - f) / f * 100.0),
        avg_hr: (!hrs.is_empty()).then(|| hrs.iter().sum::<f64>() / hrs.len() as f64),
    })
}

/// Compact JSON for the coach tool: everything the model needs to talk about running.
pub fn summary_json(runs: &[Value], days: i64, today: NaiveDate) -> Value {
    let (cur, prev) = windows(runs, days, today);
    let weeks = weekly(runs, 12, today);
    let r = |x: f64| (x * 10.0).round() / 10.0;
    json!({
        "window_days": days,
        "current": period_json(&cur),
        "previous_window": period_json(&prev),
        "change_pct": {
            "km": delta_pct(cur.km, prev.km).map(r),
            "runs": delta_pct(cur.runs as f64, prev.runs as f64).map(r),
            "pace": cur.pace_s_per_km.zip(prev.pace_s_per_km).and_then(|(c, p)| delta_pct(c, p)).map(r),
        },
        "weekly_km_last_12_weeks": weeks.iter().map(|w| json!({"week_of": w.start.to_string(), "km": r(w.km), "runs": w.runs, "load": r(w.load)})).collect::<Vec<_>>(),
        "ramp_this_week_vs_prev4_mean": ramp(&weeks).map(|(x, b)| json!({"ratio": (x * 100.0).round() / 100.0, "prev4_mean_km": r(b)})),
        "bests": bests(runs, None),
    })
}

fn period_json(p: &Period) -> Value {
    let r1 = |x: f64| (x * 10.0).round() / 10.0;
    json!({
        "runs": p.runs, "km": r1(p.km), "time": fmt_dur(p.secs), "avg_pace_per_km": fmt_pace(p.pace_s_per_km),
        "avg_hr": p.avg_hr.map(r1), "longest_km": r1(p.longest_km), "elevation_m": r1(p.elev_m), "training_load": r1(p.load),
        "cadence_spm": p.cadence.map(r1), "stride_cm": p.stride_cm.map(r1), "ground_contact_ms": p.gct_ms.map(r1),
        "vo2max": p.vo2max, "hr_zone_minutes": p.zones_s.iter().map(|s| (s / 60.0).round()).collect::<Vec<_>>(),
        "easy_share_z1_z2": p.easy_share.map(|x| (x * 100.0).round() / 100.0),
        "efficiency_m_per_beat": p.efficiency.map(|x| (x * 100.0).round() / 100.0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(id: i64, date: &str, km: f64, mins: f64, hr: f64) -> Value {
        json!({"garmin_id": id, "start": format!("{date} 07:00:00"), "distance_m": km * 1000.0, "duration_s": mins * 60.0, "avg_hr": hr,
               "load": 50.0, "z1": 600.0, "z2": 600.0, "z3": 300.0, "z4": 0.0, "z5": 0.0})
    }
    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn pace_formatting() {
        assert_eq!(fmt_pace(pace(10_000.0, 3000.0)), "5:00");
        assert_eq!(fmt_pace(None), "–");
        assert_eq!(fmt_dur(3725.0), "1:02:05");
        assert_eq!(fmt_dur(125.0), "2:05");
    }

    #[test]
    fn windows_compare_equal_lengths() {
        let runs = vec![run(1, "2026-12-01", 5.0, 30.0, 150.0), run(2, "2026-12-10", 10.0, 55.0, 150.0), run(3, "2026-11-20", 5.0, 30.0, 150.0)];
        let (cur, prev) = windows(&runs, 14, d("2026-12-14"));
        assert_eq!((cur.runs, prev.runs), (2, 1));
        assert!((cur.km - 15.0).abs() < 1e-9 && (prev.km - 5.0).abs() < 1e-9);
        assert_eq!(delta_pct(cur.km, prev.km), Some(200.0));
        assert_eq!(delta_pct(1.0, 0.0), None);
        assert!((cur.easy_share.unwrap() - 0.8).abs() < 1e-9);
    }

    #[test]
    fn weekly_buckets_and_ramp() {
        let mut runs = vec![];
        for (i, day) in ["2026-11-02", "2026-11-09", "2026-11-16", "2026-11-23", "2026-11-30"].iter().enumerate() {
            runs.push(run(i as i64, day, 10.0, 60.0, 150.0));
        }
        runs.push(run(9, "2026-12-01", 10.0, 60.0, 150.0)); // same week as 11-30
        let w = weekly(&runs, 6, d("2026-12-02"));
        assert_eq!(w.len(), 6);
        assert_eq!(w[5].start, d("2026-11-30"));
        assert!((w[5].km - 20.0).abs() < 1e-9);
        let (ratio, base) = ramp(&w).unwrap();
        assert!((base - 10.0).abs() < 1e-9 && (ratio - 2.0).abs() < 1e-9);
    }

    #[test]
    fn bests_pick_fastest_over_distance() {
        let runs = vec![run(1, "2026-12-01", 5.0, 30.0, 150.0), run(2, "2026-12-02", 5.5, 30.0, 150.0), run(3, "2026-12-03", 12.0, 70.0, 150.0)];
        let b = bests(&runs, None);
        assert_eq!(b[0].id, 2); // 5k+: 30 min / 5.5 km is fastest
        assert_eq!(b[1].id, 3); // only the 12 km run qualifies for 10k+
        assert!(b.iter().any(|x| x.label == "Longest run" && x.id == 3));
        assert!(!b.iter().any(|x| x.label.contains("21.1")));
    }

    #[test]
    fn interval_detection_needs_work_and_rest() {
        let lap = |k: &str, m: f64, s: f64| json!({"kind": k, "distance_m": m, "duration_s": s, "avg_hr": 170.0});
        let sess = vec![lap("warmup", 2000.0, 700.0), lap("interval", 800.0, 200.0), lap("recovery", 400.0, 160.0), lap("interval", 800.0, 210.0), lap("recovery", 400.0, 160.0), lap("cooldown", 1500.0, 540.0)];
        let i = intervals(&sess).unwrap();
        assert_eq!((i.reps, i.rest_laps), (2, 2));
        assert_eq!(i.best_pace.map(|p| p.round()), Some(250.0));
        assert!((i.fade_pct.unwrap() - 5.0).abs() < 1e-9);
        // plain km auto-laps (all "active") are not an interval session
        let plain: Vec<Value> = (0..5).map(|_| lap("active", 1000.0, 330.0)).collect();
        assert!(intervals(&plain).is_none());
    }

    #[test]
    fn empty_input_is_safe() {
        assert_eq!(period(&[]).runs, 0);
        assert!(weekly(&[], 12, d("2026-12-01")).iter().all(|w| w.runs == 0));
        assert!(ramp(&weekly(&[], 12, d("2026-12-01"))).is_none());
        assert!(summary_json(&[], 30, d("2026-12-01"))["current"]["runs"] == 0);
        assert_eq!(format!("{:.0}", period(&[]).km), "0", "no negative zero");
    }
}
