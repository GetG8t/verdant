use serde::{Deserialize, Serialize};
use serde_json::Value;

use verdant_core::model::ContentKind;
use verdant_core::{Error, Result};

const MODRINTH_TYPES: &str = "mod,modpack,resourcepack,shader";
const MRPACK_FORMAT: &str = "minecraft";

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct MrpackFile {
    pub path: String,
    /// Hashes keyed by algorithm name (`sha1`, `sha512`); only sha1/sha512 supported.
    #[serde(default)]
    pub hashes: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    pub env: Option<FileEnv>,
    /// Present for files hosted on Modrinth: `[{ "id": "...", "project_id": "...", "version_id": "..." }]`
    #[serde(default)]
    pub downloads: Vec<String>,
    /// Present for externally hosted files.
    #[serde(rename = "fileSize", default)]
    pub file_size: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FileEnv {
    #[serde(default)]
    pub client: Option<String>,
    #[serde(default)]
    pub server: Option<String>,
}

impl FileEnv {
    pub fn required_on_client(&self) -> bool {
        !matches!(self.client.as_deref(), Some("unsupported"))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MrpackManifest {
    #[serde(
        rename = "formatVersion",
        alias = "format",
        deserialize_with = "string_or_int"
    )]
    pub format: String,
    pub game: String,
    #[serde(rename = "versionId")]
    pub version_id: String,
    pub name: String,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub files: Vec<MrpackFile>,
    pub dependencies: std::collections::BTreeMap<String, String>,
}

impl MrpackManifest {
    pub fn mc_version(&self) -> Option<&str> {
        self.dependencies.get("minecraft").map(String::as_str)
    }
    pub fn loader_dependency(&self) -> Option<(&str, &str)> {
        for key in ["fabric-loader", "quilt-loader", "neoforge", "forge"] {
            if let Some(version) = self.dependencies.get(key) {
                return Some((key, version.as_str()));
            }
        }
        None
    }
}

/// A file the pack wants that we cannot download ourselves. The UI surfaces
/// these with a button that opens the URL in the browser, mirroring Modrinth
/// App's handling of non-Modrinth/CurseForge hosts.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct UnresolvedFile {
    pub path: String,
    pub url: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MrpackSource {
    Modrinth {
        download_url: String,
        size: Option<u64>,
    },
    External {
        url: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ResolvedPackFile {
    pub path: String,
    pub sha1: Option<String>,
    pub sha512: Option<String>,
    pub size: Option<u64>,
    pub source: MrpackSource,
}

/// Mirrors the Modrinth hash endpoint payload: `{ "files": [{ "url": ..., "hashes": {...}, "size": ... }] }`.
#[derive(Debug, Clone, Deserialize)]
pub struct ModrinthHashLookup {
    #[serde(default)]
    pub files: Vec<ModrinthHashHit>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ModrinthHashHit {
    pub url: String,
    pub hashes: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    pub size: Option<u64>,
    #[serde(default)]
    pub filename: Option<String>,
}

/// What a resolved pack declares for the loader.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PackDependencies {
    pub minecraft: String,
    pub loader_key: Option<String>,
    pub loader_version: Option<String>,
}

/// `.mrpack` writes `formatVersion` as the integer `1`, while some tools emit
/// `"1"`. Accept both and normalize to a string for validation.
fn string_or_int<'de, D>(deserializer: D) -> std::result::Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum StringOrInt {
        Int(u64),
        Str(String),
    }
    Ok(match StringOrInt::deserialize(deserializer)? {
        StringOrInt::Int(v) => v.to_string(),
        StringOrInt::Str(v) => v,
    })
}

/// Validates a parsed manifest before any network or disk work is done.
pub fn validate_manifest(manifest: &MrpackManifest) -> Result<PackDependencies> {
    if manifest.game != MRPACK_FORMAT {
        return Err(Error::invalid(format!(
            "unsupported mrpack game: {}",
            manifest.game
        )));
    }
    if manifest.format != "1" {
        return Err(Error::Unsupported(format!(
            "mrpack format {} is not supported (expected 1)",
            manifest.format
        )));
    }
    if manifest.name.trim().is_empty() || manifest.version_id.trim().is_empty() {
        return Err(Error::invalid(
            "mrpack name and version_id must not be empty",
        ));
    }
    let minecraft = manifest
        .mc_version()
        .ok_or_else(|| Error::invalid("mrpack manifest has no minecraft dependency"))?
        .to_string();
    let loader = manifest.loader_dependency();
    if let Some((key, version)) = loader {
        let supported = ["fabric-loader", "quilt-loader", "neoforge", "forge"];
        if !supported.contains(&key) || version.trim().is_empty() {
            return Err(Error::invalid(format!(
                "invalid loader dependency {key}={version}"
            )));
        }
    }
    // Validate every path up front so a malicious pack fails fast.
    for file in &manifest.files {
        verdant_core::path_guard::normalize_relative(&file.path)?;
    }
    Ok(PackDependencies {
        minecraft,
        loader_key: loader.map(|(k, _)| k.to_string()),
        loader_version: loader.map(|(_, v)| v.to_string()),
    })
}

/// Classifies a pack file and produces the CDN URL when the file is hosted on
/// Modrinth. Modrinth CDN URLs are `cdn.modrinth.com/data/{project}/versions/{version}/{filename}`;
/// a bare download tag (not a full URL) is resolved by the caller after lookup.
pub fn classify_pack_file(file: &MrpackFile) -> (Option<String>, Option<String>) {
    match file.downloads.as_slice() {
        [single] if !single.contains("://") => (Some(single.clone()), None),
        [single] => (None, Some(single.clone())),
        _ => (None, None),
    }
}

/// Builds the CDN URL from a Modrinth version hash lookup search result.
pub fn modrinth_cdn_url(project_id: &str, version_id: &str, filename: &str) -> String {
    format!("https://cdn.modrinth.com/data/{project_id}/versions/{version_id}/{filename}")
}

/// Extracts (project_id, version_id) from a Modrinth download URL, if it is one.
pub fn parse_modrinth_download_url(url: &str) -> Option<(String, String)> {
    let parsed = url::Url::parse(url).ok()?;
    if !parsed
        .host_str()
        .is_some_and(|h| h.eq_ignore_ascii_case("cdn.modrinth.com"))
    {
        return None;
    }
    let segments: Vec<&str> = parsed.path_segments()?.collect();
    // data/{project}/versions/{version}/{file}
    if segments.len() >= 5 && segments[0] == "data" && segments[2] == "versions" {
        Some((segments[1].to_string(), segments[3].to_string()))
    } else {
        None
    }
}

/// CurseForge packs store project/file ids in `downloads`, which a launcher
/// resolves through the CurseForge API. Here we classify entry values.
pub fn is_curseforge_id_entry(entry: &Value) -> Option<(u64, u64)> {
    let project = entry.get("projectID").and_then(Value::as_u64)?;
    let file = entry.get("fileID").and_then(Value::as_u64)?;
    Some((project, file))
}

/// Maps a pack file extension to a content kind, used for instance content
/// bookkeeping and for choosing the target directory of overrides.
pub fn kind_from_path(path: &str) -> ContentKind {
    let lower = path.to_ascii_lowercase();
    if lower.starts_with("mods/") {
        ContentKind::Mod
    } else if lower.starts_with("resourcepacks/") {
        ContentKind::ResourcePack
    } else if lower.starts_with("shaderpacks/") {
        ContentKind::Shader
    } else if lower.starts_with("datapacks/") {
        ContentKind::Datapack
    } else {
        ContentKind::Unknown
    }
}

pub fn project_type_from_mrpack(manifest: &MrpackManifest) -> &'static str {
    let _ = manifest;
    MODRINTH_TYPES
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest_json() -> Value {
        serde_json::json!({
            "formatVersion": 1,
            "game": "minecraft",
            "versionId": "1.2.0",
            "name": "Test Pack",
            "summary": "A pack",
            "files": [
                {
                    "path": "mods/sodium.jar",
                    "hashes": {"sha1": "a".repeat(40), "sha512": "b".repeat(128)},
                    "env": {"client": "required", "server": "unsupported"},
                    "downloads": ["https://cdn.modrinth.com/data/AANobbMI/versions/abc/sodium.jar"],
                    "fileSize": 100
                },
                {
                    "path": "mods/servertool.jar",
                    "hashes": {"sha1": "c".repeat(40)},
                    "env": {"client": "unsupported", "server": "required"},
                    "downloads": ["https://cdn.modrinth.com/data/Tool/versions/xyz/servertool.jar"],
                    "fileSize": 50
                }
            ],
            "dependencies": {
                "minecraft": "1.21.1",
                "fabric-loader": "0.16.5"
            }
        })
    }

    #[test]
    fn parses_real_mrpack_shape() {
        let manifest: MrpackManifest = serde_json::from_value(manifest_json()).unwrap();
        let deps = validate_manifest(&manifest).unwrap();
        assert_eq!(deps.minecraft, "1.21.1");
        assert_eq!(deps.loader_key.as_deref(), Some("fabric-loader"));
        assert_eq!(deps.loader_version.as_deref(), Some("0.16.5"));
        assert!(manifest.files[0].env.as_ref().unwrap().required_on_client());
        assert!(!manifest.files[1].env.as_ref().unwrap().required_on_client());
    }

    #[test]
    fn rejects_unsupported_game_or_format() {
        let mut value = manifest_json();
        value["game"] = "terraria".into();
        let manifest: MrpackManifest = serde_json::from_value(value).unwrap();
        assert!(validate_manifest(&manifest).is_err());

        let mut value = manifest_json();
        value["formatVersion"] = 2.into();
        let manifest: MrpackManifest = serde_json::from_value(value).unwrap();
        assert!(matches!(
            validate_manifest(&manifest),
            Err(Error::Unsupported(_))
        ));
    }

    #[test]
    fn rejects_unsafe_paths_in_manifest() {
        let mut value = manifest_json();
        value["files"][0]["path"] = "../evil.jar".into();
        let manifest: MrpackManifest = serde_json::from_value(value).unwrap();
        assert!(matches!(
            validate_manifest(&manifest),
            Err(Error::UnsafePath(_))
        ));
    }

    #[test]
    fn missing_minecraft_dependency_is_rejected() {
        let mut value = manifest_json();
        value["dependencies"] = serde_json::json!({"fabric-loader": "0.16.5"});
        let manifest: MrpackManifest = serde_json::from_value(value).unwrap();
        assert!(validate_manifest(&manifest).is_err());
    }

    #[test]
    fn modrinth_cdn_urls_roundtrip() {
        let url = modrinth_cdn_url("AANobbMI", "abc123", "sodium.jar");
        assert_eq!(
            parse_modrinth_download_url(&url),
            Some(("AANobbMI".into(), "abc123".into()))
        );
        assert_eq!(
            parse_modrinth_download_url("https://example.com/sodium.jar"),
            None
        );
    }

    #[test]
    fn classifies_downloads_entries() {
        let file = MrpackFile {
            path: "mods/a.jar".into(),
            hashes: Default::default(),
            env: None,
            downloads: vec!["AANobbMI".into()],
            file_size: None,
        };
        assert_eq!(classify_pack_file(&file).0.as_deref(), Some("AANobbMI"));
        let url = "https://cdn.modrinth.com/data/AANobbMI/versions/abc/a.jar";
        assert_eq!(
            classify_pack_file(&MrpackFile {
                downloads: vec![url.into()],
                ..file.clone()
            })
            .1
            .as_deref(),
            Some(url)
        );
    }

    #[test]
    fn kind_detection() {
        assert_eq!(kind_from_path("mods/a.jar"), ContentKind::Mod);
        assert_eq!(kind_from_path("config/a.toml"), ContentKind::Unknown);
    }

    #[test]
    fn curseforge_id_entries() {
        let value = serde_json::json!({"projectID": 7, "fileID": 99, "required": true});
        assert_eq!(is_curseforge_id_entry(&value), Some((7, 99)));
        assert_eq!(
            is_curseforge_id_entry(&serde_json::json!({"downloadUrl": "x"})),
            None
        );
    }
}
