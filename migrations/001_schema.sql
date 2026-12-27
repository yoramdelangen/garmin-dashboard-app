-- Idempotent schema, applied on every start.
CREATE TABLE IF NOT EXISTS daily (
  date TEXT PRIMARY KEY,               -- YYYY-MM-DD
  steps REAL, resting_hr REAL, stress_avg REAL,
  body_battery_high REAL, body_battery_low REAL,
  sleep_hours REAL, sleep_score REAL,
  hrv_last_night REAL, hrv_weekly_avg REAL,
  raw TEXT                             -- original Garmin JSON
);

CREATE TABLE IF NOT EXISTS activity (
  garmin_id INTEGER PRIMARY KEY,
  start TEXT, type TEXT, name TEXT,
  distance_m REAL, duration_s REAL, avg_hr REAL, calories REAL,
  raw TEXT
);
CREATE INDEX IF NOT EXISTS activity_start ON activity(start);

CREATE TABLE IF NOT EXISTS goal (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  name TEXT NOT NULL, metric TEXT NOT NULL, target REAL NOT NULL, deadline TEXT NOT NULL,
  active INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS plan (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  title TEXT NOT NULL, weeks INTEGER NOT NULL, markdown TEXT NOT NULL,
  created TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ','now'))
);

-- Agent memory: long-lived facts the coach keeps between chats (full-text searchable).
CREATE TABLE IF NOT EXISTS memory (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  kind TEXT NOT NULL, content TEXT NOT NULL,
  created TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ','now'))
);
CREATE VIRTUAL TABLE IF NOT EXISTS memory_fts USING fts5(content, content='memory', content_rowid='id');
CREATE TRIGGER IF NOT EXISTS memory_ai AFTER INSERT ON memory BEGIN
  INSERT INTO memory_fts(rowid, content) VALUES (new.id, new.content);
END;
CREATE TRIGGER IF NOT EXISTS memory_ad AFTER DELETE ON memory BEGIN
  INSERT INTO memory_fts(memory_fts, rowid, content) VALUES ('delete', old.id, old.content);
END;
CREATE TRIGGER IF NOT EXISTS memory_au AFTER UPDATE ON memory BEGIN
  INSERT INTO memory_fts(memory_fts, rowid, content) VALUES ('delete', old.id, old.content);
  INSERT INTO memory_fts(rowid, content) VALUES (new.id, new.content);
END;

CREATE TABLE IF NOT EXISTS chat (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  role TEXT NOT NULL, content TEXT NOT NULL,
  created TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ','now'))
);

-- Encrypted secrets (AES-256-GCM blobs; the master key is NOT in the database). Never exported.
CREATE TABLE IF NOT EXISTS secret (
  name TEXT PRIMARY KEY, blob TEXT NOT NULL,
  updated TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ','now'))
);

-- Non-secret app flags: onboarded, ai_skipped, ai_provider, <provider>_model, models_<provider>.
CREATE TABLE IF NOT EXISTS setting (key TEXT PRIMARY KEY, value TEXT NOT NULL);

-- Running detail, derived from the activity list payload (one row per run).
CREATE TABLE IF NOT EXISTS run (
  garmin_id INTEGER PRIMARY KEY,
  avg_speed REAL,      -- m/s
  max_hr REAL, cadence REAL, stride_cm REAL, gct_ms REAL, vert_osc_cm REAL,
  vo2max REAL, elev_gain REAL, load REAL, te_aerobic REAL, te_anaerobic REAL,
  z1 REAL, z2 REAL, z3 REAL, z4 REAL, z5 REAL   -- seconds in HR zone
);

-- Laps / splits inside one activity (interval reps, warm-up, recoveries, km splits).
CREATE TABLE IF NOT EXISTS split (
  garmin_id INTEGER NOT NULL, idx INTEGER NOT NULL,
  kind TEXT,           -- lap kind from Garmin (active, rest, warmup, cooldown, interval, recovery) or "lap"
  distance_m REAL, duration_s REAL, avg_hr REAL, max_hr REAL, cadence REAL, elev_gain REAL,
  PRIMARY KEY (garmin_id, idx)
);
