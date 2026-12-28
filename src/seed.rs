//! `garmin-coach seed` — fills the DB with ~90 days of plausible demo data so the UI/coach can be tried
//! without a Garmin key. Deterministic pseudo-random (no rand dependency).
use crate::db::Db;
use anyhow::Result;
use chrono::{Duration, Local};
use serde_json::json;

fn noise(i: i64, salt: i64) -> f64 {
    let x = ((i * 7919 + salt * 104729) % 1000) as f64 / 1000.0; // 0..1
    (x * 6.2831).sin() * 0.5 + (x - 0.5) * 0.5
}

pub async fn run(db: &Db, days: i64) -> Result<()> {
    let today = Local::now().date_naive();
    for i in 0..days {
        let age = days - 1 - i; // 0 = today
        let d = today - Duration::days(age);
        let ds = d.format("%Y-%m-%d").to_string();
        let t = i as f64 / days as f64; // fitness improves over time
        let hard = i % 7 == 2 || i % 7 == 5;
        db.upsert_daily(&json!({
            "date": ds,
            "steps": (9000.0 + 2500.0 * noise(i, 1) + if hard { 3000.0 } else { 0.0 }).round(),
            "resting_hr": (55.0 - 5.0 * t + 2.0 * noise(i, 2)).round(),
            "stress_avg": (32.0 + 8.0 * noise(i, 3)).round(),
            "body_battery_high": (78.0 + 12.0 * noise(i, 4)).round().min(100.0),
            "body_battery_low": (22.0 + 8.0 * noise(i, 5)).round(),
            "sleep_hours": ((7.1 + 0.9 * noise(i, 6)) * 10.0).round() / 10.0,
            "sleep_score": (76.0 + 10.0 * noise(i, 7)).round(),
            "hrv_last_night": (52.0 + 12.0 * t + 6.0 * noise(i, 8)).round(),
        })).await?;
        {
            let hrs = ((7.1 + 0.9 * noise(i, 6)) * 10.0).round() / 10.0 * 3600.0;
            let (deep, rem, awake) = (hrs * (0.16 + 0.05 * noise(i, 30)), hrs * (0.21 + 0.03 * noise(i, 31)), hrs * 0.04);
            db.sleep_garmin_put(&ds, Some([Some(deep.round()), Some((hrs - deep - rem).round()), Some(rem.round()), Some(awake.round())])).await?;
        }
        if i % 2 == 0 {
            let km = if hard { 9.0 + 4.0 * noise(i, 9) } else { 5.5 + 1.5 * noise(i, 10) } + 2.0 * t;
            let pace_s_per_km = 345.0 - 30.0 * t + 8.0 * noise(i, 11);
            db.upsert_activity(&json!({
                "garmin_id": 9_000_000 + i,
                "start": format!("{ds} 07:15:00"),
                "type": "running",
                "name": if hard { "Intervals" } else { "Easy run" },
                "distance_m": (km * 1000.0).round(),
                "duration_s": (km * pace_s_per_km).round(),
                "avg_hr": (if hard { 162.0 } else { 143.0 } + 3.0 * noise(i, 12)).round(),
                "calories": (km * 68.0).round(),
            })).await?;
            let id = 9_000_000 + i;
            let dur = km * pace_s_per_km;
            let z = if hard { [120.0, 300.0, 600.0, 1100.0, 280.0] } else { [500.0, 1500.0, 500.0, 60.0, 0.0] };
            let scale = dur / z.iter().sum::<f64>();
            db.upsert_run(&json!({
                "garmin_id": id,
                "avg_speed": 1000.0 / pace_s_per_km,
                "max_hr": (if hard { 181.0 } else { 158.0 } + 2.0 * noise(i, 13)).round(),
                "cadence": (166.0 + 6.0 * t + 2.0 * noise(i, 14)).round(),
                "stride_cm": (98.0 + 8.0 * t + 2.0 * noise(i, 15)).round(),
                "gct_ms": (255.0 - 12.0 * t + 4.0 * noise(i, 16)).round(),
                "vert_osc_cm": 8.8 - 0.5 * t,
                "vo2max": (47.0 + 3.0 * t).round(),
                "elev_gain": (40.0 + 60.0 * (noise(i, 17) + 0.5)).round(),
                "load": (km * if hard { 14.0 } else { 8.0 }).round(),
                "te_aerobic": if hard { 4.1 } else { 2.6 },
                "te_anaerobic": if hard { 1.8 } else { 0.2 },
                "z1": (z[0] * scale).round(), "z2": (z[1] * scale).round(), "z3": (z[2] * scale).round(),
                "z4": (z[3] * scale).round(), "z5": (z[4] * scale).round(),
            })).await?;
            let mut laps = vec![];
            if hard {
                let rep = 330.0 - 30.0 * t; // s per km during reps
                laps.push(json!({"kind":"warmup","distance_m":2000.0,"duration_s":(2.0*(pace_s_per_km+25.0)).round(),"avg_hr":138.0,"max_hr":150.0}));
                for r in 0..6 {
                    let p = rep - 20.0 + 3.0 * r as f64 + 2.0 * noise(i, 20 + r); // slight fade
                    laps.push(json!({"kind":"interval","distance_m":800.0,"duration_s":(0.8*p).round(),"avg_hr":(164.0 + 3.0 * r as f64).round(),"max_hr":(170.0 + 3.0 * r as f64).round()}));
                    laps.push(json!({"kind":"recovery","distance_m":400.0,"duration_s":170.0,"avg_hr":(142.0 + 2.0 * r as f64).round(),"max_hr":160.0}));
                }
                laps.push(json!({"kind":"cooldown","distance_m":1500.0,"duration_s":(1.5*(pace_s_per_km+35.0)).round(),"avg_hr":132.0,"max_hr":145.0}));
            } else {
                for k in 0..(km.floor() as i64) {
                    laps.push(json!({"kind":"active","distance_m":1000.0,"duration_s":(pace_s_per_km + 6.0 * noise(i, 40 + k) - 3.0).round(),"avg_hr":(141.0 + k as f64 * 0.8).round(),"max_hr":150.0}));
                }
            }
            db.replace_splits(id, &laps).await?;
        }
    }
    db.add_goal("Resting HR to 48", "resting_hr", 48.0, &(today + Duration::days(90)).format("%Y-%m-%d").to_string()).await?;
    db.add_goal("HRV to 70", "hrv_last_night", 70.0, &(today + Duration::days(60)).format("%Y-%m-%d").to_string()).await?;
    db.remember("preference", "Prefers morning runs around 07:00; long run on Sundays.").await?;
    db.remember("constraint", "Travels for work every second week; only hotel-gym access then.").await?;
    Ok(())
}
