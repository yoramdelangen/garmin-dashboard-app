//! Event-driven insights: night/workout summaries, daily recommendation, goal progress and planning, zones, 4-week memory.
//! Everything works without an AI key (plain rules). With an AI key the summary text is written by the model instead.
//! The model only ever sees numbers fetched from the database here; nothing is invented.
use crate::{ai::Msg, readiness, running as ra, state::AppState};
use anyhow::Result;
use chrono::{Datelike, Duration, Local, NaiveDate};
use serde_json::{json, Value};

fn f(v: &Value, k: &str) -> Option<f64> {
    v.get(k).and_then(|x| x.as_f64())
}
fn avg(rows: &[Value], k: &str) -> Option<f64> {
    let v: Vec<f64> = rows.iter().filter_map(|r| f(r, k)).collect();
    (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
}
pub fn hm(h: f64) -> String {
    let m = (h * 60.0).round() as i64;
    format!("{} h {:02}", m / 60, m % 60)
}
pub fn fmt_time(secs: f64) -> String {
    let s = secs.round() as i64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, (s % 3600) / 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

// ---------------------------------------------------------------- summaries
pub fn sleep_rules(today: &Value, base: &[Value]) -> String {
    let mut out: Vec<String> = vec![];
    if let (Some(h), Some(b)) = (f(today, "sleep_hours"), avg(base, "sleep_hours")) {
        let d = h - b;
        out.push(format!(
            "You slept {} ({}).",
            hm(h),
            if d.abs() < 0.25 { "about your 4-week average".to_string() } else if d > 0.0 { format!("{} more than your 4-week average", hm(d)) } else { format!("{} less than your 4-week average", hm(-d)) }
        ));
    } else if let Some(h) = f(today, "sleep_hours") {
        out.push(format!("You slept {}.", hm(h)));
    }
    if let (Some(h), Some(b)) = (f(today, "hrv_last_night"), avg(base, "hrv_last_night")) {
        let p = (h - b) / b * 100.0;
        if p <= -8.0 { out.push(format!("HRV is {:.0}% under your baseline.", -p)); }
        else if p >= 8.0 { out.push(format!("HRV is {:.0}% above your baseline.", p)); }
    }
    if let (Some(h), Some(b)) = (f(today, "resting_hr"), avg(base, "resting_hr")) {
        if h - b >= 3.0 { out.push(format!("Resting heart rate is {:.0} bpm higher than usual.", h - b)); }
    }
    out.join(" ")
}

pub fn activity_rules(a: &Value, score: Option<i64>, usual: Option<f64>) -> String {
    let typ = a["type"].as_str().unwrap_or("workout");
    let name = a["name"].as_str().unwrap_or(typ);
    let mut s = format!("{name}");
    if let Some(d) = f(a, "distance_m").filter(|d| *d > 0.0) {
        s += &format!(": {:.1} km", d / 1000.0);
        if typ.contains("run") {
            if let Some(p) = ra::pace(d, f(a, "duration_s").unwrap_or(0.0)) { s += &format!(" at {}/km", ra::fmt_pace(Some(p))); }
        }
    } else if let Some(t) = f(a, "duration_s") {
        s += &format!(": {:.0} min", t / 60.0);
    }
    if let Some(h) = f(a, "avg_hr") { s += &format!(", average heart rate {h:.0}"); }
    s += ".";
    if let Some(sc) = score {
        s += &format!(" You scored it {sc}/10");
        if let Some(u) = usual { s += &format!(", your usual for this type is {u:.1}"); }
        s += ".";
    }
    s
}

/// Automatic model calls (summaries) are kept in one hidden background session: stored, never listed by default.
async fn bg_log(st: &AppState, prompt: &str, reply: &str) {
    let id = match st.db.setting_get("bg_session").await.ok().flatten().and_then(|v| v.parse::<i64>().ok()) {
        Some(id) => id,
        None => match st.db.session_new("Summaries", true).await {
            Ok(id) => { st.db.setting_put("bg_session", &id.to_string()).await.ok(); id }
            Err(_) => return,
        },
    };
    st.db.session_log(id, "user", prompt).await.ok();
    st.db.session_log(id, "assistant", reply).await.ok();
}

pub async fn after_sync(st: &AppState) -> Result<()> {
    let (nights, acts) = st.db.summaries_missing().await?;
    let history = st.db.recent_daily(35).await?;
    for date in nights {
        let Some(today) = history.iter().find(|r| r["date"].as_str() == Some(&date)) else { continue };
        let base: Vec<Value> = history.iter().filter(|r| r["date"].as_str() != Some(&date)).cloned().collect();
        let mut text = sleep_rules(today, &base);
        let mut source = "rules";
        if let Some(llm) = st.summary_llm() {
            let facts = json!({"night": today, "four_week_avg": {"sleep_hours": avg(&base, "sleep_hours"), "hrv": avg(&base, "hrv_last_night"), "resting_hr": avg(&base, "resting_hr")}});
            let sys = "You write a short morning note for ONE athlete. Max 2 sentences. Mention only what is valuable or unusual, using ONLY the numbers given. No greeting, no advice list.";
            if let Ok(r) = llm.complete(sys, &[Msg::User(facts.to_string())], &[]).await {
                if !r.text.trim().is_empty() { text = r.text.trim().to_string(); source = "ai"; bg_log(st, &facts.to_string(), &text).await; }
            }
        }
        if !text.is_empty() {
            st.db.summary_put("sleep", &date, &text, source).await?;
            st.notify("summary", "Last night", &text, "/sleep").await?;
        }
    }
    for id in acts {
        let Some(a) = st.db.activity_by_id(id).await? else { continue };
        let score = st.db.score_of(id).await?.and_then(|s| s["score"].as_i64());
        let usual = st.db.avg_score_for_type(a["type"].as_str().unwrap_or("")).await?;
        let mut text = activity_rules(&a, score, usual);
        let mut source = "rules";
        if let Some(llm) = st.summary_llm() {
            let sys = "You write a short reflection on ONE workout for the athlete who did it. Max 2 sentences, using ONLY the numbers given. Say how it went versus the usual if a score or usual is given.";
            let facts = json!({"activity": a, "your_score": score, "your_usual_score_for_type": usual});
            if let Ok(r) = llm.complete(sys, &[Msg::User(facts.to_string())], &[]).await {
                if !r.text.trim().is_empty() { text = r.text.trim().to_string(); source = "ai"; bg_log(st, &facts.to_string(), &text).await; }
            }
        }
        st.db.summary_put("activity", &id.to_string(), &text, source).await?;
        st.notify("reflection", a["name"].as_str().unwrap_or("Workout"), &text, &format!("/activity/{id}")).await?;
    }
    match_planned(st).await?;
    replan_triggers(st).await?;
    ensure_recommendation(st).await?;
    Ok(())
}

// ---------------------------------------------------------------- recommendation
const HARD: [&str; 6] = ["interval", "tempo", "hill", "threshold", "race", "long"];

/// If today's planned workout looks too hard for how you are today, propose an easier one. Never changes anything itself.
pub async fn ensure_recommendation(st: &AppState) -> Result<()> {
    let today = Local::now().date_naive();
    let ds = today.to_string();
    if st.db.rec_has_for(&ds).await? { return Ok(()); }
    let wd = today.weekday().number_from_monday() as i64;
    let slots: Vec<Value> = match planned_for(st, today).await? {
        Some(p) => p.into_iter().filter(|x| x["status"] == "planned").map(|mut x| { let hard = x["intensity"] == "hard"; if hard { let n = format!("{} (hard)", x["name"].as_str().unwrap_or("")); x["name"] = json!(n); } x["weekday"] = json!(wd); x }).collect(),
        None => st.db.week_slots().await?,
    };
    let Some(planned) = slots.iter().find(|s| s["weekday"].as_i64() == Some(wd) && (s["intensity"] == "hard" || HARD.iter().any(|h| s["name"].as_str().unwrap_or("").to_lowercase().contains(h)))) else { return Ok(()) };
    let daily = st.db.recent_daily(15).await?;
    let ready = readiness::compute(&daily);
    let injuries: Vec<Value> = st.db.events(true).await?.into_iter().filter(|e| e["kind"] == "injury").collect();
    let mut reasons: Vec<String> = vec![];
    if let Some(r) = &ready { if r.score < 60 { reasons.push(format!("Readiness is {} ({}).", r.score, r.label.to_lowercase())); reasons.extend(r.reasons.iter().take(2).cloned()); } }
    for i in &injuries {
        if i["severity"].as_i64().unwrap_or(1) >= 2 || i["phase"].as_str() == Some("acute") {
            reasons.push(format!("{} injury ({}): {} of 5 pain-free workouts so far.", i["body_part"].as_str().unwrap_or("body"), i["title"].as_str().unwrap_or(""), st.db.pain_free_streak(i["id"].as_i64().unwrap_or(0)).await?));
        }
    }
    if reasons.is_empty() { return Ok(()); }
    let from = planned["name"].as_str().unwrap_or("Workout").to_string();
    let minutes = planned["minutes"].as_i64().unwrap_or(45).min(40).max(30);
    let to = format!("Easy run, {minutes} min, zone 2");
    let id = st.db.rec_add(&ds, &format!("Swap {from} for an easy run"), "Nothing changes until you approve.", &from, &to, &reasons, "rules").await?;
    st.notify("recommendation", "Recommendation", &format!("Swap {from} for an easy run today?"), &format!("/recommendation/{id}")).await?;
    Ok(())
}

// ---------------------------------------------------------------- zones
pub fn zones_from_max(max: i64) -> Vec<(i64, i64)> {
    let p = [(50, 60), (60, 70), (70, 80), (80, 90), (90, 100)];
    p.iter().map(|(a, b)| ((max as f64 * *a as f64 / 100.0).round() as i64, (max as f64 * *b as f64 / 100.0).round() as i64)).collect()
}
/// Garmin's default zones, as percentages of lactate-threshold heart rate (Z1 64-75, Z2 76-85, Z3 86-97, Z4 98-102, Z5 above 103).
/// Z5 ends at max HR when that is known and above the threshold, else at 115% of it.
pub fn zones_from_lthr(lthr: i64, max: i64) -> Vec<(i64, i64)> {
    let bpm = |p: f64| (lthr as f64 * p / 100.0).round() as i64;
    let top = if max > lthr { max } else { bpm(115.0) };
    vec![(bpm(64.0), bpm(75.0)), (bpm(76.0), bpm(85.0)), (bpm(86.0), bpm(97.0)), (bpm(98.0), bpm(102.0)), (bpm(103.0), top)]
}
/// Threshold HR the athlete typed in (0 = none).
pub async fn lthr_manual(st: &AppState) -> i64 {
    match st.db.setting_get("lthr").await { Ok(Some(v)) => v.parse().unwrap_or(0), _ => 0 }
}
/// Newest lactate-threshold HR that Garmin put on an activity, with its date.
pub async fn lthr_garmin(st: &AppState) -> Option<(i64, String)> {
    let (v, d) = st.db.activity_field_latest("lactateThresholdBpm").await.ok().flatten()?;
    (80.0..230.0).contains(&v).then(|| (v.round() as i64, d))
}
/// Threshold HR in use: the typed value, else the one synced from Garmin, else 0.
pub async fn lthr(st: &AppState) -> i64 {
    let m = lthr_manual(st).await;
    if m > 0 { m } else { lthr_garmin(st).await.map(|x| x.0).unwrap_or(0) }
}
pub async fn max_hr(st: &AppState) -> i64 {
    if let Ok(Some(v)) = st.db.setting_get("max_hr").await { if let Ok(n) = v.parse() { return n; } }
    let since = (Local::now().date_naive() - Duration::days(365)).to_string();
    st.db.runs_since(&since).await.unwrap_or_default().iter().filter_map(|r| f(r, "max_hr")).fold(0.0_f64, f64::max).round().max(0.0) as i64
}

// ---------------------------------------------------------------- goals
pub fn riegel(time_s: f64, from_m: f64, to_m: f64) -> f64 {
    time_s * (to_m / from_m).powf(1.06)
}

/// Best estimated finish time (seconds) for `dist_km`, from recent runs.
pub async fn best_estimate(st: &AppState, dist_km: f64) -> Option<f64> {
    let acts = st.db.recent_activities(500).await.ok()?;
    acts.iter()
        .filter(|a| a["type"].as_str().unwrap_or("").contains("run"))
        .filter_map(|a| {
            let d = f(a, "distance_m")?;
            let t = f(a, "duration_s")?;
            (d >= dist_km * 1000.0 * 0.8 && t > 0.0).then(|| riegel(t, d, dist_km * 1000.0))
        })
        .fold(None, |m: Option<f64>, x| Some(m.map_or(x, |y| y.min(x))))
}

pub async fn aim_view(st: &AppState, a: &Value) -> Value {
    let kind = a["kind"].as_str().unwrap_or("");
    let target = f(a, "target").unwrap_or(0.0);
    let extra = a["extra"].as_str().unwrap_or("");
    let deadline = a["deadline"].as_str().map(String::from);
    let (mut sub, mut pct, mut status, mut ok) = (String::from("No data yet"), 0.0_f64, "No data".to_string(), true);
    match kind {
        "race" => {
            let km: f64 = extra.parse().unwrap_or(10.0);
            if let Some(cur) = best_estimate(st, km).await {
                pct = (target / cur * 100.0).min(100.0);
                sub = format!("Now about {} · target {}", fmt_time(cur), fmt_time(target));
                (status, ok) = if cur <= target { ("Reached".into(), true) } else if pct >= 90.0 { ("Close".into(), true) } else { ("Building".into(), pct >= 70.0) };
            }
        }
        "weight" => {
            if let Ok(Some(kg)) = st.db.weight_latest().await {
                pct = if kg <= target { 100.0 } else { (target / kg * 100.0).min(100.0) };
                sub = format!("Now {kg:.1} kg · target {target:.1} kg");
                (status, ok) = if kg <= target { ("Reached".into(), true) } else { ("Building".into(), pct >= 90.0) };
            } else { sub = "Add a weigh-in on the Goals page".into(); }
        }
        "daily" => {
            let rows = st.db.recent_daily(2).await.unwrap_or_default();
            let today_v = rows.last().and_then(|r| f(r, extra)).unwrap_or(0.0);
            pct = (today_v / target * 100.0).min(100.0);
            sub = format!("Latest day {today_v:.0} · target {target:.0} a day");
            (status, ok) = (if pct >= 100.0 { "Done today".into() } else { "Daily".into() }, true);
        }
        "zone2" => {
            let since = (Local::now().date_naive() - Duration::days(30)).to_string();
            let runs = st.db.runs_since(&since).await.unwrap_or_default();
            let (z2, tot): (f64, f64) = runs.iter().fold((0.0, 0.0), |(a, b), r| (a + f(r, "z2").unwrap_or(0.0), b + (1..=5).map(|i| f(r, &format!("z{i}")).unwrap_or(0.0)).sum::<f64>()));
            if tot > 0.0 { let cur = z2 / tot * 100.0; pct = (cur / target * 100.0).min(100.0); sub = format!("Zone 2 share {cur:.0}% over 30 days · target {target:.0}%"); status = if cur >= target { "Reached".into() } else { "Building".into() }; }
        }
        _ => {}
    }
    if let Some(d) = &deadline { if let Ok(dd) = NaiveDate::parse_from_str(d, "%Y-%m-%d") { let left = (dd - Local::now().date_naive()).num_days(); sub += &format!(" · {left} days left"); if left < 0 && status != "Reached" { status = "Past date".into(); ok = false; } } }
    json!({"id": a["id"], "name": a["name"], "kind": kind, "sub": sub, "pct": pct.round(), "status": status, "ok": ok})
}

/// What is realistic in `weeks`? About 0.7% faster per week, capped at 8%; slower while an injury is open.
pub struct PlanOut { pub current: Option<f64>, pub achievable: Option<f64>, pub weeks_needed: Option<i64>, pub conflict: Option<String> }
pub async fn plan_race(st: &AppState, dist_km: f64, target_s: f64, weeks: i64) -> PlanOut {
    let injuries: Vec<Value> = st.db.events(true).await.unwrap_or_default().into_iter().filter(|e| e["kind"] == "injury").collect();
    let worst = injuries.iter().filter_map(|e| e["severity"].as_i64()).max().unwrap_or(0);
    let factor = match worst { 0 => 1.0, 1 => 0.7, 2 => 0.4, _ => 0.2 };
    let rate = 0.007 * factor;
    let current = best_estimate(st, dist_km).await;
    let achievable = current.map(|c| c * (1.0 - (rate * weeks as f64).min(0.08)));
    let weeks_needed = current.map(|c| if c <= target_s { 0 } else { (((c - target_s) / c) / rate).ceil() as i64 });
    let conflict = injuries.first().map(|e| format!("Your {} is still open ({}). Hard speed work now could set it back. Consider a later date, or start with base running.", e["title"].as_str().unwrap_or("injury").to_lowercase(), ["", "mild", "moderate", "severe"][e["severity"].as_i64().unwrap_or(1).clamp(0, 3) as usize]));
    PlanOut { current, achievable, weeks_needed, conflict }
}

// ---------------------------------------------------------------- 4-week memory (derived, raw numbers)
pub async fn memory_weeks(st: &AppState) -> Result<Vec<Value>> {
    let today = Local::now().date_naive();
    let daily = st.db.recent_daily(28).await?;
    let acts = st.db.recent_activities(300).await?;
    let mut out = vec![];
    for w in 0..4 {
        let to = today - Duration::days(7 * w);
        let from = to - Duration::days(6);
        let in_week = |s: &str| NaiveDate::parse_from_str(&s[..s.len().min(10)], "%Y-%m-%d").map(|d| d >= from && d <= to).unwrap_or(false);
        let d: Vec<Value> = daily.iter().filter(|r| r["date"].as_str().map(in_week).unwrap_or(false)).cloned().collect();
        let a: Vec<&Value> = acts.iter().filter(|r| r["start"].as_str().map(in_week).unwrap_or(false)).collect();
        let km: f64 = a.iter().filter_map(|r| f(r, "distance_m")).sum::<f64>() / 1000.0;
        let mins: f64 = a.iter().filter_map(|r| f(r, "duration_s")).sum::<f64>() / 60.0;
        out.push(json!({"week": from.format("%-d %b").to_string(), "sleep_h": avg(&d, "sleep_hours"), "hrv": avg(&d, "hrv_last_night"), "rhr": avg(&d, "resting_hr"), "steps": avg(&d, "steps"), "activities": a.len(), "km": km, "minutes": mins}));
    }
    Ok(out)
}

pub async fn seed_exercises(st: &AppState) -> Result<()> {
    if st.db.exercise_count().await? > 0 { return Ok(()); }
    for (n, m, e, s) in [
        ("Goblet squat", "quads, glutes, core", "dumbbell", "Hold the weight at your chest.\nFeet shoulder width, toes slightly out.\nSit down between your hips, chest up.\nDrive through your heels to stand."),
        ("Romanian deadlift", "hamstrings, glutes", "barbell or dumbbells", "Soft knees, weight close to your legs.\nHinge at the hips, back flat.\nLower to mid-shin.\nSqueeze the glutes to stand."),
        ("Split squat", "quads, glutes", "bodyweight", "Step into a long stance.\nLower the back knee toward the floor.\nKeep the front heel down.\nPush up and repeat, then switch."),
        ("Calf raise, slow", "calves", "bodyweight", "Stand on the edge of a step.\nRise for 2 seconds.\nPause at the top.\nLower for 3 seconds."),
        ("Plank", "core", "bodyweight", "Elbows under shoulders.\nBody in one line.\nBrace your stomach, breathe.\nHold 30 to 60 seconds."),
        ("Glute bridge", "glutes, hamstrings", "bodyweight", "Lie on your back, knees bent.\nPush through your heels.\nLift hips until body is straight.\nLower slowly."),
        ("Single-leg balance", "ankles, hips", "bodyweight", "Stand on one leg.\nSoft knee, eyes forward.\nHold 30 seconds.\nSwitch legs."),
        ("Dead bug", "core", "bodyweight", "Lie on your back, arms up, knees at 90 degrees.\nLower opposite arm and leg.\nKeep your lower back on the floor.\nAlternate sides."),
    ] { st.db.exercise_upsert(n, m, e, s, None).await?; }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zones_split_max_hr_in_five_bands() {
        let z = zones_from_max(188);
        assert_eq!(z.len(), 5);
        assert_eq!(z[0], (94, 113));
        assert_eq!(z[4], (169, 188));
        assert!(z.windows(2).all(|w| w[0].1 == w[1].0));
    }
    #[test]
    fn zones_follow_garmin_threshold_percentages() {
        let z = zones_from_lthr(170, 188);
        assert_eq!(z, vec![(109, 128), (129, 145), (146, 165), (167, 173), (175, 188)]);
        assert_eq!(zones_from_lthr(170, 0)[4], (175, 196));
    }
    #[test]
    fn riegel_scales_time_with_distance() {
        let half = riegel(45.0 * 60.0, 10_000.0, 21_097.0);
        assert!(half > 5700.0 && half < 6200.0, "{half}");
    }
    #[test]
    fn times_format_and_hours_format() {
        assert_eq!(fmt_time(2700.0), "45:00");
        assert_eq!(fmt_time(6300.0), "1:45:00");
        assert_eq!(hm(7.2), "7 h 12");
    }
    #[test]
    fn sleep_text_mentions_short_sleep_and_low_hrv() {
        let today = json!({"sleep_hours": 6.0, "hrv_last_night": 40.0, "resting_hr": 58.0});
        let base: Vec<Value> = (0..10).map(|_| json!({"sleep_hours": 7.5, "hrv_last_night": 52.0, "resting_hr": 52.0})).collect();
        let t = sleep_rules(&today, &base);
        assert!(t.contains("less than your 4-week average"), "{t}");
        assert!(t.contains("HRV is"), "{t}");
        assert!(t.contains("Resting heart rate"), "{t}");
    }
    #[test]
    fn activity_text_uses_score_and_usual() {
        let a = json!({"type": "running", "name": "Easy run", "distance_m": 8200.0, "duration_s": 2700.0, "avg_hr": 142.0});
        let t = activity_rules(&a, Some(7), Some(6.5));
        assert!(t.contains("8.2 km") && t.contains("/km") && t.contains("7/10") && t.contains("6.5"), "{t}");
    }
}

// ---------------------------------------------------------------- dated plan
/// Sessions planned for `date` when an active dated plan covers that day (an empty list = a rest day in the plan).
/// `None` = no plan covers the day, so the weekly schedule applies.
pub async fn planned_for(st: &AppState, date: NaiveDate) -> Result<Option<Vec<Value>>> {
    let Some(p) = st.db.plan_active().await? else { return Ok(None) };
    let (Some(s), Some(e)) = (p["start_date"].as_str().and_then(crate::plan::pd), p["end_date"].as_str().and_then(crate::plan::pd)) else { return Ok(None) };
    if date < s || date > e {
        return Ok(None);
    }
    let ds = date.to_string();
    Ok(Some(st.db.plan_sessions_between(&ds, &ds).await?))
}

fn type_fits(kind: &str, ty: &str) -> bool {
    let t = ty.to_lowercase();
    match kind {
        "running" => t.contains("run"),
        "mobility" => ["yoga", "pilates", "stretch", "mobility"].iter().any(|k| t.contains(k)),
        _ => ["strength", "training", "gym", "fitness", "cardio", "hiit"].iter().any(|k| t.contains(k)),
    }
}

/// Links Garmin activities to open planned sessions of the same day and kind; earlier open sessions become skipped.
pub async fn match_planned(st: &AppState) -> Result<()> {
    let today = Local::now().date_naive();
    let open = st.db.planned_open_until(&today.to_string()).await?;
    if open.is_empty() { return Ok(()); }
    let acts = st.db.recent_activities(60).await?;
    let mut used: Vec<i64> = vec![];
    for o in open {
        let id = o["id"].as_i64().unwrap_or(0);
        let date = o["date"].as_str().unwrap_or("").to_string();
        let kind = o["kind"].as_str().unwrap_or("running").to_string();
        let hit = acts.iter().find(|a| {
            a["start"].as_str().is_some_and(|s| s.starts_with(&date))
                && a["garmin_id"].as_i64().is_some_and(|g| !used.contains(&g))
                && type_fits(&kind, a["type"].as_str().unwrap_or(""))
        });
        if let Some(a) = hit {
            let g = a["garmin_id"].as_i64().unwrap_or(0);
            used.push(g);
            st.db.planned_set(id, "done", Some(g.to_string())).await?;
        } else if date.as_str() < today.to_string().as_str() {
            st.db.planned_set(id, "skipped", None).await?;
        }
    }
    Ok(())
}

/// Deterministic checks that suggest adjusting the plan. They only create a suggestion (at most once per situation and week);
/// the athlete decides, then the coach proposes, then the athlete approves again.
pub async fn replan_triggers(st: &AppState) -> Result<()> {
    let today = Local::now().date_naive();
    let Some(plan) = st.db.plan_active().await? else { return Ok(()) };
    let pid = plan["id"].as_i64().unwrap_or(0);
    let ahead = st.db.plan_sessions_between(&(today + Duration::days(1)).to_string(), &(today + Duration::days(7)).to_string()).await?;
    if ahead.is_empty() { return Ok(()); }
    let from = (today + Duration::days(1)).to_string();
    let daily = st.db.recent_daily(15).await?;
    let mut found: Vec<(String, &str, String)> = vec![];
    // 1. three short nights in a row
    let nights: Vec<&Value> = daily.iter().rev().filter(|r| r["sleep_hours"].as_f64().is_some()).take(3).collect();
    if nights.len() == 3 && nights.iter().all(|r| r["sleep_hours"].as_f64().unwrap_or(9.0) < 6.0) {
        let hrs: Vec<String> = nights.iter().rev().map(|r| hm(r["sleep_hours"].as_f64().unwrap_or(0.0))).collect();
        found.push((format!("sleep:{}", nights[0]["date"].as_str().unwrap_or("")), "sleep", format!("Three short nights in a row ({}).", hrs.join(", "))));
    }
    // 2. low readiness three days running
    if daily.len() >= 8 {
        let scores: Vec<i64> = (0..3).filter_map(|k| readiness::compute(&daily[..daily.len() - k]).map(|r| r.score as i64)).collect();
        if scores.len() == 3 && scores.iter().all(|s| *s < 55) {
            found.push((format!("readiness:{}", daily.last().and_then(|r| r["date"].as_str()).unwrap_or("")), "readiness", format!("Readiness has been low for three days ({}).", scores.iter().rev().map(|s| s.to_string()).collect::<Vec<_>>().join(", "))));
        }
    }
    // 3. a new or serious injury
    for e in st.db.events(true).await? {
        if e["kind"] == "injury" && (e["severity"].as_i64().unwrap_or(1) >= 2 || e["phase"].as_str() == Some("acute")) {
            let started = e["start_date"].as_str().and_then(crate::plan::pd);
            if started.is_some_and(|d| (today - d).num_days() <= 3) {
                found.push((format!("injury:{}", e["id"]), "injury", format!("New injury logged: {} ({}).", e["title"].as_str().unwrap_or(""), e["body_part"].as_str().unwrap_or("body"))));
            }
        }
    }
    // 4. two or more skipped sessions this week
    let week: Vec<Value> = st.db.plan_sessions(pid).await?;
    let skipped: Vec<&Value> = week.iter().filter(|x| x["status"] == "skipped" && x["date"].as_str().and_then(crate::plan::pd).is_some_and(|d| (today - d).num_days() <= 7)).collect();
    if skipped.len() >= 2 {
        found.push((format!("missed:{}", skipped.iter().filter_map(|x| x["date"].as_str()).max().unwrap_or("")), "missed", format!("{} planned sessions were missed in the past week.", skipped.len())));
    }
    for (key, trigger, reason) in found {
        if st.db.nudge_add(&key, trigger, pid, &reason, &from, 7).await?.is_some() {
            st.notify("recommendation", "Consider adjusting your plan", &format!("{reason} Want the coach to propose an easier week?"), "/training").await?;
        }
    }
    Ok(())
}
