-- Dashboard sign-in sessions. Only a SHA-256 of the cookie token is stored, never the token. Idempotent.
CREATE TABLE IF NOT EXISTS login_session (
  token_hash TEXT PRIMARY KEY,
  created TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ','now')),
  last_seen TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ','now')),
  expires TEXT NOT NULL,
  agent TEXT NOT NULL DEFAULT ''
);
-- Passkeys (WebAuthn, ES256). Only the public key is stored.
CREATE TABLE IF NOT EXISTS passkey (
  id TEXT PRIMARY KEY,
  public_key TEXT NOT NULL,
  sign_count INTEGER NOT NULL DEFAULT 0,
  name TEXT NOT NULL DEFAULT 'Passkey',
  created TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ','now')),
  last_used TEXT
);
-- One-time recovery codes for two-step verification (only hashes).
CREATE TABLE IF NOT EXISTS recovery_code (
  hash TEXT PRIMARY KEY,
  created TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ','now'))
);
