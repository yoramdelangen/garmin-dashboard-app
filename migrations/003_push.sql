-- Web push subscriptions (one per browser/device). The VAPID private key lives in the encrypted `secret` table.
CREATE TABLE IF NOT EXISTS push_sub (
  id INTEGER PRIMARY KEY,
  endpoint TEXT NOT NULL UNIQUE,
  p256dh TEXT NOT NULL,
  auth TEXT NOT NULL,
  created TEXT NOT NULL DEFAULT (datetime('now'))
);
