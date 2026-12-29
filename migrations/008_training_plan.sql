-- Dated multi-week training plans. Idempotent.
-- status: draft (proposed, changes nothing) | active (replaces the weekly schedule on the dates it covers) | done | cancelled.
-- A draft with `replaces` set is a proposed change to an active plan: applying it swaps the future sessions of that plan.
-- Plans live in the existing `plan` table, extended with columns in db::extend_plan (SQLite cannot ADD COLUMN idempotently in SQL).
-- plan.status: text (old markdown plan) | draft | active | done | cancelled. A draft with `replaces` set is a proposed change to that active plan.
-- plan.markdown holds the plan's summary text.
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
