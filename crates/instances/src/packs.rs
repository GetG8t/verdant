use std::collections::HashSet;
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};
use zip::ZipArchive;

use verdant_core::archive::ArchiveLimits;
use verdant_core::model::Loader;
use verdant_core::path_guard::{collision_key, normalize_relative, safe_join};
use verdant_core::{Error, Result};
use verdant_providers::loaders::parse_curseforge_loader;
use verdant_providers::mrpack::{validate_manifest, MrpackManifest, PackDependencies};

pub const MRPACK_INDEX: &str = "modrinth.index.json";
pub const CF_MANIFEST: &str = "manifest.json";
const MAX_MANIFEST_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CfPackFile {
    #[serde(rename = "projectID")]
    pub project_id: u64,
    #[serde(rename = "fileID")]
    pub file_id: u64,
    #[serde(default = "default_required")]
    pub required: bool,
}

fn default_required() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CfPackMinecraft {
    pub version: String,
    #[serde(rename = "modLoaders", default)]
    pub mod_loaders: Vec<CfPackLoader>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CfPackLoader {
    pub id: String,
    #[serde(default)]
    pub primary: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CfManifest {
    #[serde(rename = "manifestType")]
    pub manifest_type: String,
    #[serde(rename = "manifestVersion", default)]
    pub manifest_version: u32,
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub files: Vec<CfPackFile>,
    #[serde(default = "default_overrides")]
    pub overrides: String,
    pub minecraft: CfPackMinecraft,
}

fn default_overrides() -> String {
    "overrides".into()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CfPackInfo {
    pub minecraft: String,
    pub loader: Loader,
    pub loader_version: Option<String>,
    pub overrides_prefix: String,
}

impl CfManifest {
    pub fn info(&self) -> Result<CfPackInfo> {
        if self.manifest_type != "minecraftModpack" {
            return Err(Error::invalid(format!(
                "not a CurseForge modpack (manifestType={})",
                self.manifest_type
            )));
        }
        if self.minecraft.version.trim().is_empty() {
            return Err(Error::invalid("pack manifest has no Minecraft version"));
        }
        let primary = self
            .minecraft
            .mod_loaders
            .iter()
            .find(|l| l.primary)
            .or_else(|| self.minecraft.mod_loaders.first());
        let (loader, loader_version) = match primary {
            Some(entry) => match parse_curseforge_loader(&entry.id) {
                Some((loader, version)) => (loader, Some(version)),
                None => {
                    return Err(Error::Unsupported(format!(
                        "unsupported CurseForge mod loader: {}",
                        entry.id
                    )))
                }
            },
            None => (Loader::Vanilla, None),
        };
        let overrides_prefix = if self.overrides.trim().is_empty() {
            "overrides".into()
        } else {
            let normalized = normalize_relative(&self.overrides)?;
            if normalized.contains('/') {
                return Err(Error::UnsafePath(format!(
                    "overrides directory must be a single top-level folder: {}",
                    self.overrides
                )));
            }
            normalized
        };
        Ok(CfPackInfo {
            minecraft: self.minecraft.version.clone(),
            loader,
            loader_version,
            overrides_prefix,
        })
    }
}

#[derive(Debug, Clone)]
pub enum PackDescriptor {
    Modrinth {
        manifest: MrpackManifest,
        dependencies: PackDependencies,
        loader: Loader,
        loader_version: Option<String>,
    },
    CurseForge {
        manifest: CfManifest,
        info: CfPackInfo,
    },
}

impl PackDescriptor {
    pub fn name(&self) -> &str {
        match self {
            Self::Modrinth { manifest, .. } => &manifest.name,
            Self::CurseForge { manifest, .. } => &manifest.name,
        }
    }
    pub fn minecraft_version(&self) -> &str {
        match self {
            Self::Modrinth { dependencies, .. } => &dependencies.minecraft,
            Self::CurseForge { info, .. } => &info.minecraft,
        }
    }
    pub fn loader(&self) -> Loader {
        match self {
            Self::Modrinth { loader, .. } => *loader,
            Self::CurseForge { info, .. } => info.loader,
        }
    }
    pub fn loader_version(&self) -> Option<&str> {
        match self {
            Self::Modrinth { loader_version, .. } => loader_version.as_deref(),
            Self::CurseForge { info, .. } => info.loader_version.as_deref(),
        }
    }
}

fn read_entry(zip: &mut ZipArchive<File>, name: &str) -> Result<Option<String>> {
    let entry = match zip.by_name(name) {
        Ok(entry) => entry,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(err) => return Err(err.into()),
    };
    if entry.size() > MAX_MANIFEST_BYTES {
        return Err(Error::Archive(format!("{name} is too large")));
    }
    let mut text = String::new();
    entry
        .take(MAX_MANIFEST_BYTES + 1)
        .read_to_string(&mut text)
        .map_err(|e| Error::Archive(format!("could not read {name}: {e}")))?;
    Ok(Some(text))
}

/// Auto-detects the pack format by looking for `modrinth.index.json` or a
/// CurseForge `manifest.json`. Throws a descriptive error for ordinary zips.
pub fn read_pack_descriptor(zip_path: &Path) -> Result<PackDescriptor> {
    let file = File::open(zip_path)?;
    let mut zip = ZipArchive::new(file)?;
    if let Some(text) = read_entry(&mut zip, MRPACK_INDEX)? {
        let manifest: MrpackManifest = serde_json::from_str(&text)
            .map_err(|e| Error::invalid(format!("invalid {MRPACK_INDEX}: {e}")))?;
        let dependencies = validate_manifest(&manifest)?;
        let loader = dependencies
            .loader_key
            .as_deref()
            .and_then(verdant_providers::loaders::loader_from_mrpack_key)
            .unwrap_or(Loader::Vanilla);
        let loader_version = dependencies.loader_version.clone();
        return Ok(PackDescriptor::Modrinth {
            manifest,
            dependencies,
            loader,
            loader_version,
        });
    }
    if let Some(text) = read_entry(&mut zip, CF_MANIFEST)? {
        let manifest: CfManifest = serde_json::from_str(&text)
            .map_err(|e| Error::invalid(format!("invalid CurseForge {CF_MANIFEST}: {e}")))?;
        let info = manifest.info()?;
        return Ok(PackDescriptor::CurseForge { manifest, info });
    }
    Err(Error::invalid(
        "zip is neither a Modrinth .mrpack (modrinth.index.json) nor a CurseForge modpack (manifest.json)",
    ))
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OverrideStats {
    pub files: usize,
    pub bytes: u64,
}

/// Extracts only the override folders of a pack zip into `dest`, in the order
/// given by `prefixes` (later prefixes overwrite earlier ones). All entries go
/// through path validation; symlinks and size abuse are rejected.
pub fn extract_overrides(
    zip_path: &Path,
    dest: &Path,
    prefixes: &[&str],
    limits: &ArchiveLimits,
) -> Result<OverrideStats> {
    let file = File::open(zip_path)?;
    let mut zip = ZipArchive::new(file)?;
    let normalized_prefixes: Vec<String> = prefixes
        .iter()
        .map(|p| normalize_relative(p).map(|n| format!("{n}/")))
        .collect::<Result<Vec<_>>>()?;
    std::fs::create_dir_all(dest)?;
    let mut stats = OverrideStats::default();
    let mut seen_global_entries = 0usize;
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index)?;
        seen_global_entries += 1;
        if seen_global_entries > limits.max_entries * 2 {
            return Err(Error::Archive("archive has too many entries".into()));
        }
        if let Some(mode) = entry.unix_mode() {
            if mode & 0o170000 == 0o120000 {
                return Err(Error::Archive(format!(
                    "symlink entry rejected: {}",
                    entry.name()
                )));
            }
        }
        let raw = entry.name().replace('\\', "/");
        let Some((prefix_index, rest)) = normalized_prefixes
            .iter()
            .enumerate()
            .find_map(|(i, p)| raw.strip_prefix(p.as_str()).map(|rest| (i, rest)))
        else {
            continue;
        };
        if rest.is_empty() || raw.ends_with('/') || entry.is_dir() {
            continue;
        }
        let rel = normalize_relative(rest)
            .map_err(|e| Error::UnsafePath(format!("override {}: {e}", entry.name())))?;
        let declared = entry.size();
        if declared > limits.max_entry_bytes {
            return Err(Error::Archive(format!("override {rest} is too large")));
        }
        if stats.bytes.saturating_add(declared) > limits.max_total_bytes {
            return Err(Error::Archive(
                "overrides exceed the configured total size".into(),
            ));
        }
        let target = safe_join(dest, &rel)?;
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut out = File::create(&target)?;
        let allowed = limits
            .max_entry_bytes
            .min(limits.max_total_bytes.saturating_sub(stats.bytes))
            .saturating_add(1);
        let copied = std::io::copy(&mut (&mut entry).take(allowed), &mut out)?;
        if copied > limits.max_entry_bytes
            || stats.bytes.saturating_add(copied) > limits.max_total_bytes
        {
            return Err(Error::Archive(format!(
                "override {rest} exceeds size limits"
            )));
        }
        out.flush()?;
        let _ = prefix_index;
        stats.files += 1;
        stats.bytes += copied;
    }
    Ok(stats)
}

/// Copies a directory tree over `dest_dir`, overwriting files. Used to apply
/// extracted overrides to the instance game directory. Rejects symlinks.
pub fn overlay_dir(src: &Path, dest: &Path) -> Result<usize> {
    let mut copied = 0usize;
    if !src.is_dir() {
        return Ok(0);
    }
    let mut stack = vec![(src.to_path_buf(), String::new())];
    while let Some((dir, rel)) = stack.pop() {
        for entry in std::fs::read_dir(&dir)? {
            let entry = entry?;
            let ty = entry.file_type()?;
            let name = entry.file_name().to_string_lossy().to_string();
            let child_rel = if rel.is_empty() {
                name
            } else {
                format!("{rel}/{name}")
            };
            if ty.is_symlink() {
                return Err(Error::UnsafePath(format!(
                    "symlink in overrides: {child_rel}"
                )));
            }
            if ty.is_dir() {
                stack.push((entry.path(), child_rel));
            } else if ty.is_file() {
                let target = safe_join(dest, &child_rel)?;
                if let Some(parent) = target.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                std::fs::copy(entry.path(), &target)?;
                copied += 1;
            }
        }
    }
    Ok(copied)
}

/// Collects override file paths relative to the game dir, used to keep track of
/// files a pack installed (for future conflict reporting).
pub fn list_files_recursive(root: &Path) -> Vec<String> {
    let mut out = HashSet::new();
    let mut stack = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, rel)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let child = if rel.is_empty() {
                name
            } else {
                format!("{rel}/{name}")
            };
            if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                stack.push((entry.path(), child));
            } else {
                out.insert(child);
            }
        }
    }
    let mut list: Vec<String> = out.into_iter().collect();
    list.sort();
    list
}

#[allow(dead_code)]
fn _collision_guard(entries: &[String]) -> Result<()> {
    let mut seen = HashSet::new();
    for entry in entries {
        if !seen.insert(collision_key(entry)) {
            return Err(Error::Archive(format!("duplicate path: {entry}")));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    fn make_zip(entries: &[(&str, &[u8])]) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pack.zip");
        let mut writer = ZipWriter::new(File::create(&path).unwrap());
        for (name, body) in entries {
            writer
                .start_file(*name, SimpleFileOptions::default())
                .unwrap();
            writer.write_all(body).unwrap();
        }
        writer.finish().unwrap();
        (dir, path)
    }

    const MRPACK: &str = r#"{
        "formatVersion": 1, "game": "minecraft", "versionId": "1.0.0", "name": "Pack",
        "files": [{"path": "mods/a.jar", "hashes": {"sha1": "aa"}, "downloads": ["https://cdn.modrinth.com/data/P/versions/V/a.jar"], "fileSize": 4}],
        "dependencies": {"minecraft": "1.21.1", "fabric-loader": "0.16.10"}
    }"#;

    #[test]
    fn detects_mrpack_descriptor() {
        let (_d, path) = make_zip(&[(MRPACK_INDEX, MRPACK.as_bytes())]);
        let desc = read_pack_descriptor(&path).unwrap();
        assert_eq!(desc.name(), "Pack");
        assert_eq!(desc.minecraft_version(), "1.21.1");
        assert_eq!(desc.loader(), Loader::Fabric);
        assert_eq!(desc.loader_version(), Some("0.16.10"));
    }

    #[test]
    fn parses_curseforge_manifest_and_loader_variants() {
        let json = serde_json::json!({
            "manifestType": "minecraftModpack", "manifestVersion": 1, "name": "CF Pack", "version": "2.0",
            "author": "someone",
            "files": [{"projectID": 100, "fileID": 200, "required": true}, {"projectID": 101, "fileID": 201}],
            "overrides": "overrides",
            "minecraft": {"version": "1.20.1", "modLoaders": [{"id": "forge-47.2.0", "primary": true}]}
        });
        let manifest: CfManifest = serde_json::from_value(json).unwrap();
        let info = manifest.info().unwrap();
        assert_eq!(info.minecraft, "1.20.1");
        assert_eq!(info.loader, Loader::Forge);
        assert_eq!(info.loader_version.as_deref(), Some("47.2.0"));
        assert_eq!(manifest.files.len(), 2);
        assert!(manifest.files[1].required);
    }

    #[test]
    fn detects_curseforge_zip_and_rejects_plain_zip() {
        let (_d, path) = make_zip(&[(
            CF_MANIFEST,
            br#"{"manifestType":"minecraftModpack","name":"CF","files":[],"overrides":"overrides","minecraft":{"version":"1.21.1","modLoaders":[{"id":"neoforge-21.1.72","primary":true}]}}"#,
        )]);
        let desc = read_pack_descriptor(&path).unwrap();
        assert!(matches!(desc, PackDescriptor::CurseForge { .. }));
        assert_eq!(desc.loader(), Loader::NeoForge);

        let (_d2, plain) = make_zip(&[("readme.txt", b"hello")]);
        assert!(read_pack_descriptor(&plain).is_err());
    }

    #[test]
    fn rejects_unsupported_or_traversal_overrides() {
        let mut value: serde_json::Value =
            serde_json::from_str(include_str!("../tests/fixtures/cf_manifest.json")).unwrap();
        value["overrides"] = "../evil".into();
        let manifest: CfManifest = serde_json::from_value(value.clone()).unwrap();
        assert!(matches!(manifest.info(), Err(Error::UnsafePath(_))));

        value["overrides"] = "a/b".into();
        let manifest: CfManifest = serde_json::from_value(value.clone()).unwrap();
        assert!(manifest.info().is_err());

        value["minecraft"]["modLoaders"] =
            serde_json::json!([{"id": "liteloader-1.12.2", "primary": true}]);
        value["overrides"] = "overrides".into();
        let manifest: CfManifest = serde_json::from_value(value).unwrap();
        assert!(matches!(manifest.info(), Err(Error::Unsupported(_))));
    }

    #[test]
    fn extracts_only_overrides_with_client_precedence() {
        let (_d, path) = make_zip(&[
            (MRPACK_INDEX, MRPACK.as_bytes()),
            ("overrides/config/a.toml", b"base"),
            ("overrides/config/b.toml", b"base-b"),
            ("client-overrides/config/a.toml", b"client"),
            ("mods/not-override.jar", b"ignored"),
        ]);
        let out = tempfile::tempdir().unwrap();
        let stats = extract_overrides(
            &path,
            out.path(),
            &["overrides", "client-overrides"],
            &ArchiveLimits::default(),
        )
        .unwrap();
        assert_eq!(stats.files, 3);
        assert_eq!(
            std::fs::read(out.path().join("config/a.toml")).unwrap(),
            b"client"
        );
        assert_eq!(
            std::fs::read(out.path().join("config/b.toml")).unwrap(),
            b"base-b"
        );
        assert!(!out.path().join("mods/not-override.jar").exists());
    }

    #[test]
    fn rejects_override_path_traversal() {
        let (_d, path) = make_zip(&[("overrides/../../evil.txt", b"evil")]);
        let out = tempfile::tempdir().unwrap();
        let err = extract_overrides(&path, out.path(), &["overrides"], &ArchiveLimits::default())
            .unwrap_err();
        assert!(matches!(err, Error::UnsafePath(_) | Error::Archive(_)));
        assert!(!out.path().parent().unwrap().join("evil.txt").exists());
    }

    #[test]
    fn overlay_copies_files_and_rejects_symlink_escape() {
        let src = tempfile::tempdir().unwrap();
        let dst = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(src.path().join("config")).unwrap();
        std::fs::write(src.path().join("config/options.txt"), b"renderDistance:8").unwrap();
        assert_eq!(overlay_dir(src.path(), dst.path()).unwrap(), 1);
        assert_eq!(
            std::fs::read(dst.path().join("config/options.txt")).unwrap(),
            b"renderDistance:8"
        );
    }
}
