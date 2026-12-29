//! Redesign pages, part 2: schedules, library, exercises, goals + planner, zones, gear, events/injuries, chat sessions, MCP.
use super::pages::{aim_card, header, maybe_close, num, parse_date, pill, row, s, today};
use super::{views::layout, Res};
use crate::{coach, insights as ins, state::Shared};
use axum::{
    extract::{Form, Path, Query, State},
    http::{header as h, HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    Json,
};
use maud::{html, Markup};
use serde::Deserialize;
use serde_json::{json, Value};

const DAYS: [&str; 8] = ["", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
pub(crate) fn clean(t: &str, max: usize) -> String {
    t.trim().chars().filter(|c| !c.is_control()).take(max).collect()
}
fn int(t: &str, d: i64) -> i64 {
    t.trim().parse().unwrap_or(d)
}
fn flt(t: &str, d: f64) -> f64 {
    t.trim().replace(',', ".").parse().unwrap_or(d)
}
fn date_or_today(t: &str) -> String {
    parse_date(t.trim()).unwrap_or_else(today).to_string()
}
/// "1:45:00", "45:00" or plain seconds.
pub fn parse_time(t: &str) -> Option<f64> {
    let parts: Vec<f64> = t.trim().split(':').map(|p| p.trim().parse::<f64>()).collect::<Result<_, _>>().ok()?;
    let secs = match parts.as_slice() { [s] => *s, [m, s] => m * 60.0 + s, [h, m, s] => h * 3600.0 + m * 60.0 + s, _ => return None };
    (secs > 0.0).then_some(secs)
}

// ------------------------------------------------------------------ schedule + library
/// The weekly routine (used on days no dated plan covers). Shown inside the Training page.
pub(super) async fn routine(st: &Shared) -> anyhow::Result<Markup> {
    let slots = st.db.week_slots().await?;
    let schedules = st.db.schedules().await?;
    let workouts = st.db.workouts().await?;
    let wd = chrono::Datelike::weekday(&today()).number_from_monday() as i64;
    Ok(html! {
        div.legend { span { i style="background:var(--acc)" {} "Running" } span { i style="background:#E0A93B" {} "Exercises" } }
        div.days {
            @for d in 1..=7_i64 {
                @let day: Vec<&Value> = slots.iter().filter(|x| x["weekday"].as_i64() == Some(d)).collect();
                @if day.is_empty() {
                    div.item style=(if d == wd { "border-color:var(--acc)" } else { "" }) { span.d { (&DAYS[d as usize][..3]) } span.dot.rest {} div.grow { span.muted { "Rest" } } }
                }
                @for x in day {
                    div.item style=(if d == wd { "border-color:var(--acc)" } else { "" }) {
                        span.d { (&DAYS[d as usize][..3]) }
                        span class=(if s(x, "kind") == "running" { "dot" } else { "dot ex" }) {}
                        a.grow href=(format!("/workout/{}", x["workout_id"])) style="color:inherit;text-decoration:none" { b { (s(x, "name")) } span.muted { (s(x, "schedule")) @if let Some(m) = x["minutes"].as_i64() { " · " (m) " min" } } }
                        form method="post" action=(format!("/schedule/slot/{}/delete", x["id"])) { button.btn.ghost aria-label="Remove from schedule" style="min-height:36px;padding:0 12px" { "Remove" } }
                    }
                }
            }
        }
        h2 { "Add a workout to a day" }
        @if schedules.is_empty() || workouts.is_empty() {
            p.muted { "Create a schedule and a workout first (below and in the " a href="/library" { "library" } ")." }
        } @else {
            form.stack method="post" action="/schedule/slot" {
                select name="schedule_id" aria-label="Schedule" { @for x in &schedules { option value=(x["id"]) { (s(x, "name")) } } }
                select name="workout_id" aria-label="Workout" { @for w in &workouts { option value=(w["id"]) { (s(w, "name")) } } }
                select name="weekday" aria-label="Day" { @for d in 1..=7 { option value=(d) selected[d == wd] { (DAYS[d as usize]) } } }
                button.btn.full { "Add to schedule" }
            }
        }
        h2 { "New schedule" }
        form.stack method="post" action="/schedule/new" {
            input name="name" placeholder="Name, e.g. Half marathon base" required maxlength="60";
            select name="kind" aria-label="Kind" { option value="running" { "Running" } option value="exercise" { "Exercises" } }
            button.btn.ghost.full { "Create schedule" }
        }
        @if !schedules.is_empty() { p.muted { "Schedules: " @for (i, x) in schedules.iter().enumerate() { @if i > 0 { ", " } (s(x, "name")) } } }
    })
}
#[derive(Deserialize)]
pub struct NewSchedule { name: String, kind: String }
pub async fn schedule_new(State(st): State<Shared>, Form(f): Form<NewSchedule>) -> Res<Redirect> {
    let kind = if f.kind == "exercise" { "exercise" } else { "running" };
    if !clean(&f.name, 60).is_empty() { st.db.schedule_add(&clean(&f.name, 60), kind).await?; }
    Ok(Redirect::to("/training"))
}
#[derive(Deserialize)]
pub struct SlotForm { schedule_id: i64, workout_id: i64, weekday: i64 }
pub async fn slot_add(State(st): State<Shared>, Form(f): Form<SlotForm>) -> Res<Redirect> {
    st.db.slot_add(f.schedule_id, f.workout_id, f.weekday).await?;
    Ok(Redirect::to("/training"))
}
pub async fn slot_del(State(st): State<Shared>, Path(id): Path<i64>) -> Res<Redirect> {
    st.db.slot_del(id).await?;
    Ok(Redirect::to("/training"))
}

pub async fn library(State(st): State<Shared>) -> Res<Markup> {
    let ws = st.db.workouts().await?;
    Ok(layout("Library", "more", html! {
        (header("Workout library", "Saved workouts, no schedule needed", Some("/more")))
        @if ws.is_empty() { p.muted { "No workouts yet. Create your first one below." } }
        @for w in &ws {
            (row(&format!("/workout/{}", w["id"]), s(w, "name"), &format!("{}{}", s(w, "kind"), w["minutes"].as_i64().map(|m| format!(" · {m} min")).unwrap_or_default()),
                if w["slots"].as_i64().unwrap_or(0) == 0 { pill("No schedule", "mute") } else { pill("Scheduled", "") }))
        }
        h2 { "New workout" }
        form.stack method="post" action="/library/new" {
            input name="name" placeholder="Name, e.g. Strength A" required maxlength="60";
            div.row { select name="kind" aria-label="Kind" { option value="running" { "Running" } option value="exercise" { "Exercises" } option value="mobility" { "Mobility" } } input name="minutes" inputmode="numeric" placeholder="Minutes"; }
            textarea name="details" placeholder="Details: sets, reps, paces, one exercise per line" maxlength="2000" {}
            button.btn.full { "Save workout" }
        }
    }))
}
#[derive(Deserialize)]
pub struct NewWorkout { name: String, kind: String, minutes: String, details: String }
pub async fn library_new(State(st): State<Shared>, Form(f): Form<NewWorkout>) -> Res<Redirect> {
    let name = clean(&f.name, 60);
    if name.is_empty() { return Ok(Redirect::to("/library")); }
    let kind = ["running", "exercise", "mobility"].into_iter().find(|k| *k == f.kind).unwrap_or("running");
    let id = st.db.workout_add(&name, kind, f.minutes.trim().parse().ok(), f.details.trim().chars().take(2000).collect::<String>().as_str()).await?;
    Ok(Redirect::to(&format!("/workout/{id}")))
}
pub async fn workout(State(st): State<Shared>, Path(id): Path<i64>) -> Res<Markup> {
    let Some(w) = st.db.workout_get(id).await? else { return Ok(layout("Workout", "more", html! { (header("Not found", "", Some("/library"))) })) };
    let schedules = st.db.schedules().await?;
    let wd = chrono::Datelike::weekday(&today()).number_from_monday() as i64;
    Ok(layout("Workout", "more", html! {
        (header(s(&w, "name"), "Workout", Some("/library")))
        div.grid {
            div.tile { div.label { "Kind" } div.value { (s(&w, "kind")) } }
            div.tile { div.label { "Time" } div.value { (w["minutes"].as_i64().map(|m| m.to_string()).unwrap_or("–".into())) span.unit { " min" } } }
        }
        @if !s(&w, "details").is_empty() { div.card { pre.md { (s(&w, "details")) } } }
        @if !schedules.is_empty() {
            h2 { "Add to a schedule" }
            form.stack method="post" action="/schedule/slot" {
                input type="hidden" name="workout_id" value=(id);
                select name="schedule_id" aria-label="Schedule" { @for x in &schedules { option value=(x["id"]) { (s(x, "name")) } } }
                select name="weekday" aria-label="Day" { @for d in 1..=7 { option value=(d) selected[d == wd] { (DAYS[d as usize]) } } }
                button.btn.full { "Add to schedule" }
            }
        }
    }))
}

// ------------------------------------------------------------------ exercises
#[derive(Deserialize)]
pub struct Q { q: Option<String> }
pub async fn exercises(State(st): State<Shared>, Query(q): Query<Q>) -> Res<Markup> {
    ins::seed_exercises(&st).await?;
    let term = q.q.unwrap_or_default();
    let list = st.db.exercises(&term).await?;
    Ok(layout("Exercises", "more", html! {
        (header("Exercise database", "Open exercises with how-to steps", Some("/more")))
        form method="get" action="/exercises" { input type="search" name="q" value=(term) placeholder="Search by name or muscle" aria-label="Search exercises"; }
        @for e in &list { (row(&format!("/exercise/{}", e["id"]), s(e, "name"), &format!("{} · {}", s(e, "muscles"), s(e, "equipment")), html!{})) }
        @if list.is_empty() { p.muted { "No exercises found." } }
        form method="post" action="/exercises/import" style="margin-top:14px" {
            button.btn.ghost.full { "Import the open exercise database (needs internet)" }
        }
    }))
}
pub async fn exercise(State(st): State<Shared>, Path(id): Path<i64>) -> Res<Markup> {
    let Some(e) = st.db.exercise_get(id).await? else { return Ok(layout("Exercise", "more", html! { (header("Not found", "", Some("/exercises"))) })) };
    let media = e["video_url"].as_str().filter(|u| u.starts_with("https://"));
    Ok(layout("Exercise", "more", html! {
        (header(s(&e, "name"), "Exercise", Some("/exercises")))
        div.grid { div.tile { div.label { "Muscles" } b { (s(&e, "muscles")) } } div.tile { div.label { "Equipment" } b { (s(&e, "equipment")) } } }
        @if let Some(u) = media {
            @if u.ends_with(".jpg") || u.ends_with(".png") || u.ends_with(".gif") { img src=(u) alt=(format!("{}", s(&e, "name"))) loading="lazy" style="width:100%;border-radius:16px;margin:10px 0"; }
            @else { p { a href=(u) rel="noopener" target="_blank" { "Watch how-to video" } } }
        }
        @if media.is_none_or(|u| u.ends_with(".jpg") || u.ends_with(".png") || u.ends_with(".gif")) {
            p { a.btn.ghost href=(format!("https://www.youtube.com/results?search_query={}", enc_query(&format!("{} exercise how to", s(&e, "name"))))) rel="noopener noreferrer" target="_blank" { "Find a how-to video" } }
        }
        h2 { "How to" }
        ol { @for step in s(&e, "steps").lines().filter(|l| !l.trim().is_empty()) { li style="margin:.4rem 0" { (step) } } }
    }))
}
pub async fn exercises_import(State(st): State<Shared>) -> Res<Redirect> {
    let url = "https://raw.githubusercontent.com/yuhonas/free-exercise-db/main/dist/exercises.json";
    let list: Vec<Value> = reqwest::Client::new().get(url).timeout(std::time::Duration::from_secs(30)).send().await?.error_for_status()?.json().await?;
    for x in list.iter().take(1000) {
        let Some(name) = x["name"].as_str() else { continue };
        let muscles = x["primaryMuscles"].as_array().map(|a| a.iter().filter_map(|m| m.as_str()).collect::<Vec<_>>().join(", ")).unwrap_or_default();
        let steps = x["instructions"].as_array().map(|a| a.iter().filter_map(|m| m.as_str()).collect::<Vec<_>>().join("\n")).unwrap_or_default();
        let img = x["images"].as_array().and_then(|a| a.first()).and_then(|i| i.as_str()).map(|p| format!("https://raw.githubusercontent.com/yuhonas/free-exercise-db/main/exercises/{p}"));
        st.db.exercise_upsert(&clean(name, 100), &clean(&muscles, 100), x["equipment"].as_str().unwrap_or("body only"), &steps, img.as_deref()).await?;
    }
    Ok(Redirect::to("/exercises"))
}

// ------------------------------------------------------------------ goals
#[derive(Deserialize)]
pub struct GoalFlash { err: Option<String>, ok: Option<String> }
pub async fn goals(State(st): State<Shared>, Query(fl): Query<GoalFlash>) -> Res<Markup> {
    let mut views = vec![];
    for a in st.db.aims().await? { views.push(ins::aim_view(&st, &a).await); }
    let metric = super::goal_rows(&st).await?;
    let kg = st.db.weight_latest().await?;
    Ok(layout("Goals", "more", html! {
        (header("Goals", "Several at once", Some("/more")))
        @if let Some(e) = &fl.err { div.error { (clean(e, 200)) } }
        @if let Some(o) = &fl.ok { div.toast { (clean(o, 200)) } }
        @if views.is_empty() { p.muted { "No goals yet. Add one below, or let the planner suggest what is realistic." } }
        @for v in &views {
            (aim_card(v))
            form method="post" action=(format!("/goals/aim/{}/done", v["id"])) style="margin:-4px 0 8px" { button.btn.ghost style="min-height:36px;padding:0 12px;font-size:.8rem" { "Mark as done" } }
        }
        @if views.len() + metric.len() >= 2 {
            form method="post" action="/goals/prioritise" { button.btn.full { "Which goal should I focus on first?" } }
        }
        a.btn.ghost.full href="/goals/plan" { "Plan a goal" }
        h2 { "Add a goal" }
        form.stack method="post" action="/goals/aim" {
            select name="kind" aria-label="Kind of goal" {
                option value="race:5" { "Race time: 5 km" } option value="race:10" { "Race time: 10 km" } option value="race:21.1" { "Race time: half marathon" } option value="race:42.2" { "Race time: marathon" }
                option value="weight:" { "Weight under (kg)" } option value="daily:steps" { "Steps a day" } option value="zone2:" { "Time in zone 2 (%)" }
            }
            input name="target" placeholder="Target: 45:00 for a 10 km, 80 for kg, 10000 for steps" required;
            input name="name" placeholder="Name (optional)" maxlength="60";
            label.f { "Target date (optional)" input type="date" name="deadline"; }
            button.btn.full { "Add goal" }
        }
        h2 { "Weight" }
        form.row method="post" action="/goals/weight" {
            input name="kg" inputmode="decimal" placeholder=(kg.map(|k| format!("Latest {k:.1} kg")).unwrap_or("Today's weight in kg".into())) required;
            button.btn { "Save" }
        }
        @if !metric.is_empty() {
            h2 { "Trend goals" }
            @for (g, p) in &metric {
                div.card { b { (s(g, "name")) } div.muted { (s(g, "metric")) " → " (g["target"]) " by " (s(g, "deadline")) }
                    @if let Some(p) = p { div { "Trend " (format!("{:+.2}", p.slope_per_day)) "/day, now ≈ " (format!("{:.1}", p.current)) ". " } } }
            }
        }
    }))
}
#[derive(Deserialize)]
pub struct AimForm { kind: String, target: String, name: Option<String>, deadline: Option<String> }
/// Forgiving target parser: "45:00", "45", "45 min", "1h45", "sub 45", "75,5 kg", "10,000 steps", "70%".
pub fn parse_target(kind: &str, extra: &str, raw: &str) -> Option<f64> {
    let t = raw.trim().to_lowercase();
    let t = t.trim_start_matches("sub").trim_start_matches("under").trim_start_matches('<').trim();
    if kind == "race" {
        let km: f64 = extra.parse().unwrap_or(10.0);
        let (h, rest) = match t.split_once('h') { Some((h, r)) => (h.trim().parse::<f64>().ok()?, r.trim().trim_end_matches("min").trim_end_matches('m').trim()), None => (0.0, t.trim_end_matches("min").trim_end_matches("mins").trim_end_matches("minutes").trim_end_matches('m').trim()) };
        if t.contains('h') { let m = if rest.is_empty() { 0.0 } else { rest.parse::<f64>().ok()? }; return Some(h * 3600.0 + m * 60.0).filter(|x| *x > 0.0); }
        if rest.contains(':') {
            let parts: Vec<&str> = rest.split(':').collect();
            // "1:45" for a half or full marathon means 1 h 45 min, otherwise minutes:seconds
            if parts.len() == 2 && km >= 21.0 && parts[0].parse::<f64>().ok()? < 6.0 { return Some(parts[0].parse::<f64>().ok()? * 3600.0 + parts[1].parse::<f64>().ok()? * 60.0); }
            return parse_time(rest);
        }
        return rest.replace(',', ".").parse::<f64>().ok().filter(|m| *m > 0.0).map(|m| m * 60.0);
    }
    let mut n: String = t.chars().filter(|c| c.is_ascii_digit() || *c == '.' || *c == ',').collect();
    // "10,000" / "10.000" = ten thousand; "75,5" = 75.5
    let seps = n.matches(|c| c == ',' || c == '.').count();
    if seps >= 1 && n.rsplit(|c| c == ',' || c == '.').next().map_or(false, |l| l.len() == 3) && kind != "weight" { n.retain(|c| c.is_ascii_digit()); }
    n.replace(',', ".").parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0)
}

pub async fn aim_add(State(st): State<Shared>, Form(f): Form<AimForm>) -> Res<Redirect> {
    let (kind, extra) = f.kind.split_once(':').unwrap_or((&f.kind, ""));
    let target = parse_target(kind, extra, &f.target);
    let Some(target) = target.filter(|t: &f64| t.is_finite() && *t > 0.0) else {
        let hint = if kind == "race" { "a time like 45:00 (minutes:seconds) or 1:45:00" } else { "a number" };
        return Ok(Redirect::to(&format!("/goals?err={}", urlenc(&format!("That target isn't valid. Use {hint}.")))));
    };
    let name = f.name.as_deref().map(|n| clean(n, 60)).filter(|n| !n.is_empty()).unwrap_or_else(|| match kind {
        "race" => format!("{} km in {}", extra, ins::fmt_time(target)),
        "weight" => format!("Weight under {} kg", if target.fract() == 0.0 { format!("{target:.0}") } else { format!("{target:.1}") }),
        "daily" => format!("{target:.0} steps a day"),
        _ => format!("{target:.0}% in zone 2"),
    });
    let deadline = f.deadline.as_deref().and_then(parse_date).map(|d| d.to_string()).unwrap_or_default();
    if let Err(e) = st.db.aim_add(&name, kind, target, extra, &deadline).await {
        return Ok(Redirect::to(&format!("/goals?err={}", urlenc(&format!("Could not save the goal: {e}")))));
    }
    Ok(Redirect::to(&format!("/goals?ok={}", urlenc(&format!("Added: {name}. You can add more.")))))
}
pub(super) fn urlenc(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}
/// Ask the coach which of the goals to work on first (uses all goals, readiness, load and open events).
pub async fn goals_prioritise(State(st): State<Shared>) -> Res<Redirect> {
    if st.llm().is_none() {
        return Ok(Redirect::to(&format!("/goals?err={}", urlenc("Connect an AI first (Settings > AI and Garmin)."))));
    }
    let id = st.db.session_new("Which goal first?", false).await?;
    let q = "I have several goals. Fetch them with get_aims (and get_goals), plus my recent training, readiness and any open events. \
             Tell me which goal to target first and why, which can run in parallel, which conflict, and what the first four weeks should look like. Be concrete and short.";
    if let Err(e) = coach::ask_in(&st, q, Some(id)).await {
        st.db.session_log(id, "user", q).await.ok();
        st.db.session_log(id, "assistant", &format!("⚠ {e:#}")).await?;
    }
    Ok(Redirect::to(&format!("/session/{id}")))
}
pub async fn aim_done(State(st): State<Shared>, Path(id): Path<i64>) -> Res<Redirect> {
    st.db.aim_done(id).await?;
    Ok(Redirect::to("/goals"))
}
#[derive(Deserialize)]
pub struct Kg { kg: String }
pub async fn weight_add(State(st): State<Shared>, Form(f): Form<Kg>) -> Res<Redirect> {
    let kg = flt(&f.kg, 0.0);
    if (20.0..400.0).contains(&kg) { st.db.weight_put(&today().to_string(), kg).await?; }
    Ok(Redirect::to("/goals"))
}
#[derive(Deserialize)]
pub struct PlanQ { dist: Option<String>, target: Option<String>, weeks: Option<String> }
pub async fn goal_plan(State(st): State<Shared>, Query(q): Query<PlanQ>) -> Res<Markup> {
    let dist = flt(q.dist.as_deref().unwrap_or("21.1"), 21.1);
    let weeks = int(q.weeks.as_deref().unwrap_or("12"), 12).clamp(1, 52);
    let target = q.target.as_deref().and_then(parse_time);
    let result = match target { Some(t) => Some((t, ins::plan_race(&st, dist, t, weeks).await)), None => None };
    Ok(layout("Goal planner", "more", html! {
        (header("Plan a goal", "Goal planner", Some("/goals")))
        form.stack method="get" action="/goals/plan" {
            select name="dist" aria-label="Distance" { @for (v, l) in [("5", "5 km"), ("10", "10 km"), ("21.1", "Half marathon"), ("42.2", "Marathon")] { option value=(v) selected[(flt(v, 0.0) - dist).abs() < 0.01] { (l) } } }
            input name="target" placeholder="Goal time, e.g. 1:45:00" value=(q.target.clone().unwrap_or_default()) required;
            label.f { "Weeks to work on it" input type="number" name="weeks" min="1" max="52" value=(weeks); }
            button.btn.full { "What is realistic?" }
        }
        @if let Some((t, p)) = &result {
            div.grid {
                div.tile { div.label { "Today" } div.value { (p.current.map(ins::fmt_time).unwrap_or("–".into())) } }
                div.tile { div.label { "Achievable in " (weeks) " wk" } div.value { (p.achievable.map(ins::fmt_time).unwrap_or("–".into())) } }
                div.tile { div.label { "Goal" } div.value { (ins::fmt_time(*t)) } }
            }
            @match (p.current, p.achievable, p.weeks_needed) {
                (Some(_), Some(a), Some(w)) => { div.card.tint { b.tl { "Suggestion" } p style="margin:.3rem 0 0" { @if a <= *t { "Your goal looks realistic in " (weeks) " weeks." } @else { (ins::fmt_time(a)) " is realistic in " (weeks) " weeks. " (ins::fmt_time(*t)) " needs about " (w) " weeks." } } } }
                _ => { div.card { "Not enough running data yet to estimate. Sync some runs first." } }
            }
            @if let Some(c) = &p.conflict { div.card.note { b { "Conflict with an injury" } p style="margin:.3rem 0 0" { (c) } } }
            form.stack method="post" action="/goals/aim" {
                input type="hidden" name="kind" value=(format!("race:{dist}"));
                input type="hidden" name="target" value=(ins::fmt_time(*t));
                @if let Some(a) = p.achievable { @if a > *t { div.row { button.btn.full name="target" value=(ins::fmt_time(a)) { "Set goal to " (ins::fmt_time(a)) } button.btn.ghost.full { "Keep " (ins::fmt_time(*t)) } } } @else { button.btn.full { "Set this goal" } } }
            }
        }
    }))
}

// ------------------------------------------------------------------ zones
pub async fn zones(State(st): State<Shared>) -> Res<Markup> {
    let max = ins::max_hr(&st).await;
    let stored = st.db.zones().await?;
    let lthr = ins::lthr(&st).await;
    let g_lthr = ins::lthr_garmin(&st).await;
    let typed = ins::lthr_manual(&st).await > 0;
    let max_typed = st.db.setting_get("max_hr").await?.is_some();
    let z: Vec<(i64, i64)> = if stored.len() == 5 { stored.iter().map(|r| (r["low"].as_i64().unwrap_or(0), r["high"].as_i64().unwrap_or(0))).collect() } else if lthr > 0 { ins::zones_from_lthr(lthr, max) } else { ins::zones_from_max(if max > 0 { max } else { 190 }) };
    let names = crate::plan::ZONE_NAMES;
    Ok(layout("Zones", "more", html! {
        (header("Heart-rate zones", "Defined here", Some("/more")))
        form.stack method="post" action="/zones" {
            label.f { "Lactate threshold heart rate (bpm)" input name="lthr" inputmode="numeric" value=(if lthr > 0 { lthr.to_string() } else { String::new() }) placeholder="e.g. 170"; }
            p.muted style="margin:-.2rem 0 .4rem;font-size:.85rem" {
                @if typed { "Typed by you." @if let Some((g, d)) = &g_lthr { " Garmin's latest: " (g) " bpm (" (d) ")." } }
                @else if let Some((g, d)) = &g_lthr { "Taken from Garmin: " (g) " bpm on the run of " (d) ". Type a value to override it." }
                @else { "Garmin did not report one yet; type it." }
            }
            label.f { "Max heart rate (bpm)" input name="max_hr" inputmode="numeric" value=(if max > 0 { max.to_string() } else { String::new() }) placeholder="190"; }
            p.muted style="margin:-.2rem 0 .4rem;font-size:.85rem" { @if max_typed { "Typed by you." } @else if max > 0 { "Highest heart rate in your Garmin runs of the past year." } @else { "No runs synced yet; type it." } }
            div.card { @for (i, (lo, hi)) in z.iter().enumerate() {
                div style="display:flex;align-items:center;gap:8px;margin:6px 0" {
                    span class=(format!("z{}", i + 1)) style="width:10px;height:36px;border-radius:5px;flex:none" {}
                    div style="flex:1" { b { "Zone " (i + 1) } br; span.muted { (names[i]) } }
                    input name=(format!("lo{}", i + 1)) value=(lo) inputmode="numeric" aria-label=(format!("Zone {} low", i + 1)) style="width:76px";
                    span { "–" }
                    input name=(format!("hi{}", i + 1)) value=(hi) inputmode="numeric" aria-label=(format!("Zone {} high", i + 1)) style="width:76px";
                }
            } }
            div.row { button.btn.full name="mode" value="save" { "Save zones" } }
            div.row { button.btn.ghost.full name="mode" value="recalc_lthr" { "Garmin zones from threshold" } button.btn.ghost.full name="mode" value="recalc" { "From max HR" } }
        }
        div.card.note { b { "Garmin" } p style="margin:.3rem 0 .5rem" { "Garmin's default zones are a percentage of your lactate threshold heart rate: Z1 64-75%, Z2 76-85%, Z3 86-97%, Z4 98-102%, Z5 above 103%. Enter your threshold (Garmin Connect: Settings, User Settings, Heart Rate Zones, Based on %LTHR) and tap \"Garmin zones from threshold\"." } p style="margin:.3rem 0 0" { "The official Garmin API is read only, so zones cannot be written back yet. Copy them into Garmin Connect: Settings, User Settings, Heart Rate Zones. Writing back needs the unofficial login, which is not set up in this version." } }
    }))
}
#[derive(Deserialize)]
pub struct ZoneForm { max_hr: Option<String>, lthr: Option<String>, mode: Option<String>, lo1: Option<String>, hi1: Option<String>, lo2: Option<String>, hi2: Option<String>, lo3: Option<String>, hi3: Option<String>, lo4: Option<String>, hi4: Option<String>, lo5: Option<String>, hi5: Option<String> }
pub async fn zones_post(State(st): State<Shared>, Form(f): Form<ZoneForm>) -> Res<Redirect> {
    let max = int(f.max_hr.as_deref().unwrap_or(""), 0);
    let shown_max = ins::max_hr(&st).await;
    let max_changed = st.db.setting_get("max_hr").await?.is_some() || max != shown_max;
    if (100..250).contains(&max) && max_changed { st.db.setting_put("max_hr", &max.to_string()).await?; }
    let lthr = int(f.lthr.as_deref().unwrap_or(""), 0);
    let from_garmin = ins::lthr_garmin(&st).await.map(|x| x.0);
    if (80..230).contains(&lthr) && (ins::lthr_manual(&st).await > 0 || Some(lthr) != from_garmin) { st.db.setting_put("lthr", &lthr.to_string()).await?; }
    let get = |a: &Option<String>| int(a.as_deref().unwrap_or(""), 0);
    let z = if f.mode.as_deref() == Some("recalc_lthr") && (80..230).contains(&lthr) { ins::zones_from_lthr(lthr, ins::max_hr(&st).await) } else if f.mode.as_deref() == Some("recalc") && max > 0 { ins::zones_from_max(max) } else {
        vec![(get(&f.lo1), get(&f.hi1)), (get(&f.lo2), get(&f.hi2)), (get(&f.lo3), get(&f.hi3)), (get(&f.lo4), get(&f.hi4)), (get(&f.lo5), get(&f.hi5))]
    };
    if z.iter().all(|(lo, hi)| *lo > 0 && hi >= lo && *hi < 260) { st.db.zones_put(&z).await?; }
    Ok(Redirect::to("/zones"))
}

// ------------------------------------------------------------------ gear
pub async fn gear(State(st): State<Shared>) -> Res<Markup> {
    let list = st.db.gear().await?;
    Ok(layout("Gear", "more", html! {
        (header("Gear", "Wear is counted from your activities", Some("/more")))
        @if list.is_empty() { p.muted { "No gear yet. Add your shoes below." } }
        @for g in &list {
            @let km = num(g, "km").unwrap_or(0.0); @let max = num(g, "max_km").unwrap_or(600.0).max(1.0); @let pct = (km / max * 100.0).min(100.0);
            div.card {
                div style="display:flex;justify-content:space-between;gap:8px" { b { (s(g, "name")) } (if pct >= 90.0 { pill("Replace soon", "warn") } else { pill("Good", "") }) }
                p.muted style="margin:.2rem 0" { (format!("{km:.0}")) " of " (format!("{max:.0}")) " km · for " (s(g, "workout_types")) }
                div.progress { i style=(format!("width:{pct}%")) {} }
                form method="post" action=(format!("/gear/{}/retire", g["id"])) style="margin-top:8px" { button.btn.ghost style="min-height:36px;padding:0 12px;font-size:.8rem" { "Retire" } }
            }
        }
        h2 { "Add gear" }
        form.stack method="post" action="/gear" {
            input name="name" placeholder="Name, e.g. Trainer shoes" required maxlength="60";
            div.row { input name="max_km" inputmode="numeric" placeholder="Replace at km (600)"; input name="start_km" inputmode="numeric" placeholder="Km already worn (0)"; }
            input name="types" placeholder="Used for, e.g. running (comma separated)" value="running";
            label.f { "In use since" input type="date" name="start" value=(today().to_string()); }
            button.btn.full { "Add gear" }
        }
    }))
}
#[derive(Deserialize)]
pub struct GearForm { name: String, max_km: String, start_km: String, types: String, start: String }
pub async fn gear_add(State(st): State<Shared>, Form(f): Form<GearForm>) -> Res<Redirect> {
    let name = clean(&f.name, 60);
    if !name.is_empty() { st.db.gear_add(&name, "shoes", flt(&f.max_km, 600.0).clamp(1.0, 100000.0), flt(&f.start_km, 0.0).max(0.0), &clean(&f.types, 80), &date_or_today(&f.start)).await?; }
    Ok(Redirect::to("/gear"))
}
pub async fn gear_retire(State(st): State<Shared>, Path(id): Path<i64>) -> Res<Redirect> {
    st.db.gear_retire(id).await?;
    Ok(Redirect::to("/gear"))
}

// ------------------------------------------------------------------ events + injuries
fn defaults(kind: &str) -> (i64, i64, i64) {
    match kind { "baby" => (3, 2, 3), "puppy" => (2, 1, 2), "shifts" => (3, 2, 1), "injury" => (0, 1, 0), _ => (1, 1, 1) }
}
fn level(n: i64) -> &'static str { ["None", "Low", "Medium", "High"][n.clamp(0, 3) as usize] }
pub async fn events(State(st): State<Shared>, Query(q): Query<EvQ>) -> Res<Markup> {
    let all = q.all.is_some();
    let list = st.db.events(!all).await?;
    Ok(layout("Life events", "more", html! {
        (header("Life events", "Things that affect training", Some("/more")))
        div.row style="margin:6px 0" { a class=(if !all { "chip on" } else { "chip" }) href="/events" { "Open" } a class=(if all { "chip on" } else { "chip" }) href="/events?all=1" { "All" } a.btn href="/events/new" style="flex:none" { "+ New event" } }
        @if list.is_empty() { p.muted { "Nothing open. Add an injury, a new baby, night shifts or anything that changes your training." } }
        @for e in &list {
            (row(&format!("/event/{}", e["id"]), s(e, "title"), &format!("{}{} · since {}", s(e, "kind"), if s(e, "body_part").is_empty() { String::new() } else { format!(" · {}", s(e, "body_part")) }, s(e, "start_date")),
                if s(e, "status") == "open" { pill("Open", "warn") } else { pill("Closed", "mute") }))
        }
    }))
}
#[derive(Deserialize)]
pub struct EvQ { all: Option<String> }
pub async fn event_new() -> Res<Markup> {
    Ok(layout("New event", "more", html! {
        (header("New event", "Life events", Some("/events")))
        form.stack method="post" action="/events" data-signals="{kind: 'injury', impact: 'infer'}" {
            label.f { "What happened?"
                select name="kind" aria-label="Kind" data-bind:kind { option value="injury" { "Injury" } option value="baby" { "Baby" } option value="puppy" { "Puppy" } option value="shifts" { "Night shifts" } option value="other" { "Other" } }
            }
            label.f { "Name"
                input name="title" required maxlength="60" data-attr:placeholder="$kind == 'injury' ? 'e.g. Left calf' : $kind == 'baby' ? 'e.g. Newborn at home' : $kind == 'puppy' ? 'e.g. New puppy' : $kind == 'shifts' ? 'e.g. Night shifts in January' : 'e.g. Work trip'" placeholder="e.g. Left calf";
            }
            div.row data-show="$kind == 'injury'" {
                label.f { "Body part" input name="body_part" placeholder="e.g. calf, knee" maxlength="40"; }
                label.f { "How bad" select name="severity" aria-label="Severity" { option value="1" { "Mild" } option value="2" { "Moderate" } option value="3" { "Severe" } } }
            }
            div.row { label.f { "Start" input type="date" name="start" value=(today().to_string()); } label.f { "End (optional)" input type="date" name="end"; } }
            p.muted { "Leave the end empty to keep it open until you close it." }
            h2 { "Impact on training" }
            div.seg {
                label.segopt { input type="radio" name="impact" value="infer" checked data-bind:impact; span { "Let the coach suggest" } }
                label.segopt { input type="radio" name="impact" value="manual" data-bind:impact; span { "I set it" } }
            }
            div.stack data-show="$impact == 'manual'" {
                @for (n, l) in [("sleep", "Effect on sleep"), ("energy", "Effect on energy"), ("time", "Less time to train")] {
                    label.f { (l) select name=(format!("impact_{n}")) { @for v in 0..=3 { option value=(v) { (level(v)) } } } }
                }
            }
            button.btn.full { "Save event" }
        }
    }))
}
#[derive(Deserialize)]
pub struct EventForm { kind: String, title: String, body_part: Option<String>, severity: Option<String>, start: String, end: Option<String>, impact: String, impact_sleep: Option<String>, impact_energy: Option<String>, impact_time: Option<String> }
pub async fn event_add(State(st): State<Shared>, Form(f): Form<EventForm>) -> Res<Redirect> {
    let kind = ["injury", "baby", "puppy", "shifts", "other"].into_iter().find(|k| *k == f.kind).unwrap_or("other");
    let title = clean(&f.title, 60);
    if title.is_empty() { return Ok(Redirect::to("/events/new")); }
    let (imp, src) = if f.impact == "manual" {
        ((int(f.impact_sleep.as_deref().unwrap_or(""), 0), int(f.impact_energy.as_deref().unwrap_or(""), 0), int(f.impact_time.as_deref().unwrap_or(""), 0)), "manual")
    } else { (defaults(kind), "model") };
    let sev = if kind == "injury" { int(f.severity.as_deref().unwrap_or(""), 1) } else { 0 };
    let end = f.end.as_deref().and_then(parse_date).map(|d| d.to_string()).unwrap_or_default();
    let id = st.db.event_add(kind, &title, &clean(f.body_part.as_deref().unwrap_or(""), 40), sev, &date_or_today(&f.start), &end, imp, src).await?;
    Ok(Redirect::to(&format!("/event/{id}")))
}
pub async fn event(State(st): State<Shared>, Path(id): Path<i64>) -> Res<Markup> {
    let Some(e) = st.db.event_get(id).await? else { return Ok(layout("Event", "more", html! { (header("Not found", "", Some("/events"))) })) };
    let streak = st.db.pain_free_streak(id).await?;
    let log = st.db.pain_log(id).await?;
    let injury = s(&e, "kind") == "injury";
    let sev = e["severity"].as_i64().unwrap_or(0);
    let open = s(&e, "status") == "open";
    Ok(layout("Event", "more", html! {
        (header(s(&e, "title"), if injury { "Injury" } else { "Life event" }, Some("/events")))
        div.top { span { (if open { pill("Open", "warn") } else { pill("Closed", "mute") }) } span.muted { "since " (s(&e, "start_date")) @if !s(&e, "end_date").is_empty() { " · until " (s(&e, "end_date")) } } }
        @if injury {
            div.grid {
                div.tile { div.label { "Body part" } b { (s(&e, "body_part")) } }
                div.tile { div.label { "Severity" } b { (["", "Mild", "Moderate", "Severe"][sev.clamp(0, 3) as usize]) } }
                div.tile { div.label { "Phase" } b { (s(&e, "phase")) } }
            }
            h2 { "Pain-free workouts in a row" }
            div.card { div.dots { @for i in 1..=5 { span class=(if i <= streak { "on" } else { "" }) { (i) } } } p.muted style="margin:.6rem 0 0" { "After 5 workouts without any pain the injury closes by itself." } }
            div.card.note { b { "How it changes your workouts" } p style="margin:.3rem 0 0" { @match sev { 1 => "Slightly lighter load on the affected area. Hard sessions only when readiness is good.", 2 => "Hard sessions are replaced by easy ones. Lower load on the affected area.", _ => "Rest or cross-training only. No running until pain-free." } } }
        } @else {
            div.card { @for (l, k) in [("Sleep", "impact_sleep"), ("Energy", "impact_energy"), ("Time available", "impact_time")] { div style="display:flex;justify-content:space-between;margin:.3rem 0" { span { (l) } b { (level(e[k].as_i64().unwrap_or(0))) } } }
                p.muted style="margin:.4rem 0 0" { (if s(&e, "impact_source") == "manual" { "Set by you" } else { "Suggested by the coach" }) } }
        }
        @if injury && open {
            form.stack method="post" action=(format!("/event/{id}/pain")) {
                h2 { "Log pain after a workout" }
                select name="pain" aria-label="Pain level" { option value="0" { "No pain at all" } option value="1" { "Mild" } option value="2" { "Moderate" } option value="3" { "Strong" } }
                button.btn.full { "Save" }
            }
        }
        @if !log.is_empty() { h2 { "History" } div.card { table.laps { thead { tr { th { "Date" } th { "Pain" } } } tbody { @for r in &log { tr { td { (s(r, "date")) } td { (level(r["pain"].as_i64().unwrap_or(0))) } } } } } } }
        @if open { form method="post" action=(format!("/event/{id}/close")) style="margin-top:10px" { button.btn.ghost.full { "Close " (if injury { "injury" } else { "event" }) } } }
    }))
}
#[derive(Deserialize)]
pub struct PainOnly { pain: i64 }
pub async fn event_pain(State(st): State<Shared>, Path(id): Path<i64>, Form(f): Form<PainOnly>) -> Res<Redirect> {
    st.db.pain_add(id, &today().to_string(), None, f.pain, "").await?;
    maybe_close(&st, id).await?;
    Ok(Redirect::to(&format!("/event/{id}")))
}
pub async fn event_close(State(st): State<Shared>, Path(id): Path<i64>) -> Res<Redirect> {
    st.db.event_close(id, &today().to_string()).await?;
    Ok(Redirect::to("/events"))
}

// ------------------------------------------------------------------ chat sessions (coach)
pub async fn coach(State(st): State<Shared>) -> Res<Redirect> {
    let existing = st.db.sessions(false).await?;
    let id = match existing.first() { Some(x) => x["id"].as_i64().unwrap_or(0), None => st.db.session_new("New chat", false).await? };
    Ok(Redirect::to(&format!("/session/{id}")))
}
pub async fn session_new(State(st): State<Shared>) -> Res<Redirect> {
    let id = st.db.session_new("New chat", false).await?;
    Ok(Redirect::to(&format!("/session/{id}")))
}
/// The message list of a chat: bubbles, then the coach's pending proposals as inline cards (approve/decline right there).
async fn chat_block(st: &Shared, id: i64) -> anyhow::Result<Markup> {
    let msgs = st.db.session_msgs(id, 200).await?;
    let photos = st.db.msg_images_for(msgs.iter().filter_map(|m| m["id"].as_i64()).collect()).await.unwrap_or_default();
    let recs = st.db.recs(Some("pending"), 5).await?;
    let working = st.chats.slot(id).status();
    Ok(html! {
        div #msgs aria-live="polite" {
            @for m in &msgs { @if s(m, "role") == "assistant" { div class="bubble assistant md" { (super::md::render(s(m, "content"))) } } @else {
                @let mine: Vec<i64> = photos.iter().filter(|(mid, _)| Some(*mid) == m["id"].as_i64()).map(|(_, iid)| *iid).collect();
                div class=(format!("bubble {}", s(m, "role"))) {
                    @for iid in &mine { a.shot href=(format!("/chat/image/{iid}")) target="_blank" rel="noopener" { img src=(format!("/chat/image/{iid}")) alt="Attached photo" loading="lazy"; } }
                    @if !(s(m, "content") == PHOTO_ONLY && !mine.is_empty()) { (s(m, "content")) }
                }
            } }
            @for r in &recs {
                div.bubble.assistant.proposal {
                    span.pill.warn { "Waiting for your approval" }
                    b { (s(r, "title")) }
                    @if !s(r, "detail").is_empty() { div.muted { (s(r, "detail")) } }
                    div.row style="margin-top:8px" {
                        form method="post" action=(format!("/recommendation/{}/approve", r["id"])) { button.btn.sm { "Approve" } }
                        form method="post" action=(format!("/recommendation/{}/decline", r["id"])) { button.chip { "Decline" } }
                        a.chip href=(format!("/recommendation/{}", r["id"])) { "Details" }
                    }
                }
            }
            @if let Some(status) = &working {
                div.bubble.assistant.typing.live aria-label="The coach is working" { i {} i {} i {} span.status { (status) } }
            }
        }
    })
}
#[derive(Deserialize)]
pub struct SessQ { tag: Option<i64>, err: Option<String> }
pub async fn session(State(st): State<Shared>, Path(id): Path<i64>, Query(q): Query<SessQ>) -> Res<Markup> {
    let Some(sess) = st.db.session_get(id).await? else { return Ok(layout("Chat", "coach", html! { (header("Not found", "", Some("/sessions"))) })) };
    let empty = st.db.session_msgs(id, 1).await?.is_empty();
    let focus = st.db.session_focus(id).await?;
    let ai = st.llm().is_some();
    let can_img = crate::ai::supports_images(st.cfg().ai_provider.as_deref().unwrap_or("anthropic"));
    let block = chat_block(&st, id).await?;
    let list = super::organise::sess_list(&st, Some(id), q.tag, false, &format!("/session/{id}")).await?;
    let (pills, tools) = super::organise::session_tools(&st, id, s(&sess, "title"), q.err.as_deref()).await?;
    Ok(layout("Coach", "coach", html! {
        aside.sesslist aria-label="Chats" { h2 style="margin-top:0" { "Chats" } (list) }
        div.top {
            div.titlebox data-signals="{renaming: false}" {
                p.sub { "Coach" }
                h1.ttl data-show="!$renaming" title="Rename this chat" data-on:click="$renaming = true; setTimeout(() => { const i = document.getElementById('ttlin'); i.focus(); i.select() }, 30)" {
                    span { (s(&sess, "title")) }
                    button.editbtn type="button" aria-label="Rename this chat" {
                        svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" { path d="M12 20h9M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4z" {} }
                    }
                }
                form.titleform method="post" action=(format!("/session/{id}/rename")) data-show="$renaming" style="display:none" data-on:keydown="evt.key === 'Escape' && ($renaming = false)" {
                    input #ttlin type="text" name="title" value=(s(&sess, "title")) maxlength="80" required aria-label="Chat name";
                    button.btn type="submit" { "Save" }
                    button.btn.ghost type="button" data-on:click="$renaming = false" { "Discard" }
                }
            }
            a.btn.ghost.sesslink href="/sessions" { "Chats" }
        }
        (pills)
        (tools)
        @if !ai { div.card.note { "The coach needs an AI. " a href="/setup" { "Connect one" } " (optional). Everything else works without it." } }
        @if empty && ai { div.card.tint { "Ask about last night, today's workout, your goals or an injury. The coach checks your data first, and only recommends changes: you approve them." } }
        @if empty && ai && focus.is_some() {
            div.chips.starters {
                @for q in ["Why is my plan built this way?", "Explain my zones and tempos", "What if I miss a session?", "Should I change anything this week?"] {
                    button.chip type="button" data-on:click=(format!("const t = document.querySelector('.chatinput'); t.value = '{q}'; t.focus()")) { (q) }
                }
            }
        }
        (block)
        @if ai { div data-init=(format!("@get('/session/{id}/events')")) hidden {} }
        @if can_img { input #chatfile type="file" accept="image/*" multiple hidden; }
        form.chatform data-chat method="post" action=(format!("/session/{id}/ask")) data-on:submit=(format!("@post('/session/{id}/send', {{contentType: 'form'}})")) {
            @if can_img { div.attachrow hidden {} input type="hidden" name="imgs" value=""; }
            div class=(if can_img { "composer withattach" } else { "composer" }) {
                @if can_img {
                    button.attachbtn type="button" disabled[!ai] aria-label="Attach a photo" title="Attach a photo" { svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" { rect x="3" y="4" width="18" height="16" rx="3" {} circle cx="9" cy="10" r="1.6" {} path d="M21 16l-5-5-8 8" {} } }
                }
                textarea.chatinput name="q" rows="1" placeholder="Message your coach" required maxlength="2000" autocomplete="off" enterkeyhint="send" aria-label="Message" disabled[!ai] {}
                button.sendbtn disabled[!ai] aria-label="Send" title="Send" { svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" { path d="M12 19V5M5 12l7-7 7 7" {} } }
            }
        }
    }))
}
/// Chat send: saves your message, starts the answer in the background and returns at once.
/// The answer arrives over the session's event stream (`session_events`), also if you leave and come back.
pub async fn session_send(State(st): State<Shared>, Path(id): Path<i64>, Form(f): Form<Ask>) -> Res<Markup> {
    let imgs = if crate::ai::supports_images(st.cfg().ai_provider.as_deref().unwrap_or("anthropic")) { parse_images(&f.imgs) } else { vec![] };
    start_answer_images(&st, id, &f.q, imgs).await?;
    Ok(chat_block(&st, id).await?)
}
/// Saves the question in the chat and starts the coach's answer in the background (no-op when empty, unknown chat, no AI, or the coach is still busy).
pub(super) async fn start_answer(st: &Shared, id: i64, question: &str) -> anyhow::Result<()> {
    start_answer_images(st, id, question, vec![]).await
}
/// Text stored for a message that has photos but no words.
const PHOTO_ONLY: &str = "(photo)";
/// Photos from the chat box: the `imgs` field holds `data:` URLs separated by `|` (the browser resizes them first).
/// At most 3, each at most ~1 MB decoded, and only real JPEG/PNG/WebP bytes (checked by their first bytes, not by the claimed type).
pub(crate) fn parse_images(raw: &str) -> Vec<(String, Vec<u8>)> {
    use base64::Engine as _;
    raw.split('|').filter(|x| !x.is_empty()).take(8).filter_map(|u| {
        let (_, b64) = u.strip_prefix("data:")?.split_once(";base64,")?;
        let data = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
        if data.is_empty() || data.len() > 1_000_000 { return None; }
        let mime = if data.starts_with(&[0xFF, 0xD8, 0xFF]) { "image/jpeg" }
            else if data.starts_with(&[0x89, b'P', b'N', b'G']) { "image/png" }
            else if data.len() > 12 && &data[0..4] == b"RIFF" && &data[8..12] == b"WEBP" { "image/webp" }
            else { return None };
        Some((mime.to_string(), data))
    }).take(3).collect()
}
/// A stored photo (login required like every page); only the three image types above are ever served.
pub async fn chat_image(State(st): State<Shared>, Path(id): Path<i64>) -> Res<Response> {
    let Some((mime, data)) = st.db.image_get(id).await? else { return Ok(StatusCode::NOT_FOUND.into_response()) };
    Ok((
        [(h::CONTENT_TYPE, mime), (h::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()), (h::CONTENT_SECURITY_POLICY, "default-src 'none'; sandbox".to_string()), (h::CACHE_CONTROL, "private, max-age=31536000, immutable".to_string())],
        data,
    ).into_response())
}
pub(super) async fn start_answer_images(st: &Shared, id: i64, question: &str, imgs: Vec<(String, Vec<u8>)>) -> anyhow::Result<()> {
    let mut q = question.trim().chars().take(2000).collect::<String>();
    if q.is_empty() && !imgs.is_empty() { q = PHOTO_ONLY.to_string(); }
    if !q.is_empty() && st.db.session_get(id).await?.is_some() {
        let slot = st.chats.slot(id);
        if st.llm().is_some() && slot.start("Thinking…") {
            let first = st.db.session_msgs(id, 1).await?.is_empty();
            if first && st.db.session_get(id).await?.is_some_and(|x| s(&x, "title") == "New chat") { st.db.session_rename(id, &clean(&q, 50)).await?; }
            let saved = if imgs.is_empty() { st.db.session_log(id, "user", &q).await } else { st.db.session_log_images(id, "user", &q, imgs).await.map(|_| ()) };
            if let Err(e) = saved { slot.finish(); return Err(e); }
            let st2 = st.clone();
            tokio::spawn(async move {
                let slot = st2.chats.slot(id);
                let _done = crate::chatrun::Done(slot.clone());
                if let Err(e) = coach::ask_stream(&st2, id, &|text| slot.set(text)).await {
                    st2.db.session_log(id, "assistant", &format!("⚠ {e:#}")).await.ok();
                }
            });
        }
    }
    Ok(())
}
/// Server-Sent Events for one chat: the current message list now, and again whenever it changes
/// (status of the coach, the finished answer). Datastar applies each event to `#msgs` and reconnects by itself.
pub async fn session_events(State(st): State<Shared>, Path(id): Path<i64>) -> impl IntoResponse {
    use axum::response::sse::{Event, KeepAlive, Sse};
    let rx = st.chats.slot(id).subscribe();
    let stream = futures_util::stream::unfold((st, rx, true), move |(st, mut rx, first)| async move {
        if !first && rx.changed().await.is_err() {
            return None;
        }
        let block = chat_block(&st, id).await.ok()?;
        let data = block.into_string().lines().map(|l| format!("elements {l}")).collect::<Vec<_>>().join("\n");
        let ev = Event::default().event("datastar-patch-elements").data(data);
        Some((Ok::<Event, std::convert::Infallible>(ev), (st, rx, false)))
    });
    (
        [(h::CACHE_CONTROL, "no-cache"), (h::HeaderName::from_static("x-accel-buffering"), "no")],
        Sse::new(stream).keep_alive(KeepAlive::new().interval(std::time::Duration::from_secs(15))),
    )
}
#[derive(Deserialize)]
pub struct Ask { q: String, #[serde(default)] imgs: String }
pub async fn session_ask(State(st): State<Shared>, Path(id): Path<i64>, Form(f): Form<Ask>) -> Res<Redirect> {
    let q = f.q.trim().chars().take(2000).collect::<String>();
    if q.is_empty() || st.db.session_get(id).await?.is_none() { return Ok(Redirect::to("/coach")); }
    let first = st.db.session_msgs(id, 1).await?.is_empty();
    if first && st.db.session_get(id).await?.is_some_and(|x| s(&x, "title") == "New chat") { st.db.session_rename(id, &clean(&q, 50)).await?; }
    if let Err(e) = coach::ask_in(&st, &q, Some(id)).await {
        st.db.session_log(id, "user", &q).await.ok();
        st.db.session_log(id, "assistant", &format!("⚠ {e:#}")).await?;
    }
    Ok(Redirect::to(&format!("/session/{id}")))
}

// ------------------------------------------------------------------ MCP (read data + recommend, opt in, bearer token)
pub async fn mcp_token(State(st): State<Shared>) -> Res<Markup> {
    let mut b = [0u8; 24];
    getrandom::getrandom(&mut b).map_err(|e| anyhow::anyhow!("rng: {e}"))?;
    let token: String = b.iter().map(|x| format!("{x:02x}")).collect();
    st.put_secret("mcp_token", &token).await?;
    st.reload().await?;
    Ok(layout("Token", "more", html! {
        (header("Outside access token", "Shown once", Some("/settings")))
        div.card.note { "Copy this now. It is stored encrypted and cannot be shown again." }
        div.card { code style="word-break:break-all" { (token) } }
        p.muted { "Use it as " code { "Authorization: Bearer <token>" } " on " code { "/mcp" } ". Clients can read your data and send recommendations. They cannot change your schedule." }
    }))
}
/// Who is calling /mcp? Internal = the Claude Code CLI we started ourselves (always allowed, full tool set).
/// Outside = a client with the user's token (only when the user switched outside access on).
#[derive(PartialEq)]
enum Caller { Internal, Outside, Nobody }
async fn mcp_caller(st: &Shared, headers: &HeaderMap) -> Caller {
    let Some(tok) = headers.get(h::AUTHORIZATION).and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer ")) else { return Caller::Nobody };
    if constant_eq(crate::state::internal_token().as_bytes(), tok.as_bytes()) { return Caller::Internal; }
    if st.db.setting_get("mcp_enabled").await.ok().flatten().as_deref() != Some("1") { return Caller::Nobody; }
    let Some(blob) = st.db.secret_get("mcp_token").await.ok().flatten() else { return Caller::Nobody };
    match st.open_secret("mcp_token", &blob) { Some(t) if constant_eq(t.as_bytes(), tok.as_bytes()) => Caller::Outside, _ => Caller::Nobody }
}
fn constant_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}
pub async fn mcp(State(st): State<Shared>, headers: HeaderMap, Json(req): Json<Value>) -> Response {
    let caller = mcp_caller(&st, &headers).await;
    if caller == Caller::Nobody { return (StatusCode::UNAUTHORIZED, "outside access is off or the token is wrong").into_response(); }
    let internal = caller == Caller::Internal;
    let id = req["id"].clone();
    let ok = |r: Value| Json(json!({"jsonrpc": "2.0", "id": id, "result": r})).into_response();
    let method = req["method"].as_str().unwrap_or("");
    if method.starts_with("notifications/") { return StatusCode::ACCEPTED.into_response(); }
    match method {
        "initialize" => ok(json!({"protocolVersion": "2025-03-26", "capabilities": {"tools": {}}, "serverInfo": {"name": "garmin-coach", "version": "0.2"}})),
        "ping" => ok(json!({})),
        "tools/list" => ok(json!({"tools": coach::mcp_tool_list(internal)})),
        "tools/call" => {
            let name = req["params"]["name"].as_str().unwrap_or("");
            let allowed = coach::mcp_tool_list(internal).iter().any(|t| t["name"] == name);
            if !allowed { return Json(json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32602, "message": "unknown tool"}})).into_response(); }
            match coach::run_tool_pub(&st, name, &req["params"]["arguments"], internal).await {
                Ok(v) => ok(json!({"content": [{"type": "text", "text": v.to_string()}]})),
                Err(e) => ok(json!({"isError": true, "content": [{"type": "text", "text": format!("{e:#}")}]})),
            }
        }
        _ => Json(json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "method not found"}})).into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::parse_time;
    #[test]
    fn parses_times() {
        assert_eq!(parse_time("45:00"), Some(2700.0));
        assert_eq!(parse_time("1:45:00"), Some(6300.0));
        assert_eq!(parse_time("90"), Some(90.0));
        assert_eq!(parse_time("abc"), None);
        assert_eq!(parse_time("0"), None);
        assert_eq!(parse_time("1:2:3:4"), None);
    }
}

// ---- web push ----------------------------------------------------------------------------
pub async fn push_key(State(st): State<Shared>) -> Res<String> {
    Ok(st.vapid().await?.public_b64())
}
#[derive(Deserialize)]
pub struct SubKeys { p256dh: String, auth: String }
#[derive(Deserialize)]
pub struct Sub { endpoint: String, keys: Option<SubKeys> }
pub async fn push_subscribe(State(st): State<Shared>, Json(s): Json<Sub>) -> Res<StatusCode> {
    let Some(k) = s.keys else { return Ok(StatusCode::BAD_REQUEST) };
    if !crate::push::endpoint_ok(&s.endpoint) || k.p256dh.len() > 200 || k.auth.len() > 64 { return Ok(StatusCode::BAD_REQUEST); }
    if crate::push::encrypt(b"x", &k.p256dh, &k.auth).is_err() { return Ok(StatusCode::BAD_REQUEST); }
    st.db.push_add(&s.endpoint, &k.p256dh, &k.auth).await?;
    Ok(StatusCode::NO_CONTENT)
}
#[derive(Deserialize)]
pub struct Unsub { endpoint: String }
pub async fn push_unsubscribe(State(st): State<Shared>, Json(s): Json<Unsub>) -> Res<StatusCode> {
    st.db.push_del(&s.endpoint).await?;
    Ok(StatusCode::NO_CONTENT)
}
pub async fn push_test(State(st): State<Shared>) -> Res<Redirect> {
    st.push_all("Coach", "Notifications work on this device.", "/notifications").await;
    Ok(Redirect::to("/settings"))
}
pub async fn service_worker() -> Response {
    let js = format!("const BUILD = {:?};\n{}", build_id(), include_str!("../../static/sw.js"));
    ([(h::CONTENT_TYPE, "text/javascript"), (h::CACHE_CONTROL, "no-cache")], js).into_response()
}

/// Names this build: the app version plus a short hash of everything in /static, computed once at start.
/// Any release or edit of a script, style or icon changes it, so installed apps notice there is something newer.
pub(crate) fn build_id() -> &'static str {
    static ID: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    ID.get_or_init(|| {
        use sha2::{Digest, Sha256};
        fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            if let Ok(rd) = std::fs::read_dir(dir) {
                for e in rd.flatten() {
                    let p = e.path();
                    if p.is_dir() { walk(&p, out) } else { out.push(p) }
                }
            }
        }
        let mut files = vec![];
        walk(std::path::Path::new("static"), &mut files);
        files.sort();
        let mut hash = Sha256::new();
        hash.update(crate::version::epoch().to_be_bytes()); // a rebuilt server is a new version too
        for f in files {
            hash.update(f.to_string_lossy().as_bytes());
            if let Ok(b) = std::fs::read(&f) { hash.update(b) }
        }
        let d = hash.finalize();
        format!("{}-{}", env!("CARGO_PKG_VERSION"), d.iter().take(4).map(|b| format!("{b:02x}")).collect::<String>())
    })
}

/// Percent-encode for a URL query value.
fn enc_query(t: &str) -> String {
    t.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}
#[cfg(test)]
mod enc_tests {
    #[test]
    fn query_encoding() { assert_eq!(super::enc_query("Squat & lift"), "Squat%20%26%20lift"); }
}

#[cfg(test)]
mod target_tests {
    use super::parse_target as p;
    #[test]
    fn forgiving_targets() {
        assert_eq!(p("race", "10", "45:00"), Some(2700.0));
        assert_eq!(p("race", "10", "45"), Some(2700.0));
        assert_eq!(p("race", "10", "sub 45"), Some(2700.0));
        assert_eq!(p("race", "10", "45 min"), Some(2700.0));
        assert_eq!(p("race", "21.1", "1:45"), Some(6300.0));
        assert_eq!(p("race", "21.1", "1h45"), Some(6300.0));
        assert_eq!(p("race", "5", "22:30"), Some(1350.0));
        assert_eq!(p("race", "42.2", "3:59:30"), Some(14370.0));
        assert_eq!(p("weight", "", "75,5 kg"), Some(75.5));
        assert_eq!(p("daily", "steps", "10,000"), Some(10000.0));
        assert_eq!(p("daily", "steps", "10000 steps"), Some(10000.0));
        assert_eq!(p("zone2", "", "70%"), Some(70.0));
        assert_eq!(p("weight", "", "abc"), None);
        assert_eq!(p("race", "5", "fast"), None);
    }
}

#[cfg(test)]
mod image_tests {
    use super::parse_images;
    use base64::Engine as _;
    fn url(bytes: &[u8], mime: &str) -> String { format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)) }
    #[test]
    fn only_real_images_within_limits_pass() {
        let jpg = [0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3];
        let png = [0x89, b'P', b'N', b'G', 1, 2];
        let html = b"<script>alert(1)</script>";
        let raw = [url(&jpg, "image/jpeg"), url(&png, "image/png"), url(html, "image/jpeg"), "garbage".to_string(), url(&jpg, "image/jpeg"), url(&jpg, "image/jpeg")].join("|");
        let got = parse_images(&raw);
        assert_eq!(got.len(), 3, "at most three are looked at, and the fake image is dropped");
        assert_eq!(got[0].0, "image/jpeg");
        assert_eq!(got[1].0, "image/png");
        let big = vec![0xFF, 0xD8, 0xFF].into_iter().chain(std::iter::repeat(0).take(1_000_001)).collect::<Vec<u8>>();
        assert!(parse_images(&url(&big, "image/jpeg")).is_empty(), "too large");
        assert!(parse_images("").is_empty());
    }
}
