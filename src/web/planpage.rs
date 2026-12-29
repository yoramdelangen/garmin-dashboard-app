//! The Plan page: dated multi-week plans (drafts, adjustment proposals, the active plan as a 4-week calendar).
use super::pages::{pill, s};
use super::{views::layout, Res};
use crate::{coach, plan, state::Shared};
use axum::{
    extract::{Form, Path, State},
    response::Redirect,
};
use chrono::{Datelike, Duration, Local, NaiveDate};
use maud::{html, Markup};
use serde::Deserialize;
use serde_json::Value;

fn today() -> NaiveDate {
    Local::now().date_naive()
}
fn pdate(v: &Value, k: &str) -> Option<NaiveDate> {
    v[k].as_str().and_then(plan::pd)
}
fn int_class(v: &Value) -> &'static str {
    match v["intensity"].as_str().unwrap_or("easy") {
        "hard" => "hard",
        "moderate" => "mod",
        _ => "easy",
    }
}
fn short(d: NaiveDate) -> String {
    d.format("%a %-d %b").to_string()
}

/// Four weeks starting with this week, with ISO week numbers. Each day shows its sessions as small coloured pills (minutes).
pub fn calendar(sessions: &[Value], from: NaiveDate, weeks: i64) -> Markup {
    let start = plan::week_start(from);
    html! {
        div.legend { span { i.easy {} "Easy" } span { i.mod {} "Moderate" } span { i.hard {} "Hard" } span { "✓ done" } }
        div.cal {
            div.calh { span {} @for d in ["M", "T", "W", "T", "F", "S", "S"] { span { (d) } } }
            @for w in 0..weeks {
                @let ws = start + Duration::days(7 * w);
                div.calw {
                    span.wk title=(ws.format("Week of %-d %b").to_string()) { (plan::week_label(ws)) }
                    @for i in 0..7 {
                        @let d = ws + Duration::days(i);
                        @let ds = d.to_string();
                        @let day: Vec<&Value> = sessions.iter().filter(|x| x["date"].as_str() == Some(&ds)).collect();
                        div class=(if d == today() { "cd now" } else if d < today() { "cd past" } else { "cd" }) {
                            span.n { (d.day()) }
                            @for x in day {
                                @let done = x["status"] == "done";
                                span class=(format!("cs {}{}", int_class(x), if x["status"] == "skipped" { " skip" } else { "" })) title=(format!("{} · {}", s(x, "name"), s(x, "date"))) {
                                    @if done { "✓" } @else if let Some(m) = x["minutes"].as_i64() { (m) } @else { "·" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn week_cards(sessions: &[Value]) -> Markup {
    let mut weeks: Vec<(NaiveDate, Vec<&Value>)> = vec![];
    for x in sessions {
        let Some(d) = pdate(x, "date") else { continue };
        let w = plan::week_start(d);
        match weeks.last_mut() {
            Some((lw, v)) if *lw == w => v.push(x),
            _ => weeks.push((w, vec![x])),
        }
    }
    html! {
        @for (w, v) in &weeks {
            @let total: i64 = v.iter().map(|x| x["minutes"].as_i64().unwrap_or(0)).sum();
            div.wkcard {
                div.wkh { b { (plan::week_label(*w)) } span.muted { " · from " (w.format("%-d %b")) " · " (total) " min" } }
                @for x in v {
                    div.wks {
                        span class=(format!("cs {}", int_class(x))) {}
                        span.grow { (pdate(x, "date").map(short).unwrap_or_default()) " · " b { (s(x, "name")) } @if let Some(m) = x["minutes"].as_i64() { span.muted { " · " (m) " min" } } }
                    }
                    @if !s(x, "details").is_empty() { p.muted.wkd { (s(x, "details")) } }
                }
            }
        }
    }
}

async fn body(st: &Shared, summary: &str) -> anyhow::Result<Markup> {
    let t = today();
    st.db.plans_close_finished(&t.to_string()).await?;
    let active = st.db.plan_active().await?;
    let drafts = st.db.plan_drafts().await?;
    let nudge = st.db.nudge_pending().await?;
    let old = st.db.plans(10).await?;
    let mut active_sessions = vec![];
    if let Some(p) = &active {
        active_sessions = st.db.plan_sessions(p["id"].as_i64().unwrap_or(0)).await?;
    }
    let mut draft_views = vec![];
    for d in &drafts {
        let id = d["id"].as_i64().unwrap_or(0);
        let ss = st.db.plan_sessions(id).await?;
        let before: Vec<Value> = match (d["replaces"].as_i64(), pdate(d, "start_date")) {
            (Some(old_id), Some(from)) => st.db.plan_sessions(old_id).await?.into_iter().filter(|x| pdate(x, "date").is_some_and(|dd| dd >= from) && x["status"] == "planned").collect(),
            _ => vec![],
        };
        draft_views.push((d.clone(), ss, before));
    }
    Ok(html! {
        div #plans {
            @if !summary.is_empty() { div class="bubble assistant md" { (super::md::render(summary)) } }
            @if let Some(n) = &nudge {
                div.card.tint {
                    span.pill.warn { "Suggestion · nothing changes until you approve" }
                    p style="margin:.5rem 0 .2rem;font-weight:600" { "Adjust your plan from " (pdate(n, "from_date").map(short).unwrap_or_default()) "?" }
                    p.muted style="margin:0" { (s(n, "reason")) }
                    div.row style="margin-top:10px" {
                        form data-on:submit=(format!("@post('/plans/nudge/{}/accept', {{contentType: 'form'}})", n["id"])) data-indicator:busyn { button.btn.full data-attr:disabled="$busyn" { "Yes, propose changes" } }
                        form method="post" action=(format!("/plans/nudge/{}/dismiss", n["id"])) { button.btn.ghost.full { "Not now" } }
                    }
                    span.muted style="display:none" data-show="$busyn" { "Coach is preparing a proposal…" }
                }
            }
            @for (d, ss, before) in &draft_views {
                @let adj = d["replaces"].as_i64().is_some();
                div.card.tint {
                    span.pill.warn { @if adj { "Proposed change · your plan stays as it is until you approve" } @else { "Draft · nothing changes until you activate" } }
                    p style="margin:.5rem 0 .2rem;font-weight:600" { (s(d, "title")) }
                    p.muted style="margin:0" { (s(d, "start_date")) " → " (s(d, "end_date")) " · " (ss.len()) " sessions" }
                    @if !s(d, "summary").is_empty() { p style="margin:.4rem 0 0" { (s(d, "summary")) } }
                    @if adj {
                        details open { summary { "Before (" (before.len()) " sessions)" } (week_cards(before)) }
                        details open { summary { "After (" (ss.len()) " sessions)" } (week_cards(ss)) }
                    } @else {
                        details { summary { "Show all weeks" } (week_cards(ss)) }
                    }
                    div.row style="margin-top:10px" {
                        form method="post" action=(format!("/plans/{}/activate", d["id"])) { button.btn.full { @if adj { "Approve change" } @else if active.is_some() { "Activate (replaces current plan)" } @else { "Activate" } } }
                        form method="post" action=(format!("/plans/{}/discard", d["id"])) { button.btn.ghost.full { "Discard" } }
                    }
                }
            }
            @if let Some(p) = &active {
                @let done = active_sessions.iter().filter(|x| x["status"] == "done").count();
                @let due = active_sessions.iter().filter(|x| pdate(x, "date").is_some_and(|d| d <= t)).count();
                div.card {
                    div.row { div.grow { b { (s(p, "title")) } br; span.muted { (s(p, "start_date")) " → " (s(p, "end_date")) } } (pill("Active", "")) }
                    p.muted style="margin:.4rem 0" { (done) " of " (due) " sessions done so far · replaces your weekly schedule on these dates" }
                    (calendar(&active_sessions, t, 4))
                    @let next: Vec<&Value> = active_sessions.iter().filter(|x| x["status"] == "planned" && pdate(x, "date").is_some_and(|d| d >= t)).take(5).collect();
                    @if !next.is_empty() {
                        h2 { "Coming up" }
                        @for x in next {
                            div.item { span class=(format!("cs {}", int_class(x))) {} div.grow { b { (s(x, "name")) } span.muted { (pdate(x, "date").map(short).unwrap_or_default()) @if let Some(m) = x["minutes"].as_i64() { " · " (m) " min" } @if !s(x, "details").is_empty() { " · " (s(x, "details")) } } } }
                        }
                    }
                    form method="post" action=(format!("/plans/{}/cancel", p["id"])) style="margin-top:10px" { button.btn.ghost { "Stop this plan" } }
                }
            } @else if drafts.is_empty() {
                div.card { b { "No plan yet" } p.muted { "Describe a goal below and the coach builds a dated plan you can review first. Until you activate one, your weekly schedule applies." } }
            }
            @if !old.is_empty() {
                h2 { "Earlier text plans" }
                @for p in &old {
                    details.card { summary { b { (s(p, "title")) } span.muted { " · " (p["weeks"]) " wks" } } pre.md { (s(p, "markdown")) } }
                }
            }
        }
    })
}

pub async fn page(State(st): State<Shared>) -> Res<Markup> {
    let aims = st.db.aims().await?;
    let b = body(&st, "").await?;
    Ok(layout("Plans", "plans", html! {
        header.top { h1 { "Plan" } }
        (b)
        h2 { "New plan" }
        form.stack data-on:submit="@post('/plans/generate', {contentType: 'form'})" data-indicator:busy {
            @if !aims.is_empty() {
                select name="aim_id" aria-label="Goal" {
                    option value="" { "Describe a goal below" }
                    @for a in &aims { option value=(a["id"]) { (s(a, "name")) @if !s(a, "deadline").is_empty() { " · " (s(a, "deadline")) } } }
                }
            }
            input name="goal" placeholder="Goal or focus, e.g. sub-50 10k in March (optional with a goal above)" maxlength="200";
            div.row {
                label { "Weeks " input type="number" name="weeks" value="8" min="4" max="12"; }
                label { "Days/wk " input type="number" name="days_per_week" value="4" min="1" max="7"; }
            }
            button.btn data-attr:disabled="$busy" { "Build a plan" }
            span.muted style="display:none" data-show="$busy" { "Coach is building your plan… this can take a minute." }
        }
    }))
}

#[derive(Deserialize)]
pub struct Gen {
    #[serde(default)]
    goal: String,
    #[serde(default)]
    aim_id: String,
    weeks: i64,
    days_per_week: i64,
}
pub async fn generate(State(st): State<Shared>, Form(f): Form<Gen>) -> Res<Markup> {
    let weeks = f.weeks.clamp(4, 12);
    let days = f.days_per_week.clamp(1, 7);
    let aim = f.aim_id.trim().parse::<i64>().ok();
    let goal = crate::web::clean(&f.goal, 200);
    if aim.is_none() && goal.is_empty() {
        return Ok(html! { div #plans { div.error { "Pick a goal or describe one." } } });
    }
    let start = today() + Duration::days(1);
    let prompt = format!(
        "Build a {weeks}-week DATED training plan with {days} sessions per week. Goal: {}{}. Start on {} (the plan must start tomorrow or later). \
         First check my recent activities, recovery, open events, schedule and aims with tools, then save the whole plan with ONE create_training_plan call (a draft). \
         Do not activate it. Reply with a 3-sentence summary and say I should review and activate it on the Plan page.",
        if goal.is_empty() { "see the linked aim".to_string() } else { goal },
        aim.map(|a| format!(" (aim_id {a})")).unwrap_or_default(),
        start
    );
    let summary = coach::ask(&st, &prompt).await.unwrap_or_else(|e| format!("⚠ {e:#}"));
    Ok(body(&st, &summary).await?)
}

pub async fn activate(State(st): State<Shared>, Path(id): Path<i64>) -> Res<Redirect> {
    st.db.plan_activate(id).await?;
    Ok(Redirect::to("/plans"))
}
pub async fn discard(State(st): State<Shared>, Path(id): Path<i64>) -> Res<Redirect> {
    st.db.plan_discard(id).await?;
    Ok(Redirect::to("/plans"))
}
pub async fn cancel(State(st): State<Shared>, Path(id): Path<i64>) -> Res<Redirect> {
    st.db.plan_cancel(id).await?;
    Ok(Redirect::to("/plans"))
}
pub async fn nudge_dismiss(State(st): State<Shared>, Path(id): Path<i64>) -> Res<Redirect> {
    st.db.nudge_set(id, "dismissed").await?;
    Ok(Redirect::to("/plans"))
}
/// The athlete said yes to a suggestion: the coach prepares a proposal (still needs a second approval).
pub async fn nudge_accept(State(st): State<Shared>, Path(id): Path<i64>) -> Res<Redirect> {
    let Some(n) = st.db.nudge_get(id).await?.filter(|n| n["status"] == "pending") else { return Ok(Redirect::to("/plans")) };
    st.db.nudge_set(id, "accepted").await?;
    let prompt = format!(
        "The athlete agreed to adjust their active training plan (plan_id {}) because: {}. Read the plan with get_training_plan and their recent data and events, \
         then call adjust_training_plan with replacement sessions from {} to the end of the plan (easier where needed, keep the goal in sight). \
         Do NOT activate anything: the athlete approves the before/after on the Plan page. Reply with 2 sentences on what you changed and why.",
        n["plan_id"], s(&n, "reason"), s(&n, "from_date")
    );
    if let Err(e) = coach::ask(&st, &prompt).await {
        tracing::warn!("re-plan proposal failed: {e:#}");
    }
    Ok(Redirect::to("/plans"))
}
