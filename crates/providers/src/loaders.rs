use serde::Deserialize;

use crate::mojang::VersionJson;
use verdant_core::net::HttpClient;
use verdant_core::{Error, Result};

pub const FABRIC_META_URL: &str = "https://meta.fabricmc.net/v2";
pub const QUILT_META_URL: &str = "https://meta.quiltmc.org/v3";

#[derive(Debug, Clone, Deserialize)]
struct FabricLoaderListEntry {
    loader: FabricLoaderInfo,
}

#[derive(Debug, Clone, Deserialize)]
struct FabricLoaderInfo {
    version: String,
    #[serde(default)]
    stable: bool,
}

#[derive(Debug, Clone)]
pub struct LoaderProfile {
    pub loader_version: String,
    pub profile: VersionJson,
}

/// Fabric and Quilt expose ready-to-merge version profiles. The profile
/// `inheritsFrom` vanilla and adds libraries, mainClass and arguments.
#[derive(Clone)]
pub struct LoaderMetaClient {
    http: HttpClient,
    fabric_base: String,
    quilt_base: String,
}

impl LoaderMetaClient {
    pub fn new(http: HttpClient) -> Self {
        Self {
            http,
            fabric_base: FABRIC_META_URL.into(),
            quilt_base: QUILT_META_URL.into(),
        }
    }

    pub fn with_base_urls(
        http: HttpClient,
        fabric_base: impl Into<String>,
        quilt_base: impl Into<String>,
    ) -> Self {
        Self {
            http,
            fabric_base: fabric_base.into().trim_end_matches('/').to_string(),
            quilt_base: quilt_base.into().trim_end_matches('/').to_string(),
        }
    }

    pub async fn fabric_loader_versions(&self, mc_version: &str) -> Result<Vec<String>> {
        let url = format!("{}/versions/loader/{}", self.fabric_base, mc_version);
        let entries: Vec<FabricLoaderListEntry> = self.http.get_json(&url, &[]).await?;
        // Stable loaders first, then newest-first as returned by the API.
        let mut stable: Vec<String> = entries
            .iter()
            .filter(|e| e.loader.stable)
            .map(|e| e.loader.version.clone())
            .collect();
        let rest: Vec<String> = entries
            .into_iter()
            .filter(|e| !e.loader.stable)
            .map(|e| e.loader.version)
            .collect();
        stable.extend(rest);
        Ok(stable)
    }

    pub async fn fabric_profile(
        &self,
        mc_version: &str,
        loader_version: Option<&str>,
    ) -> Result<LoaderProfile> {
        let version = match loader_version {
            Some(v) => v.to_string(),
            None => self
                .fabric_loader_versions(mc_version)
                .await?
                .into_iter()
                .next()
                .ok_or_else(|| {
                    Error::NotFound(format!("no Fabric loaders for Minecraft {mc_version}"))
                })?,
        };
        let url = format!(
            "{}/versions/loader/{mc_version}/{version}/profile/json",
            self.fabric_base
        );
        let profile: VersionJson = self.http.get_json(&url, &[]).await?;
        Ok(LoaderProfile {
            loader_version: version,
            profile,
        })
    }

    pub async fn quilt_loader_versions(&self, mc_version: &str) -> Result<Vec<String>> {
        let url = format!("{}/versions/loader/{}", self.quilt_base, mc_version);
        let entries: Vec<FabricLoaderListEntry> = self.http.get_json(&url, &[]).await?;
        Ok(entries.into_iter().map(|e| e.loader.version).collect())
    }

    pub async fn quilt_profile(
        &self,
        mc_version: &str,
        loader_version: Option<&str>,
    ) -> Result<LoaderProfile> {
        let version = match loader_version {
            Some(v) => v.to_string(),
            None => self
                .quilt_loader_versions(mc_version)
                .await?
                .into_iter()
                .next()
                .ok_or_else(|| {
                    Error::NotFound(format!("no Quilt loaders for Minecraft {mc_version}"))
                })?,
        };
        let url = format!(
            "{}/versions/loader/{mc_version}/{version}/profile/json",
            self.quilt_base
        );
        let profile: VersionJson = self.http.get_json(&url, &[]).await?;
        Ok(LoaderProfile {
            loader_version: version,
            profile,
        })
    }
}

/// Maps an `.mrpack` dependency key to our loader enum.
pub fn loader_from_mrpack_key(key: &str) -> Option<verdant_core::model::Loader> {
    match key {
        "fabric-loader" => Some(verdant_core::model::Loader::Fabric),
        "quilt-loader" => Some(verdant_core::model::Loader::Quilt),
        "forge" => Some(verdant_core::model::Loader::Forge),
        "neoforge" => Some(verdant_core::model::Loader::NeoForge),
        _ => None,
    }
}

/// Maps a Modrinth dependency key back to the `.mrpack` key.
pub fn mrpack_key_for_loader(loader: verdant_core::model::Loader) -> Option<&'static str> {
    use verdant_core::model::Loader;
    match loader {
        Loader::Fabric => Some("fabric-loader"),
        Loader::Quilt => Some("quilt-loader"),
        Loader::Forge => Some("forge"),
        Loader::NeoForge => Some("neoforge"),
        Loader::Vanilla => None,
    }
}

/// Parses the `id` of a CurseForge manifest mod loader, e.g. `fabric-0.16.5`
/// or `neoforge-21.1.72`, into a loader and version.
pub fn parse_curseforge_loader(id: &str) -> Option<(verdant_core::model::Loader, String)> {
    use verdant_core::model::Loader;
    let (prefix, version) = id.split_once('-')?;
    let loader = match prefix.to_ascii_lowercase().as_str() {
        "fabric" => Loader::Fabric,
        "quilt" => Loader::Quilt,
        "forge" => Loader::Forge,
        "neoforge" => Loader::NeoForge,
        _ => return None,
    };
    Some((loader, version.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use verdant_core::db::Db;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    async fn setup() -> (tempfile::TempDir, MockServer, LoaderMetaClient) {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Db::open(&dir.path().join("db.sqlite")).unwrap());
        let http = HttpClient::new(db).unwrap();
        let server = MockServer::start().await;
        let client = LoaderMetaClient::with_base_urls(http, server.uri(), server.uri());
        (dir, server, client)
    }

    #[tokio::test]
    async fn picks_stable_fabric_loader_and_profile() {
        let (_dir, server, client) = setup().await;
        Mock::given(method("GET"))
            .and(path("/versions/loader/1.21.1"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
                {"loader": {"version": "0.17.0-beta.1", "stable": false}},
                {"loader": {"version": "0.16.10", "stable": true}}
            ])))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/versions/loader/1.21.1/0.16.10/profile/json"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "id": "fabric-loader-0.16.10-1.21.1",
                "inheritsFrom": "1.21.1",
                "type": "release",
                "mainClass": "net.fabricmc.loader.impl.launch.knot.KnotClient",
                "arguments": {"game": [], "jvm": ["-DFabricMcEmu= net.minecraft.client.main.Main "]},
                "libraries": [
                    {"name": "net.fabricmc:fabric-loader:0.16.10", "url": "https://maven.fabricmc.net/", "sha1": "abc", "size": 10}
                ]
            })))
            .mount(&server)
            .await;
        let profile = client.fabric_profile("1.21.1", None).await.unwrap();
        assert_eq!(profile.loader_version, "0.16.10");
        assert_eq!(profile.profile.inherits_from.as_deref(), Some("1.21.1"));
        assert!(profile.profile.main_class.unwrap().contains("KnotClient"));
        assert!(client
            .fabric_profile("1.21.1", Some("0.16.10"))
            .await
            .is_ok());
    }

    #[tokio::test]
    async fn missing_loader_is_not_found() {
        let (_dir, server, client) = setup().await;
        Mock::given(method("GET"))
            .and(path("/versions/loader/1.0"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([])))
            .mount(&server)
            .await;
        let err = client.fabric_profile("1.0", None).await.unwrap_err();
        assert!(matches!(err, Error::NotFound(_)));
    }

    #[test]
    fn pack_loader_keys_and_curseforge_ids() {
        use verdant_core::model::Loader;
        assert_eq!(
            loader_from_mrpack_key("fabric-loader"),
            Some(Loader::Fabric)
        );
        assert_eq!(loader_from_mrpack_key("neoforge"), Some(Loader::NeoForge));
        assert_eq!(mrpack_key_for_loader(Loader::Quilt), Some("quilt-loader"));
        assert_eq!(
            parse_curseforge_loader("neoforge-21.1.72"),
            Some((Loader::NeoForge, "21.1.72".into()))
        );
        assert_eq!(
            parse_curseforge_loader("fabric-0.16.5"),
            Some((Loader::Fabric, "0.16.5".into()))
        );
        assert!(parse_curseforge_loader("liteloader-1.12").is_none());
    }
}
