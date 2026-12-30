use std::path::Path;
use std::sync::Arc;

use rusqlite::{params, OptionalExtension, Row};

use verdant_core::config::Paths;
use verdant_core::db::Db;
use verdant_core::model::{
    now_millis, AccountKind, AccountRecord, ContentKind, ContentRecord, InstanceRecord, Loader,
    Provider, SkinRecord,
};
use verdant_core::{Error, Result};

#[derive(Clone)]
pub struct InstanceStore {
    pub paths: Paths,
    pub db: Arc<Db>,
}

impl InstanceStore {
    pub fn new(paths: Paths, db: Arc<Db>) -> Self {
        Self { paths, db }
    }

    pub async fn list_instances(&self) -> Result<Vec<InstanceRecord>> {
        self.db
            .call(|conn| {
                let mut stmt = conn.prepare(
                    "SELECT id, name, icon, mc_version, loader, loader_version, java_path,
                            min_memory_mb, max_memory_mb, jvm_args_json, group_name, tags_json,
                            created_at, last_played_at, total_play_ms, notes
                     FROM instances
                     ORDER BY COALESCE(last_played_at, created_at) DESC, name COLLATE NOCASE",
                )?;
                let rows = stmt.query_map([], row_to_instance)?;
                let mut out = Vec::new();
                for row in rows {
                    out.push(row?);
                }
                Ok(out)
            })
            .await
    }

    pub async fn get_instance(&self, id: &str) -> Result<InstanceRecord> {
        let id = id.to_string();
        self.db
            .call(move |conn| {
                conn.query_row(
                    "SELECT id, name, icon, mc_version, loader, loader_version, java_path,
                            min_memory_mb, max_memory_mb, jvm_args_json, group_name, tags_json,
                            created_at, last_played_at, total_play_ms, notes
                     FROM instances WHERE id=?1",
                    [&id],
                    row_to_instance,
                )
                .optional()?
                .ok_or_else(|| Error::NotFound(format!("instance {id}")))
            })
            .await
    }

    pub async fn insert_instance(&self, rec: &InstanceRecord) -> Result<()> {
        let rec = rec.clone();
        let paths = &self.paths;
        std::fs::create_dir_all(paths.game_dir(&rec.id))?;
        std::fs::create_dir_all(paths.game_dir(&rec.id).join("mods"))?;
        self.db
            .call(move |conn| {
                conn.execute(
                    "INSERT INTO instances(id, name, icon, mc_version, loader, loader_version, java_path,
                        min_memory_mb, max_memory_mb, jvm_args_json, group_name, tags_json,
                        created_at, last_played_at, total_play_ms, notes)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
                    params![
                        rec.id,
                        rec.name,
                        rec.icon,
                        rec.mc_version,
                        rec.loader.as_str(),
                        rec.loader_version,
                        rec.java_path,
                        rec.min_memory_mb,
                        rec.max_memory_mb,
                        serde_json::to_string(&rec.jvm_args).unwrap_or_else(|_| "[]".into()),
                        rec.group_name,
                        serde_json::to_string(&rec.tags).unwrap_or_else(|_| "[]".into()),
                        rec.created_at,
                        rec.last_played_at,
                        rec.total_play_ms,
                        rec.notes,
                    ],
                )?;
                Ok(())
            })
            .await
    }

    pub async fn update_instance(&self, rec: &InstanceRecord) -> Result<()> {
        let rec = rec.clone();
        self.db
            .call(move |conn| {
                let changed = conn.execute(
                    "UPDATE instances SET name=?2, icon=?3, mc_version=?4, loader=?5, loader_version=?6,
                        java_path=?7, min_memory_mb=?8, max_memory_mb=?9, jvm_args_json=?10,
                        group_name=?11, tags_json=?12, last_played_at=?13, total_play_ms=?14, notes=?15
                     WHERE id=?1",
                    params![
                        rec.id,
                        rec.name,
                        rec.icon,
                        rec.mc_version,
                        rec.loader.as_str(),
                        rec.loader_version,
                        rec.java_path,
                        rec.min_memory_mb,
                        rec.max_memory_mb,
                        serde_json::to_string(&rec.jvm_args).unwrap_or_else(|_| "[]".into()),
                        rec.group_name,
                        serde_json::to_string(&rec.tags).unwrap_or_else(|_| "[]".into()),
                        rec.last_played_at,
                        rec.total_play_ms,
                        rec.notes,
                    ],
                )?;
                if changed == 0 {
                    return Err(Error::NotFound(format!("instance {}", rec.id)));
                }
                Ok(())
            })
            .await
    }

    pub async fn delete_instance(&self, id: &str) -> Result<()> {
        let rec = self.get_instance(id).await?;
        let id = id.to_string();
        self.db
            .call(move |conn| {
                conn.execute("DELETE FROM instances WHERE id=?1", [&id])?;
                Ok(())
            })
            .await?;
        let dir = self.paths.instance_dir(&rec.id);
        if dir.exists() {
            let _ = make_tree_writable(&dir);
            tokio::fs::remove_dir_all(&dir).await?;
        }
        Ok(())
    }

    pub async fn list_content(&self, instance_id: &str) -> Result<Vec<ContentRecord>> {
        let instance_id = instance_id.to_string();
        self.db
            .call(move |conn| {
                let mut stmt = conn.prepare(
                    "SELECT id, instance_id, provider, project_id, version_id, name, filename, kind,
                            enabled, installed_at, meta_json
                     FROM installed_content WHERE instance_id=?1 ORDER BY kind, name COLLATE NOCASE",
                )?;
                let rows = stmt.query_map([&instance_id], row_to_content)?;
                let mut out = Vec::new();
                for row in rows {
                    out.push(row?);
                }
                Ok(out)
            })
            .await
    }

    pub async fn all_content(&self) -> Result<Vec<ContentRecord>> {
        self.db
            .call(|conn| {
                let mut stmt = conn.prepare(
                    "SELECT id, instance_id, provider, project_id, version_id, name, filename, kind,
                            enabled, installed_at, meta_json
                     FROM installed_content ORDER BY instance_id, kind, name COLLATE NOCASE",
                )?;
                let rows = stmt.query_map([], row_to_content)?;
                let mut out = Vec::new();
                for row in rows {
                    out.push(row?);
                }
                Ok(out)
            })
            .await
    }

    pub async fn get_content(&self, id: &str) -> Result<ContentRecord> {
        let id = id.to_string();
        self.db
            .call(move |conn| {
                conn.query_row(
                    "SELECT id, instance_id, provider, project_id, version_id, name, filename, kind,
                            enabled, installed_at, meta_json
                     FROM installed_content WHERE id=?1",
                    [&id],
                    row_to_content,
                )
                .optional()?
                .ok_or_else(|| Error::NotFound(format!("content {id}")))
            })
            .await
    }

    pub async fn upsert_content(&self, rec: &ContentRecord) -> Result<()> {
        let rec = rec.clone();
        self.db
            .call(move |conn| {
                conn.execute(
                    "INSERT INTO installed_content(id, instance_id, provider, project_id, version_id, name,
                        filename, kind, enabled, installed_at, meta_json)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                     ON CONFLICT(instance_id, filename) DO UPDATE SET
                        id=excluded.id, provider=excluded.provider, project_id=excluded.project_id,
                        version_id=excluded.version_id, name=excluded.name, kind=excluded.kind,
                        enabled=excluded.enabled, installed_at=excluded.installed_at,
                        meta_json=excluded.meta_json",
                    params![
                        rec.id,
                        rec.instance_id,
                        rec.provider.as_str(),
                        rec.project_id,
                        rec.version_id,
                        rec.name,
                        rec.filename,
                        rec.kind.as_str(),
                        i64::from(rec.enabled),
                        rec.installed_at,
                        rec.meta.to_string(),
                    ],
                )?;
                Ok(())
            })
            .await
    }

    pub async fn set_content_enabled(&self, id: &str, enabled: bool) -> Result<ContentRecord> {
        let id_owned = id.to_string();
        self.db
            .call(move |conn| {
                conn.execute(
                    "UPDATE installed_content SET enabled=?2 WHERE id=?1",
                    params![id_owned, i64::from(enabled)],
                )?;
                Ok(())
            })
            .await?;
        self.get_content(id).await
    }

    pub async fn delete_content_row(&self, id: &str) -> Result<()> {
        let id = id.to_string();
        self.db
            .call(move |conn| {
                conn.execute("DELETE FROM installed_content WHERE id=?1", [&id])?;
                Ok(())
            })
            .await
    }

    /// Starts a play session and returns the session id.
    pub async fn start_play_session(&self, instance_id: &str) -> Result<String> {
        let id = uuid::Uuid::new_v4().to_string();
        let instance_id = instance_id.to_string();
        let session_id = id.clone();
        self.db
            .call(move |conn| {
                conn.execute(
                    "INSERT INTO play_sessions(id, instance_id, started_at) VALUES (?1, ?2, ?3)",
                    params![session_id, instance_id, now_millis()],
                )?;
                Ok(())
            })
            .await?;
        Ok(id)
    }

    /// Ends a session, records exit code and adds elapsed time to the instance.
    pub async fn finish_play_session(
        &self,
        session_id: &str,
        instance_id: &str,
        started_ms: i64,
        exit_code: Option<i32>,
    ) -> Result<i64> {
        let ended = now_millis();
        let elapsed = (ended - started_ms).max(0);
        let session_id = session_id.to_string();
        let instance_id = instance_id.to_string();
        self.db
            .call(move |conn| {
                // Only add time once: a session already closed elsewhere (e.g.
                // reconciled at startup after a previous launcher crashed) must
                // not be counted twice.
                let updated = conn.execute(
                    "UPDATE play_sessions SET ended_at=?2, exit_code=?3 WHERE id=?1 AND ended_at IS NULL",
                    params![session_id, ended, exit_code],
                )?;
                if updated > 0 {
                    conn.execute(
                        "UPDATE instances SET total_play_ms = total_play_ms + ?2, last_played_at = ?3 WHERE id=?1",
                        params![instance_id, elapsed, ended],
                    )?;
                }
                Ok(())
            })
            .await?;
        Ok(elapsed)
    }

    /// Closes play sessions that were left open by a previous launcher process
    /// that exited (or was killed) while the game was running. Runs once at
    /// startup, synchronously, before any job can launch a game.
    ///
    /// The end time is the last modification of the instance's launch log
    /// clamped to `[started_at, now]` — the last moment the previous launcher
    /// was alive and recording the session. Exit code stays unknown (`NULL`).
    pub fn reconcile_orphaned_sessions_blocking(&self) -> Result<usize> {
        let orphaned: Vec<(String, String, i64)> = self.db.call_blocking(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, instance_id, started_at FROM play_sessions WHERE ended_at IS NULL",
            )?;
            let rows = stmt.query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                ))
            })?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            Ok(out)
        })?;
        if orphaned.is_empty() {
            return Ok(0);
        }
        let now = now_millis();
        let resolved: Vec<(String, String, i64, i64)> = orphaned
            .into_iter()
            .map(|(id, instance_id, started)| {
                let log = crate::process::default_log_file(&self.paths.game_dir(&instance_id));
                let modified_ms = std::fs::metadata(&log)
                    .and_then(|meta| meta.modified())
                    .ok()
                    .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_millis() as i64);
                let ended = modified_ms.unwrap_or(now).clamp(started, now);
                (id, instance_id, started, ended)
            })
            .collect();
        let count = resolved.len();
        self.db.call_blocking(move |conn| {
            let tx = conn.transaction()?;
            for (id, instance_id, started, ended) in &resolved {
                let updated = tx.execute(
                    "UPDATE play_sessions SET ended_at=?2, exit_code=NULL WHERE id=?1 AND ended_at IS NULL",
                    params![id, ended],
                )?;
                if updated > 0 {
                    tx.execute(
                        "UPDATE instances SET total_play_ms = total_play_ms + ?2, last_played_at = ?3 WHERE id=?1",
                        params![instance_id, (ended - started).max(0), ended],
                    )?;
                }
            }
            tx.commit()?;
            Ok(())
        })?;
        Ok(count)
    }

    pub async fn list_accounts(&self) -> Result<Vec<AccountRecord>> {
        self.db
            .call(|conn| {
                let mut stmt = conn.prepare(
                    "SELECT id, username, uuid, kind, skin_variant, active, created_at FROM accounts ORDER BY created_at",
                )?;
                let rows = stmt.query_map([], |row| {
                    Ok(AccountRecord {
                        id: row.get(0)?,
                        username: row.get(1)?,
                        uuid: row.get(2)?,
                        kind: AccountKind::parse(&row.get::<_, String>(3)?),
                        skin_variant: row.get(4)?,
                        active: row.get::<_, i64>(5)? != 0,
                        created_at: row.get(6)?,
                    })
                })?;
                let mut out = Vec::new();
                for row in rows {
                    out.push(row?);
                }
                Ok(out)
            })
            .await
    }

    pub async fn insert_account(&self, account: &AccountRecord) -> Result<()> {
        let account = account.clone();
        self.db
            .call(move |conn| {
                conn.execute(
                    "INSERT INTO accounts(id, username, uuid, kind, skin_variant, active, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                     ON CONFLICT(id) DO UPDATE SET
                        username=excluded.username, uuid=excluded.uuid, kind=excluded.kind,
                        skin_variant=excluded.skin_variant, active=excluded.active",
                    params![
                        account.id,
                        account.username,
                        account.uuid,
                        account.kind.as_str(),
                        account.skin_variant,
                        i64::from(account.active),
                        account.created_at
                    ],
                )?;
                Ok(())
            })
            .await
    }

    pub async fn set_active_account(&self, id: &str) -> Result<()> {
        let id = id.to_string();
        self.db
            .call(move |conn| {
                let tx = conn.transaction()?;
                tx.execute("UPDATE accounts SET active=0", [])?;
                tx.execute("UPDATE accounts SET active=1 WHERE id=?1", [&id])?;
                tx.commit()?;
                Ok(())
            })
            .await
    }

    pub async fn delete_account(&self, id: &str) -> Result<()> {
        let id = id.to_string();
        self.db
            .call(move |conn| {
                conn.execute("DELETE FROM accounts WHERE id=?1", [&id])?;
                Ok(())
            })
            .await
    }

    pub async fn setting(&self, key: &str) -> Result<Option<String>> {
        let key = key.to_string();
        self.db
            .call(move |conn| {
                Ok(conn
                    .query_row("SELECT value FROM settings WHERE key=?1", [&key], |row| {
                        row.get(0)
                    })
                    .optional()?)
            })
            .await
    }

    /// Synchronous settings read for `LauncherService::new`, which runs
    /// before the async runtime is available (CLI and the Tauri boot thread).
    pub fn setting_blocking(&self, key: &str) -> Result<Option<String>> {
        let key = key.to_string();
        self.db.call_blocking(move |conn| {
            Ok(conn
                .query_row("SELECT value FROM settings WHERE key=?1", [&key], |row| {
                    row.get(0)
                })
                .optional()?)
        })
    }

    pub async fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        let key = key.to_string();
        let value = value.to_string();
        self.db
            .call(move |conn| {
                conn.execute(
                    "INSERT INTO settings(key, value) VALUES (?1, ?2)
                     ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                    params![key, value],
                )?;
                Ok(())
            })
            .await
    }

    pub async fn delete_setting(&self, key: &str) -> Result<()> {
        let key = key.to_string();
        self.db
            .call(move |conn| {
                conn.execute("DELETE FROM settings WHERE key=?1", [&key])?;
                Ok(())
            })
            .await
    }

    /// Adds time already accumulated by a still-running session (called after
    /// the session row has been ended).
    pub async fn touch_playtime(&self, instance_id: &str, added_ms: i64) -> Result<()> {
        let instance_id = instance_id.to_string();
        let now = now_millis();
        self.db
            .call(move |conn| {
                conn.execute(
                    "UPDATE instances SET total_play_ms = total_play_ms + ?2, last_played_at = ?3 WHERE id=?1",
                    params![instance_id, added_ms.max(0), now],
                )?;
                Ok(())
            })
            .await
    }
}

/// Recursively clears read-only attributes so directories copied from the CAS
/// can be removed on Windows.
pub fn make_tree_writable(path: &Path) -> Result<()> {
    if !path.exists() {
        return Ok(());
    }
    let mut stack = vec![path.to_path_buf()];
    while let Some(current) = stack.pop() {
        let meta = match std::fs::symlink_metadata(&current) {
            Ok(m) => m,
            Err(_) => continue,
        };
        if meta.is_dir() {
            if let Ok(entries) = std::fs::read_dir(&current) {
                for entry in entries.flatten() {
                    stack.push(entry.path());
                }
            }
        }
        let mut perms = meta.permissions();
        if perms.readonly() {
            #[allow(clippy::permissions_set_readonly_false)]
            perms.set_readonly(false);
            let _ = std::fs::set_permissions(&current, perms);
        }
    }
    Ok(())
}

pub fn row_to_instance(row: &Row<'_>) -> rusqlite::Result<InstanceRecord> {
    let loader: String = row.get(4)?;
    let jvm_args: String = row.get(9)?;
    let tags: String = row.get(11)?;
    Ok(InstanceRecord {
        id: row.get(0)?,
        name: row.get(1)?,
        icon: row.get(2)?,
        mc_version: row.get(3)?,
        loader: loader.parse::<Loader>().unwrap_or(Loader::Vanilla),
        loader_version: row.get(5)?,
        java_path: row.get(6)?,
        min_memory_mb: row.get(7)?,
        max_memory_mb: row.get(8)?,
        jvm_args: serde_json::from_str(&jvm_args).unwrap_or_default(),
        group_name: row.get(10)?,
        tags: serde_json::from_str(&tags).unwrap_or_default(),
        created_at: row.get(12)?,
        last_played_at: row.get(13)?,
        total_play_ms: row.get(14)?,
        notes: row.get(15)?,
    })
}

pub fn row_to_content(row: &Row<'_>) -> rusqlite::Result<ContentRecord> {
    let provider: String = row.get(2)?;
    let kind: String = row.get(7)?;
    let meta: String = row.get(10)?;
    Ok(ContentRecord {
        id: row.get(0)?,
        instance_id: row.get(1)?,
        provider: provider.parse::<Provider>().unwrap_or(Provider::Modrinth),
        project_id: row.get(3)?,
        version_id: row.get(4)?,
        name: row.get(5)?,
        filename: row.get(6)?,
        kind: ContentKind::from_loose(&kind),
        enabled: row.get::<_, i64>(8)? != 0,
        installed_at: row.get(9)?,
        meta: serde_json::from_str(&meta).unwrap_or(serde_json::Value::Null),
    })
}

/// Convenience for the skins table, only used by the Tauri facade/tests.
pub fn row_to_skin(row: &Row<'_>) -> rusqlite::Result<SkinRecord> {
    let tags_json: String = row.get(6)?;
    Ok(SkinRecord {
        id: row.get(0)?,
        name: row.get(1)?,
        variant: row.get(2)?,
        hash: row.get(3)?,
        filename: row.get(4)?,
        created_at: row.get(5)?,
        tags: verdant_core::model::parse_skin_tags(&tags_json),
    })
}
