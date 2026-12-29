use maud::{html, Markup, DOCTYPE};
use serde_json::Value;

use crate::{predict::Projection, readiness::Readiness};

/// Applies the saved theme before first paint (cookie `theme`, or `?theme=name` once).
const THEME_BOOT: &str = "(function(){var m=location.search.match(/[?&]theme=(\\w+)/)||document.cookie.match(/(?:^|; )theme=(\\w+)/);var t=m?m[1]:'classic';if(['classic','aurora','paper','orbit','pearl','cockpit'].indexOf(t)<0)t='classic';document.documentElement.setAttribute('data-theme',t);var L=function(r,h){var e=document.querySelector('link[rel='+r+']');if(e)e.setAttribute('href',h)};L('manifest','/static/manifests/'+t+'.json');L('icon','/static/icons/'+t+'-192.png');L('apple-touch-icon','/static/icons/'+t+'-192.png')})()";

const ICONS: [(&str, &str); 5] = [
    ("today", "<path d=\"M3 11l9-7 9 7v9a1 1 0 0 1-1 1h-5v-6H9v6H4a1 1 0 0 1-1-1z\"/>"),
    ("activity", "<path d=\"M5 20V10M12 20V4M19 20v-7\"/>"),
    ("coach", "<path d=\"M21 12a8 8 0 0 1-11.6 7.1L4 20l1-4.6A8 8 0 1 1 21 12z\"/>"),
    ("schedule", "<rect x=\"4\" y=\"5\" width=\"16\" height=\"15\" rx=\"2\"/><path d=\"M4 10h16M9 3v4M15 3v4\"/>"),
    ("more", "<path d=\"M4 7h16M4 12h16M4 17h10\"/>"),
];

/// Shared <head> for every page.
fn head(title: &str) -> Markup {
    html! {
        head {
                    meta charset="utf-8";
                    meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover";
                    meta name="color-scheme" content="light dark";
                    meta name="theme-color" content="#F4F5F2" media="(prefers-color-scheme: light)";
                    meta name="theme-color" content="#0E1412" media="(prefers-color-scheme: dark)";
                    link rel="manifest" href="/static/manifest.json" crossorigin="use-credentials";
                    link rel="icon" href="/static/icon-192.png";
                    link rel="apple-touch-icon" href="/static/icon-192.png";
                    meta name="apple-mobile-web-app-capable" content="yes";
                    script { (maud::PreEscaped(THEME_BOOT)) }
                    link rel="stylesheet" href="/static/app.css";
                    link rel="stylesheet" href="/static/themes.css";
                    script src="/static/theme.js" defer {}
                script src="/static/update.js" defer {}
                    script type="module" src="/static/datastar.js" {}
                    script src="/static/busy.js" defer {}
                    script src="/static/chat.js" defer {}
                    script src="/static/ask.js" defer {}
                    title { (title) " · Coach" }
        }
    }
}

/// A page without the app navigation (sign-in).
pub(crate) fn bare(title: &str, body: Markup) -> Markup {
    html! {
        (DOCTYPE)
        html lang="en" {
            (head(title))
            body.bare { main.bare { (body) } }
        }
    }
}

pub(crate) fn layout(title: &str, active: &str, body: Markup) -> Markup {
    let nav = [("/", "Today", "today"), ("/activity", "Activity", "activity"), ("/coach", "Coach", "coach"), ("/schedule", "Plan", "schedule"), ("/more", "More", "more")];
    let active = match active { "running" => "activity", "plans" | "goals" | "setup" => "more", a => a };
    html! {
        (DOCTYPE)
        html lang="en" {
            (head(title))
            body {
                main { (body) a.pagever href="/settings#appver" title=(format!("{} · {}", crate::version::long(), super::pages2::build_id())) { (crate::version::line()) } }
                nav.tabs {
                    a.brand href="/" { span.logo { svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" { path d="M3 12h4l3-8 4 16 3-8h4" {} } } span.bt { "Coach" } }
                    @for (href, label, key) in nav {
                        a href=(href) class=(if key == active { "on" } else { "" }) {
                            @let icon = ICONS.iter().find(|i| i.0 == key).map(|i| i.1).unwrap_or("");
                            svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" { (maud::PreEscaped(icon)) }
                            span.nl { (label) }
                        }
                    }
                    a.settings href="/settings" { svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" { circle cx="12" cy="12" r="3" {} path d="M12 2v3M12 19v3M2 12h3M19 12h3M4.9 4.9l2.1 2.1M17 17l2.1 2.1M4.9 19.1L7 17M17 7l2.1-2.1" {} } span.nl { "Settings" } }
                    a.navver href="/settings#appver" title=(format!("{} · {}", crate::version::long(), super::pages2::build_id())) { span { "v" (crate::version::VERSION) } @if crate::version::is_dev() { span.dev { "dev " (crate::version::number()) } } }
                }
            }
        }
    }
}

fn f(v: &Value, k: &str) -> Option<f64> {
    v[k].as_f64()
}
fn fmt(x: Option<f64>, dec: usize) -> String {
    x.map(|v| format!("{v:.dec$}")).unwrap_or_else(|| "–".into())
}
fn series(rows: &[Value], k: &str) -> Vec<f64> {
    rows.iter().filter_map(|r| f(r, k)).collect()
}
fn avg(v: &[f64]) -> Option<f64> {
    (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
}

pub fn sparkline(vals: &[f64]) -> Markup {
    if vals.len() < 2 {
        return html! { span.muted { "no data" } };
    }
    let (min, max) = vals.iter().fold((f64::MAX, f64::MIN), |a, &v| (a.0.min(v), a.1.max(v)));
    let span = (max - min).max(1e-9);
    let pts: Vec<String> = vals
        .iter()
        .enumerate()
        .map(|(i, v)| format!("{:.1},{:.1}", i as f64 / (vals.len() - 1) as f64 * 120.0, 30.0 - (v - min) / span * 28.0))
        .collect();
    html! {
        svg.spark viewBox="0 0 120 32" preserveAspectRatio="none" {
            polyline points=(pts.join(" ")) fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round" {}
        }
    }
}

fn tile(label: &str, value: String, unit: &str, spark: &[f64]) -> Markup {
    html! {
        div.tile {
            div.label { (label) }
            div.value { (value) @if !unit.is_empty() { span.unit { " " (unit) } } }
            (sparkline(spark))
        }
    }
}

pub fn dashboard_body(daily: &[Value]) -> Markup {
    let last = daily.last().cloned().unwrap_or(Value::Null);
    html! {
        div #dash {
            div.grid {
                (tile("Sleep", f(&last, "sleep_hours").map(crate::insights::hm).unwrap_or_else(|| "–".into()), "", &series(daily, "sleep_hours")))
                (tile("HRV", fmt(f(&last, "hrv_last_night"), 0), "ms", &series(daily, "hrv_last_night")))
                (tile("Resting HR", fmt(f(&last, "resting_hr"), 0), "bpm", &series(daily, "resting_hr")))
                (tile("Body battery", fmt(f(&last, "body_battery_high"), 0), "max", &series(daily, "body_battery_high")))
                (tile("Stress", fmt(f(&last, "stress_avg"), 0), "avg", &series(daily, "stress_avg")))
                (tile("Steps", fmt(f(&last, "steps"), 0), "", &series(daily, "steps")))
            }
        }
    }
}

fn greeting() -> &'static str {
    use chrono::Timelike;
    match chrono::Local::now().hour() { 5..=11 => "Good morning", 12..=17 => "Good afternoon", _ => "Good evening" }
}

pub fn dashboard(daily: &[Value], garmin_ok: bool, ready: Option<Readiness>, extras: Markup, parts: super::today::Parts) -> Markup {
    layout("Today", "today", html! {
        header.top {
            div.hd { span.eyebrow { (chrono::Local::now().format("%A %-d %B").to_string()) } h1 { (greeting()) } }
            div.hdact {
                button.btn.sm data-on:click="@post('/sync')" data-indicator:syncing data-attr:disabled="$syncing" { "Sync" }
                a.roundbtn href="/notifications" aria-label="Notifications" { svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" { path d="M6 8a6 6 0 1 1 12 0c0 7 3 7 3 9H3c0-2 3-2 3-9zM10 21h4" {} } }
            }
        }
        div #toast {}
        div.dcols { div.dleft {
        @if !garmin_ok { div.error { "Garmin is not connected. Open the " a href="/setup" { "Setup" } " tab." } }
        (parts.night)
        @if let Some(r) = &ready {
            div.ready #call {
                div.score style=(format!("--p:{}", r.score)) { (r.score) }
                div { span.eyebrow { "Today's call" } b { (r.label) } ul.reasons { @for x in &r.reasons { li { (x) } } } }
            }
        }
        (parts.together)
        (parts.checkin)
        (extras)
        } div.dright {
            (dashboard_body(daily))
            h2 { "Summary" }
            div.chips {
                @for d in [7, 30, 90] {
                    button.chip data-on:click=(format!("@get('/summary?days={d}')")) { (d) "d" }
                }
            }
            div #summary data-init="@get('/summary?days=7')" {}
            (parts.feel)
            (parts.ask)
        } }
    })
}

pub fn summary(days: i64, daily: &[Value], acts: &[Value]) -> Markup {
    let km: f64 = acts.iter().filter_map(|a| f(a, "distance_m")).sum::<f64>() / 1000.0;
    html! {
        div.grid {
            (tile("Avg sleep", avg(&series(daily, "sleep_hours")).map(crate::insights::hm).unwrap_or_else(|| "–".into()), "", &[]))
            (tile("Avg HRV", fmt(avg(&series(daily, "hrv_last_night")), 0), "ms", &[]))
            (tile("Avg resting HR", fmt(avg(&series(daily, "resting_hr")), 0), "bpm", &[]))
            (tile("Avg steps", fmt(avg(&series(daily, "steps")), 0), "", &[]))
            (tile("Workouts (recent 100)", acts.len().to_string(), "", &[]))
            (tile("Distance (recent 100)", format!("{km:.0}"), "km", &[]))
        }
        p.muted { "Window: last " (days) " days of daily data." }
    }
}

pub fn bubble(role: &str, text: &str) -> Markup {
    html! { @if role == "assistant" { div class="bubble assistant md" { (super::md::render(text)) } } @else { div class=(format!("bubble {role}")) { (text) } } }
}


pub fn plans_fragment(summary: &str, plans: &[Value]) -> Markup {
    html! {
        div #plans {
            @if !summary.is_empty() { div class="bubble assistant md" { (super::md::render(&summary)) } }
            @for p in plans {
                details.card {
                    summary { b { (p["title"].as_str().unwrap_or("Plan")) } span.muted { " · " (p["weeks"]) " wks" } }
                    pre.md { (p["markdown"].as_str().unwrap_or("")) }
                }
            }
        }
    }
}

pub fn plans(plans: &[Value]) -> Markup {
    layout("Plans", "plans", html! {
        header.top { h1 { "Plans" } }
        form.stack data-on:submit="@post('/plans/generate', {contentType: 'form'})" data-indicator:busy {
            input name="goal" placeholder="Goal, e.g. sub-50 10k in March" required;
            div.row {
                label { "Weeks " input type="number" name="weeks" value="8" min="1" max="24"; }
                label { "Days/wk " input type="number" name="days_per_week" value="4" min="1" max="7"; }
            }
            button.btn data-attr:disabled="$busy" { "Generate plan" }
            span.muted style="display:none" data-show="$busy" { "Coach is thinking…" }
        }
        (plans_fragment("", plans))
    })
}

pub fn goals(rows: &[(Value, Option<Projection>)]) -> Markup {
    layout("Goals", "goals", html! {
        header.top { h1 { "Goals" } }
        @for (g, p) in rows {
            div.card {
                b { (g["name"].as_str().unwrap_or("")) }
                div.muted { (g["metric"].as_str().unwrap_or("")) " → " (g["target"]) " by " (g["deadline"].as_str().unwrap_or("")) }
                @match p {
                    Some(p) => div {
                        "Trend " (format!("{:+.2}", p.slope_per_day)) "/day, now ≈ " (format!("{:.1}", p.current)) ". "
                        @match (p.days_to_target, p.on_track) {
                            (Some(d), Some(true)) => span.ok { "On track: ~" (format!("{d:.0}")) " days to go." },
                            (Some(d), _) => span.warn { "Behind: ~" (format!("{d:.0}")) " days at current trend." },
                            _ => span.warn { "Trend is not moving toward the target." },
                        }
                    },
                    None => div.muted { "Not enough data to project yet." },
                }
            }
        }
        form.stack method="post" action="/goals" {
            input name="name" placeholder="Goal name" required;
            select name="metric" {
                @for m in ["resting_hr", "hrv_last_night", "sleep_hours", "steps", "stress_avg"] { option value=(m) { (m) } }
            }
            div.row {
                input name="target" type="number" step="any" placeholder="Target" required;
                input name="deadline" type="date" required;
            }
            button.btn { "Add goal" }
        }
    })
}
