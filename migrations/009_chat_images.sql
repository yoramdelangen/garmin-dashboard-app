-- Photos attached to chat messages (resized in the browser, JPEG/PNG/WebP, a few hundred KB each).
CREATE TABLE IF NOT EXISTS session_msg_image (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  msg_id INTEGER NOT NULL,
  mime TEXT NOT NULL,
  data BLOB NOT NULL
);
CREATE INDEX IF NOT EXISTS session_msg_image_msg ON session_msg_image (msg_id);
