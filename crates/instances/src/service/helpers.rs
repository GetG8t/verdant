use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use verdant_core::cas::{ContentStore, DownloadSpec, Downloader};
use verdant_core::model::{AccountRecord, ContentKind, ContentRecord, InstanceRecord};
use verdant_core::{Error, Result};
use verdant_providers::curseforge::{CurseForgeConfig, DEFAULT_BASE_URL as CF_DEFAULT_BASE_URL};
use verdant_providers::java::{self, java_major_for_mc};
use verdant_providers::mojang::VersionJson;

#[derive(Debug, Clone, Default)]
pub struct ServiceConfig {
    pub modrinth_base_url: Option<String>,
    /// CurseForge settings from the environment (`CURSEFORGE_API_KEY` /
    /// `CURSEFORGE_BASE_URL`). These take precedence over saved credentials.
    pub curseforge: Option<CurseForgeConfig>,
    pub mojang_manifest_url: Option<String>,
    pub fabric_meta_url: Option<String>,
    pub quilt_meta_url: Option<String>,
    pub forge_maven_url: Option<String>,
    pub neoforge_maven_url: Option<String>,
    pub adoptium_base_url: Option<String>,
    pub skin_api_base_url: Option<String>,
    pub resources_base_url: Option<String>,
    pub microsoft_client_id: Option<String>,
    /// Fall back to the bundled Microsoft app client id when neither the
    /// environment nor saved settings provide a Microsoft client id. Enabled
    /// by `from_env()` so release installers can sign in immediately.
    pub bundled_microsoft_client_id: bool,
    /// Base URL for the Microsoft/Xbox/Minecraft Services chain. Unset uses
    /// the official endpoints; tests point it at a mock server.
    pub microsoft_auth_base: Option<String>,
    /// When true, credentials saved from the Settings page (CurseForge key in
    /// the OS keyring, Microsoft client id in the settings table) are loaded
    /// at startup and used whenever the matching environment variable is not
    /// set. `from_env()` enables this; hand-built configs in tests stay
    /// hermetic (no keyring/DB lookups unless they opt in).
    pub load_saved_credentials: bool,
    /// Override for the OS keyring service name; unset uses
    /// `DEFAULT_KEYRING_SERVICE`. Tests set a throwaway name.
    pub keyring_service: Option<String>,
}

/// Public Microsoft Entra application id used for Microsoft sign-in by
/// default. This is a public OAuth client id, not a secret.
pub const BUNDLED_MICROSOFT_CLIENT_ID: &str = "00000000441cc96b";

/// Optional CurseForge API key embedded at build time. It comes from the
/// `VERDANT_CURSEFORGE_API_KEY` build environment variable so the secret never
/// has to be stored in the repository. A runtime `CURSEFORGE_API_KEY` or
/// `CF_API_KEY` still takes precedence when present.
pub const BUNDLED_CURSEFORGE_API_KEY: Option<&str> = option_env!("VERDANT_CURSEFORGE_API_KEY");

impl ServiceConfig {
    /// Configuration is read from environment variables. Release builds may
    /// embed a CurseForge key and the public Microsoft client id so users can
    /// sign in and browse CurseForge without any setup.
    pub fn from_env() -> Self {
        let env_nonempty = |key: &str| std::env::var(key).ok().filter(|v| !v.trim().is_empty());
        let cf_key = env_nonempty("CURSEFORGE_API_KEY")
            .or_else(|| env_nonempty("CF_API_KEY"))
            .or_else(|| {
                BUNDLED_CURSEFORGE_API_KEY
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .map(str::to_string)
            });
        let curseforge = cf_key.map(|api_key| CurseForgeConfig {
            api_key,
            base_url: env_nonempty("CURSEFORGE_BASE_URL")
                .unwrap_or_else(|| CF_DEFAULT_BASE_URL.into()),
        });
        Self {
            modrinth_base_url: env_nonempty("VERDANT_MODRINTH_BASE_URL"),
            curseforge,
            mojang_manifest_url: env_nonempty("VERDANT_MOJANG_MANIFEST_URL"),
            fabric_meta_url: env_nonempty("VERDANT_FABRIC_META_URL"),
            quilt_meta_url: env_nonempty("VERDANT_QUILT_META_URL"),
            forge_maven_url: env_nonempty("VERDANT_FORGE_MAVEN_URL"),
            neoforge_maven_url: env_nonempty("VERDANT_NEOFORGE_MAVEN_URL"),
            adoptium_base_url: env_nonempty("VERDANT_ADOPTIUM_BASE_URL"),
            skin_api_base_url: env_nonempty("VERDANT_SKIN_API_BASE_URL"),
            resources_base_url: env_nonempty("VERDANT_RESOURCES_BASE_URL"),
            microsoft_client_id: env_nonempty("VERDANT_MS_CLIENT_ID")
                .or_else(|| env_nonempty("MICROSOFT_CLIENT_ID")),
            bundled_microsoft_client_id: true,
            microsoft_auth_base: env_nonempty("VERDANT_MS_AUTH_BASE"),
            load_saved_credentials: false,
            keyring_service: None,
        }
    }
}

/// Result of an on-demand integration check ("Test connection" buttons).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct IntegrationTest {
    pub ok: bool,
    pub message: String,
}

/// Desktop-facing integration state. Secrets are never included: the
/// CurseForge key only appears as a source (`environment` or `keyring`). The
/// Microsoft client id is a public OAuth identifier and is echoed so the
/// Settings page can show which app is in use.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct IntegrationsConfig {
    pub curseforge_configured: bool,
    /// `"environment"` when CURSEFORGE_API_KEY / CF_API_KEY is set, `"keyring"`
    /// when the key was saved from Settings, `None` otherwise.
    pub curseforge_source: Option<String>,
    pub curseforge_base_url: Option<String>,
    pub microsoft_client_configured: bool,
    /// `"environment"` for VERDANT_MS_CLIENT_ID / MICROSOFT_CLIENT_ID,
    /// `"settings"` for a client id saved from Settings, `None` otherwise.
    pub microsoft_client_source: Option<String>,
    pub microsoft_client_id: Option<String>,
    /// True when the effective client id is a modern Entra app registration
    /// that can use browser sign-in (authorization code + PKCE loopback) as
    /// well as device code. False for the Nintendo Switch test id, which only
    /// supports the legacy device code flow.
    pub microsoft_browser_supported: bool,
}

/// Settings key (SQLite `settings` table) holding the Azure client id.
pub const MICROSOFT_CLIENT_SETTING: &str = "microsoft_client_id";
/// OS keyring entry (username under the Verdant service) holding the
/// CurseForge API key. Refresh tokens use the account id as entry name.
pub const CURSEFORGE_KEY_ENTRY: &str = "integration.curseforge_api_key";

/// Combines environment configuration with a saved CurseForge key. The
/// environment wins when both exist; the base URL always comes from the
/// environment when present (tests point it at mock servers).
pub fn effective_curseforge_config(
    env: Option<&CurseForgeConfig>,
    saved_key: Option<&str>,
) -> Option<CurseForgeConfig> {
    let env_key = env
        .map(|c| c.api_key.trim())
        .filter(|k| !k.is_empty())
        .map(str::to_string);
    let saved_key = saved_key
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .map(str::to_string);
    let api_key = env_key.or(saved_key)?;
    let base_url = env
        .map(|c| c.base_url.trim())
        .filter(|b| !b.is_empty())
        .unwrap_or(CF_DEFAULT_BASE_URL)
        .to_string();
    Some(CurseForgeConfig { api_key, base_url })
}

/// Azure application (client) ids are GUIDs: 8-4-4-4-12 hex digits.
pub fn is_client_id_guid(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    bytes.iter().enumerate().all(|(i, b)| match i {
        8 | 13 | 18 | 23 => *b == b'-',
        _ => b.is_ascii_hexdigit(),
    })
}

/// Accepted Microsoft sign-in ids: an Entra application GUID, or the public
/// Nintendo Switch test client id (device code only, for development).
pub fn is_valid_microsoft_client_id(value: &str) -> bool {
    is_client_id_guid(value) || verdant_providers::auth::is_switch_client_id(value)
}

/// Outcome of an install-style operation (pack install, content install,
/// update, version switch).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct InstallOutcome {
    pub installed: Vec<ContentRecord>,
    pub warnings: Vec<String>,
    pub conflicts: Vec<String>,
    /// Files CurseForge refuses to serve automatically (author-disallowed).
    pub manual: Vec<ManualDownload>,
    /// Instance created or modified by the operation (pack installs).
    pub instance: Option<InstanceRecord>,
}

/// UI-facing health snapshot used by the instance page banner.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HealthReport {
    pub ok: bool,
    /// Checking was skipped (instance running or not installed yet).
    pub skipped: bool,
    pub messages: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ConflictItem {
    pub id: String,
    pub name: String,
    pub filename: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ConflictReport {
    pub filename: String,
    pub items: Vec<ConflictItem>,
    pub reason: Option<String>,
}

/// A CurseForge file that cannot be fetched automatically. The UI opens the
/// URL in a browser and asks the user to place the downloaded file manually.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum ManualDownload {
    AuthorDisallowed {
        project_id: u64,
        file_id: u64,
        filename: String,
        web_url: String,
        message: String,
    },
    External {
        project_id: u64,
        file_id: u64,
        filename: String,
        url: String,
    },
}

impl ManualDownload {
    pub fn project_id(&self) -> u64 {
        match self {
            Self::AuthorDisallowed { project_id, .. } | Self::External { project_id, .. } => {
                *project_id
            }
        }
    }
    pub fn file_id(&self) -> u64 {
        match self {
            Self::AuthorDisallowed { file_id, .. } | Self::External { file_id, .. } => *file_id,
        }
    }
    pub fn filename(&self) -> &str {
        match self {
            Self::AuthorDisallowed { filename, .. } | Self::External { filename, .. } => filename,
        }
    }
    pub fn url(&self) -> &str {
        match self {
            Self::AuthorDisallowed { web_url, .. } => web_url,
            Self::External { url, .. } => url,
        }
    }
}

/// Resolved metadata for one CurseForge pack file.
#[derive(Debug, Clone)]
pub struct CfPackRequest {
    pub file: verdant_providers::curseforge::CfFile,
    /// `None` when CurseForge disallows automatic download; the caller turns
    /// this into a `ManualDownload` entry.
    pub url: Option<String>,
}

/// Everything needed to launch an instance after `prepare_instance`.
#[derive(Debug, Clone)]
pub struct PreparedProfile {
    pub instance: InstanceRecord,
    pub versions: Vec<VersionJson>,
    pub leaf_id: String,
    pub vanilla_id: String,
    pub classpath: Vec<PathBuf>,
    /// `versions/<vanilla_id>/<vanilla_id>.jar` — the actual game jar.
    pub client_jar: PathBuf,
    pub natives_dir: PathBuf,
    pub assets_dir: PathBuf,
    pub assets_index: String,
    pub game_dir: PathBuf,
    pub java_major: u32,
}

// ----------------------------------------------------------------------
// OS keyring helpers (Windows Credential Manager, macOS Keychain, Secret
// Service on Linux). Refresh tokens are stored keyed by account id; the
// CurseForge API key uses CURSEFORGE_KEY_ENTRY. Nothing here is written to
// the SQLite database.
// ----------------------------------------------------------------------

/// Default keyring service name. `ServiceConfig::keyring_service` can
/// override it: tests use a throwaway service so they never touch the
/// credentials of a real installation.
pub const DEFAULT_KEYRING_SERVICE: &str = "dev.verdant.launcher";

fn keyring_entry(service: &str, entry: &str) -> Result<keyring::Entry> {
    keyring::Entry::new(service, entry)
        .map_err(|e| Error::other(format!("OS keyring unavailable: {e}")))
}

pub fn store_credential(service: &str, entry: &str, secret: &str) -> Result<()> {
    keyring_entry(service, entry)?
        .set_password(secret)
        .map_err(|e| Error::other(format!("could not store credential in OS keyring: {e}")))
}

pub fn load_credential(service: &str, entry: &str) -> Result<Option<String>> {
    match keyring_entry(service, entry)?.get_password() {
        Ok(secret) => Ok(Some(secret)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(Error::other(format!("OS keyring error: {e}"))),
    }
}

pub fn delete_credential(service: &str, entry: &str) -> Result<()> {
    match keyring_entry(service, entry)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(Error::other(format!("OS keyring error: {e}"))),
    }
}

pub fn store_refresh_token(service: &str, account_id: &str, token: &str) -> Result<()> {
    store_credential(service, account_id, token)
}

pub fn load_refresh_token(service: &str, account_id: &str) -> Result<Option<String>> {
    load_credential(service, account_id)
}

pub fn delete_refresh_token(service: &str, account_id: &str) -> Result<()> {
    delete_credential(service, account_id)
}

pub fn format_uuid(raw: &str) -> String {
    let hex: String = raw.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if hex.len() == 32 {
        format!(
            "{}-{}-{}-{}-{}",
            &hex[0..8],
            &hex[8..12],
            &hex[12..16],
            &hex[16..20],
            &hex[20..32]
        )
    } else {
        raw.to_string()
    }
}

pub fn ready_marker(game_dir: &Path) -> PathBuf {
    game_dir.join(".verdant").join("ready.json")
}

pub fn fingerprint(inst: &InstanceRecord) -> String {
    format!(
        "{}|{}|{}|{}|{}",
        inst.mc_version,
        inst.loader.as_str(),
        inst.loader_version.clone().unwrap_or_default(),
        std::env::consts::OS,
        std::env::consts::ARCH
    )
}

pub fn load_ready_fingerprint(game_dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(ready_marker(game_dir)).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    value.get("fingerprint")?.as_str().map(str::to_string)
}

pub fn write_ready_marker(game_dir: &Path, inst: &InstanceRecord) -> Result<()> {
    let value = serde_json::json!({
        "fingerprint": fingerprint(inst),
        "instance_id": inst.id,
        "mc_version": inst.mc_version,
        "loader": inst.loader.as_str(),
        "loader_version": inst.loader_version,
    });
    verdant_core::fsutil::write_atomic(
        &ready_marker(game_dir),
        serde_json::to_string_pretty(&value)?.as_bytes(),
    )
}

pub fn write_launcher_profiles(game_dir: &Path) -> Result<()> {
    let path = game_dir.join("launcher_profiles.json");
    if path.is_file() {
        return Ok(());
    }
    std::fs::create_dir_all(game_dir)?;
    let value = serde_json::json!({
        "profiles": {},
        "selectedProfile": "",
        "clientToken": "",
        "launcherVersion": {"name": "Verdant", "format": 21}
    });
    verdant_core::fsutil::write_atomic(&path, serde_json::to_string_pretty(&value)?.as_bytes())
}

pub fn target_folder(kind: ContentKind) -> Result<&'static str> {
    kind.folder().ok_or_else(|| {
        Error::Unsupported(format!(
            "content type '{}' cannot be installed as a single file",
            kind.as_str()
        ))
    })
}

pub fn content_relative_path(record: &ContentRecord) -> Result<String> {
    if let Some(rel) = record.meta.get("relative_path").and_then(|v| v.as_str()) {
        return verdant_core::path_guard::normalize_relative(rel);
    }
    let folder = target_folder(record.kind)?;
    // Existing rows get strict validation (no silent basename stripping):
    // a malicious row must never be able to address a file outside its folder.
    let name = verdant_core::path_guard::normalize_relative(&record.filename)?;
    if name.contains('/') {
        return Err(Error::UnsafePath(format!(
            "content filename contains a path: {}",
            record.filename
        )));
    }
    Ok(format!("{folder}/{name}"))
}

/// Only the final path component is retained for remote-provided file names.
pub fn sanitize_basename(raw: &str) -> Result<String> {
    let name = raw.rsplit(['/', '\\']).next().unwrap_or(raw).trim();
    let validated = verdant_core::path_guard::normalize_relative(name)?;
    if validated.contains('/') {
        return Err(Error::UnsafePath(format!(
            "filename contains a path: {raw}"
        )));
    }
    Ok(validated)
}

pub fn disabled_path(path: &Path) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(".disabled");
    path.with_file_name(name)
}

/// Ensures a verified artifact is in the CAS and returns its SHA-512 blob id.
/// Reuses a valid existing destination file (seeding the CAS from it) before
/// falling back to a download into the staging directory.
#[allow(clippy::too_many_arguments)]
pub async fn ensure_blob(
    downloader: &Downloader,
    cas: &ContentStore,
    staging: &Path,
    url: &str,
    sha1: Option<&str>,
    sha512: Option<&str>,
    size: Option<u64>,
    existing: Option<&Path>,
    cancel: &CancellationToken,
) -> Result<String> {
    let want512 = sha512.map(str::to_ascii_lowercase);
    let want1 = sha1.map(str::to_ascii_lowercase);
    if let Some(want) = &want512 {
        if cas.has(want) {
            return Ok(want.clone());
        }
    }
    if let Some(dest) = existing.filter(|p| p.is_file()) {
        let meta = tokio::fs::metadata(dest).await?;
        let mut valid = size.is_none_or(|s| s == meta.len());
        if valid {
            if let Some(want) = &want512 {
                valid = verdant_core::hash::sha512_file(dest)
                    .await?
                    .eq_ignore_ascii_case(want);
            } else if let Some(want) = &want1 {
                valid = verdant_core::hash::sha1_file(dest)
                    .await?
                    .eq_ignore_ascii_case(want);
            }
        }
        if valid {
            let digest = verdant_core::hash::sha512_file(dest).await?;
            if cas.has(&digest) {
                return Ok(digest);
            }
            let seed = staging.join(format!("seed-{}.bin", uuid::Uuid::new_v4().simple()));
            tokio::fs::copy(dest, &seed).await?;
            return cas.insert_file(&seed, Some(&digest)).await;
        }
    }
    let temp = staging.join(format!("dl-{}.bin", uuid::Uuid::new_v4().simple()));
    let spec = DownloadSpec {
        url: url.to_string(),
        dest: temp.clone(),
        sha1: want1,
        sha512: want512.clone(),
        size,
    };
    downloader.download(&spec, cancel, |_, _| {}).await?;
    cas.insert_file(&temp, want512.as_deref()).await
}

/// Extracts a native jar into `natives_dir`, dropping excluded prefixes and
/// skipping directory entries. Paths are validated; symlinks are rejected.
pub fn extract_natives_jar(jar: &Path, natives_dir: &Path, excludes: &[String]) -> Result<()> {
    let file = std::fs::File::open(jar)?;
    let mut zip = zip::ZipArchive::new(file)
        .map_err(|e| Error::other(format!("bad native jar {}: {e}", jar.display())))?;
    std::fs::create_dir_all(natives_dir)?;
    let mut exclude_prefixes: Vec<String> = vec!["META-INF/".into()];
    for ex in excludes {
        let ex = ex.replace('\\', "/");
        exclude_prefixes.push(if ex.ends_with('/') {
            ex
        } else {
            format!("{ex}/")
        });
    }
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        let raw = entry.name().replace('\\', "/");
        if raw.ends_with('/') || entry.is_dir() {
            continue;
        }
        if exclude_prefixes.iter().any(|p| raw.starts_with(p.as_str())) {
            continue;
        }
        if let Some(mode) = entry.unix_mode() {
            if mode & 0o170000 == 0o120000 {
                return Err(Error::Archive(format!("symlink in native jar: {raw}")));
            }
        }
        let target = verdant_core::path_guard::safe_join(natives_dir, &raw)?;
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut out = std::fs::File::create(&target)?;
        std::io::copy(&mut entry, &mut out)?;
    }
    Ok(())
}

pub fn java_major_hint(chain: &[VersionJson], mc_version: &str) -> u32 {
    chain
        .iter()
        .rev()
        .find_map(|v| v.java_version.as_ref().map(|j| j.major_version))
        .unwrap_or_else(|| java_major_for_mc(mc_version))
}

pub fn assets_index_name(chain: &[VersionJson], mc_version: &str) -> String {
    chain
        .iter()
        .rev()
        .find_map(|v| {
            v.asset_index
                .as_ref()
                .map(|a| a.id.clone())
                .or_else(|| v.assets.clone())
        })
        .unwrap_or_else(|| mc_version.to_string())
}

/// Probes whether a candidate Java executable satisfies the requested major.
pub async fn java_satisfies(path: &Path, major: u32) -> Result<java::JavaInstall> {
    let install = java::probe_java(path).await?;
    if install.major < major {
        return Err(Error::invalid(format!(
            "Java at {} is version {}, but Java {major}+ is required",
            path.display(),
            install.major
        )));
    }
    Ok(install)
}

pub fn account_for_launch(account: &AccountRecord, token: &str) -> AccountRecord {
    let mut copy = account.clone();
    if copy.kind == verdant_core::model::AccountKind::Offline {
        // Offline tokens are never real secrets; keep the sentinel explicit.
        let _ = token;
    }
    // Nothing to mutate; placeholder for future session fields.
    copy.created_at = account.created_at;
    copy
}
