use serde::{Deserialize, Serialize};

use verdant_core::model::{ContentKind, Loader};
use verdant_core::net::HttpClient;
use verdant_core::{Error, Result};

pub const DEFAULT_BASE_URL: &str = "https://api.curseforge.com/v1";
pub const MINECRAFT_GAME_ID: u32 = 432;

#[derive(Debug, Clone, Default)]
pub struct CurseForgeConfig {
    pub api_key: String,
    pub base_url: String,
}

impl CurseForgeConfig {
    /// Configuration comes from explicit config or `CURSEFORGE_API_KEY`.
    pub fn from_env() -> Option<Self> {
        let key = std::env::var("CURSEFORGE_API_KEY").ok()?;
        let key = key.trim().to_string();
        if key.is_empty() {
            return None;
        }
        Some(Self {
            api_key: key,
            base_url: std::env::var("CURSEFORGE_BASE_URL")
                .unwrap_or_else(|_| DEFAULT_BASE_URL.to_string()),
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CfResponse<T> {
    pub data: Option<T>,
    pub pagination: Option<Pagination>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pagination {
    pub index: u32,
    #[serde(rename = "pageSize")]
    pub page_size: u32,
    #[serde(rename = "resultCount")]
    pub result_count: u32,
    #[serde(rename = "totalCount")]
    pub total_count: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CfMod {
    pub id: u64,
    pub name: String,
    pub slug: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub screenshots: Vec<CfScreenshot>,
    #[serde(rename = "classId", default)]
    pub class_id: Option<u32>,
    #[serde(rename = "downloadCount", default)]
    pub download_count: Option<u64>,
    #[serde(default)]
    pub logo: Option<CfLogo>,
    #[serde(rename = "latestFilesIndexes", default)]
    pub latest_files_indexes: Vec<CfLatestFile>,
    #[serde(rename = "allowModDistribution", default)]
    pub allow_mod_distribution: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CfLatestFile {
    #[serde(rename = "gameVersion")]
    pub game_version: String,
    #[serde(rename = "fileId")]
    pub file_id: u64,
    /// The live API returns the loader as a numeric enum (e.g. `6` for
    /// Fabric/NeoForge), older payloads and fixtures use a name string.
    #[serde(
        rename = "modLoader",
        default,
        deserialize_with = "deserialize_loader_field"
    )]
    pub mod_loader: Option<String>,
    #[serde(default)]
    pub filename: Option<String>,
}

fn deserialize_loader_field<'de, D>(
    deserializer: D,
) -> std::result::Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(match value {
        None | Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::String(s)) => Some(s),
        Some(serde_json::Value::Number(n)) => Some(n.to_string()),
        Some(other) => Some(other.to_string()),
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CfScreenshot {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(rename = "thumbnailUrl", default)]
    pub thumbnail_url: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CfLogo {
    #[serde(default)]
    pub url: Option<String>,
    #[serde(rename = "thumbnailUrl", default)]
    pub thumbnail_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CfFile {
    pub id: u64,
    #[serde(rename = "modId")]
    pub mod_id: u64,
    #[serde(rename = "displayName")]
    pub display_name: String,
    #[serde(rename = "fileName")]
    pub file_name: String,
    #[serde(rename = "releaseType")]
    pub release_type: Option<u32>,
    #[serde(rename = "fileStatus")]
    pub file_status: Option<u32>,
    /// Keyed by CurseForge hash algorithm id as a string (`"1"` = SHA-1,
    /// `"2"` = MD5). The live API sends an array of `{value, algo}` objects;
    /// older fixtures use a plain map, so both are accepted.
    #[serde(default, deserialize_with = "deserialize_cf_hashes")]
    pub hashes: std::collections::BTreeMap<String, String>,
    #[serde(rename = "downloadUrl", default)]
    pub download_url: Option<String>,
    #[serde(rename = "fileLength")]
    pub file_length: Option<u64>,
    #[serde(rename = "gameVersions", default)]
    pub game_versions: Vec<String>,
    #[serde(default)]
    pub dependencies: Vec<CfFileRelation>,
    #[serde(rename = "isAvailable", default)]
    pub is_available: Option<bool>,
}

fn deserialize_cf_hashes<'de, D>(
    deserializer: D,
) -> std::result::Result<std::collections::BTreeMap<String, String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::Deserialize as _;
    let value = serde_json::Value::deserialize(deserializer)?;
    let mut out = std::collections::BTreeMap::new();
    match value {
        serde_json::Value::Null => {}
        serde_json::Value::Object(map) => {
            for (key, val) in map {
                if let Some(s) = val.as_str() {
                    out.insert(key, s.to_string());
                } else if !val.is_null() {
                    out.insert(key, val.to_string());
                }
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                let algo = item.get("algo").and_then(|a| {
                    a.as_u64()
                        .map(|n| n.to_string())
                        .or_else(|| a.as_str().map(str::to_string))
                });
                let value = item.get("value").and_then(|v| v.as_str());
                if let (Some(algo), Some(value)) = (algo, value) {
                    out.insert(algo, value.to_string());
                }
            }
        }
        _ => {}
    }
    Ok(out)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CfFileRelation {
    #[serde(rename = "modId")]
    pub mod_id: u64,
    #[serde(rename = "relationType")]
    pub relation_type: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CfModPage {
    pub data: Vec<CfMod>,
    pub pagination: Option<Pagination>,
}

/// Status values in the CurseForge download API.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CfDownloadUrl {
    #[serde(default)]
    pub url: Option<String>,
    #[serde(rename = "manualUrl", default)]
    pub manual_url: Option<String>,
    #[serde(rename = "externalUrl", default)]
    pub external_url: Option<String>,
}

/// Why a CurseForge file cannot be fetched automatically.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum ManualDownload {
    /// Author disabled third-party distribution; the user must open the web page.
    AuthorDisallowed { web_url: String, message: String },
    /// Distribution is restricted to a third-party host.
    External { url: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolvedCfFile {
    pub project_id: u64,
    pub file_id: u64,
    pub filename: String,
    pub url: String,
    pub sha1: Option<String>,
    pub size: Option<u64>,
}

/// The CurseForge adapter. A missing API key is a first-class state: `search`
/// still returns data from fixtures if one is injected, and the live client
/// reports `Unsupported` so the UI can show a clear message.
#[derive(Clone)]
pub struct CurseForgeClient {
    http: HttpClient,
    config: Option<CurseForgeConfig>,
}

impl CurseForgeClient {
    pub fn new(http: HttpClient, config: Option<CurseForgeConfig>) -> Self {
        Self { http, config }
    }

    pub fn from_env(http: HttpClient) -> Self {
        Self::new(http, CurseForgeConfig::from_env())
    }

    pub fn is_configured(&self) -> bool {
        self.config.as_ref().is_some_and(|c| !c.api_key.is_empty())
    }

    /// Base URL in effect when a key is configured.
    pub fn base_url(&self) -> Option<String> {
        self.config
            .as_ref()
            .filter(|c| !c.api_key.is_empty())
            .map(|c| c.base_url.trim_end_matches('/').to_string())
    }

    fn base(&self) -> Result<(&CurseForgeConfig, String)> {
        let config = self
            .config
            .as_ref()
            .filter(|c| !c.api_key.is_empty())
            .ok_or_else(|| {
                Error::Unsupported(
                    "CurseForge API key is not configured. Add a key in Settings → Integrations or set CURSEFORGE_API_KEY.".into(),
                )
            })?;
        let base = config.base_url.trim_end_matches('/').to_string();
        Ok((config, base))
    }

    /// Checks an API key against the live API without reading from (or writing
    /// to) the shared HTTP cache, so "Test connection" always reflects the key
    /// that is configured right now. Sends the smallest possible search query.
    pub async fn validate_key(&self) -> Result<()> {
        let (config, base) = self.base()?;
        let url = format!("{base}/mods/search?gameId={MINECRAFT_GAME_ID}&pageSize=1&index=0");
        let response = self
            .http
            .raw()
            .get(&url)
            .header("x-api-key", &config.api_key)
            .header("accept", "application/json")
            .send()
            .await?;
        let status = response.status();
        let text = response.text().await?;
        if !status.is_success() {
            let detail = text.trim().chars().take(160).collect::<String>();
            return Err(Error::http(format!(
                "CurseForge returned HTTP {}{}",
                status.as_u16(),
                if detail.is_empty() {
                    String::new()
                } else {
                    format!(": {detail}")
                }
            )));
        }
        serde_json::from_str::<CfResponse<Vec<CfMod>>>(&text).map_err(|e| {
            Error::invalid(format!("CurseForge returned an unexpected response: {e}"))
        })?;
        Ok(())
    }

    async fn get_json<T: DeserializeOwned>(&self, url: &str) -> Result<T> {
        let (config, _) = self.base()?;
        // CurseForge authenticates with a raw API key. The shared cache stores
        // only URL + public response, never the key itself.
        self.http
            .get_json(url, &[("x-api-key", config.api_key.as_str())])
            .await
    }

    pub async fn search(
        &self,
        query: &str,
        kind: ContentKind,
        game_version: Option<&str>,
        loader: Option<Loader>,
        index: u32,
        page_size: u32,
    ) -> Result<CfModPage> {
        let (_, base) = self.base()?;
        let mut params: Vec<(&str, String)> = vec![
            ("gameId", MINECRAFT_GAME_ID.to_string()),
            ("searchFilter", query.to_string()),
            ("sortField", "2".into()), // popularity
            ("sortOrder", "desc".into()),
            ("index", index.to_string()),
            ("pageSize", page_size.clamp(1, 50).to_string()),
            ("classId", class_id(kind).to_string()),
        ];
        if let Some(version) = game_version {
            params.push(("gameVersion", version.to_string()));
        }
        if let Some(loader) = loader {
            params.push(("modLoaderType", mod_loader_type(loader).to_string()));
        }
        let qs = url_encode(&params);
        let url = format!("{base}/mods/search?{qs}");
        let payload: CfResponse<Vec<CfMod>> = self.get_json(&url).await?;
        Ok(CfModPage {
            data: payload.data.unwrap_or_default(),
            pagination: payload.pagination,
        })
    }

    pub async fn project(&self, mod_id: u64) -> Result<CfMod> {
        let (_, base) = self.base()?;
        let payload: CfResponse<CfMod> = self.get_json(&format!("{base}/mods/{mod_id}")).await?;
        payload
            .data
            .ok_or_else(|| Error::NotFound(format!("CurseForge project {mod_id}")))
    }

    pub async fn mod_files(
        &self,
        mod_id: u64,
        game_version: Option<&str>,
        loader: Option<Loader>,
    ) -> Result<Vec<CfFile>> {
        let (_, base) = self.base()?;
        let mut params: Vec<(&str, String)> = vec![];
        if let Some(version) = game_version {
            params.push(("gameVersion", version.to_string()));
        }
        if let Some(loader) = loader {
            params.push(("modLoaderType", mod_loader_type(loader).to_string()));
        }
        let qs = url_encode(&params);
        let url = if qs.is_empty() {
            format!("{base}/mods/{mod_id}/files")
        } else {
            format!("{base}/mods/{mod_id}/files?{qs}")
        };
        let payload: CfResponse<Vec<CfFile>> = self.get_json(&url).await?;
        Ok(payload.data.unwrap_or_default())
    }

    pub async fn file(&self, mod_id: u64, file_id: u64) -> Result<CfFile> {
        let (_, base) = self.base()?;
        let url = format!("{base}/mods/{mod_id}/files/{file_id}");
        let payload: CfResponse<CfFile> = self.get_json(&url).await?;
        payload
            .data
            .ok_or_else(|| Error::NotFound(format!("CurseForge file {mod_id}/{file_id}")))
    }

    /// Resolves the actual download URL, distinguishing automatic downloads
    /// from files the user must fetch manually (author-disallowed distribution
    /// or external hosts). See `docs/modrinth-app-ideas.md` for the UX rationale.
    pub async fn resolve_download(
        &self,
        file: &CfFile,
    ) -> Result<std::result::Result<String, ManualDownload>> {
        if let Some(url) = file.download_url.as_deref().filter(|u| !u.is_empty()) {
            return Ok(Ok(url.to_string()));
        }
        let (_, base) = self.base()?;
        // The dedicated endpoint returns `{ "data": "<url>" }` on success and
        // `{ "data": null }` when distribution is restricted. Some compatible
        // proxies return an object with url/manualUrl/externalUrl; both shapes
        // are accepted here.
        let url = format!("{base}/mods/{}/files/{}/download-url", file.mod_id, file.id);
        let web_fallback = || {
            ManualDownload::AuthorDisallowed {
            web_url: format!(
                "https://www.curseforge.com/minecraft/mc-mods/{}/files/{}",
                file.mod_id, file.id
            ),
            message: "The author of this file did not allow third-party distribution. Download it manually in a browser and add it to the instance."
                .into(),
        }
        };
        let payload: CfResponse<serde_json::Value> = match self.get_json(&url).await {
            Ok(payload) => payload,
            Err(Error::NotFound(_)) => return Ok(Err(web_fallback())),
            Err(err) => return Err(err),
        };
        let Some(data) = payload.data else {
            return Ok(Err(web_fallback()));
        };
        if let Some(url) = data.as_str() {
            if url.is_empty() {
                return Ok(Err(web_fallback()));
            }
            return Ok(Ok(url.to_string()));
        }
        let string_field = |key: &str| {
            data.get(key)
                .and_then(serde_json::Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        };
        if let Some(url) = string_field("url") {
            Ok(Ok(url))
        } else if let Some(ext) = string_field("externalUrl") {
            Ok(Err(ManualDownload::External { url: ext }))
        } else if let Some(manual) = string_field("manualUrl") {
            Ok(Err(ManualDownload::AuthorDisallowed {
                web_url: manual,
                message: "This file must be downloaded manually from the author's page.".into(),
            }))
        } else {
            Ok(Err(web_fallback()))
        }
    }
}

fn url_encode(params: &[(&str, String)]) -> String {
    let mut serializer = url::form_urlencoded::Serializer::new(String::new());
    for (key, value) in params {
        serializer.append_pair(key, value);
    }
    serializer.finish()
}

pub fn class_id(kind: ContentKind) -> u32 {
    match kind {
        ContentKind::Mod | ContentKind::Unknown => 6,
        ContentKind::Modpack => 4471,
        ContentKind::ResourcePack => 12,
        ContentKind::Shader => 6552,
        ContentKind::World => 17,
        ContentKind::Datapack => 6,
    }
}

pub fn mod_loader_type(loader: Loader) -> u32 {
    match loader {
        Loader::Vanilla => 0,
        Loader::Forge => 1,
        Loader::NeoForge => 6,
        Loader::Fabric => 4,
        Loader::Quilt => 4,
    }
}

use serde::de::DeserializeOwned;

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use wiremock::matchers::{header, method, path, query_param, query_param_is_missing};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn file_json() -> serde_json::Value {
        serde_json::json!({
            "id": 555, "modId": 42, "displayName": "JEI 1.0", "fileName": "jei.jar",
            "releaseType": 1, "fileStatus": 4, "hashes": {"1": "aaaa", "2": "bbbb"},
            "downloadUrl": null, "fileLength": 2048, "gameVersions": ["1.21.1"],
            "dependencies": [{"modId": 7, "relationType": 3}], "isAvailable": true
        })
    }

    async fn setup(with_key: bool) -> (tempfile::TempDir, MockServer, CurseForgeClient) {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(verdant_core::db::Db::open(&dir.path().join("db.sqlite")).unwrap());
        let http = HttpClient::new(db).unwrap();
        let server = MockServer::start().await;
        let config = with_key.then(|| CurseForgeConfig {
            api_key: "test-key".into(),
            base_url: server.uri(),
        });
        (dir, server, CurseForgeClient::new(http, config))
    }

    #[tokio::test]
    async fn without_key_returns_unsupported() {
        let (_dir, _server, client) = setup(false).await;
        let err = client
            .search("jei", ContentKind::Mod, None, None, 0, 20)
            .await
            .unwrap_err();
        assert!(matches!(err, Error::Unsupported(_)));
        assert!(!client.is_configured());
    }

    #[tokio::test]
    async fn search_sends_key_and_filters() {
        let (_dir, server, client) = setup(true).await;
        Mock::given(method("GET"))
            .and(path("/mods/search"))
            .and(header("x-api-key", "test-key"))
            .and(query_param("gameId", "432"))
            .and(query_param("gameVersion", "1.21.1"))
            .and(query_param("modLoaderType", "4"))
            .and(query_param("classId", "6"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "data": [{
                    "id": 238222, "name": "Just Enough Items", "slug": "jei",
                    "summary": "View Items and Recipes", "classId": 6, "downloadCount": 1000,
                    "logo": {"url": "https://cdn.example.invalid/logo.png", "thumbnailUrl": null},
                    "latestFilesIndexes": [{"gameVersion": "1.21.1", "fileId": 555, "modLoader": "Fabric"}],
                    "allowModDistribution": false
                }],
                "pagination": {"index": 0, "pageSize": 20, "resultCount": 1, "totalCount": 1}
            })))
            .mount(&server)
            .await;
        let page = client
            .search(
                "jei",
                ContentKind::Mod,
                Some("1.21.1"),
                Some(Loader::Fabric),
                0,
                20,
            )
            .await
            .unwrap();
        assert_eq!(page.data.len(), 1);
        assert_eq!(page.data[0].name, "Just Enough Items");
        assert_eq!(page.data[0].allow_mod_distribution, Some(false));
        assert_eq!(page.pagination.unwrap().total_count, 1);
    }

    #[tokio::test]
    async fn latest_files_accept_numeric_and_named_mod_loader() {
        let numeric: CfLatestFile = serde_json::from_value(serde_json::json!({
            "gameVersion": "1.21.1", "fileId": 1, "modLoader": 6
        }))
        .unwrap();
        assert_eq!(numeric.mod_loader.as_deref(), Some("6"));
        let named: CfLatestFile = serde_json::from_value(serde_json::json!({
            "gameVersion": "1.21.1", "fileId": 1, "modLoader": "Fabric"
        }))
        .unwrap();
        assert_eq!(named.mod_loader.as_deref(), Some("Fabric"));
        let missing: CfLatestFile = serde_json::from_value(serde_json::json!({
            "gameVersion": "1.21.1", "fileId": 1
        }))
        .unwrap();
        assert_eq!(missing.mod_loader, None);
    }

    #[test]
    fn file_hashes_accept_live_array_and_fixture_map() {
        let live: CfFile = serde_json::from_value(serde_json::json!({
            "id": 1, "modId": 238222, "displayName": "JEI", "fileName": "jei.jar",
            "hashes": [
                {"value": "657edddc98fa3e387426548d0079aec60a803dbf", "algo": 1},
                {"value": "f8e558c2396a2171e3119846e79cc9f8", "algo": 2}
            ]
        }))
        .unwrap();
        assert_eq!(
            live.hashes.get("1").map(String::as_str),
            Some("657edddc98fa3e387426548d0079aec60a803dbf")
        );
        assert_eq!(
            live.hashes.get("2").map(String::as_str),
            Some("f8e558c2396a2171e3119846e79cc9f8")
        );
        let fixture: CfFile = serde_json::from_value(serde_json::json!({
            "id": 1, "modId": 1, "displayName": "x", "fileName": "x.jar",
            "hashes": {"1": "abc"}
        }))
        .unwrap();
        assert_eq!(fixture.hashes.get("1").map(String::as_str), Some("abc"));
    }

    #[tokio::test]
    async fn file_deserialization_and_direct_download_url() {
        let (_dir, server, client) = setup(true).await;
        let mut payload = file_json();
        payload["downloadUrl"] = "https://edge.forgecdn.net/files/555/jei.jar".into();
        Mock::given(method("GET"))
            .and(path("/mods/42/files/555"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(serde_json::json!({"data": payload})),
            )
            .mount(&server)
            .await;
        let file = client.file(42, 555).await.unwrap();
        assert_eq!(file.file_name, "jei.jar");
        assert_eq!(file.dependencies[0].relation_type, 3);
        let resolved = client.resolve_download(&file).await.unwrap();
        assert_eq!(
            resolved.unwrap(),
            "https://edge.forgecdn.net/files/555/jei.jar"
        );
    }

    #[tokio::test]
    async fn author_disallowed_becomes_manual_download() {
        let (_dir, server, client) = setup(true).await;
        let file: CfFile = serde_json::from_value(file_json()).unwrap();
        Mock::given(method("GET"))
            .and(path("/mods/42/files/555/download-url"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "data": null
            })))
            .mount(&server)
            .await;
        let resolved = client.resolve_download(&file).await.unwrap();
        match resolved {
            Err(ManualDownload::AuthorDisallowed { web_url, .. }) => {
                assert!(web_url.contains("curseforge.com"));
            }
            other => panic!("expected manual download, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn external_host_is_reported_as_external() {
        let (_dir, server, client) = setup(true).await;
        let file: CfFile = serde_json::from_value(file_json()).unwrap();
        Mock::given(method("GET"))
            .and(path("/mods/42/files/555/download-url"))
            .and(query_param_is_missing("unused"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "data": {"url": null, "manualUrl": null, "externalUrl": "https://example.invalid/jei.jar"}
            })))
            .mount(&server)
            .await;
        let resolved = client.resolve_download(&file).await.unwrap();
        assert_eq!(
            resolved,
            Err(ManualDownload::External {
                url: "https://example.invalid/jei.jar".into()
            })
        );
    }

    #[tokio::test]
    async fn download_url_endpoint_accepts_plain_string_data() {
        let (_dir, server, client) = setup(true).await;
        let file: CfFile = serde_json::from_value(file_json()).unwrap();
        Mock::given(method("GET"))
            .and(path("/mods/42/files/555/download-url"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "data": "https://edge.forgecdn.net/files/555/jei.jar"
            })))
            .mount(&server)
            .await;
        let resolved = client.resolve_download(&file).await.unwrap();
        assert_eq!(
            resolved.unwrap(),
            "https://edge.forgecdn.net/files/555/jei.jar"
        );
    }

    #[test]
    fn loader_and_class_mapping() {
        assert_eq!(class_id(ContentKind::Modpack), 4471);
        assert_eq!(mod_loader_type(Loader::Forge), 1);
        assert_eq!(mod_loader_type(Loader::NeoForge), 6);
        assert_eq!(mod_loader_type(Loader::Quilt), 4);
    }

    #[tokio::test]
    async fn validate_key_accepts_a_working_key() {
        let (_dir, server, client) = setup(true).await;
        Mock::given(method("GET"))
            .and(path("/mods/search"))
            .and(header("x-api-key", "test-key"))
            .and(query_param("gameId", "432"))
            .and(query_param("pageSize", "1"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "data": [{"id": 1, "name": "JEI", "slug": "jei"}]
            })))
            .expect(1)
            .mount(&server)
            .await;
        client.validate_key().await.unwrap();
        // The validation request must not populate the shared cache.
        let cached: i64 = {
            let db_path = _dir.path().join("db.sqlite");
            // Same database the test's HttpClient writes to.
            rusqlite::Connection::open(db_path)
                .unwrap()
                .query_row("SELECT COUNT(*) FROM http_cache", [], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(cached, 0);
    }

    #[tokio::test]
    async fn validate_key_reports_rejected_and_missing_keys() {
        let (_dir, server, client) = setup(true).await;
        Mock::given(method("GET"))
            .and(path("/mods/search"))
            .respond_with(ResponseTemplate::new(403).set_body_string("Forbidden"))
            .mount(&server)
            .await;
        let err = client.validate_key().await.unwrap_err().to_string();
        assert!(err.contains("403"), "{err}");

        let (_dir, _server, unconfigured) = setup(false).await;
        let err = unconfigured.validate_key().await.unwrap_err();
        assert!(matches!(err, Error::Unsupported(_)));
    }

    #[tokio::test]
    async fn validate_key_surfaces_unexpected_bodies() {
        let (_dir, server, client) = setup(true).await;
        Mock::given(method("GET"))
            .and(path("/mods/search"))
            .respond_with(ResponseTemplate::new(200).set_body_string("<html>captive portal</html>"))
            .mount(&server)
            .await;
        let err = client.validate_key().await.unwrap_err().to_string();
        assert!(err.contains("unexpected response"), "{err}");
    }
}
