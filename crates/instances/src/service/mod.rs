//! High-level launcher service composing storage, providers, downloads and
//! process supervision. Every UI command and CLI flow goes through here.

mod catalog_packs;
pub mod content;
pub mod helpers;
pub mod migration;
pub mod report;
pub mod instances;
pub mod launch;
pub mod prepare;
pub mod versions;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use serde::Serialize;
use tokio::sync::{oneshot, Mutex as AsyncMutex};
use tokio::task::JoinHandle;

use verdant_core::cas::{ContentStore, Downloader};
use verdant_core::config::Paths;
use verdant_core::db::Db;
use verdant_core::jobs::JobRegistry;
use verdant_core::model::{now_millis, AccountKind, AccountRecord, Loader, SkinRecord, SkinTag};
use verdant_core::net::HttpClient;
use verdant_core::{Error, Result};
use verdant_providers::auth::{
    await_loopback_code, generate_pkce, offline_uuid, DeviceCodeResponse, DevicePoll,
    MicrosoftAuth, MinecraftSession, TokenResponse, BROWSER_LOGIN_TIMEOUT_SECS,
};
use verdant_providers::curseforge::CurseForgeClient;
use verdant_providers::java::AdoptiumClient;
use verdant_providers::loaders::LoaderMetaClient;
use verdant_providers::modrinth::ModrinthClient;
use verdant_providers::mojang::MojangClient;
use verdant_providers::skins::{Cape, SkinApi, SkinStore};

use self::helpers::format_uuid;
use crate::process::LogHub;

fn is_expired_mc_token(err: &Error) -> bool {
    matches!(err, Error::Http(message) if message.contains("access token expired"))
}
use crate::store::InstanceStore;

pub use helpers::{
    CfPackRequest, ConflictItem, ConflictReport, HealthReport, InstallOutcome, IntegrationTest,
    IntegrationsConfig, ManualDownload, PreparedProfile, ServiceConfig,
};

#[derive(Debug, Clone, Serialize)]
pub struct ScreenshotRecord {
    pub instance_id: String,
    pub instance_name: String,
    pub filename: String,
    pub path: String,
    pub taken_at: i64,
    pub size: u64,
}

fn safe_screenshot_filename(filename: &str) -> Result<&str> {
    let lower = filename.to_ascii_lowercase();
    let allowed_extension = [".png", ".jpg", ".jpeg", ".webp", ".gif"]
        .iter()
        .any(|ext| lower.ends_with(ext));
    if filename.is_empty()
        || filename == "."
        || filename == ".."
        || filename.contains(['/', '\\', '\0'])
        || !allowed_extension
    {
        return Err(Error::InvalidInput("Invalid screenshot filename".into()));
    }
    Ok(filename)
}

#[derive(Clone)]
struct CachedMinecraftSession {
    session: MinecraftSession,
    expires_at: Instant,
}

pub struct LauncherService {
    pub paths: Paths,
    pub db: Arc<Db>,
    pub http: HttpClient,
    pub store: InstanceStore,
    pub modrinth: ModrinthClient,
    /// CurseForge client for the currently effective key. Use
    /// [`LauncherService::curseforge`] to get a snapshot; it is rebuilt when
    /// the key is changed in Settings.
    curseforge: RwLock<CurseForgeClient>,
    pub mojang: MojangClient,
    pub loaders: LoaderMetaClient,
    pub adoptium: AdoptiumClient,
    pub skins: SkinStore,
    pub skin_api: SkinApi,
    /// Microsoft auth client for the currently effective client id. Use
    /// [`LauncherService::auth`] to get a snapshot.
    auth: RwLock<Option<MicrosoftAuth>>,
    pub cas: ContentStore,
    pub downloader: Downloader,
    pub logs: Arc<LogHub>,
    pub jobs: Arc<JobRegistry>,
    pub resources_base_url: String,
    pub config: ServiceConfig,
    // Integration state: environment values (immutable) plus saved values.
    curseforge_env: Option<verdant_providers::curseforge::CurseForgeConfig>,
    curseforge_saved: RwLock<Option<String>>,
    microsoft_env_client_id: Option<String>,
    microsoft_saved_client_id: RwLock<Option<String>>,
    microsoft_bundled_client_id: Option<String>,
    keyring_service: String,
    setup_locks: Mutex<HashMap<String, Arc<AsyncMutex<()>>>>,
    catalog_pack_lock: AsyncMutex<()>,
    pending_login: Mutex<Option<PendingLogin>>,
    login_poll: AsyncMutex<()>,
    mc_sessions: Mutex<HashMap<String, CachedMinecraftSession>>,
}

impl LauncherService {
    pub fn new(paths: Paths, config: ServiceConfig) -> Result<Self> {
        paths.ensure()?;
        let db = Arc::new(Db::open(&paths.db_path)?);
        let http = HttpClient::new(db.clone())?;
        let downloader = Downloader::new(http.raw().clone(), 24, 16);
        let modrinth = match config.modrinth_base_url.clone() {
            Some(base) => ModrinthClient::with_base_url(http.clone(), base),
            None => ModrinthClient::new(http.clone()),
        };
        let store = InstanceStore::new(paths.clone(), db.clone());
        // A launcher that was closed or crashed while a game was running leaves
        // its play session open. Close it now using the last launch-log write as
        // the end time so playtime is not lost and no session looks "running"
        // forever.
        if let Err(err) = store.reconcile_orphaned_sessions_blocking() {
            tracing::warn!(%err, "could not reconcile orphaned play sessions");
        }
        // Credentials saved from the Settings page are loaded underneath the
        // environment configuration. Keyring errors (e.g. a headless Linux
        // session without Secret Service) must not prevent the launcher from
        // starting; the environment variables still work in that case.
        let keyring_service = config
            .keyring_service
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| helpers::DEFAULT_KEYRING_SERVICE.to_string());
        let mut saved_cf_key: Option<String> = None;
        let mut saved_client_id: Option<String> = None;
        if config.load_saved_credentials {
            match helpers::load_credential(&keyring_service, helpers::CURSEFORGE_KEY_ENTRY) {
                Ok(value) => {
                    saved_cf_key = value
                        .map(|key| key.trim().to_string())
                        .filter(|key| !key.is_empty());
                }
                Err(err) => {
                    tracing::warn!(%err, "could not read saved CurseForge key from OS keyring");
                }
            }
            match store.setting_blocking(helpers::MICROSOFT_CLIENT_SETTING) {
                Ok(value) => {
                    saved_client_id = value
                        .map(|id| id.trim().to_string())
                        .filter(|id| !id.is_empty());
                }
                Err(err) => {
                    tracing::warn!(%err, "could not read saved Microsoft client id");
                }
            }
        }
        // Kept even when the key is empty: tests set only the base URL here so
        // a key saved from Settings is checked against the mock server.
        let curseforge_env = config.curseforge.clone();
        let curseforge = CurseForgeClient::new(
            http.clone(),
            helpers::effective_curseforge_config(curseforge_env.as_ref(), saved_cf_key.as_deref()),
        );
        let microsoft_env_client_id = config
            .microsoft_client_id
            .clone()
            .map(|id| id.trim().to_string())
            .filter(|id| !id.is_empty());
        let mojang = match config.mojang_manifest_url.clone() {
            Some(url) => MojangClient::with_manifest_url(http.clone(), url),
            None => MojangClient::new(http.clone()),
        };
        let loaders = match (
            config.fabric_meta_url.clone(),
            config.quilt_meta_url.clone(),
        ) {
            (None, None) => LoaderMetaClient::new(http.clone()),
            (fabric, quilt) => LoaderMetaClient::with_base_urls(
                http.clone(),
                fabric.unwrap_or_else(|| verdant_providers::loaders::FABRIC_META_URL.into()),
                quilt.unwrap_or_else(|| verdant_providers::loaders::QUILT_META_URL.into()),
            ),
        };
        let adoptium = match config.adoptium_base_url.clone() {
            Some(url) => AdoptiumClient::with_base_url(http.clone(), url),
            None => AdoptiumClient::new(http.clone()),
        };
        let skin_api = match config.skin_api_base_url.clone() {
            Some(url) => SkinApi::with_base_url(http.clone(), url),
            None => SkinApi::new(http.clone()),
        };
        let microsoft_bundled_client_id = if microsoft_env_client_id.is_none()
            && saved_client_id.is_none()
            && config.bundled_microsoft_client_id
        {
            Some(verdant_providers::auth::SWITCH_CLIENT_ID.to_string())
        } else {
            None
        };
        let effective_client_id = microsoft_env_client_id
            .clone()
            .or_else(|| saved_client_id.clone())
            .or_else(|| microsoft_bundled_client_id.clone());
        let auth = effective_client_id.map(|id| {
            let client = MicrosoftAuth::new(http.clone(), id);
            match config.microsoft_auth_base.as_deref() {
                Some(base) => client.with_base(base),
                None => client,
            }
        });
        let skins = SkinStore::new(&paths, db.clone());
        let cas = ContentStore::new(paths.cas_dir.clone());
        let resources_base_url = config
            .resources_base_url
            .clone()
            .unwrap_or_else(|| verdant_providers::mojang::RESOURCES_BASE_URL.to_string());
        Ok(Self {
            paths,
            db,
            http,
            store,
            modrinth,
            curseforge: RwLock::new(curseforge),
            mojang,
            loaders,
            adoptium,
            skins,
            skin_api,
            auth: RwLock::new(auth),
            cas,
            downloader,
            logs: Arc::new(LogHub::new()),
            jobs: Arc::new(JobRegistry::new()),
            resources_base_url,
            config,
            curseforge_env,
            curseforge_saved: RwLock::new(saved_cf_key),
            microsoft_env_client_id,
            microsoft_saved_client_id: RwLock::new(saved_client_id),
            microsoft_bundled_client_id,
            keyring_service,
            setup_locks: Mutex::new(HashMap::new()),
            catalog_pack_lock: AsyncMutex::new(()),
            pending_login: Mutex::new(None),
            login_poll: AsyncMutex::new(()),
            mc_sessions: Mutex::new(HashMap::new()),
        })
    }

    /// Production constructor reading the platform data directory and
    /// environment-based configuration.
    pub fn discover() -> Result<Self> {
        let paths = Paths::discover()?;
        Self::new(paths, ServiceConfig::from_env())
    }

    pub fn is_running(&self, instance_id: &str) -> bool {
        self.logs.is_running(instance_id)
    }

    pub fn logs(&self) -> &Arc<LogHub> {
        &self.logs
    }

    pub fn jobs(&self) -> &Arc<JobRegistry> {
        &self.jobs
    }

    /// Snapshot of the CurseForge client for the key currently in effect.
    pub fn curseforge(&self) -> CurseForgeClient {
        self.curseforge.read().expect("curseforge lock").clone()
    }

    /// Snapshot of the Microsoft auth client, if a client id is configured.
    pub fn auth(&self) -> Option<MicrosoftAuth> {
        self.auth.read().expect("auth lock").clone()
    }

    pub fn microsoft_configured(&self) -> bool {
        self.auth.read().expect("auth lock").is_some()
    }

    pub fn curseforge_configured(&self) -> bool {
        self.curseforge
            .read()
            .expect("curseforge lock")
            .is_configured()
    }

    pub fn curseforge_key_source(&self) -> Option<&'static str> {
        if self
            .curseforge_env
            .as_ref()
            .is_some_and(|c| !c.api_key.trim().is_empty())
        {
            Some("environment")
        } else if self
            .curseforge_saved
            .read()
            .expect("curseforge lock")
            .is_some()
        {
            Some("keyring")
        } else {
            None
        }
    }

    pub fn microsoft_client_source(&self) -> Option<&'static str> {
        if self.microsoft_env_client_id.is_some() {
            Some("environment")
        } else if self
            .microsoft_saved_client_id
            .read()
            .expect("auth lock")
            .is_some()
        {
            Some("settings")
        } else if self.microsoft_bundled_client_id.is_some() {
            Some("bundled")
        } else {
            None
        }
    }

    /// Effective integration state for the Settings page and bootstrap DTO.
    pub fn integrations_config(&self) -> IntegrationsConfig {
        let curseforge = self.curseforge();
        let auth = self.auth();
        IntegrationsConfig {
            curseforge_configured: curseforge.is_configured(),
            curseforge_source: self.curseforge_key_source().map(str::to_string),
            curseforge_base_url: curseforge.base_url(),
            microsoft_client_configured: auth.is_some(),
            microsoft_client_source: self.microsoft_client_source().map(str::to_string),
            microsoft_client_id: auth.as_ref().map(|auth| auth.client_id().to_string()),
            microsoft_browser_supported: auth
                .as_ref()
                .is_some_and(|auth| auth.supports_browser_login()),
        }
    }

    fn rebuild_curseforge(&self) {
        let saved = self
            .curseforge_saved
            .read()
            .expect("curseforge lock")
            .clone();
        let config =
            helpers::effective_curseforge_config(self.curseforge_env.as_ref(), saved.as_deref());
        *self.curseforge.write().expect("curseforge lock") =
            CurseForgeClient::new(self.http.clone(), config);
    }

    fn rebuild_auth(&self) {
        let effective = self
            .microsoft_env_client_id
            .clone()
            .or_else(|| {
                self.microsoft_saved_client_id
                    .read()
                    .expect("auth lock")
                    .clone()
            })
            .or_else(|| self.microsoft_bundled_client_id.clone());
        let client = effective.map(|id| {
            let client = MicrosoftAuth::new(self.http.clone(), id);
            match self.config.microsoft_auth_base.as_deref() {
                Some(base) => client.with_base(base),
                None => client,
            }
        });
        *self.auth.write().expect("auth lock") = client;
        if let Ok(mut sessions) = self.mc_sessions.lock() {
            sessions.clear();
        }
        // An in-flight sign-in belongs to the previous client id. Drop it so
        // the auth client and the pending flow can never disagree.
        drop(self.take_pending_login());
    }

    /// Saves a CurseForge API key to the OS keyring and switches the live
    /// client to it. An empty string clears the saved key instead.
    pub async fn set_curseforge_key(&self, key: &str) -> Result<()> {
        let key = key.trim();
        if key.is_empty() {
            return self.clear_curseforge_key().await;
        }
        if !(8..=256).contains(&key.len()) || !key.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(Error::invalid(
                "CurseForge API key looks malformed: expected a single line of 8-256 ASCII characters",
            ));
        }
        helpers::store_credential(&self.keyring_service, helpers::CURSEFORGE_KEY_ENTRY, key)?;
        *self.curseforge_saved.write().expect("curseforge lock") = Some(key.to_string());
        self.rebuild_curseforge();
        Ok(())
    }

    /// Removes the CurseForge key saved from Settings (environment variables
    /// are untouched and take over again if they are set).
    pub async fn clear_curseforge_key(&self) -> Result<()> {
        helpers::delete_credential(&self.keyring_service, helpers::CURSEFORGE_KEY_ENTRY)?;
        *self.curseforge_saved.write().expect("curseforge lock") = None;
        self.rebuild_curseforge();
        Ok(())
    }

    /// Checks the effective CurseForge key against the live API (uncached).
    pub async fn test_curseforge(&self) -> IntegrationTest {
        let client = self.curseforge();
        if !client.is_configured() {
            return IntegrationTest {
                ok: false,
                message:
                    "Add a CurseForge API key first. Keys are issued at console.curseforge.com."
                        .into(),
            };
        }
        match client.validate_key().await {
            Ok(()) => IntegrationTest {
                ok: true,
                message: match self.curseforge_key_source() {
                    Some("environment") => {
                        "CurseForge accepted the key from CURSEFORGE_API_KEY.".into()
                    }
                    _ => "CurseForge accepted the saved API key.".into(),
                },
            },
            Err(Error::Http(message))
            | Err(Error::Other(message))
                if message.contains("401") || message.contains("403") =>
            {
                IntegrationTest {
                    ok: false,
                    message: "CurseForge rejected the API key (HTTP 401/403). Check that the key is still active in the CurseForge console and paste it again.".into(),
                }
            }
            Err(err) => IntegrationTest {
                ok: false,
                message: format!("Could not verify the CurseForge key: {err}"),
            },
        }
    }

    /// Saves an Azure application (client) id in the settings table and
    /// rebuilds the auth client. It is a public OAuth identifier, not a
    /// secret, so no keyring entry is needed. The public Nintendo Switch test
    /// client id (`00000000441cc96b`) is accepted too; it uses the legacy Live
    /// Connect device code flow only. Empty input clears the saved id.
    pub async fn set_microsoft_client_id(&self, client_id: &str) -> Result<()> {
        let id = client_id.trim();
        if id.is_empty() {
            return self.clear_microsoft_client_id().await;
        }
        if !helpers::is_valid_microsoft_client_id(id) {
            return Err(Error::invalid(
                "Microsoft client id must be an Azure application (client) ID GUID such as 00000000-0000-0000-0000-000000000000, or the Nintendo Switch test id 00000000441cc96b (device code only)",
            ));
        }
        self.store
            .set_setting(helpers::MICROSOFT_CLIENT_SETTING, id)
            .await?;
        *self.microsoft_saved_client_id.write().expect("auth lock") = Some(id.to_string());
        self.rebuild_auth();
        Ok(())
    }

    pub async fn clear_microsoft_client_id(&self) -> Result<()> {
        self.store
            .delete_setting(helpers::MICROSOFT_CLIENT_SETTING)
            .await?;
        *self.microsoft_saved_client_id.write().expect("auth lock") = None;
        self.rebuild_auth();
        Ok(())
    }

    /// Asks Microsoft for a device code with the effective client id. A
    /// successful response proves the client id is accepted and that the
    /// app's "Allow public client flows" setting works; the code is discarded.
    pub async fn test_microsoft_client_id(&self) -> IntegrationTest {
        let Some(auth) = self.auth() else {
            return IntegrationTest {
                ok: false,
                message: "Add your Azure application (client) ID first.".into(),
            };
        };
        match auth.start_device_code().await {
            Ok(code) => IntegrationTest {
                ok: true,
                message: if auth.is_switch_client() {
                    format!(
                        "Microsoft accepted the Nintendo Switch test client id and issued a device sign-in code (valid for {} minutes). This id supports Device Code sign-in only.",
                        (code.expires_in / 60).max(1)
                    )
                } else {
                    format!(
                        "Microsoft accepted the client id and issued a device sign-in code (valid for {} minutes).",
                        (code.expires_in / 60).max(1)
                    )
                },
            },
            Err(Error::Http(message))
            | Err(Error::Other(message))
                if message.contains("invalid_client") || message.contains("unauthorized_client") =>
            {
                IntegrationTest {
                    ok: false,
                    message: "Microsoft rejected this client id. In Azure check that the app registration supports personal Microsoft accounts and that Authentication → Advanced settings → \"Allow public client flows\" is enabled.".into(),
                }
            }
            Err(err) => IntegrationTest {
                ok: false,
                message: format!("Microsoft did not accept the client id: {err}"),
            },
        }
    }

    pub fn setup_lock(&self, instance_id: &str) -> Arc<AsyncMutex<()>> {
        let mut map = self.setup_locks.lock().expect("setup locks");
        map.entry(instance_id.to_string())
            .or_insert_with(|| Arc::new(AsyncMutex::new(())))
            .clone()
    }

    /// Fresh temporary directory on the launcher volume for staged extraction
    /// and downloads. Dropping the handle cleans it up.
    pub fn staging_dir(&self, prefix: &str) -> Result<tempfile::TempDir> {
        std::fs::create_dir_all(&self.paths.temp_dir)?;
        tempfile::Builder::new()
            .prefix(&format!("{prefix}-"))
            .tempdir_in(&self.paths.temp_dir)
            .map_err(Error::Io)
    }

    /// Creates an instance record with an empty game directory.
    pub async fn create_instance(
        &self,
        name: &str,
        mc_version: &str,
        loader: Loader,
        loader_version: Option<&str>,
        max_memory_mb: Option<u32>,
    ) -> Result<verdant_core::model::InstanceRecord> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 60 || name.chars().any(|c| c.is_control()) {
            return Err(Error::invalid(
                "instance name must be 1..=60 printable characters",
            ));
        }
        let mc_version = mc_version.trim();
        if mc_version.is_empty()
            || !mc_version
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ' '))
            || mc_version.chars().count() > 40
        {
            return Err(Error::invalid(
                "Minecraft version must be a simple version string like 1.21.1",
            ));
        }
        let loader_version = loader_version
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let mut rec = verdant_core::model::InstanceRecord::new(name, mc_version, loader);
        rec.loader_version = loader_version;
        rec.max_memory_mb = max_memory_mb.unwrap_or(2048).clamp(512, 262_144);
        rec.min_memory_mb = 512.min(rec.max_memory_mb);
        self.store.insert_instance(&rec).await?;
        Ok(rec)
    }

    /// Updates an instance record. Validation mirrors creation; changing the
    /// game/loader invalidates the prepared marker so libraries are rechecked.
    pub async fn update_instance(
        &self,
        mut rec: verdant_core::model::InstanceRecord,
    ) -> Result<verdant_core::model::InstanceRecord> {
        let old = self.store.get_instance(&rec.id).await?;
        rec.name = rec.name.trim().to_string();
        if rec.name.is_empty() || rec.name.chars().count() > 60 {
            return Err(Error::invalid("instance name must be 1..=60 characters"));
        }
        rec.max_memory_mb = rec.max_memory_mb.clamp(256, 262_144);
        rec.min_memory_mb = rec.min_memory_mb.clamp(128, rec.max_memory_mb);
        if old.mc_version != rec.mc_version
            || old.loader != rec.loader
            || old.loader_version != rec.loader_version
        {
            let _ = std::fs::remove_file(helpers::ready_marker(&self.paths.game_dir(&rec.id)));
        }
        self.store.update_instance(&rec).await?;
        Ok(rec)
    }

    // ------------------------------------------------------------------
    // Accounts
    // ------------------------------------------------------------------

    pub async fn add_offline_account(&self, username: &str) -> Result<AccountRecord> {
        let username = username.trim();
        if !(3..=16).contains(&username.len())
            || !username
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            return Err(Error::invalid(
                "offline username must be 3-16 characters: letters, digits or underscore",
            ));
        }
        let accounts = self.store.list_accounts().await?;
        if accounts
            .iter()
            .any(|a| a.kind == AccountKind::Offline && a.username.eq_ignore_ascii_case(username))
        {
            return Err(Error::Conflict(format!(
                "offline account {username} already exists"
            )));
        }
        let rec = AccountRecord {
            id: uuid::Uuid::new_v4().to_string(),
            username: username.to_string(),
            uuid: format_uuid(&offline_uuid(username)),
            kind: AccountKind::Offline,
            skin_variant: None,
            active: accounts.is_empty(),
            created_at: now_millis(),
        };
        self.store.insert_account(&rec).await?;
        Ok(rec)
    }

    pub async fn remove_account(&self, id: &str) -> Result<()> {
        let existing = self
            .store
            .list_accounts()
            .await?
            .into_iter()
            .find(|a| a.id == id);
        if existing
            .as_ref()
            .is_some_and(|a| a.kind == AccountKind::Microsoft)
        {
            let _ = helpers::delete_refresh_token(&self.keyring_service, id);
        }
        self.store.delete_account(id).await?;
        if let Ok(mut sessions) = self.mc_sessions.lock() {
            sessions.remove(id);
        }
        let remaining = self.store.list_accounts().await?;
        if !remaining.is_empty() && !remaining.iter().any(|a| a.active) {
            self.store.set_active_account(&remaining[0].id).await?;
        }
        Ok(())
    }

    pub async fn set_active_account(&self, id: &str) -> Result<()> {
        if !self.store.list_accounts().await?.iter().any(|a| a.id == id) {
            return Err(Error::NotFound(format!("account {id}")));
        }
        self.store.set_active_account(id).await
    }

    // ------------------------------------------------------------------
    // Microsoft login: device code (modern Entra + legacy Switch id) and
    // authorization code + PKCE through a 127.0.0.1 loopback listener
    // ------------------------------------------------------------------

    fn take_pending_login(&self) -> Option<PendingLogin> {
        self.pending_login.lock().expect("login lock").take()
    }

    /// Drops the pending flow if it matches `flow_id`. Returns true when a
    /// flow was removed.
    fn finish_pending_login(&self, flow_id: &str) -> bool {
        let pending = {
            let mut guard = self.pending_login.lock().expect("login lock");
            if guard.as_ref().is_some_and(|p| p.flow_id == flow_id) {
                guard.take()
            } else {
                None
            }
        };
        pending.is_some()
    }

    fn missing_client_id_error() -> Error {
        Error::Unsupported(
            "Microsoft Client ID is not configured. Add your Azure client id in Settings → Integrations or set VERDANT_MS_CLIENT_ID.".into(),
        )
    }

    /// Starts the device code flow (RFC 8628). Works with a modern Entra app
    /// registration and with the legacy Nintendo Switch test client id.
    pub async fn start_microsoft_login(&self) -> Result<DeviceCodeResponse> {
        self.start_microsoft_device_login()
            .await
            .map(|(_, code)| code)
    }

    pub async fn start_microsoft_device_login(&self) -> Result<(String, DeviceCodeResponse)> {
        let auth = self.auth().ok_or_else(Self::missing_client_id_error)?;
        let code = auth.start_device_code().await?;
        let flow_id = uuid::Uuid::new_v4().to_string();
        *self.pending_login.lock().expect("login lock") = Some(PendingLogin {
            flow_id: flow_id.clone(),
            auth,
            kind: PendingLoginKind::Device {
                interval: code.interval.clamp(1, 60),
                response: code.clone(),
            },
            started_at: now_millis(),
        });
        Ok((flow_id, code))
    }

    /// Starts the Authorization Code flow with PKCE (S256). A listener is bound
    /// to 127.0.0.1 on an ephemeral port and the redirect URI uses `localhost`
    /// (ports are ignored when Microsoft matches a registered `http://localhost`
    /// redirect URI). `open_browser` launches the system browser; tests pass
    /// false and drive the redirect themselves.
    pub async fn start_microsoft_browser_login(
        &self,
        open_browser: bool,
    ) -> Result<BrowserLoginStart> {
        let auth = self.auth().ok_or_else(Self::missing_client_id_error)?;
        if !auth.supports_browser_login() {
            return Err(Error::Unsupported(if auth.is_switch_client() {
                "The Nintendo Switch test client id supports only Device Code sign-in. Add your own Azure app registration in Settings → Integrations to use browser sign-in.".into()
            } else {
                "Microsoft Client ID is not configured. Add your Azure client id in Settings → Integrations or set VERDANT_MS_CLIENT_ID.".into()
            }));
        }
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .map_err(|e| {
                Error::other(format!(
                    "could not start the local sign-in listener on 127.0.0.1: {e}"
                ))
            })?;
        let port = listener
            .local_addr()
            .map_err(|e| Error::other(format!("could not read local listener address: {e}")))?
            .port();
        let redirect_uri = format!("http://localhost:{port}");
        let pkce = generate_pkce();
        let state = uuid::Uuid::new_v4().simple().to_string();
        let authorize_url = auth.authorize_url(&redirect_uri, &pkce.challenge, &state)?;

        let (tx, rx) = oneshot::channel();
        let task = tokio::spawn(async move {
            let result = await_loopback_code(
                listener,
                &state,
                Duration::from_secs(BROWSER_LOGIN_TIMEOUT_SECS),
            )
            .await;
            let _ = tx.send(result);
        });
        let flow = Arc::new(BrowserLoginState {
            authorize_url: authorize_url.clone(),
            redirect_uri: redirect_uri.clone(),
            code_verifier: pkce.verifier,
            expires_in: BROWSER_LOGIN_TIMEOUT_SECS,
            callback: AsyncMutex::new(rx),
            task: Mutex::new(Some(task)),
        });
        let flow_id = uuid::Uuid::new_v4().to_string();
        *self.pending_login.lock().expect("login lock") = Some(PendingLogin {
            flow_id: flow_id.clone(),
            auth,
            kind: PendingLoginKind::Browser(flow),
            started_at: now_millis(),
        });
        let opened = if open_browser {
            open::that_detached(&authorize_url).is_ok()
        } else {
            false
        };
        Ok(BrowserLoginStart {
            flow_id,
            authorize_url,
            redirect_uri,
            expires_in: BROWSER_LOGIN_TIMEOUT_SECS,
            opened,
            message: "Finish signing in in your browser. Verdant is listening on 127.0.0.1 for the redirect."
                .into(),
        })
    }

    /// Re-opens the authorize URL of an active browser sign-in in the system
    /// browser. Returns whether the browser launch command was started.
    pub fn reopen_microsoft_login_url(&self, flow_id: &str) -> Result<bool> {
        let authorize_url = {
            let guard = self.pending_login.lock().expect("login lock");
            let pending = guard
                .as_ref()
                .filter(|p| p.flow_id == flow_id)
                .ok_or_else(|| Error::NotFound("login flow is no longer active".into()))?;
            match &pending.kind {
                PendingLoginKind::Browser(flow) => flow.authorize_url.clone(),
                PendingLoginKind::Device { .. } => {
                    return Err(Error::invalid(
                        "this sign-in uses a one-time code, not a browser link",
                    ))
                }
            }
        };
        Ok(open::that_detached(&authorize_url).is_ok())
    }

    pub fn pending_login_flow_id(&self) -> Option<String> {
        self.pending_login
            .lock()
            .expect("login lock")
            .as_ref()
            .map(|p| p.flow_id.clone())
    }

    pub fn cancel_microsoft_login(&self, flow_id: &str) -> Result<()> {
        self.finish_pending_login(flow_id);
        Ok(())
    }

    /// One poll step for the active flow.
    ///
    /// Device code: the caller sleeps the returned `interval` seconds between
    /// `Pending` results; `slow_down` permanently raises that interval.
    /// Browser PKCE: `interval` is 1 second while waiting for the loopback
    /// redirect; the authorization code is exchanged exactly once when the
    /// listener delivers it.
    pub async fn poll_microsoft_login(&self, flow_id: &str) -> Result<LoginPoll> {
        let _poll = self.login_poll.lock().await;
        enum Step {
            Device { response: DeviceCodeResponse },
            Browser(Arc<BrowserLoginState>),
            Expired,
        }

        let (step, auth) = {
            let guard = self.pending_login.lock().expect("login lock");
            let pending = guard
                .as_ref()
                .filter(|p| p.flow_id == flow_id)
                .ok_or_else(|| Error::NotFound("login flow is no longer active".into()))?;
            let ttl_ms = match &pending.kind {
                PendingLoginKind::Device { response, .. } => response.expires_in as i64 * 1000,
                PendingLoginKind::Browser(flow) => flow.expires_in as i64 * 1000,
            };
            let step = if now_millis() - pending.started_at > ttl_ms {
                Step::Expired
            } else {
                match &pending.kind {
                    PendingLoginKind::Device { response, .. } => Step::Device {
                        response: response.clone(),
                    },
                    PendingLoginKind::Browser(flow) => Step::Browser(flow.clone()),
                }
            };
            (step, pending.auth.clone())
        };

        match step {
            Step::Expired => {
                self.finish_pending_login(flow_id);
                Err(Error::http(
                    "The sign-in request expired. Start sign-in again to get a new code.",
                ))
            }
            Step::Device { response } => {
                let interval = {
                    let mut guard = self.pending_login.lock().expect("login lock");
                    match guard
                        .as_mut()
                        .filter(|p| p.flow_id == flow_id)
                        .map(|p| &mut p.kind)
                    {
                        Some(PendingLoginKind::Device { response, interval }) => {
                            // Trust the interval the token endpoint last asked for.
                            *interval = (*interval).max(response.interval).clamp(1, 60);
                            *interval
                        }
                        _ => return Err(Error::NotFound("login flow is no longer active".into())),
                    }
                };
                match auth.poll_device_token(&response.device_code).await? {
                    DevicePoll::Pending => Ok(LoginPoll::Pending { interval }),
                    DevicePoll::SlowDown => {
                        let next = {
                            let mut guard = self.pending_login.lock().expect("login lock");
                            match guard
                                .as_mut()
                                .filter(|p| p.flow_id == flow_id)
                                .map(|p| &mut p.kind)
                            {
                                Some(PendingLoginKind::Device { interval, .. }) => {
                                    *interval = (*interval + 5).min(60);
                                    *interval
                                }
                                _ => (interval + 5).min(60),
                            }
                        };
                        Ok(LoginPoll::Pending { interval: next })
                    }
                    DevicePoll::Ready(tokens) => {
                        let account = self.complete_microsoft_login(flow_id, &auth, *tokens).await;
                        self.finish_pending_login(flow_id);
                        let account = account?;
                        Ok(LoginPoll::Completed(Box::new(account)))
                    }
                }
            }
            Step::Browser(flow) => {
                let callback = {
                    let mut rx = flow.callback.lock().await;
                    match rx.try_recv() {
                        Ok(result) => Some(result),
                        Err(oneshot::error::TryRecvError::Empty) => None,
                        Err(oneshot::error::TryRecvError::Closed) => Some(Err(Error::other(
                            "the local sign-in listener stopped unexpectedly. Start sign-in again.",
                        ))),
                    }
                };
                let Some(callback) = callback else {
                    return Ok(LoginPoll::Pending { interval: 1 });
                };
                let code = match callback {
                    Ok(code) => code,
                    Err(err) => {
                        self.finish_pending_login(flow_id);
                        return Err(err);
                    }
                };
                let tokens = match auth
                    .exchange_code(&code, &flow.code_verifier, &flow.redirect_uri)
                    .await
                {
                    Ok(tokens) => tokens,
                    Err(err) => {
                        self.finish_pending_login(flow_id);
                        return Err(err);
                    }
                };
                let account = self.complete_microsoft_login(flow_id, &auth, tokens).await;
                self.finish_pending_login(flow_id);
                let account = account?;
                Ok(LoginPoll::Completed(Box::new(account)))
            }
        }
    }

    async fn complete_microsoft_login(
        &self,
        flow_id: &str,
        auth: &MicrosoftAuth,
        tokens: TokenResponse,
    ) -> Result<AccountRecord> {
        let refresh = tokens
            .refresh_token
            .clone()
            .ok_or_else(|| Error::http("Microsoft did not return a refresh token"))?;
        let ms_access = tokens
            .access_token
            .ok_or_else(|| Error::http("Microsoft did not return an access token"))?;
        let xbl = auth.xbox_user_token(&ms_access).await?;
        let xsts = auth
            .xsts_token(&xbl.token)
            .await?
            .map_err(|(_, message)| Error::http(message))?;
        let session = auth.minecraft_login(&xsts).await?;
        let profile = auth.profile(&session.access_token).await?.ok_or_else(|| {
            Error::http("This Microsoft account does not own Minecraft: Java Edition (no profile)")
        })?;
        let uuid = format_uuid(&profile.id);
        let existing = self
            .store
            .list_accounts()
            .await?
            .into_iter()
            .find(|a| a.kind == AccountKind::Microsoft && a.uuid == uuid);
        let id = existing
            .as_ref()
            .map(|a| a.id.clone())
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        if !self.finish_pending_login(flow_id) {
            return Err(Error::NotFound("login flow is no longer active".into()));
        }
        helpers::store_refresh_token(&self.keyring_service, &id, &refresh)?;
        let rec = AccountRecord {
            id: id.clone(),
            username: profile.name,
            uuid,
            kind: AccountKind::Microsoft,
            skin_variant: existing.as_ref().and_then(|a| a.skin_variant.clone()),
            active: true,
            created_at: existing
                .as_ref()
                .map(|a| a.created_at)
                .unwrap_or_else(now_millis),
        };
        self.store.insert_account(&rec).await?;
        self.store.set_active_account(&id).await?;
        Ok(rec)
    }

    // ------------------------------------------------------------------
    // Skin wardrobe
    // ------------------------------------------------------------------

    pub async fn list_skins(&self) -> Result<Vec<SkinRecord>> {
        self.skins.list().await
    }

    /// Screenshots written by Minecraft into `<game_dir>/screenshots`.
    /// Passing an instance id limits the scan to that instance; `None` collects
    /// captures from every instance for the global Screenshots page.
    /// Resolves the real Modrinth icon URLs for installed projects in batches.
    /// Projects without an icon are simply omitted from the map.
    pub async fn modrinth_project_icons(
        &self,
        project_ids: &[String],
    ) -> Result<HashMap<String, String>> {
        let mut icons = HashMap::new();
        for chunk in project_ids.chunks(100) {
            for project in self.modrinth.projects(chunk).await? {
                if let Some(icon) = project.icon_url {
                    icons.insert(project.id, icon);
                }
            }
        }
        Ok(icons)
    }

    pub async fn list_screenshots(
        &self,
        instance_id: Option<&str>,
    ) -> Result<Vec<ScreenshotRecord>> {
        let instances = match instance_id {
            Some(id) => vec![self.store.get_instance(id).await?],
            None => self.store.list_instances().await?,
        };
        let mut shots = Vec::new();
        for inst in instances {
            let dir = self.paths.game_dir(&inst.id).join("screenshots");
            let Ok(mut entries) = tokio::fs::read_dir(&dir).await else {
                continue;
            };
            while let Ok(Some(entry)) = entries.next_entry().await {
                let path = entry.path();
                let Some(filename) = path.file_name().and_then(|name| name.to_str()) else {
                    continue;
                };
                let lower = filename.to_ascii_lowercase();
                if ![".png", ".jpg", ".jpeg", ".webp", ".gif"]
                    .iter()
                    .any(|ext| lower.ends_with(ext))
                {
                    continue;
                }
                let Ok(meta) = entry.metadata().await else {
                    continue;
                };
                if !meta.is_file() {
                    continue;
                }
                let taken_at = meta
                    .modified()
                    .ok()
                    .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|duration| duration.as_millis() as i64)
                    .unwrap_or(0);
                shots.push(ScreenshotRecord {
                    instance_id: inst.id.clone(),
                    instance_name: inst.name.clone(),
                    filename: filename.to_string(),
                    path: path.to_string_lossy().into_owned(),
                    taken_at,
                    size: meta.len(),
                });
            }
        }
        shots.sort_by_key(|shot| std::cmp::Reverse(shot.taken_at));
        Ok(shots)
    }

    pub async fn screenshot_path(
        &self,
        instance_id: &str,
        filename: &str,
    ) -> Result<std::path::PathBuf> {
        let filename = safe_screenshot_filename(filename)?;
        let inst = self.store.get_instance(instance_id).await?;
        Ok(self
            .paths
            .game_dir(&inst.id)
            .join("screenshots")
            .join(filename))
    }

    pub async fn delete_screenshot(&self, instance_id: &str, filename: &str) -> Result<()> {
        let path = self.screenshot_path(instance_id, filename).await?;
        match tokio::fs::remove_file(&path).await {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Err(Error::NotFound(
                format!("Screenshot {filename} was not found"),
            )),
            Err(err) => Err(err.into()),
        }
    }

    pub async fn import_skin(&self, name: &str, variant: &str, bytes: &[u8]) -> Result<SkinRecord> {
        self.skins.import(name, bytes, variant).await
    }

    pub async fn delete_skin(&self, id: &str) -> Result<()> {
        self.skins.delete(id).await
    }

    pub async fn rename_skin(&self, id: &str, name: &str) -> Result<SkinRecord> {
        self.skins.rename(id, name).await
    }

    pub async fn set_skin_variant(&self, id: &str, variant: &str) -> Result<SkinRecord> {
        self.skins.set_variant(id, variant).await
    }

    pub async fn set_skin_tags(&self, id: &str, tags: &[SkinTag]) -> Result<SkinRecord> {
        self.skins.set_tags(id, tags).await
    }

    pub async fn reorder_skins(&self, ids: &[String]) -> Result<()> {
        self.skins.reorder(ids).await
    }

    pub async fn read_skin(&self, id: &str) -> Result<Vec<u8>> {
        self.skins.read(id).await
    }

    pub async fn apply_skin(
        &self,
        skin_id: &str,
        variant: Option<&str>,
        account_id: Option<&str>,
    ) -> Result<()> {
        let skin = self
            .skins
            .list()
            .await?
            .into_iter()
            .find(|s| s.id == skin_id)
            .ok_or_else(|| Error::NotFound(format!("skin {skin_id}")))?;
        let acc = self.require_microsoft_account(account_id).await?;
        let bytes = self.skins.read(skin_id).await?;
        let mut session = self.microsoft_access_token(&acc.id).await?;
        let variant = variant.unwrap_or(&skin.variant);
        let applied = self
            .skin_api
            .apply_skin(&session.access_token, &bytes, variant, Some(&acc.uuid))
            .await;
        if applied.as_ref().is_err_and(is_expired_mc_token) {
            self.invalidate_mc_session(&acc.id);
            session = self.microsoft_access_token(&acc.id).await?;
            self.skin_api
                .apply_skin(&session.access_token, &bytes, variant, Some(&acc.uuid))
                .await?;
        } else {
            applied?;
        }
        self.skins.set_variant(skin_id, variant).await?;
        Ok(())
    }

    pub async fn list_capes(&self, account_id: Option<&str>) -> Result<Vec<Cape>> {
        let acc = self.require_microsoft_account(account_id).await?;
        let mut session = self.microsoft_access_token(&acc.id).await?;
        let listed = self.skin_api.list_capes(&session.access_token).await;
        if listed.as_ref().is_err_and(is_expired_mc_token) {
            self.invalidate_mc_session(&acc.id);
            session = self.microsoft_access_token(&acc.id).await?;
            return self.skin_api.list_capes(&session.access_token).await;
        }
        listed
    }

    /// Fetch the real cape texture from Mojang's texture host. The 3D preview
    /// needs the actual PNG bytes, not the procedural swatch fallback.
    pub async fn fetch_cape_texture(&self, url: &str) -> Result<Vec<u8>> {
        let normalized = normalize_cape_texture_url(url)?;
        let response = self.http.get_cached(normalized.as_str(), &[]).await?;
        Ok(response.body.to_vec())
    }

    pub async fn set_cape(&self, cape_id: Option<&str>, account_id: Option<&str>) -> Result<()> {
        let acc = self.require_microsoft_account(account_id).await?;
        let mut session = self.microsoft_access_token(&acc.id).await?;
        let changed = self.skin_api.set_cape(&session.access_token, cape_id).await;
        if changed.as_ref().is_err_and(is_expired_mc_token) {
            self.invalidate_mc_session(&acc.id);
            session = self.microsoft_access_token(&acc.id).await?;
            return self.skin_api.set_cape(&session.access_token, cape_id).await;
        }
        changed
    }

    fn invalidate_mc_session(&self, account_id: &str) {
        if let Ok(mut sessions) = self.mc_sessions.lock() {
            sessions.remove(account_id);
        }
    }

    async fn require_microsoft_account(&self, account_id: Option<&str>) -> Result<AccountRecord> {
        let accounts = self.store.list_accounts().await?;
        let acc = match account_id {
            Some(id) => accounts.into_iter().find(|a| a.id == id),
            None => accounts
                .iter()
                .find(|a| a.active && a.kind == AccountKind::Microsoft)
                .cloned()
                .or_else(|| {
                    accounts
                        .iter()
                        .find(|a| a.kind == AccountKind::Microsoft)
                        .cloned()
                }),
        };
        match acc {
            Some(acc) if acc.kind == AccountKind::Microsoft => Ok(acc),
            _ => Err(Error::Unsupported(
                "Sign in with a Microsoft account that owns Minecraft to change skins and capes. Offline profiles cannot use this."
                    .into(),
            )),
        }
    }

    /// Uses the stored OAuth refresh token to obtain a fresh Minecraft session.
    /// The refresh token is updated whenever Microsoft rotates it.
    pub(crate) async fn microsoft_access_token(
        &self,
        account_id: &str,
    ) -> Result<MinecraftSession> {
        if let Some(cached) = self
            .mc_sessions
            .lock()
            .ok()
            .and_then(|sessions| sessions.get(account_id).cloned())
        {
            if Instant::now() < cached.expires_at {
                return Ok(cached.session);
            }
        }
        let auth = self
            .auth()
            .ok_or_else(|| Error::Unsupported("Microsoft Client ID is not configured".into()))?;
        let refresh = helpers::load_refresh_token(&self.keyring_service, account_id)?
            .ok_or_else(|| Error::http("Microsoft sign-in expired; sign in again"))?;
        let tokens = auth
            .refresh_token(&refresh)
            .await
            .map_err(|e| Error::http(e.to_string()))?;
        if let Some(new_refresh) = &tokens.refresh_token {
            let _ = helpers::store_refresh_token(&self.keyring_service, account_id, new_refresh);
        }
        let ms_access = tokens
            .access_token
            .ok_or_else(|| Error::http("Microsoft token refresh returned no access token"))?;
        let xbl = auth.xbox_user_token(&ms_access).await?;
        let xsts = auth
            .xsts_token(&xbl.token)
            .await?
            .map_err(|(_, message)| Error::http(message))?;
        let session = auth.minecraft_login(&xsts).await?;
        let ttl = Duration::from_secs(session.expires_in.saturating_sub(300).max(60));
        if let Ok(mut sessions) = self.mc_sessions.lock() {
            sessions.insert(
                account_id.to_string(),
                CachedMinecraftSession {
                    session: session.clone(),
                    expires_at: Instant::now() + ttl,
                },
            );
        }
        Ok(session)
    }

    pub async fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        if ![
            "theme",
            "language",
            "reduced_motion",
            "new_year_effects_enabled",
            "new_year_seen_year",
        ]
        .contains(&key)
        {
            return Err(Error::invalid(format!("unknown setting: {key}")));
        }
        if key == "theme" {
            const BUILT_IN: &[&str] = &["dark", "light", "system", "forest", "ocean", "ember", "orchid"];
            let custom_ok = value.strip_prefix("custom:").is_some_and(|id| {
                !id.is_empty()
                    && id.len() <= 40
                    && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
                    && self.paths.root.join("themes").join(format!("{id}.json")).is_file()
            });
            if !BUILT_IN.contains(&value) && !custom_ok {
                return Err(Error::invalid("theme must be a built-in or installed custom theme"));
            }
        }
        if key == "language" && !["system", "en", "ru", "es", "zh"].contains(&value) {
            return Err(Error::invalid("language must be en, ru, es or zh"));
        }
        if matches!(key, "reduced_motion" | "new_year_effects_enabled")
            && !["true", "false"].contains(&value)
        {
            return Err(Error::invalid(format!("{key} must be true or false")));
        }
        if key == "new_year_seen_year" && value.parse::<i32>().is_err() {
            return Err(Error::invalid("new_year_seen_year must be a year"));
        }
        self.store.set_setting(key, value).await
    }
}

#[derive(Debug, Clone)]
pub enum LoginPoll {
    Pending { interval: u64 },
    Completed(Box<AccountRecord>),
}

/// Result of starting a browser (authorization code + PKCE) sign-in.
#[derive(Debug, Clone, Serialize)]
pub struct BrowserLoginStart {
    pub flow_id: String,
    /// Microsoft authorize URL; safe to show/copy, contains no secrets beyond
    /// the short-lived PKCE challenge and state.
    pub authorize_url: String,
    /// `http://localhost:<port>` loopback URI registered for desktop apps.
    pub redirect_uri: String,
    pub expires_in: u64,
    /// True when the system browser launch command was started successfully.
    pub opened: bool,
    pub message: String,
}

struct PendingLogin {
    flow_id: String,
    auth: MicrosoftAuth,
    kind: PendingLoginKind,
    started_at: i64,
}

enum PendingLoginKind {
    Device {
        response: DeviceCodeResponse,
        /// Current polling interval in seconds (grows on RFC 8628 `slow_down`).
        interval: u64,
    },
    Browser(Arc<BrowserLoginState>),
}

impl Drop for PendingLogin {
    /// Stops the loopback listener task (no-op for device flows).
    fn drop(&mut self) {
        if let PendingLoginKind::Browser(flow) = &self.kind {
            if let Some(task) = flow.task.lock().expect("browser task lock").take() {
                task.abort();
            }
        }
    }
}

struct BrowserLoginState {
    authorize_url: String,
    redirect_uri: String,
    code_verifier: String,
    expires_in: u64,
    callback: AsyncMutex<oneshot::Receiver<Result<String>>>,
    task: Mutex<Option<JoinHandle<()>>>,
}

/// Mojang profile responses still advertise cape textures over plain HTTP.
/// Only textures.minecraft.net is accepted, and requests are upgraded to HTTPS.
fn normalize_cape_texture_url(url: &str) -> Result<reqwest::Url> {
    let mut parsed = reqwest::Url::parse(url).map_err(|_| Error::invalid("Invalid cape URL"))?;
    if parsed.host_str() != Some("textures.minecraft.net") {
        return Err(Error::invalid("Unsupported cape texture URL"));
    }
    match parsed.scheme() {
        "https" => Ok(parsed),
        "http" => {
            parsed
                .set_scheme("https")
                .map_err(|_| Error::invalid("Invalid cape URL"))?;
            Ok(parsed)
        }
        _ => Err(Error::invalid("Unsupported cape texture URL")),
    }
}

#[cfg(test)]
mod cape_url_tests {
    use super::normalize_cape_texture_url;

    #[test]
    fn upgrades_profile_cape_urls_to_https() {
        let url = normalize_cape_texture_url(
            "http://textures.minecraft.net/texture/28de4a81688ad18b49e735a273e086c18f1e3966956123ccb574034c06f5d336",
        )
        .unwrap();
        assert_eq!(url.scheme(), "https");
        assert_eq!(url.host_str(), Some("textures.minecraft.net"));
    }

    #[test]
    fn rejects_other_hosts_and_schemes() {
        assert!(normalize_cape_texture_url("https://example.com/cape.png").is_err());
        assert!(normalize_cape_texture_url("ftp://textures.minecraft.net/cape.png").is_err());
    }
}

#[cfg(test)]
#[path = "integration_tests.rs"]
mod integration_tests;
