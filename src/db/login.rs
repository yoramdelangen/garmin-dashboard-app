//! Sign-in sessions for the dashboard. Same rules as db/mod.rs: bound parameters only.
//! The cookie token itself is never stored, only its SHA-256.
use super::Db;
use anyhow::Result;
use rusqlite::params;

/// Sessions live this long after their last use.
pub const LOGIN_DAYS: i64 = 30;

impl Db {
    pub async fn login_create(&self, hash: String, agent: String) -> Result<()> {
        self.run(move |c| {
            c.execute("DELETE FROM login_session WHERE expires < strftime('%Y-%m-%dT%H:%M:%SZ','now')", [])?;
            c.execute(
                "INSERT OR REPLACE INTO login_session (token_hash, expires, agent) \
                 VALUES (?1, strftime('%Y-%m-%dT%H:%M:%SZ','now', ?2), ?3)",
                params![hash, format!("+{LOGIN_DAYS} days"), agent.chars().take(200).collect::<String>()],
            )?;
            Ok(())
        })
        .await
    }
    /// True when the session exists and has not expired. Using it pushes the expiry out again (at most hourly).
    pub async fn login_valid(&self, hash: String) -> Result<bool> {
        self.run(move |c| {
            let ok: i64 = c.query_row(
                "SELECT COUNT(*) FROM login_session WHERE token_hash = ?1 AND expires >= strftime('%Y-%m-%dT%H:%M:%SZ','now')",
                params![hash],
                |r| r.get(0),
            )?;
            if ok == 1 {
                c.execute(
                    "UPDATE login_session SET last_seen = strftime('%Y-%m-%dT%H:%M:%SZ','now'), \
                            expires = strftime('%Y-%m-%dT%H:%M:%SZ','now', ?2) \
                     WHERE token_hash = ?1 AND last_seen < strftime('%Y-%m-%dT%H:%M:%SZ','now','-1 hour')",
                    params![hash, format!("+{LOGIN_DAYS} days")],
                )?;
            }
            Ok(ok == 1)
        })
        .await
    }
    pub async fn login_delete(&self, hash: String) -> Result<()> {
        self.run(move |c| {
            c.execute("DELETE FROM login_session WHERE token_hash = ?1", params![hash])?;
            Ok(())
        })
        .await
    }
    /// Sign out everywhere (every device).
    pub async fn login_delete_all(&self) -> Result<()> {
        self.run(|c| {
            c.execute("DELETE FROM login_session", [])?;
            Ok(())
        })
        .await
    }
    pub async fn login_count(&self) -> Result<i64> {
        self.run(|c| Ok(c.query_row("SELECT COUNT(*) FROM login_session WHERE expires >= strftime('%Y-%m-%dT%H:%M:%SZ','now')", [], |r| r.get(0))?)).await
    }
}

#[cfg(test)]
mod tests {
    use crate::{config::Config, db::Db};

    #[tokio::test]
    async fn sessions_create_expire_and_sign_out() {
        let dir = std::env::temp_dir().join(format!("gc-login-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut cfg = Config::test_default();
        cfg.db_path = dir.join("t.db");
        let db = Db::connect(&cfg).await.unwrap();
        assert!(!db.login_valid("nope".into()).await.unwrap());
        db.login_create("aaa".into(), "test".into()).await.unwrap();
        assert!(db.login_valid("aaa".into()).await.unwrap());
        db.run(|c| Ok(c.execute("UPDATE login_session SET expires = '2000-01-01T00:00:00Z'", [])?)).await.unwrap();
        assert!(!db.login_valid("aaa".into()).await.unwrap());
        db.login_create("bbb".into(), "x".into()).await.unwrap();
        db.login_create("ccc".into(), "x".into()).await.unwrap();
        assert_eq!(db.login_count().await.unwrap(), 2);
        db.login_delete("bbb".into()).await.unwrap();
        assert!(!db.login_valid("bbb".into()).await.unwrap());
        db.login_delete_all().await.unwrap();
        assert!(!db.login_valid("ccc".into()).await.unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

impl Db {
    pub async fn passkey_add(&self, id: String, public_key: String, name: String) -> Result<()> {
        self.run(move |c| {
            c.execute(
                "INSERT OR REPLACE INTO passkey (id, public_key, name) VALUES (?1, ?2, ?3)",
                params![id, public_key, name.trim().chars().take(40).collect::<String>()],
            )?;
            Ok(())
        })
        .await
    }
    /// (public key, sign count) of a passkey.
    pub async fn passkey_get(&self, id: String) -> Result<Option<(String, i64)>> {
        self.run(move |c| {
            let mut s = c.prepare("SELECT public_key, sign_count FROM passkey WHERE id = ?1")?;
            let mut r = s.query(params![id])?;
            Ok(match r.next()? {
                Some(row) => Some((row.get(0)?, row.get(1)?)),
                None => None,
            })
        })
        .await
    }
    pub async fn passkey_used(&self, id: String, count: i64) -> Result<()> {
        self.run(move |c| {
            c.execute("UPDATE passkey SET sign_count = ?2, last_used = strftime('%Y-%m-%dT%H:%M:%SZ','now') WHERE id = ?1", params![id, count])?;
            Ok(())
        })
        .await
    }
    pub async fn passkey_list(&self) -> Result<Vec<serde_json::Value>> {
        self.run(|c| super::rows(c, "SELECT id, name, created, last_used FROM passkey ORDER BY created", [])).await
    }
    pub async fn passkey_delete(&self, id: String) -> Result<()> {
        self.run(move |c| {
            c.execute("DELETE FROM passkey WHERE id = ?1", params![id])?;
            Ok(())
        })
        .await
    }
}

impl Db {
    /// Replaces all recovery codes with these hashes.
    pub async fn recovery_set(&self, hashes: Vec<String>) -> Result<()> {
        self.run(move |c| {
            c.execute("DELETE FROM recovery_code", [])?;
            for h in hashes {
                c.execute("INSERT OR IGNORE INTO recovery_code (hash) VALUES (?1)", params![h])?;
            }
            Ok(())
        })
        .await
    }
    /// True (and the code is gone) when this hash is an unused recovery code.
    pub async fn recovery_use(&self, hash: String) -> Result<bool> {
        self.run(move |c| Ok(c.execute("DELETE FROM recovery_code WHERE hash = ?1", params![hash])? == 1)).await
    }
    pub async fn recovery_count(&self) -> Result<i64> {
        self.run(|c| Ok(c.query_row("SELECT COUNT(*) FROM recovery_code", [], |r| r.get(0))?)).await
    }
}
