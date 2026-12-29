//! Instance lifecycle operations: delete, clone, export and import.

use std::path::Path;

use verdant_core::archive::{extract_zip_safe, ArchiveLimits};
use verdant_core::fsutil;
use verdant_core::model::{now_millis, ContentRecord, InstanceRecord};
use verdant_core::{Error, Result};

use super::LauncherService;

impl LauncherService {
    pub async fn delete_instance(&self, id: &str) -> Result<()> {
        if self.logs.is_running(id) {
            return Err(Error::Conflict(
                "stop the game before deleting the instance".into(),
            ));
        }
        self.store.delete_instance(id).await
    }

    /// Clones the instance directory and content metadata under a new id.
    /// The clone starts with zero playtime and no last-played timestamp.
    pub async fn clone_instance(&self, id: &str) -> Result<InstanceRecord> {
        if self.logs.is_running(id) {
            return Err(Error::Conflict(
                "stop the game before cloning the instance".into(),
            ));
        }
        let source = self.store.get_instance(id).await?;
        let mut clone = source.clone();
        clone.id = uuid::Uuid::new_v4().to_string();
        clone.name = format!("{} (copy)", source.name);
        clone.created_at = now_millis();
        clone.last_played_at = None;
        clone.total_play_ms = 0;

        let src_dir = self.paths.instance_dir(id);
        let dst_dir = self.paths.instance_dir(&clone.id);
        if src_dir.exists() {
            fsutil::copy_dir_blocking(src_dir, dst_dir.clone()).await?;
            // The readiness marker belongs to the source instance; a renamed
            // id keeps the same fingerprint, so it is safe to drop and rebuild.
            let _ = tokio::fs::remove_file(dst_dir.join(".minecraft/.verdant/ready.json")).await;
        }
        if let Err(err) = self.store.insert_instance(&clone).await {
            let _ = tokio::fs::remove_dir_all(&dst_dir).await;
            return Err(err);
        }
        for mut item in self.store.list_content(id).await? {
            let was_enabled = item.enabled;
            item.id = uuid::Uuid::new_v4().to_string();
            item.instance_id = clone.id.clone();
            item.enabled = true;
            // Copy disabled files as enabled under their canonical name.
            if !was_enabled {
                if let Ok(rel) = super::helpers::content_relative_path(&item) {
                    let canonical = self
                        .paths
                        .game_dir(&clone.id)
                        .join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
                    let disabled = super::helpers::disabled_path(&canonical);
                    if !canonical.exists() && disabled.is_file() {
                        let _ = std::fs::rename(&disabled, &canonical);
                    }
                }
            }
            self.store.upsert_content(&item).await?;
        }
        Ok(clone)
    }

    /// Exports an instance as a zip archive containing `verdant-instance.json`
    /// (metadata + content rows) and a `files/` tree mirroring the instance dir.
    /// Suitable for backups and sharing between Verdant installations.
    pub async fn export_instance(&self, id: &str, dest: &Path) -> Result<()> {
        let rec = self.store.get_instance(id).await?;
        let content = self.store.list_content(id).await?;
        let dir = self.paths.instance_dir(id);
        if !dir.is_dir() {
            return Err(Error::NotFound(format!("instance directory for {id}")));
        }
        let dest = dest.to_path_buf();
        let manifest = serde_json::json!({
            "format": 1,
            "kind": "verdant-instance",
            "instance": rec,
            "content": content,
        });
        tokio::task::spawn_blocking(move || -> Result<()> {
            use std::io::Write;
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let tmp = dest.with_extension(format!("zip.{}.tmp", uuid::Uuid::new_v4().simple()));
            let file = std::fs::File::create(&tmp)?;
            let mut writer = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            writer.start_file("verdant-instance.json", options)?;
            writer.write_all(serde_json::to_string_pretty(&manifest)?.as_bytes())?;
            let mut stack = vec![dir.clone()];
            while let Some(current) = stack.pop() {
                for entry in std::fs::read_dir(&current)? {
                    let entry = entry?;
                    let path = entry.path();
                    let ty = entry.file_type()?;
                    if ty.is_symlink() {
                        return Err(Error::UnsafePath(format!(
                            "refusing to export symlink {}",
                            path.display()
                        )));
                    }
                    if ty.is_dir() {
                        stack.push(path);
                    } else if ty.is_file() {
                        let rel = path
                            .strip_prefix(&dir)
                            .map_err(|_| Error::other("instance path escaped its root"))?;
                        let name = format!("files/{}", rel.to_string_lossy().replace('\\', "/"));
                        writer.start_file(name, options)?;
                        let mut f = std::fs::File::open(&path)?;
                        std::io::copy(&mut f, &mut writer)?;
                    }
                }
            }
            writer.finish()?;
            if dest.exists() {
                let _ = std::fs::remove_file(&dest);
            }
            std::fs::rename(&tmp, &dest)?;
            Ok(())
        })
        .await??;
        Ok(())
    }

    /// Imports an archive produced by `export_instance` under a new instance id.
    pub async fn import_instance(&self, zip_path: &Path) -> Result<InstanceRecord> {
        let zip_path = zip_path.to_path_buf();
        let temp_root = self.paths.temp_dir.clone();
        std::fs::create_dir_all(&temp_root)?;
        let (manifest, extracted, td) = tokio::task::spawn_blocking(
            move || -> Result<(serde_json::Value, std::path::PathBuf, tempfile::TempDir)> {
                let td = tempfile::Builder::new()
                    .prefix("import-")
                    .tempdir_in(&temp_root)?;
                extract_zip_safe(&zip_path, td.path(), &ArchiveLimits::default())?;
                let manifest_path = td.path().join("verdant-instance.json");
                let bytes = std::fs::read(&manifest_path)
                    .map_err(|_| Error::invalid("archive has no verdant-instance.json"))?;
                let manifest: serde_json::Value = serde_json::from_slice(&bytes)?;
                if manifest.get("kind").and_then(|v| v.as_str()) != Some("verdant-instance") {
                    return Err(Error::invalid("not a Verdant instance export"));
                }
                let extracted = td.path().to_path_buf();
                Ok((manifest, extracted, td))
            },
        )
        .await??;
        let mut rec: InstanceRecord = serde_json::from_value(
            manifest
                .get("instance")
                .cloned()
                .ok_or_else(|| Error::invalid("export has no instance record"))?,
        )?;
        rec.id = uuid::Uuid::new_v4().to_string();
        rec.last_played_at = None;
        rec.total_play_ms = 0;
        let files_dir = extracted.join("files");
        if !files_dir.is_dir() {
            return Err(Error::invalid("export contains no files/ directory"));
        }
        let game_dir_exists = files_dir.join(".minecraft").is_dir();
        let dst_dir = self.paths.instance_dir(&rec.id);
        fsutil::replace_path(&files_dir, &dst_dir)?;
        if !game_dir_exists {
            std::fs::create_dir_all(self.paths.game_dir(&rec.id))?;
        }
        if let Err(err) = self.store.insert_instance(&rec).await {
            let _ = std::fs::remove_dir_all(&dst_dir);
            return Err(err);
        }
        if let Some(items) = manifest.get("content").and_then(|v| v.as_array()) {
            for item in items {
                let Ok(mut content) = serde_json::from_value::<ContentRecord>(item.clone()) else {
                    continue;
                };
                content.id = uuid::Uuid::new_v4().to_string();
                content.instance_id = rec.id.clone();
                // Exports keep the enabled/disabled state via the file name;
                // restore the canonical name for rows that were disabled.
                let enabled = content.enabled;
                content.enabled = true;
                if !enabled {
                    if let Ok(rel) = super::helpers::content_relative_path(&content) {
                        let canonical = self
                            .paths
                            .game_dir(&rec.id)
                            .join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
                        let disabled = super::helpers::disabled_path(&canonical);
                        if !canonical.exists() && disabled.is_file() {
                            let _ = std::fs::rename(&disabled, &canonical);
                        }
                    }
                }
                let _ = self.store.upsert_content(&content).await;
            }
        }
        let _ = td.close();
        Ok(rec)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::ServiceConfig;
    use verdant_core::config::Paths;
    use verdant_core::model::{now_millis, ContentKind, ContentRecord, Provider};

    async fn service_in(dir: &std::path::Path) -> LauncherService {
        LauncherService::new(Paths::from_root(dir), ServiceConfig::default()).unwrap()
    }

    #[tokio::test]
    async fn clone_preserves_files_but_resets_playtime_and_metadata() {
        let dir = tempfile::tempdir().unwrap();
        let service = service_in(dir.path()).await;
        let rec = service
            .create_instance(
                "Original",
                "1.21.1",
                verdant_core::model::Loader::Fabric,
                Some("0.16.10"),
                None,
            )
            .await
            .unwrap();
        let game = service.paths.game_dir(&rec.id);
        std::fs::create_dir_all(game.join("mods")).unwrap();
        std::fs::write(game.join("mods/manual.jar"), b"jar-bytes").unwrap();
        service.store.touch_playtime(&rec.id, 5_000).await.unwrap();
        service
            .store
            .upsert_content(&ContentRecord {
                id: "c1".into(),
                instance_id: rec.id.clone(),
                provider: Provider::Modrinth,
                project_id: "p".into(),
                version_id: "v".into(),
                name: "Manual".into(),
                filename: "manual.jar".into(),
                kind: ContentKind::Mod,
                enabled: true,
                installed_at: now_millis(),
                meta: serde_json::json!({}),
            })
            .await
            .unwrap();

        let clone = service.clone_instance(&rec.id).await.unwrap();
        assert_ne!(clone.id, rec.id);
        assert_eq!(clone.name, "Original (copy)");
        assert_eq!(clone.total_play_ms, 0);
        assert_eq!(clone.last_played_at, None);
        let cloned_game = service.paths.game_dir(&clone.id);
        assert_eq!(
            std::fs::read(cloned_game.join("mods/manual.jar")).unwrap(),
            b"jar-bytes"
        );
        let cloned_content = service.store.list_content(&clone.id).await.unwrap();
        assert_eq!(cloned_content.len(), 1);
        assert_ne!(cloned_content[0].id, "c1");
        assert_eq!(cloned_content[0].instance_id, clone.id);

        // Deleting the source must not affect the clone.
        service.delete_instance(&rec.id).await.unwrap();
        assert!(!service.paths.instance_dir(&rec.id).exists());
        assert!(cloned_game.join("mods/manual.jar").is_file());
    }

    #[tokio::test]
    async fn export_and_import_roundtrip_restores_files_and_content() {
        let dir = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let service = service_in(dir.path()).await;
        let rec = service
            .create_instance(
                "Export me",
                "1.21.1",
                verdant_core::model::Loader::Vanilla,
                None,
                Some(3072),
            )
            .await
            .unwrap();
        let game = service.paths.game_dir(&rec.id);
        std::fs::create_dir_all(game.join("config")).unwrap();
        std::fs::write(game.join("config/options.txt"), b"renderDistance:8").unwrap();
        std::fs::write(game.join("mods_present.txt"), b"hello").unwrap();
        service.store.touch_playtime(&rec.id, 9_000).await.unwrap();

        let zip = out.path().join("instance-export.zip");
        service.export_instance(&rec.id, &zip).await.unwrap();
        assert!(zip.is_file());
        assert!(zip.metadata().unwrap().len() > 200);

        let imported = service.import_instance(&zip).await.unwrap();
        assert_ne!(imported.id, rec.id);
        assert_eq!(imported.name, "Export me");
        assert_eq!(imported.max_memory_mb, 3072);
        assert_eq!(imported.total_play_ms, 0);
        let imported_game = service.paths.game_dir(&imported.id);
        assert_eq!(
            std::fs::read(imported_game.join("config/options.txt")).unwrap(),
            b"renderDistance:8"
        );
        assert_eq!(
            std::fs::read(imported_game.join("mods_present.txt")).unwrap(),
            b"hello"
        );

        // Exporting an ordinary zip (not a Verdant export) is rejected cleanly.
        let bogus = out.path().join("bogus.zip");
        {
            let mut writer = zip::ZipWriter::new(std::fs::File::create(&bogus).unwrap());
            writer
                .start_file("readme.txt", zip::write::SimpleFileOptions::default())
                .unwrap();
            std::io::Write::write_all(&mut writer, b"not an export").unwrap();
            writer.finish().unwrap();
        }
        assert!(service.import_instance(&bogus).await.is_err());
    }
}
