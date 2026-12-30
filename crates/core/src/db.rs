use std::path::Path;
use std::sync::mpsc::{self, Sender};
use std::thread::JoinHandle;

use rusqlite::Connection;

use crate::{Error, Result};

const SCHEMA_V1: &str = r#"
CREATE TABLE IF NOT EXISTS settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS http_cache (
    url TEXT PRIMARY KEY,
    etag TEXT,
    last_modified TEXT,
    content_type TEXT,
    body BLOB NOT NULL,
    fetched_at INTEGER NOT NULL,
    expires_at INTEGER
);
CREATE TABLE IF NOT EXISTS jobs (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL,
    label TEXT NOT NULL,
    state TEXT NOT NULL,
    progress REAL NOT NULL DEFAULT 0,
    message TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS instances (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    icon TEXT,
    mc_version TEXT NOT NULL,
    loader TEXT NOT NULL,
    loader_version TEXT,
    java_path TEXT,
    min_memory_mb INTEGER NOT NULL DEFAULT 512,
    max_memory_mb INTEGER NOT NULL DEFAULT 2048,
    jvm_args_json TEXT NOT NULL DEFAULT '[]',
    group_name TEXT,
    tags_json TEXT NOT NULL DEFAULT '[]',
    created_at INTEGER NOT NULL,
    last_played_at INTEGER,
    total_play_ms INTEGER NOT NULL DEFAULT 0,
    notes TEXT
);
CREATE TABLE IF NOT EXISTS installed_content (
    id TEXT PRIMARY KEY,
    instance_id TEXT NOT NULL REFERENCES instances(id) ON DELETE CASCADE,
    provider TEXT NOT NULL,
    project_id TEXT NOT NULL,
    version_id TEXT NOT NULL,
    name TEXT NOT NULL,
    filename TEXT NOT NULL,
    kind TEXT NOT NULL,
    enabled INTEGER NOT NULL DEFAULT 1,
    installed_at INTEGER NOT NULL,
    meta_json TEXT NOT NULL DEFAULT '{}',
    UNIQUE(instance_id, filename)
);
CREATE INDEX IF NOT EXISTS idx_content_instance ON installed_content(instance_id);
CREATE TABLE IF NOT EXISTS accounts (
    id TEXT PRIMARY KEY,
    username TEXT NOT NULL,
    uuid TEXT NOT NULL,
    kind TEXT NOT NULL,
    skin_variant TEXT,
    active INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS skins (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    variant TEXT NOT NULL,
    hash TEXT NOT NULL,
    filename TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    tags_json TEXT NOT NULL DEFAULT '[]',
    sort_order INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS play_sessions (
    id TEXT PRIMARY KEY,
    instance_id TEXT NOT NULL REFERENCES instances(id) ON DELETE CASCADE,
    started_at INTEGER NOT NULL,
    ended_at INTEGER,
    exit_code INTEGER
);
"#;

fn migrate_skins(conn: &mut Connection) -> Result<()> {
    let existing: Vec<String> = {
        let mut stmt = conn.prepare("PRAGMA table_info(skins)")?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(1))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    if !existing.iter().any(|name| name == "tags_json") {
        conn.execute(
            "ALTER TABLE skins ADD COLUMN tags_json TEXT NOT NULL DEFAULT '[]'",
            [],
        )?;
    }
    if !existing.iter().any(|name| name == "sort_order") {
        conn.execute(
            "ALTER TABLE skins ADD COLUMN sort_order INTEGER NOT NULL DEFAULT 0",
            [],
        )?;
        let ids: Vec<String> = {
            let mut stmt = conn.prepare("SELECT id FROM skins ORDER BY created_at DESC, id ASC")?;
            let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        for (index, id) in ids.iter().enumerate() {
            conn.execute(
                "UPDATE skins SET sort_order=?2 WHERE id=?1",
                rusqlite::params![id, index as i64],
            )?;
        }
    }
    Ok(())
}

type DbTask = Box<dyn FnOnce(&mut Connection) + Send + 'static>;

/// A tiny dedicated-thread SQLite actor. All access goes through one thread,
/// so no blocking SQLite call can run on the UI or Tokio worker threads, and
/// single-writer semantics fall out naturally. WAL keeps reads cheap.
pub struct Db {
    tx: Sender<DbTask>,
    join: std::sync::Mutex<Option<JoinHandle<()>>>,
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.execute_batch(SCHEMA_V1)?;
        migrate_skins(&mut conn)?;
        let (tx, rx) = mpsc::channel::<DbTask>();
        let join = std::thread::Builder::new()
            .name("verdant-db".into())
            .spawn(move || {
                while let Ok(task) = rx.recv() {
                    task(&mut conn);
                }
                // Last connection close checkpoints the WAL.
                let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
            })
            .map_err(Error::Io)?;
        Ok(Self {
            tx,
            join: std::sync::Mutex::new(Some(join)),
        })
    }

    /// Runs `f` on the database thread. Blocking from async callers is fine:
    /// Tokio tasks simply await the oneshot while the DB thread does the work.
    pub async fn call<F, R>(&self, f: F) -> Result<R>
    where
        F: FnOnce(&mut Connection) -> Result<R> + Send + 'static,
        R: Send + 'static,
    {
        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
        self.tx
            .send(Box::new(move |conn| {
                let _ = reply_tx.send(f(conn));
            }))
            .map_err(|_| Error::other("database worker has stopped"))?;
        reply_rx
            .await
            .map_err(|_| Error::other("database worker stopped before replying"))?
    }

    /// Synchronous variant for non-async destructors and startup code.
    pub fn call_blocking<F, R>(&self, f: F) -> Result<R>
    where
        F: FnOnce(&mut Connection) -> Result<R> + Send + 'static,
        R: Send + 'static,
    {
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        self.tx
            .send(Box::new(move |conn| {
                let _ = reply_tx.send(f(conn));
            }))
            .map_err(|_| Error::other("database worker has stopped"))?;
        reply_rx
            .recv()
            .map_err(|_| Error::other("database worker stopped before replying"))?
    }
}

impl Drop for Db {
    fn drop(&mut self) {
        // Dropping the sender ends the worker loop. We cannot move `tx` out of
        // `&mut self`, so replace the channel with a dead one first.
        let (dead_tx, dead_rx) = mpsc::channel::<DbTask>();
        drop(dead_rx);
        let old = std::mem::replace(&mut self.tx, dead_tx);
        drop(old);
        if let Ok(mut guard) = self.join.lock() {
            if let Some(handle) = guard.take() {
                let _ = handle.join();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn schema_is_created_and_roundtrips() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("test.db")).unwrap();
        db.call(|conn| {
            conn.execute(
                "INSERT INTO settings(key, value) VALUES ('theme', 'dark')",
                [],
            )?;
            Ok(())
        })
        .await
        .unwrap();
        let theme: String = db
            .call(|conn| {
                Ok(
                    conn.query_row("SELECT value FROM settings WHERE key='theme'", [], |r| {
                        r.get(0)
                    })?,
                )
            })
            .await
            .unwrap();
        assert_eq!(theme, "dark");
    }

    #[tokio::test]
    async fn migrates_legacy_skins_table_with_tags_and_order() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("legacy.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE skins (
                    id TEXT PRIMARY KEY,
                    name TEXT NOT NULL,
                    variant TEXT NOT NULL,
                    hash TEXT NOT NULL,
                    filename TEXT NOT NULL,
                    created_at INTEGER NOT NULL
                );
                INSERT INTO skins VALUES ('old', 'Old', 'classic', 'h1', 'a.png', 10);
                INSERT INTO skins VALUES ('new', 'New', 'slim', 'h2', 'b.png', 20);",
            )
            .unwrap();
        }
        let db = Db::open(&path).unwrap();
        let rows = db
            .call_blocking(|conn| {
                let mut stmt = conn.prepare(
                    "SELECT id, tags_json, sort_order FROM skins ORDER BY sort_order ASC",
                )?;
                let rows = stmt.query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, i64>(2)?,
                    ))
                })?;
                Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
            })
            .unwrap();
        assert_eq!(
            rows,
            vec![
                ("new".to_string(), "[]".to_string(), 0),
                ("old".to_string(), "[]".to_string(), 1),
            ]
        );
    }

    #[tokio::test]
    async fn db_calls_do_not_block_concurrent_operations() {
        let dir = tempfile::tempdir().unwrap();
        let db = std::sync::Arc::new(Db::open(&dir.path().join("test.db")).unwrap());
        let mut tasks = Vec::new();
        for i in 0..20 {
            let db = db.clone();
            tasks.push(tokio::spawn(async move {
                db.call(move |conn| {
                    conn.execute(
                        "INSERT INTO settings(key, value) VALUES (?1, ?2)",
                        rusqlite::params![format!("k{i}"), "v"],
                    )?;
                    Ok(())
                })
                .await
            }));
        }
        for task in tasks {
            task.await.unwrap().unwrap();
        }
        let count: i64 = db
            .call(|conn| Ok(conn.query_row("SELECT COUNT(*) FROM settings", [], |r| r.get(0))?))
            .await
            .unwrap();
        assert_eq!(count, 20);
    }
}
