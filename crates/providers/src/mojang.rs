use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use verdant_core::net::HttpClient;
use verdant_core::Result;

pub const DEFAULT_MANIFEST_URL: &str =
    "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
pub const RESOURCES_BASE_URL: &str = "https://resources.download.minecraft.net";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VersionManifest {
    pub latest: LatestVersions,
    pub versions: Vec<VersionSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LatestVersions {
    pub release: String,
    pub snapshot: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VersionSummary {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub url: String,
    #[serde(default)]
    pub sha1: Option<String>,
    #[serde(default)]
    pub time: Option<String>,
    #[serde(default)]
    pub release_time: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct VersionJson {
    pub id: String,
    #[serde(rename = "type", default)]
    pub kind: Option<String>,
    #[serde(rename = "mainClass", default)]
    pub main_class: Option<String>,
    #[serde(rename = "inheritsFrom", default)]
    pub inherits_from: Option<String>,
    #[serde(default)]
    pub libraries: Vec<Library>,
    #[serde(default)]
    pub arguments: Option<Arguments>,
    #[serde(rename = "minecraftArguments", default)]
    pub minecraft_arguments: Option<String>,
    #[serde(default)]
    pub downloads: Option<VersionDownloads>,
    #[serde(rename = "assetIndex", default)]
    pub asset_index: Option<AssetIndexRef>,
    #[serde(default)]
    pub assets: Option<String>,
    #[serde(rename = "javaVersion", default)]
    pub java_version: Option<JavaVersion>,
    /// Loader metadata (Fabric/Quilt) may carry extra fields; ignored here.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Arguments {
    #[serde(default)]
    pub game: Vec<Argument>,
    #[serde(default)]
    pub jvm: Vec<Argument>,
}

/// An argument is either a plain string or a conditional object.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Argument {
    Plain(String),
    Conditional {
        rules: Vec<Rule>,
        value: ArgumentValue,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ArgumentValue {
    One(String),
    Many(Vec<String>),
}

impl ArgumentValue {
    pub fn as_slice(&self) -> Vec<&str> {
        match self {
            Self::One(v) => vec![v.as_str()],
            Self::Many(v) => v.iter().map(String::as_str).collect(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Rule {
    pub action: String,
    #[serde(default)]
    pub os: Option<OsRule>,
    #[serde(default)]
    pub features: Option<HashMap<String, bool>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct OsRule {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub arch: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Library {
    pub name: String,
    #[serde(default)]
    pub downloads: Option<LibraryDownloads>,
    /// Legacy natives mapping, e.g. `{ "windows": "natives-windows" }`.
    #[serde(default)]
    pub natives: Option<HashMap<String, String>>,
    #[serde(default)]
    pub rules: Vec<Rule>,
    #[serde(default)]
    pub extract: Option<Extract>,
    /// Maven repository base used by Fabric/Quilt libraries.
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub sha1: Option<String>,
    #[serde(default)]
    pub size: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LibraryDownloads {
    #[serde(default)]
    pub artifact: Option<DownloadArtifact>,
    #[serde(default)]
    pub classifiers: Option<HashMap<String, DownloadArtifact>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct DownloadArtifact {
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub sha1: Option<String>,
    #[serde(default)]
    pub size: Option<u64>,
    #[serde(default)]
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Extract {
    #[serde(default)]
    pub exclude: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct VersionDownloads {
    #[serde(default)]
    pub client: Option<DownloadArtifact>,
    #[serde(default)]
    pub server: Option<DownloadArtifact>,
    #[serde(flatten)]
    pub extra: HashMap<String, DownloadArtifact>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AssetIndexRef {
    pub id: String,
    #[serde(default)]
    pub sha1: Option<String>,
    #[serde(default)]
    pub size: Option<u64>,
    #[serde(rename = "totalSize", default)]
    pub total_size: Option<u64>,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct JavaVersion {
    #[serde(default)]
    pub component: Option<String>,
    #[serde(rename = "majorVersion")]
    pub major_version: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssetIndexFile {
    #[serde(default)]
    pub objects: HashMap<String, AssetObject>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssetObject {
    pub hash: String,
    pub size: u64,
}

/// Runtime facts used to evaluate Mojang's conditional rules.
#[derive(Debug, Clone)]
pub struct RuleContext {
    pub os: &'static str,
    pub arch: &'static str,
    pub os_version: String,
    pub features: HashMap<String, bool>,
}

impl RuleContext {
    pub fn current() -> Self {
        let os = if cfg!(target_os = "windows") {
            "windows"
        } else if cfg!(target_os = "macos") {
            "osx"
        } else {
            "linux"
        };
        let arch = if cfg!(target_arch = "x86_64") {
            "x64"
        } else if cfg!(target_arch = "aarch64") {
            "arm64"
        } else {
            "x86"
        };
        Self {
            os,
            arch,
            os_version: String::new(),
            features: HashMap::new(),
        }
    }

    pub fn with_feature(mut self, name: &str, value: bool) -> Self {
        self.features.insert(name.to_string(), value);
        self
    }
}

impl Rule {
    fn matches(&self, ctx: &RuleContext) -> bool {
        if let Some(os) = &self.os {
            if let Some(name) = &os.name {
                if !name.eq_ignore_ascii_case(ctx.os) {
                    return false;
                }
            }
            if let Some(arch) = &os.arch {
                let normalized = match arch.as_str() {
                    "x86" => "x86",
                    "x64" | "amd64" | "x86_64" => "x64",
                    "arm64" | "aarch64" => "arm64",
                    other => other,
                };
                if normalized != ctx.arch {
                    return false;
                }
            }
            if let Some(version) = &os.version {
                // Mojang uses Java regexes such as `^10\.`; support the common
                // prefix/`^` pattern and plain substring without a regex crate.
                let expected = version.trim_start_matches('^').trim_end_matches("\\.");
                if !expected.is_empty()
                    && !ctx.os_version.starts_with(expected)
                    && !ctx.os_version.contains(expected)
                {
                    return false;
                }
            }
        }
        if let Some(features) = &self.features {
            for (name, expected) in features {
                let actual = ctx.features.get(name).copied().unwrap_or(false);
                if actual != *expected {
                    return false;
                }
            }
        }
        true
    }
}

/// Evaluates Mojang rules in order. No rules means allowed; as soon as any rule
/// exists the initial state is disallowed, and the last matching rule wins.
pub fn rules_allowed(rules: &[Rule], ctx: &RuleContext) -> bool {
    let mut allowed = rules.is_empty();
    for rule in rules {
        if rule.matches(ctx) {
            allowed = rule.action == "allow";
        }
    }
    allowed
}

/// Maps a Maven coordinate (`group:artifact:version[:classifier][@ext]`) to its
/// repository-relative path. Used for Fabric/Quilt libraries that only provide
/// `url` + `name`.
pub fn maven_path(name: &str, classifier: Option<&str>) -> Option<String> {
    let (coordinate, ext) = match name.split_once('@') {
        Some((left, ext)) => (left, ext),
        None => (name, "jar"),
    };
    let parts: Vec<&str> = coordinate.split(':').collect();
    if parts.len() < 3 {
        return None;
    }
    let (group, artifact, version) = (parts[0], parts[1], parts[2]);
    let classifier = classifier.or_else(|| parts.get(3).copied());
    let file = match classifier {
        Some(c) if !c.is_empty() => format!("{artifact}-{version}-{c}.{ext}"),
        _ => format!("{artifact}-{version}.{ext}"),
    };
    Some(format!(
        "{}/{}/{}/{}",
        group.replace('.', "/"),
        artifact,
        version,
        file
    ))
}

/// Mojang version manifest + metadata client.
#[derive(Clone)]
pub struct MojangClient {
    http: HttpClient,
    manifest_url: String,
}

impl MojangClient {
    pub fn new(http: HttpClient) -> Self {
        Self {
            http,
            manifest_url: DEFAULT_MANIFEST_URL.to_string(),
        }
    }

    pub fn with_manifest_url(http: HttpClient, manifest_url: impl Into<String>) -> Self {
        Self {
            http,
            manifest_url: manifest_url.into(),
        }
    }

    pub async fn manifest(&self) -> Result<VersionManifest> {
        self.http.get_json(&self.manifest_url, &[]).await
    }

    pub async fn version_by_url(&self, url: &str) -> Result<VersionJson> {
        self.http.get_json(url, &[]).await
    }

    pub async fn version(&self, id: &str) -> Result<VersionJson> {
        let manifest = self.manifest().await?;
        let summary = manifest
            .versions
            .iter()
            .find(|v| v.id == id)
            .ok_or_else(|| verdant_core::Error::NotFound(format!("Minecraft version {id}")))?;
        self.version_by_url(&summary.url).await
    }

    pub async fn asset_index(&self, url: &str) -> Result<AssetIndexFile> {
        self.http.get_json(url, &[]).await
    }

    pub fn asset_url(hash: &str) -> String {
        format!("{RESOURCES_BASE_URL}/{}/{}", &hash[..2], hash)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule_ctx(os: &'static str, arch: &'static str) -> RuleContext {
        RuleContext {
            os,
            arch,
            os_version: String::new(),
            features: HashMap::new(),
        }
    }

    #[test]
    fn rules_default_allow_and_os_filters() {
        let ctx_win = rule_ctx("windows", "x64");
        let ctx_linux = rule_ctx("linux", "x64");
        assert!(rules_allowed(&[], &ctx_win));

        let windows_only = vec![Rule {
            action: "allow".into(),
            os: Some(OsRule {
                name: Some("windows".into()),
                ..Default::default()
            }),
            features: None,
        }];
        assert!(rules_allowed(&windows_only, &ctx_win));
        assert!(!rules_allowed(&windows_only, &ctx_linux));
    }

    #[test]
    fn deny_overrides_earlier_allow() {
        let rules = vec![
            Rule {
                action: "allow".into(),
                os: None,
                features: None,
            },
            Rule {
                action: "disallow".into(),
                os: Some(OsRule {
                    name: Some("osx".into()),
                    ..Default::default()
                }),
                features: None,
            },
        ];
        assert!(rules_allowed(&rules, &rule_ctx("windows", "x64")));
        assert!(!rules_allowed(&rules, &rule_ctx("osx", "arm64")));
    }

    #[test]
    fn feature_rules_require_matching_feature() {
        let mut features = HashMap::new();
        features.insert("has_custom_resolution".to_string(), true);
        let rule = Rule {
            action: "allow".into(),
            os: None,
            features: Some(features),
        };
        let base = rule_ctx("windows", "x64");
        assert!(!rules_allowed(std::slice::from_ref(&rule), &base));
        assert!(rules_allowed(
            &[rule],
            &base.with_feature("has_custom_resolution", true)
        ));
    }

    #[test]
    fn maven_coordinate_paths() {
        assert_eq!(
            maven_path("net.fabricmc:fabric-loader:0.16.5", None).unwrap(),
            "net/fabricmc/fabric-loader/0.16.5/fabric-loader-0.16.5.jar"
        );
        assert_eq!(
            maven_path("org.lwjgl:lwjgl:3.3.3:natives-windows", None).unwrap(),
            "org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3-natives-windows.jar"
        );
        assert!(maven_path("invalid", None).is_none());
    }

    #[test]
    fn version_json_deserializes_modern_shape() {
        let json = serde_json::json!({
            "id": "1.21.1", "type": "release", "mainClass": "net.minecraft.client.main.Main",
            "arguments": {
                "game": ["--username", "${auth_player_name}", {"rules": [{"action": "allow", "features": {"is_demo_user": true}}], "value": "--demo"}],
                "jvm": ["-Djava.library.path=${natives_directory}", {"rules": [{"action": "allow", "os": {"name": "osx"}}], "value": ["-XstartOnFirstThread"]}]
            },
            "libraries": [{
                "name": "com.mojang:brigadier:1.3.10",
                "downloads": {"artifact": {"path": "com/mojang/brigadier/1.3.10/brigadier-1.3.10.jar", "sha1": "abc", "size": 10, "url": "https://libraries.minecraft.net/x.jar"}}
            }],
            "downloads": {"client": {"url": "https://piston-data.mojang.com/client.jar", "sha1": "def", "size": 100}},
            "assetIndex": {"id": "17", "sha1": "aaa", "size": 10, "totalSize": 100, "url": "https://piston-meta.mojang.com/assets.json"},
            "javaVersion": {"component": "java-runtime-delta", "majorVersion": 21}
        });
        let version: VersionJson = serde_json::from_value(json).unwrap();
        assert_eq!(version.java_version.unwrap().major_version, 21);
        assert_eq!(
            version.main_class.as_deref(),
            Some("net.minecraft.client.main.Main")
        );
        assert_eq!(
            version.libraries[0]
                .downloads
                .as_ref()
                .unwrap()
                .artifact
                .as_ref()
                .unwrap()
                .size,
            Some(10)
        );
        assert_eq!(version.arguments.unwrap().game.len(), 3);
    }
}
