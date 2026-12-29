//! Tools that let the coach add goals and schedule workouts when the athlete asks for it.
//! Only the app's own coach gets these (see `OUTSIDE_TOOLS`: outside MCP clients cannot write).
use crate::state::AppState;
use anyhow::{bail, Result};
use serde_json::{json, Value};

/// A number or a text from the model, as text ("45:00", "sub 45", 10000).
fn text_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}
fn same(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

pub async fn add_goal(st: &AppState, a: &Value) -> Result<Value> {
    let kind = a["kind"].as_str().unwrap_or("");
    if !["race", "weight", "daily", "zone2"].contains(&kind) {
        bail!("kind must be race, weight, daily or zone2");
    }
    let extra = match kind {
        "race" => text_of(&a["distance_km"]),
        "daily" => a["metric"].as_str().filter(|m| !m.trim().is_empty()).unwrap_or("steps").trim().to_string(),
        _ => String::new(),
    };
    if kind == "race" && extra.parse::<f64>().map_or(true, |d| d <= 0.0) {
        bail!("race goals need distance_km (a number, e.g. 10 or 21.1)");
    }
    let raw = text_of(&a["target"]);
    let hint = match kind {
        "race" => "a finishing time such as \"45:00\" or \"1:45:00\"",
        "weight" => "a weight in kg such as 75",
        "daily" => "a number per day such as 10000",
        _ => "a percentage such as 70",
    };
    let Some(target) = crate::web::parse_target(kind, &extra, &raw).filter(|t| t.is_finite() && *t > 0.0) else {
        bail!("the target is not valid: give {hint}");
    };
    let deadline = a["deadline"].as_str().and_then(crate::web::parse_date).map(|d| d.to_string()).unwrap_or_default();
    let name = a["name"].as_str().map(|n| crate::web::clean(n, 60)).filter(|n| !n.is_empty()).unwrap_or_else(|| match kind {
        "race" => format!("{extra} km in {}", crate::insights::fmt_time(target)),
        "weight" => format!("Weight under {} kg", if target.fract() == 0.0 { format!("{target:.0}") } else { format!("{target:.1}") }),
        "daily" => format!("{target:.0} {extra} a day"),
        _ => format!("{target:.0}% in zone 2"),
    });
    for g in st.db.aims().await? {
        if g["kind"] == kind && g["extra"].as_str().unwrap_or("") == extra && same(g["target"].as_f64().unwrap_or(0.0), target) && g["deadline"].as_str().unwrap_or("") == deadline {
            return Ok(json!({"added": false, "reason": "the same goal already exists", "id": g["id"], "name": g["name"]}));
        }
    }
    st.db.aim_add(&name, kind, target, &extra, &deadline).await?;
    let id = st.db.aims().await?.last().map(|g| g["id"].clone()).unwrap_or(Value::Null);
    Ok(json!({"added": true, "id": id, "name": name, "kind": kind, "target": target, "deadline": if deadline.is_empty() { Value::Null } else { json!(deadline) }}))
}

pub async fn finish_goal(st: &AppState, a: &Value) -> Result<Value> {
    let Some(id) = a["id"].as_i64() else { bail!("id is required (from get_aims)") };
    let Some(g) = st.db.aims().await?.into_iter().find(|g| g["id"].as_i64() == Some(id)) else { bail!("no open goal with that id") };
    st.db.aim_done(id).await?;
    Ok(json!({"finished": true, "name": g["name"]}))
}

fn weekday_of(v: &Value) -> Option<i64> {
    if let Some(n) = v.as_i64() {
        return (1..=7).contains(&n).then_some(n);
    }
    let s = v.as_str()?.trim().to_lowercase();
    if let Ok(n) = s.parse::<i64>() {
        return (1..=7).contains(&n).then_some(n);
    }
    ["mon", "tue", "wed", "thu", "fri", "sat", "sun"].iter().position(|d| s.starts_with(d)).map(|i| i as i64 + 1)
}
fn workout_kind(s: &str) -> &'static str {
    match s.trim().to_lowercase().as_str() {
        "exercise" | "exercises" | "strength" | "gym" | "weights" => "exercise",
        "mobility" | "stretch" | "yoga" => "mobility",
        _ => "running",
    }
}

/// Puts workouts on the weekly schedule (creating the schedule and the workouts when they do not exist yet).
pub async fn add_to_schedule(st: &AppState, a: &Value) -> Result<Value> {
    let Some(slots) = a["slots"].as_array().filter(|s| !s.is_empty()) else { bail!("slots must be a list with at least one entry") };
    if slots.len() > 21 {
        bail!("at most 21 slots per call");
    }
    let sched_name = a["schedule_name"].as_str().map(|n| crate::web::clean(n, 60)).filter(|n| !n.is_empty()).unwrap_or_else(|| "Training".into());
    // Validate everything first so a bad entry changes nothing.
    let mut todo = vec![];
    for (i, s) in slots.iter().enumerate() {
        let Some(day) = weekday_of(&s["weekday"]) else { bail!("slot {}: weekday must be 1 (Mon) to 7 (Sun) or a day name", i + 1) };
        let name = crate::web::clean(s["workout_name"].as_str().unwrap_or(""), 60);
        if name.is_empty() {
            bail!("slot {}: workout_name is required", i + 1);
        }
        let minutes = s["minutes"].as_i64().filter(|m| (1..=600).contains(m));
        let details: String = s["details"].as_str().unwrap_or("").trim().chars().take(2000).collect();
        todo.push((day, name, workout_kind(s["kind"].as_str().unwrap_or("running")), minutes, details));
    }
    let schedule_kind = if todo.iter().all(|t| t.2 != "running") { "exercise" } else { "running" };
    let schedule_id = match st.db.schedules().await?.into_iter().find(|s| s["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(&sched_name))) {
        Some(s) => s["id"].as_i64().unwrap_or(0),
        None => st.db.schedule_add(&sched_name, schedule_kind).await?,
    };
    let mut done = vec![];
    for (day, name, kind, minutes, details) in todo {
        let existing = st.db.workouts().await?.into_iter().find(|w| w["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(&name)));
        let (workout_id, created) = match existing {
            Some(w) => (w["id"].as_i64().unwrap_or(0), false),
            None => (st.db.workout_add(&name, kind, minutes, &details).await?, true),
        };
        let already = st.db.week_slots().await?.into_iter().any(|s| s["workout_id"].as_i64() == Some(workout_id) && s["weekday"].as_i64() == Some(day) && s["schedule"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(&sched_name)));
        if already {
            done.push(json!({"weekday": day, "workout": name, "added": false, "reason": "already on the schedule"}));
            continue;
        }
        st.db.slot_add(schedule_id, workout_id, day).await?;
        let slot_id = st.db.week_slots().await?.into_iter().filter(|s| s["workout_id"].as_i64() == Some(workout_id) && s["weekday"].as_i64() == Some(day)).filter_map(|s| s["id"].as_i64()).max();
        done.push(json!({"weekday": day, "workout": name, "added": true, "slot_id": slot_id, "new_workout": created}));
    }
    Ok(json!({"schedule": sched_name, "slots": done}))
}

pub async fn remove_from_schedule(st: &AppState, a: &Value) -> Result<Value> {
    let Some(id) = a["slot_id"].as_i64() else { bail!("slot_id is required (the id from get_schedule)") };
    let Some(s) = st.db.week_slots().await?.into_iter().find(|s| s["id"].as_i64() == Some(id)) else { bail!("no schedule slot with that id") };
    st.db.slot_del(id).await?;
    Ok(json!({"removed": true, "weekday": s["weekday"], "workout": s["name"]}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn days_and_kinds_are_read_forgivingly() {
        assert_eq!(weekday_of(&json!(1)), Some(1));
        assert_eq!(weekday_of(&json!("Sunday")), Some(7));
        assert_eq!(weekday_of(&json!("wed")), Some(3));
        assert_eq!(weekday_of(&json!("3")), Some(3));
        assert_eq!(weekday_of(&json!(0)), None);
        assert_eq!(weekday_of(&json!("someday")), None);
        assert_eq!(workout_kind("Strength"), "exercise");
        assert_eq!(workout_kind("yoga"), "mobility");
        assert_eq!(workout_kind("tempo"), "running");
        assert_eq!(text_of(&json!(10000)), "10000");
        assert_eq!(text_of(&json!(" 45:00 ")), "45:00");
    }
}
