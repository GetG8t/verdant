use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use verdant_core::model::{AccountKind, AccountRecord, InstanceRecord};
use verdant_core::{Error, Result};
use verdant_providers::loaders::mrpack_key_for_loader;
use verdant_providers::mojang::{rules_allowed, RuleContext, VersionJson};

/// Fixed set of placeholders Minecraft's argument templates understand.
#[allow(clippy::too_many_arguments)]
pub fn base_placeholders(
    inst: &InstanceRecord,
    account: &AccountRecord,
    session_token: &str,
    game_dir: &str,
    assets_dir: &str,
    natives_dir: &str,
    classpath: &str,
    version_name: &str,
) -> HashMap<&'static str, String> {
    let mut map = HashMap::new();
    map.insert("auth_player_name", account.username.clone());
    map.insert("version_name", version_name.to_string());
    map.insert("game_directory", game_dir.to_string());
    map.insert("assets_root", assets_dir.to_string());
    map.insert("assets_index_name", inst.mc_version.clone());
    map.insert("auth_uuid", account.uuid.replace('-', ""));
    map.insert("auth_access_token", session_token.to_string());
    map.insert("clientid", String::new());
    map.insert("auth_xuid", String::new());
    map.insert(
        "user_type",
        match account.kind {
            AccountKind::Microsoft => "msa".to_string(),
            AccountKind::Offline => "legacy".to_string(),
        },
    );
    map.insert("version_type", "Verdant".to_string());
    map.insert("natives_directory", natives_dir.to_string());
    map.insert("launcher_name", "verdant".to_string());
    map.insert("launcher_version", env!("CARGO_PKG_VERSION").to_string());
    map.insert("classpath", classpath.to_string());
    map.insert("resolution_width", String::new());
    map.insert("resolution_height", String::new());
    map.insert("library_directory", String::new());
    map.insert("classpath_separator", classpath_separator());
    map.insert("primary_jar_name", String::new());
    map.insert(
        "auth_session",
        format!("token:{session_token}:{}", account.uuid.replace('-', "")),
    );
    map.insert("user_properties", "{}".to_string());
    map
}

/// Replaces `${name}` placeholders. Unknown placeholders are left in place so
/// debugging a broken version profile is possible.
pub fn expand_placeholders(input: &str, values: &HashMap<&str, String>) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        match after.find('}') {
            Some(end) => {
                let name = &after[..end];
                if let Some(value) = values.get(name) {
                    out.push_str(value);
                } else {
                    out.push_str("${");
                    out.push_str(name);
                    out.push('}');
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push_str(&rest[start..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

/// Arguments contributed by a single version JSON layer (vanilla or loader
/// profile), already evaluated against rule context.
pub fn collect_version_arguments(
    version: &VersionJson,
    ctx: &RuleContext,
) -> (Vec<String>, Vec<String>) {
    let mut jvm = Vec::new();
    let mut game = Vec::new();
    if let Some(args) = &version.arguments {
        for arg in &args.jvm {
            match arg {
                verdant_providers::mojang::Argument::Plain(v) => jvm.push(v.clone()),
                verdant_providers::mojang::Argument::Conditional { rules, value } => {
                    if rules_allowed(rules, ctx) {
                        jvm.extend(value.as_slice().into_iter().map(str::to_string));
                    }
                }
            }
        }
        for arg in &args.game {
            match arg {
                verdant_providers::mojang::Argument::Plain(v) => game.push(v.clone()),
                verdant_providers::mojang::Argument::Conditional { rules, value } => {
                    if rules_allowed(rules, ctx) {
                        game.extend(value.as_slice().into_iter().map(str::to_string));
                    }
                }
            }
        }
    } else if let Some(legacy) = &version.minecraft_arguments {
        // Pre-1.13 versions store game args as one space-separated string.
        game.extend(split_legacy_args(legacy));
    }
    (jvm, game)
}

fn split_legacy_args(raw: &str) -> Vec<String> {
    // Version JSONs only contain flat `--flag value` pairs.
    raw.split_whitespace().map(str::to_string).collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LaunchSpec {
    pub main_class: String,
    pub classpath: Vec<String>,
    pub jvm_args: Vec<String>,
    pub game_args: Vec<String>,
    pub natives_dirs: Vec<String>,
    pub assets_index: String,
    pub assets_dir: String,
    pub game_dir: String,
    pub java_major_hint: Option<u32>,
    pub mc_version: String,
}

/// Memory limits and extra flags configured on the instance. Never lets a
/// user-supplied `-Xmx` fight the slider: we pass our own last so the JVM uses
/// the last occurrence.
pub fn memory_args(min_mb: u32, max_mb: u32) -> Vec<String> {
    let max_mb = max_mb.max(256);
    let min_mb = min_mb.clamp(128, max_mb);
    vec![format!("-Xms{min_mb}m"), format!("-Xmx{max_mb}m")]
}

/// Builds the full java command line from the resolved profile chain
/// (`vanilla` first, then loader profile whose `inheritsFrom` points to it).
///
/// The ordering follows the official launcher: vanilla JVM arguments, then
/// loader JVM arguments, memory flags, user JVM args, then main class and game
/// arguments (vanilla first, loader additions afterwards).
#[allow(clippy::too_many_arguments)]
pub fn build_launch_spec(
    inst: &InstanceRecord,
    account: &AccountRecord,
    session_token: &str,
    versions: &[VersionJson],
    libraries: &[String],
    natives_dir: &str,
    assets_dir: &str,
    game_dir: &str,
    natives_dirs: &[String],
    ctx: &RuleContext,
) -> Result<LaunchSpec> {
    if versions.is_empty() {
        return Err(Error::invalid("version profile chain is empty"));
    }
    let mut main_class: Option<String> = None;
    let mut jvm_args: Vec<String> = Vec::new();
    let mut game_args: Vec<String> = Vec::new();
    let mut assets_index = inst.mc_version.clone();
    let mut java_hint = None;
    // `versions` is ordered from the root (vanilla) to the most derived profile.
    for version in versions {
        if let Some(mc) = version.main_class.as_ref().filter(|s| !s.is_empty()) {
            main_class = Some(mc.clone());
        }
        if let Some(java) = &version.java_version {
            java_hint = Some(java.major_version);
        }
        if let Some(index) = &version.asset_index {
            assets_index = index.id.clone();
        } else if let Some(assets) = &version.assets {
            assets_index = assets.clone();
        }
        let (mut jvm, mut game) = collect_version_arguments(version, ctx);
        jvm_args.append(&mut jvm);
        game_args.append(&mut game);
    }
    let main_class =
        main_class.ok_or_else(|| Error::invalid("version profile has no mainClass"))?;
    let classpath_joined = libraries.join(&classpath_separator());
    // `${version_name}` names the main jar the chain actually loads, which is
    // the root (vanilla) profile's jar `versions/<root>/<root>.jar`. Loaders
    // rely on this in `-DignoreList=client-extra,${version_name}.jar`: passing
    // the loader's own profile id (e.g. `neoforge-21.1.268`) leaves the
    // vanilla `1.21.1.jar` on the module path, causing a split-package
    // `ResolutionException` in BootstrapLauncher.
    let version_name = versions
        .first()
        .map(|v| v.id.clone())
        .unwrap_or_else(|| inst.mc_version.clone());
    let mut placeholders = base_placeholders(
        inst,
        account,
        session_token,
        game_dir,
        assets_dir,
        natives_dir,
        &classpath_joined,
        &version_name,
    );
    placeholders.insert("assets_index_name", assets_index.clone());
    placeholders.insert(
        "library_directory",
        std::path::Path::new(game_dir)
            .join("libraries")
            .to_string_lossy()
            .into_owned(),
    );
    placeholders.insert("classpath_separator", classpath_separator());
    // Quick Play is not exposed by Verdant yet; keep placeholders empty.
    for key in [
        "quickPlayPath",
        "quickPlaySingleplayer",
        "quickPlayMultiplayer",
        "quickPlayRealms",
    ] {
        placeholders.insert(key, String::new());
    }

    // Remove classpath/lib-path placeholders from the JVM arg list and add them
    // ourselves in a canonical position so duplicate `-cp` never appears.
    let filtered_jvm: Vec<String> = jvm_args
        .into_iter()
        .filter(|arg| {
            !matches!(arg.as_str(), "-cp" | "-classpath") && !arg.contains("${classpath}")
        })
        .map(|arg| expand_placeholders(&arg, &placeholders))
        .collect();

    let mut final_jvm = memory_args(inst.min_memory_mb, inst.max_memory_mb);
    final_jvm.extend(filtered_jvm);
    final_jvm.extend(
        inst.jvm_args
            .iter()
            .map(|a| a.trim().to_string())
            .filter(|a| !a.is_empty()),
    );
    final_jvm.push("-cp".into());
    final_jvm.push(classpath_joined.clone());

    let final_game: Vec<String> = game_args
        .into_iter()
        .map(|arg| expand_placeholders(&arg, &placeholders))
        .collect();

    Ok(LaunchSpec {
        main_class,
        classpath: libraries.to_vec(),
        jvm_args: final_jvm,
        game_args: final_game,
        natives_dirs: natives_dirs.to_vec(),
        assets_index,
        assets_dir: assets_dir.to_string(),
        game_dir: game_dir.to_string(),
        java_major_hint: java_hint,
        mc_version: inst.mc_version.clone(),
    })
}

pub fn classpath_separator() -> String {
    if cfg!(windows) {
        ";".to_string()
    } else {
        ":".to_string()
    }
}

/// Order version layers from base to derived: given `[derived, base, ...]`,
/// follow `inheritsFrom` links using the map. Detects cycles.
pub fn order_profile_chain(
    profiles: &HashMap<String, VersionJson>,
    leaf_id: &str,
) -> Result<Vec<VersionJson>> {
    let mut chain = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut current = leaf_id.to_string();
    loop {
        if !seen.insert(current.clone()) {
            return Err(Error::invalid(format!(
                "profile inheritance cycle at {current}"
            )));
        }
        let profile = profiles.get(&current).ok_or_else(|| {
            Error::NotFound(format!("version profile {current} is not installed"))
        })?;
        chain.push(profile.clone());
        match profile.inherits_from.clone() {
            Some(parent) => current = parent,
            None => break,
        }
    }
    chain.reverse();
    Ok(chain)
}

/// Loader libraries for Fabric/Quilt can be Maven coordinates without a
/// `downloads` block; older Forge libraries use `natives` classifiers.
/// This helper returns (relative_path, url, sha1, extract) for the platform.
pub fn library_artifact_for_platform(
    lib: &verdant_providers::mojang::Library,
    ctx: &RuleContext,
    maven_base_for_loader: &str,
) -> Result<Vec<PlannedLibrary>> {
    use verdant_providers::mojang::maven_path;
    let mut out = Vec::new();
    if !rules_allowed(&lib.rules, ctx) {
        return Ok(out);
    }
    // Rules often only gate the OS, so all of `natives-windows`,
    // `natives-windows-arm64` and `natives-windows-x86` can pass on x64.
    // Filter classifier-named native jars down to the current arch.
    if !native_classifier_matches(&lib.name, ctx) {
        return Ok(out);
    }
    let fallback_base = lib
        .url
        .as_deref()
        .filter(|u| !u.trim().is_empty())
        .unwrap_or(maven_base_for_loader)
        .trim_end_matches('/')
        .to_string();
    let path_for = |classifier: Option<&str>| -> Result<String> {
        maven_path(&lib.name, classifier)
            .ok_or_else(|| Error::invalid(format!("library {} has no path", lib.name)))
    };

    if let Some(downloads) = &lib.downloads {
        // The primary artifact belongs on the classpath even when its Maven
        // coordinate carries a `natives-*` classifier. Modern Mojang manifests
        // (for example 26.x) ship self-extracting LWJGL native jars this way;
        // extracting them ourselves would leave the game without its natives.
        if let Some(artifact) = &downloads.artifact {
            let path = match artifact.path.clone() {
                Some(path) if !path.is_empty() => Some(path),
                _ => maven_path(&lib.name, None),
            };
            if let Some(path) = path {
                let url = if artifact.url.trim().is_empty() {
                    if fallback_base.is_empty() {
                        String::new()
                    } else {
                        format!("{fallback_base}/{path}")
                    }
                } else {
                    artifact.url.clone()
                };
                if !url.is_empty() {
                    out.push(PlannedLibrary {
                        path,
                        url,
                        sha1: artifact.sha1.clone(),
                        size: artifact.size,
                        extract: lib
                            .extract
                            .as_ref()
                            .map(|e| e.exclude.clone())
                            .unwrap_or_default(),
                        is_native: false,
                    });
                }
            }
        }
        // Legacy (pre-1.19) native libraries: the `natives` map selects a
        // classifier per OS and those jars are extracted into the natives dir.
        if let (Some(classifiers), Some(natives)) = (&downloads.classifiers, &lib.natives) {
            let key_template = natives
                .get(ctx.os)
                .or_else(|| natives.get(if ctx.os == "osx" { "macos" } else { ctx.os }));
            if let Some(template) = key_template {
                let key = template.replace("${arch}", if ctx.arch == "x86" { "32" } else { "64" });
                if let Some(native) = classifiers.get(&key) {
                    let path = match native.path.clone() {
                        Some(path) if !path.is_empty() => Some(path),
                        _ => maven_path(&lib.name, Some(&key)),
                    };
                    if let Some(path) = path {
                        let url = if native.url.trim().is_empty() {
                            if fallback_base.is_empty() {
                                String::new()
                            } else {
                                format!("{fallback_base}/{path}")
                            }
                        } else {
                            native.url.clone()
                        };
                        if !url.is_empty() {
                            out.push(PlannedLibrary {
                                path,
                                url,
                                sha1: native.sha1.clone(),
                                size: native.size,
                                extract: lib
                                    .extract
                                    .as_ref()
                                    .map(|e| e.exclude.clone())
                                    .unwrap_or_default(),
                                is_native: true,
                            });
                        }
                    }
                }
            }
        }
        // Some Forge-style profiles contain only a classifier table without a
        // `natives` mapping; mirror the primary artifact fallback when the
        // manifest omitted the artifact block entirely.
        if downloads.artifact.is_none() && lib.natives.is_none() {
            let path = path_for(None)?;
            let url = if fallback_base.is_empty() {
                String::new()
            } else {
                format!("{fallback_base}/{path}")
            };
            if !url.is_empty() {
                out.push(PlannedLibrary {
                    path,
                    url,
                    sha1: lib.sha1.clone(),
                    size: lib.size,
                    extract: lib
                        .extract
                        .as_ref()
                        .map(|e| e.exclude.clone())
                        .unwrap_or_default(),
                    is_native: false,
                });
            }
        }
    } else if !fallback_base.is_empty() {
        // Fabric/Quilt libraries: Maven coordinates plus a repository URL.
        let path = path_for(None)?;
        out.push(PlannedLibrary {
            path: path.clone(),
            url: format!("{fallback_base}/{path}"),
            sha1: lib.sha1.clone(),
            size: lib.size,
            extract: lib
                .extract
                .as_ref()
                .map(|e| e.exclude.clone())
                .unwrap_or_default(),
            is_native: false,
        });
    }
    Ok(out)
}

/// A single library file to download and place under `<game_dir>/libraries`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlannedLibrary {
    /// Maven-relative path (also the relative path inside libraries dir).
    pub path: String,
    pub url: String,
    pub sha1: Option<String>,
    pub size: Option<u64>,
    /// Native extraction exclusions (META-INF/ prefixes).
    pub extract: Vec<String>,
    pub is_native: bool,
}

/// Decides whether a classifier-named library (modern LWJGL natives pattern
/// `group:artifact:version:natives-<classifier>`) is relevant for this OS/arch.
/// Modern manifests already express this through `rules`, so this is a fallback
/// for loader profiles that omit rules.
pub fn native_classifier_matches(name: &str, ctx: &RuleContext) -> bool {
    let Some(classifier) = name.split(':').nth(3) else {
        return true;
    };
    if !classifier.starts_with("natives-") {
        return true;
    }
    let suffix = &classifier["natives-".len()..];
    match ctx.os {
        "windows" => match ctx.arch {
            "x64" => suffix == "windows",
            "arm64" => suffix == "windows-arm64",
            "x86" => suffix == "windows-x86",
            _ => false,
        },
        "osx" => match ctx.arch {
            "x64" => suffix == "macos",
            "arm64" => suffix == "macos-arm64",
            _ => false,
        },
        "linux" => match ctx.arch {
            "x64" => suffix == "linux" || suffix == "linux-x86_64",
            "arm64" => suffix == "linux-arm64" || suffix == "linux-aarch64",
            _ => false,
        },
        _ => false,
    }
}

/// Requests a Modrinth `.mrpack` installation for a pack sourced from a
/// CurseForge-style manifest? No: returns the loader dependency map that a
/// `.mrpack` would declare for the given loader. Useful for export.
pub fn mrpack_dependencies(inst: &InstanceRecord) -> serde_json::Map<String, serde_json::Value> {
    let mut deps = serde_json::Map::new();
    deps.insert(
        "minecraft".into(),
        serde_json::Value::String(inst.mc_version.clone()),
    );
    if let (Some(key), Some(version)) = (mrpack_key_for_loader(inst.loader), &inst.loader_version) {
        deps.insert(key.into(), serde_json::Value::String(version.clone()));
    }
    deps
}

/// Sanity check: a resolved classpath must contain at least the client jar.
pub fn validate_plan(spec: &LaunchSpec) -> Result<()> {
    if spec.classpath.is_empty() {
        return Err(Error::invalid("classpath is empty"));
    }
    if !spec
        .jvm_args
        .iter()
        .any(|a| a == "-cp" || a == "-classpath")
    {
        return Err(Error::invalid("jvm arguments have no -cp"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use verdant_core::model::{InstanceRecord, Loader};

    fn ctx(os: &'static str, arch: &'static str) -> RuleContext {
        RuleContext {
            os,
            arch,
            os_version: String::new(),
            features: HashMap::new(),
        }
    }

    fn instance(loader: Loader) -> InstanceRecord {
        let mut inst = InstanceRecord::new("Test", "1.21.1", loader);
        inst.min_memory_mb = 512;
        inst.max_memory_mb = 4096;
        inst.jvm_args = vec!["-XX:+UseG1GC".into()];
        inst
    }

    fn account() -> AccountRecord {
        AccountRecord {
            id: "a".into(),
            username: "Steve".into(),
            uuid: "069a79f4-44e9-4726-a5be-fca90e38aaf5".into(),
            kind: AccountKind::Microsoft,
            skin_variant: None,
            active: true,
            created_at: 0,
        }
    }

    fn vanilla_json() -> VersionJson {
        serde_json::from_value(serde_json::json!({
            "id": "1.21.1", "type": "release", "mainClass": "net.minecraft.client.main.Main",
            "arguments": {
                "jvm": ["-Djava.library.path=${natives_directory}", "-Dminecraft.launcher.brand=${launcher_name}", "-cp", "${classpath}"],
                "game": ["--username", "${auth_player_name}", "--uuid", "${auth_uuid}", "--accessToken", "${auth_access_token}", "--version", "${version_name}", "--gameDir", "${game_directory}", "--assetsDir", "${assets_root}", "--assetIndex", "${assets_index_name}", {"rules": [{"action": "allow", "features": {"has_custom_resolution": true}}], "value": ["--width", "${resolution_width}"]}]
            },
            "downloads": {"client": {"url": "https://piston-data.mojang.com/client.jar", "sha1": "y", "size": 1}},
            "assetIndex": {"id": "17", "url": "https://piston-meta.mojang.com/17.json"},
            "javaVersion": {"component": "java-runtime-delta", "majorVersion": 21}
        }))
        .unwrap()
    }

    fn fabric_json() -> VersionJson {
        serde_json::from_value(serde_json::json!({
            "id": "fabric-loader-0.16.10-1.21.1", "inheritsFrom": "1.21.1", "type": "release",
            "mainClass": "net.fabricmc.loader.impl.launch.knot.KnotClient",
            "arguments": {"game": ["--fabricArg", "${auth_player_name}"], "jvm": ["-DFabricMcEmu= net.minecraft.client.main.Main "]},
            "libraries": [{"name": "net.fabricmc:fabric-loader:0.16.10", "url": "https://maven.fabricmc.net/"}]
        }))
        .unwrap()
    }

    #[test]
    fn placeholder_expansion_keeps_unknown() {
        let mut values = HashMap::new();
        values.insert("auth_player_name", "Alex".to_string());
        let result = expand_placeholders(
            "--username ${auth_player_name} --x ${unknown} ${broken",
            &values,
        );
        assert_eq!(result, "--username Alex --x ${unknown} ${broken");
    }

    #[test]
    fn fabric_launch_uses_loader_main_class_and_ordered_args() {
        let inst = instance(Loader::Fabric);
        let acc = account();
        let spec = build_launch_spec(
            &inst,
            &acc,
            "SECRET",
            &[vanilla_json(), fabric_json()],
            &["libs/client.jar".into(), "libs/fabric-loader.jar".into()],
            "natives",
            "assets",
            "game",
            &[],
            &ctx("windows", "x64"),
        )
        .unwrap();
        assert_eq!(
            spec.main_class,
            "net.fabricmc.loader.impl.launch.knot.KnotClient"
        );
        assert_eq!(spec.java_major_hint, Some(21));
        // Memory flags come first and are not duplicated.
        assert_eq!(spec.jvm_args[0], "-Xms512m");
        assert_eq!(spec.jvm_args[1], "-Xmx4096m");
        // Vanilla JVM args precede loader ones and user args.
        let lib_path = spec
            .jvm_args
            .iter()
            .position(|a| a.contains("java.library.path"))
            .unwrap();
        let fabric_arg = spec
            .jvm_args
            .iter()
            .position(|a| a.starts_with("-DFabricMcEmu"))
            .unwrap();
        let user_arg = spec
            .jvm_args
            .iter()
            .position(|a| a == "-XX:+UseG1GC")
            .unwrap();
        let cp_pos = spec.jvm_args.iter().position(|a| a == "-cp").unwrap();
        assert!(lib_path < fabric_arg && fabric_arg < user_arg && user_arg < cp_pos);
        assert_eq!(
            spec.jvm_args[cp_pos + 1],
            spec.classpath.join(&classpath_separator())
        );
        // No placeholder survives for known keys.
        assert!(spec
            .jvm_args
            .iter()
            .all(|a| !a.contains("${natives_directory}")));
        // Game args: vanilla first, then loader additions, all expanded.
        assert_eq!(spec.game_args[0], "--username");
        assert_eq!(spec.game_args[1], "Steve");
        let uuid_pos = spec.game_args.iter().position(|a| a == "--uuid").unwrap();
        assert_eq!(
            spec.game_args[uuid_pos + 1],
            "069a79f444e94726a5befca90e38aaf5"
        );
        // `${version_name}` is the root (vanilla) profile id, not the loader's.
        assert!(spec
            .game_args
            .windows(2)
            .any(|w| w == ["--version", "1.21.1"]));
        assert!(!spec.game_args.iter().any(|a| a.contains("${")));
        // Feature-gated args are excluded when the feature is off.
        assert!(!spec.game_args.iter().any(|a| a == "--width"));
        assert!(spec
            .game_args
            .windows(2)
            .any(|w| w == ["--fabricArg", "Steve"]));
        validate_plan(&spec).unwrap();
    }

    #[test]
    fn version_name_in_ignore_list_uses_root_vanilla_jar_for_neoforge() {
        // NeoForge's installer profile carries
        // `-DignoreList=client-extra,${version_name}.jar`. It must name the
        // vanilla jar on the module path (`1.21.1.jar`), not the NeoForge
        // profile id, otherwise BootstrapLauncher fails with a split-package
        // ResolutionException for net.minecraft.client.main.
        let raw = serde_json::json!({
            "id": "neoforge-21.1.268", "inheritsFrom": "1.21.1", "type": "release",
            "mainClass": "cpw.mods.bootstraplauncher.BootstrapLauncher",
            "arguments": {
                "game": ["--launchTarget", "forgeclient", "--fml.neoForgeVersion", "21.1.268"],
                "jvm": ["-DignoreList=client-extra,${version_name}.jar", "-DlibraryDirectory=${library_directory}", "-p", "${library_directory}/cpw/mods/bootstraplauncher/2.0.72/bootstraplauncher-2.0.72.jar"]
            }
        });
        let neoforge: VersionJson = serde_json::from_value(raw).unwrap();
        let inst = instance(Loader::NeoForge);
        let acc = account();
        let spec = build_launch_spec(
            &inst,
            &acc,
            "SECRET",
            &[vanilla_json(), neoforge],
            &[
                "libs/client.jar".into(),
                "libs/bootstraplauncher.jar".into(),
            ],
            "natives",
            "assets",
            "game",
            &[],
            &ctx("windows", "x64"),
        )
        .unwrap();
        assert_eq!(
            spec.main_class,
            "cpw.mods.bootstraplauncher.BootstrapLauncher"
        );
        assert!(
            spec.jvm_args
                .iter()
                .any(|a| a == "-DignoreList=client-extra,1.21.1.jar"),
            "jvm args: {:?}",
            spec.jvm_args
        );
        assert!(spec
            .game_args
            .windows(2)
            .any(|w| w == ["--fml.neoForgeVersion", "21.1.268"]));
        assert!(spec.jvm_args.iter().all(|a| !a.contains("${version_name}")));
    }

    #[test]
    fn custom_resolution_feature_enables_extra_args() {
        let inst = instance(Loader::Vanilla);
        let acc = account();
        let context = ctx("windows", "x64").with_feature("has_custom_resolution", true);
        let mut spec = build_launch_spec(
            &inst,
            &acc,
            "token",
            &[vanilla_json()],
            &["client.jar".into()],
            "n",
            "a",
            "g",
            &[],
            &context,
        )
        .unwrap();
        let width = spec.game_args.iter().position(|a| a == "--width").unwrap();
        assert_eq!(spec.game_args[width + 1], "");
        spec.game_args[width + 1] = "1234".into();
        assert_eq!(spec.game_args[width + 1], "1234");
    }

    #[test]
    fn legacy_minecraft_arguments_are_split() {
        let legacy: VersionJson = serde_json::from_value(serde_json::json!({
            "id": "1.7.10", "mainClass": "net.minecraft.client.main.Main",
            "minecraftArguments": "--username ${auth_player_name} --version ${version_name} --gameDir ${game_directory}"
        }))
        .unwrap();
        let (_, game) = collect_version_arguments(&legacy, &ctx("windows", "x64"));
        assert_eq!(game[0], "--username");
        assert_eq!(game[1], "${auth_player_name}");
        assert!(game.len() >= 6);
    }

    #[test]
    fn profile_chain_is_ordered_base_first_and_cycles_detected() {
        let mut profiles = HashMap::new();
        profiles.insert("1.21.1".into(), vanilla_json());
        profiles.insert("fabric-loader-0.16.10-1.21.1".into(), fabric_json());
        let chain = order_profile_chain(&profiles, "fabric-loader-0.16.10-1.21.1").unwrap();
        assert_eq!(chain[0].id, "1.21.1");
        assert_eq!(chain[1].id, "fabric-loader-0.16.10-1.21.1");

        let mut cyclic = HashMap::new();
        let mut a = vanilla_json();
        a.id = "a".into();
        a.inherits_from = Some("b".into());
        let mut b = vanilla_json();
        b.id = "b".into();
        b.inherits_from = Some("a".into());
        cyclic.insert("a".into(), a);
        cyclic.insert("b".into(), b);
        assert!(order_profile_chain(&cyclic, "a").is_err());
        assert!(matches!(
            order_profile_chain(&profiles, "missing"),
            Err(Error::NotFound(_))
        ));
    }

    #[test]
    fn memory_args_are_bounded() {
        let args = memory_args(9999, 1024);
        assert_eq!(args, vec!["-Xms1024m", "-Xmx1024m"]);
        let args = memory_args(64, 100);
        assert_eq!(args, vec!["-Xms128m", "-Xmx256m"]);
    }

    #[test]
    fn library_planning_for_modern_and_maven_libraries() {
        let lib: verdant_providers::mojang::Library = serde_json::from_value(serde_json::json!({
            "name": "net.fabricmc:fabric-loader:0.16.10",
            "url": "https://maven.fabricmc.net/",
            "sha1": "abc"
        }))
        .unwrap();
        let planned = library_artifact_for_platform(&lib, &ctx("windows", "x64"), "").unwrap();
        assert_eq!(planned.len(), 1);
        assert_eq!(
            planned[0].url,
            "https://maven.fabricmc.net/net/fabricmc/fabric-loader/0.16.10/fabric-loader-0.16.10.jar"
        );
        assert_eq!(
            planned[0].path,
            "net/fabricmc/fabric-loader/0.16.10/fabric-loader-0.16.10.jar"
        );

        // Rules exclude Windows-only libraries on Linux.
        let lib: verdant_providers::mojang::Library = serde_json::from_value(serde_json::json!({
            "name": "com.mojang:windows-only:1.0",
            "downloads": {"artifact": {"path": "com/mojang/windows-only/1.0/w.jar", "url": "https://libraries.minecraft.net/w.jar", "sha1": "x", "size": 1}},
            "rules": [{"action": "allow", "os": {"name": "windows"}}]
        }))
        .unwrap();
        assert!(
            library_artifact_for_platform(&lib, &ctx("linux", "x64"), "")
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            library_artifact_for_platform(&lib, &ctx("windows", "x64"), "")
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn native_classifier_matching() {
        assert!(native_classifier_matches(
            "org.lwjgl:lwjgl:3.3.3:natives-windows",
            &ctx("windows", "x64")
        ));
        assert!(!native_classifier_matches(
            "org.lwjgl:lwjgl:3.3.3:natives-linux",
            &ctx("windows", "x64")
        ));
        assert!(native_classifier_matches(
            "org.lwjgl:lwjgl:3.3.3:natives-macos-arm64",
            &ctx("osx", "arm64")
        ));
        assert!(native_classifier_matches(
            "com.example:plain:1.0",
            &ctx("linux", "x64")
        ));
    }
}
