-- Morning check-in: how rested you feel, paired by date with that night's Garmin numbers. Idempotent.
CREATE TABLE IF NOT EXISTS checkin (
  date TEXT PRIMARY KEY,                       -- YYYY-MM-DD (the morning)
  rested INTEGER NOT NULL,                     -- 1 wrecked .. 5 great
  legs TEXT,                                   -- fresh | okay | heavy
  tags TEXT NOT NULL DEFAULT '[]',             -- JSON array of tag keys (see feel.rs)
  created TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ','now'))
);
