-- One row per run whose laps were asked for: when, how many came back and, if none, why not.
CREATE TABLE IF NOT EXISTS split_check (
  garmin_id INTEGER PRIMARY KEY,
  checked_at TEXT NOT NULL DEFAULT (datetime('now')),
  laps INTEGER NOT NULL DEFAULT 0,
  note TEXT NOT NULL DEFAULT ''
);
