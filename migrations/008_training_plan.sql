-- Dated multi-week training plans. Idempotent.
-- status: draft (proposed, changes nothing) | active (replaces the weekly schedule on the dates it covers) | done | cancelled.
-- A draft with `replaces` set is a proposed change to an active plan: applying it swaps the future sessions of that plan.
CREATE TABLE IF NOT EXISTS training_plan (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  title TEXT NOT NULL,
  aim_id INTEGER,
  start_date TEXT NOT NULL,
  end_date TEXT NOT NULL,
  status TEXT NOT NULL DEFAULT 'draft',
  summary TEXT NOT NULL DEFAULT '',
  replaces INTEGER,
  goal_deadline TEXT,
  created TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ','now')),
  activated TEXT
);
-- intensity: easy | moderate | hard. kind: running | exercise | mobility. status: planned | done | skipped.
CREATE TABLE IF NOT EXISTS planned_session (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  plan_id INTEGER NOT NULL,
  date TEXT NOT NULL,
  name TEXT NOT NULL,
  kind TEXT NOT NULL DEFAULT 'running',
  intensity TEXT NOT NULL DEFAULT 'easy',
  minutes INTEGER,
  distance_km REAL,
  details TEXT NOT NULL DEFAULT '',
  workout_id INTEGER,
  status TEXT NOT NULL DEFAULT 'planned',
  garmin_id TEXT
);
CREATE INDEX IF NOT EXISTS planned_session_plan ON planned_session (plan_id, date);
CREATE INDEX IF NOT EXISTS planned_session_date ON planned_session (date);
-- Proactive "consider re-planning" nudges. `key` makes one situation produce one nudge. status: pending | accepted | dismissed.
CREATE TABLE IF NOT EXISTS replan_nudge (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  key TEXT NOT NULL UNIQUE,
  trigger TEXT NOT NULL,
  plan_id INTEGER NOT NULL,
  reason TEXT NOT NULL,
  from_date TEXT NOT NULL,
  status TEXT NOT NULL DEFAULT 'pending',
  created TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ','now'))
);
