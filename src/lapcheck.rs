//! Compares the laps of a run with the planned session it was matched to (pure functions, no I/O).
//! Heart rate is judged against the planned zone's bpm range, pace against the planned pace text
//! ("5:30/km" or "5:20-5:40/km"). Warm-up, cool-down and recovery laps are shown but not judged.
use serde_json::Value;

const HR_SLACK: f64 = 3.0; // bpm either side of the zone
const PACE_SLACK: f64 = 8.0; // seconds per km either side of the target
const MIN_LAP_S: f64 = 30.0; // shorter laps (a stray button press) are not judged

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Hit {
    Low,
    In,
    High,
}

#[derive(Debug, Clone, Default)]
pub struct Target {
    pub hr: Option<(f64, f64)>,
    /// Seconds per km, (fastest, slowest).
    pub pace: Option<(f64, f64)>,
}

/// What the page needs to show of the planned session.
#[derive(Debug, Clone)]
pub struct PlanView {
    pub id: i64,
    pub name: String,
    pub minutes: Option<f64>,
    pub distance_km: Option<f64>,
    pub zone: Option<i64>,
    pub pace_text: String,
    pub structure: String,
    pub target: Target,
}

pub fn view(p: &Value, zones: &[(i64, i64)]) -> PlanView {
    let zone = p["zone"].as_i64().filter(|z| (1..=5).contains(z));
    let hr = zone.and_then(|z| zones.get(z as usize - 1)).map(|&(a, b)| (a as f64, b as f64));
    let pace_text = p["pace"].as_str().unwrap_or("").trim().to_string();
    PlanView {
        id: p["id"].as_i64().unwrap_or(0),
        name: p["name"].as_str().unwrap_or("Planned run").to_string(),
        minutes: p["minutes"].as_f64(),
        distance_km: p["distance_km"].as_f64().filter(|d| *d > 0.0),
        zone,
        target: Target { hr, pace: parse_pace(&pace_text) },
        pace_text,
        structure: p["structure"].as_str().unwrap_or("").trim().to_string(),
    }
}

/// Every `m:ss` in the text; one value is a target, two are a range. Anything else: no target.
pub fn parse_pace(text: &str) -> Option<(f64, f64)> {
    let b: Vec<char> = text.chars().collect();
    let mut found = vec![];
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_digit() {
            let s = i;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
            if i + 2 < b.len() && b[i] == ':' && b[i + 1].is_ascii_digit() && b[i + 2].is_ascii_digit() && i - s <= 2 {
                let m: f64 = b[s..i].iter().collect::<String>().parse().ok()?;
                let sec: f64 = b[i + 1..i + 3].iter().collect::<String>().parse().ok()?;
                if sec < 60.0 && m > 0.0 {
                    found.push(m * 60.0 + sec);
                }
                i += 3;
                continue;
            }
        } else {
            i += 1;
        }
    }
    match found.as_slice() {
        [a] => Some((*a, *a)),
        [a, b] => Some((a.min(*b), a.max(*b))),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Verdict {
    pub hr: Option<Hit>,
    pub pace: Option<Hit>,
}

/// Laps that are the work of the session (not warm-up, cool-down or recovery) and long enough to judge.
pub fn is_work(kind: &str, dur_s: f64) -> bool {
    !matches!(kind, "warmup" | "cooldown" | "rest" | "recovery") && dur_s >= MIN_LAP_S
}

fn band(v: f64, (lo, hi): (f64, f64), slack: f64) -> Hit {
    if v < lo - slack {
        Hit::Low
    } else if v > hi + slack {
        Hit::High
    } else {
        Hit::In
    }
}

pub fn judge(kind: &str, dist_m: f64, dur_s: f64, avg_hr: Option<f64>, t: &Target) -> Verdict {
    if !is_work(kind, dur_s) {
        return Verdict::default();
    }
    Verdict {
        hr: avg_hr.zip(t.hr).map(|(v, r)| band(v, r, HR_SLACK)),
        pace: (dist_m > 0.0).then(|| dur_s / (dist_m / 1000.0)).zip(t.pace).map(|(v, r)| band(v, r, PACE_SLACK)),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Summary {
    pub work_laps: usize,
    pub hr_in: usize,
    pub hr_total: usize,
    pub pace_in: usize,
    pub pace_total: usize,
}

pub fn summarize(v: &[Verdict], laps_work: usize) -> Summary {
    let mut s = Summary { work_laps: laps_work, ..Default::default() };
    for x in v {
        if let Some(h) = x.hr {
            s.hr_total += 1;
            s.hr_in += (h == Hit::In) as usize;
        }
        if let Some(p) = x.pace {
            s.pace_total += 1;
            s.pace_in += (p == Hit::In) as usize;
        }
    }
    s
}

/// Verdicts for every lap row (`distance_m`, `duration_s`, `avg_hr`, `kind`), in order.
pub fn judge_all(splits: &[Value], t: &Target) -> Vec<Verdict> {
    splits
        .iter()
        .map(|s| judge(s["kind"].as_str().unwrap_or("lap"), s["distance_m"].as_f64().unwrap_or(0.0), s["duration_s"].as_f64().unwrap_or(0.0), s["avg_hr"].as_f64(), t))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pace_text_is_read_forgivingly() {
        assert_eq!(parse_pace("5:30/km"), Some((330.0, 330.0)));
        assert_eq!(parse_pace("5:40-5:20 min/km"), Some((320.0, 340.0)));
        assert_eq!(parse_pace("4:05 per km, steady"), Some((245.0, 245.0)));
        assert_eq!(parse_pace(""), None);
        assert_eq!(parse_pace("easy"), None);
        assert_eq!(parse_pace("5:99"), None);
        assert_eq!(parse_pace("4:00, 4:10, 4:20"), None); // three numbers: not a target
    }

    #[test]
    fn laps_are_judged_against_zone_and_pace() {
        let t = Target { hr: Some((128.0, 144.0)), pace: Some((330.0, 350.0)) };
        // 1 km in 5:40 at 140 bpm: right on both
        assert_eq!(judge("lap", 1000.0, 340.0, Some(140.0), &t), Verdict { hr: Some(Hit::In), pace: Some(Hit::In) });
        // too hard and too fast
        assert_eq!(judge("interval", 1000.0, 300.0, Some(160.0), &t), Verdict { hr: Some(Hit::High), pace: Some(Hit::Low) });
        // too gentle
        assert_eq!(judge("active", 1000.0, 400.0, Some(110.0), &t), Verdict { hr: Some(Hit::Low), pace: Some(Hit::High) });
        // slack at the edges
        assert_eq!(judge("lap", 1000.0, 357.0, Some(146.0), &t), Verdict { hr: Some(Hit::In), pace: Some(Hit::In) });
        // warm-up, recovery and tiny laps are not judged
        assert_eq!(judge("warmup", 1000.0, 400.0, Some(110.0), &t), Verdict::default());
        assert_eq!(judge("recovery", 400.0, 200.0, Some(110.0), &t), Verdict::default());
        assert_eq!(judge("lap", 20.0, 5.0, Some(110.0), &t), Verdict::default());
        // no target = nothing to say
        assert_eq!(judge("lap", 1000.0, 340.0, Some(140.0), &Target::default()), Verdict::default());
    }

    #[test]
    fn plan_view_and_summary() {
        let p = json!({"id": 7, "name": "Tempo", "zone": 4, "pace": "4:30/km", "minutes": 50, "distance_km": 9.0, "structure": "10 min warm-up, 4x6 min"});
        let zones = [(108, 127), (128, 144), (145, 164), (166, 172), (174, 189)];
        let v = view(&p, &zones);
        assert_eq!((v.id, v.zone, v.target.hr, v.target.pace), (7, Some(4), Some((166.0, 172.0)), Some((270.0, 270.0))));
        let splits = vec![
            json!({"kind":"warmup","distance_m":1500.0,"duration_s":600.0,"avg_hr":130.0}),
            json!({"kind":"interval","distance_m":1300.0,"duration_s":350.0,"avg_hr":168.0}), // 4:29/km, in zone
            json!({"kind":"interval","distance_m":1300.0,"duration_s":380.0,"avg_hr":178.0}), // 4:52/km slow, hr high
            json!({"kind":"recovery","distance_m":300.0,"duration_s":120.0,"avg_hr":120.0}),
        ];
        let all = judge_all(&splits, &v.target);
        assert_eq!(all[0], Verdict::default());
        let work = splits.iter().filter(|s| is_work(s["kind"].as_str().unwrap(), s["duration_s"].as_f64().unwrap())).count();
        let s = summarize(&all, work);
        assert_eq!((s.work_laps, s.hr_in, s.hr_total, s.pace_in, s.pace_total), (2, 1, 2, 1, 2));
        // zone out of range or unknown zones: no hr target
        assert_eq!(view(&json!({"zone": 9}), &zones).target.hr, None);
        assert_eq!(view(&json!({"zone": 2}), &[]).target.hr, None);
    }
}
