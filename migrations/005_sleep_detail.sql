-- Sleep stages per night (seconds) and manually logged nights. Idempotent. Kept apart from `daily` so a Garmin
-- sync can never null a value, and so manual nights are always recognisable (source = 'manual').
CREATE TABLE IF NOT EXISTS sleep_detail (
  date TEXT PRIMARY KEY,                       -- the morning you woke up, YYYY-MM-DD
  deep_s REAL, light_s REAL, rem_s REAL, awake_s REAL,
  source TEXT NOT NULL DEFAULT 'garmin',       -- garmin | manual
  bed TEXT, wake TEXT                          -- HH:MM, manual nights only
);
