use std::collections::{HashSet, VecDeque};

use serde::{Deserialize, Serialize};
use url::form_urlencoded::Serializer;

use verdant_core::model::{ContentKind, Loader};
use verdant_core::net::HttpClient;
use verdant_core::{Error, Result};

pub const DEFAULT_BASE_URL: &str = "https://api.modrinth.com/v2";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SearchQuery {
    pub query: String,
    pub project_type: Option<ContentKind>,
    pub game_version: Option<String>,
    pub loader: Option<Loader>,
    /// relevance | downloads | follows | newest | updated
    pub index: Option<String>,
    pub offset: u32,
    pub limit: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResults {
    pub hits: Vec<SearchHit>,
    pub offset: u32,
    pub limit: u32,
    pub total_hits: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchHit {
    pub project_id: String,
    pub project_type: String,
    pub slug: String,
    pub author: String,
    pub title: String,
    pub description: String,
    #[serde(default)]
    pub categories: Vec<String>,
    #[serde(default)]
    pub display_categories: Vec<String>,
    #[serde(default)]
    pub versions: Vec<String>,
    pub downloads: u64,
    #[serde(default)]
    pub follows: u64,
    #[serde(default)]
    pub icon_url: Option<String>,
    pub date_modified: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModrinthProject {
    pub id: String,
    pub slug: String,
    pub title: String,
    pub description: String,
    pub project_type: String,
    #[serde(default)]
    pub icon_url: Option<String>,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub gallery: Vec<ModrinthGalleryImage>,
    #[serde(default)]
    pub categories: Vec<String>,
    #[serde(default)]
    pub additional_categories: Vec<String>,
    #[serde(default)]
    pub game_versions: Vec<String>,
    #[serde(default)]
    pub loaders: Vec<String>,
    #[serde(default)]
    pub downloads: u64,
    #[serde(default)]
    pub followers: u64,
    #[serde(default)]
    pub client_side: Option<String>,
    #[serde(default)]
    pub server_side: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModrinthGalleryImage {
    pub url: String,
    #[serde(default)]
    pub featured: bool,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub ordering: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModrinthVersion {
    pub id: String,
    pub project_id: String,
    pub name: String,
    pub version_number: String,
    pub version_type: String,
    #[serde(default)]
    pub game_versions: Vec<String>,
    #[serde(default)]
    pub loaders: Vec<String>,
    #[serde(default)]
    pub dependencies: Vec<Dependency>,
    #[serde(default)]
    pub files: Vec<VersionFile>,
    pub date_published: Option<String>,
    pub downloads: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Dependency {
    #[serde(default)]
    pub version_id: Option<String>,
    #[serde(default)]
    pub project_id: Option<String>,
    /// required | optional | incompatible | embedded
    pub dependency_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VersionFile {
    pub url: String,
    pub filename: String,
    pub primary: bool,
    #[serde(default)]
    pub size: u64,
    pub hashes: FileHashes,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileHashes {
    #[serde(default)]
    pub sha1: Option<String>,
    #[serde(default)]
    pub sha512: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanItem {
    pub project_id: String,
    pub version_id: String,
    pub name: String,
    pub filename: String,
    pub kind: ContentKind,
    pub url: String,
    pub sha1: Option<String>,
    pub sha512: Option<String>,
    pub size: u64,
    pub loader: Option<String>,
    pub mc_version: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct InstallPlan {
    pub items: Vec<PlanItem>,
    /// Non-fatal notes such as skipped optional dependencies.
    pub warnings: Vec<String>,
    /// Incompatibilities discovered while resolving.
    pub conflicts: Vec<String>,
}

#[derive(Clone)]
pub struct ModrinthClient {
    http: HttpClient,
    base_url: String,
}

impl ModrinthClient {
    pub fn new(http: HttpClient) -> Self {
        Self {
            http,
            base_url: DEFAULT_BASE_URL.to_string(),
        }
    }

    pub fn with_base_url(http: HttpClient, base_url: impl Into<String>) -> Self {
        Self {
            http,
            base_url: base_url.into().trim_end_matches('/').to_string(),
        }
    }

    pub fn http(&self) -> &HttpClient {
        &self.http
    }

    fn url(&self, path: &str) -> String {
        format!("{}{}", self.base_url, path)
    }

    fn enc(params: &[(&str, String)]) -> String {
        let mut serializer = Serializer::new(String::new());
        for (key, value) in params {
            serializer.append_pair(key, value);
        }
        serializer.finish()
    }

    fn facets(query: &SearchQuery) -> String {
        let mut facets: Vec<Vec<String>> = Vec::new();
        if let Some(kind) = query.project_type {
            facets.push(vec![format!("project_type:{}", kind.as_str())]);
        }
        if let Some(version) = &query.game_version {
            if !version.is_empty() {
                facets.push(vec![format!("versions:{version}")]);
            }
        }
        if let Some(loader) = query.loader {
            if loader.is_modded() {
                facets.push(vec![format!("categories:{}", loader.as_str())]);
            }
        }
        serde_json::to_string(&facets).unwrap_or_else(|_| "[]".into())
    }

    pub async fn search(&self, query: &SearchQuery) -> Result<SearchResults> {
        let limit = query.limit.clamp(1, 100);
        let params = [
            ("query", query.query.clone()),
            ("facets", Self::facets(query)),
            (
                "index",
                query.index.clone().unwrap_or_else(|| "relevance".into()),
            ),
            ("offset", query.offset.to_string()),
            ("limit", limit.to_string()),
        ];
        let url = format!("{}?{}", self.url("/search"), Self::enc(&params));
        self.http.get_json(&url, &[]).await
    }

    pub async fn project(&self, id_or_slug: &str) -> Result<ModrinthProject> {
        let url = self.url(&format!("/project/{}", encode_segment(id_or_slug)));
        self.http.get_json(&url, &[]).await
    }

    /// Batch-fetches project metadata by id. The launcher uses this to resolve
    /// real icon URLs for installed mods, resource packs and shaders.
    pub async fn projects(&self, ids: &[String]) -> Result<Vec<ModrinthProject>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let encoded = serde_json::to_string(ids)
            .map_err(|err| Error::invalid(format!("could not encode project ids: {err}")))?;
        let url = format!(
            "{}?{}",
            self.url("/projects"),
            Self::enc(&[("ids", encoded)])
        );
        self.http.get_json(&url, &[]).await
    }

    pub async fn version(&self, version_id: &str) -> Result<ModrinthVersion> {
        let url = self.url(&format!("/version/{}", encode_segment(version_id)));
        self.http.get_json(&url, &[]).await
    }

    pub async fn versions(
        &self,
        project_id: &str,
        game_version: Option<&str>,
        loader: Option<Loader>,
    ) -> Result<Vec<ModrinthVersion>> {
        let mut params: Vec<(&str, String)> = Vec::new();
        if let Some(version) = game_version {
            params.push(("game_versions", format!("[\"{version}\"]")));
        }
        if let Some(loader) = loader {
            if loader.is_modded() {
                params.push(("loaders", format!("[\"{}\"]", loader.as_str())));
            }
        }
        let mut url = self.url(&format!("/project/{}/version", encode_segment(project_id)));
        if !params.is_empty() {
            url.push('?');
            url.push_str(&Self::enc(&params));
        }
        self.http.get_json(&url, &[]).await
    }

    /// Resolves Modrinth files by their SHA-1 hashes. Used for `.mrpack`
    /// entries that reference files by hash instead of a direct URL.
    pub async fn files_by_hashes(
        &self,
        hashes: &[String],
        algorithm: &str,
    ) -> Result<std::collections::HashMap<String, VersionFile>> {
        if hashes.is_empty() {
            return Ok(std::collections::HashMap::new());
        }
        let url = self.url("/version_files");
        let response = self
            .http
            .raw()
            .post(&url)
            .json(&serde_json::json!({ "hashes": hashes, "algorithm": algorithm }))
            .send()
            .await?;
        let status = response.status();
        if !status.is_success() {
            return Err(Error::http(format!(
                "POST {url} returned HTTP {}",
                status.as_u16()
            )));
        }
        response.json().await.map_err(Into::into)
    }

    fn pick_primary_file(version: &ModrinthVersion) -> Result<&VersionFile> {
        version
            .files
            .iter()
            .find(|file| file.primary)
            .or_else(|| version.files.first())
            .ok_or_else(|| Error::invalid(format!("version {} has no files", version.id)))
    }

    /// Resolves a Modrinth project (plus all required dependencies) into a
    /// concrete download plan for the given Minecraft version and loader.
    pub async fn plan_project(
        &self,
        project_id: &str,
        kind: ContentKind,
        game_version: &str,
        loader: Loader,
    ) -> Result<InstallPlan> {
        let filter_loader = if loader == Loader::Vanilla {
            None
        } else {
            Some(loader)
        };
        let root_versions = self
            .versions(project_id, Some(game_version), filter_loader)
            .await?;
        let root = root_versions.into_iter().next().ok_or_else(|| {
            Error::NotFound(format!(
                "no compatible versions of {project_id} for Minecraft {game_version} / {loader}"
            ))
        })?;
        let title = self.project(&root.project_id).await.ok().map(|p| p.title);
        self.plan_from_root(root, kind, game_version, loader, title)
            .await
    }

    /// Same as `plan_project`, but pins the root version (used by the inline
    /// version switcher in the UI).
    pub async fn plan_version(
        &self,
        version_id: &str,
        kind: ContentKind,
        game_version: &str,
        loader: Loader,
    ) -> Result<InstallPlan> {
        let root = self.version(version_id).await?;
        let title = self.project(&root.project_id).await.ok().map(|p| p.title);
        self.plan_from_root(root, kind, game_version, loader, title)
            .await
    }

    async fn plan_from_root(
        &self,
        root: ModrinthVersion,
        kind: ContentKind,
        game_version: &str,
        loader: Loader,
        root_title: Option<String>,
    ) -> Result<InstallPlan> {
        let filter_loader = if loader == Loader::Vanilla {
            None
        } else {
            Some(loader)
        };
        let root_project_id = root.project_id.clone();
        let mut plan = InstallPlan::default();
        let mut queue: VecDeque<(ModrinthVersion, ContentKind)> = VecDeque::new();
        queue.push_back((root, kind));
        // project id -> chosen version id, so two dependants agree on one version.
        let mut chosen: std::collections::HashMap<String, String> =
            std::collections::HashMap::new();
        let mut visited_versions: HashSet<String> = HashSet::new();
        let mut conflicts: HashSet<String> = HashSet::new();

        while let Some((version, kind)) = queue.pop_front() {
            if visited_versions.len() >= 128 {
                plan.warnings
                    .push("dependency graph too large; stopped after 128 versions".into());
                break;
            }
            let project_id = version.project_id.clone();
            if let Some(existing) = chosen.get(&project_id) {
                if existing != &version.id {
                    conflicts.insert(format!(
                        "multiple versions selected for project {project_id}: {existing} and {}",
                        version.id
                    ));
                }
                continue;
            }
            if !visited_versions.insert(version.id.clone()) {
                continue;
            }
            chosen.insert(project_id.clone(), version.id.clone());

            for dep in &version.dependencies {
                match dep.dependency_type.as_str() {
                    "required" => {
                        let dep_version = if let Some(version_id) = &dep.version_id {
                            self.version(version_id).await?
                        } else if let Some(dep_project) = &dep.project_id {
                            if chosen.contains_key(dep_project) {
                                continue;
                            }
                            let versions = self
                                .versions(dep_project, Some(game_version), filter_loader)
                                .await?;
                            match versions.into_iter().next() {
                                Some(v) => v,
                                None => {
                                    conflicts.insert(format!(
                                        "required dependency {dep_project} has no version for Minecraft {game_version} / {loader}"
                                    ));
                                    continue;
                                }
                            }
                        } else {
                            continue;
                        };
                        let dep_kind = if kind == ContentKind::Modpack {
                            ContentKind::Mod
                        } else {
                            kind
                        };
                        queue.push_back((dep_version, dep_kind));
                    }
                    "incompatible" => {
                        let target = dep
                            .project_id
                            .clone()
                            .or_else(|| dep.version_id.clone())
                            .unwrap_or_else(|| "unknown".into());
                        conflicts.insert(format!(
                            "{} declares an incompatibility with {target}",
                            version.name
                        ));
                    }
                    "optional" | "embedded" => {}
                    other => {
                        plan.warnings
                            .push(format!("unknown dependency type '{other}' ignored"));
                    }
                }
            }

            let file = Self::pick_primary_file(&version)?;
            let title = if project_id == root_project_id {
                root_title.clone().unwrap_or_else(|| version.name.clone())
            } else {
                version.name.clone()
            };
            plan.items.push(PlanItem {
                project_id,
                version_id: version.id.clone(),
                name: title,
                filename: sanitize_filename(&file.filename)?,
                kind,
                url: file.url.clone(),
                sha1: file.hashes.sha1.clone(),
                sha512: file.hashes.sha512.clone(),
                size: file.size,
                loader: version.loaders.first().cloned(),
                mc_version: version.game_versions.first().cloned(),
            });
        }
        plan.conflicts.extend(conflicts);
        Ok(plan)
    }
}

pub fn encode_segment(value: &str) -> String {
    url::form_urlencoded::byte_serialize(value.as_bytes()).collect()
}

/// Filenames come from remote metadata, so strip directory components and
/// validate the final name. Returns a clear error instead of silently renaming.
pub fn sanitize_filename(raw: &str) -> Result<String> {
    let name = raw.rsplit(['/', '\\']).next().unwrap_or(raw).trim();
    if name.is_empty() || name == "." || name == ".." {
        return Err(Error::invalid(format!("invalid remote filename: {raw}")));
    }
    let validated = verdant_core::path_guard::normalize_relative(name)
        .map_err(|e| Error::invalid(format!("invalid remote filename {raw}: {e}")))?;
    if validated.contains('/') {
        return Err(Error::invalid(format!(
            "remote filename contains a path: {raw}"
        )));
    }
    Ok(validated)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use verdant_core::db::Db;
    use wiremock::matchers::{method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    async fn setup() -> (tempfile::TempDir, ModrinthClient, MockServer) {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Db::open(&dir.path().join("db.sqlite")).unwrap());
        let http = HttpClient::new(db).unwrap();
        let server = MockServer::start().await;
        let client = ModrinthClient::with_base_url(http, server.uri());
        (dir, client, server)
    }

    fn version_json(
        id: &str,
        project: &str,
        name: &str,
        deps: serde_json::Value,
    ) -> serde_json::Value {
        serde_json::json!({
            "id": id,
            "project_id": project,
            "name": name,
            "version_number": "1.0.0",
            "version_type": "release",
            "game_versions": ["1.21.1"],
            "loaders": ["fabric"],
            "dependencies": deps,
            "files": [{
                "url": format!("https://cdn.example.invalid/{id}.jar"),
                "filename": format!("{name}.jar"),
                "primary": true,
                "size": 123,
                "hashes": {"sha1": "a".repeat(40), "sha512": "b".repeat(128)}
            }],
            "date_published": "2026-01-01T00:00:00Z",
            "downloads": 10
        })
    }

    #[tokio::test]
    async fn search_builds_facets_and_deserializes_hits() {
        let (_dir, client, server) = setup().await;
        Mock::given(method("GET"))
            .and(path("/search"))
            .and(query_param("query", "sodium"))
            .and(query_param("limit", "20"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "hits": [{
                    "project_id": "AANobbMI", "project_type": "mod", "slug": "sodium",
                    "author": "jellysquid3", "title": "Sodium", "description": "Rendering engine",
                    "categories": ["fabric", "optimization"], "display_categories": ["optimization"],
                    "versions": ["1.21.1"], "downloads": 100000, "follows": 5000,
                    "icon_url": "https://cdn.example.invalid/icon.png",
                    "date_modified": "2026-01-01T00:00:00Z"
                }],
                "offset": 0, "limit": 20, "total_hits": 1
            })))
            .mount(&server)
            .await;
        let results = client
            .search(&SearchQuery {
                query: "sodium".into(),
                project_type: Some(ContentKind::Mod),
                game_version: Some("1.21.1".into()),
                loader: Some(Loader::Fabric),
                index: Some("downloads".into()),
                offset: 0,
                limit: 20,
            })
            .await
            .unwrap();
        assert_eq!(results.total_hits, 1);
        assert_eq!(results.hits[0].title, "Sodium");
        let requests = server.received_requests().await.unwrap();
        let query = requests[0].url.query().unwrap();
        assert!(query.contains("facets="), "{query}");
        assert!(query.contains("project_type"), "{query}");
    }

    #[tokio::test]
    async fn plan_resolves_required_dependencies_and_skips_optional() {
        let (_dir, client, server) = setup().await;
        Mock::given(method("GET"))
            .and(path("/project/root/version"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
                version_json("v-root", "root", "RootMod", serde_json::json!([
                    {"version_id": null, "project_id": "dep-req", "dependency_type": "required"},
                    {"version_id": null, "project_id": "dep-opt", "dependency_type": "optional"}
                ]))
            ])))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/project/dep-req/version"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
                version_json(
                    "v-dep",
                    "dep-req",
                    "RequiredDep",
                    serde_json::json!([
                        {"version_id": "v-root", "project_id": null, "dependency_type": "required"}
                    ])
                )
            ])))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/project/root"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "id": "root", "slug": "root", "title": "Root Mod", "description": "d",
                "project_type": "mod", "icon_url": null, "categories": [], "additional_categories": [],
                "game_versions": ["1.21.1"], "loaders": ["fabric"], "downloads": 10, "followers": 1
            })))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/version/v-root"))
            .respond_with(ResponseTemplate::new(200).set_body_json(version_json(
                "v-root",
                "root",
                "RootMod",
                serde_json::json!([]),
            )))
            .mount(&server)
            .await;

        let plan = client
            .plan_project("root", ContentKind::Mod, "1.21.1", Loader::Fabric)
            .await
            .unwrap();
        assert_eq!(plan.items.len(), 2);
        assert_eq!(plan.items[0].name, "Root Mod");
        assert_eq!(plan.items[1].project_id, "dep-req");
        assert_eq!(plan.items[1].kind, ContentKind::Mod);
        assert!(plan.conflicts.is_empty());
        // The cycle back to v-root must not add it twice.
        assert_eq!(
            plan.items
                .iter()
                .filter(|i| i.version_id == "v-root")
                .count(),
            1
        );
    }

    #[tokio::test]
    async fn plan_reports_conflicts_and_missing_compatible_version() {
        let (_dir, client, server) = setup().await;
        Mock::given(method("GET"))
            .and(path("/project/root/version"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
                version_json("v-root", "root", "RootMod", serde_json::json!([
                    {"version_id": "v-other", "project_id": "common", "dependency_type": "required"},
                    {"version_id": null, "project_id": "missing", "dependency_type": "required"},
                    {"version_id": null, "project_id": "enemy", "dependency_type": "incompatible"}
                ]))
            ])))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/version/v-other"))
            .respond_with(ResponseTemplate::new(200).set_body_json(version_json(
                "v-other",
                "common",
                "Common",
                serde_json::json!([]),
            )))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/project/missing/version"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([])))
            .mount(&server)
            .await;
        let plan = client
            .plan_project("root", ContentKind::Mod, "1.21.1", Loader::Fabric)
            .await
            .unwrap();
        assert_eq!(plan.items.len(), 2);
        assert_eq!(plan.conflicts.len(), 2);
        assert!(plan.conflicts.iter().any(|c| c.contains("missing")));
        assert!(plan.conflicts.iter().any(|c| c.contains("enemy")));
    }

    #[tokio::test]
    async fn no_compatible_version_is_not_found() {
        let (_dir, client, server) = setup().await;
        Mock::given(method("GET"))
            .and(path("/project/oldmod/version"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([])))
            .mount(&server)
            .await;
        let err = client
            .plan_project("oldmod", ContentKind::Mod, "1.21.1", Loader::NeoForge)
            .await
            .unwrap_err();
        assert!(matches!(err, Error::NotFound(_)));
    }

    #[test]
    fn remote_filename_sanitization() {
        assert_eq!(sanitize_filename("sodium.jar").unwrap(), "sodium.jar");
        assert_eq!(sanitize_filename("../../evil.jar").unwrap(), "evil.jar");
        assert!(sanitize_filename("..").is_err());
        assert_eq!(sanitize_filename("folder/sub/mod.jar").unwrap(), "mod.jar");
        assert!(sanitize_filename("CON.jar").is_err());
    }
}
