//! Pinned chats and tags (with context) for chat sessions. Same rules as db/mod.rs: bound parameters only.
use super::{rows, Db};
use anyhow::{bail, Result};
use rusqlite::params;
use serde_json::Value;

fn unit<T>(_: T) {}

pub const TAG_COLORS: [&str; 7] = ["teal", "blue", "violet", "orange", "rose", "green", "gray"];

impl Db {
    /// Chats, pinned first and then by latest activity; optionally only those with one tag.
    pub async fn session_list(&self, with_background: bool, tag: Option<i64>) -> Result<Vec<Value>> {
        self.run(move |c| {
            rows(
                c,
                "SELECT s.id, s.title, s.background, s.created, \
                        (SELECT MAX(m.created) FROM session_msg m WHERE m.session_id = s.id) AS last, \
                        CASE WHEN p.session_id IS NULL THEN 0 ELSE 1 END AS pinned \
                 FROM session s LEFT JOIN session_pin p ON p.session_id = s.id \
                 WHERE (?1 = 1 OR s.background = 0) \
                   AND (?2 IS NULL OR EXISTS (SELECT 1 FROM session_tag t WHERE t.session_id = s.id AND t.tag_id = ?2)) \
                 ORDER BY pinned DESC, COALESCE(last, s.created) DESC, s.id DESC LIMIT 200",
                params![with_background as i64, tag],
            )
        })
        .await
    }
    pub async fn session_pin(&self, id: i64, on: bool) -> Result<()> {
        self.run(move |c| {
            if on {
                c.execute("INSERT OR IGNORE INTO session_pin (session_id) VALUES (?1)", params![id])?;
            } else {
                c.execute("DELETE FROM session_pin WHERE session_id = ?1", params![id])?;
            }
            Ok(())
        })
        .await
    }
    /// Removes a chat with its messages, pin and tags.
    pub async fn session_delete(&self, id: i64) -> Result<()> {
        self.run(move |c| {
            let tx = c.unchecked_transaction()?;
            for q in ["DELETE FROM session_msg_image WHERE msg_id IN (SELECT id FROM session_msg WHERE session_id = ?1)", "DELETE FROM session_msg WHERE session_id = ?1", "DELETE FROM session_pin WHERE session_id = ?1", "DELETE FROM session_tag WHERE session_id = ?1", "DELETE FROM session WHERE id = ?1"] {
                tx.execute(q, params![id])?;
            }
            tx.commit()?;
            Ok(())
        })
        .await
    }
    pub async fn session_pinned(&self, id: i64) -> Result<bool> {
        self.run(move |c| Ok(!rows(c, "SELECT 1 AS x FROM session_pin WHERE session_id = ?1", params![id])?.is_empty())).await
    }

    // ---- tags ---------------------------------------------------------------------------
    pub async fn tags(&self) -> Result<Vec<Value>> {
        self.run(|c| {
            rows(
                c,
                "SELECT t.id, t.name, t.color, t.context, (SELECT COUNT(*) FROM session_tag x WHERE x.tag_id = t.id) AS chats \
                 FROM tag t ORDER BY t.name COLLATE NOCASE",
                params![],
            )
        })
        .await
    }
    pub async fn tag_get(&self, id: i64) -> Result<Option<Value>> {
        self.run(move |c| Ok(rows(c, "SELECT id, name, color, context FROM tag WHERE id = ?1", params![id])?.into_iter().next())).await
    }
    /// Creates the tag, or returns the existing one with the same name (any letter case).
    pub async fn tag_ensure(&self, name: &str, color: &str) -> Result<i64> {
        let (n, col) = (name.trim().to_string(), color.to_string());
        if n.is_empty() || n.chars().count() > 30 {
            bail!("A tag name needs 1 to 30 characters.");
        }
        self.run(move |c| {
            c.execute("INSERT OR IGNORE INTO tag (name, color) VALUES (?1, ?2)", params![n, col])?;
            Ok(c.query_row("SELECT id FROM tag WHERE name = ?1", params![n], |r| r.get(0))?)
        })
        .await
    }
    pub async fn tag_update(&self, id: i64, name: &str, color: &str, context: &str) -> Result<()> {
        let (n, col, ctx) = (name.trim().to_string(), color.to_string(), context.trim().chars().take(2000).collect::<String>());
        if n.is_empty() || n.chars().count() > 30 {
            bail!("A tag name needs 1 to 30 characters.");
        }
        self.run(move |c| Ok(unit(c.execute("UPDATE tag SET name = ?2, color = ?3, context = ?4 WHERE id = ?1", params![id, n, col, ctx])?)))
            .await
            .map_err(|e| if format!("{e:#}").contains("UNIQUE") { anyhow::anyhow!("There is already a tag with that name.") } else { e })
    }
    pub async fn tag_delete(&self, id: i64) -> Result<()> {
        self.run(move |c| {
            c.execute("DELETE FROM session_tag WHERE tag_id = ?1", params![id])?;
            c.execute("DELETE FROM tag WHERE id = ?1", params![id])?;
            Ok(())
        })
        .await
    }
    pub async fn session_tag_set(&self, session: i64, tag: i64, on: bool) -> Result<()> {
        self.run(move |c| {
            if on {
                c.execute("INSERT OR IGNORE INTO session_tag (session_id, tag_id) SELECT ?1, id FROM tag WHERE id = ?2", params![session, tag])?;
            } else {
                c.execute("DELETE FROM session_tag WHERE session_id = ?1 AND tag_id = ?2", params![session, tag])?;
            }
            Ok(())
        })
        .await
    }
    /// All tag links, for listing many chats at once.
    pub async fn session_tags_all(&self) -> Result<Vec<Value>> {
        self.run(|c| {
            rows(c, "SELECT st.session_id, t.id, t.name, t.color FROM session_tag st JOIN tag t ON t.id = st.tag_id ORDER BY t.name COLLATE NOCASE", params![])
        })
        .await
    }
    pub async fn session_tags(&self, session: i64) -> Result<Vec<Value>> {
        self.run(move |c| {
            rows(
                c,
                "SELECT t.id, t.name, t.color, t.context FROM session_tag st JOIN tag t ON t.id = st.tag_id WHERE st.session_id = ?1 ORDER BY t.name COLLATE NOCASE",
                params![session],
            )
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use crate::{config::Config, db::Db};
    async fn tmp() -> Db {
        let dir = std::env::temp_dir().join(format!("gc-org-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let mut cfg = Config::test_default();
        cfg.db_path = dir.join("t.db");
        Db::connect(&cfg).await.unwrap()
    }
    #[tokio::test]
    async fn deleting_a_chat_removes_its_traces() {
        let db = tmp().await;
        let a = db.session_new("A", false).await.unwrap();
        let b = db.session_new("B", false).await.unwrap();
        db.session_log(a, "user", "hi").await.unwrap();
        db.session_pin(a, true).await.unwrap();
        db.session_log(b, "user", "keep").await.unwrap();
        db.session_delete(a).await.unwrap();
        assert!(db.session_get(a).await.unwrap().is_none());
        assert!(db.session_msgs(a, 10).await.unwrap().is_empty());
        assert!(!db.session_pinned(a).await.unwrap());
        assert_eq!(db.session_msgs(b, 10).await.unwrap().len(), 1, "other chats stay");
    }
    #[tokio::test]
    async fn pins_tags_and_context() {
        let db = tmp().await;
        let a = db.session_new("A", false).await.unwrap();
        let b = db.session_new("B", false).await.unwrap();
        let _bg = db.session_new("hidden", true).await.unwrap();
        db.session_pin(a, true).await.unwrap();
        db.session_log(b, "user", "newer").await.unwrap();
        let l = db.session_list(false, None).await.unwrap();
        assert_eq!(l.len(), 2);
        assert_eq!(l[0]["id"], a, "pinned chat comes first even when another is newer");
        assert_eq!(l[0]["pinned"], 1);
        db.session_pin(a, false).await.unwrap();
        assert!(!db.session_pinned(a).await.unwrap());

        let t1 = db.tag_ensure("Marathon", "blue").await.unwrap();
        assert_eq!(db.tag_ensure("marathon", "rose").await.unwrap(), t1, "same name in another letter case is the same tag");
        let t2 = db.tag_ensure("Left calf", "orange").await.unwrap();
        db.tag_update(t1, "Marathon", "blue", "Goal: sub 3:30 in April. I run mornings.").await.unwrap();
        assert!(db.tag_update(t2, "MARATHON", "blue", "").await.is_err(), "duplicate names are refused");
        db.session_tag_set(a, t1, true).await.unwrap();
        db.session_tag_set(a, t2, true).await.unwrap();
        db.session_tag_set(b, t2, true).await.unwrap();
        db.session_tag_set(a, 9999, true).await.unwrap();
        assert_eq!(db.session_tags(a).await.unwrap().len(), 2, "a chat can carry several tags; unknown tags are ignored");
        assert_eq!(db.session_list(false, Some(t2)).await.unwrap().len(), 2);
        assert_eq!(db.session_list(false, Some(t1)).await.unwrap().len(), 1);
        assert_eq!(db.tags().await.unwrap().iter().find(|t| t["id"] == t2).unwrap()["chats"], 2);
        db.tag_delete(t2).await.unwrap();
        assert_eq!(db.session_tags(a).await.unwrap().len(), 1);
        assert!(db.session_tags_all().await.unwrap().iter().all(|r| r["id"] == t1));
    }
}
