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
/// Laps come from the activity FIT file (`/download-service/files/activity/{id}`, path from third-party
/// docs, NOT verified against a real key). Every try is noted in `split_check` (shown on the activity page);
/// a failed run is retried after a day, and three failures in a row end the round.
pub async fn sync_run_detail(g: &Garmin, db: &Db) {
    if let Ok(missing) = db.runs_missing_detail().await {
        for (id, raw) in missing {
            let _ = db.upsert_run(&run_doc(id, &raw)).await;
        }
    }
    let Ok(ids) = db.runs_missing_splits(25).await else { return };
    let mut failed_in_a_row = 0;
    for id in ids {
        // The Personal API has no JSON laps endpoint: the laps are inside the activity's FIT file.
        let res: anyhow::Result<Vec<serde_json::Value>> = async {
            let raw = g.get_bytes(&format!("/download-service/files/activity/{id}")).await?;
            let fit = super::fit::unwrap_download(&raw)?;
            super::fit::laps(&fit)
        }
        .await;
        match res {
            Ok(l) if !l.is_empty() => {
                failed_in_a_row = 0;
                match db.replace_splits(id, &l).await {
                    Ok(()) => {
                        let _ = db.split_check_put(id, l.len() as i64, "").await;
                    }
                    Err(e) => tracing::warn!("splits {id}: {e:#}"),
                }
            }
            Ok(_) => {
                let _ = db.split_check_put(id, 0, "The activity file from Garmin holds no laps.").await;
            }
            Err(e) => {
                failed_in_a_row += 1;
                tracing::warn!("garmin laps {id}: {e:#}");
                let note: String = format!("{e:#}").chars().take(200).collect();
                let _ = db.split_check_put(id, 0, &note).await;
                if failed_in_a_row >= 3 {
                    break; // probably the same problem for every run: stop asking, try again later
                }
            }
        }
    }
}

#[cfg(test)]
mod lap_sync_tests {
    use super::*;
    use std::io::{Read, Write};

    /// A tiny fake Garmin: token, a ZIP download for activity 1, 404 for activity 2.
    fn fake_garmin() -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                std::thread::spawn(move || {
                    let mut s = stream;
                    let mut buf = [0u8; 4096];
                    let n = s.read(&mut buf).unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]).to_string();
                    let line = req.lines().next().unwrap_or("").to_string();
                    let (status, body): (&str, Vec<u8>) = if line.contains("personal-api-key/token") {
                        ("200 OK", b"tok".to_vec())
                    } else if line.contains("/files/activity/1") {
                        ("200 OK", crate::garmin::fit::tests::sample_zip())
                    } else {
                        ("404 Not Found", b"nope".to_vec())
                    };
                    let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                    let _ = s.write_all(&body);
                });
            }
        });
        base
    }

    #[tokio::test]
    async fn laps_are_downloaded_unzipped_stored_and_failures_are_noted() {
        let dir = std::env::temp_dir().join(format!("lapsync-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut cfg = crate::config::Config::test_default();
        cfg.db_path = dir.join("t.db");
        cfg.garmin_base = fake_garmin();
        cfg.garmin_key = Some("k".into());
        let db = Db::connect(&cfg).await.unwrap();
        for id in [1, 2] {
            db.upsert_activity(&serde_json::json!({"garmin_id": id, "start": format!("2026-12-2{id}T08:00:00"), "type": "running", "name": "Run"})).await.unwrap();
        }
        assert_eq!(db.runs_missing_splits(25).await.unwrap().len(), 2);
        sync_run_detail(&Garmin::new(&cfg), &db).await;
        let l = db.splits(1).await.unwrap();
        assert_eq!(l.len(), 2);
        assert_eq!((l[0]["kind"].as_str(), l[1]["kind"].as_str(), l[1]["avg_hr"].as_f64()), (Some("warmup"), Some("interval"), Some(170.0)));
        assert!(db.splits(2).await.unwrap().is_empty());
        assert!(db.split_note(2).await.unwrap().unwrap().contains("404"));
        assert_eq!(db.split_note(1).await.unwrap(), None);
        assert!(db.runs_missing_splits(25).await.unwrap().is_empty(), "checked runs are not asked again for a day");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
