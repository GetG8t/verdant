use std::path::Path;

use tokio_util::sync::CancellationToken;
use verdant_core::cas::DownloadSpec;
use verdant_core::{Error, Result};
use verdant_providers::curseforge::ManualDownload as CfManualDownload;

use super::helpers::{InstallOutcome, ManualDownload};
use super::LauncherService;
use crate::packs::{read_pack_descriptor, PackDescriptor};

impl LauncherService {
    pub async fn install_modrinth_modpack(
        &self,
        project_id: &str,
        version_id: Option<&str>,
        cancel: &CancellationToken,
    ) -> Result<InstallOutcome> {
        let version = if let Some(id) = version_id {
            let version = self.modrinth.version(id).await?;
            if version.project_id != project_id {
                return Err(Error::invalid(
                    "version belongs to another Modrinth project",
                ));
            }
            version
        } else {
            self.modrinth
                .versions(project_id, None, None)
                .await?
                .into_iter()
                .filter(|v| {
                    v.files
                        .iter()
                        .any(|f| f.filename.to_ascii_lowercase().ends_with(".mrpack"))
                })
                .max_by_key(|v| (v.version_type == "release", v.date_published.clone()))
                .ok_or_else(|| Error::NotFound("no downloadable Modrinth pack versions".into()))?
        };
        let file = version
            .files
            .iter()
            .filter(|f| f.filename.to_ascii_lowercase().ends_with(".mrpack"))
            .max_by_key(|f| f.primary)
            .ok_or_else(|| Error::NotFound("selected version has no .mrpack file".into()))?;
        let icon = self
            .modrinth
            .project(project_id)
            .await
            .ok()
            .and_then(|project| project.icon_url);
        let staging = self.staging_dir("catalog-mrpack")?;
        let spec = DownloadSpec {
            url: file.url.clone(),
            dest: staging.path().join("pack.mrpack"),
            sha1: file.hashes.sha1.clone(),
            sha512: file.hashes.sha512.clone(),
            size: Some(file.size).filter(|size| *size > 0),
        };
        self.downloader.download(&spec, cancel, |_, _| {}).await?;
        let mut outcome = self
            .install_catalog_archive(&spec.dest, true, cancel)
            .await?;
        self.apply_pack_icon(&mut outcome, icon).await;
        Ok(outcome)
    }

    pub async fn install_curseforge_modpack(
        &self,
        mod_id: u64,
        file_id: Option<u64>,
        cancel: &CancellationToken,
    ) -> Result<InstallOutcome> {
        let cf = self.curseforge();
        let icon = cf
            .project(mod_id)
            .await
            .ok()
            .and_then(|project| project.logo)
            .and_then(|logo| logo.thumbnail_url.or(logo.url));
        let file = if let Some(id) = file_id {
            cf.file(mod_id, id).await?
        } else {
            cf.mod_files(mod_id, None, None)
                .await?
                .into_iter()
                .filter(|f| {
                    f.is_available != Some(false)
                        && f.file_name.to_ascii_lowercase().ends_with(".zip")
                })
                .max_by_key(|f| (f.release_type == Some(1), f.id))
                .ok_or_else(|| Error::NotFound("no CurseForge pack archives".into()))?
        };
        if file.mod_id != mod_id || !file.file_name.to_ascii_lowercase().ends_with(".zip") {
            return Err(Error::invalid(
                "selected file is not a ZIP from this CurseForge project",
            ));
        }
        let url = match cf.resolve_download(&file).await? {
            Ok(url) => url,
            Err(reason) => {
                let manual = match reason {
                    CfManualDownload::AuthorDisallowed { web_url, .. } => ManualDownload::AuthorDisallowed {
                        project_id: mod_id, file_id: file.id, filename: file.file_name,
                        web_url: if web_url.starts_with("https://www.curseforge.com/minecraft/mc-mods/") {
                            cf.project(mod_id).await.map(|project| format!("https://www.curseforge.com/minecraft/modpacks/{}/files/{}", project.slug, file.id)).unwrap_or(web_url)
                        } else {
                            web_url
                        },
                        message: "Download the pack archive in your browser, then use ‘Install pack’ in a compatible instance.".into(),
                    },
                    CfManualDownload::External { url } => ManualDownload::External {
                        project_id: mod_id, file_id: file.id, filename: file.file_name, url,
                    },
                };
                return Ok(InstallOutcome {
                    manual: vec![manual],
                    ..InstallOutcome::default()
                });
            }
        };
        let staging = self.staging_dir("catalog-cfpack")?;
        let spec = DownloadSpec {
            url,
            dest: staging.path().join("pack.zip"),
            sha1: file.hashes.get("1").cloned(),
            sha512: None,
            size: file.file_length,
        };
        self.downloader.download(&spec, cancel, |_, _| {}).await?;
        let mut outcome = self
            .install_catalog_archive(&spec.dest, false, cancel)
            .await?;
        self.apply_pack_icon(&mut outcome, icon).await;
        Ok(outcome)
    }

    async fn apply_pack_icon(&self, outcome: &mut InstallOutcome, icon: Option<String>) {
        let Some(icon) = icon else { return };
        let Some(instance) = outcome.instance.as_mut() else {
            return;
        };
        instance.icon = Some(icon);
        if let Ok(saved) = self.update_instance(instance.clone()).await {
            outcome.instance = Some(saved);
        }
    }

    /// Installs a local `.mrpack` or CurseForge pack archive as a new instance
    /// using the metadata embedded in the archive.
    pub async fn install_local_pack_archive(
        &self,
        archive: &Path,
        cancel: &CancellationToken,
    ) -> Result<InstallOutcome> {
        let pack = read_pack_descriptor(archive)?;
        let modrinth = matches!(pack, PackDescriptor::Modrinth { .. });
        self.install_catalog_archive(archive, modrinth, cancel)
            .await
    }

    async fn install_catalog_archive(
        &self,
        archive: &Path,
        modrinth: bool,
        cancel: &CancellationToken,
    ) -> Result<InstallOutcome> {
        let pack = read_pack_descriptor(archive)?;
        if matches!(pack, PackDescriptor::Modrinth { .. }) != modrinth {
            return Err(Error::invalid(
                "downloaded archive has the wrong modpack format",
            ));
        }
        let mc = pack.minecraft_version();
        let loader = pack.loader();
        let version = match pack.loader_version() {
            Some(version) => Some(version.to_owned()),
            None if loader.is_modded() => Some(
                self.list_loader_versions(loader, mc)
                    .await?
                    .into_iter()
                    .next()
                    .ok_or_else(|| {
                        Error::NotFound(format!("no {loader} loader for Minecraft {mc}"))
                    })?,
            ),
            None => None,
        };
        let instance = {
            let _guard = self.catalog_pack_lock.lock().await;
            if cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            let instances = self.store.list_instances().await?;
            let base = if pack.name().trim().is_empty() {
                "Modpack"
            } else {
                pack.name().trim()
            };
            // Pack imports replace managed content. Never choose an existing instance by name.
            let name = (1..)
                .map(|n| {
                    let suffix = if n == 1 {
                        String::new()
                    } else {
                        format!(" ({n})")
                    };
                    let prefix: String = base.chars().take(60 - suffix.len()).collect();
                    format!("{}{suffix}", prefix.trim_end())
                })
                .find(|name| instances.iter().all(|i| !i.name.eq_ignore_ascii_case(name)))
                .expect("there are infinitely many instance name suffixes");
            self.create_instance(&name, mc, loader, version.as_deref(), None)
                .await?
        };
        match self.install_pack_zip(&instance.id, archive, cancel).await {
            Ok(mut outcome) => {
                outcome.instance = Some(instance);
                Ok(outcome)
            }
            Err(err) => {
                self.delete_instance(&instance.id)
                    .await
                    .map_err(|cleanup| {
                        Error::other(format!(
                            "{err}; could not remove incomplete instance {}: {cleanup}",
                            instance.name
                        ))
                    })?;
                Err(err)
            }
        }
    }
}
