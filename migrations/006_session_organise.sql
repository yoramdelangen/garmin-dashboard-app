-- Pinned chats and tags with context. Idempotent. A chat can have several tags; the context text of each tag is
-- given to the coach in every chat that carries the tag.
CREATE TABLE IF NOT EXISTS session_pin (
  session_id INTEGER PRIMARY KEY,
  pinned_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ','now'))
);
CREATE TABLE IF NOT EXISTS tag (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  name TEXT NOT NULL UNIQUE COLLATE NOCASE,
  color TEXT NOT NULL DEFAULT 'teal',
  context TEXT NOT NULL DEFAULT '',
  created TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ','now'))
);
CREATE TABLE IF NOT EXISTS session_tag (
  session_id INTEGER NOT NULL,
  tag_id INTEGER NOT NULL,
  PRIMARY KEY (session_id, tag_id)
);
CREATE INDEX IF NOT EXISTS session_tag_by_tag ON session_tag(tag_id);
