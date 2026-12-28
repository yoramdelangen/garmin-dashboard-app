//! Sleep vs. feel. Each morning check-in ("how rested do you feel", 1-5) is paired by date with that night's Garmin
//! numbers. Once there are enough pairs we look for what goes with feeling rested (hours, HRV, resting HR, tags...).
//! Pure functions over JSON rows, so everything here is unit-tested and the AI never has to guess: it only reads these results.
use crate::insights::{hm, sleep_rules};
use serde::Serialize;
use serde_json::Value;

/// Pairs (check-in + synced night) needed before we claim any pattern.
pub const NEEDED: usize = 10;

pub const TAGS: [(&str, &str); 6] = [
    ("wake", "Woke in the night"),
    ("alcohol", "Alcohol"),
    ("meal", "Late meal"),
    ("screen", "Late screen time"),
    ("stress", "Stressful day"),
    ("hard", "Hard session yesterday"),
];
pub const RESTED_WORDS: [&str; 5] = ["Wrecked", "Tired", "Okay", "Rested", "Great"];
pub const LEGS: [(&str, &str); 3] = [("fresh", "Fresh legs"), ("okay", "Okay"), ("heavy", "Heavy legs")];

pub fn tag_label(key: &str) -> &str {
    TAGS.iter().find(|t| t.0 == key).map(|t| t.1).unwrap_or(key)
}
pub fn rested_word(n: i64) -> &'static str {
    RESTED_WORDS.get((n - 1).max(0) as usize).copied().unwrap_or("")
}

fn f(v: &Value, k: &str) -> Option<f64> {
    v[k].as_f64()
}
fn mean(v: &[f64]) -> Option<f64> {
    (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
}

#[derive(Serialize, Debug, Clone)]
pub struct Pair {
    pub date: String,
    pub rested: i64,
    pub legs: Option<String>,
    pub tags: Vec<String>,
    pub hours: Option<f64>,
    pub hrv: Option<f64>,
    pub rhr: Option<f64>,
    pub score: Option<f64>,
    pub battery: Option<f64>,
    /// hours of deep sleep (Garmin nights only)
    pub deep: Option<f64>,
    /// the night was typed in by hand
    pub manual: bool,
}

/// Join check-ins with the daily row of the same date (the morning you woke up).
#[cfg(test)]
pub fn pairs(daily: &[Value], checkins: &[Value]) -> Vec<Pair> {
    pairs_with(daily, checkins, &[])
}

/// Same, with the `sleep_detail` rows (stages, manual flag).
pub fn pairs_with(daily: &[Value], checkins: &[Value], details: &[Value]) -> Vec<Pair> {
    let mut out: Vec<Pair> = checkins
        .iter()
        .filter_map(|c| {
            let date = c["date"].as_str()?;
            let rested = c["rested"].as_i64()?;
            let d = daily.iter().find(|r| r["date"].as_str() == Some(date));
            let det = details.iter().find(|r| r["date"].as_str() == Some(date));
            Some(Pair {
                date: date.to_string(),
                rested,
                legs: c["legs"].as_str().map(String::from),
                tags: serde_json::from_str(c["tags"].as_str().unwrap_or("[]")).unwrap_or_default(),
                hours: d.and_then(|r| f(r, "sleep_hours")),
                hrv: d.and_then(|r| f(r, "hrv_last_night")),
                rhr: d.and_then(|r| f(r, "resting_hr")),
                score: d.and_then(|r| f(r, "sleep_score")),
                battery: d.and_then(|r| f(r, "body_battery_high")),
                deep: det.and_then(|r| f(r, "deep_s")).map(|x| x / 3600.0),
                manual: det.is_some_and(|r| r["source"].as_str() == Some("manual")),
            })
        })
        .collect();
    out.sort_by(|a, b| a.date.cmp(&b.date));
    out
}

/// Pairs that have a synced night, i.e. the ones that count.
pub fn complete(pairs: &[Pair]) -> usize {
    pairs.iter().filter(|p| p.hours.is_some()).count()
}

fn pearson(x: &[f64], y: &[f64]) -> Option<f64> {
    let n = x.len();
    if n < 5 || n != y.len() {
        return None;
    }
    let (mx, my) = (mean(x)?, mean(y)?);
    let (mut sxy, mut sxx, mut syy) = (0.0, 0.0, 0.0);
    for i in 0..n {
        let (dx, dy) = (x[i] - mx, y[i] - my);
        sxy += dx * dy;
        sxx += dx * dx;
        syy += dy * dy;
    }
    if sxx < 1e-9 || syy < 1e-9 {
        return None;
    }
    Some(sxy / (sxx * syy).sqrt())
}

#[derive(Serialize, Debug, Clone)]
pub struct Factor {
    pub label: String,
    /// 0..1
    pub strength: f64,
    /// true: more of it goes with feeling more rested
    pub positive: bool,
    pub n: usize,
}
#[derive(Serialize, Debug, Clone)]
pub struct Group {
    pub label: String,
    pub count: usize,
    /// nights you rated 4 or 5
    pub good: usize,
}
#[derive(Serialize, Debug, Clone)]
pub struct Read {
    pub n: usize,
    /// of `n`, nights typed in by hand
    pub manual: usize,
    pub needed: usize,
    pub ready: bool,
    pub headline: String,
    pub factors: Vec<Factor>,
    pub short: Option<Group>,
    pub long: Option<Group>,
}

fn numeric(pairs: &[Pair], label: &str, pick: fn(&Pair) -> Option<f64>) -> Option<Factor> {
    let (x, y): (Vec<f64>, Vec<f64>) = pairs.iter().filter_map(|p| Some((pick(p)?, p.rested as f64))).unzip();
    let r = pearson(&x, &y)?;
    Some(Factor { label: label.into(), strength: r.abs().min(1.0), positive: r > 0.0, n: x.len() })
}

fn group(pairs: &[Pair], label: &str, keep: impl Fn(f64) -> bool) -> Option<Group> {
    let hit: Vec<&Pair> = pairs.iter().filter(|p| p.hours.is_some_and(&keep)).collect();
    (hit.len() >= 2).then(|| Group { label: label.into(), count: hit.len(), good: hit.iter().filter(|p| p.rested >= 4).count() })
}

pub fn read(pairs: &[Pair]) -> Read {
    let n = complete(pairs);
    let mut factors: Vec<Factor> = [
        numeric(pairs, "Hours slept", |p| p.hours),
        numeric(pairs, "Overnight HRV", |p| p.hrv),
        numeric(pairs, "Resting HR", |p| p.rhr),
        numeric(pairs, "Sleep score", |p| p.score),
        numeric(pairs, "Body battery", |p| p.battery),
        numeric(pairs, "Deep sleep", |p| p.deep),
    ]
    .into_iter()
    .flatten()
    .collect();
    for (key, label) in TAGS {
        let with: Vec<f64> = pairs.iter().filter(|p| p.tags.iter().any(|t| t == key)).map(|p| p.rested as f64).collect();
        let without: Vec<f64> = pairs.iter().filter(|p| !p.tags.iter().any(|t| t == key)).map(|p| p.rested as f64).collect();
        if with.len() >= 3 && without.len() >= 3 {
            let (a, b) = (mean(&with).unwrap_or(0.0), mean(&without).unwrap_or(0.0));
            let eff = a - b;
            factors.push(Factor { label: label.into(), strength: (eff.abs() / 2.0).min(1.0), positive: eff > 0.0, n: with.len() });
        }
    }
    factors.sort_by(|a, b| b.strength.partial_cmp(&a.strength).unwrap_or(std::cmp::Ordering::Equal));
    let hours = factors.iter().find(|x| x.label == "Hours slept").cloned();
    factors.truncate(5);
    if let (Some(h), false) = (&hours, factors.iter().any(|x| x.label == "Hours slept")) {
        factors.push(h.clone());
    }
    let ready = n >= NEEDED;
    let headline = if !ready {
        format!("{n} of {NEEDED} check-ins so far. Keep logging for a first read.")
    } else {
        let best = factors.iter().find(|x| x.label != "Hours slept" && x.strength >= 0.4);
        match (&hours, best) {
            (Some(h), Some(o)) if h.strength < 0.3 => format!("Hours slept barely predicts how rested you feel. What goes with it most: {}.", o.label.to_lowercase_first()),
            (Some(h), _) if h.strength >= 0.4 && h.positive => "Longer nights go with feeling more rested for you.".into(),
            (Some(h), _) if h.strength >= 0.4 => "Longer nights go with feeling less rested for you, which is unusual. Worth checking what else changes on those nights.".into(),
            _ => "No clear pattern yet. More check-ins will sharpen this.".into(),
        }
    };
    Read { n, manual: pairs.iter().filter(|p| p.hours.is_some() && p.manual).count(), needed: NEEDED, ready, headline, factors, short: group(pairs, "5.5 h or less", |h| h <= 5.5), long: group(pairs, "7.5 h or more", |h| h >= 7.5) }
}

trait LowerFirst {
    fn to_lowercase_first(&self) -> String;
}
impl LowerFirst for String {
    fn to_lowercase_first(&self) -> String {
        // "Overnight HRV" -> "overnight HRV"; keep acronyms: only lower a first word that is not all caps
        let mut it = self.splitn(2, ' ');
        let first = it.next().unwrap_or("");
        let rest = it.next();
        let first = if first.chars().skip(1).any(|c| c.is_uppercase()) { first.to_string() } else { first.to_lowercase() };
        match rest {
            Some(r) => format!("{first} {r}"),
            None => first,
        }
    }
}

/// Hours between a bedtime and a wake time ("HH:MM"), across midnight. `None` when unparsable or not a plausible night (2 to 16 h).
pub fn hours_between(bed: &str, wake: &str) -> Option<f64> {
    let p = |t: &str| chrono::NaiveTime::parse_from_str(t.trim(), "%H:%M").ok();
    let (b, w) = (p(bed)?, p(wake)?);
    let mut mins = (w - b).num_minutes();
    if mins <= 0 {
        mins += 24 * 60;
    }
    let h = mins as f64 / 60.0;
    (2.0..=16.0).contains(&h).then_some(h)
}

/// True when the watch and the person disagree enough to say so.
pub fn disagree(ready: i32, rested: i64) -> bool {
    (ready < 55 && rested >= 4) || (ready >= 55 && rested <= 2)
}

/// "Together": what to do when both the numbers and the feeling are known.
pub fn together(ready: i32, rested: i64) -> (&'static str, &'static str) {
    match (ready, rested) {
        (55.., 1..=2) => ("Easier than the watch says", "You feel worse than the numbers"),
        (_, 1..=2) => ("Easy day or rest", "Numbers and feeling agree"),
        (..=54, 4..=5) => ("Easy day", "Nothing hard"),
        (75.., 4..=5) => ("Good day for quality", "Numbers and feeling agree"),
        _ => ("Normal training", "Numbers and feeling agree"),
    }
}

/// The personal note about last night. `today` is the daily row dated today (if there is one).
pub fn night_message(today: Option<&Value>, base: &[Value], checkin: Option<&Value>, nth: usize, ready: Option<i32>, stored: Option<&str>, detail: Option<&Value>) -> (String, String) {
    let rested = checkin.and_then(|c| c["rested"].as_i64());
    let hours = today.and_then(|t| f(t, "sleep_hours"));
    let base_hours: Vec<f64> = base.iter().filter_map(|r| f(r, "sleep_hours")).collect();
    match (today, hours) {
        (Some(t), Some(h)) => {
            let diff = mean(&base_hours).map(|a| h - a);
            let head = match (rested, diff) {
                (Some(r), Some(d)) if r >= 4 && d <= -0.75 => "A short night, but you feel rested. That's interesting.".to_string(),
                (Some(r), Some(d)) if r <= 2 && d >= -0.25 => "You slept long enough, but you don't feel it.".to_string(),
                _ => format!("You slept {}.", hm(h)),
            };
            let manual = detail.is_some_and(|d| d["source"].as_str() == Some("manual"));
            let mut body = stored.map(str::to_string).filter(|s| !s.is_empty()).unwrap_or_else(|| sleep_rules(t, base));
            if manual {
                body += " You logged this night by hand, so it's an estimate.";
            }
            if let Some(d) = detail.filter(|_| !manual) {
                if let (Some(deep), Some(rem)) = (f(d, "deep_s"), f(d, "rem_s")) {
                    body += &format!(" Deep sleep {}, REM {}.", hm(deep / 3600.0), hm(rem / 3600.0));
                }
            }
            if let Some(r) = rested {
                body += &format!(" You rated this morning {r} out of 5 ({}).", rested_word(r).to_lowercase());
                if ready.is_some_and(|s| disagree(s, r)) {
                    body += " Your watch and your feeling disagree, so I'm counting both.";
                }
                if nth < NEEDED {
                    body += &format!(" That's check-in {nth} of {NEEDED} for a first read on what predicts how you feel.");
                }
            }
            (head, body)
        }
        _ => {
            let bb = today.and_then(|t| f(t, "body_battery_high"));
            let rhr = today.and_then(|t| f(t, "resting_hr"));
            let base_rhr = mean(&base.iter().filter_map(|r| f(r, "resting_hr")).collect::<Vec<_>>());
            let mut clauses = vec![];
            if let Some(b) = bb {
                clauses.push(format!("body battery reached {b:.0}"));
            }
            if let (Some(r), Some(b)) = (rhr, base_rhr) {
                clauses.push(format!("your resting heart rate is {r:.0} (usual {b:.0})"));
            }
            let low = bb.is_some_and(|b| b < 50.0) || rhr.zip(base_rhr).is_some_and(|(r, b)| r - b >= 3.0);
            let head = "I don't have last night yet.".to_string();
            let body = if clauses.is_empty() {
                "Your watch hasn't passed on last night's sleep yet. Tap Sync once it has uploaded and I'll tell you how it went.".to_string()
            } else {
                format!(
                    "Your watch hasn't passed on last night's sleep yet, but {}{}. Tap Sync once it has uploaded and I'll fill in the details.",
                    clauses.join(" and "),
                    if low { ", which often goes with a short or restless night" } else { "" }
                )
            };
            (head, body)
        }
    }
}

pub struct Ctx {
    pub hours: Option<f64>,
    pub rested: Option<i64>,
    pub rhr_up: bool,
    pub battery_low: bool,
}

/// (chips for this morning, every suggestion with its category). Context-aware, no model involved.
pub fn suggestions(c: &Ctx) -> (Vec<String>, Vec<(String, &'static str)>) {
    let mut chips: Vec<String> = vec![];
    if let (Some(r), Some(h)) = (c.rested, c.hours) {
        if r >= 4 && h < 6.0 {
            chips.push(format!("Why do I feel rested after {h:.0} hours?"));
        } else if r <= 2 && h >= 7.0 {
            chips.push("Why do I feel tired after a full night?".into());
        }
    }
    if c.rhr_up {
        chips.push("Why is my resting HR up?".into());
    }
    if c.battery_low {
        chips.push("Why is my body battery low?".into());
    }
    for d in ["Show my last runs", "What should I do tomorrow?", "Is an easy 30 min run OK today?"] {
        chips.push(d.into());
    }
    let mut seen = std::collections::HashSet::new();
    chips.retain(|x| seen.insert(x.clone()));
    chips.truncate(3);

    let mut all: Vec<(String, &'static str)> = vec![];
    for t in &chips {
        let tag = if t.contains("run") { "Runs" } else if t.contains("HR") || t.contains("battery") { "Body" } else if t.contains("tomorrow") || t.contains("today") { "Plan" } else { "Sleep" };
        all.push((t.clone(), tag));
    }
    if c.hours.is_some_and(|h| h < 6.0) {
        all.push(("Why was my sleep short last night?".into(), "Sleep"));
    }
    for (t, tag) in [
        ("How did I sleep this week?", "Sleep"),
        ("Sleep vs how I felt", "Sleep"),
        ("Is my sleep affecting my runs?", "Sleep"),
        ("Show my last runs", "Runs"),
        ("How was my last run?", "Runs"),
        ("Hard vs easy this month", "Runs"),
        ("What's my fastest recent pace?", "Runs"),
        ("Why is my resting HR up?", "Body"),
        ("Why is my body battery low?", "Body"),
        ("Am I ready for a hard run?", "Plan"),
        ("Is an easy 30 min run OK today?", "Plan"),
        ("What should I do tomorrow?", "Plan"),
        ("Plan my week", "Plan"),
    ] {
        all.push((t.into(), tag));
    }
    let mut seen = std::collections::HashSet::new();
    all.retain(|(t, _)| seen.insert(t.clone()));
    (chips, all)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn day(date: &str, hours: f64, hrv: f64) -> Value {
        json!({"date": date, "sleep_hours": hours, "hrv_last_night": hrv, "resting_hr": 55.0})
    }
    fn ci(date: &str, rested: i64, tags: &[&str]) -> Value {
        json!({"date": date, "rested": rested, "legs": "okay", "tags": serde_json::to_string(tags).unwrap()})
    }

    #[test]
    fn pairs_join_by_date_and_keep_unsynced_nights() {
        let daily = vec![day("2026-12-26", 7.0, 50.0)];
        let ps = pairs(&daily, &[ci("2026-12-26", 4, &["alcohol"]), ci("2026-12-27", 3, &[])]);
        assert_eq!(ps.len(), 2);
        assert_eq!(ps[0].hours, Some(7.0));
        assert_eq!(ps[0].tags, vec!["alcohol"]);
        assert_eq!(ps[1].hours, None);
        assert_eq!(complete(&ps), 1);
    }

    #[test]
    fn not_ready_until_enough_nights() {
        let daily: Vec<Value> = (1..=4).map(|i| day(&format!("2026-12-{i:02}"), 6.0 + i as f64 * 0.3, 50.0)).collect();
        let cis: Vec<Value> = (1..=4).map(|i| ci(&format!("2026-12-{i:02}"), 3, &[])).collect();
        let r = read(&pairs(&daily, &cis));
        assert!(!r.ready);
        assert_eq!(r.n, 4);
        assert!(r.headline.contains("4 of 10"), "{}", r.headline);
    }

    #[test]
    fn hrv_not_hours_predicts_feeling() {
        // hours wander up and down, HRV tracks the rating exactly
        let hours = [4.6, 8.1, 5.2, 7.9, 6.0, 8.4, 4.9, 7.2, 5.5, 8.0, 6.6, 7.7];
        let rated = [5, 2, 4, 3, 3, 2, 5, 3, 4, 2, 3, 4];
        let daily: Vec<Value> = (0..12).map(|i| day(&format!("2026-12-{:02}", i + 1), hours[i], 40.0 + rated[i] as f64 * 6.0)).collect();
        let cis: Vec<Value> = (0..12).map(|i| ci(&format!("2026-12-{:02}", i + 1), rated[i], &[])).collect();
        let r = read(&pairs(&daily, &cis));
        assert!(r.ready);
        let hrv = r.factors.iter().find(|x| x.label == "Overnight HRV").unwrap();
        assert!(hrv.strength > 0.95 && hrv.positive, "{hrv:?}");
        assert!(r.headline.contains("barely predicts") || r.headline.contains("less rested") || r.headline.contains("Longer"), "{}", r.headline);
        // short nights where you still felt good are counted
        let short = r.short.unwrap();
        assert!(short.count >= 3 && short.good >= 2, "{short:?}");
    }

    #[test]
    fn tag_effect_needs_three_nights_each_way() {
        let daily: Vec<Value> = (0..10).map(|i| day(&format!("2026-12-{:02}", i + 1), 7.0 + (i % 3) as f64 * 0.2, 50.0 + (i % 4) as f64)).collect();
        let cis: Vec<Value> = (0..10)
            .map(|i| if i < 4 { ci(&format!("2026-12-{:02}", i + 1), 2, &["alcohol"]) } else { ci(&format!("2026-12-{:02}", i + 1), 4, &[]) })
            .collect();
        let r = read(&pairs(&daily, &cis));
        let a = r.factors.iter().find(|x| x.label == "Alcohol").expect("alcohol factor");
        assert!(!a.positive && a.strength >= 0.99, "{a:?}");
        // only two nights with a tag: no claim
        let cis2: Vec<Value> = (0..10).map(|i| ci(&format!("2026-12-{:02}", i + 1), 3, if i < 2 { &["meal"][..] } else { &[][..] })).collect();
        assert!(read(&pairs(&daily, &cis2)).factors.iter().all(|x| x.label != "Late meal"));
    }

    #[test]
    fn hours_between_crosses_midnight_and_rejects_nonsense() {
        assert_eq!(hours_between("23:30", "06:45"), Some(7.25));
        assert_eq!(hours_between("01:00", "06:00"), Some(5.0));
        assert_eq!(hours_between("07:00", "07:00"), None); // 24 h
        assert_eq!(hours_between("06:00", "06:30"), None); // 30 min
        assert_eq!(hours_between("late", "06:30"), None);
    }

    #[test]
    fn together_handles_disagreement() {
        assert!(disagree(27, 4));
        assert!(!disagree(27, 2));
        assert!(disagree(70, 1));
        assert_eq!(together(27, 4).0, "Easy day");
        assert_eq!(together(80, 5).0, "Good day for quality");
        assert_eq!(together(70, 2).0, "Easier than the watch says");
    }

    #[test]
    fn message_when_night_missing_uses_other_signals() {
        let base: Vec<Value> = (0..5).map(|i| json!({"date": format!("2026-12-{:02}", i + 1), "sleep_hours": 6.5, "resting_hr": 52.0})).collect();
        let today = json!({"date": "2026-12-28", "resting_hr": 56.0, "body_battery_high": 19.0});
        let (h, b) = night_message(Some(&today), &base, None, 0, Some(27), None, None);
        assert_eq!(h, "I don't have last night yet.");
        assert!(b.contains("body battery reached 19") && b.contains("usual 52") && b.contains("short or restless"), "{b}");
        let (_, b2) = night_message(None, &base, None, 0, None, None, None);
        assert!(b2.contains("Tap Sync"), "{b2}");
    }

    #[test]
    fn message_notes_short_night_but_rested() {
        let base: Vec<Value> = (0..5).map(|i| json!({"date": format!("2026-12-{:02}", i + 1), "sleep_hours": 6.5, "resting_hr": 52.0})).collect();
        let today = json!({"date": "2026-12-28", "sleep_hours": 5.2, "resting_hr": 56.0});
        let c = ci("2026-12-28", 4, &[]);
        let (h, b) = night_message(Some(&today), &base, Some(&c), 1, Some(27), None, None);
        assert!(h.starts_with("A short night, but you feel rested"), "{h}");
        assert!(b.contains("4 out of 5") && b.contains("disagree") && b.contains("check-in 1 of 10"), "{b}");
    }

    #[test]
    fn deep_sleep_becomes_a_factor_and_manual_nights_are_counted() {
        let hours = [4.6, 8.1, 5.2, 7.9, 6.0, 8.4, 4.9, 7.2, 5.5, 8.0, 6.6, 7.7];
        let rated = [5, 2, 4, 3, 3, 2, 5, 3, 4, 2, 3, 4];
        let daily: Vec<Value> = (0..12).map(|i| day(&format!("2026-12-{:02}", i + 1), hours[i], 50.0)).collect();
        let cis: Vec<Value> = (0..12).map(|i| ci(&format!("2026-12-{:02}", i + 1), rated[i], &[])).collect();
        let det: Vec<Value> = (0..12).map(|i| json!({"date": format!("2026-12-{:02}", i + 1), "deep_s": rated[i] as f64 * 1800.0, "source": if i < 2 { "manual" } else { "garmin" }})).collect();
        let r = read(&pairs_with(&daily, &cis, &det));
        let deep = r.factors.iter().find(|x| x.label == "Deep sleep").expect("deep factor");
        assert!(deep.strength > 0.95 && deep.positive, "{deep:?}");
        assert_eq!(r.manual, 2);
    }

    #[test]
    fn message_mentions_stages_or_manual() {
        let base: Vec<Value> = (0..5).map(|i| json!({"date": format!("2026-12-{:02}", i + 1), "sleep_hours": 6.5, "resting_hr": 52.0})).collect();
        let today = json!({"date": "2026-12-28", "sleep_hours": 6.5, "resting_hr": 52.0});
        let g = json!({"source": "garmin", "deep_s": 3900.0, "rem_s": 5400.0});
        assert!(night_message(Some(&today), &base, None, 0, None, None, Some(&g)).1.contains("Deep sleep 1 h 05, REM 1 h 30"));
        let m = json!({"source": "manual"});
        assert!(night_message(Some(&today), &base, None, 0, None, None, Some(&m)).1.contains("by hand"));
    }

    #[test]
    fn suggestions_follow_the_morning() {
        let (chips, all) = suggestions(&Ctx { hours: Some(5.2), rested: Some(4), rhr_up: false, battery_low: false });
        assert!(chips[0].contains("rested after 5 hours"), "{chips:?}");
        assert_eq!(chips.len(), 3);
        assert!(all.iter().any(|(t, tag)| t == "Show my last runs" && *tag == "Runs"));
        let mut names: Vec<&String> = all.iter().map(|(t, _)| t).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), all.len(), "no duplicates");
    }
}
