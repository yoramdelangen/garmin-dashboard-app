//! Redesign pages: Today extras, activity timeline + reflection, sleep, recommendations, notifications, memory, more, settings.
//! Plain server-rendered HTML + forms that POST and redirect: works without any JavaScript.
use super::{views::layout, Res};
use crate::{insights as ins, state::Shared};
use axum::{
    extract::{Form, Path, Query, State},
    response::Redirect,
};
use chrono::{Datelike, Duration, Local, NaiveDate};
use maud::{html, Markup};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;

pub(super) fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}
pub(super) fn num(v: &Value, k: &str) -> Option<f64> {
    v[k].as_f64()
}
pub(crate) fn parse_date(d: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(d.get(..10).unwrap_or(d), "%Y-%m-%d").ok()
}
pub(super) fn today() -> NaiveDate {
    Local::now().date_naive()
}
pub(super) fn header(title: &str, sub: &str, back: Option<&str>) -> Markup {
    html! {
        div.top {
            div style="display:flex;align-items:center;gap:10px;min-width:0" {
                @if let Some(b) = back {
                    a.btn.ghost href=(b) aria-label="Back" style="width:44px;padding:0" { "‹" }
                }
                div { @if !sub.is_empty() { p.sub { (sub) } } h1 { (title) } }
            }
        }
    }
}
pub(super) fn pill(t: &str, kind: &str) -> Markup {
    html! { span class=(format!("pill {kind}")) { (t) } }
}
pub(super) fn row(href: &str, title: &str, sub: &str, right: Markup) -> Markup {
    html! {
        a.item href=(href) { span.ico { svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" { (maud::PreEscaped(row_icon(href))) } } div.grow { b { (title) } @if !sub.is_empty() { span.muted { (sub) } } } (right) }
    }
}

fn row_icon(href: &str) -> &'static str {
    match href {
        h if h.starts_with("/sleep") => "<path d=\"M20 14A8 8 0 0 1 10 4a8 8 0 1 0 10 10z\"/>",
        h if h.starts_with("/notifications") => "<path d=\"M6 8a6 6 0 1 1 12 0c0 7 3 7 3 9H3c0-2 3-2 3-9zM10 21h4\"/>",
        h if h.starts_with("/schedule") || h.starts_with("/training") => "<rect x=\"4\" y=\"5\" width=\"16\" height=\"15\" rx=\"2\"/><path d=\"M4 10h16M9 3v4M15 3v4\"/>",
        h if h.starts_with("/library") => "<path d=\"M3 9v6M6 7v10M18 7v10M21 9v6M6 12h12\"/>",
        h if h.starts_with("/exercise") => "<rect x=\"3\" y=\"6\" width=\"13\" height=\"12\" rx=\"2\"/><path d=\"M16 10l5-3v10l-5-3\"/>",
        h if h.starts_with("/goals") => "<circle cx=\"12\" cy=\"12\" r=\"9\"/><circle cx=\"12\" cy=\"12\" r=\"4\"/>",
        h if h.starts_with("/zones") => "<path d=\"M12 21s-8-5-8-11a4.5 4.5 0 0 1 8-2.5A4.5 4.5 0 0 1 20 10c0 6-8 11-8 11z\"/>",
        h if h.starts_with("/gear") => "<path d=\"M3 17h18v-3l-4-1-3-4H8l-1 5-4 1z\"/>",
        h if h.starts_with("/settings") => "<circle cx=\"12\" cy=\"12\" r=\"3\"/><path d=\"M12 2v3M12 19v3M2 12h3M19 12h3M4.9 4.9l2.1 2.1M17 17l2.1 2.1M4.9 19.1L7 17M17 7l2.1-2.1\"/>",
        h if h.starts_with("/memory") => "<circle cx=\"12\" cy=\"12\" r=\"9\"/><path d=\"M12 3v18\"/>",
        h if h.starts_with("/setup") || h.starts_with("/mcp") => "<path d=\"M9 3v5M15 3v5M7 8h10v4a5 5 0 0 1-10 0zM12 17v4\"/>",
        h if h.starts_with("/running") || h.starts_with("/activity") => "<path d=\"M3 17l6-8 4 5 3-4 5 7\"/>",
        h if h.starts_with("/changelog") => "<path d=\"M12 3l1.8 5.2L19 10l-5.2 1.8L12 17l-1.8-5.2L5 10l5.2-1.8z\"/>",
        h if h.starts_with("/plans") => "<path d=\"M5 4h14v16H5zM9 9h6M9 13h6\"/>",
        _ => "<path d=\"M9 6l6 6-6 6\"/>",
    }
}

// ------------------------------------------------------------------ Today extras
pub async fn home_extras(st: &Shared) -> anyhow::Result<Markup> {
    let td = today();
    let pending = st.db.recs(Some("pending"), 1).await?;
    let approved: Vec<Value> = st.db.recs(Some("approved"), 3).await?.into_iter().filter(|r| s(r, "date") == td.to_string()).collect();
    let wd = td.weekday().number_from_monday() as i64;
    let plan_today = ins::planned_for(st, td).await?;
    let slots: Vec<Value> = if plan_today.is_some() { vec![] } else { st.db.week_slots().await?.into_iter().filter(|x| x["weekday"].as_i64() == Some(wd)).collect() };
    let mut aims = vec![];
    for a in st.db.aims().await?.iter().take(3) {
        aims.push(ins::aim_view(st, a).await);
    }
    let unread = st.db.notices_unread().await?;
    Ok(html! {
        @if unread > 0 { a.item href="/notifications" { div.grow { b { (unread) " new notification" @if unread > 1 { "s" } } span.muted { "Summaries and recommendations" } } (pill("Open", "")) } }
        @if let Some(r) = pending.first() {
            div.card.tint {
                span.pill.warn { "Recommendation · nothing changes until you approve" }
                p style="margin:.5rem 0 .2rem;font-weight:600" { (s(r, "title")) }
                @let reasons: Vec<String> = serde_json::from_str(s(r, "reasons")).unwrap_or_default();
                @for x in reasons.iter().take(2) { p.muted style="margin:0" { (x) } }
                div.row style="margin-top:10px" {
                    form method="post" action=(format!("/recommendation/{}/approve", r["id"])) { button.btn.full { "Approve" } }
                    form method="post" action=(format!("/recommendation/{}/decline", r["id"])) { button.btn.ghost.full { "Decline" } }
                }
                p style="margin:.6rem 0 0" { a href=(format!("/recommendation/{}", r["id"])) { "See why" } }
            }
        }
        h2 { "Today's plan" }
        @if let Some(ps) = &plan_today {
            @if ps.is_empty() && approved.is_empty() { a.item href="/training" { span.dot.rest {} div.grow { b { "Rest day" } span.muted { "Per your training plan" } } } }
            @for x in ps {
                @let changed = approved.iter().any(|a| s(a, "from_workout") == s(x, "name"));
                a.item href="/training" {
                    span class=(format!("cs {}", match s(x, "intensity") { "hard" => "hard", "moderate" => "mod", _ => "easy" })) {}
                    div.grow {
                        b style=(if changed || x["status"] == "skipped" { "text-decoration:line-through;opacity:.6" } else { "" }) { (s(x, "name")) @if x["status"] == "done" { " ✓" } }
                        span.muted { (s(x, "plan_title")) @if let Some(m) = x["minutes"].as_i64() { " · " (m) " min" } @if let Some(z) = x["zone"].as_i64() { " · Z" (z) } @if !s(x, "pace").is_empty() { " · " (s(x, "pace")) } @if !s(x, "details").is_empty() { " · " (s(x, "details")) } }
                    }
                }
            }
        }
        @if slots.is_empty() && approved.is_empty() && plan_today.is_none() {
            a.item href="/training" { div.grow { b { "Nothing planned today" } span.muted { "Add a workout to your schedule" } } }
        }
        @for a in &approved { div.item { span.dot {} div.grow { b { (s(a, "to_workout")) } span.muted { "Approved change · was " (s(a, "from_workout")) } } } }
        @for x in &slots {
            @let changed = approved.iter().any(|a| s(a, "from_workout") == s(x, "name"));
            a.item href=(format!("/workout/{}", x["workout_id"])) {
                span class=(if s(x, "kind") == "running" { "dot" } else { "dot ex" }) {}
                div.grow { b style=(if changed { "text-decoration:line-through;opacity:.6" } else { "" }) { (s(x, "name")) } span.muted { (s(x, "schedule")) @if let Some(m) = x["minutes"].as_i64() { " · " (m) " min" } } }
            }
        }
        @if !aims.is_empty() {
            h2 { "Goals" }
            @for a in &aims { (aim_card(a)) }
            a.chip href="/goals" { "All goals and add more" }
        }
    })
}

pub(super) fn aim_card(a: &Value) -> Markup {
    let ok = a["ok"].as_bool().unwrap_or(true);
    html! {
        div.card.tight {
            div style="display:flex;justify-content:space-between;gap:8px;align-items:center" { b { (s(a, "name")) } (pill(s(a, "status"), if ok { "" } else { "warn" })) }
            p.muted style="margin:.2rem 0 0;font-size:.85rem" { (s(a, "sub")) }
            div.progress { i style=(format!("width:{}%", a["pct"].as_f64().unwrap_or(0.0))) {} }
        }
    }
}

// ------------------------------------------------------------------ Activity timeline
#[derive(Deserialize)]
pub struct ActQ {
    m: Option<String>,
    w: Option<String>,
}
pub async fn activity(State(st): State<Shared>, Query(q): Query<ActQ>) -> Res<Markup> {
    let acts = st.db.recent_activities(1000).await?;
    let minutes = q.m.as_deref() == Some("min");
    let mut weeks: BTreeMap<NaiveDate, (f64, usize)> = BTreeMap::new();
    for a in &acts {
        if let Some(d) = a["start"].as_str().and_then(parse_date) {
            let wk = d - Duration::days(d.weekday().num_days_from_monday() as i64);
            let e = weeks.entry(wk).or_insert((0.0, 0));
            e.0 += if minutes { num(a, "duration_s").unwrap_or(0.0) / 60.0 } else { num(a, "distance_m").unwrap_or(0.0) / 1000.0 };
            e.1 += 1;
        }
    }
    let this_week = today() - Duration::days(today().weekday().num_days_from_monday() as i64);
    let sel = q.w.as_deref().and_then(parse_date).unwrap_or(this_week);
    let cols: Vec<(NaiveDate, f64)> = (0..52).map(|i| this_week - Duration::days(7 * i)).map(|d| (d, weeks.get(&d).map(|x| x.0).unwrap_or(0.0))).collect();
    let mx = cols.iter().map(|c| c.1).fold(1.0_f64, f64::max);
    let in_week: Vec<&Value> = acts.iter().filter(|a| a["start"].as_str().and_then(parse_date).map(|d| d >= sel && d < sel + Duration::days(7)).unwrap_or(false)).collect();
    let mut scores = BTreeMap::new();
    for a in &in_week {
        let id = a["garmin_id"].as_i64().unwrap_or(0);
        scores.insert(id, st.db.score_of(id).await?.and_then(|x| x["score"].as_i64()));
    }
    let unit = if minutes { "min" } else { "km" };
    Ok(layout("Activity", "activity", html! {
        (header("Activity", "Scroll back through your history", None))
        div.row style="margin:6px 0" {
            a class=(if !minutes { "chip on" } else { "chip" }) href=(format!("/activity?m=km&w={sel}")) { "Distance" }
            a class=(if minutes { "chip on" } else { "chip" }) href=(format!("/activity?m=min&w={sel}")) { "Time" }
            a.chip href="/running" { "Running analytics" }
        }
        div.card style="padding:14px 0 8px 14px" {
            p.label style="margin:0 14px 8px 0" { "Weekly " (if minutes { "minutes" } else { "kilometres" }) }
            div.scroller.rev role="list" {
                @for (d, v) in &cols {
                    a role="listitem" class=(if *d == sel { "col on" } else { "col" }) href=(format!("/activity?m={}&w={}", if minutes { "min" } else { "km" }, d))
                        aria-label=(format!("Week {:02}, from {}, {:.0} {}", d.iso_week().week(), d.format("%-d %b"), v, unit)) {
                        i style=(format!("height:{}px;animation-delay:{}ms", ((v / mx) * 130.0).max(2.0) as i64, 0)) {}
                        (format!("W{:02}", d.iso_week().week()))
                    }
                }
            }
        }
        @let total = weeks.get(&sel).map(|x| x.0).unwrap_or(0.0);
        p.sub { "Week " (format!("{:02}", sel.iso_week().week())) " · " (sel.format("%-d %b").to_string()) " – " ((sel + Duration::days(6)).format("%-d %b").to_string()) }
        div.big { (format!("{:.1}", total)) " " (unit) }
        h2 { "Activities" }
        @if in_week.is_empty() { p.muted { "Nothing recorded this week." } }
        @for a in &in_week {
            @let id = a["garmin_id"].as_i64().unwrap_or(0);
            (row(&format!("/activity/{id}"), s(a, "name"), &format!("{} · {}", s(a, "start").get(..10).unwrap_or(""),
                match num(a, "distance_m") { Some(d) if d > 0.0 => format!("{:.1} km", d / 1000.0), _ => format!("{:.0} min", num(a, "duration_s").unwrap_or(0.0) / 60.0) }),
                match scores.get(&id).copied().flatten() { Some(sc) => pill(&format!("{sc} / 10"), ""), None => pill("Add score", "warn") }))
        }
        script { (maud::PreEscaped("document.querySelector('.scroller .col.on')?.scrollIntoView({inline:'center',block:'nearest'})")) }
    }))
}

#[derive(Deserialize)]
pub struct TabQ {
    tab: Option<String>,
}

/// One page for every activity: the same header and tabs, the parts inside depend on the type.
/// Tabs are plain links (`?tab=laps`, `?tab=feel`), so each one can be linked to.
pub async fn activity_detail(State(st): State<Shared>, Path(id): Path<i64>, Query(tq): Query<TabQ>) -> Res<Markup> {
    let Some(a) = st.db.run_by_id(id).await? else {
        return Ok(layout("Activity", "activity", html! { (header("Not found", "", Some("/activity"))) }));
    };
    let is_run = s(&a, "type").contains("run");
    let tab = match tq.tab.as_deref() {
        Some("laps") if is_run => "laps",
        Some("feel") => "feel",
        _ => "overview",
    };
    let tabs: Vec<(&str, &str)> = if is_run { vec![("overview", "Overview"), ("laps", "Laps"), ("feel", "Feel")] } else { vec![("overview", "Overview"), ("feel", "Feel")] };
    let score = st.db.score_of(id).await?;
    let sc = score.as_ref().and_then(|x| x["score"].as_i64());
    let usual = st.db.avg_score_for_type(s(&a, "type")).await?;
    let summary = match st.db.summary_get("activity", &id.to_string()).await? {
        Some(x) => s(&x, "text").to_string(),
        None => ins::activity_rules(&a, sc, usual),
    };
    let injuries: Vec<Value> = if tab == "feel" { st.db.events(true).await?.into_iter().filter(|e| e["kind"] == "injury").collect() } else { vec![] };
    let splits = if is_run && tab != "feel" { st.db.splits(id).await? } else { vec![] };
    let plan = if is_run && tab != "feel" {
        match st.db.planned_by_activity(id).await? {
            Some(p) => Some(crate::lapcheck::view(&p, &crate::coach::trainplan::hr_zones(&st).await)),
            None => None,
        }
    } else {
        None
    };
    let lap_note = if is_run && splits.is_empty() { st.db.split_note(id).await? } else { None };
    Ok(layout(s(&a, "name"), "activity", html! {
        (header(s(&a, "name"), &format!("{} · {}", s(&a, "start").get(..10).unwrap_or(""), s(&a, "type")), Some("/activity")))
        nav.row aria-label="Sections of this activity" style="margin:6px 0" {
            @for (key, label) in &tabs {
                a class=(if *key == tab { "chip on" } else { "chip" }) aria-current=[(*key == tab).then_some("page")]
                    href=(if *key == "overview" { format!("/activity/{id}") } else { format!("/activity/{id}?tab={key}") }) { (label) }
            }
        }
        @match tab {
            "laps" => { (super::running::run_laps(&splits, plan.as_ref(), lap_note.as_deref())) }
            "feel" => {
                h2 { "How did it feel?" }
                form.stack method="post" action=(format!("/activity/{id}/score")) {
                    div.scores role="radiogroup" aria-label="Score from 1 to 10" {
                        @for n in 1..=10 { label { input type="radio" name="score" value=(n) checked[sc == Some(n)] required; span { (n) } } }
                    }
                    textarea name="note" placeholder="Anything worth remembering? (optional)" maxlength="500" { (score.as_ref().map(|x| s(x, "note")).unwrap_or("")) }
                    button.btn.full { "Save score" }
                }
                @if let Some(u) = usual { p.muted { "Your average score for this kind of workout: " (format!("{u:.1}")) " / 10." } }
                @if !injuries.is_empty() {
                    h2 { "Any pain?" }
                    form.stack method="post" action=(format!("/activity/{id}/pain")) {
                        select name="event_id" aria-label="Injury" { @for e in &injuries { option value=(e["id"]) { (s(e, "title")) } } }
                        select name="pain" aria-label="Pain level" { option value="0" { "No pain at all" } option value="1" { "Mild" } option value="2" { "Moderate" } option value="3" { "Strong" } }
                        button.btn.ghost.full { "Log it" }
                    }
                }
            }
            _ => {
                @if is_run {
                    (super::running::run_stats(&a)) (super::running::run_zones(&a))
                    @if let Some(p) = &plan { (super::running::run_plan_card(&a, &splits, p)) }
                    (super::running::run_laps(&splits, plan.as_ref(), lap_note.as_deref()))
                    (super::running::run_intervals(&splits))
                }
                @else { (super::running::generic_stats(&a)) }
                div.card.tint style="margin-top:12px" { b.tl { "Reflection" } p style="margin:.3rem 0 0" { (summary) } }
                @if sc.is_none() { p { a href=(format!("/activity/{id}?tab=feel")) { "Add how it felt" } } }
            }
        }
    }))
}

#[derive(Deserialize)]
pub struct ScoreForm {
    score: i64,
    note: Option<String>,
}
pub async fn score_post(State(st): State<Shared>, Path(id): Path<i64>, Form(f): Form<ScoreForm>) -> Res<Redirect> {
    if !(1..=10).contains(&f.score) {
        return Ok(Redirect::to(&format!("/activity/{id}?tab=feel")));
    }
    st.db.set_score(id, f.score, f.note.as_deref().unwrap_or("")).await?;
    if let Some(a) = st.db.activity_by_id(id).await? {
        let usual = st.db.avg_score_for_type(s(&a, "type")).await?;
        st.db.summary_put("activity", &id.to_string(), &ins::activity_rules(&a, Some(f.score), usual), "rules").await?;
    }
    Ok(Redirect::to(&format!("/activity/{id}")))
}

#[derive(Deserialize)]
pub struct PainForm {
    event_id: i64,
    pain: i64,
}
const PAIN_FREE_TO_CLOSE: i64 = 5;
pub async fn pain_post(State(st): State<Shared>, Path(id): Path<i64>, Form(f): Form<PainForm>) -> Res<Redirect> {
    st.db.pain_add(f.event_id, &today().to_string(), Some(id), f.pain, "").await?;
    maybe_close(&st, f.event_id).await?;
    Ok(Redirect::to(&format!("/activity/{id}?tab=feel")))
}
/// After 5 pain-free workouts in a row an injury can be closed: we close it and tell the user.
pub(super) async fn maybe_close(st: &Shared, event_id: i64) -> anyhow::Result<()> {
    if let Some(e) = st.db.event_get(event_id).await? {
        if s(&e, "kind") == "injury" && s(&e, "status") == "open" {
            let streak = st.db.pain_free_streak(event_id).await?;
            if streak >= PAIN_FREE_TO_CLOSE {
                st.db.event_close(event_id, &today().to_string()).await?;
                st.notify("injury", "Injury closed", &format!("{PAIN_FREE_TO_CLOSE} pain-free workouts in a row. {} is marked as over.", s(&e, "title")), "/events").await?;
            } else if streak >= 2 && s(&e, "phase") == "acute" {
                st.db.event_set_phase(event_id, "recovery").await?;
            }
        }
    }
    Ok(())
}

// ------------------------------------------------------------------ Sleep
pub async fn sleep(State(st): State<Shared>) -> Res<Markup> {
    let daily = st.db.recent_daily(35).await?;
    let night = daily.iter().rev().find(|r| num(r, "sleep_hours").is_some()).cloned();
    Ok(layout("Sleep", "today", html! {
        (header("Last night", "Sleep summary", Some("/")))
        @if let Some(n) = night {
            @let date = s(&n, "date").to_string();
            @let base: Vec<Value> = daily.iter().filter(|r| s(r, "date") != date).cloned().collect();
            @let avg = |k: &str| { let v: Vec<f64> = base.iter().filter_map(|r| num(r, k)).collect(); (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64) };
            @let text = match st.db.summary_get("sleep", &date).await? { Some(x) => s(&x, "text").to_string(), None => ins::sleep_rules(&n, &base) };
            p.sub { (date) }
            div.grid {
                div.tile { div.label { "Score" } div.value { (num(&n, "sleep_score").map(|x| format!("{x:.0}")).unwrap_or("–".into())) } }
                div.tile { div.label { "Total" } div.value { (num(&n, "sleep_hours").map(ins::hm).unwrap_or("–".into())) } }
                div.tile { div.label { "Resting HR" } div.value { (num(&n, "resting_hr").map(|x| format!("{x:.0}")).unwrap_or("–".into())) span.unit { " bpm" } } }
                div.tile { div.label { "Sleep HR" } div.value { (num(&n, "sleep_avg_hr").map(|x| format!("{x:.0}")).unwrap_or("–".into())) span.unit { " bpm" } } }
            }
            div.card.tint { b.tl { "Summary" } p style="margin:.3rem 0 0" { (text) } }
            h2 { "Against your last 4 weeks" }
            div.card { table.laps {
                thead { tr { th { "" } th { "Last night" } th { "4-wk avg" } } }
                tbody {
                    tr { td { "Sleep" } td { (num(&n, "sleep_hours").map(ins::hm).unwrap_or("–".into())) } td { (avg("sleep_hours").map(ins::hm).unwrap_or("–".into())) } }
                    tr { td { "HRV" } td { (num(&n, "hrv_last_night").map(|x| format!("{x:.0} ms")).unwrap_or("–".into())) } td { (avg("hrv_last_night").map(|x| format!("{x:.0} ms")).unwrap_or("–".into())) } }
                    tr { td { "Avg HR in sleep" } td { (num(&n, "sleep_avg_hr").map(|x| format!("{x:.0}")).unwrap_or("–".into())) } td { (avg("sleep_avg_hr").map(|x| format!("{x:.0}")).unwrap_or("–".into())) } }
                    tr { td { "Resting HR" } td { (num(&n, "resting_hr").map(|x| format!("{x:.0}")).unwrap_or("–".into())) } td { (avg("resting_hr").map(|x| format!("{x:.0}")).unwrap_or("–".into())) } }
                }
            } }
            a.btn.full href="/coach" { "Ask about this night" }
        } @else { p.muted { "No sleep data yet. Sync from the Today tab." } }
    }))
}

// ------------------------------------------------------------------ Recommendations
pub async fn recommendation(State(st): State<Shared>, Path(id): Path<i64>) -> Res<Markup> {
    let Some(r) = st.db.rec_get(id).await? else { return Ok(layout("Recommendation", "today", html! { (header("Not found", "", Some("/"))) })) };
    let reasons: Vec<String> = serde_json::from_str(s(&r, "reasons")).unwrap_or_default();
    let status = s(&r, "status");
    Ok(layout("Recommendation", "today", html! {
        (header(s(&r, "title"), "Recommendation", Some("/")))
        div.cmp {
            div.card { span.label { "PLANNED" } b style="display:block;margin-top:4px" { (if s(&r, "from_workout").is_empty() { "Rest" } else { s(&r, "from_workout") }) } }
            div.card.pick { span.label style="color:var(--acct)" { "SUGGESTED" } b style="display:block;margin-top:4px" { (s(&r, "to_workout")) } }
        }
        h2 { "Why" }
        div.card { @for x in &reasons { p style="margin:.2rem 0" { (x) } } @if reasons.is_empty() { p.muted { "No reasons recorded." } } }
        div.card.note { "Nothing changes in your schedule until you approve. Garmin is read only, so approving updates your plan in this app." }
        @if status == "pending" {
            div.row {
                form method="post" action=(format!("/recommendation/{id}/approve")) { button.btn.full { "Approve" } }
                form method="post" action=(format!("/recommendation/{id}/decline")) { button.btn.ghost.full { "Decline" } }
            }
        } @else { p { "Status: " (pill(status, if status == "approved" { "" } else { "mute" })) } }
        a.btn.ghost.full href="/coach" style="margin-top:10px" { "Ask the coach" }
    }))
}
pub async fn rec_approve(State(st): State<Shared>, Path(id): Path<i64>) -> Res<Redirect> {
    st.db.rec_decide(id, true).await?;
    Ok(Redirect::to(&format!("/recommendation/{id}")))
}
pub async fn rec_decline(State(st): State<Shared>, Path(id): Path<i64>) -> Res<Redirect> {
    st.db.rec_decide(id, false).await?;
    Ok(Redirect::to("/"))
}

// ------------------------------------------------------------------ Notifications
pub async fn notifications(State(st): State<Shared>) -> Res<Markup> {
    let list = st.db.notices(40).await?;
    st.db.notices_read_all().await?;
    Ok(layout("Notifications", "more", html! {
        (header("Notifications", "Inbox", Some("/more")))
        @if list.is_empty() { p.muted { "Nothing yet. Summaries and recommendations show up here after a sync." } }
        @for n in &list {
            (row(s(n, "href"), s(n, "title"), s(n, "body"), if n["read"].as_i64() == Some(0) { pill("New", "") } else { html!{} }))
        }
    }))
}

// ------------------------------------------------------------------ Memory (derived, raw numbers)
pub async fn memory(State(st): State<Shared>) -> Res<Markup> {
    let w = ins::memory_weeks(&st).await?;
    let dash = |v: Option<f64>, f: &dyn Fn(f64) -> String| v.map(f).unwrap_or("–".into());
    Ok(layout("Memory", "more", html! {
        (header("4-week memory", "Raw numbers the coach remembers", Some("/more")))
        div.card.tint { "Only numbers are kept, so the coach has context for its advice. They are read straight from your data." }
        div.card { table.laps {
            thead { tr { th { "Week of" } th { "Sleep" } th { "HRV" } th { "RHR" } th { "Steps" } } }
            tbody { @for r in &w { tr { td { (s(r, "week")) } td { (dash(num(r, "sleep_h"), &ins::hm)) } td { (dash(num(r, "hrv"), &|x| format!("{x:.0}"))) } td { (dash(num(r, "rhr"), &|x| format!("{x:.0}"))) } td { (dash(num(r, "steps"), &|x| format!("{x:.0}"))) } } } }
        } }
        div.card { table.laps {
            thead { tr { th { "Week of" } th { "Workouts" } th { "km" } th { "Minutes" } } }
            tbody { @for r in &w { tr { td { (s(r, "week")) } td { (r["activities"]) } td { (format!("{:.1}", num(r, "km").unwrap_or(0.0))) } td { (format!("{:.0}", num(r, "minutes").unwrap_or(0.0))) } } } }
        } }
    }))
}

// ------------------------------------------------------------------ More + Settings
pub async fn more(State(st): State<Shared>) -> Res<Markup> {
    let unread = st.db.notices_unread().await?;
    let open_events = st.db.events(true).await?.len();
    Ok(layout("More", "more", html! {
        (header("More", "", None))
        h2 { "Daily" }
        (row("/sleep", "Sleep summary", "Last night", html!{}))
        (row("/notifications", "Notifications", "Summaries and recommendations", if unread > 0 { pill(&unread.to_string(), "") } else { html!{} }))
        (row("/memory", "4-week memory", "Raw numbers the coach remembers", html!{}))
        h2 { "Training" }
        (row("/library", "Workout library", "Saved workouts", html!{}))
        (row("/exercises", "Exercise database", "How-to for each exercise", html!{}))
        h2 { "You" }
        (row("/goals", "Goals", "Several at once, with a planner", html!{}))
        (row("/zones", "Heart-rate zones", "Defined here", html!{}))
        (row("/gear", "Gear", "Shoes and wear", html!{}))
        (row("/events", "Life events", "Injury, baby, night shifts", if open_events > 0 { pill(&format!("{open_events} open"), "warn") } else { html!{} }))
        (row("/sessions", "Chat sessions", "All your chats with the coach", html!{}))
        (row("/settings", "Settings", "AI, Garmin, notifications, access", html!{}))
        h2 { "About" }
        (row("/changelog", "What's new", &format!("Version {}", super::changelog::VERSION), html!{}))
    }))
}

fn toggle(name: &str, label: &str, sub: &str, on: bool) -> Markup {
    html! {
        label.item.toggle { div.grow { b { (label) } span.muted { (sub) } } input type="checkbox" name=(name) checked[on] style="width:28px;min-height:28px"; }
    }
}
pub async fn settings(State(st): State<Shared>, axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, String>>) -> Res<Markup> {
    let g = |k: &'static str, d: bool| { let st = st.clone(); async move { st.db.setting_get(k).await.ok().flatten().map(|v| v == "1").unwrap_or(d) } };
    let (n1, n2, n3) = (g("notify_morning", true).await, g("notify_reco", true).await, g("notify_gear", false).await);
    let mcp = g("mcp_enabled", false).await;
    let sm = st.db.setting_get("summary_model").await?.unwrap_or_default();
    let provider = st.cfg().ai_provider.unwrap_or_else(|| "anthropic".into());
    let models: Vec<String> = st.db.setting_get(&format!("models_{provider}")).await?.map(|x| x.lines().filter(|l| !l.is_empty()).map(String::from).collect()).unwrap_or_default();
    let signed = st.db.login_count().await.unwrap_or(0);
    let twofa = super::twofa::enabled(&st).await;
    let recovery = st.db.recovery_count().await.unwrap_or(0);
    let twofa_bad = q.get("twofa").is_some_and(|v| v == "bad");
    let passkeys = st.db.passkey_list().await.unwrap_or_default();
    Ok(layout("Settings", "more", html! {
        (header("Settings", "", Some("/more")))
        (row("/setup", "AI and Garmin", &format!("Garmin {} · AI {}", if st.garmin().configured() { "connected" } else { "not connected" }, if st.llm().is_some() { "connected" } else { "off" }), html!{}))
        form.stack method="post" action="/settings" {
            h2 { "Notifications" }
            (toggle("notify_morning", "Morning summary", "A card on Today, and an inbox entry", n1))
            (toggle("notify_reco", "Recommendations", "When the coach suggests a change", n2))
            (toggle("notify_gear", "Gear and goals", "Replace warnings and goal checks", n3))
            h2 { "Summaries" }
            @if models.is_empty() { p.muted { "Add an AI key to choose a separate, cheaper model for summaries." } }
            @else {
                label.f { "Model for summaries (the coach chat keeps its own model)"
                    select name="summary_model" { option value="" selected[sm.is_empty()] { "Same as the coach" } @for m in &models { option value=(m) selected[*m == sm] { (m) } } } }
            }
            h2 { "Outside access (MCP)" }
            (toggle("mcp_enabled", "Allow outside AI clients", "Off by default. They can read your data and send recommendations, nothing else.", mcp))
            @if mcp { p.muted { "Address: " code { "/mcp" } " with an " code { "Authorization: Bearer" } " token. Save the settings first, then create a token." } }
            button.btn.full { "Save" }
        }
        section.card #themecard {
            h2 style="margin-top:0" { "Appearance" }
            p.muted { "Pick a look. It is saved on this device. Classic follows your phone or computer setting for light and dark." }
            div.themes {
                @for (key, name, sub) in [("classic", "Classic", "Calm teal, light or dark"), ("aurora", "Aurora", "Glass and glow"), ("paper", "Paper", "Editorial, warm"), ("orbit", "Orbit", "Black and neon lime"), ("pearl", "Pearl", "Bright and playful"), ("cockpit", "Cockpit", "Technical HUD")] {
                    button.themebtn type="button" data-theme-set=(key) aria-pressed="false" { i class=(format!("sw-{key}")) {} span { (name) small { (sub) } } }
                }
            }
        }
        section.card #pushcard {
            h2 { "Push notifications" }
            p.muted #pushstate { "Get the morning summary and recommendations on this device." }
            button.btn.full #pushbtn type="button" style="display:none" { "Turn on for this device" }
            form method="post" action="/push/test" { button.btn.ghost.full { "Send a test" } }
            p.muted { "iPhone: add the app to your Home Screen first (Share, Add to Home Screen)." }
        }
        section.card #signin {
            h2 { "Sign-in" }
            p.muted { "You stay signed in on this device for " (crate::db::LOGIN_DAYS) " days after you last open the app. " (signed) " active sign-in(s) in total." }
            @for k in &passkeys {
                div.pk {
                    div { b { (k["name"].as_str().unwrap_or("Passkey")) } br; span.muted { "Added " (k["created"].as_str().unwrap_or("").get(..10).unwrap_or("")) @if let Some(l) = k["last_used"].as_str() { " · used " (l.get(..10).unwrap_or("")) } } }
                    form method="post" action="/passkey/delete" onsubmit="return confirm('Remove this passkey?')" { input type="hidden" name="id" value=(k["id"].as_str().unwrap_or("")); button.btn.ghost { "Remove" } }
                }
            }
            div #pkadd hidden {
                input #pkname type="text" placeholder="Name, e.g. iPhone" maxlength="40";
                button.btn.full #pkaddbtn type="button" { "Add a passkey on this device" }
            }
            p.muted #pkmsg role="status" { "Passkeys need an https address (or localhost)." }
            h3 { "Two-step verification" }
            @if twofa {
                p.muted { "On. You need a code from your authenticator app after the password. " (recovery) " recovery code(s) left." }
                @if twofa_bad { div.error role="alert" { "That code is not right." } }
                form.stack method="post" action="/2fa/codes" {
                    input type="text" name="code" inputmode="text" autocomplete="one-time-code" placeholder="Code from the app" maxlength="14" required;
                    button.btn.ghost.full { "Make new recovery codes" }
                }
                form.stack method="post" action="/2fa/disable" onsubmit="return confirm('Turn off two-step verification?')" {
                    input type="text" name="code" inputmode="text" autocomplete="one-time-code" placeholder="Code from the app" maxlength="14" required;
                    button.btn.ghost.full { "Turn off" }
                }
            } @else {
                p.muted { "Ask for a code from an authenticator app after the password." }
                form method="post" action="/2fa/start" { button.btn.ghost.full { "Set up an authenticator app" } }
            }
            form method="post" action="/login/device" { button.btn.ghost.full { "Sign in another device with a QR code" } }
            script src="/static/passkey.js" defer {}
            form method="post" action="/logout" { button.btn.ghost.full { "Sign out" } }
            form method="post" action="/logout" { input type="hidden" name="all" value="1"; button.btn.ghost.full { "Sign out on all devices" } }
        }
        section.card #appver {
            h2 { "App version" }
            p.muted { (crate::version::long()) br; "Build id " code { (super::pages2::build_id()) } }
            button.btn.ghost.full #updcheck type="button" { "Check for updates" }
            p.muted #updstate role="status" {}
        }
        script src="/static/push.js" defer {}
        @if mcp { form method="post" action="/settings/mcp-token" { button.btn.ghost.full { "Create a new outside-access token" } } }
    }))
}
#[derive(Deserialize)]
pub struct SettingsForm {
    notify_morning: Option<String>,
    notify_reco: Option<String>,
    notify_gear: Option<String>,
    mcp_enabled: Option<String>,
    summary_model: Option<String>,
}
pub async fn settings_post(State(st): State<Shared>, Form(f): Form<SettingsForm>) -> Res<Redirect> {
    for (k, v) in [("notify_morning", &f.notify_morning), ("notify_reco", &f.notify_reco), ("notify_gear", &f.notify_gear), ("mcp_enabled", &f.mcp_enabled)] {
        st.db.setting_put(k, if v.is_some() { "1" } else { "0" }).await?;
    }
    if let Some(m) = f.summary_model {
        let provider = st.cfg().ai_provider.unwrap_or_else(|| "anthropic".into());
        let list = st.db.setting_get(&format!("models_{provider}")).await?.unwrap_or_default();
        if m.is_empty() || list.lines().any(|l| l == m) {
            st.db.setting_put("summary_model", &m).await?;
            st.reload().await?;
        }
    }
    Ok(Redirect::to("/settings"))
}
