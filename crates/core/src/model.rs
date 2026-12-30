use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

use crate::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Loader {
    Vanilla,
    Fabric,
    Quilt,
    Forge,
    NeoForge,
}

impl Loader {
    pub const ALL: [Loader; 5] = [
        Loader::Vanilla,
        Loader::Fabric,
        Loader::Quilt,
        Loader::Forge,
        Loader::NeoForge,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Vanilla => "vanilla",
            Self::Fabric => "fabric",
            Self::Quilt => "quilt",
            Self::Forge => "forge",
            Self::NeoForge => "neoforge",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Vanilla => "Vanilla",
            Self::Fabric => "Fabric",
            Self::Quilt => "Quilt",
            Self::Forge => "Forge",
            Self::NeoForge => "NeoForge",
        }
    }

    pub fn is_modded(self) -> bool {
        !matches!(self, Self::Vanilla)
    }
}

impl fmt::Display for Loader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Loader {
    type Err = Error;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "vanilla" | "none" => Ok(Self::Vanilla),
            "fabric" => Ok(Self::Fabric),
            "quilt" => Ok(Self::Quilt),
            "forge" => Ok(Self::Forge),
            "neoforge" | "neo_forge" | "neo-forge" => Ok(Self::NeoForge),
            other => Err(Error::invalid(format!("unknown loader: {other}"))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Modrinth,
    #[serde(rename = "curseforge")]
    CurseForge,
    #[serde(rename = "local")]
    Local,
}

impl Provider {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Modrinth => "modrinth",
            Self::CurseForge => "curseforge",
            Self::Local => "local",
        }
    }
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Modrinth => "Modrinth",
            Self::CurseForge => "CurseForge",
            Self::Local => "Local",
        }
    }
}

impl fmt::Display for Provider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Provider {
    type Err = Error;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "modrinth" | "mr" => Ok(Self::Modrinth),
            "curseforge" | "cf" => Ok(Self::CurseForge),
            "local" => Ok(Self::Local),
            other => Err(Error::invalid(format!("unknown provider: {other}"))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ContentKind {
    Mod,
    Modpack,
    ResourcePack,
    Shader,
    Datapack,
    World,
    Unknown,
}

impl ContentKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Mod => "mod",
            Self::Modpack => "modpack",
            Self::ResourcePack => "resourcepack",
            Self::Shader => "shader",
            Self::Datapack => "datapack",
            Self::World => "world",
            Self::Unknown => "unknown",
        }
    }

    pub fn from_loose(value: &str) -> Self {
        match value
            .trim()
            .to_ascii_lowercase()
            .replace(['-', '_'], "")
            .as_str()
        {
            "mod" | "mods" => Self::Mod,
            "modpack" | "modpacks" => Self::Modpack,
            "resourcepack" | "resourcepacks" | "texturepack" => Self::ResourcePack,
            "shader" | "shaders" | "shaderpack" => Self::Shader,
            "datapack" | "datapacks" => Self::Datapack,
            "world" | "worlds" | "save" => Self::World,
            _ => Self::Unknown,
        }
    }

    /// Directory inside the instance game dir where this content lives.
    pub fn folder(self) -> Option<&'static str> {
        match self {
            Self::Mod => Some("mods"),
            Self::ResourcePack => Some("resourcepacks"),
            Self::Shader => Some("shaderpacks"),
            Self::Datapack => Some("datapacks"),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AccountKind {
    Microsoft,
    Offline,
}

impl AccountKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Microsoft => "microsoft",
            Self::Offline => "offline",
        }
    }
    pub fn parse(value: &str) -> Self {
        if value.eq_ignore_ascii_case("microsoft") {
            Self::Microsoft
        } else {
            Self::Offline
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstanceRecord {
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
    pub mc_version: String,
    pub loader: Loader,
    pub loader_version: Option<String>,
    pub java_path: Option<String>,
    pub min_memory_mb: u32,
    pub max_memory_mb: u32,
    pub jvm_args: Vec<String>,
    pub group_name: Option<String>,
    pub tags: Vec<String>,
    pub created_at: i64,
    pub last_played_at: Option<i64>,
    pub total_play_ms: i64,
    pub notes: Option<String>,
}

impl InstanceRecord {
    pub fn new(name: impl Into<String>, mc_version: impl Into<String>, loader: Loader) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            name: name.into(),
            icon: None,
            mc_version: mc_version.into(),
            loader,
            loader_version: None,
            java_path: None,
            min_memory_mb: 512,
            max_memory_mb: 2048,
            jvm_args: Vec::new(),
            group_name: None,
            tags: Vec::new(),
            created_at: now_millis(),
            last_played_at: None,
            total_play_ms: 0,
            notes: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContentRecord {
    pub id: String,
    pub instance_id: String,
    pub provider: Provider,
    pub project_id: String,
    pub version_id: String,
    pub name: String,
    pub filename: String,
    pub kind: ContentKind,
    pub enabled: bool,
    pub installed_at: i64,
    /// Provider payload used by update/version-switch actions.
    #[serde(default)]
    pub meta: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountRecord {
    pub id: String,
    pub username: String,
    pub uuid: String,
    pub kind: AccountKind,
    pub skin_variant: Option<String>,
    pub active: bool,
    pub created_at: i64,
}

pub const SKIN_TAG_COLORS: [&str; 6] = [
    "#1bd96a", "#4fb4f6", "#c78bfa", "#f7b04a", "#f472b6", "#f26d6d",
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SkinTag {
    pub name: String,
    pub color: String,
}

impl SkinTag {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            color: SKIN_TAG_COLORS[0].to_string(),
        }
    }
}

pub fn parse_skin_tags(raw: &str) -> Vec<SkinTag> {
    if let Ok(tags) = serde_json::from_str::<Vec<SkinTag>>(raw) {
        return tags
            .into_iter()
            .map(|tag| SkinTag {
                name: tag.name,
                color: if SKIN_TAG_COLORS.contains(&tag.color.as_str()) {
                    tag.color
                } else {
                    SKIN_TAG_COLORS[0].to_string()
                },
            })
            .collect();
    }
    serde_json::from_str::<Vec<String>>(raw)
        .map(|names| names.into_iter().map(SkinTag::new).collect())
        .unwrap_or_default()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkinRecord {
    pub id: String,
    pub name: String,
    pub variant: String,
    pub hash: String,
    pub filename: String,
    pub created_at: i64,
    pub tags: Vec<SkinTag>,
}

pub fn now_millis() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loader_and_provider_roundtrip() {
        for loader in Loader::ALL {
            assert_eq!(loader.as_str().parse::<Loader>().unwrap(), loader);
            let json = serde_json::to_string(&loader).unwrap();
            assert_eq!(json, format!("\"{}\"", loader.as_str()));
        }
        assert_eq!(
            "curseforge".parse::<Provider>().unwrap(),
            Provider::CurseForge
        );
        assert!("paper".parse::<Loader>().is_err());
    }

    #[test]
    fn skin_tags_parse_colored_and_legacy_values() {
        assert_eq!(
            parse_skin_tags(r##"[{"name":"winter","color":"#4fb4f6"}]"##),
            vec![SkinTag {
                name: "winter".into(),
                color: "#4fb4f6".into()
            }]
        );
        assert_eq!(
            parse_skin_tags(r#"["pvp","event"]"#),
            vec![SkinTag::new("pvp"), SkinTag::new("event")]
        );
        assert_eq!(
            parse_skin_tags(r##"[{"name":"bad","color":"#000"}]"##),
            vec![SkinTag::new("bad")]
        );
    }

    #[test]
    fn content_kind_loose_parsing() {
        assert_eq!(
            ContentKind::from_loose("resource-pack"),
            ContentKind::ResourcePack
        );
        assert_eq!(ContentKind::from_loose("shaders"), ContentKind::Shader);
        assert_eq!(ContentKind::from_loose("plugin"), ContentKind::Unknown);
    }
}
