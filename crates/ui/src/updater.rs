//! Self-update via GitHub Releases.
//!
//! The launcher checks the latest public release of the repository. If a
//! newer version is available, it downloads the Windows setup asset and hands
//! off installation to NSIS after the current process exits.

use std::path::Path;
use std::process::Command;

use serde::{Deserialize, Serialize};
use tauri::AppHandle;

use verdant_core::{Error, Result};

use crate::AppState;

const LATEST_RELEASE_URL: &str = "https://api.github.com/repos/GetG8t/verdant/releases/latest";

#[derive(Clone, Debug, Serialize)]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub available: bool,
    pub title: String,
    pub notes: String,
    pub html_url: String,
    pub published_at: Option<String>,
    pub asset_name: Option<String>,
    pub asset_url: Option<String>,
    pub asset_size: Option<u64>,
}

#[derive(Deserialize)]
struct GithubRelease {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

pub async fn check_update(state: &AppState) -> Result<UpdateInfo> {
    let url = std::env::var("VERDANT_UPDATE_API_URL")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| LATEST_RELEASE_URL.to_string());
    let response = state
        .service
        .http
        .raw()
        .get(&url)
        .header("User-Agent", "Verdant-Launcher")
        .header("Accept", "application/vnd.github+json")
        .send()
        .await?;
    if !response.status().is_success() {
        return Err(Error::http(format!(
            "GitHub responded with HTTP {}",
            response.status().as_u16()
        )));
    }
    let release: GithubRelease = response.json().await?;
    let latest_version = normalize_version(&release.tag_name);
    let current_version = env!("CARGO_PKG_VERSION").to_string();
    let available = version_is_newer(&latest_version, &current_version);
    let asset = pick_installer_asset(&release.assets);
    Ok(UpdateInfo {
        current_version,
        latest_version,
        available,
        title: release
            .name
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| format!("Verdant {}", release.tag_name)),
        notes: release.body.unwrap_or_default(),
        html_url: release.html_url,
        published_at: release.published_at,
        asset_name: asset.as_ref().map(|asset| asset.name.clone()),
        asset_url: asset
            .as_ref()
            .map(|asset| asset.browser_download_url.clone()),
        asset_size: asset.as_ref().map(|asset| asset.size),
    })
}

/// Download the latest installer and schedule a silent NSIS install. The caller
/// should exit the application immediately so the installer can replace it.
pub async fn download_and_install_update(app: &AppHandle, state: &AppState) -> Result<()> {
    let update = check_update(state).await?;
    if !update.available {
        return Err(Error::invalid("Verdant is already up to date."));
    }
    let asset_url = update
        .asset_url
        .ok_or_else(|| Error::invalid("The latest release has no Windows installer asset."))?;
    let asset_name = update
        .asset_name
        .map(|name| sanitize_asset_name(&name))
        .ok_or_else(|| Error::invalid("The latest release has no Windows installer asset."))?;

    let response = state
        .service
        .http
        .raw()
        .get(&asset_url)
        .header("User-Agent", "Verdant-Launcher")
        .send()
        .await?;
    if !response.status().is_success() {
        return Err(Error::http(format!(
            "Update download failed with HTTP {}",
            response.status().as_u16()
        )));
    }
    let bytes = response.bytes().await?;
    let updates_dir = state.service.paths.temp_dir.join("updates");
    tokio::fs::create_dir_all(&updates_dir).await?;
    let installer_path = updates_dir.join(asset_name);
    tokio::fs::write(&installer_path, &bytes).await?;

    schedule_installer(&installer_path)?;
    app.exit(0);
    Ok(())
}

fn normalize_version(tag: &str) -> String {
    tag.trim()
        .trim_start_matches(['v', 'V'])
        .split('-')
        .next()
        .unwrap_or("")
        .to_string()
}

fn version_parts(version: &str) -> (u64, u64, u64) {
    let mut parts = version.split('.');
    let next = |parts: &mut std::str::Split<'_, char>| -> u64 {
        parts
            .next()
            .and_then(|part| part.trim().parse::<u64>().ok())
            .unwrap_or(0)
    };
    (next(&mut parts), next(&mut parts), next(&mut parts))
}

fn version_is_newer(candidate: &str, current: &str) -> bool {
    version_parts(candidate) > version_parts(current)
}

fn pick_installer_asset(assets: &[GithubAsset]) -> Option<&GithubAsset> {
    assets
        .iter()
        .find(|asset| {
            let name = asset.name.to_ascii_lowercase();
            name.ends_with("_x64-setup.exe") || name.ends_with("-x64-setup.exe")
        })
        .or_else(|| {
            assets.iter().find(|asset| {
                let name = asset.name.to_ascii_lowercase();
                name.ends_with("setup.exe")
            })
        })
}

fn sanitize_asset_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
        .collect();
    if cleaned.is_empty() {
        "verdant-update-setup.exe".into()
    } else {
        cleaned
    }
}

#[cfg(windows)]
fn schedule_installer(installer: &Path) -> Result<()> {
    let escaped = installer.to_string_lossy().replace('\'', "''");
    let script = format!(
        "Start-Sleep -Milliseconds 900; Start-Process -FilePath '{escaped}' -ArgumentList '/S','/R'"
    );
    Command::new("powershell")
        .args([
            "-NoProfile",
            "-WindowStyle",
            "Hidden",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &script,
        ])
        .spawn()?;
    Ok(())
}

#[cfg(not(windows))]
fn schedule_installer(_installer: &Path) -> Result<()> {
    Err(Error::Unsupported(
        "Automatic update installation is only supported on Windows.".into(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions_numerically() {
        assert!(version_is_newer("0.10.0", "0.2.0"));
        assert!(version_is_newer("0.2.1", "0.2.0"));
        assert!(!version_is_newer("0.2.0", "0.2.0"));
        assert!(!version_is_newer("0.1.9", "0.2.0"));
    }

    #[test]
    fn normalizes_release_tags() {
        assert_eq!(normalize_version("v0.2.1"), "0.2.1");
        assert_eq!(normalize_version("0.2.1-beta.1"), "0.2.1");
    }

    #[test]
    fn picks_the_nsis_installer_asset() {
        let assets = vec![
            GithubAsset {
                name: "Verdant_0.2.1_x64_portable.zip".into(),
                browser_download_url: "https://example.test/portable.zip".into(),
                size: 10,
            },
            GithubAsset {
                name: "Verdant_0.2.1_x64-setup.exe".into(),
                browser_download_url: "https://example.test/setup.exe".into(),
                size: 20,
            },
        ];
        let picked = pick_installer_asset(&assets).unwrap();
        assert_eq!(picked.name, "Verdant_0.2.1_x64-setup.exe");
    }

    #[test]
    fn sanitizes_asset_names() {
        assert_eq!(sanitize_asset_name("../evil/name.exe"), "..evilname.exe");
        assert_eq!(
            sanitize_asset_name("Verdant_0.2.1_x64-setup.exe"),
            "Verdant_0.2.1_x64-setup.exe"
        );
    }
}
