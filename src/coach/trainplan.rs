//! Coach tools for dated multi-week plans. Internal only (never in OUTSIDE_TOOLS).
//! `create`/`adjust` only save a DRAFT; nothing reaches Today or the calendar until the athlete activates it.
use crate::{db::NewSession, plan, state::AppState};
use anyhow::{bail, Result};
use chrono::{Duration, Local, NaiveDate};
use serde_json::{json, Value};

/// Days that open, dated life events (trips, night shifts…) occupy. Injuries are handled by the coach, not blocked wholesale.
pub async fn blocked_dates(st: &AppState) -> Result<Vec<String>> {
    let mut out = vec![];
    for e in st.db.events(true).await? {
        if e["kind"] == "injury" {
            continue;
        }
        let (Some(s), Some(en)) = (e["start_date"].as_str().and_then(plan::pd), e["end_date"].as_str().and_then(plan::pd)) else { continue };
        let mut d = s;
        while d <= en && (d - s).num_days() < 60 {
            out.push(d.to_string());
            d += Duration::days(1);
        }
    }
    Ok(out)
}

fn compact(p: &Value, sessions: &[Value]) -> Value {
    let list: Vec<Value> = sessions.iter().map(|s| json!({"id": s["id"], "date": s["date"], "name": s["name"], "kind": s["kind"], "intensity": s["intensity"], "minutes": s["minutes"], "status": s["status"]})).collect();
    json!({"id": p["id"], "title": p["title"], "status": p["status"], "start": p["start_date"], "end": p["end_date"], "summary": p["markdown"], "sessions": list})
}

async fn deadline_of(st: &AppState, aim_id: Option<i64>) -> Result<Option<String>> {
    let Some(id) = aim_id else { return Ok(None) };
    Ok(st.db.aims().await?.into_iter().find(|g| g["id"].as_i64() == Some(id)).and_then(|g| g["deadline"].as_str().filter(|d| !d.is_empty()).map(String::from)))
}

pub async fn create(st: &AppState, a: &Value) -> Result<Value> {
    let title = crate::web::clean(a["title"].as_str().unwrap_or(""), 80);
    if title.is_empty() {
        bail!("title is required");
    }
    let start = a["start_date"].as_str().unwrap_or("").trim().to_string();
    let end = a["end_date"].as_str().unwrap_or("").trim().to_string();
    let sessions = plan::sessions_from_json(&a["sessions"]).map_err(anyhow::Error::msg)?;
    let aim_id = a["aim_id"].as_i64();
    let goal = deadline_of(st, aim_id).await?;
    let problems = plan::validate(&sessions, &start, &end, goal.as_deref(), &blocked_dates(st).await?, &st.db.plan_days().await?, Local::now().date_naive());
    if !problems.is_empty() {
        return Ok(json!({"saved": false, "problems": problems, "hint": "fix these and call create_training_plan again with the whole plan"}));
    }
    let summary: String = a["summary"].as_str().unwrap_or("").chars().take(600).collect();
    let n = sessions.len();
    let id = st.db.plan_create(&title, aim_id, &start, &end, &summary, None, goal, sessions).await?;
    Ok(json!({"saved": true, "plan_id": id, "status": "draft", "sessions": n, "note": "This is a draft. It changes nothing until the athlete activates it on the Training page (or tells you to activate it)."}))
}

pub async fn get(st: &AppState, a: &Value) -> Result<Value> {
    let p = match a["plan_id"].as_i64() {
        Some(id) => st.db.plan_get(id).await?,
        None => match st.db.plan_active().await? {
            Some(p) => Some(p),
            None => st.db.plan_drafts().await?.into_iter().next(),
        },
    };
    let Some(p) = p else { return Ok(json!({"plan": null})) };
    let s = st.db.plan_sessions(p["id"].as_i64().unwrap_or(0)).await?;
    Ok(compact(&p, &s))
}

pub async fn activate(st: &AppState, a: &Value) -> Result<Value> {
    let Some(id) = a["plan_id"].as_i64() else { bail!("plan_id is required") };
    let Some(p) = st.db.plan_get(id).await? else { bail!("no such plan") };
    if p["status"] != "draft" {
        bail!("only a draft can be activated");
    }
    let adj = p["replaces"].as_i64().is_some();
    let active = st.db.plan_activate(id).await?;
    Ok(json!({"activated": true, "plan_id": active, "was_adjustment": adj}))
}

pub async fn adjust(st: &AppState, a: &Value) -> Result<Value> {
    let Some(old_id) = a["plan_id"].as_i64() else { bail!("plan_id is required (the active plan)") };
    let Some(old) = st.db.plan_get(old_id).await?.filter(|p| p["status"] == "active") else { bail!("that plan is not active") };
    let today = Local::now().date_naive();
    let from = a["from_date"].as_str().and_then(plan::pd).unwrap_or(today + Duration::days(1)).max(today);
    let end = old["end_date"].as_str().unwrap_or("").to_string();
    let sessions = plan::sessions_from_json(&a["sessions"]).map_err(anyhow::Error::msg)?;
    let goal = old["goal_deadline"].as_str().map(String::from);
    let problems = plan::validate(&sessions, &from.to_string(), &end, goal.as_deref(), &blocked_dates(st).await?, &st.db.plan_days().await?, today);
    // the ramp rule needs the weeks before `from`, which are not part of this proposal
    let problems: Vec<String> = problems.into_iter().filter(|p| !p.contains("taper") || sessions.len() > 6).collect();
    if !problems.is_empty() {
        return Ok(json!({"saved": false, "problems": problems}));
    }
    let title = format!("{} (adjusted)", old["title"].as_str().unwrap_or("Plan"));
    let summary: String = a["reason"].as_str().unwrap_or("").chars().take(600).collect();
    let id = st.db.plan_create(&title, old["aim_id"].as_i64(), &from.to_string(), &end, &summary, Some(old_id), goal, sessions).await?;
    Ok(json!({"saved": true, "proposal_id": id, "status": "proposal", "note": "The current plan is unchanged. Tell the athlete the before/after is on the Training page and waits for their approval."}))
}

pub async fn recommend_replan(st: &AppState, a: &Value) -> Result<Value> {
    let Some(p) = st.db.plan_active().await? else { bail!("there is no active plan to re-plan") };
    let reason = crate::web::clean(a["reason"].as_str().unwrap_or(""), 300);
    if reason.is_empty() {
        bail!("reason is required");
    }
    let today = Local::now().date_naive();
    let key = format!("coach:{}:{}", today, reason.len());
    let id = st.db.nudge_add(&key, "coach", p["id"].as_i64().unwrap_or(0), &reason, &(today + Duration::days(1)).to_string(), 3).await?;
    match id {
        Some(_) => {
            st.notify("recommendation", "Consider adjusting your plan", &reason, "/training").await?;
            Ok(json!({"recommended": true, "note": "The athlete sees it on Today and the Training page. Nothing changes until they say yes."}))
        }
        None => Ok(json!({"recommended": false, "reason": "a similar suggestion was already made recently"})),
    }
}

pub async fn cancel(st: &AppState, a: &Value) -> Result<Value> {
    let Some(id) = a["plan_id"].as_i64() else { bail!("plan_id is required") };
    match st.db.plan_get(id).await? {
        Some(p) if p["status"] == "active" => st.db.plan_cancel(id).await?,
        Some(p) if p["status"] == "draft" => {
            st.db.plan_discard(id).await?;
        }
        _ => bail!("no active or draft plan with that id"),
    }
    Ok(json!({"cancelled": true}))
}

#[allow(dead_code)]
pub fn _types(_: NewSession, _: NaiveDate) {}
