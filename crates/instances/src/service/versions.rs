use serde::Serialize;
use verdant_core::model::Loader;
use verdant_core::{Error, Result};

use super::LauncherService;

const FORGE_METADATA: &str =
    "https://maven.minecraftforge.net/net/minecraftforge/forge/maven-metadata.xml";
const NEOFORGE_METADATA: &str =
    "https://maven.neoforged.net/releases/net/neoforged/neoforge/maven-metadata.xml";
const LEGACY_NEOFORGE_METADATA: &str =
    "https://maven.neoforged.net/releases/net/neoforged/forge/maven-metadata.xml";

#[derive(Serialize)]
pub struct McVersionInfo {
    id: String,
    kind: String,
    release_time: Option<String>,
    latest: bool,
}

impl LauncherService {
    pub async fn list_minecraft_versions(
        &self,
        include_snapshots: bool,
    ) -> Result<Vec<McVersionInfo>> {
        let manifest = self.mojang.manifest().await?;
        Ok(manifest
            .versions
            .into_iter()
            .filter(|v| v.kind == "release" || (include_snapshots && v.kind == "snapshot"))
            .map(|v| McVersionInfo {
                latest: v.id == manifest.latest.release || v.id == manifest.latest.snapshot,
                id: v.id,
                kind: v.kind,
                release_time: v.release_time,
            })
            .collect())
    }

    pub async fn list_loader_versions(&self, loader: Loader, mc: &str) -> Result<Vec<String>> {
        if mc.is_empty()
            || !mc
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'_'))
        {
            return Err(Error::invalid("invalid Minecraft version"));
        }
        let (url, prefix, keep_prefix) = match loader {
            Loader::Vanilla => return Ok(Vec::new()),
            Loader::Fabric | Loader::Quilt => {
                let result = match loader {
                    Loader::Fabric => self.loaders.fabric_loader_versions(mc).await,
                    _ => self.loaders.quilt_loader_versions(mc).await,
                };
                return match result {
                    Err(Error::NotFound(_)) => Ok(Vec::new()),
                    result => result,
                };
            }
            Loader::Forge => (
                self.config
                    .forge_maven_url
                    .as_deref()
                    .unwrap_or(FORGE_METADATA),
                format!("{mc}-"),
                false,
            ),
            Loader::NeoForge if mc == "1.20.1" => {
                (LEGACY_NEOFORGE_METADATA, format!("{mc}-"), false)
            }
            Loader::NeoForge => {
                let parts: Vec<_> = mc.split('.').collect();
                let prefix = match parts.as_slice() {
                    ["1", minor] => format!("{minor}.0."),
                    ["1", minor, patch] => format!("{minor}.{patch}."),
                    [year, drop] => format!("{year}.{drop}."),
                    [year, drop, patch] => format!("{year}.{drop}.{patch}."),
                    _ => return Ok(Vec::new()),
                };
                if !prefix.bytes().all(|c| c.is_ascii_digit() || c == b'.') {
                    return Ok(Vec::new());
                }
                (
                    self.config
                        .neoforge_maven_url
                        .as_deref()
                        .unwrap_or(NEOFORGE_METADATA),
                    prefix,
                    true,
                )
            }
        };
        let response = self.http.get_cached(url, &[]).await?;
        let xml = std::str::from_utf8(&response.body)
            .map_err(|_| Error::invalid("invalid Maven metadata encoding"))?;
        maven_versions(xml, &prefix, keep_prefix)
    }
}

fn maven_versions(xml: &str, prefix: &str, keep_prefix: bool) -> Result<Vec<String>> {
    let versions = xml
        .split_once("<versions>")
        .and_then(|(_, tail)| tail.split_once("</versions>"))
        .ok_or_else(|| Error::invalid("missing versions in Maven metadata"))?
        .0;
    let mut entries: Vec<_> = versions
        .split("<version>")
        .skip(1)
        .filter_map(|entry| entry.split_once("</version>"))
        .filter_map(|(entry, _)| {
            let version = entry.trim();
            let suffix = version.strip_prefix(prefix)?;
            let (numbers, preview) = suffix.split_once('-').unwrap_or((suffix, ""));
            if !preview
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
            {
                return None;
            }
            let key = numbers
                .split('.')
                .map(str::parse::<u32>)
                .collect::<std::result::Result<Vec<_>, _>>()
                .ok()?;
            Some((
                preview.is_empty(),
                key,
                if keep_prefix { version } else { suffix },
            ))
        })
        .collect();
    entries.sort_unstable_by(|a, b| b.cmp(a));
    entries.dedup();
    Ok(entries
        .into_iter()
        .map(|(_, _, version)| version.to_owned())
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maven_versions_match_exact_game_prefix_and_sort_numerically() {
        let metadata = "<versions><version>1.21.1-52.1.2</version><version>1.21.10-53.0.0</version><version>1.21.1-52.1.10</version><version>1.21.1-52.2.0-beta</version></versions>";
        assert_eq!(
            maven_versions(metadata, "1.21.1-", false).unwrap(),
            ["52.1.10", "52.1.2", "52.2.0-beta"]
        );
        assert_eq!(
            maven_versions(
                "<versions><version>21.1.88</version></versions>",
                "21.1.",
                true
            )
            .unwrap(),
            ["21.1.88"]
        );
    }
}
