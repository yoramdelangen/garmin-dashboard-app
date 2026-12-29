use super::{extract::*, Garmin};
use crate::db::Db;
use anyhow::Result;
use chrono::{Duration, Local};
use serde_json::{json, Value};

// NOTE: parameter names for the date-based endpoints are not fully documented in the Swagger
// (calendarDate / date). If an endpoint returns 400, check the Swagger UI and adjust here.
const SUMMARY: &str = "/usersummary-service/usersummary/daily";
const SLEEP: &str = "/sleep-service/sleep/dailySleep";
const ACTIVITIES: &str = "/activitylist-service/activities/search/activities";

fn warn_none(name: &str, date: &str, r: Result<Value>) -> Option<Value> {
    match r {
        Ok(Value::Null) => None,
        Ok(v) => Some(v),
        Err(e) => {
            tracing::warn!("garmin {name} {date}: {e:#}");
            None
        }
    }
}

/// Pull the last `days` days of health data + recent activities into the database.
pub async fn sync_days(g: &Garmin, db: &Db, days: i64) -> Result<usize> {
    let today = Local::now().date_naive();
    let mut n = 0;
    for i in 0..days {
        let ds = (today - Duration::days(i)).format("%Y-%m-%d").to_string();
        let summary = warn_none("summary", &ds, g.get(SUMMARY, &[("calendarDate", ds.clone())]).await);
        let sleep = warn_none("sleep", &ds, g.get(SLEEP, &[("date", ds.clone())]).await);
        let hrv = warn_none("hrv", &ds, g.get(&format!("/hrv-service/hrv/{ds}"), &[]).await);
        if summary.is_none() && sleep.is_none() && hrv.is_none() {
            continue;
        }
        let s = summary.clone().unwrap_or(Value::Null);
        let sl = sleep.clone().unwrap_or(Value::Null);
        let h = hrv.clone().unwrap_or(Value::Null);
        let doc = json!({
            "date": ds,
            "steps": find_f64(&s, &["totalSteps"]),
            "resting_hr": find_f64(&s, &["restingHeartRate"]),
            "stress_avg": find_f64(&s, &["averageStressLevel"]),
            "body_battery_high": find_f64(&s, &["bodyBatteryHighestValue"]),
            "body_battery_low": find_f64(&s, &["bodyBatteryLowestValue"]),
            "sleep_hours": find_f64(&sl, &["sleepTimeSeconds"]).map(|x| x / 3600.0),
            "sleep_score": sl.pointer("/dailySleepDTO/sleepScores/overall/value").and_then(|x| x.as_f64())
                .or_else(|| find_f64(&sl, &["overallScore"])),
            "sleep_avg_hr": sl.get("avgHeartRate").and_then(|x| x.as_f64()).or_else(|| sl.pointer("/dailySleepDTO/avgHeartRate").and_then(|x| x.as_f64())),
            "hrv_last_night": find_f64(&h, &["lastNightAvg"]),
            "hrv_weekly_avg": find_f64(&h, &["weeklyAvg"]),
            "raw": {"summary": summary, "sleep": sleep, "hrv": hrv},
        });
        db.upsert_daily(&doc).await?;
        if doc["sleep_hours"].is_number() {
            db.sleep_garmin_put(&ds, super::extract::sleep_stages(&sl)).await?;
        }
        n += 1;
    }

    match g.get(ACTIVITIES, &[("start", "0".into()), ("limit", "100".into())]).await {
        Ok(Value::Array(list)) => {
            for a in list {
                let Some(id) = a.get("activityId").and_then(|x| x.as_i64()) else { continue };
                let doc = json!({
                    "garmin_id": id,
                    "start": find_str(&a, &["startTimeLocal"]),
                    "type": a.pointer("/activityType/typeKey").and_then(|x| x.as_str()),
                    "name": a.get("activityName"),
                    "distance_m": find_f64(&a, &["distance"]),
                    "duration_s": find_f64(&a, &["duration"]),
                    "avg_hr": find_f64(&a, &["averageHR"]),
                    "calories": find_f64(&a, &["calories"]),
                    "raw": a,
                });
                db.upsert_activity(&doc).await?;
                if is_run(doc["type"].as_str()) {
                    db.upsert_run(&run_doc(id, &a)).await?;
                }
            }
        }
        Ok(_) => {}
        Err(e) => tracing::warn!("garmin activities: {e:#}"),
    }
    sync_run_detail(g, db).await;
    Ok(n)
}

/// Back-fill run metrics for older stored activities and fetch laps for the newest runs
/// (each run once; at most 25 per sync so a first import stays polite to the API).
/// NOTE: the splits endpoint path is an assumption; failures are logged and skipped.
pub async fn sync_run_detail(g: &Garmin, db: &Db) {
    if let Ok(missing) = db.runs_missing_detail().await {
        for (id, raw) in missing {
            let _ = db.upsert_run(&run_doc(id, &raw)).await;
        }
    }
    let Ok(ids) = db.runs_missing_splits(25).await else { return };
    for id in ids {
        match g.get(&format!("/activity-service/activity/{id}/splits"), &[]).await {
            Ok(v) => {
                let l = laps(&v);
                if l.is_empty() {
                    continue; // nothing usable; retried on a later sync
                }
                if let Err(e) = db.replace_splits(id, &l).await {
                    tracing::warn!("splits {id}: {e:#}");
                }
            }
            Err(e) => tracing::warn!("garmin splits {id}: {e:#}"),
        }
    }
}
