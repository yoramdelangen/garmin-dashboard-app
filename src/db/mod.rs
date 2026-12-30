//! SQLite storage (rusqlite, bundled): one file, no server, no password.
//! WAL mode, so the CLI (`sync`, `seed`, `export`, `backup`) can run while the app is running.
use crate::config::Config;
use anyhow::{anyhow, bail, Result};
use rusqlite::{params, params_from_iter, types::Value as Sql, types::ValueRef, Connection};
use serde_json::{json, Map, Value};
mod features;
mod login;
mod plan;
pub use plan::NewSession;
pub use login::LOGIN_DAYS;
mod organise;
pub use organise::TAG_COLORS;
use std::{
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

const DAILY_COLS: [&str; 10] = [
    "steps", "resting_hr", "stress_avg", "body_battery_high", "body_battery_low",
    "sleep_hours", "sleep_score", "hrv_last_night", "hrv_weekly_avg", "sleep_avg_hr",
];
const ACT_NUM: [&str; 4] = ["distance_m", "duration_s", "avg_hr", "calories"];
const RUN_COLS: [&str; 16] = [
    "avg_speed", "max_hr", "cadence", "stride_cm", "gct_ms", "vert_osc_cm", "vo2max", "elev_gain", "load",
    "te_aerobic", "te_anaerobic", "z1", "z2", "z3", "z4", "z5",
];
const SPLIT_COLS: [&str; 6] = ["distance_m", "duration_s", "avg_hr", "max_hr", "cadence", "elev_gain"];
const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%SZ','now')";

#[derive(Clone)]
pub struct Db {
    conn: Arc<Mutex<Connection>>,
}

/// Discards the affected-row count.
fn unit<T>(_: T) {}

fn cell(v: ValueRef) -> Value {
    match v {
        ValueRef::Null | ValueRef::Blob(_) => Value::Null,
        ValueRef::Integer(i) => json!(i),
        ValueRef::Real(f) => json!(f),
        ValueRef::Text(t) => Value::String(String::from_utf8_lossy(t).into_owned()),
    }
}

pub(crate) fn rows(c: &Connection, sql: &str, p: impl rusqlite::Params) -> Result<Vec<Value>> {
    let mut st = c.prepare(sql)?;
    let cols: Vec<String> = st.column_names().iter().map(|s| s.to_string()).collect();
    let it = st.query_map(p, |r| {
        let mut m = Map::new();
        for (i, name) in cols.iter().enumerate() {
            m.insert(name.clone(), cell(r.get_ref(i)?));
        }
        Ok(Value::Object(m))
    })?;
    Ok(it.collect::<std::result::Result<Vec<_>, _>>()?)
}

fn num(v: &Value, k: &str) -> Sql {
    v.get(k).and_then(|x| x.as_f64()).map(Sql::Real).unwrap_or(Sql::Null)
}
fn text(v: &Value, k: &str) -> Sql {
    v.get(k).and_then(|x| x.as_str()).map(|s| Sql::Text(s.to_string())).unwrap_or(Sql::Null)
}
fn raw(v: &Value) -> Sql {
    match v.get("raw") {
        Some(r) if !r.is_null() => Sql::Text(r.to_string()),
        _ => Sql::Null,
    }
}

fn lock_down(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(if path.is_dir() { 0o700 } else { 0o600 }));
    }
    #[cfg(not(unix))]
    let _ = path;
}

impl Db {
    pub async fn connect(cfg: &Config) -> Result<Self> {
        let path = cfg.db_path.clone();
        tokio::task::spawn_blocking(move || -> Result<Self> {
            if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
                std::fs::create_dir_all(dir)?;
                lock_down(dir);
            }
            let c = Connection::open(&path).map_err(|e| anyhow!("cannot open database {}: {e}", path.display()))?;
            c.busy_timeout(Duration::from_secs(5))?;
            let _mode: String = c.query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))?;
            c.execute_batch("PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON;")?;
            c.execute_batch(include_str!("../../migrations/001_schema.sql"))?;
            c.execute_batch(include_str!("../../migrations/002_features.sql"))?;
            c.execute_batch(include_str!("../../migrations/003_push.sql"))?;
            c.execute_batch(include_str!("../../migrations/004_checkin.sql"))?;
            c.execute_batch(include_str!("../../migrations/005_sleep_detail.sql"))?;
            c.execute_batch(include_str!("../../migrations/006_session_organise.sql"))?;
            c.execute_batch(include_str!("../../migrations/007_login.sql"))?;
            c.execute_batch(include_str!("../../migrations/008_training_plan.sql"))?;
            c.execute_batch(include_str!("../../migrations/009_chat_images.sql"))?;
            c.execute_batch(include_str!("../../migrations/010_laps.sql"))?;
            plan::extend_plan(&c)?;
            lock_down(&path);
            Ok(Self { conn: Arc::new(Mutex::new(c)) })
        })
        .await?
    }

    pub(crate) async fn run<T: Send + 'static>(&self, f: impl FnOnce(&Connection) -> Result<T> + Send + 'static) -> Result<T> {
        let c = self.conn.clone();
        tokio::task::spawn_blocking(move || {
            let g = c.lock().map_err(|_| anyhow!("database lock poisoned"))?;
            f(&g)
        })
        .await?
    }

    // ---- Garmin data -------------------------------------------------------------------
    /// Insert/update one day. A missing/null field never erases a value already stored.
    pub async fn upsert_daily(&self, doc: &Value) -> Result<()> {
        let date = doc["date"].as_str().ok_or_else(|| anyhow!("daily doc needs a date"))?.to_string();
        let mut p: Vec<Sql> = vec![Sql::Text(date)];
        p.extend(DAILY_COLS.iter().map(|k| num(doc, k)));
        p.push(raw(doc));
        let cols = DAILY_COLS.join(", ");
        let marks = (0..DAILY_COLS.len() + 2).map(|i| format!("?{}", i + 1)).collect::<Vec<_>>().join(", ");
        let sets = DAILY_COLS.iter().chain(["raw"].iter()).map(|c| format!("{c} = COALESCE(excluded.{c}, daily.{c})")).collect::<Vec<_>>().join(", ");
        let sql = format!("INSERT INTO daily (date, {cols}, raw) VALUES ({marks}) ON CONFLICT(date) DO UPDATE SET {sets}");
        self.run(move |c| Ok(unit(c.execute(&sql, params_from_iter(p))?))).await
    }

    pub async fn upsert_activity(&self, doc: &Value) -> Result<()> {
        let id = doc["garmin_id"].as_i64().ok_or_else(|| anyhow!("activity doc needs garmin_id"))?;
        let mut p: Vec<Sql> = vec![Sql::Integer(id), text(doc, "start"), text(doc, "type"), text(doc, "name")];
        p.extend(ACT_NUM.iter().map(|k| num(doc, k)));
        p.push(raw(doc));
        let sets = ["start", "type", "name", "distance_m", "duration_s", "avg_hr", "calories", "raw"]
            .iter().map(|c| format!("{c} = COALESCE(excluded.{c}, activity.{c})")).collect::<Vec<_>>().join(", ");
        let sql = format!("INSERT INTO activity (garmin_id, start, type, name, distance_m, duration_s, avg_hr, calories, raw) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9) ON CONFLICT(garmin_id) DO UPDATE SET {sets}");
        self.run(move |c| Ok(unit(c.execute(&sql, params_from_iter(p))?))).await
    }

    /// Oldest -> newest, without the raw payload.
    pub async fn recent_daily(&self, days: i64) -> Result<Vec<Value>> {
        let cols = DAILY_COLS.join(", ");
        let sql = format!("SELECT date, {cols} FROM (SELECT * FROM daily ORDER BY date DESC LIMIT ?1) ORDER BY date ASC");
        self.run(move |c| rows(c, &sql, params![days])).await
    }

    pub async fn recent_activities(&self, limit: i64) -> Result<Vec<Value>> {
        self.run(move |c| rows(c, "SELECT garmin_id, start, type, name, distance_m, duration_s, avg_hr, calories FROM activity ORDER BY start DESC LIMIT ?1", params![limit])).await
    }

    // ---- running detail ------------------------------------------------------------------
    pub async fn upsert_run(&self, doc: &Value) -> Result<()> {
        let id = doc["garmin_id"].as_i64().ok_or_else(|| anyhow!("run doc needs garmin_id"))?;
        let mut p: Vec<Sql> = vec![Sql::Integer(id)];
        p.extend(RUN_COLS.iter().map(|k| num(doc, k)));
        let marks = (1..=RUN_COLS.len() + 1).map(|i| format!("?{i}")).collect::<Vec<_>>().join(", ");
        let sets = RUN_COLS.iter().map(|c| format!("{c} = COALESCE(excluded.{c}, run.{c})")).collect::<Vec<_>>().join(", ");
        let sql = format!("INSERT INTO run (garmin_id, {}) VALUES ({marks}) ON CONFLICT(garmin_id) DO UPDATE SET {sets}", RUN_COLS.join(", "));
        self.run(move |c| Ok(unit(c.execute(&sql, params_from_iter(p))?))).await
    }

    /// Runs since `since` (YYYY-MM-DD), oldest -> newest, activity + run columns, no raw payload.
    pub async fn runs_since(&self, since: &str) -> Result<Vec<Value>> {
        let s = since.to_string();
        let sql = format!(
            "SELECT a.garmin_id, a.start, a.type, a.name, a.distance_m, a.duration_s, a.avg_hr, a.calories, {} \
             FROM activity a LEFT JOIN run r ON r.garmin_id = a.garmin_id \
             WHERE a.type LIKE '%run%' AND a.start >= ?1 ORDER BY a.start ASC",
            RUN_COLS.iter().map(|c| format!("r.{c}")).collect::<Vec<_>>().join(", ")
        );
        self.run(move |c| rows(c, &sql, params![s])).await
    }

    /// Newest numeric value of a top-level field in the stored Garmin activity JSON, with the activity date (None when no activity has it).
    pub async fn activity_field_latest(&self, field: &str) -> Result<Option<(f64, String)>> {
        let k = field.to_string();
        self.run(move |c| {
            let r = rows(c, "SELECT json_extract(raw, '$.' || ?1) AS v, substr(start, 1, 10) AS d FROM activity WHERE json_valid(raw) AND json_extract(raw, '$.' || ?1) IS NOT NULL ORDER BY start DESC LIMIT 1", params![k])?;
            Ok(r.first().and_then(|x| Some((x["v"].as_f64()?, x["d"].as_str()?.to_string()))))
        })
        .await
    }

    pub async fn run_by_id(&self, id: i64) -> Result<Option<Value>> {
        let sql = format!(
            "SELECT a.garmin_id, a.start, a.type, a.name, a.distance_m, a.duration_s, a.avg_hr, a.calories, {} \
             FROM activity a LEFT JOIN run r ON r.garmin_id = a.garmin_id WHERE a.garmin_id = ?1",
            RUN_COLS.iter().map(|c| format!("r.{c}")).collect::<Vec<_>>().join(", ")
        );
        Ok(self.run(move |c| rows(c, &sql, params![id])).await?.into_iter().next())
    }

    pub async fn splits(&self, id: i64) -> Result<Vec<Value>> {
        self.run(move |c| rows(c, "SELECT idx, kind, distance_m, duration_s, avg_hr, max_hr, cadence, elev_gain FROM split WHERE garmin_id = ?1 ORDER BY idx", params![id])).await
    }

    /// Replaces all laps of one activity in a single transaction.
    pub async fn replace_splits(&self, id: i64, laps: &[Value]) -> Result<()> {
        let laps: Vec<Value> = laps.to_vec();
        self.run(move |c| {
            c.execute_batch("BEGIN IMMEDIATE")?;
            let r = (|| -> Result<()> {
                c.execute("DELETE FROM split WHERE garmin_id = ?1", params![id])?;
                let sql = format!("INSERT INTO split (garmin_id, idx, kind, {}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)", SPLIT_COLS.join(", "));
                for (i, l) in laps.iter().enumerate() {
                    let mut p: Vec<Sql> = vec![Sql::Integer(id), Sql::Integer(i as i64), text(l, "kind")];
                    p.extend(SPLIT_COLS.iter().map(|k| num(l, k)));
                    c.execute(&sql, params_from_iter(p))?;
                }
                Ok(())
            })();
            match r {
                Ok(()) => Ok(c.execute_batch("COMMIT")?),
                Err(e) => {
                    let _ = c.execute_batch("ROLLBACK");
                    Err(e)
                }
            }
        })
        .await
    }

    /// Newest runs that have no laps stored yet (so each is fetched from Garmin only once).
    /// Notes that the laps of a run were asked for (`note` empty = fine; else why not).
    pub async fn split_check_put(&self, id: i64, laps: i64, note: &str) -> Result<()> {
        let note = note.to_string();
        self.run(move |c| {
            c.execute("INSERT OR REPLACE INTO split_check (garmin_id, checked_at, laps, note) VALUES (?1, datetime('now'), ?2, ?3)", params![id, laps, note])?;
            Ok(())
        })
        .await
    }
    /// Why a run has no laps (None = never asked, or nothing to report).
    pub async fn split_note(&self, id: i64) -> Result<Option<String>> {
        self.run(move |c| Ok(c.query_row("SELECT note FROM split_check WHERE garmin_id = ?1", params![id], |r| r.get::<_, String>(0)).ok().filter(|n| !n.is_empty()))).await
    }
    pub async fn runs_missing_splits(&self, limit: i64) -> Result<Vec<i64>> {
        self.run(move |c| {
            let mut st = c.prepare("SELECT garmin_id FROM activity WHERE type LIKE '%run%' AND garmin_id NOT IN (SELECT garmin_id FROM split) AND garmin_id NOT IN (SELECT garmin_id FROM split_check WHERE checked_at > datetime('now', '-1 day')) ORDER BY start DESC LIMIT ?1")?;
            let ids = st.query_map(params![limit], |r| r.get::<_, i64>(0))?.collect::<std::result::Result<Vec<_>, _>>()?;
            Ok(ids)
        })
        .await
    }

    /// Activities stored before running detail existed: (id, raw payload) of runs without a `run` row.
    pub async fn runs_missing_detail(&self) -> Result<Vec<(i64, Value)>> {
        self.run(move |c| {
            let mut st = c.prepare("SELECT garmin_id, raw FROM activity WHERE type LIKE '%run%' AND raw IS NOT NULL AND garmin_id NOT IN (SELECT garmin_id FROM run)")?;
            let v = st
                .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            Ok(v.into_iter().filter_map(|(i, s)| serde_json::from_str(&s).ok().map(|j| (i, j))).collect())
        })
        .await
    }

    // ---- agent memory + chat -----------------------------------------------------------
    pub async fn remember(&self, kind: &str, content: &str) -> Result<()> {
        let (k, c) = (kind.to_string(), content.to_string());
        self.run(move |c0| Ok(unit(c0.execute("INSERT INTO memory (kind, content) VALUES (?1, ?2)", params![k, c])?))).await
    }

    /// Full-text recall (prefix match on every word). Empty query = most recent.
    pub async fn recall(&self, q: &str, limit: i64) -> Result<Vec<Value>> {
        let terms: Vec<String> = q
            .split(|c: char| !c.is_alphanumeric())
            .filter(|t| !t.is_empty())
            .map(|t| format!("\"{t}\"*"))
            .collect();
        self.run(move |c| {
            if terms.is_empty() {
                rows(c, "SELECT kind, content, created FROM memory ORDER BY id DESC LIMIT ?1", params![limit])
            } else {
                rows(
                    c,
                    "SELECT m.kind, m.content, m.created FROM memory_fts f JOIN memory m ON m.id = f.rowid \
                     WHERE memory_fts MATCH ?1 ORDER BY m.id DESC LIMIT ?2",
                    params![terms.join(" "), limit],
                )
            }
        })
        .await
    }

    pub async fn log_chat(&self, role: &str, content: &str) -> Result<()> {
        let (r, c) = (role.to_string(), content.to_string());
        self.run(move |c0| Ok(unit(c0.execute("INSERT INTO chat (role, content) VALUES (?1, ?2)", params![r, c])?))).await
    }

    pub async fn recent_chat(&self, n: i64) -> Result<Vec<Value>> {
        self.run(move |c| rows(c, "SELECT role, content, created FROM (SELECT * FROM chat ORDER BY id DESC LIMIT ?1) ORDER BY id ASC", params![n])).await
    }

    // ---- goals + plans -----------------------------------------------------------------
    pub async fn goals(&self) -> Result<Vec<Value>> {
        self.run(|c| rows(c, "SELECT id AS gid, name, metric, target, deadline FROM goal WHERE active = 1 ORDER BY deadline", [])).await
    }

    pub async fn add_goal(&self, name: &str, metric: &str, target: f64, deadline: &str) -> Result<()> {
        let (n, m, d) = (name.to_string(), metric.to_string(), deadline.to_string());
        self.run(move |c| Ok(unit(c.execute("INSERT INTO goal (name, metric, target, deadline) VALUES (?1, ?2, ?3, ?4)", params![n, m, target, d])?))).await
    }

    pub async fn plans(&self, n: i64) -> Result<Vec<Value>> {
        self.run(move |c| rows(c, "SELECT id, title, weeks, markdown, created FROM plan WHERE status = 'text' ORDER BY id DESC LIMIT ?1", params![n])).await
    }

    // ---- encrypted secrets + settings ---------------------------------------------------
    pub async fn secret_get(&self, name: &str) -> Result<Option<String>> {
        let n = name.to_string();
        self.run(move |c| Ok(rows(c, "SELECT blob FROM secret WHERE name = ?1", params![n])?.first().and_then(|r| r["blob"].as_str()).map(String::from))).await
    }
    pub async fn secret_put(&self, name: &str, blob: &str) -> Result<()> {
        let (n, b) = (name.to_string(), blob.to_string());
        self.run(move |c| Ok(unit(c.execute(&format!("INSERT INTO secret (name, blob, updated) VALUES (?1, ?2, {NOW}) ON CONFLICT(name) DO UPDATE SET blob = excluded.blob, updated = excluded.updated"), params![n, b])?))).await
    }
    pub async fn secret_del(&self, name: &str) -> Result<()> {
        let n = name.to_string();
        self.run(move |c| Ok(unit(c.execute("DELETE FROM secret WHERE name = ?1", params![n])?))).await
    }
    /// Put back a previous raw blob, or delete if there was none (rollback of a failed key test).
    pub async fn secret_restore(&self, name: &str, previous: Option<String>) -> Result<()> {
        match previous {
            Some(b) => self.secret_put(name, &b).await,
            None => self.secret_del(name).await,
        }
    }
    pub async fn setting_get(&self, key: &str) -> Result<Option<String>> {
        let k = key.to_string();
        self.run(move |c| Ok(rows(c, "SELECT value FROM setting WHERE key = ?1", params![k])?.first().and_then(|r| r["value"].as_str()).map(String::from))).await
    }
    pub async fn setting_put(&self, key: &str, value: &str) -> Result<()> {
        let (k, v) = (key.to_string(), value.to_string());
        self.run(move |c| Ok(unit(c.execute("INSERT INTO setting (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value", params![k, v])?))).await
    }

    /// Consistent online copy of the whole database (`garmin-coach backup <file>`).
    pub async fn backup(&self, dest: &str) -> Result<()> {
        if Path::new(dest).exists() {
            bail!("{dest} already exists");
        }
        let d = dest.replace('\'', "''");
        self.run(move |c| Ok(c.execute_batch(&format!("VACUUM INTO '{d}'"))?)).await?;
        lock_down(Path::new(dest));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn tmp() -> (Db, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("gc-db-{}-{}", std::process::id(), rand_id()));
        let mut cfg = Config::test_default();
        cfg.db_path = dir.join("t.db");
        (Db::connect(&cfg).await.unwrap(), dir)
    }
    fn rand_id() -> u64 {
        use std::time::{SystemTime, UNIX_EPOCH};
        SystemTime::now().duration_since(UNIX_EPOCH).unwrap().subsec_nanos() as u64
    }

    #[tokio::test]
    async fn daily_upsert_keeps_old_values_when_new_is_null() {
        let (db, dir) = tmp().await;
        db.upsert_daily(&json!({"date": "2026-12-01", "steps": 9000.0, "sleep_hours": 7.5, "raw": {"a": "Run:Easy"}})).await.unwrap();
        db.upsert_daily(&json!({"date": "2026-12-01", "steps": 9500.0, "sleep_hours": null})).await.unwrap();
        let r = db.recent_daily(5).await.unwrap();
        assert_eq!(r.len(), 1);
        assert_eq!(r[0]["steps"], 9500.0);
        assert_eq!(r[0]["sleep_hours"], 7.5);
        assert!(r[0].get("raw").is_none());
        std::fs::remove_dir_all(dir).ok();
    }

    #[tokio::test]
    async fn text_with_colons_quotes_and_unicode_round_trips() {
        let (db, dir) = tmp().await;
        for t in ["Plan:A works better than plan:B", "it's \"quoted\"; DROP TABLE memory; --", "日本語 😀\nline2", "v1:abc"] {
            db.remember("insight", t).await.unwrap();
            db.log_chat("user", t).await.unwrap();
        }
        let m = db.recall("", 10).await.unwrap();
        assert_eq!(m.len(), 4);
        assert_eq!(m[3]["content"], "Plan:A works better than plan:B");
        let hits = db.recall("plan:A WORKS", 10).await.unwrap();
        assert_eq!(hits.len(), 1);
        assert!(db.recall("\"; --", 10).await.is_ok(), "special characters must not break FTS");
        assert_eq!(db.recent_chat(10).await.unwrap().len(), 4);
        std::fs::remove_dir_all(dir).ok();
    }

    #[tokio::test]
    async fn secrets_settings_goals_plans_and_backup() {
        let (db, dir) = tmp().await;
        assert_eq!(db.secret_get("a").await.unwrap(), None);
        db.secret_put("a", "v1.x").await.unwrap();
        db.secret_put("a", "v1.y").await.unwrap();
        assert_eq!(db.secret_get("a").await.unwrap().as_deref(), Some("v1.y"));
        db.secret_restore("a", None).await.unwrap();
        assert_eq!(db.secret_get("a").await.unwrap(), None);
        db.setting_put("onboarded", "1").await.unwrap();
        assert_eq!(db.setting_get("onboarded").await.unwrap().as_deref(), Some("1"));
        db.add_goal("g", "resting_hr", 48.0, "2027-03-01").await.unwrap();
        assert_eq!(db.goals().await.unwrap()[0]["target"], 48.0);
        let id = db.plan_create("p", None, "2027-01-04", "2027-02-28", "# md", None, None, vec![]).await.unwrap();
        assert_eq!(db.plan_get(id).await.unwrap().unwrap()["weeks"], 8);
        let dest = dir.join("copy.db");
        db.backup(dest.to_str().unwrap()).await.unwrap();
        assert!(dest.exists());
        assert!(db.backup(dest.to_str().unwrap()).await.is_err(), "never overwrite a backup");
        std::fs::remove_dir_all(dir).ok();
    }

    #[tokio::test]
    async fn runs_laps_and_backfill() {
        let (db, dir) = tmp().await;
        let raw = json!({"averageSpeed": 3.0, "hrTimeInZone_2": 600.0});
        db.upsert_activity(&json!({"garmin_id": 1, "start": "2026-12-01 07:00:00", "type": "running", "name": "R", "distance_m": 5000.0, "duration_s": 1500.0, "avg_hr": 150.0, "raw": raw})).await.unwrap();
        db.upsert_activity(&json!({"garmin_id": 2, "start": "2026-12-02 07:00:00", "type": "cycling", "distance_m": 20000.0, "duration_s": 3000.0})).await.unwrap();
        assert_eq!(db.runs_missing_detail().await.unwrap().len(), 1, "only runs with a raw payload");
        db.upsert_run(&crate::garmin::extract::run_doc(1, &raw)).await.unwrap();
        assert!(db.runs_missing_detail().await.unwrap().is_empty());
        let r = db.runs_since("2026-11-01").await.unwrap();
        assert_eq!(r.len(), 1);
        assert_eq!(r[0]["avg_speed"], 3.0);
        assert_eq!(r[0]["z2"], 600.0);
        assert_eq!(db.runs_missing_splits(10).await.unwrap(), vec![1]);
        let laps = vec![json!({"kind": "interval", "distance_m": 800.0, "duration_s": 200.0, "avg_hr": 170.0}), json!({"kind": "recovery", "distance_m": 400.0, "duration_s": 150.0})];
        db.replace_splits(1, &laps).await.unwrap();
        db.replace_splits(1, &laps[..1]).await.unwrap();
        assert_eq!(db.splits(1).await.unwrap().len(), 1, "replace, not append");
        assert!(db.runs_missing_splits(10).await.unwrap().is_empty());
        assert!(db.run_by_id(1).await.unwrap().is_some() && db.run_by_id(99).await.unwrap().is_none());
        std::fs::remove_dir_all(dir).ok();
    }
}
