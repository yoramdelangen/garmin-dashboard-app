//! Rules a dated training plan must satisfy before it is saved. Pure functions, no I/O.
//! The model proposes, these rules decide: a plan that breaks one is rejected with a readable list of problems.
use crate::db::NewSession;
use chrono::{Datelike, Duration, NaiveDate};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};

pub const ZONE_NAMES: [&str; 5] = ["Recovery", "Easy aerobic", "Tempo", "Threshold", "VO2max"];
pub const MAX_WEEKS: i64 = 14;
pub const MAX_SESSIONS: usize = 100;
/// Largest week-over-week volume increase.
pub const MAX_RAMP: f64 = 1.10;

pub fn minutes_of(s: &NewSession) -> i64 {
    s.minutes.unwrap_or_else(|| s.distance_km.map(|d| (d * 6.0).round() as i64).unwrap_or(30)).max(0)
}

pub fn week_start(d: NaiveDate) -> NaiveDate {
    d - Duration::days(d.weekday().num_days_from_monday() as i64)
}

pub fn pd(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d").ok()
}

/// Tolerant conversion of the coach's JSON sessions. Unknown kinds/intensities are mapped to safe defaults.
pub fn sessions_from_json(v: &Value) -> Result<Vec<NewSession>, String> {
    let arr = v.as_array().ok_or("sessions must be a list")?;
    let mut out = vec![];
    for (i, x) in arr.iter().enumerate() {
        let date = x["date"].as_str().unwrap_or("").trim().to_string();
        if pd(&date).is_none() {
            return Err(format!("session {}: date must be YYYY-MM-DD", i + 1));
        }
        let name = x["name"].as_str().unwrap_or("").trim().chars().take(80).collect::<String>();
        if name.is_empty() {
            return Err(format!("session {}: name is required", i + 1));
        }
        let kind = match x["kind"].as_str().unwrap_or("running").to_lowercase().as_str() {
            "exercise" | "strength" | "gym" => "exercise",
            "mobility" | "stretch" | "yoga" => "mobility",
            _ => "running",
        };
        let intensity = match x["intensity"].as_str().unwrap_or("easy").to_lowercase().as_str() {
            "hard" | "high" => "hard",
            "moderate" | "medium" => "moderate",
            _ => "easy",
        };
        out.push(NewSession {
            date,
            name,
            kind: kind.into(),
            intensity: intensity.into(),
            minutes: x["minutes"].as_f64().map(|m| m.round() as i64).filter(|m| (1..=360).contains(m)),
            distance_km: x["distance_km"].as_f64().filter(|d| *d > 0.0 && *d < 100.0),
            details: x["details"].as_str().unwrap_or("").chars().take(600).collect(),
            zone: x["zone"].as_i64().filter(|z| (1..=5).contains(z)),
            pace: x["pace"].as_str().unwrap_or("").trim().chars().take(40).collect(),
            structure: x["structure"].as_str().unwrap_or("").trim().chars().take(300).collect(),
        });
    }
    Ok(out)
}

/// Weekly volume in minutes per ISO week, with a flag telling whether the whole Mon–Sun week lies inside the plan.
pub fn weekly(sessions: &[NewSession], start: NaiveDate, end: NaiveDate) -> Vec<(NaiveDate, i64, bool)> {
    let mut m: BTreeMap<NaiveDate, i64> = BTreeMap::new();
    let mut w = week_start(start);
    while w <= end {
        m.insert(w, 0);
        w += Duration::days(7);
    }
    for s in sessions {
        if let Some(d) = pd(&s.date) {
            *m.entry(week_start(d)).or_insert(0) += minutes_of(s);
        }
    }
    m.into_iter().map(|(w, v)| (w, v, w >= start && w + Duration::days(6) <= end)).collect()
}

/// Returns every broken rule. `blocked` are dates with an open event (injury, trip…) that must stay free.
pub fn validate(sessions: &[NewSession], start: &str, end: &str, goal_deadline: Option<&str>, blocked: &[String], days: &[u32], today: NaiveDate) -> Vec<String> {
    let mut bad = vec![];
    let (Some(st), Some(en)) = (pd(start), pd(end)) else { return vec!["start and end must be dates (YYYY-MM-DD)".into()] };
    if en < st {
        return vec!["the plan ends before it starts".into()];
    }
    if st < today {
        bad.push(format!("the plan starts in the past ({start}); start today or later"));
    }
    if (en - st).num_days() + 1 > MAX_WEEKS * 7 {
        bad.push(format!("a plan covers at most {MAX_WEEKS} weeks"));
    }
    if let Some(dl) = goal_deadline.and_then(pd) {
        if en > dl {
            bad.push(format!("the plan must end on or before the goal date ({dl})"));
        }
    }
    if sessions.is_empty() {
        bad.push("the plan has no sessions".into());
        return bad;
    }
    if sessions.len() > MAX_SESSIONS {
        bad.push(format!("at most {MAX_SESSIONS} sessions"));
    }
    let blocked: HashSet<&str> = blocked.iter().map(|s| s.as_str()).collect();
    let mut per_day: BTreeMap<NaiveDate, Vec<&NewSession>> = BTreeMap::new();
    for s in sessions {
        let Some(d) = pd(&s.date) else { bad.push(format!("bad date {}", s.date)); continue };
        if d < st || d > en {
            bad.push(format!("{} ({}) lies outside the plan dates", s.name, s.date));
        }
        if !days.is_empty() && !days.contains(&d.weekday().number_from_monday()) {
            bad.push(format!("{} on {} is not one of the athlete's training days ({})", s.name, s.date, day_list(days)));
        }
        if s.kind == "running" {
            match s.zone {
                None => bad.push(format!("{} on {} needs a heart-rate zone (1-5)", s.name, s.date)),
                Some(z) => {
                    let fits = match s.intensity.as_str() { "easy" => z <= 2, "hard" => z >= 3, _ => (2..=4).contains(&z) };
                    if !fits {
                        bad.push(format!("{} on {}: zone {z} does not fit a {} session (easy = Z1-2, moderate = Z2-4, hard = Z3-5)", s.name, s.date, s.intensity));
                    }
                }
            }
        }
        if blocked.contains(s.date.as_str()) {
            bad.push(format!("{} on {} falls on a day blocked by an open event", s.name, s.date));
        }
        per_day.entry(d).or_default().push(s);
    }
    for (d, v) in &per_day {
        if v.len() > 2 {
            bad.push(format!("more than two sessions on {d}"));
        }
        if v.iter().filter(|s| s.intensity == "hard").count() > 1 {
            bad.push(format!("two hard sessions on {d}"));
        }
    }
    // hard days never back to back
    let hard: Vec<NaiveDate> = per_day.iter().filter(|(_, v)| v.iter().any(|s| s.intensity == "hard")).map(|(d, _)| *d).collect();
    for p in hard.windows(2) {
        if (p[1] - p[0]).num_days() == 1 {
            bad.push(format!("hard sessions on consecutive days ({} and {})", p[0], p[1]));
        }
    }
    // weekly ramp, deload, taper
    let weeks = weekly(sessions, st, en);
    for i in 1..weeks.len() {
        let (w, v, full) = weeks[i];
        if !full || !weeks[i - 1].2 {
            continue;
        }
        let reference = weeks[i.saturating_sub(2)..i].iter().filter(|x| x.2).map(|x| x.1).max().unwrap_or(0);
        let limit = (reference as f64 * MAX_RAMP).round() as i64 + 15; // 15 min slack for small weeks
        if v > limit {
            bad.push(format!("week of {w} has {v} min, more than {}% above the recent weeks ({reference} min)", ((MAX_RAMP - 1.0) * 100.0).round()));
        }
    }
    let full: Vec<i64> = weeks.iter().filter(|x| x.2).map(|x| x.1).collect();
    if full.len() >= 5 {
        let mut since = 1;
        for i in 1..full.len() {
            if (full[i] as f64) <= full[i - 1] as f64 * 0.9 {
                since = 1;
            } else {
                since += 1;
            }
            if since >= 5 {
                bad.push("add a lighter week (about 20–30% less) at least every fourth week".into());
                break;
            }
        }
    }
    if goal_deadline.is_some() && weeks.len() >= 6 {
        let peak = weeks.iter().map(|x| x.1).max().unwrap_or(0);
        let last = weeks.last().map(|x| x.1).unwrap_or(0);
        if peak > 0 && last as f64 > peak as f64 * 0.8 {
            bad.push("taper: the final week before the goal must be clearly lighter (at most 80% of the peak week)".into());
        }
    }
    bad
}

/// "2,4,6" -> [2,4,6]; ignores anything else.
pub fn parse_days(csv: &str) -> Vec<u32> {
    let mut v: Vec<u32> = csv.split(',').filter_map(|x| x.trim().parse().ok()).filter(|d| (1..=7).contains(d)).collect();
    v.sort_unstable();
    v.dedup();
    v
}
pub const DAY_NAMES: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
pub fn day_list(days: &[u32]) -> String {
    days.iter().map(|d| DAY_NAMES[(*d as usize - 1).min(6)]).collect::<Vec<_>>().join(", ")
}

/// ISO week label such as "W01".
pub fn week_label(d: NaiveDate) -> String {
    format!("W{:02}", d.iso_week().week())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(date: &str, intensity: &str, minutes: i64) -> NewSession {
        NewSession { date: date.into(), name: "Run".into(), kind: "running".into(), intensity: intensity.into(), minutes: Some(minutes), distance_km: None, details: String::new(), zone: Some(match intensity { "hard" => 4, "moderate" => 3, _ => 2 }), pace: String::new(), structure: String::new() }
    }
    fn d(x: &str) -> NaiveDate { pd(x).unwrap() }

    /// 4 Mondays from 2027-01-04, one easy session each with the given minutes.
    fn weekly_plan(mins: &[i64]) -> Vec<NewSession> {
        mins.iter().enumerate().map(|(i, m)| s(&(d("2027-01-04") + Duration::days(7 * i as i64)).to_string(), "easy", *m)).collect()
    }

    #[test]
    fn accepts_gentle_ramp_and_rejects_thirty_percent() {
        let ok = weekly_plan(&[100, 108, 115, 90]);
        assert!(validate(&ok, "2027-01-04", "2027-01-31", None, &[], &[], d("2027-01-01")).is_empty());
        let bad = weekly_plan(&[100, 140, 115, 90]);
        let e = validate(&bad, "2027-01-04", "2027-01-31", None, &[], &[], d("2027-01-01"));
        assert!(e.iter().any(|x| x.contains("above")), "{e:?}");
    }
    #[test]
    fn hard_days_not_adjacent_and_blocked_days_kept_free() {
        let v = vec![s("2027-01-05", "hard", 40), s("2027-01-06", "hard", 40)];
        let e = validate(&v, "2027-01-04", "2027-01-10", None, &["2027-01-06".into()], &[], d("2027-01-01"));
        assert!(e.iter().any(|x| x.contains("consecutive")));
        assert!(e.iter().any(|x| x.contains("blocked")));
    }
    #[test]
    fn must_end_by_goal_and_not_start_in_past() {
        let v = vec![s("2027-01-05", "easy", 30)];
        let e = validate(&v, "2027-01-04", "2027-02-20", Some("2027-02-01"), &[], &[], d("2027-01-10"));
        assert!(e.iter().any(|x| x.contains("goal date")));
        assert!(e.iter().any(|x| x.contains("past")));
    }
    #[test]
    fn deload_and_taper_are_required() {
        let flat = weekly_plan(&[100, 105, 110, 115, 120, 125]);
        let e = validate(&flat, "2027-01-04", "2027-02-14", Some("2027-02-14"), &[], &[], d("2027-01-01"));
        assert!(e.iter().any(|x| x.contains("lighter week")), "{e:?}");
        assert!(e.iter().any(|x| x.contains("taper")), "{e:?}");
        let good = weekly_plan(&[100, 108, 116, 90, 105, 70]);
        assert!(validate(&good, "2027-01-04", "2027-02-14", Some("2027-02-14"), &[], &[], d("2027-01-01")).is_empty());
    }
    #[test]
    fn json_is_parsed_tolerantly() {
        let v = serde_json::json!([{"date":"2027-01-05","name":"Easy run","kind":"Strength","intensity":"HIGH","minutes":45.0}]);
        let r = sessions_from_json(&v).unwrap();
        assert_eq!((r[0].kind.as_str(), r[0].intensity.as_str()), ("exercise", "hard"));
        assert!(sessions_from_json(&serde_json::json!([{"date":"soon","name":"x"}])).is_err());
    }
    #[test]
    fn sessions_only_on_training_days() {
        let v = vec![s("2027-01-05", "easy", 30), s("2027-01-07", "easy", 30)]; // Tue, Thu
        assert!(validate(&v, "2027-01-04", "2027-01-10", None, &[], &[2, 4], d("2027-01-01")).is_empty());
        let e = validate(&v, "2027-01-04", "2027-01-10", None, &[], &[2, 6], d("2027-01-01"));
        assert!(e.iter().any(|x| x.contains("training days")), "{e:?}");
        assert_eq!(parse_days("6, 2,2,9,x"), vec![2, 6]);
        assert_eq!(day_list(&[1, 7]), "Monday, Sunday");
    }
    #[test]
    fn running_sessions_need_a_fitting_zone() {
        let mut v = vec![s("2027-01-05", "easy", 30)];
        v[0].zone = None;
        let e = validate(&v, "2027-01-04", "2027-01-10", None, &[], &[], d("2027-01-01"));
        assert!(e.iter().any(|x| x.contains("needs a heart-rate zone")), "{e:?}");
        v[0].zone = Some(4);
        let e = validate(&v, "2027-01-04", "2027-01-10", None, &[], &[], d("2027-01-01"));
        assert!(e.iter().any(|x| x.contains("does not fit")), "{e:?}");
        v[0].zone = Some(2);
        assert!(validate(&v, "2027-01-04", "2027-01-10", None, &[], &[], d("2027-01-01")).is_empty());
        let j = sessions_from_json(&serde_json::json!([{"date":"2027-01-05","name":"x","zone":9,"pace":"5:00/km","structure":"4x4"}])).unwrap();
        assert_eq!((j[0].zone, j[0].pace.as_str(), j[0].structure.as_str()), (None, "5:00/km", "4x4"));
    }
    #[test]
    fn week_labels() {
        assert_eq!(week_label(d("2027-01-04")), "W01");
    }
}
