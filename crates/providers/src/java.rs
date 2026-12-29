use std::path::{Path, PathBuf};
use std::process::Stdio;

use serde::{Deserialize, Serialize};

use tokio_util::sync::CancellationToken;
use verdant_core::cas::Downloader;
use verdant_core::net::HttpClient;
use verdant_core::{Error, Result};

pub const DEFAULT_ADOPTIUM_URL: &str = "https://api.adoptium.net/v3";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct JavaInstall {
    pub path: PathBuf,
    pub major: u32,
    pub version: String,
}

/// Fallback mapping used when version metadata does not declare `javaVersion`.
/// Modern version JSONs are authoritative; this table covers old or custom
/// profiles.
pub fn java_major_for_mc(mc_version: &str) -> u32 {
    let version = mc_version.trim();
    let numeric: Vec<u32> = version
        .split(['.', '-', '_', ' '])
        .take(3)
        .map_while(|p| {
            let digits: String = p.chars().take_while(|c| c.is_ascii_digit()).collect();
            digits.parse::<u32>().ok()
        })
        .collect();
    if numeric.len() >= 2 && numeric[0] == 1 {
        let minor = numeric[1];
        let patch = numeric.get(2).copied().unwrap_or(0);
        return match minor {
            0 => 8,
            1..=16 => 8,
            17 => 17,
            20 if patch >= 5 => 21,
            18..=20 => 17,
            21..=25 => 21,
            _ => 21,
        };
    }
    // Year-based snapshots like 26w01a or 26.1: modern releases use Java 21+.
    21
}

#[derive(Debug, Clone, Deserialize)]
struct AdoptiumAsset {
    binary: AdoptiumBinary,
}

#[derive(Debug, Clone, Deserialize)]
struct AdoptiumBinary {
    package: AdoptiumPackage,
}

#[derive(Debug, Clone, Deserialize)]
struct AdoptiumPackage {
    checksum: String,
    link: String,
    name: String,
}

#[derive(Clone)]
pub struct AdoptiumClient {
    http: HttpClient,
    base_url: String,
}

impl AdoptiumClient {
    pub fn new(http: HttpClient) -> Self {
        Self {
            http,
            base_url: DEFAULT_ADOPTIUM_URL.into(),
        }
    }

    pub fn with_base_url(http: HttpClient, base_url: impl Into<String>) -> Self {
        Self {
            http,
            base_url: base_url.into().trim_end_matches('/').to_string(),
        }
    }

    fn os_param() -> &'static str {
        if cfg!(target_os = "windows") {
            "windows"
        } else if cfg!(target_os = "macos") {
            "mac"
        } else {
            "linux"
        }
    }

    fn arch_param() -> &'static str {
        if cfg!(target_arch = "aarch64") {
            "aarch64"
        } else if cfg!(target_arch = "x86") {
            "x86"
        } else {
            "x64"
        }
    }

    /// Queries the latest Temurin JRE for `major` on the current platform.
    async fn latest_jre(&self, major: u32) -> Result<AdoptiumAsset> {
        let url = format!(
            "{}/assets/latest/{major}/hotspot?architecture={}&image_type=jre&os={}&vendor=eclipse",
            self.base_url,
            Self::arch_param(),
            Self::os_param()
        );
        let assets: Vec<AdoptiumAsset> = self.http.get_json(&url, &[]).await?;
        let asset = assets.into_iter().next().ok_or_else(|| {
            Error::NotFound(format!(
                "Adoptium has no JRE {major} for {} {}",
                Self::os_param(),
                Self::arch_param()
            ))
        })?;
        Ok(asset)
    }

    /// Ensures a managed Temurin runtime exists under `runtimes_dir` and returns
    /// the Java executable. Downloads are checksum-verified, extracted with the
    /// safe archive routines and never executed from a temp directory.
    pub async fn ensure_runtime(
        &self,
        major: u32,
        runtimes_dir: &Path,
        downloader: &Downloader,
        cancel: &CancellationToken,
    ) -> Result<JavaInstall> {
        let install_dir = runtimes_dir.join(temp_dir_name(major));
        if let Some(java) = find_java_in(&install_dir) {
            let install = probe_java(&java).await?;
            if install.major >= major {
                return Ok(install);
            }
        }
        let asset = self.latest_jre(major).await?;
        let file_name = sanitize_package_name(&asset.binary.package.name);
        let temp_dir = tempfile::Builder::new()
            .prefix("verdant-jre-")
            .tempdir_in(runtimes_dir)
            .map_err(Error::Io)?;
        let archive_path = temp_dir.path().join(&file_name);
        let spec = verdant_core::cas::DownloadSpec {
            url: asset.binary.package.link.clone(),
            dest: archive_path.clone(),
            sha1: None,
            sha512: None,
            size: None,
        };
        downloader
            .download(&spec, cancel, |_, _| {})
            .await
            .map_err(|e| Error::other(format!("failed to download Java {major}: {e}")))?;
        let actual = verdant_core::hash::sha256_file(&archive_path).await?;
        if !actual.eq_ignore_ascii_case(&asset.binary.package.checksum) {
            return Err(Error::Integrity(format!(
                "Adoptium checksum mismatch for {file_name}: expected {}, got {actual}",
                asset.binary.package.checksum
            )));
        }
        let extract_dir = temp_dir.path().join("extract");
        let archive = archive_path.clone();
        let extract_target = extract_dir.clone();
        tokio::task::spawn_blocking(move || {
            let limits = verdant_core::archive::ArchiveLimits {
                max_entries: 50_000,
                max_total_bytes: 2 * 1024 * 1024 * 1024,
                max_entry_bytes: 1024 * 1024 * 1024,
                max_compression_ratio: 10_000,
            };
            if file_name.ends_with(".zip") {
                verdant_core::archive::extract_zip_safe(&archive, &extract_target, &limits)
            } else {
                verdant_core::archive::extract_tar_gz_safe(&archive, &extract_target, &limits)
            }
        })
        .await??;
        if find_java_in(&extract_dir).is_none() {
            return Err(Error::Other(format!(
                "downloaded JRE {major} contains no java executable"
            )));
        }
        // `extract_dir` is the canonical macOS bundle layout (or a single
        // top-level folder on other systems); `find_java_in` resolves both.
        if install_dir.exists() {
            tokio::fs::remove_dir_all(&install_dir).await?;
        }
        if let Some(parent) = install_dir.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        tokio::fs::rename(&extract_dir, &install_dir)
            .await
            .map_err(|_| {
                Error::Other(format!(
                    "could not move extracted Java from {} to {}",
                    extract_dir.display(),
                    install_dir.display()
                ))
            })?;
        let java = find_java_in(&install_dir)
            .ok_or_else(|| Error::Other("installed JRE has no java executable".into()))?;
        let probe = probe_java(&java).await?;
        Ok(probe)
    }
}

fn sanitize_package_name(raw: &str) -> String {
    let name = raw.rsplit(['/', '\\']).next().unwrap_or(raw);
    let name = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        .collect::<String>();
    if name.is_empty() {
        "java-runtime.zip".into()
    } else {
        name
    }
}

/// Directory name for a managed runtime.
pub fn temp_dir_name(major: u32) -> String {
    format!("temurin-{major}")
}

/// Finds a Java executable inside a runtime tree (`bin/java.exe` or `bin/java`).
/// Handles the macOS bundle layout (`Contents/Home/bin/java`) as well.
pub fn find_java_in(root: &Path) -> Option<PathBuf> {
    let exe = if cfg!(windows) { "java.exe" } else { "java" };
    let direct = root.join("bin").join(exe);
    if direct.is_file() {
        return Some(direct);
    }
    let bundle = root.join("Contents").join("Home").join("bin").join(exe);
    if bundle.is_file() {
        return Some(bundle);
    }
    let entries = std::fs::read_dir(root).ok()?;
    for entry in entries.flatten() {
        let base = entry.path();
        for candidate in [
            base.join("bin").join(exe),
            base.join("Contents").join("Home").join("bin").join(exe),
        ] {
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Parses `java -version` output. Handles `"1.8.0_402"` and `"21.0.5"`.
pub fn parse_java_version(output: &str) -> Option<(u32, String)> {
    let start = output.find('"')? + 1;
    let end = output[start..].find('"')? + start;
    let version = output[start..end].to_string();
    let major = if let Some(rest) = version.strip_prefix("1.") {
        rest.split(['.', '_', '-']).next()?.parse::<u32>().ok()?
    } else {
        version
            .split(['.', '_', '-', '+'])
            .next()?
            .parse::<u32>()
            .ok()?
    };
    Some((major, version))
}

pub async fn probe_java(executable: &Path) -> Result<JavaInstall> {
    let mut cmd = tokio::process::Command::new(executable);
    cmd.arg("-version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        cmd.creation_flags(0x0800_0000);
    }
    let output = cmd
        .output()
        .await
        .map_err(|e| Error::Other(format!("failed to run {}: {e}", executable.display())))?;
    if !output.status.success() {
        return Err(Error::Other(format!(
            "{} -version exited with {}",
            executable.display(),
            output.status
        )));
    }
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let (major, version) = parse_java_version(&combined).ok_or_else(|| {
        Error::Other(format!(
            "could not parse Java version from {}",
            executable.display()
        ))
    })?;
    Ok(JavaInstall {
        path: executable.to_path_buf(),
        major,
        version,
    })
}

/// Candidate Java executables from `JAVA_HOME` and `PATH`.
pub async fn discover_system_java() -> Vec<JavaInstall> {
    let mut found = Vec::new();
    let exe = if cfg!(windows) { "java.exe" } else { "java" };
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(home) = std::env::var_os("JAVA_HOME") {
        candidates.push(PathBuf::from(home).join("bin").join(exe));
    }
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            let candidate = dir.join(exe);
            if candidate.is_file() {
                candidates.push(candidate);
            }
        }
    }
    for candidate in candidates {
        if !candidate.is_file() {
            continue;
        }
        if let Ok(install) = probe_java(&candidate).await {
            if !found.iter().any(|i: &JavaInstall| i.path == install.path) {
                found.push(install);
            }
        }
    }
    found
}

/// Resolution order: explicit path, managed runtime matching `major`, matching
/// system Java, then an Adoptium download. Returns the selected Java and
/// whether it was downloaded.
pub async fn resolve_java(
    explicit_path: Option<&Path>,
    major: u32,
    runtimes_dir: &Path,
    adoptium: &AdoptiumClient,
    downloader: &Downloader,
    cancel: &CancellationToken,
) -> Result<JavaInstall> {
    if let Some(path) = explicit_path {
        let install = probe_java(path).await?;
        return Ok(install);
    }
    if let Some(java) = find_java_in(&runtimes_dir.join(temp_dir_name(major))) {
        if let Ok(install) = probe_java(&java).await {
            if install.major >= major {
                return Ok(install);
            }
        }
    }
    if let Some(system) = discover_system_java()
        .await
        .into_iter()
        .find(|j| j.major == major)
    {
        return Ok(system);
    }
    adoptium
        .ensure_runtime(major, runtimes_dir, downloader, cancel)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use verdant_core::db::Db;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[test]
    fn java_major_fallback_mapping() {
        assert_eq!(java_major_for_mc("1.21.1"), 21);
        assert_eq!(java_major_for_mc("1.20.6"), 21);
        assert_eq!(java_major_for_mc("1.20.4"), 17);
        assert_eq!(java_major_for_mc("1.18.2"), 17);
        assert_eq!(java_major_for_mc("1.16.5"), 8);
        assert_eq!(java_major_for_mc("1.7.10"), 8);
    }

    #[test]
    fn parses_java_version_strings() {
        assert_eq!(
            parse_java_version("openjdk version \"21.0.5\" 2024-10-15"),
            Some((21, "21.0.5".into()))
        );
        assert_eq!(
            parse_java_version("java version \"1.8.0_402\""),
            Some((8, "1.8.0_402".into()))
        );
        assert_eq!(parse_java_version("garbage"), None);
    }

    #[tokio::test]
    async fn adoptium_latest_jre_selects_platform_asset() {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Db::open(&dir.path().join("db.sqlite")).unwrap());
        let http = HttpClient::new(db).unwrap();
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/assets/latest/21/hotspot"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([{
                "binary": {
                    "os": "windows", "architecture": "x64", "image_type": "jre",
                    "package": {
                        "checksum": "a".repeat(64),
                        "link": "https://github.com/adoptium/temurin21-binaries/releases/download/jdk-21.0.5%2B11/OpenJDK21U-jre_x64_windows_hotspot_21.0.5_11.zip",
                        "name": "OpenJDK21U-jre_x64_windows_hotspot_21.0.5_11.zip",
                        "size": 1000
                    }
                },
                "release_name": "jdk-21.0.5+11",
                "version": {"semver": "21.0.5+11"}
            }])))
            .mount(&server)
            .await;
        let adoptium = AdoptiumClient::with_base_url(http, server.uri());
        let asset = adoptium.latest_jre(21).await.unwrap();
        assert!(asset.binary.package.checksum.starts_with('a'));
        assert!(asset.binary.package.name.ends_with(".zip"));
        let requests = server.received_requests().await.unwrap();
        assert!(requests[0].url.query().unwrap().contains("image_type=jre"));
        assert!(requests[0].url.query().unwrap().contains("vendor=eclipse"));
    }

    #[test]
    fn package_name_is_sanitized() {
        assert_eq!(
            sanitize_package_name("OpenJDK21U-jre_x64_windows_hotspot_21.0.5_11.zip"),
            "OpenJDK21U-jre_x64_windows_hotspot_21.0.5_11.zip"
        );
        assert_eq!(sanitize_package_name("../../evil.zip"), "evil.zip");
        assert_eq!(sanitize_package_name("!!!"), "java-runtime.zip");
    }
}
