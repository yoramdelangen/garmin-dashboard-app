//! Dated training plans, their sessions and re-plan nudges. Same rules as db/mod.rs: bound parameters only.
use super::{rows, Db};
use anyhow::{bail, Result};
use rusqlite::params;
use serde_json::Value;

/// One session to store (already validated by `crate::plan`).
#[derive(Clone, Debug)]
pub struct NewSession {
    pub date: String,
    pub name: String,
    pub kind: String,
    pub intensity: String,
    pub minutes: Option<i64>,
    pub distance_km: Option<f64>,
    pub details: String,
    /// Heart-rate zone 1-5 the session is run in (the main zone of the session).
    pub zone: Option<i64>,
    /// Target pace, free text like "5:30-5:50/km".
    pub pace: String,
    /// Shape of the session, e.g. "10' Z1 warm-up, 4x4' Z4 with 3' Z1, 10' Z1 cool-down".
    pub structure: String,
}

/// Adds the dated-plan columns to the old `plan` table (idempotent). Old text plans keep status 'text'.
pub(super) fn extend_plan(c: &rusqlite::Connection) -> Result<()> {
    let have: Vec<String> = c.prepare("SELECT name FROM pragma_table_info('plan')")?.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
    for (col, ddl) in [
        ("aim_id", "INTEGER"),
        ("start_date", "TEXT"),
        ("end_date", "TEXT"),
        ("status", "TEXT NOT NULL DEFAULT 'text'"),
        ("replaces", "INTEGER"),
        ("goal_deadline", "TEXT"),
        ("activated", "TEXT"),
    ] {
        if !have.iter().any(|h| h == col) {
            c.execute_batch(&format!("ALTER TABLE plan ADD COLUMN {col} {ddl}"))?;
        }
    }
    c.execute_batch("CREATE INDEX IF NOT EXISTS plan_status ON plan (status)")?;
    add_cols(c, "planned_session", &[("zone", "INTEGER"), ("pace", "TEXT NOT NULL DEFAULT ''"), ("structure", "TEXT NOT NULL DEFAULT ''")])?;
    // a chat can be about the plan ("plan") or one planned session ("ps:<id>"); the coach then gets that context
    add_cols(c, "session", &[("focus", "TEXT")])?;
    // average heart rate during sleep: new column, filled from the stored Garmin JSON for nights synced before
    add_cols(c, "daily", &[("sleep_avg_hr", "REAL")])?;
    c.execute_batch("UPDATE daily SET sleep_avg_hr = COALESCE(json_extract(raw, '$.sleep.avgHeartRate'), json_extract(raw, '$.sleep.dailySleepDTO.avgHeartRate')) WHERE sleep_avg_hr IS NULL AND json_valid(raw)")?;
    Ok(())
}

fn add_cols(c: &rusqlite::Connection, table: &str, cols: &[(&str, &str)]) -> Result<()> {
    let have: Vec<String> = c.prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))?.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
    for (col, ddl) in cols {
        if !have.iter().any(|h| h == col) {
            c.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {col} {ddl}"))?;
        }
    }
    Ok(())
}

impl Db {
    #[allow(clippy::too_many_arguments)]
    pub async fn plan_create(&self, title: &str, aim_id: Option<i64>, start: &str, end: &str, summary: &str, replaces: Option<i64>, goal_deadline: Option<String>, sessions: Vec<NewSession>) -> Result<i64> {
        let (t, s, e, su) = (title.to_string(), start.to_string(), end.to_string(), summary.to_string());
        self.run(move |c| {
            let tx = c.unchecked_transaction()?;
            let weeks = match (chrono::NaiveDate::parse_from_str(&s, "%Y-%m-%d"), chrono::NaiveDate::parse_from_str(&e, "%Y-%m-%d")) {
                (Ok(a), Ok(b)) => ((b - a).num_days() + 7) / 7,
                _ => 1,
            };
            tx.execute(
                "INSERT INTO plan (title, weeks, markdown, aim_id, start_date, end_date, status, replaces, goal_deadline) VALUES (?1,?2,?3,?4,?5,?6,'draft',?7,?8)",
                params![t, weeks, su, aim_id, s, e, replaces, goal_deadline],
            )?;
            let id = tx.last_insert_rowid();
            for x in &sessions {
                tx.execute(
                    "INSERT INTO planned_session (plan_id, date, name, kind, intensity, minutes, distance_km, details, zone, pace, structure) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
                    params![id, x.date, x.name, x.kind, x.intensity, x.minutes, x.distance_km, x.details, x.zone, x.pace, x.structure],
                )?;
            }
            tx.commit()?;
            Ok(id)
        })
        .await
    }
    pub async fn plan_get(&self, id: i64) -> Result<Option<Value>> {
        self.run(move |c| Ok(rows(c, "SELECT * FROM plan WHERE id = ?1", params![id])?.into_iter().next())).await
    }
    pub async fn plan_active(&self) -> Result<Option<Value>> {
        self.run(|c| Ok(rows(c, "SELECT * FROM plan WHERE status = 'active' ORDER BY id DESC LIMIT 1", [])?.into_iter().next())).await
    }
    pub async fn plan_drafts(&self) -> Result<Vec<Value>> {
        self.run(|c| rows(c, "SELECT * FROM plan WHERE status = 'draft' ORDER BY id DESC", [])).await
    }
    /// The planned session a Garmin activity was matched to (see `insights::match_planned`).
    pub async fn planned_by_activity(&self, garmin_id: i64) -> Result<Option<Value>> {
        let g = garmin_id.to_string();
        self.run(move |c| Ok(rows(c, "SELECT s.*, p.title AS plan_title FROM planned_session s JOIN plan p ON p.id = s.plan_id WHERE s.garmin_id = ?1 ORDER BY s.id DESC LIMIT 1", params![g])?.into_iter().next())).await
    }
    pub async fn planned_one(&self, id: i64) -> Result<Option<Value>> {
        self.run(move |c| Ok(rows(c, "SELECT s.*, p.title AS plan_title FROM planned_session s JOIN plan p ON p.id = s.plan_id WHERE s.id = ?1", params![id])?.into_iter().next())).await
    }
    pub async fn session_new_focus(&self, title: &str, focus: &str) -> Result<i64> {
        let (t, f) = (title.chars().take(80).collect::<String>(), focus.to_string());
        self.run(move |c| { c.execute("INSERT INTO session (title, background, focus) VALUES (?1, 0, ?2)", params![t, f])?; Ok(c.last_insert_rowid()) }).await
    }
    pub async fn session_by_focus(&self, focus: &str) -> Result<Option<i64>> {
        let f = focus.to_string();
        self.run(move |c| Ok(c.query_row("SELECT id FROM session WHERE focus = ?1 ORDER BY id DESC LIMIT 1", params![f], |r| r.get(0)).ok())).await
    }
    pub async fn session_focus(&self, id: i64) -> Result<Option<String>> {
        self.run(move |c| Ok(c.query_row("SELECT focus FROM session WHERE id = ?1", params![id], |r| r.get::<_, Option<String>>(0)).ok().flatten())).await
    }
    pub async fn plan_sessions(&self, plan_id: i64) -> Result<Vec<Value>> {
        self.run(move |c| rows(c, "SELECT * FROM planned_session WHERE plan_id = ?1 ORDER BY date, id", params![plan_id])).await
    }
    /// Sessions of the active plan between two dates (inclusive), with the plan title.
    pub async fn plan_sessions_between(&self, from: &str, to: &str) -> Result<Vec<Value>> {
        let (f, t) = (from.to_string(), to.to_string());
        self.run(move |c| {
            rows(
                c,
                "SELECT s.*, p.title AS plan_title FROM planned_session s JOIN plan p ON p.id = s.plan_id \
                 WHERE p.status = 'active' AND s.date >= ?1 AND s.date <= ?2 ORDER BY s.date, s.id",
                params![f, t],
            )
        })
        .await
    }
    pub async fn planned_set(&self, id: i64, status: &str, garmin_id: Option<String>) -> Result<()> {
        if !["planned", "done", "skipped"].contains(&status) {
            bail!("bad status");
        }
        let s = status.to_string();
        self.run(move |c| {
            c.execute("UPDATE planned_session SET status = ?2, garmin_id = ?3 WHERE id = ?1", params![id, s, garmin_id])?;
            Ok(())
        })
        .await
    }
    /// Planned sessions up to and including `date` that are still open (to match against activities).
    pub async fn planned_open_until(&self, date: &str) -> Result<Vec<Value>> {
        let d = date.to_string();
        self.run(move |c| {
            rows(
                c,
                "SELECT s.* FROM planned_session s JOIN plan p ON p.id = s.plan_id \
                 WHERE p.status = 'active' AND s.status = 'planned' AND s.date <= ?1 AND s.date >= date(?1, '-14 days') ORDER BY s.date",
                params![d],
            )
        })
        .await
    }
    /// Delete a draft and its sessions. Active plans are never deleted here.
    pub async fn plan_discard(&self, id: i64) -> Result<bool> {
        self.run(move |c| {
            let tx = c.unchecked_transaction()?;
            let n = tx.execute("DELETE FROM plan WHERE id = ?1 AND status = 'draft'", params![id])?;
            if n == 1 {
                tx.execute("DELETE FROM planned_session WHERE plan_id = ?1", params![id])?;
            }
            tx.commit()?;
            Ok(n == 1)
        })
        .await
    }
    pub async fn plan_cancel(&self, id: i64) -> Result<()> {
        self.run(move |c| {
            c.execute("UPDATE plan SET status = 'cancelled' WHERE id = ?1 AND status = 'active'", params![id])?;
            Ok(())
        })
        .await
    }
    /// Make a draft the active plan. A plain draft replaces the currently active plan (which is cancelled); a draft
    /// that `replaces` a plan swaps that plan's future open sessions for its own and disappears. Returns the active plan id.
    pub async fn plan_activate(&self, id: i64) -> Result<i64> {
        self.run(move |c| {
            let tx = c.unchecked_transaction()?;
            let (status, start, end, replaces): (String, String, String, Option<i64>) =
                tx.query_row("SELECT status, start_date, end_date, replaces FROM plan WHERE id = ?1", params![id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
            if status != "draft" {
                bail!("only a draft can be activated");
            }
            let active_id = if let Some(old) = replaces {
                let old_ok: i64 = tx.query_row("SELECT COUNT(*) FROM plan WHERE id = ?1 AND status = 'active'", params![old], |r| r.get(0))?;
                if old_ok == 0 {
                    bail!("the plan this change was made for is no longer active");
                }
                tx.execute("DELETE FROM planned_session WHERE plan_id = ?1 AND date >= ?2 AND status = 'planned'", params![old, start])?;
                tx.execute("UPDATE planned_session SET plan_id = ?1 WHERE plan_id = ?2", params![old, id])?;
                tx.execute("UPDATE plan SET end_date = MAX(end_date, ?2) WHERE id = ?1", params![old, end])?;
                tx.execute("DELETE FROM plan WHERE id = ?1", params![id])?;
                old
            } else {
                tx.execute("UPDATE plan SET status = 'cancelled' WHERE status = 'active'", [])?;
                tx.execute("UPDATE plan SET status = 'active', activated = strftime('%Y-%m-%dT%H:%M:%SZ','now') WHERE id = ?1", params![id])?;
                id
            };
            tx.commit()?;
            Ok(active_id)
        })
        .await
    }
    /// Plans past their end date become done.
    pub async fn plans_close_finished(&self, today: &str) -> Result<()> {
        let t = today.to_string();
        self.run(move |c| {
            c.execute("UPDATE plan SET status = 'done' WHERE status = 'active' AND end_date < ?1", params![t])?;
            Ok(())
        })
        .await
    }

    /// The athlete's preferred training weekdays (1 = Monday). Empty = any day.
    pub async fn plan_days(&self) -> Result<Vec<u32>> {
        Ok(crate::plan::parse_days(&self.setting_get("plan_days").await?.unwrap_or_default()))
    }
    pub async fn plan_days_set(&self, days: &[u32]) -> Result<()> {
        self.setting_put("plan_days", &days.iter().map(|d| d.to_string()).collect::<Vec<_>>().join(",")).await
    }

    // ---- nudges
    /// Records a nudge unless this situation (`key`) already has one, or the same kind of nudge was made in the last `cooldown_days`.
    pub async fn nudge_add(&self, key: &str, trigger: &str, plan_id: i64, reason: &str, from_date: &str, cooldown_days: i64) -> Result<Option<i64>> {
        let (k, t, r, f) = (key.to_string(), trigger.to_string(), reason.to_string(), from_date.to_string());
        self.run(move |c| {
            let recent: i64 = c.query_row(
                "SELECT COUNT(*) FROM replan_nudge WHERE (key = ?1) OR (trigger = ?2 AND created >= strftime('%Y-%m-%dT%H:%M:%SZ','now', ?3))",
                params![k, t, format!("-{cooldown_days} days")],
                |r| r.get(0),
            )?;
            if recent > 0 {
                return Ok(None);
            }
            c.execute("INSERT INTO replan_nudge (key, trigger, plan_id, reason, from_date) VALUES (?1,?2,?3,?4,?5)", params![k, t, plan_id, r, f])?;
            Ok(Some(c.last_insert_rowid()))
        })
        .await
    }
    pub async fn nudge_pending(&self) -> Result<Option<Value>> {
        self.run(|c| Ok(rows(c, "SELECT n.* FROM replan_nudge n JOIN plan p ON p.id = n.plan_id WHERE n.status = 'pending' AND p.status = 'active' ORDER BY n.id DESC LIMIT 1", [])?.into_iter().next())).await
    }
    pub async fn nudge_get(&self, id: i64) -> Result<Option<Value>> {
        self.run(move |c| Ok(rows(c, "SELECT * FROM replan_nudge WHERE id = ?1", params![id])?.into_iter().next())).await
    }
    pub async fn nudge_set(&self, id: i64, status: &str) -> Result<()> {
        let s = status.to_string();
        self.run(move |c| {
            c.execute("UPDATE replan_nudge SET status = ?2 WHERE id = ?1", params![id, s])?;
            Ok(())
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::NewSession;
    use crate::{config::Config, db::Db};

    fn ns(date: &str, name: &str) -> NewSession {
        NewSession { date: date.into(), name: name.into(), kind: "running".into(), intensity: "easy".into(), minutes: Some(40), distance_km: None, details: String::new(), zone: Some(2), pace: String::new(), structure: String::new() }
    }
    async fn db(tag: &str) -> Db {
        let dir = std::env::temp_dir().join(format!("gc-plan-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut cfg = Config::test_default();
        cfg.db_path = dir.join("t.db");
        Db::connect(&cfg).await.unwrap()
    }

    #[tokio::test]
    async fn draft_changes_nothing_until_activated_and_replaces_the_old_plan() {
        let db = db("a").await;
        let a = db.plan_create("A", None, "2027-01-04", "2027-01-17", "", None, None, vec![ns("2027-01-05", "a1"), ns("2027-01-12", "a2")]).await.unwrap();
        assert!(db.plan_active().await.unwrap().is_none());
        assert!(db.plan_sessions_between("2027-01-01", "2027-02-01").await.unwrap().is_empty(), "drafts do not show");
        db.plan_activate(a).await.unwrap();
        assert_eq!(db.plan_sessions_between("2027-01-01", "2027-02-01").await.unwrap().len(), 2);
        let b = db.plan_create("B", None, "2027-01-04", "2027-01-17", "", None, None, vec![ns("2027-01-06", "b1")]).await.unwrap();
        db.plan_activate(b).await.unwrap();
        let s = db.plan_sessions_between("2027-01-01", "2027-02-01").await.unwrap();
        assert_eq!(s.len(), 1);
        assert_eq!(s[0]["name"], "b1");
        assert_eq!(db.plan_get(a).await.unwrap().unwrap()["status"], "cancelled");
    }
    #[tokio::test]
    async fn adjustment_swaps_only_future_open_sessions() {
        let db = db("b").await;
        let a = db.plan_create("A", None, "2027-01-04", "2027-01-24", "", None, None, vec![ns("2027-01-05", "past"), ns("2027-01-13", "old1"), ns("2027-01-20", "old2")]).await.unwrap();
        db.plan_activate(a).await.unwrap();
        let first = db.plan_sessions(a).await.unwrap()[0]["id"].as_i64().unwrap();
        db.planned_set(first, "done", Some("123".into())).await.unwrap();
        let adj = db.plan_create("A (adjusted)", None, "2027-01-12", "2027-01-24", "", Some(a), None, vec![ns("2027-01-14", "new1")]).await.unwrap();
        assert!(db.plan_discard(a).await.is_ok_and(|x| !x), "an active plan is never discarded");
        assert_eq!(db.plan_activate(adj).await.unwrap(), a);
        let names: Vec<String> = db.plan_sessions(a).await.unwrap().iter().map(|x| x["name"].as_str().unwrap().to_string()).collect();
        assert_eq!(names, vec!["past", "new1"]);
        assert!(db.plan_get(adj).await.unwrap().is_none());
    }
    #[tokio::test]
    async fn nudges_are_made_once_per_situation_and_trigger_cooldown() {
        let db = db("c").await;
        let a = db.plan_create("A", None, "2027-01-04", "2027-01-17", "", None, None, vec![ns("2027-01-05", "a1")]).await.unwrap();
        db.plan_activate(a).await.unwrap();
        assert!(db.nudge_add("sleep:2027-01-10", "sleep", a, "bad nights", "2027-01-11", 7).await.unwrap().is_some());
        assert!(db.nudge_add("sleep:2027-01-10", "sleep", a, "bad nights", "2027-01-11", 7).await.unwrap().is_none(), "same situation");
        assert!(db.nudge_add("sleep:2027-01-12", "sleep", a, "bad nights", "2027-01-13", 7).await.unwrap().is_none(), "cooldown");
        assert!(db.nudge_add("injury:5", "injury", a, "knee", "2027-01-13", 7).await.unwrap().is_some(), "other trigger");
    }

    #[tokio::test]
    async fn old_text_plans_survive_the_extension() {
        let dir = std::env::temp_dir().join(format!("gc-plan-old-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.db");
        {
            let c = rusqlite::Connection::open(&path).unwrap();
            c.execute_batch("CREATE TABLE plan (id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL, weeks INTEGER NOT NULL, markdown TEXT NOT NULL, created TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ','now'))); INSERT INTO plan (title, weeks, markdown) VALUES ('Old plan', 6, '# week 1');").unwrap();
        }
        let mut cfg = Config::test_default();
        cfg.db_path = path.clone();
        let db = Db::connect(&cfg).await.unwrap();
        let old = db.plans(10).await.unwrap();
        assert_eq!(old.len(), 1);
        assert!(db.plan_drafts().await.unwrap().is_empty() && db.plan_active().await.unwrap().is_none(), "old plans are neither drafts nor active");
        let d = db.plan_create("D", None, "2027-01-04", "2027-02-28", "sum", None, None, vec![]).await.unwrap();
        assert_eq!(db.plan_get(d).await.unwrap().unwrap()["weeks"], 8);
        assert_eq!(db.plans(10).await.unwrap().len(), 1, "dated plans are not listed as text plans");
        drop(db);
        Db::connect(&cfg).await.unwrap(); // running the migration again changes nothing
    }
}

