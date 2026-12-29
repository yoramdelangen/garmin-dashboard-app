//! The Training page: dated multi-week plans (drafts, adjustment proposals, the active plan as a 4-week calendar).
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

/// Four weeks starting with this week as a table: one column per training day (Monday first, day names only, no dates),
/// one row per ISO week. Days that are not training days are left out unless a session sits on them.
pub fn calendar(sessions: &[Value], from: NaiveDate, weeks: i64, days: &[u32]) -> Markup {
    let start = plan::week_start(from);
    let end = start + Duration::days(7 * weeks - 1);
    let used: Vec<u32> = sessions.iter().filter_map(|x| pdate(x, "date")).filter(|d| *d >= start && *d <= end).map(|d| d.weekday().number_from_monday()).collect();
    let cols: Vec<u32> = (1..=7u32).filter(|d| days.is_empty() || days.contains(d) || used.contains(d)).collect();
    html! {
        div.legend { span { i.easy {} "Easy" } span { i.mod {} "Moderate" } span { i.hard {} "Hard" } span { "✓ done" } span { "Z = heart-rate zone · tap a session" } }
        table.caltab {
            thead { tr { th {} @for d in &cols { th { (&plan::DAY_NAMES[*d as usize - 1][..3]) } } } }
            tbody {
                @for w in 0..weeks {
                    @let ws = start + Duration::days(7 * w);
                    tr {
                        th.wk title=(ws.format("Week of %-d %b").to_string()) { (plan::week_label(ws)) }
                        @for c in &cols {
                            @let d = ws + Duration::days(*c as i64 - 1);
                            @let ds = d.to_string();
                            @let day: Vec<&Value> = sessions.iter().filter(|x| x["date"].as_str() == Some(&ds)).collect();
                            td class=(if d == today() { "now" } else if d < today() { "past" } else { "" }) {
                                @for x in day {
                                    @let done = x["status"] == "done";
                                    a class=(format!("cell {}{}", int_class(x), if x["status"] == "skipped" { " skip" } else { "" })) href=(format!("/training/session/{}", x["id"])) title=(format!("{} · {}", s(x, "name"), s(x, "date"))) {
                                        span.cs { @if done { "✓" } @else if let Some(m) = x["minutes"].as_i64() { (m) "′" } @else { "·" } }
                                        span.nm { (s(x, "name")) }
                                        @if let Some(z) = x["zone"].as_i64() { span.zt { "Z" (z) } }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The five zones with bpm; the highlighted one is the session's zone.
fn zone_table(zones: &[(i64, i64)], mark: Option<i64>) -> Markup {
    html! {
        @if zones.len() == 5 {
            table.zonetab { @for (i, (a, b)) in zones.iter().enumerate() {
                tr class=(if mark == Some(i as i64 + 1) { "on" } else { "" }) { th { "Z" (i + 1) } td { (plan::ZONE_NAMES[i]) } td.r { (a) "–" (b) " bpm" } }
            } }
        } @else { p.muted { "Set your max heart rate in Settings to see zones in bpm." } }
    }
}

/// A message box that grows while you type. Sending opens the chat with your message already in it.
fn ask_box(action: &str, placeholder: &str) -> Markup {
    html! {
        form.askbox method="post" action=(action) {
            div.composer {
                textarea.chatinput name="q" rows="1" required maxlength="2000" placeholder=(placeholder) enterkeyhint="send" aria-label="Question for the coach" autocomplete="off" {}
                button.sendbtn aria-label="Send" title="Send" { svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" { path d="M12 19V5M5 12l7-7 7 7" {} } }
            }
        }
    }
}

fn day_chips(selected: &[u32]) -> Markup {
    html! {
        div.chips role="group" aria-label="Training days" {
            @for d in 1..=7u32 {
                label.daychip { input type="checkbox" name=(format!("d{d}")) value="1" checked[selected.contains(&d)]; span { (&plan::DAY_NAMES[d as usize - 1][..3]) } }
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
                        span.grow { (pdate(x, "date").map(short).unwrap_or_default()) " · " b { (s(x, "name")) } @if let Some(m) = x["minutes"].as_i64() { span.muted { " · " (m) " min" } } @if let Some(z) = x["zone"].as_i64() { span.muted { " · Z" (z) } } }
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
    let pdays = st.db.plan_days().await?;
    let zones = coach::trainplan::hr_zones(st).await;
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
                    @if !s(d, "markdown").is_empty() { p style="margin:.4rem 0 0" { (s(d, "markdown")) } }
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
                    (calendar(&active_sessions, t, 4, &pdays))
                    (ask_box("/plans/ask", "Ask the coach about your plan…"))
                    details.fold { summary { "Training days" span.muted { " · " @if pdays.is_empty() { "any day" } @else { (plan::day_list(&pdays)) } } }
                        form method="post" action="/plans/days" { (day_chips(&pdays)) button.btn.ghost style="margin-top:8px" { "Save days" } }
                        p.muted { "New plans and changes only use these days." }
                    }
                    @let next: Vec<&Value> = active_sessions.iter().filter(|x| x["status"] == "planned" && pdate(x, "date").is_some_and(|d| d >= t)).take(5).collect();
                    @if !next.is_empty() {
                        h2 { "Coming up" }
                        @for x in next {
                            a.item href=(format!("/training/session/{}", x["id"])) { span class=(format!("cs {}", int_class(x))) {} div.grow { b { (s(x, "name")) } span.muted { (pdate(x, "date").map(short).unwrap_or_default()) @if let Some(m) = x["minutes"].as_i64() { " · " (m) " min" } @if let Some(z) = x["zone"].as_i64() { " · Z" (z) } @if !s(x, "pace").is_empty() { " · " (s(x, "pace")) } } } }
                        }
                    }
                    div.row style="margin-top:10px" {
                        form method="post" action=(format!("/plans/{}/cancel", p["id"])) { button.btn.ghost { "Stop this plan" } }
                    }
                    details.fold { summary { "Heart-rate zones" } (zone_table(&zones, None)) }
                }
            } @else if drafts.is_empty() {
                div.card { b { "No plan yet" } p.muted { "Describe a goal below and the coach builds a dated plan you can review first. Until you activate one, your weekly schedule applies." } }
            }
        }
    })
}

pub async fn page(State(st): State<Shared>) -> Res<Markup> {
    let aims = st.db.aims().await?;
    let b = body(&st, "").await?;
    let has_plan = st.db.plan_active().await?.is_some() || !st.db.plan_drafts().await?.is_empty();
    let days = st.db.plan_days().await?;
    let routine = super::pages2::routine(&st).await?;
    let old = st.db.plans(10).await?;
    Ok(layout("Training", "schedule", html! {
        header.top { h1 { "Training" } }
        (b)
        details.card.fold open[!has_plan] {
            summary { b { @if has_plan { "Build a new plan" } @else { "Build a training plan" } } span.muted { " · the coach drafts it, you approve" } }
            form.stack data-on:submit="@post('/plans/generate', {contentType: 'form'})" data-indicator:busy {
                @if !aims.is_empty() {
                    select name="aim_id" aria-label="Goal" {
                        option value="" { "Describe a goal below" }
                        @for a in &aims { option value=(a["id"]) { (s(a, "name")) @if !s(a, "deadline").is_empty() { " · " (s(a, "deadline")) } } }
                    }
                }
                input name="goal" placeholder="Goal, e.g. sub-50 10k in March" maxlength="200";
                span.muted { "Training days" }
                (day_chips(&days))
                div.row {
                    label { "Weeks " input type="number" name="weeks" value="8" min="4" max="12"; }
                    label { "Days/wk " input type="number" name="days_per_week" value="4" min="1" max="7"; }
                }
                button.btn data-attr:disabled="$busy" { "Build a plan" }
                span.muted style="display:none" data-show="$busy" { "Coach is building your plan… this can take a minute." }
            }
        }
        details.card.fold open[!has_plan] {
            summary { b { "Weekly routine" } span.muted { " · applies on days no plan covers" } }
            (routine)
            p style="margin:.8rem 0 0" { a href="/library" { "Workout library" } }
        }
        @if !old.is_empty() {
            details.card.fold {
                summary { b { "Earlier text plans" } span.muted { " · " (old.len()) } }
                @for p in &old {
                    details { summary { b { (s(p, "title")) } span.muted { " · " (p["weeks"]) " wks" } } pre.md { (s(p, "markdown")) } }
                }
            }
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
    #[serde(default)] d1: String, #[serde(default)] d2: String, #[serde(default)] d3: String, #[serde(default)] d4: String,
    #[serde(default)] d5: String, #[serde(default)] d6: String, #[serde(default)] d7: String,
}
impl Gen {
    fn days(&self) -> Vec<u32> {
        [&self.d1, &self.d2, &self.d3, &self.d4, &self.d5, &self.d6, &self.d7].iter().enumerate().filter(|(_, v)| !v.is_empty()).map(|(i, _)| i as u32 + 1).collect()
    }
}
#[derive(Deserialize)]
pub struct DaysForm {
    #[serde(default)] d1: String, #[serde(default)] d2: String, #[serde(default)] d3: String, #[serde(default)] d4: String,
    #[serde(default)] d5: String, #[serde(default)] d6: String, #[serde(default)] d7: String,
}
pub async fn days_save(State(st): State<Shared>, Form(f): Form<DaysForm>) -> Res<Redirect> {
    let g = Gen { goal: String::new(), aim_id: String::new(), weeks: 8, days_per_week: 4, d1: f.d1, d2: f.d2, d3: f.d3, d4: f.d4, d5: f.d5, d6: f.d6, d7: f.d7 };
    st.db.plan_days_set(&g.days()).await?;
    Ok(Redirect::to("/training"))
}
pub async fn generate(State(st): State<Shared>, Form(f): Form<Gen>) -> Res<Markup> {
    let weeks = f.weeks.clamp(4, 12);
    let chosen = f.days();
    if !chosen.is_empty() {
        st.db.plan_days_set(&chosen).await?;
    }
    let pref = st.db.plan_days().await?;
    let days = if pref.is_empty() { f.days_per_week.clamp(1, 7) } else { pref.len() as i64 };
    let aim = f.aim_id.trim().parse::<i64>().ok();
    let goal = crate::web::clean(&f.goal, 200);
    if aim.is_none() && goal.is_empty() {
        return Ok(html! { div #plans { div.error { "Pick a goal or describe one." } } });
    }
    let start = today() + Duration::days(1);
    let prompt = format!(
        "Build a {weeks}-week DATED training plan with {days} sessions per week. Goal: {}{}. Start on {} (the plan must start tomorrow or later).{} \
         First check my recent activities, recovery, open events, schedule and aims with tools, then save the whole plan with ONE create_training_plan call (a draft). \
         Do not activate it. Reply with a 3-sentence summary and say I should review and activate it on the Training page.",
        if goal.is_empty() { "see the linked aim".to_string() } else { goal },
        aim.map(|a| format!(" (aim_id {a})")).unwrap_or_default(),
        start,
        if pref.is_empty() { String::new() } else { format!(" Train ONLY on {} (sessions on other days are rejected).", plan::day_list(&pref)) }
    );
    let summary = coach::ask(&st, &prompt).await.unwrap_or_else(|e| format!("⚠ {e:#}"));
    Ok(body(&st, &summary).await?)
}

pub async fn activate(State(st): State<Shared>, Path(id): Path<i64>) -> Res<Redirect> {
    st.db.plan_activate(id).await?;
    Ok(Redirect::to("/training"))
}
pub async fn discard(State(st): State<Shared>, Path(id): Path<i64>) -> Res<Redirect> {
    st.db.plan_discard(id).await?;
    Ok(Redirect::to("/training"))
}
pub async fn cancel(State(st): State<Shared>, Path(id): Path<i64>) -> Res<Redirect> {
    st.db.plan_cancel(id).await?;
    Ok(Redirect::to("/training"))
}
pub async fn nudge_dismiss(State(st): State<Shared>, Path(id): Path<i64>) -> Res<Redirect> {
    st.db.nudge_set(id, "dismissed").await?;
    Ok(Redirect::to("/training"))
}
/// The athlete said yes to a suggestion: the coach prepares a proposal (still needs a second approval).
pub async fn nudge_accept(State(st): State<Shared>, Path(id): Path<i64>) -> Res<Redirect> {
    let Some(n) = st.db.nudge_get(id).await?.filter(|n| n["status"] == "pending") else { return Ok(Redirect::to("/training")) };
    st.db.nudge_set(id, "accepted").await?;
    let prompt = format!(
        "The athlete agreed to adjust their active training plan (plan_id {}) because: {}. Read the plan with get_training_plan and their recent data and events, \
         then call adjust_training_plan with replacement sessions from {} to the end of the plan (easier where needed, keep the goal in sight). \
         Do NOT activate anything: the athlete approves the before/after on the Training page. Reply with 2 sentences on what you changed and why.",
        n["plan_id"], s(&n, "reason"), s(&n, "from_date")
    );
    if let Err(e) = coach::ask(&st, &prompt).await {
        tracing::warn!("re-plan proposal failed: {e:#}");
    }
    Ok(Redirect::to("/training"))
}

/// One planned session: what it is, in which zone and tempo, with a shortcut to ask the coach about it.
pub async fn session(State(st): State<Shared>, Path(id): Path<i64>) -> Res<Markup> {
    let Some(x) = st.db.planned_one(id).await? else { return Ok(layout("Session", "schedule", html! { (super::pages::header("Session not found", "", Some("/training"))) })) };
    let zones = coach::trainplan::hr_zones(&st).await;
    let z = x["zone"].as_i64().filter(|z| (1..=5).contains(z));
    let (name, status) = (s(&x, "name"), s(&x, "status"));
    Ok(layout("Session", "schedule", html! {
        (super::pages::header(name, &pdate(&x, "date").map(|d| d.format("%A %-d %B").to_string()).unwrap_or_default(), Some("/training")))
        div.card {
            div.row { (pill(match s(&x, "intensity") { "hard" => "Hard", "moderate" => "Moderate", _ => "Easy" }, "")) (pill(s(&x, "kind"), ""))
                @if status == "done" { (pill("Done", "")) } @else if status == "skipped" { (pill("Skipped", "")) } }
            div.facts {
                @if let Some(m) = x["minutes"].as_i64() { div { span.muted { "Duration" } b { (m) " min" } } }
                @if let Some(k) = x["distance_km"].as_f64() { div { span.muted { "Distance" } b { (format!("{k:.1}")) " km" } } }
                @if let Some(z) = z { div { span.muted { "Zone" } b { "Z" (z) " " (plan::ZONE_NAMES[z as usize - 1]) } @if let Some((a, b)) = zones.get(z as usize - 1) { span.muted { (a) "–" (b) " bpm" } } } }
                @if !s(&x, "pace").is_empty() { div { span.muted { "Tempo" } b { (s(&x, "pace")) } } }
            }
            @if !s(&x, "structure").is_empty() { h2 { "Structure" } p { (s(&x, "structure")) } }
            @if !s(&x, "details").is_empty() { h2 { "Notes" } p { (s(&x, "details")) } }
            p.muted { "From " (s(&x, "plan_title")) }
            (ask_box(&format!("/training/session/{id}/ask"), "Ask the coach about this session…"))
            div.row { a.btn.ghost href="/training" { "Back to plan" } }
        }
        @if z.is_some() { div.card { b { "Your heart-rate zones" } (zone_table(&zones, z)) } }
    }))
}

#[derive(Deserialize)]
pub struct AskForm {
    #[serde(default)]
    q: String,
}
async fn plan_chat_id(st: &Shared) -> anyhow::Result<i64> {
    Ok(match st.db.session_by_focus("plan").await? {
        Some(id) => id,
        None => st.db.session_new_focus("Questions about my plan", "plan").await?,
    })
}
/// Opens (or continues) the chat about the whole plan.
pub async fn chat_plan(State(st): State<Shared>) -> Res<Redirect> {
    Ok(Redirect::to(&format!("/session/{}", plan_chat_id(&st).await?)))
}
/// Asks a question about the plan: the message goes into the plan chat and you land there while the coach answers.
pub async fn ask_plan(State(st): State<Shared>, Form(f): Form<AskForm>) -> Res<Redirect> {
    let id = plan_chat_id(&st).await?;
    super::pages2::start_answer(&st, id, &f.q).await?;
    Ok(Redirect::to(&format!("/session/{id}")))
}
async fn session_chat_id(st: &Shared, sid: i64) -> anyhow::Result<Option<i64>> {
    let Some(x) = st.db.planned_one(sid).await? else { return Ok(None) };
    let focus = format!("ps:{sid}");
    Ok(Some(match st.db.session_by_focus(&focus).await? {
        Some(id) => id,
        None => st.db.session_new_focus(&format!("{} · {}", s(&x, "name"), pdate(&x, "date").map(short).unwrap_or_default()), &focus).await?,
    }))
}
/// Opens (or continues) the chat about one planned session.
pub async fn chat_session(State(st): State<Shared>, Path(sid): Path<i64>) -> Res<Redirect> {
    Ok(Redirect::to(&match session_chat_id(&st, sid).await? { Some(id) => format!("/session/{id}"), None => "/training".into() }))
}
pub async fn ask_session(State(st): State<Shared>, Path(sid): Path<i64>, Form(f): Form<AskForm>) -> Res<Redirect> {
    let Some(id) = session_chat_id(&st, sid).await? else { return Ok(Redirect::to("/training")) };
    super::pages2::start_answer(&st, id, &f.q).await?;
    Ok(Redirect::to(&format!("/session/{id}")))
}
