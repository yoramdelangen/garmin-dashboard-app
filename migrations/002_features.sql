-- Redesign features. Idempotent, applied on every start after 001.

-- Your 1-10 score and note for a finished workout.
CREATE TABLE IF NOT EXISTS activity_score (
  garmin_id INTEGER PRIMARY KEY, score INTEGER NOT NULL, note TEXT,
  created TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ','now'))
);

-- Short summaries: one per night ("sleep", ref = date) or workout ("activity", ref = garmin id).
CREATE TABLE IF NOT EXISTS summary (
  kind TEXT NOT NULL, ref TEXT NOT NULL, text TEXT NOT NULL, source TEXT NOT NULL DEFAULT 'rules',
  created TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ','now')),
  PRIMARY KEY (kind, ref)
);

-- Recommendations to change a workout. Nothing changes until status = approved.
CREATE TABLE IF NOT EXISTS recommendation (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  date TEXT NOT NULL, title TEXT NOT NULL, detail TEXT NOT NULL DEFAULT '',
  from_workout TEXT, to_workout TEXT, reasons TEXT NOT NULL DEFAULT '[]',
  status TEXT NOT NULL DEFAULT 'pending',       -- pending | approved | declined
  source TEXT NOT NULL DEFAULT 'rules',
  created TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ','now'))
);

-- Life events: injury, baby, puppy, night shifts, other. end_date NULL = open.
CREATE TABLE IF NOT EXISTS event (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  kind TEXT NOT NULL, title TEXT NOT NULL,
  body_part TEXT, severity INTEGER, phase TEXT,
  start_date TEXT NOT NULL, end_date TEXT,
  impact_sleep INTEGER NOT NULL DEFAULT 0, impact_energy INTEGER NOT NULL DEFAULT 0, impact_time INTEGER NOT NULL DEFAULT 0,
  impact_source TEXT NOT NULL DEFAULT 'manual',
  status TEXT NOT NULL DEFAULT 'open',
  created TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ','now'))
);
CREATE TABLE IF NOT EXISTS pain_log (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  event_id INTEGER NOT NULL, date TEXT NOT NULL, garmin_id INTEGER, pain INTEGER NOT NULL, note TEXT
);

-- Gear. Wear is computed from activities of the tied types since start_date.
CREATE TABLE IF NOT EXISTS gear (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  name TEXT NOT NULL, kind TEXT NOT NULL DEFAULT 'shoes',
  max_km REAL NOT NULL DEFAULT 600, start_km REAL NOT NULL DEFAULT 0,
  workout_types TEXT NOT NULL DEFAULT 'running',
  start_date TEXT NOT NULL, retired INTEGER NOT NULL DEFAULT 0, garmin_uuid TEXT
);

-- Heart-rate zones defined in the app (max_hr lives in setting).
CREATE TABLE IF NOT EXISTS zone (
  idx INTEGER PRIMARY KEY, low INTEGER NOT NULL, high INTEGER NOT NULL
);

-- Schedules and the workout library (a workout may belong to no schedule).
CREATE TABLE IF NOT EXISTS schedule (
  id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL, kind TEXT NOT NULL DEFAULT 'running',
  active INTEGER NOT NULL DEFAULT 1
);
CREATE TABLE IF NOT EXISTS workout (
  id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL, kind TEXT NOT NULL DEFAULT 'running',
  minutes INTEGER, details TEXT NOT NULL DEFAULT '', created TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ','now'))
);
CREATE TABLE IF NOT EXISTS schedule_item (
  id INTEGER PRIMARY KEY AUTOINCREMENT, schedule_id INTEGER NOT NULL, workout_id INTEGER NOT NULL,
  weekday INTEGER NOT NULL
);

-- Chat sessions. background = 1 for automatic sessions: stored, hidden by default.
CREATE TABLE IF NOT EXISTS session (
  id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL, background INTEGER NOT NULL DEFAULT 0,
  created TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ','now'))
);
CREATE TABLE IF NOT EXISTS session_msg (
  id INTEGER PRIMARY KEY AUTOINCREMENT, session_id INTEGER NOT NULL, role TEXT NOT NULL, content TEXT NOT NULL,
  created TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ','now'))
);

-- Open exercise database (seeded; extend by importing).
CREATE TABLE IF NOT EXISTS exercise (
  id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL UNIQUE, muscles TEXT NOT NULL DEFAULT '',
  equipment TEXT NOT NULL DEFAULT '', steps TEXT NOT NULL DEFAULT '', video_url TEXT
);

-- In-app notifications (also what a push would carry).
CREATE TABLE IF NOT EXISTS notice (
  id INTEGER PRIMARY KEY AUTOINCREMENT, kind TEXT NOT NULL, title TEXT NOT NULL, body TEXT NOT NULL DEFAULT '',
  href TEXT NOT NULL DEFAULT '/', read INTEGER NOT NULL DEFAULT 0,
  created TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ','now'))
);

-- Several goals at once. kind: race (target = seconds, extra = distance km) | weight (kg) | daily (metric in extra, e.g. steps)
-- | zone2 (target = % of time in zone 2). deadline is optional.
CREATE TABLE IF NOT EXISTS aim (
  id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL, kind TEXT NOT NULL,
  target REAL NOT NULL, extra TEXT NOT NULL DEFAULT '', deadline TEXT, done INTEGER NOT NULL DEFAULT 0,
  created TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ','now'))
);
CREATE TABLE IF NOT EXISTS weight_log (date TEXT PRIMARY KEY, kg REAL NOT NULL);
