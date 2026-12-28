//! Today screen, personal parts: last night in words, the morning check-in, sleep vs. feel, and the "ask your coach" box.
//! Plain forms that POST and redirect (work without JS); `static/ask.js` only adds the suggestion dropdown.
use super::{pages::{num, s}, Res};
use crate::{feel, state::Shared};
use axum::{extract::{Form, State}, response::Redirect};
use chrono::Local;
use maud::{html, Markup};
use serde::Deserialize;
use serde_json::Value;

fn today_str() -> String {
    Local::now().format("%Y-%m-%d").to_string()
}

pub struct Parts {
    pub night: Markup,
    pub together: Markup,
    pub checkin: Markup,
    pub feel: Markup,
    pub ask: Markup,
}

/// Everything the Today page needs from the check-in feature (one place, so `dashboard` and `sync` stay short).
pub async fn parts(st: &Shared, daily: &[Value], ready: Option<i32>) -> anyhow::Result<Parts> {
    let td = today_str();
    let all = st.db.recent_daily(35).await?;
    let cis = st.db.checkins(120).await?;
    let details = st.db.sleep_details(120).await?;
    let ps = feel::pairs_with(&all, &cis, &details);
    let saved = cis.iter().find(|c| s(c, "date") == td).cloned();
    let row = daily.iter().chain(all.iter()).find(|r| s(r, "date") == td).cloned();
    let base: Vec<Value> = all.iter().filter(|r| s(r, "date") != td).cloned().collect();
    let detail = details.iter().find(|d| s(d, "date") == td).cloned();
    let night = night_card(st, row.as_ref(), &base, saved.as_ref(), feel::complete(&ps), ready, detail.as_ref()).await?;
    let together = match (&saved, ready) {
        (Some(c), Some(r)) => together_row(r, c["rested"].as_i64().unwrap_or(3)),
        _ => html! {},
    };
    let rhr_up = {
        let t = row.as_ref().and_then(|r| num(r, "resting_hr"));
        let b: Vec<f64> = base.iter().filter_map(|r| num(r, "resting_hr")).collect();
        t.zip((!b.is_empty()).then(|| b.iter().sum::<f64>() / b.len() as f64)).is_some_and(|(t, b)| t - b >= 3.0)
    };
    let ctx = feel::Ctx {
        hours: row.as_ref().and_then(|r| num(r, "sleep_hours")),
        rested: saved.as_ref().and_then(|c| c["rested"].as_i64()),
        rhr_up,
        battery_low: row.as_ref().and_then(|r| num(r, "body_battery_high")).is_some_and(|b| b < 50.0),
    };
    Ok(Parts { night, together, checkin: checkin_card(saved.as_ref()), feel: feel_card(&ps), ask: ask_card(&ctx) })
}

pub async fn night_card(st: &Shared, row: Option<&Value>, base: &[Value], saved: Option<&Value>, nth: usize, ready: Option<i32>, detail: Option<&Value>) -> anyhow::Result<Markup> {
    let stored = match row.and_then(|r| r["date"].as_str()) {
        Some(d) => st.db.summary_get("sleep", d).await?.map(|v| s(&v, "text").to_string()),
        None => None,
    };
    let synced = row.is_some_and(|r| num(r, "sleep_hours").is_some());
    let (head, body) = feel::night_message(row, base, saved, nth, ready, stored.as_deref(), detail);
    let manual = detail.is_some_and(|d| s(d, "source") == "manual");
    let stages = detail.filter(|_| !manual).and_then(stage_bar);
    Ok(html! {
        div #night.card.tint {
            span.eyebrow { "Last night" @if manual { " · logged by hand" } }
            p.nhead { (head) }
            p style="margin:.3rem 0 0" { (body) }
            @if let Some(b) = stages { (b) }
            div.row style="margin-top:10px" {
                @if synced && !manual { a.btn.ghost href="/sleep" { "Sleep details" } }
                @if !synced { button.btn.sm type="button" data-on:click="@post('/sync')" { "Sync now" } }
            }
            @if !synced || manual {
                details.logbyhand {
                    summary.chip { @if manual { "Change night" } @else { "Log by hand" } }
                    form method="post" action="/sleep/log" {
                        p.muted style="margin:0 0 6px" { "No watch data? Enter roughly when you slept. It's marked as an estimate, and the watch replaces it at the next sync." }
                        div.timerow {
                            label { span.muted { "Went to bed" } input type="time" name="bed" value=(detail.map(|d| s(d, "bed")).filter(|x| !x.is_empty()).unwrap_or("23:00")) required; }
                            label { span.muted { "Woke up" } input type="time" name="wake" value=(detail.map(|d| s(d, "wake")).filter(|x| !x.is_empty()).unwrap_or("07:00")) required; }
                        }
                        button.btn.full style="margin-top:8px" { "Save night" }
                    }
                }
            }
        }
    })
}

/// Deep / light / REM / awake as one proportional bar plus a legend (CSS variables only).
fn stage_bar(d: &Value) -> Option<Markup> {
    let v = |k: &str| num(d, k).filter(|x| *x > 0.0);
    let parts = [("deep", "Deep", v("deep_s")?), ("rem", "REM", v("rem_s")?), ("light", "Light", v("light_s").unwrap_or(0.0)), ("awake", "Awake", v("awake_s").unwrap_or(0.0))];
    let total: f64 = parts.iter().map(|p| p.2).sum();
    Some(html! {
        div.stagebar role="img" aria-label="Sleep stages" { @for (k, _, secs) in &parts { @if *secs > 0.0 { i class=(format!("st-{k}")) style=(format!("width:{:.1}%", secs / total * 100.0)) {} } } }
        div.stagekey { @for (k, label, secs) in &parts { @if *secs > 0.0 { span { i class=(format!("dot st-{k}")) {} (label) " " (crate::insights::hm(secs / 3600.0)) } } } }
    })
}

#[derive(Deserialize)]
pub struct LogForm {
    bed: String,
    wake: String,
}
/// Hand-logged night for this morning. Only when the watch has no sleep for today (the watch is never overwritten).
pub async fn sleep_log(State(st): State<Shared>, Form(f): Form<LogForm>) -> Res<Redirect> {
    let td = today_str();
    if let Some(h) = feel::hours_between(&f.bed, &f.wake) {
        let existing = st.db.recent_daily(2).await?.into_iter().find(|r| s(r, "date") == td);
        let garmin_has = existing.as_ref().is_some_and(|r| num(r, "sleep_hours").is_some())
            && st.db.sleep_details(3).await?.iter().all(|d| s(d, "date") != td || s(d, "source") != "manual");
        if !garmin_has {
            st.db.upsert_daily(&serde_json::json!({"date": td, "sleep_hours": (h * 100.0).round() / 100.0})).await?;
            st.db.sleep_manual_put(&td, f.bed.trim(), f.wake.trim()).await?;
        }
    }
    Ok(Redirect::to("/"))
}

fn together_row(ready: i32, rested: i64) -> Markup {
    let (call, note) = feel::together(ready, rested);
    html! {
        div #together.together {
            div { span.muted { "Watch says" } b { (ready) } }
            div { span.muted { "You say" } b { (rested) " of 5" } }
            div.tog { span.muted { "Together" } b { (call) } }
        }
        @if feel::disagree(ready, rested) { p.muted style="margin:0 0 8px" { span.pill.warn { "Numbers and feeling disagree" } " " (note) } }
    }
}

fn checkin_card(saved: Option<&Value>) -> Markup {
    let rested = saved.and_then(|c| c["rested"].as_i64());
    let legs = saved.map(|c| s(c, "legs")).unwrap_or("");
    let tags: Vec<String> = saved.and_then(|c| serde_json::from_str(s(c, "tags")).ok()).unwrap_or_default();
    let form = html! {
        form method="post" action="/checkin" {
            p.muted style="margin:0 0 6px" { "How rested do you feel?" }
            div.scores.rest {
                @for n in 1..=5i64 {
                    label { input type="radio" name="rested" value=(n) checked[rested == Some(n)] required; span { (n) small { (feel::rested_word(n)) } } }
                }
            }
            p.muted style="margin:10px 0 6px" { "Anything that might matter? (optional)" }
            div.tagrow {
                @for (k, label) in feel::TAGS {
                    label.tagopt { input type="checkbox" name=(format!("t_{k}")) value="1" checked[tags.iter().any(|t| t == k)]; span { (label) } }
                }
            }
            p.muted style="margin:10px 0 6px" { "Legs" }
            div.seg {
                @for (k, label) in feel::LEGS {
                    label.segopt { input type="radio" name="legs" value=(k) checked[legs == k]; span { (label) } }
                }
            }
            button.btn.full style="margin-top:6px" { "Save check-in" }
        }
    };
    html! {
        div.card #checkin {
            @if let Some(r) = rested {
                div.row style="justify-content:space-between;align-items:center" {
                    div { b { "Check-in saved" } br; span.muted { "Rated " (r) " of 5 · " (feel::rested_word(r)) @for t in &tags { " · " (feel::tag_label(t)) } } }
                }
                details { summary.chip style="margin-top:8px" { "Edit" } (form) }
            } @else {
                h2 style="margin:0 0 8px" { "How do you feel this morning?" }
                (form)
            }
        }
    }
}

#[derive(Deserialize)]
pub struct CheckinForm {
    rested: Option<i64>,
    legs: Option<String>,
    t_wake: Option<String>,
    t_alcohol: Option<String>,
    t_meal: Option<String>,
    t_screen: Option<String>,
    t_stress: Option<String>,
    t_hard: Option<String>,
}
pub async fn checkin_post(State(st): State<Shared>, Form(f): Form<CheckinForm>) -> Res<Redirect> {
    if let Some(r) = f.rested.filter(|r| (1..=5).contains(r)) {
        let on = [("wake", &f.t_wake), ("alcohol", &f.t_alcohol), ("meal", &f.t_meal), ("screen", &f.t_screen), ("stress", &f.t_stress), ("hard", &f.t_hard)];
        let tags: Vec<String> = on.iter().filter(|(_, v)| v.is_some()).map(|(k, _)| k.to_string()).collect();
        st.db.checkin_put(&today_str(), r, f.legs.as_deref(), &tags).await?;
    }
    Ok(Redirect::to("/"))
}

/// Scatter of hours slept (x, 3 to 10 h) against how rested (y, 1 to 5). Server-rendered SVG, theme colours only.
fn scatter(ps: &[feel::Pair]) -> Markup {
    let (w, h, l, b) = (300.0, 170.0, 28.0, 22.0);
    let x = |hrs: f64| l + (hrs.clamp(3.0, 10.0) - 3.0) / 7.0 * (w - l - 8.0);
    let y = |r: f64| 8.0 + (5.0 - r) / 4.0 * (h - b - 14.0);
    html! {
        svg.scatter viewBox=(format!("0 0 {w} {h}")) role="img" aria-label="Hours slept against how rested you felt" {
            @for r in 1..=5 { line x1=(l) x2=(w - 8.0) y1=(y(r as f64)) y2=(y(r as f64)) stroke="var(--line)" stroke-width="1" {} text x="0" y=(y(r as f64) + 4.0) font-size="10" fill="var(--mut)" { (r) } }
            @for hrs in [4, 6, 8, 10] { text x=(x(hrs as f64) - 6.0) y=(h - 6.0) font-size="10" fill="var(--mut)" { (hrs) "h" } }
            @for p in ps { @if let Some(hrs) = p.hours { circle cx=(x(hrs)) cy=(y(p.rested as f64)) r="5" fill="var(--acc)" opacity=".85" {} } }
        }
    }
}

fn feel_card(ps: &[feel::Pair]) -> Markup {
    let r = feel::read(ps);
    let pct = (r.n.min(r.needed) * 100 / r.needed) as i64;
    html! {
        div.card #feelcard {
            h2 style="margin:0" { "Sleep & feel" }
            p.muted style="margin:.2rem 0 8px" { "Why can 5 hours feel better than 8? Your check-ins against your nights." }
            (scatter(ps))
            @if !r.ready {
                div.bar role="progressbar" aria-valuemin="0" aria-valuemax=(r.needed) aria-valuenow=(r.n) { i style=(format!("width:{pct}%")) {} }
                p.muted style="margin:.4rem 0" { (r.n) " of " (r.needed) " check-ins for a first read." }
                p.muted style="margin:0" { "Once there are enough I compare: hours, deep sleep, HRV, resting HR, body battery and your tags." }
            } @else {
                p style="margin:.5rem 0 .3rem;font-weight:600" { (r.headline) }
                @for x in &r.factors {
                    div.frow { span { (x.label) } div.bar { i style=(format!("width:{}%", (x.strength * 100.0).round())) {} } span.muted { @if x.positive { "more = more rested" } @else { "more = less rested" } } }
                }
                @if let Some(g) = &r.short { p style="margin:.5rem 0 0" { "Nights of " (g.label) ": you felt rested (4 or 5) after " (g.good) " of " (g.count) "." } }
                @if let Some(g) = &r.long { p style="margin:.2rem 0 0" { "Nights of " (g.label) ": you felt rested after " (g.good) " of " (g.count) "." } }
                p.muted style="margin:.5rem 0 0" { "A pattern across " (r.n) " nights, not a diagnosis." @if r.manual > 0 { " " (r.manual) " of them were logged by hand, so their hours are estimates." } }
            }
        }
    }
}

fn ask_card(ctx: &feel::Ctx) -> Markup {
    let (chips, all) = feel::suggestions(ctx);
    html! {
        div.card #askcard {
            h2 style="margin:0 0 8px" { "Ask your coach" }
            div.chips {
                @for c in &chips { button.chip type="button" data-ask=(c) { (c) } }
            }
            form method="post" action="/ask" #askform autocomplete="off" {
                div.askrow {
                    input type="text" name="q" #askq placeholder="Ask about your sleep, runs or plan" maxlength="500" required autocomplete="off" role="combobox" aria-expanded="false" aria-controls="asklist";
                    button.btn { "Ask" }
                }
                div #asklist.asklist hidden role="listbox" {
                    @for (t, tag) in &all { button.sg type="button" role="option" data-q=(t) { span { (t) } em { (tag) } } }
                }
            }
        }
    }
}

#[derive(Deserialize)]
pub struct AskIn {
    q: String,
}
/// Creates a chat and re-posts the question to it (307 keeps the POST body), so the answer is waiting on the chat page.
pub async fn ask_post(State(st): State<Shared>, Form(f): Form<AskIn>) -> Res<Redirect> {
    if f.q.trim().is_empty() {
        return Ok(Redirect::to("/"));
    }
    let id = st.db.session_new("New chat", false).await?;
    Ok(Redirect::temporary(&format!("/session/{id}/ask")))
}
