//! Import instances and skins from other Minecraft launchers.
//!
//! Scanning is strictly read-only: the original launcher's folders are never
//! modified or moved. Importing copies the user content (mods, configs, saves,
//! resource packs, shader packs and options) into a new Verdant instance.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine;
use serde::Serialize;
use sha1::{Digest, Sha1};
use serde_json::Value;

use verdant_core::model::{InstanceRecord, Loader};
use verdant_core::{Error, Result};

use super::LauncherService;

const SKIN_PNG_LIMIT: u64 = 1024 * 1024;

#[derive(Debug, Clone, Serialize)]
pub struct ExternalInstance {
    pub id: String,
    pub source: String,
    pub source_key: String,
    pub name: String,
    pub mc_version: String,
    pub loader: Loader,
    pub loader_version: Option<String>,
    pub path: String,
    pub mods: usize,
    pub worlds: usize,
    pub resource_packs: usize,
    pub shader_packs: usize,
    pub max_memory_mb: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExternalSkin {
    pub id: String,
    pub source: String,
    pub source_key: String,
    pub name: String,
    pub variant: String,
    pub preview: String,
    pub path: String,
    #[serde(skip)]
    pub raw: Option<Vec<u8>>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ExternalImportScan {
    pub instances: Vec<ExternalInstance>,
    pub skins: Vec<ExternalSkin>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExternalImportResult {
    pub imported: Vec<InstanceRecord>,
    pub skipped: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExternalSkinImportResult {
    pub imported: Vec<verdant_core::model::SkinRecord>,
    pub skipped: Vec<String>,
}

#[derive(Debug, Default, Clone)]
struct SearchRoots {
    modrinth: Vec<PathBuf>,
    prism: Vec<PathBuf>,
    multimc: Vec<PathBuf>,
    curseforge: Vec<PathBuf>,
    gdlauncher: Vec<PathBuf>,
    official: Vec<PathBuf>,
}

fn push_unique(list: &mut Vec<PathBuf>, path: PathBuf) {
    if path.as_os_str().is_empty() {
        return;
    }
    if !list.iter().any(|existing| existing == &path) {
        list.push(path);
    }
}

impl SearchRoots {
    fn discover() -> Self {
        let mut roots = SearchRoots::default();
        #[cfg(windows)]
        {
            if let Some(appdata) = std::env::var_os("APPDATA").map(PathBuf::from) {
                push_unique(&mut roots.modrinth, appdata.join("ModrinthApp").join("profiles"));
                push_unique(&mut roots.prism, appdata.join("PrismLauncher").join("instances"));
                push_unique(&mut roots.multimc, appdata.join("MultiMC").join("instances"));
                push_unique(&mut roots.gdlauncher, appdata.join("gdlauncher_next").join("instances"));
                push_unique(&mut roots.gdlauncher, appdata.join("gdlauncher").join("instances"));
                push_unique(&mut roots.gdlauncher, appdata.join("GDLauncher").join("instances"));
                push_unique(&mut roots.gdlauncher, appdata.join(".gdlauncher").join("instances"));
                push_unique(&mut roots.official, appdata.join(".minecraft"));
                push_unique(&mut roots.curseforge, appdata.join("CurseForge").join("minecraft").join("Instances"));
                push_unique(&mut roots.curseforge, appdata.join("CurseForge").join("Instances"));
                push_unique(&mut roots.curseforge, appdata.join(".curseforge").join("minecraft").join("Instances"));
            }
            if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
                push_unique(&mut roots.modrinth, local.join("ModrinthApp").join("profiles"));
                push_unique(&mut roots.curseforge, local.join("CurseForge").join("minecraft").join("Instances"));
            }
            if let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
                push_unique(
                    &mut roots.curseforge,
                    home.join("curseforge").join("minecraft").join("Instances"),
                );
                push_unique(
                    &mut roots.curseforge,
                    home.join("Documents").join("curseforge").join("minecraft").join("Instances"),
                );
                push_unique(&mut roots.gdlauncher, home.join(".gdlauncher").join("instances"));
                push_unique(&mut roots.multimc, home.join("MultiMC").join("instances"));
            }
        }
        #[cfg(target_os = "macos")]
        {
            if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
                let support = home.join("Library").join("Application Support");
                push_unique(&mut roots.modrinth, support.join("ModrinthApp").join("profiles"));
                push_unique(&mut roots.prism, support.join("PrismLauncher").join("instances"));
                push_unique(&mut roots.multimc, support.join("MultiMC").join("instances"));
                push_unique(&mut roots.gdlauncher, support.join("gdlauncher_next").join("instances"));
                push_unique(&mut roots.gdlauncher, support.join("gdlauncher").join("instances"));
                push_unique(&mut roots.gdlauncher, support.join("GDLauncher").join("instances"));
                push_unique(&mut roots.official, support.join("minecraft"));
                push_unique(
                    &mut roots.curseforge,
                    home.join("Documents").join("curseforge").join("minecraft").join("Instances"),
                );
                push_unique(
                    &mut roots.curseforge,
                    support.join("CurseForge").join("minecraft").join("Instances"),
                );
                push_unique(&mut roots.multimc, home.join("MultiMC").join("instances"));
            }
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
                push_unique(&mut roots.modrinth, home.join(".config").join("ModrinthApp").join("profiles"));
                push_unique(&mut roots.modrinth, home.join(".local").join("share").join("ModrinthApp").join("profiles"));
                push_unique(&mut roots.modrinth, home.join(".var").join("app").join("com.modrinth.Theseus").join("data").join("ModrinthApp").join("profiles"));
                push_unique(&mut roots.prism, home.join(".local").join("share").join("PrismLauncher").join("instances"));
                push_unique(&mut roots.prism, home.join(".var").join("app").join("org.prismlauncher.PrismLauncher").join("data").join("PrismLauncher").join("instances"));
                push_unique(&mut roots.multimc, home.join(".local").join("share").join("MultiMC").join("instances"));
                push_unique(&mut roots.gdlauncher, home.join(".config").join("gdlauncher_next").join("instances"));
                push_unique(&mut roots.gdlauncher, home.join(".local").join("share").join("gdlauncher_next").join("instances"));
                push_unique(&mut roots.official, home.join(".minecraft"));
                push_unique(&mut roots.curseforge, home.join("curseforge").join("minecraft").join("Instances"));
                push_unique(&mut roots.curseforge, home.join(".local").join("share").join("CurseForge").join("minecraft").join("Instances"));
            }
        }
        roots
    }
}

fn read_json(path: &Path) -> Option<Value> {
    fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
}

fn value_string(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => {
            let trimmed = text.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        }
        Value::Number(number) => Some(number.to_string()),
        Value::Object(map) => {
            for key in ["id", "version", "version_number", "name"] {
                if let Some(text) = map.get(key).and_then(value_string) {
                    return Some(text);
                }
            }
            None
        }
        _ => None,
    }
}

fn json_string(value: &Value, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(found) = value.get(*key).and_then(value_string) {
            return Some(found);
        }
    }
    None
}

fn looks_like_mc_version(text: &str) -> bool {
    let mut parts = text.split('.');
    let Some(first) = parts.next() else { return false };
    first.chars().all(|c| c.is_ascii_digit())
        && first.len() <= 2
        && parts.next().is_some()
        && text.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

fn version_token(text: &str, mc_version: Option<&str>) -> Option<String> {
    let mut tokens: Vec<&str> = text
        .split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '.' | '+' | '_')))
        .filter(|token| !token.is_empty())
        .collect();
    if let Some(mc) = mc_version {
        tokens.retain(|token| !token.eq_ignore_ascii_case(mc));
    }
    tokens
        .into_iter()
        .find(|token| token.chars().next().is_some_and(|c| c.is_ascii_digit()) && token.contains('.'))
        .map(|token| token.trim_matches('.').to_string())
}

fn parse_loader(value: &str, mc_version: Option<&str>) -> (Loader, Option<String>) {
    let lower = value.to_ascii_lowercase();
    let (loader, marker) = if let Some(pos) = lower.find("neoforge") {
        (Loader::NeoForge, pos + "neoforge".len())
    } else if let Some(pos) = lower.find("neo-forge") {
        (Loader::NeoForge, pos + "neo-forge".len())
    } else if let Some(pos) = lower.find("neo_forge") {
        (Loader::NeoForge, pos + "neo_forge".len())
    } else if let Some(pos) = lower.find("fabric") {
        (Loader::Fabric, pos + "fabric".len())
    } else if let Some(pos) = lower.find("quilt") {
        (Loader::Quilt, pos + "quilt".len())
    } else if let Some(pos) = lower.find("forge") {
        (Loader::Forge, pos + "forge".len())
    } else {
        return (Loader::Vanilla, None);
    };
    let mut tail = value[marker..].trim_matches(|c: char| matches!(c, '-' | '_' | ' ' | ':' | '/'));
    // Common labels such as "fabric-loader-0.16.10" or "Fabric 0.16.10".
    for prefix in ["loader-", "loader_", "loader ", "version "] {
        if tail.to_ascii_lowercase().starts_with(prefix) {
            tail = &tail[prefix.len()..];
        }
    }
    let version = version_token(tail, mc_version);
    (loader, version)
}

fn loader_from_version(pack: &Value) -> (Loader, Option<String>, Option<String>) {
    let mut mc = pack
        .get("components")
        .and_then(Value::as_array)
        .and_then(|components| {
            components.iter().find_map(|component| {
                let uid = component.get("uid").and_then(Value::as_str)?;
                (uid.eq_ignore_ascii_case("net.minecraft"))
                    .then(|| component.get("version").and_then(value_string))
                    .flatten()
            })
        });
    if mc.is_none() {
        mc = json_string(pack, &["game_version", "mc_version", "minecraft_version", "gameVersion"]);
    }
    let mut loader = Loader::Vanilla;
    let mut loader_version = None;
    if let Some(components) = pack.get("components").and_then(Value::as_array) {
        for component in components {
            let Some(uid) = component.get("uid").and_then(Value::as_str) else { continue };
            let lower = uid.to_ascii_lowercase();
            let mapped = if lower.contains("fabric-loader") || lower.contains("fabric_loader") {
                Some(Loader::Fabric)
            } else if lower.contains("quilt-loader") || lower.contains("quilt_loader") {
                Some(Loader::Quilt)
            } else if lower.contains("neoforge") || lower.contains("neo-forge") {
                Some(Loader::NeoForge)
            } else if lower.contains("minecraftforge") || lower == "net.minecraftforge" {
                Some(Loader::Forge)
            } else {
                None
            };
            if let Some(found) = mapped {
                loader = found;
                loader_version = component.get("version").and_then(value_string);
                break;
            }
        }
    }
    (loader, loader_version, mc)
}

fn ini_value(path: &Path, wanted: &str) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { continue };
        if key.trim().eq_ignore_ascii_case(wanted) {
            let value = value.trim();
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

fn directories(root: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            out.push(entry.path());
        }
    }
    out.sort();
    out
}

fn count_files(dir: &Path, extensions: &[&str]) -> usize {
    let Ok(entries) = fs::read_dir(dir) else { return 0 };
    entries
        .flatten()
        .filter(|entry| {
            let path = entry.path();
            if path.is_file() {
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
                extensions.is_empty() || extensions.iter().any(|ext| name.ends_with(ext))
            } else {
                false
            }
        })
        .count()
}

fn count_entries(dir: &Path) -> usize {
    let Ok(entries) = fs::read_dir(dir) else { return 0 };
    entries
        .flatten()
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().to_string();
            !name.starts_with('.') && !name.ends_with(".disabled")
        })
        .count()
}

fn stable_id(prefix: &str, seed: &str) -> String {
    let mut hasher = Sha1::new();
    hasher.update(seed.as_bytes());
    let digest = hasher.finalize();
    format!("{}:{}", prefix, digest[..6].iter().map(|b| format!("{:02x}", b)).collect::<String>())
}

fn unique_instance_name(base: &str, existing: &mut HashSet<String>) -> String {
    let cleaned: String = base
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(60)
        .collect();
    let base = if cleaned.is_empty() { "Imported instance".to_string() } else { cleaned };
    if existing.insert(base.to_ascii_lowercase()) {
        return base;
    }
    for index in 2..=999 {
        let suffix = format!(" ({index})");
        let stem: String = base.chars().take(60 - suffix.len()).collect();
        let candidate = format!("{stem}{suffix}");
        if existing.insert(candidate.to_ascii_lowercase()) {
            return candidate;
        }
    }
    let unique = format!("{} ({})", base, uuid::Uuid::new_v4().simple());
    existing.insert(unique.to_ascii_lowercase());
    unique
}

fn game_dir_for(root: &Path) -> PathBuf {
    for folder in ["minecraft", ".minecraft"] {
        let candidate = root.join(folder);
        if candidate.is_dir() {
            return candidate;
        }
    }
    root.to_path_buf()
}

fn push_instance(
    out: &mut Vec<ExternalInstance>,
    source: &str,
    source_key: &str,
    name: String,
    mc_version: String,
    loader: Loader,
    loader_version: Option<String>,
    game_dir: &Path,
    max_memory_mb: Option<u32>,
) {
    if !game_dir.is_dir() || mc_version.trim().is_empty() {
        return;
    }
    let path_string = game_dir.to_string_lossy().to_string();
    if out.iter().any(|existing| existing.path == path_string) {
        return;
    }
    let id = stable_id("instance", &format!("{source_key}:{path_string}"));
    out.push(ExternalInstance {
        id,
        source: source.to_string(),
        source_key: source_key.to_string(),
        name: if name.trim().is_empty() { "Minecraft instance".into() } else { name.trim().to_string() },
        mc_version,
        loader,
        loader_version,
        path: path_string,
        mods: count_files(&game_dir.join("mods"), &["jar", "zip"]),
        worlds: count_entries(&game_dir.join("saves")),
        resource_packs: count_entries(&game_dir.join("resourcepacks")),
        shader_packs: count_entries(&game_dir.join("shaderpacks")),
        max_memory_mb,
    });
}

fn scan_modrinth(roots: &[PathBuf], out: &mut Vec<ExternalInstance>) {
    for root in roots {
        for dir in std::iter::once(root.clone()).chain(directories(root)) {
            let Some(profile) = read_json(&dir.join("profile.json")) else { continue };
            let name = json_string(&profile, &["name", "profile_name"])
                .or_else(|| dir.file_name().map(|n| n.to_string_lossy().to_string()))
                .unwrap_or_else(|| "Modrinth instance".into());
            let mc = json_string(&profile, &["game_version", "mc_version", "minecraft_version", "version"]);
            let raw_loader = profile
                .get("loader")
                .and_then(value_string)
                .or_else(|| json_string(&profile, &["loader_type", "mod_loader"]))
                .unwrap_or_default();
            let loader_version_value = profile
                .get("loader_version")
                .and_then(value_string)
                .or_else(|| json_string(&profile, &["loader_version"]));
            let mc_for_parse = mc.clone();
            let (loader, parsed_version) = parse_loader(&raw_loader, mc_for_parse.as_deref());
            let loader_version = loader_version_value.or(parsed_version);
            if let Some(mc) = mc {
                push_instance(
                    out,
                    "Modrinth App",
                    "modrinth",
                    name,
                    mc,
                    loader,
                    loader_version,
                    &dir,
                    None,
                );
            }
        }
    }
}

fn scan_modrinth_db(root: &Path, out: &mut Vec<ExternalInstance>) {
    let Some(parent) = root.parent() else { return };
    let db_path = parent.join("app.db");
    if !db_path.is_file() {
        return;
    }
    let Ok(conn) = rusqlite::Connection::open_with_flags(
        &db_path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) else {
        return;
    };
    let Ok(mut stmt) = conn.prepare(
        "SELECT i.name, i.path, cs.game_version, cs.loader, cs.loader_version          FROM instances i JOIN instance_content_sets cs ON cs.instance_id = i.id",
    ) else {
        return;
    };
    let rows = stmt.query_map([], |row| {
        Ok((
            row.get::<_, Option<String>>(0)?,
            row.get::<_, Option<String>>(1)?,
            row.get::<_, Option<String>>(2)?,
            row.get::<_, Option<String>>(3)?,
            row.get::<_, Option<String>>(4)?,
        ))
    });
    let Ok(rows) = rows else { return };
    for row in rows.flatten() {
        let (name, relative_path, game_version, loader_name, loader_version) = row;
        let Some(game_version) = game_version.filter(|value| !value.trim().is_empty()) else { continue };
        let Some(relative_path) = relative_path.filter(|value| !value.trim().is_empty()) else { continue };
        let candidate = Path::new(&relative_path);
        let dir = if candidate.is_absolute() {
            candidate.to_path_buf()
        } else {
            root.join(candidate)
        };
        let name = name
            .filter(|value| !value.trim().is_empty())
            .or_else(|| dir.file_name().map(|value| value.to_string_lossy().to_string()))
            .unwrap_or_else(|| "Modrinth instance".into());
        let (loader, parsed_version) = parse_loader(loader_name.as_deref().unwrap_or_default(), Some(&game_version));
        push_instance(
            out,
            "Modrinth App",
            "modrinth",
            name,
            game_version,
            loader,
            loader_version.filter(|value| !value.trim().is_empty()).or(parsed_version),
            &dir,
            None,
        );
    }
}

fn scan_prism_like(
    roots: &[PathBuf],
    source: &str,
    source_key: &str,
    out: &mut Vec<ExternalInstance>,
) {
    for root in roots {
        for dir in std::iter::once(root.clone()).chain(directories(root)) {
            let Some(pack) = read_json(&dir.join("mmc-pack.json")) else { continue };
            let (loader, loader_version, mc) = loader_from_version(&pack);
            let Some(mc) = mc else { continue };
            let name = ini_value(&dir.join("instance.cfg"), "name")
                .or_else(|| ini_value(&dir.join("instance.cfg"), "name"))
                .or_else(|| dir.file_name().map(|n| n.to_string_lossy().to_string()))
                .unwrap_or_else(|| "Prism instance".into());
            let max_memory = ini_value(&dir.join("instance.cfg"), "MaxMemAlloc")
                .and_then(|value| value.parse::<f64>().ok())
                .filter(|value| *value >= 256.0)
                .map(|value| value.round() as u32);
            let game_dir = game_dir_for(&dir);
            push_instance(
                out,
                source,
                source_key,
                name,
                mc,
                loader,
                loader_version,
                &game_dir,
                max_memory,
            );
        }
    }
}

fn scan_curseforge(roots: &[PathBuf], out: &mut Vec<ExternalInstance>) {
    for root in roots {
        for dir in std::iter::once(root.clone()).chain(directories(root)) {
            let manifest_path = dir.join("minecraftinstance.json");
            let Some(manifest) = read_json(&manifest_path) else { continue };
            let name = json_string(&manifest, &["name"])
                .or_else(|| dir.file_name().map(|n| n.to_string_lossy().to_string()))
                .unwrap_or_else(|| "CurseForge instance".into());
            let base = manifest.get("baseModLoader");
            let mc = json_string(&manifest, &["gameVersion", "mcVersion"])
                .or_else(|| base.and_then(|value| json_string(value, &["mcVersion", "minecraftVersion"])));
            let loader_name = base
                .and_then(|value| json_string(value, &["name", "forgeVersion", "version"]))
                .or_else(|| json_string(&manifest, &["loader"]))
                .unwrap_or_default();
            let mc_for_parse = mc.clone();
            let (loader, loader_version) = parse_loader(&loader_name, mc_for_parse.as_deref());
            if let Some(mc) = mc {
                let game_dir = game_dir_for(&dir);
                push_instance(
                    out,
                    "CurseForge",
                    "curseforge",
                    name,
                    mc,
                    loader,
                    loader_version,
                    &game_dir,
                    None,
                );
            }
        }
    }
}

fn scan_gdlauncher(roots: &[PathBuf], out: &mut Vec<ExternalInstance>) {
    for root in roots {
        for dir in std::iter::once(root.clone()).chain(directories(root)) {
            let Some(manifest) = read_json(&dir.join("instance.json")) else { continue };
            let name = json_string(&manifest, &["name", "title"])
                .or_else(|| dir.file_name().map(|n| n.to_string_lossy().to_string()))
                .unwrap_or_else(|| "GDLauncher instance".into());
            let mc = json_string(&manifest, &["mcVersion", "mc_version", "gameVersion", "version"]);
            let loader_object = manifest.get("loader");
            let raw_loader = loader_object
                .and_then(|value| json_string(value, &["type", "name", "loader", "id"]))
                .or_else(|| json_string(&manifest, &["loader", "loaderType"]))
                .unwrap_or_default();
            let loader_version = loader_object
                .and_then(|value| json_string(value, &["version", "loaderVersion"]))
                .or_else(|| json_string(&manifest, &["loaderVersion"]));
            let mc_for_parse = mc.clone();
            let (loader, parsed_version) = parse_loader(&raw_loader, mc_for_parse.as_deref());
            if let Some(mc) = mc {
                let game_dir = game_dir_for(&dir);
                push_instance(
                    out,
                    "GDLauncher",
                    "gdlauncher",
                    name,
                    mc,
                    loader,
                    loader_version.or(parsed_version),
                    &game_dir,
                    None,
                );
            }
        }
    }
}

fn official_version(root: &Path) -> Option<(String, Loader, Option<String>)> {
    let versions = root.join("versions");
    let mut best: Option<((bool, SystemTime), String, Loader, Option<String>)> = None;
    let Ok(entries) = fs::read_dir(&versions) else { return None };
    for entry in entries.flatten() {
        if !entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            continue;
        }
        let id = entry.file_name().to_string_lossy().to_string();
        let json_path = entry.path().join(format!("{id}.json"));
        let value = read_json(&json_path);
        let release = value
            .as_ref()
            .and_then(|v| v.get("type"))
            .and_then(Value::as_str)
            .is_some_and(|kind| kind.eq_ignore_ascii_case("release"));
        let modified = entry
            .metadata()
            .ok()
            .and_then(|meta| meta.modified().ok())
            .unwrap_or(UNIX_EPOCH);
        let inherits = value
            .as_ref()
            .and_then(|v| json_string(v, &["inheritsFrom", "inherits_from"]));
        let mc = inherits
            .clone()
            .or_else(|| {
                if looks_like_mc_version(&id) {
                    Some(id.clone())
                } else {
                    id.split(|c: char| !(c.is_ascii_alphanumeric() || c == '.') )
                        .find(|token| looks_like_mc_version(token))
                        .map(str::to_string)
                }
            })?;
        let (loader, loader_version) = parse_loader(&id, Some(&mc));
        let stamp = (release, modified);
        if best.as_ref().map(|(current, ..)| stamp > *current).unwrap_or(true) {
            best = Some((stamp, mc, loader, loader_version));
        }
    }
    best.map(|(_, mc, loader, loader_version)| (mc, loader, loader_version))
}

fn scan_official(roots: &[PathBuf], out: &mut Vec<ExternalInstance>) {
    for root in roots {
        if !root.is_dir() {
            continue;
        }
        let Some((mc, loader, loader_version)) = official_version(root) else { continue };
        push_instance(
            out,
            "Minecraft Launcher",
            "official",
            "Minecraft (official launcher)".into(),
            mc,
            loader,
            loader_version,
            root,
            None,
        );
    }
}

fn png_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 24 || &bytes[..8] != b"\x89PNG\r\n\x1a\n" || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
    let height = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
    Some((width, height))
}

fn scan_skin_directory(
    dir: &Path,
    source: &str,
    source_key: &str,
    out: &mut Vec<ExternalSkin>,
    seen: &mut HashSet<String>,
) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = path.file_name().and_then(|name| name.to_str()).unwrap_or("");
        if !name.to_ascii_lowercase().ends_with(".png") {
            continue;
        }
        let Ok(metadata) = entry.metadata() else { continue };
        if metadata.len() == 0 || metadata.len() > SKIN_PNG_LIMIT {
            continue;
        }
        let Ok(bytes) = fs::read(&path) else { continue };
        let Some((width, height)) = png_dimensions(&bytes) else { continue };
        if !(width == 64 && (height == 64 || height == 32)) {
            continue;
        }
        let path_string = path.to_string_lossy().to_string();
        if !seen.insert(path_string.clone()) {
            continue;
        }
        let stem = path.file_stem().and_then(|stem| stem.to_str()).unwrap_or("Imported skin");
        let label: String = stem.trim().chars().filter(|c| !c.is_control()).take(80).collect();
        let id = stable_id("skin", &path_string);
        out.push(ExternalSkin {
            id,
            source: source.to_string(),
            source_key: source_key.to_string(),
            name: if label.is_empty() { "Imported skin".into() } else { label },
            variant: "classic".into(),
            preview: format!(
                "data:image/png;base64,{}",
                base64::engine::general_purpose::STANDARD.encode(&bytes)
            ),
            path: path_string,
            raw: None,
        });
    }
}

fn scan_modrinth_skins(
    root: &Path,
    out: &mut Vec<ExternalSkin>,
    seen: &mut HashSet<String>,
) {
    let Some(parent) = root.parent() else { return };
    let db_path = parent.join("app.db");
    if !db_path.is_file() {
        return;
    }
    let Ok(conn) = rusqlite::Connection::open_with_flags(
        &db_path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) else {
        return;
    };
    let Ok(mut stmt) = conn.prepare(
        "SELECT s.texture_key, s.variant, t.texture \
         FROM custom_minecraft_skins s \
         JOIN custom_minecraft_skin_textures t ON t.texture_key = s.texture_key \
         ORDER BY s.display_order",
    ) else {
        return;
    };
    let rows = stmt.query_map([], |row| {
        Ok((
            row.get::<_, Option<String>>(0)?,
            row.get::<_, Option<String>>(1)?,
            row.get::<_, Vec<u8>>(2)?,
        ))
    });
    let Ok(rows) = rows else { return };
    for (texture_key, variant, bytes) in rows.flatten() {
        if bytes.is_empty() || bytes.len() as u64 > SKIN_PNG_LIMIT {
            continue;
        }
        let Some((width, height)) = png_dimensions(&bytes) else { continue };
        if !(width == 64 && (height == 64 || height == 32)) {
            continue;
        }
        let dedupe = texture_key
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| format!("{:x}", Sha1::digest(&bytes)));
        if !seen.insert(format!("modrinth:{dedupe}")) {
            continue;
        }
        let variant = variant.unwrap_or_default().to_ascii_lowercase();
        out.push(ExternalSkin {
            id: stable_id("skin", &format!("modrinth:{dedupe}")),
            source: "Modrinth App".into(),
            source_key: "modrinth".into(),
            name: "Modrinth skin".into(),
            variant: if variant.contains("slim") { "slim".into() } else { "classic".into() },
            preview: format!(
                "data:image/png;base64,{}",
                base64::engine::general_purpose::STANDARD.encode(&bytes)
            ),
            path: String::new(),
            raw: Some(bytes),
        });
    }
}

fn scan_skin_directories(
    roots: &SearchRoots,
    instances: &[ExternalInstance],
) -> Vec<ExternalSkin> {
    let mut dirs: Vec<(PathBuf, &'static str, &'static str)> = Vec::new();
    for root in &roots.official {
        dirs.push((root.join("skins"), "Minecraft Launcher", "official"));
    }
    for (root, source, key) in [
        (&roots.modrinth, "Modrinth App", "modrinth"),
        (&roots.prism, "Prism Launcher", "prism"),
        (&roots.multimc, "MultiMC", "multimc"),
        (&roots.curseforge, "CurseForge", "curseforge"),
        (&roots.gdlauncher, "GDLauncher", "gdlauncher"),
    ] {
        for root in root {
            if let Some(parent) = root.parent() {
                dirs.push((parent.join("skins"), source, key));
            }
            dirs.push((root.join("skins"), source, key));
        }
    }
    for instance in instances {
        let key = match instance.source_key.as_str() {
            "modrinth" => "modrinth",
            "prism" => "prism",
            "multimc" => "multimc",
            "curseforge" => "curseforge",
            "gdlauncher" => "gdlauncher",
            "official" => "official",
            _ => "other",
        };
        let source = match key {
            "modrinth" => "Modrinth App",
            "prism" => "Prism Launcher",
            "multimc" => "MultiMC",
            "curseforge" => "CurseForge",
            "gdlauncher" => "GDLauncher",
            "official" => "Minecraft Launcher",
            _ => "Other launcher",
        };
        dirs.push((Path::new(&instance.path).join("skins"), source, key));
    }
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for (dir, source, key) in dirs {
        scan_skin_directory(&dir, source, key, &mut out, &mut seen);
    }
    out.sort_by(|a, b| a.source.cmp(&b.source).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    out
}

fn scan_roots(roots: &SearchRoots) -> ExternalImportScan {
    let mut instances = Vec::new();
    scan_modrinth(&roots.modrinth, &mut instances);
    for root in &roots.modrinth {
        scan_modrinth_db(root, &mut instances);
    }
    scan_prism_like(&roots.prism, "Prism Launcher", "prism", &mut instances);
    scan_prism_like(&roots.multimc, "MultiMC", "multimc", &mut instances);
    scan_curseforge(&roots.curseforge, &mut instances);
    scan_gdlauncher(&roots.gdlauncher, &mut instances);
    scan_official(&roots.official, &mut instances);
    instances.sort_by(|a, b| {
        a.source
            .cmp(&b.source)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    let mut skins = scan_skin_directories(roots, &instances);
    let mut seen = HashSet::new();
    for root in &roots.modrinth {
        scan_modrinth_skins(root, &mut skins, &mut seen);
    }
    skins.sort_by(|a, b| a.source.cmp(&b.source).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    ExternalImportScan { instances, skins }
}

/// Copies only user content from a launcher's game directory. Libraries,
/// versions, assets and caches are intentionally skipped: Verdant resolves
/// those itself during `prepare`.
fn copy_user_content(source: &Path, destination: &Path) -> Result<()> {
    if !source.is_dir() {
        return Err(Error::NotFound(format!("instance folder {}", source.display())));
    }
    fs::create_dir_all(destination)?;
    let folders = [
        "mods",
        "config",
        "defaultconfigs",
        "saves",
        "resourcepacks",
        "shaderpacks",
        "kubejs",
        "scripts",
        "screenshots",
        "datapacks",
    ];
    for folder in folders {
        let from = source.join(folder);
        if from.is_dir() {
            copy_dir_without_symlinks(&from, &destination.join(folder))?;
        }
    }
    for file in [
        "options.txt",
        "optionsof.txt",
        "optionsshaders.txt",
        "servers.dat",
        "servers.dat_old",
        "icon.png",
    ] {
        let from = source.join(file);
        if from.is_file() {
            fs::copy(&from, destination.join(file))?;
        }
    }
    Ok(())
}

fn copy_dir_without_symlinks(source: &Path, destination: &Path) -> Result<()> {
    fs::create_dir_all(destination)?;
    let entries = fs::read_dir(source)?;
    for entry in entries {
        let entry = entry?;
        let ty = entry.file_type()?;
        let from = entry.path();
        let to = destination.join(entry.file_name());
        if ty.is_symlink() {
            continue;
        }
        if ty.is_dir() {
            copy_dir_without_symlinks(&from, &to)?;
        } else if ty.is_file() {
            fs::copy(&from, &to)?;
        }
    }
    Ok(())
}

impl LauncherService {
    pub async fn scan_launcher_imports(&self) -> Result<ExternalImportScan> {
        tokio::task::spawn_blocking(|| {
            let roots = SearchRoots::discover();
            scan_roots(&roots)
        })
        .await
        .map_err(|err| Error::other(format!("launcher scan failed: {err}")))
    }

    pub async fn import_external_instances(&self, ids: &[String]) -> Result<ExternalImportResult> {
        if ids.is_empty() {
            return Ok(ExternalImportResult { imported: Vec::new(), skipped: Vec::new() });
        }
        let scan = self.scan_launcher_imports().await?;
        let existing = self.store.list_instances().await?;
        let mut names: HashSet<String> = existing.iter().map(|instance| instance.name.to_ascii_lowercase()).collect();
        let mut imported = Vec::new();
        let mut skipped = Vec::new();
        for id in ids {
            let Some(candidate) = scan.instances.iter().find(|item| &item.id == id) else {
                skipped.push(id.clone());
                continue;
            };
            let source = PathBuf::from(&candidate.path);
            if !source.is_dir() {
                skipped.push(format!("{} — folder not found", candidate.name));
                continue;
            }
            let name = unique_instance_name(&candidate.name, &mut names);
            let mut record = InstanceRecord::new(&name, &candidate.mc_version, candidate.loader);
            record.loader_version = candidate.loader_version.clone();
            record.max_memory_mb = candidate.max_memory_mb.unwrap_or(2048).clamp(512, 262_144);
            record.min_memory_mb = 512.min(record.max_memory_mb);
            record.notes = Some(format!("Imported from {}", candidate.source));
            record.tags = vec!["imported".into()];
            self.store.insert_instance(&record).await?;
            let destination = self.paths.game_dir(&record.id);
            let source_for_copy = source.clone();
            let destination_for_copy = destination.clone();
            match tokio::task::spawn_blocking(move || copy_user_content(&source_for_copy, &destination_for_copy))
                .await
            {
                Ok(Ok(())) => imported.push(record),
                Ok(Err(err)) => {
                    let _ = self.store.delete_instance(&record.id).await;
                    skipped.push(format!("{} — {err}", candidate.name));
                }
                Err(err) => {
                    let _ = self.store.delete_instance(&record.id).await;
                    skipped.push(format!("{} — copy task failed: {err}", candidate.name));
                }
            }
        }
        Ok(ExternalImportResult { imported, skipped })
    }

    pub async fn import_external_skins(&self, ids: &[String]) -> Result<ExternalSkinImportResult> {
        if ids.is_empty() {
            return Ok(ExternalSkinImportResult { imported: Vec::new(), skipped: Vec::new() });
        }
        let scan = self.scan_launcher_imports().await?;
        let mut imported = Vec::new();
        let mut skipped = Vec::new();
        for id in ids {
            let Some(candidate) = scan.skins.iter().find(|item| &item.id == id) else {
                skipped.push(id.clone());
                continue;
            };
            let bytes = match candidate.raw.clone().map(Ok).unwrap_or_else(|| fs::read(&candidate.path)) {
                Ok(bytes) => bytes,
                Err(err) => {
                    skipped.push(format!("{} — {err}", candidate.name));
                    continue;
                }
            };
            match self.import_skin(&candidate.name, &candidate.variant, &bytes).await {
                Ok(record) => imported.push(record),
                Err(err) => skipped.push(format!("{} — {err}", candidate.name)),
            }
        }
        Ok(ExternalSkinImportResult { imported, skipped })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, content: &[u8]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, content).unwrap();
    }

    fn skin_png() -> Vec<u8> {
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, 64, 64);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(&vec![0u8; 64 * 64 * 4]).unwrap();
        }
        bytes
    }

    #[test]
    fn scans_prism_modrinth_curseforge_official_and_skins() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path();

        let prism = base.join("prism");
        write(&prism.join("instance.cfg"), b"name=Cozy Prism\nMaxMemAlloc=3072\n");
        write(
            &prism.join("mmc-pack.json"),
            br#"{"components":[{"uid":"net.minecraft","version":"1.21.1"},{"uid":"net.fabricmc.fabric-loader","version":"0.16.10"}]}"#,
        );
        write(&prism.join("minecraft/mods/one.jar"), b"jar");
        write(&prism.join("minecraft/saves/World/level.dat"), b"world");
        write(&prism.join("minecraft/skins/voyager.png"), &skin_png());

        let modrinth = base.join("modrinth");
        write(
            &modrinth.join("profile.json"),
            br#"{"name":"Modrinth Pack","game_version":"1.21.1","loader":"fabric","loader_version":{"id":"0.16.10"}}"#,
        );
        write(&modrinth.join("mods/two.jar"), b"jar");

        let curseforge = base.join("curseforge");
        write(
            &curseforge.join("minecraftinstance.json"),
            br#"{"name":"CF Pack","gameVersion":"1.20.1","baseModLoader":{"name":"Forge 47.2.0","mcVersion":"1.20.1"}}"#,
        );
        write(&curseforge.join("skins/ember.png"), &skin_png());

        let official = base.join("official");
        write(
            &official.join("versions/1.21.1/1.21.1.json"),
            br#"{"id":"1.21.1","type":"release"}"#,
        );
        write(&official.join("skins/classic.png"), &skin_png());

        let roots = SearchRoots {
            modrinth: vec![modrinth],
            prism: vec![prism],
            curseforge: vec![curseforge],
            official: vec![official],
            ..SearchRoots::default()
        };
        let scan = scan_roots(&roots);
        assert_eq!(scan.instances.len(), 4);
        let prism_item = scan.instances.iter().find(|item| item.source_key == "prism").unwrap();
        assert_eq!(prism_item.name, "Cozy Prism");
        assert_eq!(prism_item.mc_version, "1.21.1");
        assert_eq!(prism_item.loader, Loader::Fabric);
        assert_eq!(prism_item.loader_version.as_deref(), Some("0.16.10"));
        assert_eq!(prism_item.mods, 1);
        assert_eq!(prism_item.worlds, 1);
        assert_eq!(prism_item.max_memory_mb, Some(3072));

        let modrinth_item = scan.instances.iter().find(|item| item.source_key == "modrinth").unwrap();
        assert_eq!(modrinth_item.name, "Modrinth Pack");
        assert_eq!(modrinth_item.loader_version.as_deref(), Some("0.16.10"));

        let cf_item = scan.instances.iter().find(|item| item.source_key == "curseforge").unwrap();
        assert_eq!(cf_item.mc_version, "1.20.1");
        assert_eq!(cf_item.loader, Loader::Forge);

        assert_eq!(scan.skins.len(), 3);
        assert!(scan.skins.iter().all(|skin| skin.preview.starts_with("data:image/png;base64,")));
    }

    #[test]
    fn scans_prism_top_level_skins_folder() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path();
        let prism_root = base.join("PrismLauncher");
        let instances = prism_root.join("instances");
        fs::create_dir_all(&instances).unwrap();
        write(&prism_root.join("skins/hero.png"), &skin_png());
        let roots = SearchRoots {
            prism: vec![instances],
            ..SearchRoots::default()
        };
        let scan = scan_roots(&roots);
        assert_eq!(scan.skins.len(), 1);
        assert_eq!(scan.skins[0].source_key, "prism");
        assert_eq!(scan.skins[0].name, "hero");
    }

    #[test]
    fn scans_modrinth_sqlite_profiles() {
        let dir = tempfile::tempdir().unwrap();
        let app_root = dir.path().join("ModrinthApp");
        let profiles = app_root.join("profiles");
        let profile = profiles.join("Sodium Plus");
        write(&profile.join("mods/sodium.jar"), b"jar");
        let conn = rusqlite::Connection::open(app_root.join("app.db")).unwrap();
        conn.execute_batch(
            "CREATE TABLE instances (id TEXT, name TEXT, path TEXT);             CREATE TABLE instance_content_sets (instance_id TEXT, game_version TEXT, loader TEXT, loader_version TEXT);             INSERT INTO instances VALUES ('local:1', 'Sodium Plus', 'Sodium Plus');             INSERT INTO instance_content_sets VALUES ('local:1', '26.4.1', 'fabric', '0.20.1');",
        )
        .unwrap();
        let roots = SearchRoots {
            modrinth: vec![profiles],
            ..SearchRoots::default()
        };
        let scan = scan_roots(&roots);
        let item = scan.instances.iter().find(|item| item.source_key == "modrinth").unwrap();
        assert_eq!(item.name, "Sodium Plus");
        assert_eq!(item.mc_version, "26.4.1");
        assert_eq!(item.loader, Loader::Fabric);
        assert_eq!(item.loader_version.as_deref(), Some("0.20.1"));
        assert_eq!(item.mods, 1);
    }

    #[test]
    fn scans_modrinth_database_skins() {
        let dir = tempfile::tempdir().unwrap();
        let app_root = dir.path().join("ModrinthApp");
        let profiles = app_root.join("profiles");
        fs::create_dir_all(&profiles).unwrap();
        let conn = rusqlite::Connection::open(app_root.join("app.db")).unwrap();
        conn.execute_batch(
            "CREATE TABLE custom_minecraft_skins (minecraft_user_uuid TEXT NOT NULL, texture_key TEXT NOT NULL, variant TEXT NOT NULL, cape_id TEXT, display_order INTEGER NOT NULL DEFAULT 0);
             CREATE TABLE custom_minecraft_skin_textures (texture_key TEXT NOT NULL, texture BLOB NOT NULL);",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO custom_minecraft_skins VALUES ('user-1', 'local-test', 'SLIM', NULL, 0)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO custom_minecraft_skin_textures VALUES ('local-test', ?1)",
            rusqlite::params![skin_png()],
        )
        .unwrap();
        drop(conn);
        let roots = SearchRoots {
            modrinth: vec![profiles],
            ..SearchRoots::default()
        };
        let scan = scan_roots(&roots);
        let skin = scan.skins.iter().find(|skin| skin.source_key == "modrinth").unwrap();
        assert_eq!(skin.variant, "slim");
        assert!(skin.raw.is_some());
        assert!(skin.preview.starts_with("data:image/png;base64,"));
    }

    #[test]
    fn copies_only_user_content() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source");
        let destination = dir.path().join("destination");
        write(&source.join("mods/a.jar"), b"jar");
        write(&source.join("config/a.toml"), b"cfg");
        write(&source.join("saves/World/level.dat"), b"world");
        write(&source.join("options.txt"), b"opts");
        write(&source.join("libraries/skip.jar"), b"skip");
        write(&source.join("assets/skip.txt"), b"skip");
        write(&source.join("versions/1.21.1/1.21.1.json"), b"{}");
        copy_user_content(&source, &destination).unwrap();
        assert!(destination.join("mods/a.jar").is_file());
        assert!(destination.join("config/a.toml").is_file());
        assert!(destination.join("saves/World/level.dat").is_file());
        assert!(destination.join("options.txt").is_file());
        assert!(!destination.join("libraries").exists());
        assert!(!destination.join("assets").exists());
        assert!(!destination.join("versions").exists());
    }
}
