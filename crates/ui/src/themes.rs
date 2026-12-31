//! Custom user themes packaged as a small ZIP containing `theme.json`.
//!
//! Themes are data-only: a whitelist of palette variables and strict colour
//! validation keep arbitrary CSS out of the WebView. Installed themes live in
//! `<data_dir>/themes/<id>.json` and are listed by `list_custom_themes`.

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use zip::ZipArchive;

pub const BUILT_IN_THEMES: &[&str] = &["dark", "light", "system", "forest", "ocean", "ember", "orchid"];

const ALLOWED_VARS: &[&str] = &[
    "accent",
    "accent-strong",
    "accent-ink",
    "accent-soft",
    "accent-soft-strong",
    "accent-ring",
    "bg",
    "bg-raised",
    "surface",
    "surface-2",
    "surface-3",
    "surface-hover",
    "border",
    "border-strong",
    "text",
    "text-2",
    "text-3",
    "text-inverse",
    "blue",
    "purple",
    "amber",
    "red",
    "green",
];

const MAX_MANIFEST_BYTES: u64 = 256 * 1024;
const MAX_COLORS: usize = 48;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThemeInfo {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    pub base: String,
    #[serde(default)]
    pub colors: BTreeMap<String, String>,
    pub css: String,
    pub installed_at: i64,
}

#[derive(Debug, Deserialize)]
struct ThemeManifest {
    id: String,
    name: String,
    #[serde(default)]
    author: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    base: Option<String>,
    #[serde(default)]
    colors: BTreeMap<String, String>,
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

pub fn themes_dir(data_root: &Path) -> PathBuf {
    data_root.join("themes")
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 40
        && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

fn normalize_var(key: &str) -> Option<String> {
    let name = key.trim().trim_start_matches("--").to_ascii_lowercase();
    ALLOWED_VARS.iter().find(|allowed| **allowed == name).map(|allowed| format!("--{allowed}"))
}

fn valid_color(value: &str) -> bool {
    let value = value.trim().to_ascii_lowercase();
    if value.is_empty() || value.len() > 96 {
        return false;
    }
    if matches!(value.as_str(), "transparent" | "white" | "black" | "currentcolor") {
        return true;
    }
    if let Some(hex) = value.strip_prefix('#') {
        return matches!(hex.len(), 3 | 4 | 6 | 8) && hex.chars().all(|c| c.is_ascii_hexdigit());
    }
    for prefix in ["rgb(", "rgba("] {
        if let Some(inner) = value.strip_prefix(prefix).and_then(|rest| rest.strip_suffix(')')) {
            return !inner.is_empty()
                && inner
                    .chars()
                    .all(|c| c.is_ascii_digit() || matches!(c, ' ' | ',' | '.' | '%' | '/'));
        }
    }
    false
}

fn build_css(id: &str, colors: &BTreeMap<String, String>) -> Result<(String, BTreeMap<String, String>), String> {
    if colors.is_empty() {
        return Err("theme.json must define at least one colour in `colors`".into());
    }
    if colors.len() > MAX_COLORS {
        return Err(format!("theme.json may define at most {MAX_COLORS} colours"));
    }
    let mut clean = BTreeMap::new();
    let mut declarations = String::new();
    for (raw_key, raw_value) in colors {
        let Some(key) = normalize_var(raw_key) else {
            return Err(format!(
                "unknown theme variable `{raw_key}`. Allowed: {}",
                ALLOWED_VARS.iter().map(|name| format!("--{name}")).collect::<Vec<_>>().join(", ")
            ));
        };
        if !valid_color(raw_value) {
            return Err(format!("invalid colour value for `{raw_key}` (use #rrggbb or rgb(...))"));
        }
        clean.insert(key.clone(), raw_value.trim().to_string());
        declarations.push_str(&format!("{key}: {}; ", raw_value.trim()));
    }
    let css = format!(":root[data-theme=\"custom:{id}\"] {{ {declarations}}}");
    Ok((css, clean))
}

fn find_manifest(archive: &mut ZipArchive<fs::File>) -> Result<ThemeManifest, String> {
    let mut candidates: Vec<(usize, String)> = Vec::new();
    for index in 0..archive.len() {
        let file = archive.by_index(index).map_err(|err| err.to_string())?;
        let name = file.name().replace('\\', "/");
        if name.eq_ignore_ascii_case("theme.json") || name.to_ascii_lowercase().ends_with("/theme.json") {
            let depth = name.matches('/').count();
            candidates.push((depth, name));
        }
    }
    candidates.sort_by_key(|(depth, _)| *depth);
    let (_, name) = candidates
        .into_iter()
        .next()
        .ok_or_else(|| "the ZIP does not contain a theme.json".to_string())?;
    let mut file = archive.by_name(&name).map_err(|err| err.to_string())?;
    if file.size() > MAX_MANIFEST_BYTES {
        return Err("theme.json is too large (max 256 KB)".into());
    }
    let mut text = String::new();
    file.read_to_string(&mut text).map_err(|err| format!("theme.json is not UTF-8: {err}"))?;
    serde_json::from_str::<ThemeManifest>(&text)
        .map_err(|err| format!("theme.json is not valid: {err}"))
}

pub fn import_theme_zip(data_root: &Path, zip_path: &Path) -> Result<ThemeInfo, String> {
    let file = fs::File::open(zip_path).map_err(|err| format!("could not open theme archive: {err}"))?;
    let mut archive = ZipArchive::new(file).map_err(|err| format!("not a valid ZIP archive: {err}"))?;
    let manifest = find_manifest(&mut archive)?;
    let id = manifest.id.trim().to_ascii_lowercase();
    if !valid_id(&id) {
        return Err("theme `id` must be 1-40 lowercase letters, digits, '-' or '_'".into());
    }
    if BUILT_IN_THEMES.contains(&id.as_str()) {
        return Err(format!("`{id}` is a built-in theme id; choose a different id"));
    }
    let name: String = manifest.name.trim().chars().filter(|c| !c.is_control()).take(64).collect();
    if name.is_empty() {
        return Err("theme `name` cannot be empty".into());
    }
    let byline = manifest.author.as_deref().map(str::trim).filter(|v| !v.is_empty()).map(|v| v.chars().take(64).collect::<String>());
    let description = manifest.description.as_deref().map(str::trim).filter(|v| !v.is_empty()).map(|v| v.chars().take(240).collect::<String>());
    let base = match manifest.base.as_deref().unwrap_or("dark").trim().to_ascii_lowercase().as_str() {
        "light" => "light".to_string(),
        "dark" => "dark".to_string(),
        other => return Err(format!("theme `base` must be `dark` or `light` (got `{other}`)")),
    };
    let (css, colors) = build_css(&id, &manifest.colors)?;
    let info = ThemeInfo {
        id: id.clone(),
        name,
        author: byline,
        description,
        base,
        colors,
        css,
        installed_at: now_millis(),
    };
    let dir = themes_dir(data_root);
    fs::create_dir_all(&dir).map_err(|err| format!("could not create themes folder: {err}"))?;
    let target = dir.join(format!("{id}.json"));
    let tmp = dir.join(format!(".{id}.{}.tmp", uuid::Uuid::new_v4().simple()));
    let json = serde_json::to_vec_pretty(&info).map_err(|err| err.to_string())?;
    fs::write(&tmp, json).map_err(|err| format!("could not write theme: {err}"))?;
    fs::rename(&tmp, &target).map_err(|err| format!("could not save theme: {err}"))?;
    Ok(info)
}

pub fn list_custom_themes(data_root: &Path) -> Vec<ThemeInfo> {
    let dir = themes_dir(data_root);
    let Ok(entries) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
            continue;
        }
        let Ok(bytes) = fs::read(&path) else { continue };
        let Ok(info) = serde_json::from_slice::<ThemeInfo>(&bytes) else { continue };
        if valid_id(&info.id) && info.css.starts_with(":root[data-theme=") {
            out.push(info);
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

pub fn delete_custom_theme(data_root: &Path, id: &str) -> Result<(), String> {
    let id = id.trim().to_ascii_lowercase();
    if !valid_id(&id) {
        return Err("invalid theme id".into());
    }
    let path = themes_dir(data_root).join(format!("{id}.json"));
    match fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Err("theme not found".into()),
        Err(err) => Err(format!("could not remove theme: {err}")),
    }
}

pub fn custom_theme_exists(data_root: &Path, id: &str) -> bool {
    let id = id.trim().to_ascii_lowercase();
    valid_id(&id) && themes_dir(data_root).join(format!("{id}.json")).is_file()
}

pub fn is_valid_theme_setting(data_root: &Path, value: &str) -> bool {
    if BUILT_IN_THEMES.contains(&value) {
        return true;
    }
    if let Some(id) = value.strip_prefix("custom:") {
        return custom_theme_exists(data_root, id);
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("verdant-theme-{name}-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn zip_with_manifest(dir: &Path, manifest: &str) -> PathBuf {
        let path = dir.join("theme.zip");
        let file = fs::File::create(&path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        zip.start_file("bloom/theme.json", SimpleFileOptions::default()).unwrap();
        zip.write_all(manifest.as_bytes()).unwrap();
        zip.finish().unwrap();
        path
    }

    #[test]
    fn validates_colors_strictly() {
        assert!(valid_color("#1bd96a"));
        assert!(valid_color("rgba(27, 217, 106, 0.5)"));
        assert!(valid_color("transparent"));
        assert!(!valid_color("#12345"));
        assert!(!valid_color("red; } body { display:none"));
        assert!(!valid_color("url(javascript:alert(1))"));
    }

    #[test]
    fn imports_lists_and_deletes_a_theme() {
        let dir = temp_dir("import");
        let zip = zip_with_manifest(
            &dir,
            r##"{"id":"bloom","name":"Bloom","author":"Tester","base":"light","colors":{"accent":"#ff5c8a","--bg":"#fff7fa"}}"##,
        );
        let info = import_theme_zip(&dir, &zip).unwrap();
        assert_eq!(info.id, "bloom");
        assert_eq!(info.base, "light");
        assert!(info.css.contains("--accent: #ff5c8a"));
        assert!(info.css.contains("data-theme=\"custom:bloom\""));
        let listed = list_custom_themes(&dir);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "Bloom");
        assert!(is_valid_theme_setting(&dir, "custom:bloom"));
        assert!(is_valid_theme_setting(&dir, "forest"));
        assert!(!is_valid_theme_setting(&dir, "custom:missing"));
        delete_custom_theme(&dir, "bloom").unwrap();
        assert!(list_custom_themes(&dir).is_empty());
    }

    #[test]
    fn rejects_unknown_variables_and_bad_ids() {
        let dir = temp_dir("reject");
        let zip = zip_with_manifest(
            &dir,
            r##"{"id":"Bad Id","name":"Nope","colors":{"accent":"#ff0000"}}"##,
        );
        assert!(import_theme_zip(&dir, &zip).unwrap_err().contains("id"));
        let zip2 = zip_with_manifest(
            &dir,
            r##"{"id":"ok","name":"Nope","colors":{"content":"url(x)"}}"##,
        );
        assert!(import_theme_zip(&dir, &zip2).unwrap_err().contains("unknown theme variable"));
    }
}
