//! Running pages: the period overview (/running?days=N). One run is shown on the activity page (/activity/{id}), which reuses the parts below.
use super::{views::layout, Res};
use crate::{running as ra, state::Shared};
use axum::{extract::{Path, Query, State}, response::Redirect};
use chrono::{Duration, Local};
use maud::{html, Markup};
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
pub struct Q {
    days: Option<i64>,
}

pub async fn overview(State(st): State<Shared>, Query(q): Query<Q>) -> Res<Markup> {
    let days = match q.days.unwrap_or(30) {
        d @ (7 | 30 | 90 | 180) => d,
        _ => 30,
    };
    let today = Local::now().date_naive();
    let since = (today - Duration::days((2 * days).max(84))).to_string();
    let runs = st.db.runs_since(&since).await?;
    Ok(page(days, &runs, today))
}

/// Old address of a run: one page per activity now.
pub async fn detail(Path(id): Path<i64>) -> Redirect {
    Redirect::to(&format!("/activity/{id}"))
}

fn f(v: &Value, k: &str) -> Option<f64> {
    v[k].as_f64()
}
fn n(x: Option<f64>, dec: usize) -> String {
    x.map(|v| format!("{v:.dec$}")).unwrap_or_else(|| "–".into())
}

/// `better_up`: whether an increase is an improvement (false for pace/HR-at-same-effort style metrics).
fn tile(label: &str, value: String, unit: &str, delta: Option<(f64, bool)>) -> Markup {
    html! {
        div.tile {
            div.label { (label) }
            div.value { (value) span.unit { " " (unit) } }
            @if let Some((d, better_up)) = delta {
                @let good = (d >= 0.0) == better_up;
                div class=(if good { "delta up" } else { "delta down" }) { (if d >= 0.0 { "▲" } else { "▼" }) " " (format!("{:.0}%", d.abs())) " vs prev" }
            }
        }
    }
}

pub(crate) fn zone_bar(z: &[f64; 5]) -> Markup {
    let tot: f64 = z.iter().sum();
    html! {
        @if tot <= 0.0 { p.muted { "No heart-rate zone data." } } @else {
            div.zones { @for (i, s) in z.iter().enumerate() {
                span class=(format!("z{}", i + 1)) style=(format!("width:{:.1}%", s / tot * 100.0)) title=(format!("Z{}: {}", i + 1, ra::fmt_dur(*s))) {}
            } }
            div.legend { @for (i, s) in z.iter().enumerate() {
                span { i class=(format!("z{}", i + 1)) {} "Z" (i + 1) " " (format!("{:.0}%", s / tot * 100.0)) }
            } }
        }
    }
}

fn page(days: i64, runs: &[Value], today: chrono::NaiveDate) -> Markup {
    let (cur, prev) = ra::windows(runs, days, today);
    let weeks = ra::weekly(runs, 12, today);
    let max_km = weeks.iter().map(|w| w.km).fold(1.0, f64::max);
    let from = today + Duration::days(1) - Duration::days(days);
    let in_window = ra::between(runs, from, today + Duration::days(1));
    let eff = ra::efficiency_series(&in_window);
    let d = |c: f64, p: f64| ra::delta_pct(c, p);
    let pace_d = cur.pace_s_per_km.zip(prev.pace_s_per_km).and_then(|(c, p)| ra::delta_pct(c, p));
    let hr_d = cur.avg_hr.zip(prev.avg_hr).and_then(|(c, p)| ra::delta_pct(c, p));
    let eff_d = cur.efficiency.zip(prev.efficiency).and_then(|(c, p)| ra::delta_pct(c, p));
    let bests = ra::bests(&in_window, None);
    layout("Running", "running", html! {
        header.top { h1 { "Running" } }
        div.chips {
            @for dd in [7, 30, 90, 180] {
                a.chip.on[dd == days] href=(format!("/running?days={dd}")) { (dd) "d" }
            }
        }
        @if cur.runs == 0 {
            p.muted { "No runs in the last " (days) " days. Tap Sync on the Today tab" @if runs.is_empty() { " (or run `garmin-coach seed` for demo data)" } "." }
        }
        div.grid {
            (tile("Distance", format!("{:.1}", cur.km), "km", d(cur.km, prev.km).map(|x| (x, true))))
            (tile("Runs", cur.runs.to_string(), "", d(cur.runs as f64, prev.runs as f64).map(|x| (x, true))))
            (tile("Avg pace", ra::fmt_pace(cur.pace_s_per_km), "/km", pace_d.map(|x| (x, false))))
            (tile("Avg HR", n(cur.avg_hr, 0), "bpm", hr_d.map(|x| (x, false))))
            (tile("Time", ra::fmt_dur(cur.secs), "", d(cur.secs, prev.secs).map(|x| (x, true))))
            (tile("Longest", format!("{:.1}", cur.longest_km), "km", d(cur.longest_km, prev.longest_km).map(|x| (x, true))))
            (tile("Elevation", format!("{:.0}", cur.elev_m), "m", d(cur.elev_m, prev.elev_m).map(|x| (x, true))))
            (tile("Training load", format!("{:.0}", cur.load), "", d(cur.load, prev.load).map(|x| (x, true))))
            (tile("Efficiency", n(cur.efficiency, 2), "m/beat", eff_d.map(|x| (x, true))))
        }
        @if eff.len() >= 2 { div.card { div.label { "Efficiency per run (metres per heartbeat, higher is better)" } (super::views::sparkline(&eff)) } }

        h2 { "Weekly distance" }
        div.card {
            div.bars { @for (i, w) in weeks.iter().enumerate() {
                div.bar.now[i == weeks.len() - 1] style=(format!("height:{:.0}%", (w.km / max_km * 100.0).max(2.0)))
                    title=(format!("Week of {}: {:.1} km, {} runs", w.start, w.km, w.runs)) {}
            } }
            div.barlabels { @for w in &weeks { span { (format!("{:.0}", w.km)) } } }
            p.muted { "Last 12 weeks, km per week (last bar = this week so far)." }
            @if let Some((ratio, base)) = ra::ramp(&weeks) {
                p { "This week so far is " b { (format!("{:.0}%", ratio * 100.0)) } " of your previous 4-week average (" (format!("{base:.1}")) " km)." }
            }
        }

        h2 { "Heart-rate zones" }
        div.card {
            (zone_bar(&cur.zones_s))
            @if let Some(e) = cur.easy_share {
                p { "Easy share (Z1–Z2): " b { (format!("{:.0}%", e * 100.0)) } @if let Some(pe) = prev.easy_share { span.muted { " (previous " (format!("{:.0}%", pe * 100.0)) ")" } } ". A common rule of thumb is about 80% easy." }
            }
        }

        h2 { "Running form" }
        div.grid {
            (tile("Cadence", n(cur.cadence, 0), "spm", None))
            (tile("Stride", n(cur.stride_cm, 0), "cm", None))
            (tile("Ground contact", n(cur.gct_ms, 0), "ms", None))
            (tile("VO2max", n(cur.vo2max, 0), "", None))
        }

        @if !bests.is_empty() {
            h2 { "Bests in this period" }
            ul.list { @for b in &bests { li { a href=(format!("/activity/{}", b.id)) { b { (b.label) } div { (b.value) span.muted { " · " (b.date) } } } } } }
        }

        h2 { "Runs" }
        ul.list {
            @for r in in_window.iter().rev() {
                li { a href=(format!("/activity/{}", r["garmin_id"])) {
                    b { (r["name"].as_str().unwrap_or("Run")) } span.muted { " " (r["start"].as_str().unwrap_or("").get(..10).unwrap_or("")) }
                    div { (n(f(r, "distance_m").map(|m| m / 1000.0), 1)) " km · "
                          (ra::fmt_pace(f(r, "distance_m").zip(f(r, "duration_s")).and_then(|(d, s)| ra::pace(d, s)))) "/km · "
                          (n(f(r, "avg_hr"), 0)) " bpm" }
                } }
            }
        }
    })
}

/// Key numbers of a run.
pub(crate) fn run_stats(r: &Value) -> Markup {
    let dist = f(r, "distance_m").unwrap_or(0.0);
    let dur = f(r, "duration_s").unwrap_or(0.0);
    html! {
        div.grid {
            (tile("Distance", format!("{:.2}", dist / 1000.0), "km", None))
            (tile("Time", ra::fmt_dur(dur), "", None))
            (tile("Avg pace", ra::fmt_pace(ra::pace(dist, dur)), "/km", None))
            (tile("Avg / max HR", format!("{} / {}", n(f(r, "avg_hr"), 0), n(f(r, "max_hr"), 0)), "bpm", None))
            (tile("Cadence", n(f(r, "cadence"), 0), "spm", None))
            (tile("Stride", n(f(r, "stride_cm"), 0), "cm", None))
            (tile("Ground contact", n(f(r, "gct_ms"), 0), "ms", None))
            (tile("Elevation", n(f(r, "elev_gain"), 0), "m", None))
            (tile("Training effect", format!("{} / {}", n(f(r, "te_aerobic"), 1), n(f(r, "te_anaerobic"), 1)), "aer / ana", None))
        }
    }
}

/// Key numbers of any other activity (ride, strength, walk ...).
pub(crate) fn generic_stats(a: &Value) -> Markup {
    let dist = f(a, "distance_m").filter(|d| *d > 0.0);
    html! {
        div.grid {
            @if let Some(d) = dist { (tile("Distance", format!("{:.2}", d / 1000.0), "km", None)) }
            (tile("Time", ra::fmt_dur(f(a, "duration_s").unwrap_or(0.0)), "", None))
            (tile("Avg HR", n(f(a, "avg_hr"), 0), "bpm", None))
            (tile("Calories", n(f(a, "calories"), 0), "kcal", None))
        }
    }
}

pub(crate) fn run_zones(r: &Value) -> Markup {
    let zones = [1, 2, 3, 4, 5].map(|i| f(r, &format!("z{i}")).unwrap_or(0.0));
    html! { h2 { "Heart-rate zones" } div.card { (zone_bar(&zones)) } }
}

pub(crate) fn run_intervals(splits: &[Value]) -> Markup {
    let iv = ra::intervals(splits);
    html! {
        @if let Some(i) = &iv {
            h2 { "Interval session" }
            div.card {
                p { b { (i.reps) " reps" } " (" (format!("{:.0}", i.work_m)) " m of work), " (i.rest_laps) " recoveries." }
                p { "Average rep pace " b { (ra::fmt_pace(i.avg_pace)) "/km" } ", best " b { (ra::fmt_pace(i.best_pace)) "/km" }
                    ", first " (ra::fmt_pace(i.first_pace)) " → last " (ra::fmt_pace(i.last_pace)) "." }
                @if let Some(x) = i.fade_pct {
                    p { @if x > 1.0 { span.warn { "Last rep " (format!("{x:.1}")) "% slower than the first (fade)." } }
                        @else if x < -1.0 { span.ok { "Negative split: last rep " (format!("{:.1}", -x)) "% faster than the first." } }
                        @else { span.ok { "Very even reps (within 1%)." } } }
                }
            }
        }
    }
}

pub(crate) fn run_laps(splits: &[Value]) -> Markup {
    let max_speed = splits.iter().filter_map(|s| Some(f(s, "distance_m")? / f(s, "duration_s")?)).fold(0.0, f64::max);
    html! {
        h2 { "Laps & splits" }
        @if splits.is_empty() { p.muted { "No lap data stored for this run yet (it is fetched on the next sync)." } } @else {
            div.card { table.laps {
                thead { tr { th { "#" } th { "Dist" } th { "Time" } th { "Pace" } th { "HR" } } }
                tbody { @for (k, s) in splits.iter().enumerate() {
                    @let sd = f(s, "distance_m").unwrap_or(0.0);
                    @let st = f(s, "duration_s").unwrap_or(0.0);
                    @let kind = s["kind"].as_str().unwrap_or("lap");
                    tr {
                        td { (k + 1) " " span.muted { (kind) }
                            @if max_speed > 0.0 && st > 0.0 { div class=(format!("lapbar {kind}")) style=(format!("width:{:.0}%", (sd / st / max_speed * 100.0).clamp(3.0, 100.0))) {} } }
                        td { (format!("{:.2}", sd / 1000.0)) }
                        td { (ra::fmt_dur(st)) }
                        td { (ra::fmt_pace(ra::pace(sd, st))) }
                        td { (n(f(s, "avg_hr"), 0)) }
                    }
                } }
            } }
        }
    }
}
