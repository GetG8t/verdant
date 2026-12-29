//! Loader/library/asset preparation. This is the only place that downloads
//! game files; `launch_instance` calls it before building the command line.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use futures_util::stream::{self, StreamExt};
use tokio::io::AsyncReadExt;
use tokio_util::sync::CancellationToken;

use verdant_core::hash::sha1_file;
use verdant_core::jobs::{report_progress, report_stage};
use verdant_core::model::{InstanceRecord, Loader};
use verdant_core::{Error, Result};
use verdant_providers::java::resolve_java;
use verdant_providers::mojang::{RuleContext, VersionJson};

use super::helpers::*;
use super::LauncherService;
use crate::launch::{library_artifact_for_platform, order_profile_chain, PlannedLibrary};

impl LauncherService {
    /// Prepares an instance for launch: resolves the profile chain, downloads
    /// and verifies libraries, native jars, the client jar and assets into the
    /// CAS (hardlinked into the instance), and writes a readiness marker for
    /// the fast path. Safe to call repeatedly; a matching marker is a no-op.
    pub async fn prepare_instance(
        &self,
        instance_id: &str,
        cancel: &CancellationToken,
    ) -> Result<PreparedProfile> {
        self.prepare_instance_with(instance_id, false, cancel).await
    }

    /// Same as `prepare_instance` but ignores the readiness marker and
    /// re-verifies every file (used by "Repair installation").
    pub async fn repair_instance(
        &self,
        instance_id: &str,
        cancel: &CancellationToken,
    ) -> Result<PreparedProfile> {
        self.prepare_instance_with(instance_id, true, cancel).await
    }

    async fn prepare_instance_with(
        &self,
        instance_id: &str,
        force: bool,
        cancel: &CancellationToken,
    ) -> Result<PreparedProfile> {
        if self.logs.is_running(instance_id) {
            return Err(Error::Conflict(
                "stop the running game before repairing its installation".into(),
            ));
        }
        let lock = self.setup_lock(instance_id);
        let _guard = lock.lock().await;
        let mut inst = self.store.get_instance(instance_id).await?;
        let game_dir = self.paths.game_dir(instance_id);
        std::fs::create_dir_all(&game_dir)?;
        let versions_dir = game_dir.join("versions");
        let libraries_dir = game_dir.join("libraries");
        std::fs::create_dir_all(&versions_dir)?;

        // Fast path: marker matches the instance version/loader/platform and
        // the files it references still exist.
        if !force
            && load_ready_fingerprint(&game_dir).as_deref() == Some(fingerprint(&inst).as_str())
        {
            if let Ok(prepared) = self.build_prepared_from_disk(&inst) {
                if prepared.client_jar.is_file() && prepared.classpath.iter().all(|p| p.is_file()) {
                    ensure_native_layout_dirs(&prepared.natives_dir)?;
                    report_progress(99, Some(100), Some("Installation files ready".into()));
                    return Ok(prepared);
                }
            }
        }

        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        report_stage(format!("Resolving Minecraft {} profile…", inst.mc_version));
        // Vanilla profile is the root of every chain.
        let vanilla = self.mojang.version(&inst.mc_version).await?;
        write_version_json(&versions_dir, &vanilla)?;
        let mut profiles: HashMap<String, VersionJson> = HashMap::new();
        profiles.insert(vanilla.id.clone(), vanilla.clone());

        let leaf_id = match inst.loader {
            Loader::Vanilla => vanilla.id.clone(),
            Loader::Fabric => {
                let lp = self
                    .loaders
                    .fabric_profile(&inst.mc_version, inst.loader_version.as_deref())
                    .await?;
                if inst.loader_version.as_deref() != Some(lp.loader_version.as_str()) {
                    inst.loader_version = Some(lp.loader_version.clone());
                    self.store.update_instance(&inst).await?;
                }
                write_version_json(&versions_dir, &lp.profile)?;
                let id = lp.profile.id.clone();
                profiles.insert(id.clone(), lp.profile);
                id
            }
            Loader::Quilt => {
                let lp = self
                    .loaders
                    .quilt_profile(&inst.mc_version, inst.loader_version.as_deref())
                    .await?;
                if inst.loader_version.as_deref() != Some(lp.loader_version.as_str()) {
                    inst.loader_version = Some(lp.loader_version.clone());
                    self.store.update_instance(&inst).await?;
                }
                write_version_json(&versions_dir, &lp.profile)?;
                let id = lp.profile.id.clone();
                profiles.insert(id.clone(), lp.profile);
                id
            }
            Loader::Forge | Loader::NeoForge => {
                let java_major = java_major_hint(std::slice::from_ref(&vanilla), &inst.mc_version);
                let generated = self
                    .ensure_forge_like(&inst, &game_dir, java_major, cancel)
                    .await?;
                write_version_json(&versions_dir, &generated)?;
                let id = generated.id.clone();
                profiles.insert(id.clone(), generated);
                id
            }
        };
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }

        let chain = order_profile_chain(&profiles, &leaf_id)?;
        let ctx = RuleContext::current();
        let planned = plan_libraries(&chain, &ctx)?;
        report_progress(
            5,
            Some(100),
            Some(format!("Preparing {} libraries…", planned.len())),
        );
        let libs_done = Arc::new(AtomicU64::new(0));
        let libs_total = (planned.len() as u64).max(1);
        let staging = self.staging_dir("prepare")?;
        let staging_path = staging.path().to_path_buf();

        // Libraries download with bounded concurrency. Every file goes through
        // the CAS; `ensure_blob` reuses already-verified instance files.
        let libs_results: Vec<Result<(usize, PathBuf)>> =
            stream::iter(planned.iter().cloned().enumerate().map(|(index, lib)| {
                let downloader = self.downloader.clone();
                let cas = self.cas.clone();
                let staging_path = staging_path.clone();
                let libraries_dir = libraries_dir.clone();
                let cancel = cancel.clone();
                let libs_done = libs_done.clone();
                async move {
                    if cancel.is_cancelled() {
                        return Err(Error::Cancelled);
                    }
                    let dest =
                        libraries_dir.join(lib.path.replace('/', std::path::MAIN_SEPARATOR_STR));
                    let blob = ensure_blob(
                        &downloader,
                        &cas,
                        &staging_path,
                        &lib.url,
                        lib.sha1.as_deref(),
                        None,
                        lib.size,
                        Some(&dest),
                        &cancel,
                    )
                    .await?;
                    cas.materialize(&blob, &dest).await?;
                    let done = libs_done.fetch_add(1, Ordering::Relaxed) + 1;
                    report_progress(
                        5 + (done * 30 / libs_total),
                        Some(100),
                        Some(format!("Downloading libraries {done}/{libs_total}")),
                    );
                    Ok((index, dest))
                }
            }))
            .buffer_unordered(12)
            .collect()
            .await;
        let mut downloaded: Vec<Option<PathBuf>> = vec![None; planned.len()];
        for result in libs_results {
            let (index, dest) = result?;
            downloaded[index] = Some(dest);
        }

        report_progress(36, Some(100), Some("Extracting native libraries…".into()));
        // Native extraction into a fresh directory, excluding META-INF.
        let natives_dir = game_dir.join("natives").join(&leaf_id);
        let native_jobs: Vec<(PathBuf, Vec<String>)> = planned
            .iter()
            .zip(downloaded.iter())
            .filter(|(lib, _)| lib.is_native)
            .filter_map(|(lib, dest)| dest.clone().map(|d| (d, lib.extract.clone())))
            .collect();
        if natives_dir.exists() {
            crate::store::make_tree_writable(&natives_dir)?;
            let _ = std::fs::remove_dir_all(&natives_dir);
        }
        std::fs::create_dir_all(&natives_dir)?;
        // Modern manifests point java.library.path / LWJGL / JNA / Netty at
        // subdirectories of the natives directory and let the libraries extract
        // themselves. They are also where legacy native jars are unpacked.
        ensure_native_layout_dirs(&natives_dir)?;
        let natives_dir_task = natives_dir.clone();
        tokio::task::spawn_blocking(move || -> Result<()> {
            for (jar, excludes) in native_jobs {
                extract_natives_jar(&jar, &natives_dir_task, &excludes)?;
            }
            Ok(())
        })
        .await??;

        let mut classpath: Vec<PathBuf> = planned
            .iter()
            .zip(downloaded.iter())
            .filter(|(lib, _)| !lib.is_native)
            .filter_map(|(_, dest)| dest.clone())
            .collect();

        report_progress(42, Some(100), Some("Downloading Minecraft client…".into()));
        // Client jar.
        let client_artifact = vanilla
            .downloads
            .as_ref()
            .and_then(|d| d.client.as_ref())
            .ok_or_else(|| Error::invalid("vanilla version profile has no client download"))?;
        if client_artifact.url.is_empty() {
            return Err(Error::invalid("vanilla client download has no URL"));
        }
        let client_jar = versions_dir
            .join(&vanilla.id)
            .join(format!("{}.jar", vanilla.id));
        let blob = ensure_blob(
            &self.downloader,
            &self.cas,
            &staging_path,
            &client_artifact.url,
            client_artifact.sha1.as_deref(),
            None,
            client_artifact.size,
            Some(&client_jar),
            cancel,
        )
        .await?;
        self.cas.materialize(&blob, &client_jar).await?;
        classpath.push(client_jar.clone());
        report_progress(48, Some(100), Some("Downloading game assets…".into()));

        // Assets: index JSON then every object, 8 concurrent downloads. Existing
        // objects are verified once (cheap: SHA-1 of a few KiB..MiB file) and
        // skipped; we do not copy already-present objects into the CAS.
        if let Some(index_ref) = chain.iter().rev().find_map(|v| v.asset_index.clone()) {
            let assets_dir = self.paths.assets_dir.clone();
            let indexes_dir = assets_dir.join("indexes");
            std::fs::create_dir_all(&indexes_dir)?;
            let index_dest = indexes_dir.join(format!("{}.json", index_ref.id));
            let index_blob = ensure_blob(
                &self.downloader,
                &self.cas,
                &staging_path,
                &index_ref.url,
                index_ref.sha1.as_deref(),
                None,
                index_ref.size,
                Some(&index_dest),
                cancel,
            )
            .await?;
            self.cas.materialize(&index_blob, &index_dest).await?;
            let index_bytes = tokio::fs::read(&index_dest).await?;
            let index: verdant_providers::mojang::AssetIndexFile =
                serde_json::from_slice(&index_bytes)
                    .map_err(|e| Error::invalid(format!("invalid asset index: {e}")))?;

            // Multiple logical names can share one hash.
            let mut objects: HashMap<String, u64> = HashMap::new();
            for object in index.objects.values() {
                objects.insert(object.hash.to_ascii_lowercase(), object.size);
            }
            let resources_base = self.resources_base_url.clone();
            let assets_total = (objects.len() as u64).max(1);
            let assets_done = Arc::new(AtomicU64::new(0));
            let asset_results: Vec<Result<()>> =
                stream::iter(objects.into_iter().map(|(hash, size)| {
                    let downloader = self.downloader.clone();
                    let cas = self.cas.clone();
                    let staging_path = staging_path.clone();
                    let assets_dir = assets_dir.clone();
                    let resources_base = resources_base.clone();
                    let cancel = cancel.clone();
                    let assets_done = assets_done.clone();
                    async move {
                        if cancel.is_cancelled() {
                            return Err(Error::Cancelled);
                        }
                        if hash.len() != 40 || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
                            return Err(Error::Integrity(format!("invalid asset hash {hash}")));
                        }
                        let dest = assets_dir.join("objects").join(&hash[..2]).join(&hash);
                        if dest.is_file() {
                            if let Ok(meta) = tokio::fs::metadata(&dest).await {
                                if meta.len() == size
                                    && sha1_file(&dest)
                                        .await
                                        .is_ok_and(|actual| actual.eq_ignore_ascii_case(&hash))
                                {
                                    let done = assets_done.fetch_add(1, Ordering::Relaxed) + 1;
                                    report_progress(
                                        48 + (done * 45 / assets_total),
                                        Some(100),
                                        Some(format!(
                                            "Verifying game assets {done}/{assets_total}"
                                        )),
                                    );
                                    return Ok(());
                                }
                            }
                        }
                        let url = format!(
                            "{}/{}/{}",
                            resources_base.trim_end_matches('/'),
                            &hash[..2],
                            hash
                        );
                        let blob = ensure_blob(
                            &downloader,
                            &cas,
                            &staging_path,
                            &url,
                            Some(&hash),
                            None,
                            Some(size),
                            Some(&dest),
                            &cancel,
                        )
                        .await?;
                        cas.materialize(&blob, &dest).await?;
                        let done = assets_done.fetch_add(1, Ordering::Relaxed) + 1;
                        report_progress(
                            48 + (done * 45 / assets_total),
                            Some(100),
                            Some(format!("Downloading game assets {done}/{assets_total}")),
                        );
                        Ok(())
                    }
                }))
                .buffer_unordered(24)
                .collect()
                .await;
            for result in asset_results {
                result?;
            }
        }

        report_progress(96, Some(100), Some("Finalizing installation…".into()));
        write_launcher_profiles(&game_dir)?;
        write_ready_marker(&game_dir, &inst)?;
        report_progress(99, Some(100), Some("Installation files ready".into()));
        let _ = staging.close();

        Ok(PreparedProfile {
            assets_index: assets_index_name(&chain, &inst.mc_version),
            java_major: java_major_hint(&chain, &inst.mc_version),
            instance: inst,
            versions: chain,
            leaf_id,
            vanilla_id: vanilla.id,
            classpath,
            client_jar,
            natives_dir,
            assets_dir: self.paths.assets_dir.clone(),
            game_dir,
        })
    }

    /// Rebuilds the prepared profile from files on disk without downloading.
    fn build_prepared_from_disk(&self, inst: &InstanceRecord) -> Result<PreparedProfile> {
        let game_dir = self.paths.game_dir(&inst.id);
        let chain = read_chain_from_disk(&game_dir, inst)?;
        let leaf = chain
            .last()
            .ok_or_else(|| Error::invalid("empty version chain"))?;
        let vanilla = chain
            .first()
            .ok_or_else(|| Error::invalid("empty version chain"))?;
        let ctx = RuleContext::current();
        let planned = plan_libraries(&chain, &ctx)?;
        let libraries_dir = game_dir.join("libraries");
        let mut classpath: Vec<PathBuf> = planned
            .iter()
            .filter(|lib| !lib.is_native)
            .map(|lib| libraries_dir.join(lib.path.replace('/', std::path::MAIN_SEPARATOR_STR)))
            .collect();
        let client_jar = game_dir
            .join("versions")
            .join(&vanilla.id)
            .join(format!("{}.jar", vanilla.id));
        classpath.push(client_jar.clone());
        Ok(PreparedProfile {
            assets_index: assets_index_name(&chain, &inst.mc_version),
            java_major: java_major_hint(&chain, &inst.mc_version),
            instance: inst.clone(),
            leaf_id: leaf.id.clone(),
            vanilla_id: vanilla.id.clone(),
            classpath,
            client_jar,
            natives_dir: game_dir.join("natives").join(&leaf.id),
            assets_dir: self.paths.assets_dir.clone(),
            versions: chain,
            game_dir,
        })
    }

    /// Ensures Forge/NeoForge is installed by running the official installer jar
    /// in headless `--installClient` mode, isolated to the instance game dir.
    /// A generated profile that inherits the vanilla version is returned.
    async fn ensure_forge_like(
        &self,
        inst: &InstanceRecord,
        game_dir: &Path,
        major: u32,
        cancel: &CancellationToken,
    ) -> Result<VersionJson> {
        if let Some(found) = find_loader_json_on_disk(game_dir, inst) {
            return Ok(found);
        }
        let version = inst
            .loader_version
            .as_deref()
            .filter(|v| !v.is_empty())
            .ok_or_else(|| {
                Error::invalid("a Forge/NeoForge version is required for this loader")
            })?;
        if !version
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        {
            return Err(Error::invalid(format!("invalid loader version: {version}")));
        }
        let (url, filename) = match inst.loader {
            Loader::Forge => (
                format!(
                    "https://maven.minecraftforge.net/net/minecraftforge/forge/{mc}-{v}/forge-{mc}-{v}-installer.jar",
                    mc = inst.mc_version,
                    v = version
                ),
                format!("forge-{}-{version}-installer.jar", inst.mc_version),
            ),
            Loader::NeoForge if inst.mc_version == "1.20.1" => (
                format!("https://maven.neoforged.net/releases/net/neoforged/forge/1.20.1-{version}/forge-1.20.1-{version}-installer.jar"),
                format!("forge-1.20.1-{version}-installer.jar"),
            ),
            Loader::NeoForge => (
                format!(
                    "https://maven.neoforged.net/releases/net/neoforged/neoforge/{v}/neoforge-{v}-installer.jar",
                    v = version
                ),
                format!("neoforge-{version}-installer.jar"),
            ),
            _ => return Err(Error::invalid("not a Forge/NeoForge instance")),
        };
        let java = resolve_java(
            inst.java_path.as_deref().map(Path::new),
            major,
            &self.paths.runtimes_dir,
            &self.adoptium,
            &self.downloader,
            cancel,
        )
        .await?;
        let staging = self.staging_dir("loader")?;
        let installer_dir = game_dir.join(".verdant").join("installers");
        std::fs::create_dir_all(&installer_dir)?;
        let installer_path = installer_dir.join(&filename);
        // Forge and NeoForge Maven repositories publish a `.sha1` next to each
        // installer. Verify it when present; a missing checksum is not fatal
        // for repositories that do not provide one.
        let installer_sha1 = self.fetch_optional_sha1(&format!("{url}.sha1")).await;
        let blob = ensure_blob(
            &self.downloader,
            &self.cas,
            staging.path(),
            &url,
            installer_sha1.as_deref(),
            None,
            None,
            Some(&installer_path),
            cancel,
        )
        .await?;
        self.cas.materialize(&blob, &installer_path).await?;
        write_launcher_profiles(game_dir)?;

        let mut cmd = tokio::process::Command::new(&java.path);
        cmd.arg("-jar")
            .arg(&installer_path)
            .arg("--installClient")
            .arg(game_dir)
            .current_dir(game_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            cmd.creation_flags(0x0800_0000);
        }
        let mut child = cmd.spawn().map_err(|e| {
            Error::Process(format!(
                "failed to start the {} installer: {e}",
                inst.loader.display_name()
            ))
        })?;
        let mut stdout = child.stdout.take();
        let mut stderr = child.stderr.take();
        let out_task = tokio::spawn(async move {
            let mut s = String::new();
            if let Some(pipe) = stdout.as_mut() {
                let _ = pipe.read_to_string(&mut s).await;
            }
            s
        });
        let err_task = tokio::spawn(async move {
            let mut s = String::new();
            if let Some(pipe) = stderr.as_mut() {
                let _ = pipe.read_to_string(&mut s).await;
            }
            s
        });
        let status = tokio::select! {
            _ = cancel.cancelled() => {
                let _ = child.kill().await;
                return Err(Error::Cancelled);
            }
            waited = tokio::time::timeout(Duration::from_secs(900), child.wait()) => {
                match waited {
                    Ok(Ok(status)) => status,
                    Ok(Err(e)) => return Err(Error::Process(format!("installer wait failed: {e}"))),
                    Err(_) => {
                        let _ = child.kill().await;
                        return Err(Error::Process("loader installer timed out after 15 minutes".into()));
                    }
                }
            }
        };
        let stdout = out_task.await.unwrap_or_default();
        let stderr = err_task.await.unwrap_or_default();
        if !status.success() {
            return Err(Error::Process(format!(
                "{} installer failed (exit {:?}): {}",
                inst.loader.display_name(),
                status.code(),
                tail(&format!("{stdout}\n{stderr}"), 600)
            )));
        }
        let _ = staging.close();
        find_loader_json_on_disk(game_dir, inst).ok_or_else(|| {
            Error::Process(format!(
                "{} installer finished but no version profile was generated",
                inst.loader.display_name()
            ))
        })
    }

    /// Fetches a Maven `.sha1` sidecar. Returns `None` for non-40-hex bodies
    /// (some repositories serve HTML error pages with HTTP 200).
    async fn fetch_optional_sha1(&self, url: &str) -> Option<String> {
        let response = self
            .http
            .raw()
            .get(url)
            .timeout(Duration::from_secs(15))
            .send()
            .await
            .ok()?;
        if !response.status().is_success() {
            return None;
        }
        let body = response.text().await.ok()?;
        let token = body.split_whitespace().next()?.trim();
        (token.len() == 40 && token.chars().all(|c| c.is_ascii_hexdigit()))
            .then(|| token.to_ascii_lowercase())
    }
}

/// Creates the natives root and the self-extraction subdirectories used by
/// modern Mojang manifests (Java 25 / LWJGL 3.4+ era).
fn ensure_native_layout_dirs(natives_dir: &Path) -> Result<()> {
    std::fs::create_dir_all(natives_dir)?;
    for sub in ["java", "jna", "lwjgl", "netty"] {
        std::fs::create_dir_all(natives_dir.join(sub))?;
    }
    Ok(())
}

fn tail(text: &str, max: usize) -> String {
    let trimmed = text.trim();
    if trimmed.len() <= max {
        trimmed.to_string()
    } else {
        let mut start = trimmed.len() - max;
        while !trimmed.is_char_boundary(start) {
            start += 1;
        }
        format!("…{}", &trimmed[start..])
    }
}

fn write_version_json(versions_dir: &Path, profile: &VersionJson) -> Result<()> {
    let id = &profile.id;
    if id.is_empty() || id.contains('/') || id.contains('\\') || id.contains("..") {
        return Err(Error::invalid(format!("invalid version profile id: {id}")));
    }
    let dir = versions_dir.join(id);
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{id}.json"));
    let bytes = serde_json::to_vec_pretty(profile)?;
    verdant_core::fsutil::write_atomic(&path, &bytes)
}

fn plan_libraries(chain: &[VersionJson], ctx: &RuleContext) -> Result<Vec<PlannedLibrary>> {
    let mut planned = Vec::new();
    let mut seen = HashSet::new();
    for version in chain {
        for lib in &version.libraries {
            for item in library_artifact_for_platform(lib, ctx, "https://libraries.minecraft.net/")?
            {
                if seen.insert(item.path.clone()) {
                    planned.push(item);
                }
            }
        }
    }
    Ok(planned)
}

fn scan_profiles(game_dir: &Path) -> HashMap<String, VersionJson> {
    let versions_dir = game_dir.join("versions");
    let mut profiles = HashMap::new();
    let Ok(entries) = std::fs::read_dir(&versions_dir) else {
        return profiles;
    };
    for entry in entries.flatten() {
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        let Ok(files) = std::fs::read_dir(&dir) else {
            continue;
        };
        for file in files.flatten() {
            let path = file.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let Ok(bytes) = std::fs::read(&path) else {
                continue;
            };
            if let Ok(profile) = serde_json::from_slice::<VersionJson>(&bytes) {
                if !profile.id.is_empty() {
                    profiles.insert(profile.id.clone(), profile);
                }
            }
        }
    }
    profiles
}

fn find_loader_profile_in<'a>(
    profiles: &'a HashMap<String, VersionJson>,
    inst: &InstanceRecord,
) -> Option<&'a VersionJson> {
    let mut candidates: Vec<&VersionJson> = profiles
        .values()
        .filter(|p| {
            if p.id == inst.mc_version {
                return false;
            }
            if p.inherits_from.as_deref() != Some(inst.mc_version.as_str()) {
                return false;
            }
            let lower = p.id.to_ascii_lowercase();
            match inst.loader {
                Loader::Fabric => lower.contains("fabric-loader"),
                Loader::Quilt => lower.contains("quilt-loader"),
                Loader::NeoForge => {
                    lower.contains("neoforge")
                        || lower.contains("neo-forge")
                        || (inst.mc_version == "1.20.1"
                            && inst
                                .loader_version
                                .as_ref()
                                .is_some_and(|version| lower == format!("1.20.1-forge-{version}")))
                }
                Loader::Forge => lower.contains("forge") && !lower.contains("neoforge"),
                Loader::Vanilla => false,
            }
        })
        .collect();
    if let Some(requested) = &inst.loader_version {
        if let Some(exact) = candidates.iter().find(|p| {
            p.id.contains(requested.as_str())
                || p.id == format!("{}-{}", inst.mc_version, requested)
                || p.id.ends_with(&format!("-{}", inst.mc_version))
        }) {
            return Some(exact);
        }
    }
    candidates.sort_by(|a, b| a.id.cmp(&b.id));
    candidates.last().copied()
}

fn find_loader_json_on_disk(game_dir: &Path, inst: &InstanceRecord) -> Option<VersionJson> {
    let profiles = scan_profiles(game_dir);
    find_loader_profile_in(&profiles, inst).cloned()
}

fn read_chain_from_disk(game_dir: &Path, inst: &InstanceRecord) -> Result<Vec<VersionJson>> {
    let profiles = scan_profiles(game_dir);
    if !profiles.contains_key(&inst.mc_version) {
        return Err(Error::NotFound(format!(
            "vanilla profile {} is not installed",
            inst.mc_version
        )));
    }
    let leaf = match inst.loader {
        Loader::Vanilla => inst.mc_version.clone(),
        _ => find_loader_profile_in(&profiles, inst)
            .map(|p| p.id.clone())
            .ok_or_else(|| {
                Error::NotFound(format!(
                    "{} profile is not installed",
                    inst.loader.display_name()
                ))
            })?,
    };
    order_profile_chain(&profiles, &leaf)
}

#[cfg(test)]
#[path = "prepare_tests.rs"]
mod tests;

impl LauncherService {
    /// Non-destructive check used by the instance page banner. It never
    /// downloads; it only inspects the readiness marker, classpath and assets.
    pub async fn check_instance_health(&self, instance_id: &str) -> Result<HealthReport> {
        let inst = self.store.get_instance(instance_id).await?;
        if self.logs.is_running(instance_id) {
            return Ok(HealthReport {
                ok: true,
                skipped: true,
                messages: vec!["Instance is currently running.".into()],
            });
        }
        let game_dir = self.paths.game_dir(instance_id);
        if !ready_marker(&game_dir).is_file() {
            return Ok(HealthReport {
                ok: true,
                skipped: true,
                messages: vec!["Installation has not been prepared yet. Click Install to download libraries and assets.".into()],
            });
        }
        let mut messages = Vec::new();
        let marker = load_ready_fingerprint(&game_dir);
        if marker.as_deref() != Some(fingerprint(&inst).as_str()) {
            messages.push(
                "Instance version or loader changed since the last install; prepare it again."
                    .to_string(),
            );
        }
        match self.build_prepared_from_disk(&inst) {
            Ok(prepared) => {
                if !prepared.client_jar.is_file() {
                    messages.push(format!(
                        "Missing client jar: {}",
                        prepared.client_jar.display()
                    ));
                }
                let missing_classpath = prepared.classpath.iter().filter(|p| !p.is_file()).count();
                if missing_classpath > 0 {
                    messages.push(format!(
                        "{missing_classpath} classpath file(s) are missing. Click Repair files."
                    ));
                }
                let assets_index_file = prepared
                    .assets_dir
                    .join("indexes")
                    .join(format!("{}.json", prepared.assets_index));
                if !assets_index_file.is_file() {
                    messages.push("Asset index is missing. Click Repair files.".to_string());
                }
                if !prepared.natives_dir.is_dir() {
                    messages.push("Natives directory is missing. Click Repair files.".to_string());
                }
            }
            Err(err) => messages.push(format!("Could not inspect installation: {err}")),
        }
        Ok(HealthReport {
            ok: messages.is_empty(),
            skipped: false,
            messages,
        })
    }
}
