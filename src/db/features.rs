//! Storage for the redesign features. Same rules as db/mod.rs: bound parameters only, one SQLite file.
use super::{rows, Db};
use anyhow::{bail, Result};
use rusqlite::params;
use serde_json::Value;

fn unit<T>(_: T) {}

impl Db {
    // ---- scores + summaries ------------------------------------------------------------
    pub async fn set_score(&self, id: i64, score: i64, note: &str) -> Result<()> {
        if !(1..=10).contains(&score) {
            bail!("score must be 1 to 10");
        }
        let n = note.chars().take(500).collect::<String>();
        self.run(move |c| Ok(unit(c.execute(
            "INSERT INTO activity_score (garmin_id, score, note) VALUES (?1, ?2, ?3) ON CONFLICT(garmin_id) DO UPDATE SET score = excluded.score, note = excluded.note",
            params![id, score, n])?))).await
    }
    pub async fn score_of(&self, id: i64) -> Result<Option<Value>> {
        self.run(move |c| Ok(rows(c, "SELECT score, note FROM activity_score WHERE garmin_id = ?1", params![id])?.into_iter().next())).await
    }
    pub async fn avg_score_for_type(&self, typ: &str) -> Result<Option<f64>> {
        let t = format!("%{}%", typ.to_lowercase());
        self.run(move |c| Ok(rows(c, "SELECT AVG(s.score) AS a FROM activity_score s JOIN activity a ON a.garmin_id = s.garmin_id WHERE lower(a.type) LIKE ?1", params![t])?
            .first().and_then(|r| r["a"].as_f64()))).await
    }
    pub async fn summary_put(&self, kind: &str, rf: &str, text: &str, source: &str) -> Result<()> {
        let (k, r, t, s) = (kind.to_string(), rf.to_string(), text.to_string(), source.to_string());
        self.run(move |c| Ok(unit(c.execute(
            "INSERT INTO summary (kind, ref, text, source) VALUES (?1, ?2, ?3, ?4) ON CONFLICT(kind, ref) DO UPDATE SET text = excluded.text, source = excluded.source",
            params![k, r, t, s])?))).await
    }
    pub async fn summary_get(&self, kind: &str, rf: &str) -> Result<Option<Value>> {
        let (k, r) = (kind.to_string(), rf.to_string());
        self.run(move |c| Ok(rows(c, "SELECT text, source, created FROM summary WHERE kind = ?1 AND ref = ?2", params![k, r])?.into_iter().next())).await
    }
    /// Nights and workouts that still need a short summary. Only the last two weeks count: the first sync imports
    /// a month or more of history, and nothing from before that window is ever sent to the model or announced.
    pub async fn summaries_missing(&self) -> Result<(Vec<String>, Vec<i64>)> {
        self.run(|c| {
            let nights = rows(c, "SELECT date FROM daily WHERE sleep_hours IS NOT NULL AND date >= date('now','localtime','-14 days') AND date NOT IN (SELECT ref FROM summary WHERE kind='sleep') ORDER BY date DESC LIMIT 3", [])?
                .iter().filter_map(|r| r["date"].as_str().map(String::from)).collect();
            let acts = rows(c, "SELECT garmin_id FROM activity WHERE substr(start,1,10) >= date('now','localtime','-14 days') AND CAST(garmin_id AS TEXT) NOT IN (SELECT ref FROM summary WHERE kind='activity') ORDER BY start DESC LIMIT 14", [])?
                .iter().filter_map(|r| r["garmin_id"].as_i64()).collect();
            Ok((nights, acts))
        }).await
    }

    // ---- recommendations ---------------------------------------------------------------
    pub async fn rec_add(&self, date: &str, title: &str, detail: &str, from: &str, to: &str, reasons: &[String], source: &str) -> Result<i64> {
        let (d, t, de, f, to, r, s) = (date.to_string(), title.to_string(), detail.to_string(), from.to_string(), to.to_string(), serde_json::to_string(reasons)?, source.to_string());
        self.run(move |c| {
            c.execute("INSERT INTO recommendation (date, title, detail, from_workout, to_workout, reasons, source) VALUES (?1,?2,?3,?4,?5,?6,?7)", params![d, t, de, f, to, r, s])?;
            Ok(c.last_insert_rowid())
        }).await
    }
    pub async fn recs(&self, status: Option<&str>, limit: i64) -> Result<Vec<Value>> {
        let st = status.map(String::from);
        self.run(move |c| match st {
            Some(s) => rows(c, "SELECT * FROM recommendation WHERE status = ?1 ORDER BY id DESC LIMIT ?2", params![s, limit]),
            None => rows(c, "SELECT * FROM recommendation ORDER BY id DESC LIMIT ?1", params![limit]),
        }).await
    }
    pub async fn rec_get(&self, id: i64) -> Result<Option<Value>> {
        self.run(move |c| Ok(rows(c, "SELECT * FROM recommendation WHERE id = ?1", params![id])?.into_iter().next())).await
    }
    pub async fn rec_has_for(&self, date: &str) -> Result<bool> {
        let d = date.to_string();
        self.run(move |c| Ok(!rows(c, "SELECT id FROM recommendation WHERE date = ?1 AND status IN ('pending','approved') LIMIT 1", params![d])?.is_empty())).await
    }
    /// Only a pending recommendation can be decided; approving swaps the workout in today's schedule slot (if any).
    pub async fn rec_decide(&self, id: i64, approve: bool) -> Result<bool> {
        self.run(move |c| {
            let n = c.execute("UPDATE recommendation SET status = ?2 WHERE id = ?1 AND status = 'pending'", params![id, if approve { "approved" } else { "declined" }])?;
            Ok(n == 1)
        }).await
    }

    // ---- events + injuries -------------------------------------------------------------
    #[allow(clippy::too_many_arguments)]
    pub async fn event_add(&self, kind: &str, title: &str, body_part: &str, severity: i64, start: &str, end: &str, impact: (i64, i64, i64), source: &str) -> Result<i64> {
        let (k, t, b, s, e, src) = (kind.to_string(), title.to_string(), body_part.to_string(), start.to_string(), end.to_string(), source.to_string());
        let sev = severity.clamp(0, 3);
        let phase = if k == "injury" { "acute" } else { "" };
        self.run(move |c| {
            c.execute(
                "INSERT INTO event (kind, title, body_part, severity, phase, start_date, end_date, impact_sleep, impact_energy, impact_time, impact_source, status) \
                 VALUES (?1,?2,NULLIF(?3,''),NULLIF(?4,0),NULLIF(?5,''),?6,NULLIF(?7,''),?8,?9,?10,?11,?12)",
                params![k, t, b, sev, phase, s, e, impact.0.clamp(0, 3), impact.1.clamp(0, 3), impact.2.clamp(0, 3), src, if e.is_empty() { "open" } else { "open" }],
            )?;
            Ok(c.last_insert_rowid())
        }).await
    }
    pub async fn events(&self, open_only: bool) -> Result<Vec<Value>> {
        self.run(move |c| rows(c, if open_only { "SELECT * FROM event WHERE status = 'open' ORDER BY start_date DESC" } else { "SELECT * FROM event ORDER BY status, start_date DESC" }, [])).await
    }
    pub async fn event_get(&self, id: i64) -> Result<Option<Value>> {
        self.run(move |c| Ok(rows(c, "SELECT * FROM event WHERE id = ?1", params![id])?.into_iter().next())).await
    }
    pub async fn event_close(&self, id: i64, today: &str) -> Result<()> {
        let t = today.to_string();
        self.run(move |c| Ok(unit(c.execute("UPDATE event SET status = 'closed', end_date = COALESCE(end_date, ?2) WHERE id = ?1", params![id, t])?))).await
    }
    pub async fn event_set_phase(&self, id: i64, phase: &str) -> Result<()> {
        let p = phase.to_string();
        self.run(move |c| Ok(unit(c.execute("UPDATE event SET phase = ?2 WHERE id = ?1", params![id, p])?))).await
    }
    pub async fn pain_add(&self, event_id: i64, date: &str, garmin_id: Option<i64>, pain: i64, note: &str) -> Result<()> {
        let (d, n) = (date.to_string(), note.chars().take(300).collect::<String>());
        self.run(move |c| Ok(unit(c.execute("INSERT INTO pain_log (event_id, date, garmin_id, pain, note) VALUES (?1,?2,?3,?4,?5)", params![event_id, d, garmin_id, pain.clamp(0, 3), n])?))).await
    }
    pub async fn pain_log(&self, event_id: i64) -> Result<Vec<Value>> {
        self.run(move |c| rows(c, "SELECT date, garmin_id, pain, note FROM pain_log WHERE event_id = ?1 ORDER BY id DESC LIMIT 30", params![event_id])).await
    }
    /// Consecutive most-recent logs with no pain at all.
    pub async fn pain_free_streak(&self, event_id: i64) -> Result<i64> {
        let log = self.pain_log(event_id).await?;
        Ok(log.iter().take_while(|r| r["pain"].as_i64() == Some(0)).count() as i64)
    }

    // ---- morning check-ins (how rested you feel; paired with the night by date) ----------
    pub async fn checkin_put(&self, date: &str, rested: i64, legs: Option<&str>, tags: &[String]) -> Result<()> {
        if !(1..=5).contains(&rested) {
            bail!("rested must be 1 to 5");
        }
        let legs = legs.filter(|l| ["fresh", "okay", "heavy"].contains(l)).map(String::from);
        let (d, t) = (date.to_string(), serde_json::to_string(tags)?);
        self.run(move |c| Ok(unit(c.execute(
            "INSERT INTO checkin (date, rested, legs, tags) VALUES (?1, ?2, ?3, ?4) ON CONFLICT(date) DO UPDATE SET rested = excluded.rested, legs = excluded.legs, tags = excluded.tags",
            params![d, rested, legs, t])?))).await
    }
    /// Newest first.
    pub async fn checkins(&self, limit: i64) -> Result<Vec<Value>> {
        self.run(move |c| rows(c, "SELECT date, rested, legs, tags FROM checkin ORDER BY date DESC LIMIT ?1", params![limit])).await
    }

    // ---- sleep stages + hand-logged nights -----------------------------------------------
    /// Garmin night: stages may be missing. Replaces a manual entry for that date (the watch is the better source).
    pub async fn sleep_garmin_put(&self, date: &str, st: Option<[Option<f64>; 4]>) -> Result<()> {
        let d = date.to_string();
        let [deep, light, rem, awake] = st.unwrap_or([None; 4]);
        self.run(move |c| Ok(unit(c.execute(
            "INSERT INTO sleep_detail (date, deep_s, light_s, rem_s, awake_s, source) VALUES (?1,?2,?3,?4,?5,'garmin') \
             ON CONFLICT(date) DO UPDATE SET deep_s = COALESCE(excluded.deep_s, CASE WHEN sleep_detail.source='garmin' THEN sleep_detail.deep_s END), \
               light_s = COALESCE(excluded.light_s, CASE WHEN sleep_detail.source='garmin' THEN sleep_detail.light_s END), \
               rem_s = COALESCE(excluded.rem_s, CASE WHEN sleep_detail.source='garmin' THEN sleep_detail.rem_s END), \
               awake_s = COALESCE(excluded.awake_s, CASE WHEN sleep_detail.source='garmin' THEN sleep_detail.awake_s END), \
               source = 'garmin', bed = NULL, wake = NULL",
            params![d, deep, light, rem, awake])?))).await
    }
    pub async fn sleep_manual_put(&self, date: &str, bed: &str, wake: &str) -> Result<()> {
        let (d, b, w) = (date.to_string(), bed.to_string(), wake.to_string());
        self.run(move |c| Ok(unit(c.execute(
            "INSERT INTO sleep_detail (date, source, bed, wake) VALUES (?1,'manual',?2,?3) \
             ON CONFLICT(date) DO UPDATE SET source = 'manual', bed = excluded.bed, wake = excluded.wake, deep_s = NULL, light_s = NULL, rem_s = NULL, awake_s = NULL \
             WHERE sleep_detail.source = 'manual'",
            params![d, b, w])?))).await
    }
    /// Newest first.
    pub async fn sleep_details(&self, limit: i64) -> Result<Vec<Value>> {
        self.run(move |c| rows(c, "SELECT date, deep_s, light_s, rem_s, awake_s, source, bed, wake FROM sleep_detail ORDER BY date DESC LIMIT ?1", params![limit])).await
    }

    // ---- gear --------------------------------------------------------------------------
    pub async fn gear_add(&self, name: &str, kind: &str, max_km: f64, start_km: f64, types: &str, start: &str) -> Result<()> {
        let (n, k, t, s) = (name.to_string(), kind.to_string(), types.to_string(), start.to_string());
        self.run(move |c| Ok(unit(c.execute("INSERT INTO gear (name, kind, max_km, start_km, workout_types, start_date) VALUES (?1,?2,?3,?4,?5,?6)", params![n, k, max_km, start_km, t, s])?))).await
    }
    pub async fn gear_retire(&self, id: i64) -> Result<()> {
        self.run(move |c| Ok(unit(c.execute("UPDATE gear SET retired = 1 WHERE id = ?1", params![id])?))).await
    }
    /// Gear with `km` = start_km + distance of activities since start_date whose type matches any tied type.
    pub async fn gear(&self) -> Result<Vec<Value>> {
        self.run(|c| {
            let mut gs = rows(c, "SELECT * FROM gear WHERE retired = 0 ORDER BY id", [])?;
            for g in gs.iter_mut() {
                let types: Vec<String> = g["workout_types"].as_str().unwrap_or("").split(',').map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty()).collect();
                let start = g["start_date"].as_str().unwrap_or("1970-01-01").to_string();
                let mut m = 0.0;
                for a in rows(c, "SELECT type, distance_m FROM activity WHERE substr(start,1,10) >= ?1", params![start])? {
                    let t = a["type"].as_str().unwrap_or("").to_lowercase();
                    if types.iter().any(|x| t.contains(x.as_str())) {
                        m += a["distance_m"].as_f64().unwrap_or(0.0);
                    }
                }
                let km = g["start_km"].as_f64().unwrap_or(0.0) + m / 1000.0;
                g["km"] = serde_json::json!((km * 10.0).round() / 10.0);
            }
            Ok(gs)
        }).await
    }

    // ---- zones -------------------------------------------------------------------------
    pub async fn zones(&self) -> Result<Vec<Value>> {
        self.run(|c| rows(c, "SELECT idx, low, high FROM zone ORDER BY idx", [])).await
    }
    pub async fn zones_put(&self, z: &[(i64, i64)]) -> Result<()> {
        let z = z.to_vec();
        self.run(move |c| {
            for (i, (lo, hi)) in z.iter().enumerate() {
                c.execute("INSERT INTO zone (idx, low, high) VALUES (?1,?2,?3) ON CONFLICT(idx) DO UPDATE SET low = excluded.low, high = excluded.high", params![i as i64 + 1, lo, hi])?;
            }
            Ok(())
        }).await
    }

    // ---- schedules + workout library ----------------------------------------------------
    pub async fn schedule_add(&self, name: &str, kind: &str) -> Result<i64> {
        let (n, k) = (name.to_string(), kind.to_string());
        self.run(move |c| { c.execute("INSERT INTO schedule (name, kind) VALUES (?1,?2)", params![n, k])?; Ok(c.last_insert_rowid()) }).await
    }
    pub async fn schedules(&self) -> Result<Vec<Value>> {
        self.run(|c| rows(c, "SELECT id, name, kind FROM schedule WHERE active = 1 ORDER BY id", [])).await
    }
    pub async fn workout_add(&self, name: &str, kind: &str, minutes: Option<i64>, details: &str) -> Result<i64> {
        let (n, k, d) = (name.to_string(), kind.to_string(), details.to_string());
        self.run(move |c| { c.execute("INSERT INTO workout (name, kind, minutes, details) VALUES (?1,?2,?3,?4)", params![n, k, minutes, d])?; Ok(c.last_insert_rowid()) }).await
    }
    /// Library: every workout, with how many schedule slots use it.
    pub async fn workouts(&self) -> Result<Vec<Value>> {
        self.run(|c| rows(c, "SELECT w.id, w.name, w.kind, w.minutes, w.details, (SELECT COUNT(*) FROM schedule_item i WHERE i.workout_id = w.id) AS slots FROM workout w ORDER BY w.id DESC", [])).await
    }
    pub async fn workout_get(&self, id: i64) -> Result<Option<Value>> {
        self.run(move |c| Ok(rows(c, "SELECT * FROM workout WHERE id = ?1", params![id])?.into_iter().next())).await
    }
    pub async fn slot_add(&self, schedule_id: i64, workout_id: i64, weekday: i64) -> Result<()> {
        if !(1..=7).contains(&weekday) { bail!("weekday must be 1 to 7"); }
        self.run(move |c| Ok(unit(c.execute("INSERT INTO schedule_item (schedule_id, workout_id, weekday) VALUES (?1,?2,?3)", params![schedule_id, workout_id, weekday])?))).await
    }
    pub async fn slot_del(&self, id: i64) -> Result<()> {
        self.run(move |c| Ok(unit(c.execute("DELETE FROM schedule_item WHERE id = ?1", params![id])?))).await
    }
    /// All slots of all active schedules: the combined week.
    pub async fn week_slots(&self) -> Result<Vec<Value>> {
        self.run(|c| rows(c, "SELECT i.id, i.weekday, w.id AS workout_id, w.name, w.kind, w.minutes, s.name AS schedule FROM schedule_item i JOIN workout w ON w.id = i.workout_id JOIN schedule s ON s.id = i.schedule_id WHERE s.active = 1 ORDER BY i.weekday, i.id", [])).await
    }

    // ---- chat sessions -----------------------------------------------------------------
    pub async fn session_new(&self, title: &str, background: bool) -> Result<i64> {
        let t = title.chars().take(80).collect::<String>();
        self.run(move |c| { c.execute("INSERT INTO session (title, background) VALUES (?1,?2)", params![t, background as i64])?; Ok(c.last_insert_rowid()) }).await
    }
    pub async fn session_rename(&self, id: i64, title: &str) -> Result<()> {
        let t = title.to_string();
        self.run(move |c| Ok(unit(c.execute("UPDATE session SET title = ?2 WHERE id = ?1", params![id, t])?))).await
    }
    pub async fn sessions(&self, with_background: bool) -> Result<Vec<Value>> {
        self.run(move |c| rows(c, "SELECT id, title, background, created FROM session WHERE (?1 = 1 OR background = 0) ORDER BY id DESC LIMIT 100", params![with_background as i64])).await
    }
    pub async fn session_get(&self, id: i64) -> Result<Option<Value>> {
        self.run(move |c| Ok(rows(c, "SELECT id, title, background FROM session WHERE id = ?1", params![id])?.into_iter().next())).await
    }
    pub async fn session_log(&self, id: i64, role: &str, content: &str) -> Result<()> {
        let (r, t) = (role.to_string(), content.to_string());
        self.run(move |c| Ok(unit(c.execute("INSERT INTO session_msg (session_id, role, content) VALUES (?1,?2,?3)", params![id, r, t])?))).await
    }
    /// Saves a message together with its photos (mime, bytes) and returns the message id.
    pub async fn session_log_images(&self, id: i64, role: &str, content: &str, imgs: Vec<(String, Vec<u8>)>) -> Result<i64> {
        let (r, t) = (role.to_string(), content.to_string());
        self.run(move |c| {
            let tx = c.unchecked_transaction()?;
            tx.execute("INSERT INTO session_msg (session_id, role, content) VALUES (?1,?2,?3)", params![id, r, t])?;
            let mid = tx.last_insert_rowid();
            for (mime, data) in &imgs {
                tx.execute("INSERT INTO session_msg_image (msg_id, mime, data) VALUES (?1,?2,?3)", params![mid, mime, data])?;
            }
            tx.commit()?;
            Ok(mid)
        })
        .await
    }
    /// (message id, image id) pairs for the given messages, oldest image first.
    pub async fn msg_images_for(&self, msg_ids: Vec<i64>) -> Result<Vec<(i64, i64)>> {
        if msg_ids.is_empty() {
            return Ok(vec![]);
        }
        self.run(move |c| {
            let marks = vec!["?"; msg_ids.len()].join(",");
            let mut st = c.prepare(&format!("SELECT msg_id, id FROM session_msg_image WHERE msg_id IN ({marks}) ORDER BY id"))?;
            let it = st.query_map(rusqlite::params_from_iter(msg_ids.iter()), |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))?;
            Ok(it.collect::<std::result::Result<Vec<_>, _>>()?)
        })
        .await
    }
    /// The photos of one message as (mime, bytes).
    pub async fn msg_image_data(&self, msg_id: i64) -> Result<Vec<(String, Vec<u8>)>> {
        self.run(move |c| {
            let mut st = c.prepare("SELECT mime, data FROM session_msg_image WHERE msg_id = ?1 ORDER BY id")?;
            let it = st.query_map(params![msg_id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?)))?;
            Ok(it.collect::<std::result::Result<Vec<_>, _>>()?)
        })
        .await
    }
    pub async fn image_get(&self, id: i64) -> Result<Option<(String, Vec<u8>)>> {
        self.run(move |c| {
            let mut st = c.prepare("SELECT mime, data FROM session_msg_image WHERE id = ?1")?;
            let it = st.query_map(params![id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?)))?;
            Ok(it.collect::<std::result::Result<Vec<_>, _>>()?.into_iter().next())
        })
        .await
    }
    pub async fn session_msgs(&self, id: i64, n: i64) -> Result<Vec<Value>> {
        self.run(move |c| rows(c, "SELECT id, role, content, created FROM (SELECT * FROM session_msg WHERE session_id = ?1 ORDER BY id DESC LIMIT ?2) ORDER BY id ASC", params![id, n])).await
    }

    // ---- exercises ---------------------------------------------------------------------
    pub async fn exercise_upsert(&self, name: &str, muscles: &str, equipment: &str, steps: &str, video: Option<&str>) -> Result<()> {
        let (n, m, e, s, v) = (name.to_string(), muscles.to_string(), equipment.to_string(), steps.to_string(), video.map(String::from));
        self.run(move |c| Ok(unit(c.execute(
            "INSERT INTO exercise (name, muscles, equipment, steps, video_url) VALUES (?1,?2,?3,?4,?5) ON CONFLICT(name) DO UPDATE SET muscles = excluded.muscles, equipment = excluded.equipment, steps = excluded.steps, video_url = COALESCE(excluded.video_url, exercise.video_url)",
            params![n, m, e, s, v])?))).await
    }
    pub async fn exercises(&self, q: &str) -> Result<Vec<Value>> {
        let like = format!("%{}%", q.replace(['%', '_'], ""));
        self.run(move |c| rows(c, "SELECT id, name, muscles, equipment FROM exercise WHERE name LIKE ?1 OR muscles LIKE ?1 ORDER BY name LIMIT 100", params![like])).await
    }
    pub async fn exercise_get(&self, id: i64) -> Result<Option<Value>> {
        self.run(move |c| Ok(rows(c, "SELECT * FROM exercise WHERE id = ?1", params![id])?.into_iter().next())).await
    }
    pub async fn exercise_count(&self) -> Result<i64> {
        self.run(|c| Ok(rows(c, "SELECT COUNT(*) AS n FROM exercise", [])?[0]["n"].as_i64().unwrap_or(0))).await
    }

    // ---- web push subscriptions --------------------------------------------------------
    pub async fn push_add(&self, endpoint: &str, p256dh: &str, auth: &str) -> Result<()> {
        let (e, k, a) = (endpoint.to_string(), p256dh.to_string(), auth.to_string());
        self.run(move |c| Ok(unit(c.execute("INSERT INTO push_sub (endpoint, p256dh, auth) VALUES (?1,?2,?3) ON CONFLICT(endpoint) DO UPDATE SET p256dh = excluded.p256dh, auth = excluded.auth", params![e, k, a])?))).await
    }
    pub async fn push_del(&self, endpoint: &str) -> Result<()> {
        let e = endpoint.to_string();
        self.run(move |c| Ok(unit(c.execute("DELETE FROM push_sub WHERE endpoint = ?1", params![e])?))).await
    }
    pub async fn push_all(&self) -> Result<Vec<Value>> {
        self.run(|c| rows(c, "SELECT endpoint, p256dh, auth FROM push_sub", [])).await
    }

    // ---- notices -----------------------------------------------------------------------
    pub async fn notice_add(&self, kind: &str, title: &str, body: &str, href: &str) -> Result<()> {
        let (k, t, b, h) = (kind.to_string(), title.to_string(), body.to_string(), href.to_string());
        self.run(move |c| Ok(unit(c.execute("INSERT INTO notice (kind, title, body, href) VALUES (?1,?2,?3,?4)", params![k, t, b, h])?))).await
    }
    pub async fn notices(&self, n: i64) -> Result<Vec<Value>> {
        self.run(move |c| rows(c, "SELECT id, kind, title, body, href, read, created FROM notice ORDER BY id DESC LIMIT ?1", params![n])).await
    }
    pub async fn notices_unread(&self) -> Result<i64> {
        self.run(|c| Ok(rows(c, "SELECT COUNT(*) AS n FROM notice WHERE read = 0", [])?[0]["n"].as_i64().unwrap_or(0))).await
    }
    pub async fn notices_read_all(&self) -> Result<()> {
        self.run(|c| Ok(unit(c.execute("UPDATE notice SET read = 1", [])?))).await
    }

    // ---- aims (goals) + weight ---------------------------------------------------------
    pub async fn aim_add(&self, name: &str, kind: &str, target: f64, extra: &str, deadline: &str) -> Result<()> {
        if !["race", "weight", "daily", "zone2"].contains(&kind) { bail!("unknown goal kind"); }
        let (n, k, e, d) = (name.to_string(), kind.to_string(), extra.to_string(), deadline.to_string());
        self.run(move |c| Ok(unit(c.execute("INSERT INTO aim (name, kind, target, extra, deadline) VALUES (?1,?2,?3,?4,NULLIF(?5,''))", params![n, k, target, e, d])?))).await
    }
    pub async fn aims(&self) -> Result<Vec<Value>> {
        self.run(|c| rows(c, "SELECT * FROM aim WHERE done = 0 ORDER BY id", [])).await
    }
    pub async fn aim_done(&self, id: i64) -> Result<()> {
        self.run(move |c| Ok(unit(c.execute("UPDATE aim SET done = 1 WHERE id = ?1", params![id])?))).await
    }
    pub async fn weight_put(&self, date: &str, kg: f64) -> Result<()> {
        let d = date.to_string();
        self.run(move |c| Ok(unit(c.execute("INSERT INTO weight_log (date, kg) VALUES (?1,?2) ON CONFLICT(date) DO UPDATE SET kg = excluded.kg", params![d, kg])?))).await
    }
    pub async fn weight_latest(&self) -> Result<Option<f64>> {
        self.run(|c| Ok(rows(c, "SELECT kg FROM weight_log ORDER BY date DESC LIMIT 1", [])?.first().and_then(|r| r["kg"].as_f64()))).await
    }
    pub async fn activity_by_id(&self, id: i64) -> Result<Option<Value>> {
        self.run(move |c| Ok(rows(c, "SELECT garmin_id, start, type, name, distance_m, duration_s, avg_hr, calories FROM activity WHERE garmin_id = ?1", params![id])?.into_iter().next())).await
    }
}

#[cfg(test)]
mod tests {
    use crate::{config::Config, db::Db};
    async fn tmp() -> Db {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!("gc-feat-{}-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos(), N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
        let mut cfg = Config::test_default();
        cfg.db_path = dir.join("t.db");
        Db::connect(&cfg).await.unwrap()
    }
    #[tokio::test]
    async fn only_the_last_two_weeks_get_summaries() {
        use serde_json::json;
        let db = tmp().await;
        let day = |n: i64| (chrono::Local::now().date_naive() - chrono::Duration::days(n)).to_string();
        for (id, ago) in [(1, 1), (2, 13), (3, 15), (4, 40)] {
            db.upsert_activity(&json!({"garmin_id": id, "start": format!("{}T07:00:00", day(ago)), "type": "running", "name": "Run"})).await.unwrap();
        }
        db.upsert_daily(&json!({"date": day(1), "sleep_hours": 7.0})).await.unwrap();
        db.upsert_daily(&json!({"date": day(20), "sleep_hours": 6.0})).await.unwrap();
        let (nights, acts) = db.summaries_missing().await.unwrap();
        assert_eq!(acts, vec![1, 2], "activities older than 14 days are skipped");
        assert_eq!(nights, vec![day(1)], "nights older than 14 days are skipped");
        db.summary_put("activity", "1", "done", "rules").await.unwrap();
        assert_eq!(db.summaries_missing().await.unwrap().1, vec![2]);
    }
    #[tokio::test]
    async fn scores_are_validated_and_updated() {
        let db = tmp().await;
        assert!(db.set_score(1, 0, "").await.is_err());
        assert!(db.set_score(1, 11, "").await.is_err());
        db.set_score(1, 7, "ok").await.unwrap();
        db.set_score(1, 8, "better").await.unwrap();
        assert_eq!(db.score_of(1).await.unwrap().unwrap()["score"], 8);
    }
    #[tokio::test]
    async fn injury_streak_counts_only_trailing_pain_free() {
        let db = tmp().await;
        let id = db.event_add("injury", "Calf", "calf", 2, "2026-12-01", "", (0, 1, 0), "manual").await.unwrap();
        for p in [0, 0, 2, 0, 0, 0] { db.pain_add(id, "2026-12-02", None, p, "").await.unwrap(); }
        assert_eq!(db.pain_free_streak(id).await.unwrap(), 3);
        db.pain_add(id, "2026-12-03", None, 1, "").await.unwrap();
        assert_eq!(db.pain_free_streak(id).await.unwrap(), 0);
        db.event_close(id, "2026-12-09").await.unwrap();
        assert!(db.events(true).await.unwrap().is_empty());
        assert_eq!(db.events(false).await.unwrap().len(), 1);
    }
    #[tokio::test]
    async fn recommendation_can_only_be_decided_once() {
        let db = tmp().await;
        let id = db.rec_add("2026-12-24", "Swap", "", "Intervals", "Easy run", &["tired".to_string()], "rules").await.unwrap();
        assert!(db.rec_has_for("2026-12-24").await.unwrap());
        assert!(db.rec_decide(id, true).await.unwrap());
        assert!(!db.rec_decide(id, false).await.unwrap(), "an approved recommendation cannot be declined later");
        assert_eq!(db.rec_get(id).await.unwrap().unwrap()["status"], "approved");
    }
    #[tokio::test]
    async fn gear_wear_counts_matching_activities_since_start() {
        let db = tmp().await;
        for (id, d, t, m) in [(1, "2026-01-05", "running", 10000.0), (2, "2026-01-06", "cycling", 30000.0), (3, "2025-12-01", "running", 99000.0)] {
            db.upsert_activity(&serde_json::json!({"garmin_id": id, "start": format!("{d} 07:00:00"), "type": t, "name": "x", "distance_m": m})).await.unwrap();
        }
        db.gear_add("Trainers", "shoes", 600.0, 100.0, "running", "2026-01-01").await.unwrap();
        assert_eq!(db.gear().await.unwrap()[0]["km"], 110.0);
    }
    #[tokio::test]
    async fn background_sessions_are_stored_but_hidden() {
        let db = tmp().await;
        let a = db.session_new("Chat", false).await.unwrap();
        let b = db.session_new("Summaries", true).await.unwrap();
        db.session_log(b, "user", "prompt").await.unwrap();
        assert_eq!(db.sessions(false).await.unwrap().len(), 1);
        assert_eq!(db.sessions(true).await.unwrap().len(), 2);
        assert_eq!(db.session_msgs(b, 10).await.unwrap().len(), 1);
        let _ = a;
    }
    #[tokio::test]
    async fn schedule_week_combines_schedules_and_library_keeps_unscheduled() {
        let db = tmp().await;
        let run = db.schedule_add("Running", "running").await.unwrap();
        let ex = db.schedule_add("Exercises", "exercise").await.unwrap();
        let w1 = db.workout_add("Intervals", "running", Some(55), "").await.unwrap();
        let w2 = db.workout_add("Strength A", "exercise", Some(35), "").await.unwrap();
        let _loose = db.workout_add("Hill repeats", "running", None, "").await.unwrap();
        db.slot_add(run, w1, 4).await.unwrap();
        db.slot_add(ex, w2, 3).await.unwrap();
        assert!(db.slot_add(run, w1, 9).await.is_err());
        let week = db.week_slots().await.unwrap();
        assert_eq!(week.len(), 2);
        assert_eq!(week[0]["name"], "Strength A");
        let lib = db.workouts().await.unwrap();
        assert_eq!(lib.len(), 3);
        assert_eq!(lib.iter().filter(|w| w["slots"] == 0).count(), 1);
    }
    #[tokio::test]
    async fn aims_reject_unknown_kinds_and_weight_is_latest() {
        let db = tmp().await;
        assert!(db.aim_add("x", "nonsense", 1.0, "", "").await.is_err());
        db.aim_add("10k", "race", 2700.0, "10", "").await.unwrap();
        db.weight_put("2026-12-01", 83.0).await.unwrap();
        db.weight_put("2026-12-10", 82.0).await.unwrap();
        assert_eq!(db.weight_latest().await.unwrap(), Some(82.0));
        assert_eq!(db.aims().await.unwrap().len(), 1);
    }
    #[tokio::test]
    async fn text_with_sql_characters_is_stored_verbatim() {
        let db = tmp().await;
        let id = db.event_add("other", "x'); DROP TABLE event;--", "", 0, "2026-12-01", "", (0, 0, 0), "manual").await.unwrap();
        assert_eq!(db.event_get(id).await.unwrap().unwrap()["title"], "x'); DROP TABLE event;--");
    }
}
