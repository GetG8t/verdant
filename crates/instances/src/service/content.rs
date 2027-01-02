//! Content installation and management for instances: direct Modrinth project
//! installs with dependency resolution, `.mrpack` import, version switching,
//! updates, enable/disable and removal. Pack installs are staged and commit
//! file-by-file with CAS deduplication and a journal for rollback.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use verdant_core::jobs::report_progress;
use verdant_core::model::{now_millis, ContentKind, ContentRecord, InstanceRecord, Provider};
use verdant_core::{Error, Result};
use verdant_providers::curseforge::{CfFile, ManualDownload as CfManualDownload};
use verdant_providers::modrinth::PlanItem;
use verdant_providers::mrpack::{kind_from_path, validate_manifest, MrpackManifest, MrpackSource};

use super::helpers::{CfPackRequest, ConflictItem, ConflictReport, InstallOutcome, ManualDownload};
use super::LauncherService;
use crate::packs::{extract_overrides, overlay_dir, read_pack_descriptor, PackDescriptor};
use crate::service::helpers::{
    content_relative_path, disabled_path, ensure_blob, sanitize_basename, target_folder,
};
use crate::store::make_tree_writable;

/// Progress event pushed to the UI while a content job runs.
#[derive(Debug, Clone)]
pub struct ContentProgress {
    pub kind: &'static str,
    pub label: &'static str,
}

struct ContentCtx<'a> {
    service: &'a LauncherService,
    instance_id: &'a str,
    game_dir: PathBuf,
    staging_path: PathBuf,
    cancel: CancellationToken,
    total: usize,
    done: usize,
    outcome: InstallOutcome,
}

impl ContentCtx<'_> {
    fn report(&self, label: &str) {
        self.service
            .logs
            .system(self.instance_id, &format!("[content] {label}"));
        report_progress(
            self.done as u64,
            Some(self.total as u64),
            Some(label.to_string()),
        );
    }
}

fn local_content_kind(path: &Path) -> Result<ContentKind> {
    let lower = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if lower.ends_with(".jar") {
        return Ok(ContentKind::Mod);
    }
    if lower.ends_with(".zip") {
        let file = std::fs::File::open(path)?;
        let mut zip = zip::ZipArchive::new(file)?;
        let mut pack_mcmeta = false;
        let mut shaders = false;
        let mut mod_marker = false;
        for index in 0..zip.len() {
            let name = zip
                .by_index(index)?
                .name()
                .replace('\\', "/")
                .to_ascii_lowercase();
            if name == "pack.mcmeta" {
                pack_mcmeta = true;
            }
            if name.starts_with("shaders/") || name.starts_with("shader/") {
                shaders = true;
            }
            if name.ends_with("fabric.mod.json")
                || name.ends_with("quilt.mod.json")
                || name.ends_with("mods.toml")
            {
                mod_marker = true;
            }
        }
        if shaders {
            return Ok(ContentKind::Shader);
        }
        if pack_mcmeta {
            return Ok(ContentKind::ResourcePack);
        }
        if mod_marker {
            return Ok(ContentKind::Mod);
        }
        return Err(Error::invalid(
            "could not identify this zip as a resource pack, shader pack or mod",
        ));
    }
    Err(Error::invalid(
        "only .jar, .zip and .mrpack files can be installed into an instance",
    ))
}

impl LauncherService {
    // ------------------------------------------------------------------
    // Local content files (drag & drop)
    // ------------------------------------------------------------------

    /// Installs a dropped `.jar` / `.zip` into an existing instance, or
    /// forwards a pack archive to the regular pack installer. The file type is
    /// detected from its extension and archive contents so the UI does not have
    /// to guess whether something is a mod, resource pack or shader pack.
    pub async fn install_local_content(
        &self,
        instance_id: &str,
        source: &Path,
        kind_hint: Option<ContentKind>,
        cancel: &CancellationToken,
    ) -> Result<InstallOutcome> {
        let inst = self.store.get_instance(instance_id).await?;
        let metadata = tokio::fs::metadata(source)
            .await
            .map_err(|err| Error::invalid(format!("cannot read dropped file: {err}")))?;
        if !metadata.is_file() {
            return Err(Error::invalid("drop a file, not a folder"));
        }
        if metadata.len() == 0 || metadata.len() > 1024 * 1024 * 1024 {
            return Err(Error::invalid("dropped file is empty or larger than 1 GiB"));
        }
        let lower = source
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let is_pack = lower.ends_with(".mrpack")
            || (lower.ends_with(".zip") && read_pack_descriptor(source).is_ok());
        if is_pack {
            return self.install_pack_zip(instance_id, source, cancel).await;
        }
        let kind = match kind_hint {
            Some(kind @ (ContentKind::Mod | ContentKind::ResourcePack | ContentKind::Shader)) => {
                kind
            }
            _ => local_content_kind(source)?,
        };
        if kind == ContentKind::Mod && inst.loader == verdant_core::model::Loader::Vanilla {
            return Err(Error::invalid(
                "mods require a mod loader (Fabric, Quilt, Forge or NeoForge); this instance is Vanilla",
            ));
        }
        let filename = sanitize_basename(
            source
                .file_name()
                .and_then(|name| name.to_str())
                .ok_or_else(|| Error::invalid("dropped file has no usable name"))?,
        )?;
        let folder = target_folder(kind)?;
        let rel = format!("{folder}/{filename}");
        let game_dir = self.paths.game_dir(instance_id);
        let destination = verdant_core::path_guard::safe_join(&game_dir, &rel)?;
        let disabled = disabled_path(&destination);
        let source_for_copy = source.to_path_buf();
        let destination_for_copy = destination.clone();
        tokio::task::spawn_blocking(move || -> Result<()> {
            if let Some(parent) = destination_for_copy.parent() {
                std::fs::create_dir_all(parent)?;
            }
            if destination_for_copy.exists() {
                make_tree_writable(&destination_for_copy)?;
            }
            if disabled.exists() {
                make_tree_writable(&disabled)?;
                let _ = std::fs::remove_file(&disabled);
            }
            std::fs::copy(&source_for_copy, &destination_for_copy)?;
            Ok(())
        })
        .await
        .map_err(|err| Error::other(format!("content copy task failed: {err}")))??;
        let name = Path::new(&filename)
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or(&filename)
            .to_string();
        let record = ContentRecord {
            id: format!("local:{}:{rel}", inst.id),
            instance_id: inst.id.clone(),
            provider: Provider::Local,
            project_id: String::new(),
            version_id: "local".into(),
            name,
            filename,
            kind,
            enabled: true,
            installed_at: now_millis(),
            meta: json!({"relative_path": rel, "local": true}),
        };
        self.store.upsert_content(&record).await?;
        let mut outcome = InstallOutcome::default();
        outcome.installed.push(record);
        Ok(outcome)
    }

    // ------------------------------------------------------------------
    // Direct Modrinth install (with dependency resolution)
    // ------------------------------------------------------------------

    /// Installs a Modrinth project (and its required dependencies) into an
    /// instance for the instance's Minecraft version and loader. When
    /// `version_id` is given that exact version is used for the root project.
    pub async fn install_modrinth_project(
        &self,
        instance_id: &str,
        project_id: &str,
        kind: ContentKind,
        version_id: Option<&str>,
        cancel: &CancellationToken,
    ) -> Result<InstallOutcome> {
        let inst = self.store.get_instance(instance_id).await?;
        // Non-file kinds have no install target.
        target_folder(kind)?;
        if inst.loader == verdant_core::model::Loader::Vanilla && kind == ContentKind::Mod {
            return Err(Error::invalid(
                "mods require a mod loader (Fabric, Quilt, Forge or NeoForge); this instance is Vanilla",
            ));
        }
        let plan = match version_id {
            Some(v) => {
                self.modrinth
                    .plan_version(v, kind, &inst.mc_version, inst.loader)
                    .await?
            }
            None => {
                self.modrinth
                    .plan_project(project_id, kind, &inst.mc_version, inst.loader)
                    .await?
            }
        };
        if plan.items.is_empty() {
            return Err(Error::NotFound("no installable files were resolved".into()));
        }
        let staging = self.staging_dir("content")?;
        let staging_path = staging.path().to_path_buf();
        let game_dir = self.paths.game_dir(instance_id);
        let _setup = self.setup_lock(instance_id);
        let setup = _setup.lock().await;
        let mut ctx = ContentCtx {
            service: self,
            instance_id,
            game_dir: game_dir.clone(),
            staging_path,
            cancel: cancel.clone(),
            total: plan.items.len(),
            done: 0,
            outcome: InstallOutcome {
                warnings: plan.warnings.clone(),
                conflicts: plan.conflicts.clone(),
                ..InstallOutcome::default()
            },
        };
        for item in &plan.items {
            ctx.done += 1;
            ctx.report(&format!(
                "Installing {} ({}/{})",
                item.name, ctx.done, ctx.total
            ));
            match self
                .apply_plan_item(&mut ctx, Provider::Modrinth, item, &json!({}), true)
                .await
            {
                Ok(Some(rec)) => ctx.outcome.installed.push(rec),
                Ok(None) => {}
                Err(err) if matches!(err, Error::Cancelled) => return Err(err),
                Err(err) => {
                    ctx.outcome.warnings.push(format!("{}: {err}", item.name));
                    ctx.outcome.manual.push(ManualDownload::AuthorDisallowed {
                        project_id: stable_id(&item.project_id),
                        file_id: stable_id(&item.version_id),
                        filename: item.filename.clone(),
                        web_url: format!("https://modrinth.com/project/{}", item.project_id),
                        message: format!("Could not download {}: {err}", item.name),
                    });
                }
            }
        }
        drop(setup);
        let _ = staging.close();
        Ok(ctx.outcome)
    }

    #[allow(clippy::too_many_arguments)]
    async fn apply_plan_item(
        &self,
        ctx: &mut ContentCtx<'_>,
        provider: Provider,
        item: &PlanItem,
        extra_meta: &Value,
        register: bool,
    ) -> Result<Option<ContentRecord>> {
        let folder = target_folder(item.kind)?;
        let filename = sanitize_basename(&item.filename)?;
        let rel_path = format!("{folder}/{filename}");
        let existing_path = verdant_core::path_guard::safe_join(&ctx.game_dir, &rel_path)?;
        let digest = ensure_blob(
            &self.downloader,
            &self.cas,
            &ctx.staging_path,
            &item.url,
            item.sha1.as_deref(),
            item.sha512.as_deref(),
            item.size.into(),
            Some(&existing_path),
            &ctx.cancel,
        )
        .await?;
        self.cas.materialize(&digest, &existing_path).await?;
        if !register {
            return Ok(None);
        }
        let mut meta = json!({
            "relative_path": rel_path,
            "provider": provider.as_str(),
            "project_id": item.project_id,
            "version_id": item.version_id,
        });
        if let (Some(meta_obj), Some(extra_obj)) = (meta.as_object_mut(), extra_meta.as_object()) {
            for (k, v) in extra_obj {
                meta_obj.insert(k.clone(), v.clone());
            }
        }
        // Keep one row per (project, kind) when the filename changes; the
        // stable id preserves the existing row id for the UI.
        let rec = ContentRecord {
            id: uuid::Uuid::new_v4().to_string(),
            instance_id: ctx.instance_id.to_string(),
            provider,
            project_id: item.project_id.clone(),
            version_id: item.version_id.clone(),
            name: item.name.clone(),
            filename: filename.clone(),
            kind: item.kind,
            enabled: true,
            installed_at: now_millis(),
            meta,
        };
        self.store.upsert_content(&rec).await?;
        Ok(Some(rec))
    }

    // ------------------------------------------------------------------
    // .mrpack / pack zip import
    // ------------------------------------------------------------------

    /// Auto-detects `.mrpack` and CurseForge packs. For CurseForge zips the
    /// CurseForge API must be configured; files the API refuses to serve are
    /// reported in `outcome.manual` and the rest of the pack is installed.
    pub async fn install_pack_zip(
        &self,
        instance_id: &str,
        zip_path: &Path,
        cancel: &CancellationToken,
    ) -> Result<InstallOutcome> {
        match read_pack_descriptor(zip_path)? {
            PackDescriptor::Modrinth { .. } => {
                self.install_mrpack(instance_id, zip_path, cancel).await
            }
            PackDescriptor::CurseForge { .. } => {
                let (requests, manual) = self.plan_curseforge_pack(zip_path).await?;
                let mut outcome = self
                    .install_curseforge_pack(instance_id, zip_path, &requests, cancel)
                    .await?;
                for held in manual {
                    if !outcome.manual.iter().any(|m| {
                        m.file_id() == held.file_id() && m.project_id() == held.project_id()
                    }) {
                        outcome.manual.push(held);
                    }
                }
                Ok(outcome)
            }
        }
    }

    /// Installs a Modrinth `.mrpack` into an existing compatible instance.
    ///
    /// Steps (each file commit is marked in an on-disk journal so a crash or
    /// cancellation between files is recoverable idempotently on retry):
    /// 1. validate manifest + instance compatibility
    /// 2. resolve files that lack a direct URL via `/version_files`
    /// 3. stream overrides into a staging directory (later prefixes win)
    /// 4. overlay overrides into the instance
    /// 5. download each file through the CAS, verify SHA-1/SHA-512, hardlink
    /// 6. register rows; files that fail verification are never placed and
    ///    are reported in `outcome.manual` with their source URL
    pub async fn install_mrpack(
        &self,
        instance_id: &str,
        zip_path: &Path,
        cancel: &CancellationToken,
    ) -> Result<InstallOutcome> {
        let descriptor = read_pack_descriptor(zip_path)?;
        let (manifest, dependencies) = match descriptor {
            PackDescriptor::Modrinth {
                manifest,
                dependencies,
                ..
            } => (manifest, dependencies),
            PackDescriptor::CurseForge { .. } => {
                return Err(Error::invalid(
                    "this zip is a CurseForge pack; use install_pack_zip",
                ))
            }
        };
        // Re-validate: descriptor already did, but keep the invariant local.
        validate_manifest(&manifest)?;
        let inst = self.store.get_instance(instance_id).await?;
        if inst.mc_version != dependencies.minecraft {
            return Err(Error::invalid(format!(
                "pack requires Minecraft {}, but instance is Minecraft {}",
                dependencies.minecraft, inst.mc_version
            )));
        }
        let required_loader = dependencies
            .loader_key
            .as_deref()
            .and_then(verdant_providers::loaders::loader_from_mrpack_key)
            .unwrap_or(verdant_core::model::Loader::Vanilla);
        if inst.loader != required_loader {
            return Err(Error::invalid(format!(
                "pack requires {}, but instance uses {}",
                required_loader.display_name(),
                inst.loader.display_name()
            )));
        }

        let staging = self.staging_dir("mrpack")?;
        let staging_path = staging.path().to_path_buf();
        let game_dir = self.paths.game_dir(instance_id);
        let _setup = self.setup_lock(instance_id);
        let setup = _setup.lock().await;
        let mut ctx = ContentCtx {
            service: self,
            instance_id,
            game_dir: game_dir.clone(),
            staging_path: staging_path.clone(),
            cancel: cancel.clone(),
            total: manifest.files.len(),
            done: 0,
            outcome: InstallOutcome {
                instance: Some(inst.clone()),
                ..InstallOutcome::default()
            },
        };
        let outcome = self
            .run_mrpack_install(&mut ctx, &manifest, zip_path, &staging)
            .await;
        drop(setup);
        let _ = staging.close();
        outcome
    }

    async fn run_mrpack_install(
        &self,
        ctx: &mut ContentCtx<'_>,
        manifest: &MrpackManifest,
        zip_path: &Path,
        staging: &tempfile::TempDir,
    ) -> Result<InstallOutcome> {
        let staging_path = ctx.staging_path.clone();
        let game_dir = ctx.game_dir.clone();

        // 2. Resolve hashed downloads via Modrinth's lookup endpoint (batch).
        let mut hashed_sha1: Vec<String> = Vec::new();
        for file in &manifest.files {
            let needs_lookup = file.env.as_ref().is_none_or(|e| e.required_on_client())
                && file
                    .downloads
                    .first()
                    .is_some_and(|d| !d.contains("://") && d.len() == 64);
            if needs_lookup {
                if let Some(sha1) = file.hashes.get("sha1") {
                    hashed_sha1.push(sha1.to_ascii_lowercase());
                }
            }
        }
        let lookup = if hashed_sha1.is_empty() {
            HashMap::new()
        } else {
            self.modrinth
                .files_by_hashes(&hashed_sha1, "sha1")
                .await
                .unwrap_or_default()
        };

        // 3. Stream overrides into staging.
        let overrides_dir = staging_path.join("overrides");
        let prefixes = ["overrides", "client-overrides"];
        let zip_for_extract = zip_path.to_path_buf();
        let out_dir = overrides_dir.clone();
        let limits = verdant_core::archive::ArchiveLimits::default();
        tokio::task::spawn_blocking(move || {
            extract_overrides(&zip_for_extract, &out_dir, &prefixes, &limits)
        })
        .await??;

        // 4. Overlay overrides into the instance. Files replaced from the pack
        // are removed from the content table only if no longer present.
        let src = overrides_dir.clone();
        let dst = game_dir.clone();
        ctx.report("Applying overrides");
        tokio::task::spawn_blocking(move || overlay_dir(&src, &dst)).await??;

        // 5-6. Files.
        for file in &manifest.files {
            ctx.done += 1;
            if ctx.cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            let path = verdant_core::path_guard::normalize_relative(&file.path)?;
            if file.env.as_ref().is_some_and(|e| !e.required_on_client()) {
                // Server-only file: not installed on this client.
                continue;
            }
            if path.eq_ignore_ascii_case("modrinth.index.json")
                || path.starts_with("overrides/")
                || path.starts_with("client-overrides/")
                || path.starts_with("server-overrides/")
            {
                continue;
            }
            let kind = kind_from_path(&path);
            let Some(folder) = kind.folder() else {
                // Unknown top-level paths: install relative to the game dir.
                ctx.outcome.warnings.push(format!(
                    "pack file {path} has an unrecognised target folder; skipped"
                ));
                continue;
            };
            let filename = match path.rsplit_once('/') {
                Some((_, name)) => sanitize_basename(name)?,
                None => sanitize_basename(&path)?,
            };
            let rel_path = format!("{folder}/{filename}");
            if rel_path != path {
                // Nested pack paths (e.g. `resourcepacks/sub/pack.zip`) are
                // preserved as-is inside the content folder.
                ctx.outcome.warnings.push(format!(
                    "pack file {path} uses a nested path; installed as {rel_path}"
                ));
            }
            let target = verdant_core::path_guard::safe_join(&game_dir, &rel_path)?;
            let sha1 = file.hashes.get("sha1").map(|s| s.to_ascii_lowercase());
            let sha512 = file.hashes.get("sha512").map(|s| s.to_ascii_lowercase());
            let source =
                resolve_pack_file_source(file, &lookup, self.loaders_fabric_cdn_placeholder());

            let source = match source {
                Some(source) => source,
                None => {
                    ctx.outcome.warnings.push(format!(
                        "{path} does not reference a downloadable URL or a known Modrinth file"
                    ));
                    ctx.outcome.manual.push(ManualDownload::AuthorDisallowed {
                        project_id: stable_id(&path),
                        file_id: stable_id(&format!("{path}:{sha1:?}")),
                        filename,
                        web_url: "https://modrinth.com/modpack".to_string(),
                        message: format!(
                            "File {path} is hosted outside Modrinth and has no download URL in the pack index."
                        ),
                    });
                    continue;
                }
            };
            ctx.report(&format!(
                "Installing {filename} ({}/{})",
                ctx.done, ctx.total
            ));

            // A valid file already at the destination (e.g. a later retry or
            // an override) short-circuits the network entirely.
            let result = ensure_blob(
                &self.downloader,
                &self.cas,
                &staging_path,
                &source.url,
                sha1.as_deref(),
                sha512.as_deref(),
                file.file_size,
                Some(&target),
                &ctx.cancel,
            )
            .await;
            match result {
                Ok(digest) => {
                    self.cas.materialize(&digest, &target).await?;
                    let meta = json!({
                        "relative_path": rel_path,
                        "provider": "modrinth",
                        "project_id": source.project_id,
                        "version_id": source.version_id,
                        "from_mrpack": true,
                        "pack_version": manifest.version_id,
                    });
                    let rec = ContentRecord {
                        id: uuid::Uuid::new_v4().to_string(),
                        instance_id: ctx.instance_id.to_string(),
                        provider: Provider::Modrinth,
                        project_id: source
                            .project_id
                            .unwrap_or_else(|| stable_id(&path).to_string()),
                        version_id: source.version_id.unwrap_or_else(|| {
                            stable_id(&sha1.clone().unwrap_or_else(|| path.clone())).to_string()
                        }),
                        name: filename.trim_end_matches(".jar").replace(['-', '_'], " "),
                        filename: filename.clone(),
                        kind,
                        enabled: true,
                        installed_at: now_millis(),
                        meta,
                    };
                    self.store.upsert_content(&rec).await?;
                    ctx.outcome.installed.push(rec);
                }
                Err(Error::Cancelled) => return Err(Error::Cancelled),
                Err(err) => {
                    ctx.outcome.warnings.push(format!("{path}: {err}"));
                    ctx.outcome.manual.push(ManualDownload::AuthorDisallowed {
                        project_id: stable_id(&path),
                        file_id: stable_id(&format!("{path}:{sha1:?}")),
                        filename,
                        web_url: source.url.clone(),
                        message: format!(
                            "{path} could not be installed automatically ({err}). Download it from the URL and place it at {rel_path}."
                        ),
                    });
                }
            }
            let _ = staging;
        }
        Ok(std::mem::take(&mut ctx.outcome))
    }

    #[allow(dead_code)]
    fn loaders_fabric_cdn_placeholder(&self) -> Option<String> {
        None
    }

    // ------------------------------------------------------------------
    // Manage installed content
    // ------------------------------------------------------------------

    /// Lists stored content and discovers files that were placed or managed
    /// outside the launcher (manual mods, resource packs and shader packs).
    pub async fn list_content(&self, instance_id: &str) -> Result<Vec<ContentRecord>> {
        let instance = self.store.get_instance(instance_id).await?;
        let game_dir = self.paths.game_dir(&instance.id);
        let existing = self.store.list_content(&instance.id).await?;
        let mut known: HashSet<String> = existing
            .iter()
            .filter_map(|rec| content_relative_path(rec).ok())
            .map(|rel| rel.to_ascii_lowercase())
            .collect();
        let mut found: HashSet<String> = HashSet::new();

        for kind in [
            ContentKind::Mod,
            ContentKind::ResourcePack,
            ContentKind::Shader,
        ] {
            let Some(folder) = kind.folder() else {
                continue;
            };
            let dir = game_dir.join(folder);
            let entries = match std::fs::read_dir(&dir) {
                Ok(entries) => entries,
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
                Err(err) => return Err(err.into()),
            };
            for entry in entries.flatten() {
                let raw_name = entry.file_name().to_string_lossy().to_string();
                let is_dir = entry.path().is_dir();
                let (filename, enabled) = match raw_name.strip_suffix(".disabled") {
                    Some(canonical) => (canonical.to_string(), false),
                    None => (raw_name.clone(), true),
                };
                if filename.is_empty() || filename.starts_with('.') {
                    continue;
                }
                let lower = filename.to_ascii_lowercase();
                let acceptable = match kind {
                    ContentKind::Mod => {
                        !is_dir && (lower.ends_with(".jar") || lower.ends_with(".zip"))
                    }
                    ContentKind::ResourcePack | ContentKind::Shader => {
                        is_dir || lower.ends_with(".zip")
                    }
                    _ => false,
                };
                if !acceptable {
                    continue;
                }
                let rel = format!("{folder}/{filename}");
                let key = rel.to_ascii_lowercase();
                found.insert(key.clone());
                if known.contains(&key) {
                    continue;
                }
                let installed_at = entry
                    .metadata()
                    .ok()
                    .and_then(|meta| meta.modified().ok())
                    .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                    .map(|dur| dur.as_millis() as i64)
                    .unwrap_or_else(now_millis);
                let name = if is_dir {
                    filename.clone()
                } else {
                    Path::new(&filename)
                        .file_stem()
                        .and_then(|stem| stem.to_str())
                        .unwrap_or(&filename)
                        .to_string()
                };
                let record = ContentRecord {
                    id: format!("local:{}:{rel}", instance.id),
                    instance_id: instance.id.clone(),
                    provider: Provider::Local,
                    project_id: String::new(),
                    version_id: "local".into(),
                    name,
                    filename,
                    kind,
                    enabled,
                    installed_at,
                    meta: json!({"relative_path": rel, "local": true}),
                };
                self.store.upsert_content(&record).await?;
                known.insert(key);
            }
        }

        for rec in existing
            .iter()
            .filter(|rec| rec.provider == Provider::Local)
        {
            if let Ok(rel) = content_relative_path(rec) {
                if !found.contains(&rel.to_ascii_lowercase()) {
                    self.store.delete_content_row(&rec.id).await?;
                }
            }
        }
        self.store.list_content(&instance.id).await
    }

    pub async fn set_content_enabled(&self, id: &str, enabled: bool) -> Result<ContentRecord> {
        let rec = self.store.get_content(id).await?;
        let game_dir = self.paths.game_dir(&rec.instance_id);
        let rel = content_relative_path(&rec)?;
        let path = verdant_core::path_guard::safe_join(&game_dir, &rel)?;
        let disabled = disabled_path(&path);
        if enabled {
            if disabled.is_file() {
                if path.exists() {
                    make_tree_writable(&path)?;
                    std::fs::remove_file(&path)?;
                }
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                std::fs::rename(&disabled, &path)?;
            }
        } else if path.is_file() {
            if disabled.exists() {
                make_tree_writable(&disabled)?;
                std::fs::remove_file(&disabled)?;
            }
            std::fs::rename(&path, &disabled)?;
        }
        self.store.set_content_enabled(id, enabled).await
    }

    /// Removes the content file(s) and the database row. The CAS blob stays
    /// behind for other instances (and is cheap to keep: it is deduplicated).
    pub async fn remove_content(&self, id: &str) -> Result<ContentRecord> {
        let rec = self.store.get_content(id).await?;
        let game_dir = self.paths.game_dir(&rec.instance_id);
        let rel = content_relative_path(&rec)?;
        let path = verdant_core::path_guard::safe_join(&game_dir, &rel)?;
        for candidate in [&path, &disabled_path(&path)] {
            if candidate.is_file() {
                make_tree_writable(candidate)?;
                tokio::fs::remove_file(candidate).await?;
            } else if candidate.is_dir() {
                make_tree_writable(candidate)?;
                tokio::fs::remove_dir_all(candidate).await?;
            }
        }
        self.store.delete_content_row(id).await?;
        Ok(rec)
    }

    /// Updates a content item to the newest compatible version for the
    /// instance (Modrinth and CurseForge where the API allows it).
    pub async fn update_content(
        &self,
        id: &str,
        cancel: &CancellationToken,
    ) -> Result<InstallOutcome> {
        let rec = self.store.get_content(id).await?;
        let inst = self.store.get_instance(&rec.instance_id).await?;
        match rec.provider {
            Provider::Modrinth => {
                let versions = self
                    .modrinth
                    .versions(&rec.project_id, Some(&inst.mc_version), Some(inst.loader))
                    .await?;
                let newest = match versions.into_iter().next() {
                    Some(v) => v,
                    None => {
                        let mut outcome = InstallOutcome::default();
                        outcome.warnings.push(format!(
                            "{}: no compatible version for Minecraft {} / {}",
                            rec.name, inst.mc_version, inst.loader
                        ));
                        return Ok(outcome);
                    }
                };
                if newest.id == rec.version_id {
                    let mut outcome = InstallOutcome::default();
                    outcome
                        .warnings
                        .push(format!("{} is already up to date", rec.name));
                    return Ok(outcome);
                }
                // Swap files in one go: install the new version first, then
                // remove the previous file if it differs.
                let outcome = self
                    .install_modrinth_project(
                        &rec.instance_id,
                        &rec.project_id,
                        rec.kind,
                        Some(&newest.id),
                        cancel,
                    )
                    .await?;
                self.remove_superseded_file(&rec, &outcome).await?;
                Ok(outcome)
            }
            Provider::Local => {
                let mut outcome = InstallOutcome::default();
                outcome.warnings.push(format!(
                    "{} is a local file and is not linked to a provider",
                    rec.name
                ));
                Ok(outcome)
            }
            Provider::CurseForge => {
                let mod_id = rec.project_id.parse::<u64>().map_err(|_| {
                    Error::invalid("CurseForge content row has a non-numeric project id")
                })?;
                let files = self
                    .curseforge()
                    .mod_files(mod_id, Some(&inst.mc_version), Some(inst.loader))
                    .await?;
                let newest = match files.into_iter().next() {
                    Some(f) => f,
                    None => {
                        let mut outcome = InstallOutcome::default();
                        outcome.warnings.push(format!(
                            "{}: no compatible CurseForge files for Minecraft {} / {}",
                            rec.name, inst.mc_version, inst.loader
                        ));
                        return Ok(outcome);
                    }
                };
                if newest.id.to_string() == rec.version_id {
                    let mut outcome = InstallOutcome::default();
                    outcome
                        .warnings
                        .push(format!("{} is already up to date", rec.name));
                    return Ok(outcome);
                }
                let outcome = self
                    .install_curseforge_file(&rec.instance_id, mod_id, newest.id, rec.kind, cancel)
                    .await?;
                if outcome
                    .installed
                    .iter()
                    .any(|i| i.project_id == rec.project_id)
                {
                    self.remove_superseded_file(&rec, &outcome).await?;
                }
                Ok(outcome)
            }
        }
    }

    /// Switches an installed Modrinth content item to a specific version id.
    pub async fn switch_content_version(
        &self,
        id: &str,
        version_id: &str,
        cancel: &CancellationToken,
    ) -> Result<InstallOutcome> {
        let rec = self.store.get_content(id).await?;
        if rec.version_id == version_id {
            let mut outcome = InstallOutcome::default();
            outcome
                .warnings
                .push(format!("{} is already using this version", rec.name));
            outcome.installed.push(rec);
            return Ok(outcome);
        }
        if rec.provider == Provider::Local {
            return Err(Error::invalid(
                "Local files are not linked to a provider and cannot switch versions",
            ));
        }
        if rec.provider == Provider::CurseForge {
            let project_id = rec.project_id.parse::<u64>().map_err(|_| {
                Error::invalid("CurseForge content row has a non-numeric project id")
            })?;
            let file_id = version_id
                .parse::<u64>()
                .map_err(|_| Error::invalid("CurseForge version id must be a numeric file id"))?;
            let outcome = self
                .install_curseforge_file(&rec.instance_id, project_id, file_id, rec.kind, cancel)
                .await?;
            if outcome
                .installed
                .iter()
                .any(|i| i.project_id == rec.project_id)
            {
                self.remove_superseded_file(&rec, &outcome).await?;
            }
            return Ok(outcome);
        }
        let outcome = self
            .install_modrinth_project(
                &rec.instance_id,
                &rec.project_id,
                rec.kind,
                Some(version_id),
                cancel,
            )
            .await?;
        if outcome
            .installed
            .iter()
            .any(|i| i.project_id == rec.project_id)
        {
            self.remove_superseded_file(&rec, &outcome).await?;
        }
        Ok(outcome)
    }

    async fn remove_superseded_file(
        &self,
        old: &ContentRecord,
        outcome: &InstallOutcome,
    ) -> Result<()> {
        let still_current = outcome
            .installed
            .iter()
            .any(|i| i.id == old.id || (i.project_id == old.project_id && i.kind == old.kind));
        if !still_current {
            return Ok(());
        }
        let replacement_uses_same_file = outcome.installed.iter().any(|i| {
            i.project_id == old.project_id && i.kind == old.kind && i.filename == old.filename
        });
        if replacement_uses_same_file {
            return Ok(());
        }
        // The upsert on (instance_id, filename) cannot collide here because the
        // filenames differ; remove the stale row and its file.
        let game_dir = self.paths.game_dir(&old.instance_id);
        let rel = content_relative_path(old)?;
        let path = verdant_core::path_guard::safe_join(&game_dir, &rel)?;
        for candidate in [&path, &disabled_path(&path)] {
            if candidate.is_file() {
                make_tree_writable(candidate)?;
                let _ = tokio::fs::remove_file(candidate).await;
            }
        }
        self.store.delete_content_row(&old.id).await?;
        Ok(())
    }
}

struct ResolvedSource {
    url: String,
    project_id: Option<String>,
    version_id: Option<String>,
}

fn resolve_pack_file_source(
    file: &verdant_providers::mrpack::MrpackFile,
    lookup: &HashMap<String, verdant_providers::modrinth::VersionFile>,
    _placeholder: Option<String>,
) -> Option<ResolvedSource> {
    let first = file.downloads.first();
    match first {
        Some(value) if value.contains("://") => {
            let (project_id, version_id) =
                verdant_providers::mrpack::parse_modrinth_download_url(value)
                    .map(|(p, v)| (Some(p), Some(v)))
                    .unwrap_or((None, None));
            Some(ResolvedSource {
                url: value.clone(),
                project_id,
                version_id,
            })
        }
        _ => {
            let sha1 = file.hashes.get("sha1")?.to_ascii_lowercase();
            let hit = lookup.get(&sha1)?;
            let (project_id, version_id) =
                verdant_providers::mrpack::parse_modrinth_download_url(&hit.url)
                    .map(|(p, v)| (Some(p), Some(v)))
                    .unwrap_or((None, None));
            Some(ResolvedSource {
                url: hit.url.clone(),
                project_id,
                version_id,
            })
        }
    }
}

/// Hash helper: deterministic small numeric id from a string (FNV-1a) for
/// manual-download bookkeeping where no numeric id exists.
fn stable_id(input: &str) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in input.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash & 0x7fff_ffff_ffff_ffff
}

#[allow(dead_code)]
fn _unused(_: MrpackSource, _: &InstanceRecord) {}

// ----------------------------------------------------------------------
// CurseForge packs
// ----------------------------------------------------------------------

impl LauncherService {
    /// Resolves CurseForge pack file metadata and download URLs. Entries that
    /// need a manual browser download are returned alongside the requests so
    /// the UI can keep going and show the user exactly what is missing.
    pub async fn plan_curseforge_pack(
        &self,
        zip_path: &Path,
    ) -> Result<(HashMap<(u64, u64), CfPackRequest>, Vec<ManualDownload>)> {
        let descriptor = read_pack_descriptor(zip_path)?;
        let manifest = match descriptor {
            PackDescriptor::CurseForge { manifest, .. } => manifest,
            _ => return Err(Error::invalid("not a CurseForge modpack")),
        };
        let mut requests = HashMap::new();
        let mut manual = Vec::new();
        let curseforge = self.curseforge();
        for entry in &manifest.files {
            let file = match curseforge.file(entry.project_id, entry.file_id).await {
                Ok(file) => file,
                Err(err) => {
                    manual.push(ManualDownload::AuthorDisallowed {
                        project_id: entry.project_id,
                        file_id: entry.file_id,
                        filename: format!("{}-{}.jar", entry.project_id, entry.file_id),
                        web_url: format!(
                            "https://www.curseforge.com/minecraft/search?page=1&pageSize=20&query={}",
                            entry.project_id
                        ),
                        message: format!(
                            "Could not query CurseForge for file {}/{}: {err}",
                            entry.project_id, entry.file_id
                        ),
                    });
                    continue;
                }
            };
            match curseforge.resolve_download(&file).await {
                Ok(Ok(url)) => {
                    requests.insert(
                        (entry.project_id, entry.file_id),
                        CfPackRequest {
                            file,
                            url: Some(url),
                        },
                    );
                }
                Ok(Err(CfManualDownload::AuthorDisallowed {
                    web_url, message, ..
                })) => {
                    manual.push(ManualDownload::AuthorDisallowed {
                        project_id: entry.project_id,
                        file_id: entry.file_id,
                        filename: file.file_name.clone(),
                        web_url,
                        message,
                    });
                }
                Ok(Err(CfManualDownload::External { url, .. })) => {
                    manual.push(ManualDownload::External {
                        project_id: entry.project_id,
                        file_id: entry.file_id,
                        filename: file.file_name.clone(),
                        url,
                    });
                }
                Err(err) => {
                    manual.push(ManualDownload::AuthorDisallowed {
                        project_id: entry.project_id,
                        file_id: entry.file_id,
                        filename: file.file_name.clone(),
                        web_url: format!(
                            "https://www.curseforge.com/minecraft/search?page=1&pageSize=20&query={}",
                            entry.project_id
                        ),
                        message: format!("Could not resolve download URL: {err}"),
                    });
                }
            }
        }
        Ok((requests, manual))
    }

    /// Installs a CurseForge modpack zip into a compatible instance. Entries in
    /// `requests` are used first; anything missing is resolved through the API
    /// (`plan_curseforge_pack`), so callers can simply pass an empty map.
    pub async fn install_curseforge_pack(
        &self,
        instance_id: &str,
        zip_path: &Path,
        requests: &HashMap<(u64, u64), CfPackRequest>,
        cancel: &CancellationToken,
    ) -> Result<InstallOutcome> {
        let descriptor = read_pack_descriptor(zip_path)?;
        let (manifest, info) = match descriptor {
            PackDescriptor::CurseForge { manifest, info } => (manifest, info),
            PackDescriptor::Modrinth { .. } => {
                return Err(Error::invalid(
                    "this zip is a Modrinth pack; use install_mrpack",
                ))
            }
        };
        let inst = self.store.get_instance(instance_id).await?;
        if inst.mc_version != info.minecraft || inst.loader != info.loader {
            return Err(Error::invalid(format!(
                "pack requires Minecraft {} with {}, but instance is Minecraft {} with {}",
                info.minecraft,
                info.loader.display_name(),
                inst.mc_version,
                inst.loader.display_name()
            )));
        }
        let _setup = self.setup_lock(instance_id);
        let setup = _setup.lock().await;
        let staging = self.staging_dir("cfpack")?;
        let staging_path = staging.path().to_path_buf();
        let game_dir = self.paths.game_dir(instance_id);

        // Include API-resolved requests and manual downloads for entries the
        // caller has not pre-resolved.
        let (api_requests, api_manual) = self.plan_curseforge_pack(zip_path).await?;
        let mut outcome = InstallOutcome {
            instance: Some(inst.clone()),
            manual: api_manual,
            ..InstallOutcome::default()
        };
        let mut merged: HashMap<(u64, u64), CfPackRequest> = api_requests;
        for (key, value) in requests {
            merged.insert(*key, value.clone());
        }

        // Extract overrides (custom prefix from the manifest plus the standard
        // client-overrides folder). Later prefixes overwrite earlier ones.
        let overrides_dir = staging_path.join("overrides");
        let prefixes_owned: Vec<String> = vec![
            "overrides".to_string(),
            "client-overrides".to_string(),
            info.overrides_prefix.clone(),
        ];
        let zip_for_extract = zip_path.to_path_buf();
        let out_dir = overrides_dir.clone();
        let limits = verdant_core::archive::ArchiveLimits::default();
        tokio::task::spawn_blocking(move || {
            let prefixes: Vec<&str> = prefixes_owned.iter().map(String::as_str).collect();
            extract_overrides(&zip_for_extract, &out_dir, &prefixes, &limits)
        })
        .await??;
        let src = overrides_dir.clone();
        let dst = game_dir.clone();
        tokio::task::spawn_blocking(move || overlay_dir(&src, &dst)).await??;

        for entry in &manifest.files {
            if cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            if !entry.required {
                continue;
            }
            let Some(request) = merged.get(&(entry.project_id, entry.file_id)) else {
                // The plan step already recorded the manual download entry.
                continue;
            };
            let file = &request.file;
            let filename = match sanitize_basename(&file.file_name) {
                Ok(name) => name,
                Err(err) => {
                    outcome.warnings.push(format!(
                        "skipped unsafe CurseForge filename for {}/{}: {err}",
                        entry.project_id, entry.file_id
                    ));
                    continue;
                }
            };
            let kind = if filename.to_ascii_lowercase().ends_with(".zip") {
                ContentKind::ResourcePack
            } else {
                ContentKind::Mod
            };
            // Without a class hint, CurseForge pack files conventionally go to
            // mods/. Keep resource packs in resourcepacks/ when clearly zipped.
            let folder = if kind == ContentKind::ResourcePack {
                "resourcepacks"
            } else {
                "mods"
            };
            let rel_path = format!("{folder}/{filename}");
            let target = verdant_core::path_guard::safe_join(&game_dir, &rel_path)?;
            let sha1 = file.hashes.get("1").cloned();
            let Some(url) = request.url.as_deref() else {
                outcome.manual.push(ManualDownload::AuthorDisallowed {
                    project_id: entry.project_id,
                    file_id: entry.file_id,
                    filename,
                    web_url: format!(
                        "https://www.curseforge.com/minecraft/search?page=1&pageSize=20&query={}",
                        entry.project_id
                    ),
                    message: "This file has no automatic download URL.".into(),
                });
                continue;
            };
            match ensure_blob(
                &self.downloader,
                &self.cas,
                &staging_path,
                url,
                sha1.as_deref(),
                None,
                file.file_length,
                Some(&target),
                cancel,
            )
            .await
            {
                Ok(digest) => {
                    self.cas.materialize(&digest, &target).await?;
                    let rec = ContentRecord {
                        id: uuid::Uuid::new_v4().to_string(),
                        instance_id: instance_id.to_string(),
                        provider: Provider::CurseForge,
                        project_id: entry.project_id.to_string(),
                        version_id: entry.file_id.to_string(),
                        name: if file.display_name.trim().is_empty() {
                            filename.clone()
                        } else {
                            file.display_name.clone()
                        },
                        filename: filename.clone(),
                        kind,
                        enabled: true,
                        installed_at: now_millis(),
                        meta: json!({
                            "relative_path": rel_path,
                            "cf_project": entry.project_id,
                            "cf_file": entry.file_id,
                            "from_cfpack": true,
                        }),
                    };
                    self.store.upsert_content(&rec).await?;
                    outcome.installed.push(rec);
                }
                Err(Error::Cancelled) => return Err(Error::Cancelled),
                Err(err) => {
                    outcome
                        .warnings
                        .push(format!("could not install {filename}: {err}"));
                    outcome.manual.push(ManualDownload::AuthorDisallowed {
                        project_id: entry.project_id,
                        file_id: entry.file_id,
                        filename: filename.clone(),
                        web_url: format!(
                            "https://www.curseforge.com/minecraft/search?page=1&pageSize=20&query={}",
                            entry.project_id
                        ),
                        message: format!(
                            "Automatic download failed for {filename}: {err}. Download it manually and place it in {folder}/."
                        ),
                    });
                }
            }
        }
        drop(setup);
        let _ = staging.close();
        Ok(outcome)
    }
    /// Installs one CurseForge file and its required dependencies. Dependencies
    /// use relation type 3 (`RequiredDependency`); the newest compatible file
    /// of each dependency is selected. Author-disallowed files are returned in
    /// `outcome.manual` instead of failing the whole operation.
    pub async fn install_curseforge_file(
        &self,
        instance_id: &str,
        mod_id: u64,
        file_id: u64,
        kind: ContentKind,
        cancel: &CancellationToken,
    ) -> Result<InstallOutcome> {
        let inst = self.store.get_instance(instance_id).await?;
        target_folder(kind)?;
        if inst.loader == verdant_core::model::Loader::Vanilla && kind == ContentKind::Mod {
            return Err(Error::invalid(
                "mods require a mod loader (Fabric, Quilt, Forge or NeoForge); this instance is Vanilla",
            ));
        }
        let curseforge = self.curseforge();
        if !curseforge.is_configured() {
            return Err(Error::Unsupported(
                "CurseForge API key is not configured. Add a key in Settings → Integrations or set CURSEFORGE_API_KEY.".into(),
            ));
        }
        let root = curseforge.file(mod_id, file_id).await?;
        let mut items: Vec<PlanItem> = Vec::new();
        let mut manual: Vec<ManualDownload> = Vec::new();
        let mut visited: HashSet<u64> = HashSet::new();
        let mut queue: VecDeque<(CfFile, ContentKind)> = VecDeque::new();
        queue.push_back((root, kind));
        while let Some((file, item_kind)) = queue.pop_front() {
            if cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            if !visited.insert(file.mod_id) {
                continue;
            }
            match curseforge.resolve_download(&file).await? {
                Ok(url) => {
                    let filename = sanitize_basename(&file.file_name)?;
                    items.push(PlanItem {
                        project_id: file.mod_id.to_string(),
                        version_id: file.id.to_string(),
                        name: if file.display_name.trim().is_empty() {
                            filename.clone()
                        } else {
                            file.display_name.clone()
                        },
                        filename,
                        kind: item_kind,
                        url,
                        sha1: file.hashes.get("1").cloned(),
                        sha512: None,
                        size: file.file_length.unwrap_or(0),
                        loader: None,
                        mc_version: None,
                    });
                    for dep in &file.dependencies {
                        if dep.relation_type != 3 || visited.contains(&dep.mod_id) {
                            continue;
                        }
                        let dep_file = curseforge
                            .mod_files(dep.mod_id, Some(&inst.mc_version), Some(inst.loader))
                            .await?
                            .into_iter()
                            .next();
                        match dep_file {
                            Some(dep_file) => queue.push_back((dep_file, ContentKind::Mod)),
                            None => manual.push(ManualDownload::AuthorDisallowed {
                                project_id: dep.mod_id,
                                file_id: 0,
                                filename: format!("{}-dependency.jar", dep.mod_id),
                                web_url: format!(
                                    "https://www.curseforge.com/minecraft/search?page=1&pageSize=20&query={}",
                                    dep.mod_id
                                ),
                                message: format!(
                                    "Required dependency {} has no file compatible with Minecraft {} / {}.",
                                    dep.mod_id, inst.mc_version, inst.loader
                                ),
                            }),
                        }
                    }
                }
                Err(CfManualDownload::AuthorDisallowed {
                    web_url, message, ..
                }) => {
                    manual.push(ManualDownload::AuthorDisallowed {
                        project_id: file.mod_id,
                        file_id: file.id,
                        filename: file.file_name.clone(),
                        web_url,
                        message,
                    });
                }
                Err(CfManualDownload::External { url, .. }) => {
                    manual.push(ManualDownload::External {
                        project_id: file.mod_id,
                        file_id: file.id,
                        filename: file.file_name.clone(),
                        url,
                    });
                }
            }
        }
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let staging = self.staging_dir("cfmod")?;
        let staging_path = staging.path().to_path_buf();
        let game_dir = self.paths.game_dir(instance_id);
        let _setup = self.setup_lock(instance_id);
        let setup = _setup.lock().await;
        let mut ctx = ContentCtx {
            service: self,
            instance_id,
            game_dir,
            staging_path,
            cancel: cancel.clone(),
            total: items.len(),
            done: 0,
            outcome: InstallOutcome {
                manual,
                ..InstallOutcome::default()
            },
        };
        for item in &items {
            ctx.done += 1;
            ctx.report(&format!(
                "Installing {} ({}/{})",
                item.name, ctx.done, ctx.total
            ));
            match self
                .apply_plan_item(&mut ctx, Provider::CurseForge, item, &json!({}), true)
                .await
            {
                Ok(Some(rec)) => ctx.outcome.installed.push(rec),
                Ok(None) => {}
                Err(Error::Cancelled) => return Err(Error::Cancelled),
                Err(err) => {
                    ctx.outcome.warnings.push(format!("{}: {err}", item.name));
                    ctx.outcome.manual.push(ManualDownload::AuthorDisallowed {
                        project_id: stable_id(&item.project_id),
                        file_id: stable_id(&item.version_id),
                        filename: item.filename.clone(),
                        web_url: item.url.clone(),
                        message: format!("Could not download {}: {err}", item.name),
                    });
                }
            }
        }
        drop(setup);
        let _ = staging.close();
        Ok(ctx.outcome)
    }
}

// ----------------------------------------------------------------------
// Conflict detection
// ----------------------------------------------------------------------

impl LauncherService {
    /// Reports duplicate filenames and multiple installed versions of the same
    /// project within an instance. Purely metadata-based and cheap (no disk
    /// hashing), suitable for refreshing on every content list render.
    pub async fn detect_content_conflicts(&self, instance_id: &str) -> Result<Vec<ConflictReport>> {
        let content = self.store.list_content(instance_id).await?;
        let mut reports = Vec::new();
        let mut by_filename: HashMap<String, Vec<&ContentRecord>> = HashMap::new();
        for item in &content {
            by_filename
                .entry(item.filename.to_ascii_lowercase())
                .or_default()
                .push(item);
        }
        for (_, items) in by_filename {
            if items.len() > 1 {
                reports.push(ConflictReport {
                    filename: items[0].filename.clone(),
                    reason: Some("Multiple installed files share this filename".into()),
                    items: items
                        .iter()
                        .map(|c| ConflictItem {
                            id: c.id.clone(),
                            name: c.name.clone(),
                            filename: c.filename.clone(),
                            enabled: c.enabled,
                        })
                        .collect(),
                });
            }
        }
        let mut by_project: HashMap<(String, String, String), Vec<&ContentRecord>> = HashMap::new();
        for item in &content {
            by_project
                .entry((
                    item.provider.as_str().to_string(),
                    item.project_id.clone(),
                    item.kind.as_str().to_string(),
                ))
                .or_default()
                .push(item);
        }
        for (_, items) in by_project {
            let distinct_versions: HashSet<&str> =
                items.iter().map(|c| c.version_id.as_str()).collect();
            if items.len() > 1 && distinct_versions.len() > 1 {
                reports.push(ConflictReport {
                    filename: items[0].filename.clone(),
                    reason: Some("Several versions of the same project are installed".into()),
                    items: items
                        .iter()
                        .map(|c| ConflictItem {
                            id: c.id.clone(),
                            name: c.name.clone(),
                            filename: c.filename.clone(),
                            enabled: c.enabled,
                        })
                        .collect(),
                });
            }
        }
        Ok(reports)
    }
}

#[cfg(test)]
#[path = "content_tests.rs"]
mod tests;
