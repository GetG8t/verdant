//! Tauri IPC commands. Each command is a thin adapter over `LauncherService`
//! or a background job; all heavy work happens in the service.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{Manager, State};
use tauri_plugin_dialog::DialogExt;

use verdant_core::jobs::{JobSnapshot, JobState};
use verdant_core::model::{
    ContentKind, ContentRecord, InstanceRecord, Loader, SkinRecord, SkinTag,
};
use verdant_core::Error;
use verdant_instances::process::{redact_secrets, LogLine};
use verdant_instances::service::helpers::InstallOutcome;
use verdant_instances::service::migration::{ExternalImportResult, ExternalImportScan, ExternalSkinImportResult};
use verdant_instances::service::report::{BugReportInput, BugReportResult};
use verdant_instances::service::versions::McVersionInfo;
use verdant_instances::service::{ConflictReport, HealthReport, LoginPoll, ScreenshotRecord};
use verdant_providers::curseforge::{CfFile, CfMod, CfModPage};
use verdant_providers::modrinth::{ModrinthProject, ModrinthVersion, SearchResults};
use verdant_providers::skins::Cape;

use crate::jobs::{spawn_job, JobOutcome};
use crate::{Bootstrap, ConfigDto, IpcError, IpcResult, PathsDto, SettingsDto};

type App = tauri::AppHandle;

fn internal(err: impl std::fmt::Display) -> IpcError {
    IpcError {
        code: "internal".into(),
        message: err.to_string(),
    }
}

#[tauri::command(rename_all = "snake_case")]
pub async fn bootstrap(app: App, state: State<'_, crate::AppState>) -> IpcResult<Bootstrap> {
    #[cfg(windows)]
    if let Some(window) = app.get_webview_window("main") {
        set_webview_memory_target(&window, true);
    }
    let service = state.service.clone();
    let instances = service.store.list_instances().await?;
    let accounts = service.store.list_accounts().await?;
    let skins = service.list_skins().await?;
    let theme = service
        .store
        .setting("theme")
        .await?
        .unwrap_or_else(|| "dark".into());
    let language = service.store.setting("language").await?;
    let reduced_motion = service
        .store
        .setting("reduced_motion")
        .await?
        .map(|v| v == "true")
        .unwrap_or(false);
    let discord_rpc_enabled = service
        .store
        .setting("discord_rpc_enabled")
        .await?
        .map(|v| v == "true")
        .unwrap_or(true);
    let discord_client_id = Some(crate::discord::DEFAULT_APPLICATION_ID.to_string());
    let new_year_effects_enabled = service
        .store
        .setting("new_year_effects_enabled")
        .await?
        .map(|v| v == "true")
        .unwrap_or(true);
    let new_year_seen_year = service
        .store
        .setting("new_year_seen_year")
        .await?
        .and_then(|v| v.trim().parse::<i32>().ok());
    let integrations = service.integrations_config();
    Ok(Bootstrap {
        instances,
        accounts,
        skins,
        settings: SettingsDto {
            theme,
            language,
            reduced_motion,
            curseforge_base_url: integrations.curseforge_base_url.clone(),
            discord_rpc_enabled,
            discord_client_id,
            new_year_effects_enabled,
            new_year_seen_year,
        },
        jobs: service.jobs().list(),
        paths: PathsDto {
            data_dir: service.paths.root.to_string_lossy().into_owned(),
        },
        config: integrations,
    })
}

#[tauri::command(rename_all = "snake_case")]
pub async fn list_instances(state: State<'_, crate::AppState>) -> IpcResult<Vec<InstanceRecord>> {
    Ok(state.service.store.list_instances().await?)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct CreateInstanceInput {
    pub name: String,
    pub mc_version: String,
    pub loader: Loader,
    #[serde(default)]
    pub loader_version: Option<String>,
    #[serde(default)]
    pub max_memory_mb: Option<u32>,
    #[serde(default)]
    pub icon: Option<String>,
}

#[tauri::command(rename_all = "snake_case")]
pub async fn create_instance(
    state: State<'_, crate::AppState>,
    input: CreateInstanceInput,
) -> IpcResult<InstanceRecord> {
    let mut rec = state
        .service
        .create_instance(
            &input.name,
            &input.mc_version,
            input.loader,
            input.loader_version.as_deref(),
            input.max_memory_mb,
        )
        .await?;
    if let Some(icon) = input.icon.map(|value| value.trim().to_string()) {
        if !icon.is_empty() {
            rec.icon = Some(icon);
            rec = state.service.update_instance(rec).await?;
        }
    }
    Ok(rec)
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct InstancePatch {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub max_memory_mb: Option<u32>,
    #[serde(default)]
    pub min_memory_mb: Option<u32>,
    #[serde(default)]
    pub jvm_args: Option<Vec<String>>,
    #[serde(default)]
    pub java_path: Option<String>,
    #[serde(default)]
    pub group_name: Option<String>,
    #[serde(default)]
    pub tags: Option<Vec<String>>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub loader_version: Option<String>,
    #[serde(default)]
    pub mc_version: Option<String>,
    #[serde(default)]
    pub loader: Option<Loader>,
}

#[tauri::command(rename_all = "snake_case")]
pub async fn update_instance(
    state: State<'_, crate::AppState>,
    id: String,
    patch: InstancePatch,
) -> IpcResult<InstanceRecord> {
    let mut rec = state.service.store.get_instance(&id).await?;
    if let Some(name) = patch.name {
        rec.name = name;
    }
    if let Some(mem) = patch.max_memory_mb {
        rec.max_memory_mb = mem;
    }
    if let Some(mem) = patch.min_memory_mb {
        rec.min_memory_mb = mem;
    }
    if let Some(args) = patch.jvm_args {
        if args.len() > 128 || args.iter().any(|a| a.len() > 512) {
            return Err(IpcError {
                code: "invalid_input".into(),
                message: "too many or too long JVM arguments".into(),
            });
        }
        rec.jvm_args = args;
    }
    if let Some(java) = patch.java_path {
        let trimmed = java.trim();
        if !trimmed.is_empty() && !std::path::Path::new(trimmed).is_file() {
            return Err(IpcError {
                code: "invalid_input".into(),
                message: format!("Java executable does not exist: {trimmed}"),
            });
        }
        rec.java_path = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        };
    }
    if let Some(group) = patch.group_name {
        let trimmed = group.trim();
        rec.group_name = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.chars().take(40).collect())
        };
    }
    if let Some(tags) = patch.tags {
        rec.tags = tags
            .into_iter()
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty() && t.len() <= 24)
            .take(16)
            .collect();
    }
    if let Some(notes) = patch.notes {
        rec.notes = Some(notes);
    }
    if let Some(icon) = patch.icon {
        let trimmed = icon.trim();
        if trimmed.len() > 2_000_000 {
            return Err(IpcError {
                code: "invalid_input".into(),
                message: "instance avatar is too large".into(),
            });
        }
        rec.icon = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        };
    }
    if let Some(version) = patch.loader_version {
        rec.loader_version = Some(version).filter(|v| !v.trim().is_empty());
    }
    if let Some(version) = patch.mc_version {
        rec.mc_version = version;
    }
    if let Some(loader) = patch.loader {
        rec.loader = loader;
    }
    Ok(state.service.update_instance(rec).await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn delete_instance(state: State<'_, crate::AppState>, id: String) -> IpcResult<()> {
    state.service.delete_instance(&id).await?;
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn clone_instance(
    state: State<'_, crate::AppState>,
    id: String,
) -> IpcResult<InstanceRecord> {
    Ok(state.service.clone_instance(&id).await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn export_instance(
    state: State<'_, crate::AppState>,
    id: String,
    dest_path: String,
) -> IpcResult<()> {
    if dest_path.trim().is_empty() {
        return Err(IpcError {
            code: "invalid_input".into(),
            message: "export path is required".into(),
        });
    }
    state
        .service
        .export_instance(&id, &PathBuf::from(dest_path))
        .await?;
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn import_instance(
    state: State<'_, crate::AppState>,
    zip_path: String,
) -> IpcResult<InstanceRecord> {
    Ok(state
        .service
        .import_instance(&PathBuf::from(zip_path))
        .await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn pick_pack_file(app: App) -> IpcResult<Option<String>> {
    Ok(app
        .dialog()
        .file()
        .set_title("Choose a modpack")
        .add_filter("Minecraft modpacks", &["mrpack", "zip"])
        .blocking_pick_file()
        .and_then(|file| file.into_path().ok())
        .map(|path| path.to_string_lossy().into_owned()))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn pick_backup_file(app: App) -> IpcResult<Option<String>> {
    Ok(app
        .dialog()
        .file()
        .set_title("Choose a Verdant instance backup")
        .add_filter("Verdant instance backup", &["zip"])
        .blocking_pick_file()
        .and_then(|file| file.into_path().ok())
        .map(|path| path.to_string_lossy().into_owned()))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn pick_export_destination(
    app: App,
    suggested_name: Option<String>,
) -> IpcResult<Option<String>> {
    let raw = suggested_name.unwrap_or_else(|| "instance".into());
    let safe: String = raw
        .trim()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' || c == ' ' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let stem = safe.trim().trim_matches('-');
    let file_name = format!("{}.zip", if stem.is_empty() { "instance" } else { stem });
    Ok(app
        .dialog()
        .file()
        .set_title("Export Verdant instance")
        .set_file_name(file_name)
        .add_filter("Verdant instance backup", &["zip"])
        .blocking_save_file()
        .and_then(|file| file.into_path().ok())
        .map(|path| path.to_string_lossy().into_owned()))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_cape_png(state: State<'_, crate::AppState>, url: String) -> IpcResult<Vec<u8>> {
    Ok(state.service.fetch_cape_texture(&url).await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn set_discord_rpc(
    state: State<'_, crate::AppState>,
    enabled: bool,
    _client_id: Option<String>,
) -> IpcResult<()> {
    state
        .service
        .store
        .set_setting(
            "discord_rpc_enabled",
            if enabled { "true" } else { "false" },
        )
        .await?;
    state.discord.configure(
        enabled,
        Some(crate::discord::DEFAULT_APPLICATION_ID.to_string()),
    );
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn open_instance_folder(
    state: State<'_, crate::AppState>,
    instance_id: String,
) -> IpcResult<()> {
    let instance = state.service.store.get_instance(&instance_id).await?;
    let game_dir = state.service.paths.game_dir(&instance.id);
    std::fs::create_dir_all(&game_dir)
        .map_err(|err| internal(format!("Could not prepare the instance folder: {err}")))?;
    open::that_detached(&game_dir)
        .map_err(|err| internal(format!("Could not open the instance folder: {err}")))?;
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn check_for_update(
    state: State<'_, crate::AppState>,
) -> IpcResult<crate::updater::UpdateInfo> {
    Ok(crate::updater::check_update(&state).await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn install_update(app: App, state: State<'_, crate::AppState>) -> IpcResult<()> {
    crate::updater::download_and_install_update(&app, &state).await?;
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn install_pack_archive(
    app: App,
    state: State<'_, crate::AppState>,
    path: String,
) -> IpcResult<JobSnapshot> {
    let archive = PathBuf::from(path.trim());
    if !archive.is_file() {
        return Err(IpcError {
            code: "invalid_input".into(),
            message: format!("Pack archive not found: {}", archive.display()),
        });
    }
    let label = archive
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.trim().is_empty())
        .map(|stem| format!("Installing {}", stem.chars().take(60).collect::<String>()))
        .unwrap_or_else(|| "Installing local modpack".into());
    Ok(spawn_job(
        &app,
        &state,
        "modpack",
        &label,
        move |service, cancel| async move {
            verdant_core::jobs::report_stage("Reading pack manifest…");
            let outcome = service
                .install_local_pack_archive(&archive, &cancel)
                .await?;
            Ok(catalog_pack_outcome(outcome))
        },
    ))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn install_instance(
    app: App,
    state: State<'_, crate::AppState>,
    id: String,
) -> IpcResult<JobSnapshot> {
    let service_check = state.service.store.get_instance(&id).await?;
    let label = format!("Installing {}", service_check.name);
    Ok(spawn_job(
        &app,
        &state,
        "install",
        &label,
        move |service, cancel| async move {
            let prepared = service.prepare_instance(&id, &cancel).await?;
            verdant_core::jobs::report_stage(format!(
                "Preparing Java {} runtime…",
                prepared.java_major
            ));
            let java = service
                .ensure_java_runtime(&prepared.instance, prepared.java_major, &cancel)
                .await?;
            Ok(JobOutcome::message(format!(
                "Ready to play ({} libraries, Java {} runtime ready)",
                prepared.classpath.len(),
                java.major
            )))
        },
    ))
}

/// Force-verifies every prepared file (client jar, libraries, natives, asset
/// index) and re-downloads whatever is missing or fails its checksum. Unlike
/// `install_instance` this ignores the readiness fast path.
#[tauri::command(rename_all = "snake_case")]
pub async fn repair_instance(
    app: App,
    state: State<'_, crate::AppState>,
    id: String,
) -> IpcResult<JobSnapshot> {
    let service_check = state.service.store.get_instance(&id).await?;
    if state.service.is_running(&id) {
        return Err(IpcError {
            code: "conflict".into(),
            message: "stop the running game before repairing its installation".into(),
        });
    }
    let label = format!("Repairing {}", service_check.name);
    Ok(spawn_job(
        &app,
        &state,
        "repair",
        &label,
        move |service, cancel| async move {
            let prepared = service.repair_instance(&id, &cancel).await?;
            verdant_core::jobs::report_stage(format!(
                "Preparing Java {} runtime…",
                prepared.java_major
            ));
            let java = service
                .ensure_java_runtime(&prepared.instance, prepared.java_major, &cancel)
                .await?;
            Ok(JobOutcome::message(format!(
                "Installation verified and repaired ({} libraries, Java {} runtime ready)",
                prepared.classpath.len(),
                java.major
            )))
        },
    ))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn launch_instance(
    app: App,
    state: State<'_, crate::AppState>,
    id: String,
    account_id: Option<String>,
) -> IpcResult<JobSnapshot> {
    let service_check = state.service.store.get_instance(&id).await?;
    if state.service.is_running(&id) {
        return Err(IpcError {
            code: "conflict".into(),
            message: "this instance is already running".into(),
        });
    }
    let label = format!("Launching {}", service_check.name);
    let discord = state.discord.clone();
    let record = service_check.clone();
    Ok(spawn_job(
        &app,
        &state,
        "launch",
        &label,
        move |service, cancel| async move {
            let running = service
                .launch_instance(&id, account_id.as_deref(), &cancel)
                .await?;
            discord.set_playing(Some(crate::discord::PlayingInfo {
                instance_name: record.name,
                mc_version: record.mc_version,
                loader: format!("{:?}", record.loader),
                started_at: running.started_ms / 1000,
            }));
            verdant_core::jobs::report_stage("Game running");
            let completion = running.completion.await;
            discord.set_playing(None);
            let exit = completion??;
            let summary = format!(
                "Game exited with code {} ({:.1}s)",
                exit.code
                    .map(|c| c.to_string())
                    .unwrap_or_else(|| "?".into()),
                exit.elapsed_ms as f64 / 1000.0
            );
            // A non-zero exit (crash, killed JVM) is a failed launch job so the
            // UI reports it as an error instead of a green "done" toast. The
            // crash report hint (if one was written) is already in the log stream.
            if exit.success {
                Ok(JobOutcome::message(summary))
            } else {
                Err(Error::other(summary))
            }
        },
    ))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn list_jobs(state: State<'_, crate::AppState>) -> IpcResult<Vec<JobSnapshot>> {
    Ok(state.service.jobs().list())
}

#[tauri::command]
pub fn clear_finished_jobs(state: State<'_, crate::AppState>) -> Vec<String> {
    let ids = state.service.jobs().clear_finished();
    crate::jobs::forget_results(&ids);
    ids
}

#[tauri::command(rename_all = "snake_case")]
pub async fn list_minecraft_versions(
    state: State<'_, crate::AppState>,
    include_snapshots: bool,
) -> IpcResult<Vec<McVersionInfo>> {
    Ok(state
        .service
        .list_minecraft_versions(include_snapshots)
        .await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn list_loader_versions(
    state: State<'_, crate::AppState>,
    loader: Loader,
    mc_version: String,
) -> IpcResult<Vec<String>> {
    Ok(state
        .service
        .list_loader_versions(loader, &mc_version)
        .await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn cancel_job(state: State<'_, crate::AppState>, id: String) -> IpcResult<bool> {
    Ok(state.service.jobs().cancel(&id))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn list_content(
    state: State<'_, crate::AppState>,
    instance_id: String,
) -> IpcResult<Vec<ContentRecord>> {
    Ok(state.service.list_content(&instance_id).await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn set_content_enabled(
    state: State<'_, crate::AppState>,
    id: String,
    enabled: bool,
) -> IpcResult<ContentRecord> {
    Ok(state.service.set_content_enabled(&id, enabled).await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn remove_content(state: State<'_, crate::AppState>, id: String) -> IpcResult<()> {
    state.service.remove_content(&id).await?;
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn switch_content_version(
    app: App,
    state: State<'_, crate::AppState>,
    id: String,
    version_id: String,
) -> IpcResult<JobSnapshot> {
    Ok(spawn_job(
        &app,
        &state,
        "content",
        "Switching version",
        move |service, cancel| async move {
            let outcome = service
                .switch_content_version(&id, &version_id, &cancel)
                .await?;
            Ok(JobOutcome {
                message: Some(format!("Installed {} file(s)", outcome.installed.len())),
                manual: outcome.manual,
                warnings: outcome.warnings,
                data: None,
            })
        },
    ))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn update_content(
    app: App,
    state: State<'_, crate::AppState>,
    id: String,
) -> IpcResult<JobSnapshot> {
    Ok(spawn_job(
        &app,
        &state,
        "content",
        "Updating content",
        move |service, cancel| async move {
            let outcome = service.update_content(&id, &cancel).await?;
            Ok(JobOutcome {
                message: Some(
                    outcome.warnings.first().cloned().unwrap_or_else(|| {
                        format!("Installed {} file(s)", outcome.installed.len())
                    }),
                ),
                manual: outcome.manual,
                warnings: outcome.warnings,
                data: None,
            })
        },
    ))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn install_modrinth_project(
    app: App,
    state: State<'_, crate::AppState>,
    instance_id: String,
    project_id: String,
    kind: String,
    version_id: Option<String>,
) -> IpcResult<JobSnapshot> {
    let kind = ContentKind::from_loose(&kind);
    let label = format!("Installing {project_id}");
    Ok(spawn_job(
        &app,
        &state,
        "install",
        &label,
        move |service, cancel| async move {
            let outcome = service
                .install_modrinth_project(
                    &instance_id,
                    &project_id,
                    kind,
                    version_id.as_deref(),
                    &cancel,
                )
                .await?;
            Ok(JobOutcome {
                message: Some(format!("Installed {} file(s)", outcome.installed.len())),
                manual: outcome.manual,
                warnings: outcome.warnings,
                data: None,
            })
        },
    ))
}

fn catalog_pack_outcome(outcome: InstallOutcome) -> JobOutcome {
    let message = match &outcome.instance {
        Some(instance) if outcome.manual.is_empty() => {
            format!("{} is in your library", instance.name)
        }
        Some(instance) => format!(
            "{} added; {} download(s) need your attention",
            instance.name,
            outcome.manual.len()
        ),
        None => "This archive needs a manual download".into(),
    };
    JobOutcome {
        message: Some(message),
        data: outcome.instance.map(|instance| {
            serde_json::json!({
                "instance_id": instance.id, "instance_name": instance.name,
            })
        }),
        manual: outcome.manual,
        warnings: outcome.warnings,
    }
}

#[tauri::command(rename_all = "snake_case")]
pub async fn install_modrinth_modpack(
    app: App,
    state: State<'_, crate::AppState>,
    project_id: String,
    version_id: Option<String>,
    title: String,
) -> IpcResult<JobSnapshot> {
    let label = format!("Installing {}", title.chars().take(80).collect::<String>());
    Ok(spawn_job(
        &app,
        &state,
        "modpack",
        &label,
        move |service, cancel| async move {
            let outcome = service
                .install_modrinth_modpack(&project_id, version_id.as_deref(), &cancel)
                .await?;
            Ok(catalog_pack_outcome(outcome))
        },
    ))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn install_curseforge_modpack(
    app: App,
    state: State<'_, crate::AppState>,
    mod_id: Value,
    file_id: Option<Value>,
    title: String,
) -> IpcResult<JobSnapshot> {
    let mod_id = value_to_u64(&mod_id, "mod_id")?;
    let file_id = file_id
        .as_ref()
        .map(|id| value_to_u64(id, "file_id"))
        .transpose()?;
    let label = format!("Installing {}", title.chars().take(80).collect::<String>());
    Ok(spawn_job(
        &app,
        &state,
        "modpack",
        &label,
        move |service, cancel| async move {
            let outcome = service
                .install_curseforge_modpack(mod_id, file_id, &cancel)
                .await?;
            Ok(catalog_pack_outcome(outcome))
        },
    ))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn install_local_content(
    app: App,
    state: State<'_, crate::AppState>,
    instance_id: String,
    path: String,
    kind: Option<String>,
) -> IpcResult<JobSnapshot> {
    let kind_hint = kind.as_deref().map(ContentKind::from_loose);
    let label = Path::new(&path)
        .file_name()
        .and_then(|name| name.to_str())
        .map(|name| format!("Installing {}", name.chars().take(80).collect::<String>()))
        .unwrap_or_else(|| "Installing local content".into());
    Ok(spawn_job(
        &app,
        &state,
        "install",
        &label,
        move |service, cancel| async move {
            let outcome = service
                .install_local_content(&instance_id, &PathBuf::from(path), kind_hint, &cancel)
                .await?;
            Ok(JobOutcome {
                message: Some(format!("Installed {} file(s)", outcome.installed.len())),
                manual: outcome.manual,
                warnings: outcome.warnings,
                data: None,
            })
        },
    ))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn install_pack_zip(
    app: App,
    state: State<'_, crate::AppState>,
    instance_id: String,
    zip_path: String,
) -> IpcResult<JobSnapshot> {
    Ok(spawn_job(
        &app,
        &state,
        "install",
        "Installing pack",
        move |service, cancel| async move {
            verdant_core::jobs::report_stage("Preparing pack installation…");
            let outcome = service
                .install_pack_zip(&instance_id, &PathBuf::from(zip_path), &cancel)
                .await?;
            let message = if outcome.manual.is_empty() {
                format!("Installed {} file(s)", outcome.installed.len())
            } else {
                format!(
                    "Installed {} file(s); {} need a manual download",
                    outcome.installed.len(),
                    outcome.manual.len()
                )
            };
            Ok(JobOutcome {
                message: Some(message),
                manual: outcome.manual,
                warnings: outcome.warnings,
                data: None,
            })
        },
    ))
}

#[allow(clippy::too_many_arguments)]
#[tauri::command(rename_all = "snake_case")]
pub async fn search_modrinth(
    state: State<'_, crate::AppState>,
    query: String,
    kind: String,
    game_version: Option<String>,
    loader: Option<Loader>,
    index: Option<String>,
    offset: Option<u32>,
    limit: Option<u32>,
) -> IpcResult<SearchResults> {
    let kind = ContentKind::from_loose(&kind);
    let index = index.filter(|i| {
        ["relevance", "downloads", "follows", "newest", "updated"].contains(&i.as_str())
    });
    Ok(state
        .service
        .modrinth
        .search(&verdant_providers::modrinth::SearchQuery {
            query,
            project_type: Some(kind),
            game_version: game_version.filter(|v| !v.trim().is_empty()),
            loader,
            index,
            offset: offset.unwrap_or(0),
            limit: limit.unwrap_or(20),
        })
        .await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_modrinth_project(
    state: State<'_, crate::AppState>,
    id_or_slug: String,
) -> IpcResult<ModrinthProject> {
    Ok(state.service.modrinth.project(&id_or_slug).await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_modrinth_versions(
    state: State<'_, crate::AppState>,
    project_id: String,
    game_version: Option<String>,
    loader: Option<Loader>,
) -> IpcResult<Vec<ModrinthVersion>> {
    Ok(state
        .service
        .modrinth
        .versions(&project_id, game_version.as_deref(), loader)
        .await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn search_curseforge(
    state: State<'_, crate::AppState>,
    query: String,
    kind: String,
    game_version: Option<String>,
    loader: Option<Loader>,
    index: Option<u32>,
    page_size: Option<u32>,
) -> IpcResult<CfModPage> {
    let kind = ContentKind::from_loose(&kind);
    Ok(state
        .service
        .curseforge()
        .search(
            &query,
            kind,
            game_version.as_deref().filter(|v| !v.trim().is_empty()),
            loader,
            index.unwrap_or(0),
            page_size.unwrap_or(20),
        )
        .await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_curseforge_project(
    state: State<'_, crate::AppState>,
    mod_id: Value,
) -> IpcResult<CfMod> {
    let mod_id = value_to_u64(&mod_id, "mod_id")?;
    Ok(state.service.curseforge().project(mod_id).await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_curseforge_files(
    state: State<'_, crate::AppState>,
    mod_id: Value,
    game_version: Option<String>,
    loader: Option<Loader>,
) -> IpcResult<Vec<CfFile>> {
    let mod_id = value_to_u64(&mod_id, "mod_id")?;
    Ok(state
        .service
        .curseforge()
        .mod_files(mod_id, game_version.as_deref(), loader)
        .await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn set_curseforge_key(
    state: State<'_, crate::AppState>,
    key: String,
) -> IpcResult<ConfigDto> {
    state.service.set_curseforge_key(&key).await?;
    Ok(state.service.integrations_config())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn clear_curseforge_key(state: State<'_, crate::AppState>) -> IpcResult<ConfigDto> {
    state.service.clear_curseforge_key().await?;
    Ok(state.service.integrations_config())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn test_curseforge(
    state: State<'_, crate::AppState>,
) -> IpcResult<verdant_instances::service::IntegrationTest> {
    Ok(state.service.test_curseforge().await)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn set_microsoft_client_id(
    state: State<'_, crate::AppState>,
    client_id: String,
) -> IpcResult<ConfigDto> {
    state.service.set_microsoft_client_id(&client_id).await?;
    Ok(state.service.integrations_config())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn clear_microsoft_client_id(state: State<'_, crate::AppState>) -> IpcResult<ConfigDto> {
    state.service.clear_microsoft_client_id().await?;
    Ok(state.service.integrations_config())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn test_microsoft_client_id(
    state: State<'_, crate::AppState>,
) -> IpcResult<verdant_instances::service::IntegrationTest> {
    Ok(state.service.test_microsoft_client_id().await)
}

#[derive(Serialize)]
pub struct LogsPage {
    pub lines: Vec<LogLine>,
    pub next_seq: u64,
    pub running: bool,
}

#[tauri::command(rename_all = "snake_case")]
pub async fn list_logs(
    state: State<'_, crate::AppState>,
    instance_id: String,
    after_seq: u64,
) -> IpcResult<LogsPage> {
    let (lines, next_seq, running) = state.service.logs_after(&instance_id, after_seq);
    Ok(LogsPage {
        lines,
        next_seq,
        running,
    })
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_modrinth_project_icons(
    state: State<'_, crate::AppState>,
    project_ids: Vec<String>,
) -> IpcResult<HashMap<String, String>> {
    Ok(state.service.modrinth_project_icons(&project_ids).await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn list_screenshots(
    state: State<'_, crate::AppState>,
    instance_id: Option<String>,
) -> IpcResult<Vec<ScreenshotRecord>> {
    Ok(state
        .service
        .list_screenshots(instance_id.as_deref())
        .await?)
}

fn screenshot_cache_dir(state: &crate::AppState, instance_id: &str) -> PathBuf {
    let safe_id: String = instance_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    state
        .service
        .paths
        .root
        .join("cache")
        .join("screenshots")
        .join(safe_id)
}

/// Builds (or reuses) a small JPEG preview for a screenshot. The gallery
/// shows these thumbnails so it never decodes multiple 4K PNGs at once.
#[tauri::command(rename_all = "snake_case")]
pub async fn screenshot_thumbnail(
    state: State<'_, crate::AppState>,
    instance_id: String,
    filename: String,
) -> IpcResult<String> {
    let source = state
        .service
        .screenshot_path(&instance_id, &filename)
        .await?;
    let meta = tokio::fs::metadata(&source).await.map_err(internal)?;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    let dir = screenshot_cache_dir(&state, &instance_id);
    tokio::fs::create_dir_all(&dir).await.map_err(internal)?;
    let target = dir.join(format!("{filename}.{mtime}.jpg"));
    if tokio::fs::try_exists(&target).await.unwrap_or(false) {
        return Ok(target.to_string_lossy().into_owned());
    }
    let source_path = source.clone();
    let target_path = target.clone();
    tokio::task::spawn_blocking(move || -> Result<(), String> {
        let image =
            image::open(&source_path).map_err(|err| format!("could not read screenshot: {err}"))?;
        let preview = image.thumbnail(640, 360).to_rgb8();
        let temp = target_path.with_file_name(format!(
            ".{}.{}.tmp",
            target_path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("thumb"),
            std::process::id()
        ));
        {
            let file = std::fs::File::create(&temp)
                .map_err(|err| format!("could not create thumbnail: {err}"))?;
            let mut writer = std::io::BufWriter::new(file);
            let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut writer, 82);
            encoder
                .encode_image(&preview)
                .map_err(|err| format!("could not encode thumbnail: {err}"))?;
        }
        std::fs::rename(&temp, &target_path)
            .or_else(|err| {
                if target_path.exists() {
                    let _ = std::fs::remove_file(&temp);
                    Ok(())
                } else {
                    Err(err)
                }
            })
            .map_err(|err| format!("could not store thumbnail: {err}"))
    })
    .await
    .map_err(internal)?
    .map_err(internal)?;
    Ok(target.to_string_lossy().into_owned())
}

async fn remove_screenshot_thumbnails(state: &crate::AppState, instance_id: &str, filename: &str) {
    let dir = screenshot_cache_dir(state, instance_id);
    let prefix = format!("{filename}.");
    let Ok(mut entries) = tokio::fs::read_dir(&dir).await else {
        return;
    };
    while let Ok(Some(entry)) = entries.next_entry().await {
        if let Some(name) = entry.file_name().to_str() {
            if name.starts_with(&prefix) && name.ends_with(".jpg") {
                let _ = tokio::fs::remove_file(entry.path()).await;
            }
        }
    }
}

#[tauri::command(rename_all = "snake_case")]
pub async fn delete_screenshot(
    state: State<'_, crate::AppState>,
    instance_id: String,
    filename: String,
) -> IpcResult<()> {
    state
        .service
        .delete_screenshot(&instance_id, &filename)
        .await?;
    remove_screenshot_thumbnails(&state, &instance_id, &filename).await;
    Ok(())
}

#[cfg(windows)]
pub(crate) fn set_webview_memory_target(window: &tauri::WebviewWindow, low: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
    };
    use windows_core::Interface;
    let level = if low {
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
    } else {
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
    };
    let _ = window.with_webview(move |webview| {
        let controller = webview.controller();
        unsafe {
            if let Ok(core) = controller.CoreWebView2() {
                if let Ok(webview) = core.cast::<ICoreWebView2_19>() {
                    let _ = webview.SetMemoryUsageTargetLevel(level);
                }
            }
        }
    });
}

/// Puts the launcher into a low-footprint state while Minecraft is running:
/// the window minimizes to the taskbar and WebView2 lowers its memory target.
/// Restoring a window the user already reopened is a no-op.
#[tauri::command(rename_all = "snake_case")]
pub async fn set_window_background_mode(app: App, enabled: bool) -> IpcResult<()> {
    let Some(window) = app.get_webview_window("main") else {
        return Ok(());
    };
    if enabled {
        window.minimize().map_err(internal)?;
    } else if window.is_minimized().unwrap_or(false) {
        window.unminimize().map_err(internal)?;
        let _ = window.set_focus();
    }
    #[cfg(windows)]
    set_webview_memory_target(&window, enabled);
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn list_crash_reports(
    state: State<'_, crate::AppState>,
    instance_id: String,
) -> IpcResult<Vec<String>> {
    Ok(state.service.crash_reports(&instance_id))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn read_crash_report(
    state: State<'_, crate::AppState>,
    instance_id: String,
    name: String,
) -> IpcResult<String> {
    Ok(redact_secrets(
        &state.service.read_crash_report(&instance_id, &name)?,
    ))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn share_crash_report(
    state: State<'_, crate::AppState>,
    instance_id: String,
    name: String,
) -> IpcResult<String> {
    Ok(state.service.share_crash_report(&instance_id, &name)?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_skin_png(
    state: State<'_, crate::AppState>,
    skin_id: String,
) -> IpcResult<Vec<u8>> {
    Ok(state.service.read_skin(&skin_id).await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn import_skin(
    state: State<'_, crate::AppState>,
    name: String,
    variant: String,
    png_base64: Option<String>,
    path: Option<String>,
) -> IpcResult<SkinRecord> {
    let bytes = if let Some(encoded) = png_base64 {
        base64::engine::general_purpose::STANDARD
            .decode(encoded.trim())
            .map_err(|_| IpcError {
                code: "invalid_input".into(),
                message: "skin image data is not valid base64".into(),
            })?
    } else if let Some(path) = path {
        let meta = std::fs::metadata(&path).map_err(|_| IpcError {
            code: "not_found".into(),
            message: format!("skin file not found: {path}"),
        })?;
        if meta.len() > verdant_providers::skins::MAX_SKIN_BYTES as u64 {
            return Err(IpcError {
                code: "invalid_input".into(),
                message: "skin file is larger than 1 MiB".into(),
            });
        }
        let path = PathBuf::from(path);
        tokio::task::spawn_blocking(move || std::fs::read(&path))
            .await
            .map_err(internal)?
            .map_err(|e| IpcError {
                code: "io".into(),
                message: format!("could not read skin file: {e}"),
            })?
    } else {
        return Err(IpcError {
            code: "invalid_input".into(),
            message: "provide png_base64 or path".into(),
        });
    };
    Ok(state.service.import_skin(&name, &variant, &bytes).await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn delete_skin(state: State<'_, crate::AppState>, id: String) -> IpcResult<()> {
    state.service.delete_skin(&id).await?;
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn rename_skin(
    state: State<'_, crate::AppState>,
    id: String,
    name: String,
) -> IpcResult<SkinRecord> {
    Ok(state.service.rename_skin(&id, &name).await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn set_skin_variant(
    state: State<'_, crate::AppState>,
    id: String,
    variant: String,
) -> IpcResult<SkinRecord> {
    Ok(state.service.set_skin_variant(&id, &variant).await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn set_skin_tags(
    state: State<'_, crate::AppState>,
    id: String,
    tags: Vec<SkinTag>,
) -> IpcResult<SkinRecord> {
    Ok(state.service.set_skin_tags(&id, &tags).await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn reorder_skins(state: State<'_, crate::AppState>, ids: Vec<String>) -> IpcResult<()> {
    state.service.reorder_skins(&ids).await?;
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn apply_skin(
    app: App,
    state: State<'_, crate::AppState>,
    skin_id: String,
    variant: Option<String>,
    account_id: Option<String>,
) -> IpcResult<JobSnapshot> {
    Ok(spawn_job(
        &app,
        &state,
        "skin",
        "Applying skin",
        move |service, cancel| async move {
            let work = service.apply_skin(&skin_id, variant.as_deref(), account_id.as_deref());
            tokio::select! {
                _ = cancel.cancelled() => Err(Error::Cancelled),
                result = work => result.map(|()| JobOutcome::message("Skin applied to your account")),
            }
        },
    ))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn list_capes(
    state: State<'_, crate::AppState>,
    account_id: Option<String>,
) -> IpcResult<Vec<Cape>> {
    Ok(state.service.list_capes(account_id.as_deref()).await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn set_cape(
    app: App,
    state: State<'_, crate::AppState>,
    cape_id: Option<String>,
    account_id: Option<String>,
) -> IpcResult<JobSnapshot> {
    Ok(spawn_job(
        &app,
        &state,
        "skin",
        "Updating cape",
        move |service, cancel| async move {
            let work = service.set_cape(cape_id.as_deref(), account_id.as_deref());
            tokio::select! {
                _ = cancel.cancelled() => Err(Error::Cancelled),
                result = work => result.map(|()| JobOutcome::message("Cape updated")),
            }
        },
    ))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn add_offline_account(
    state: State<'_, crate::AppState>,
    username: String,
) -> IpcResult<verdant_core::model::AccountRecord> {
    Ok(state.service.add_offline_account(&username).await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn remove_account(state: State<'_, crate::AppState>, id: String) -> IpcResult<()> {
    state.service.remove_account(&id).await?;
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn set_active_account(state: State<'_, crate::AppState>, id: String) -> IpcResult<()> {
    state.service.set_active_account(&id).await?;
    Ok(())
}

#[derive(Serialize)]
pub struct MicrosoftLoginStart {
    /// `"browser"` (authorization code + PKCE loopback) or `"device"` (one-time code).
    pub method: String,
    pub flow_id: String,
    /// One-time code for the device flow; empty for browser sign-in.
    pub user_code: String,
    /// Verification page for the device flow, or the authorize URL for browser sign-in.
    pub verification_uri: String,
    pub authorize_url: Option<String>,
    pub redirect_uri: Option<String>,
    /// Browser flow only: whether the system browser was launched.
    pub opened: Option<bool>,
    pub message: String,
    pub expires_in: u64,
    pub job: Option<JobSnapshot>,
}

/// Starts Microsoft sign-in. `method`:
/// - `"browser"`: Authorization Code + PKCE in the system browser.
/// - `"auto"` (default): browser sign-in if supported, otherwise device code.
/// - `"device"`: one-time code flow (works for both client id kinds).
#[tauri::command(rename_all = "snake_case")]
pub async fn start_microsoft_login(
    app: App,
    state: State<'_, crate::AppState>,
    method: Option<String>,
) -> IpcResult<MicrosoftLoginStart> {
    let requested = method.as_deref().unwrap_or("auto");
    let wants_browser = match requested {
        "browser" => true,
        "auto" => {
            state
                .service
                .integrations_config()
                .microsoft_browser_supported
        }
        "device" => false,
        other => {
            return Err(IpcError {
                code: "invalid_input".into(),
                message: format!("unknown sign-in method: {other}"),
            })
        }
    };
    let mut initial_delay = 1;
    let mut start = if wants_browser {
        let info = state.service.start_microsoft_browser_login(true).await?;
        MicrosoftLoginStart {
            method: "browser".into(),
            flow_id: info.flow_id,
            user_code: String::new(),
            verification_uri: info.authorize_url.clone(),
            authorize_url: Some(info.authorize_url),
            redirect_uri: Some(info.redirect_uri),
            opened: Some(info.opened),
            message: info.message,
            expires_in: info.expires_in,
            job: None,
        }
    } else {
        // Device code: explicit request, or the client id is the legacy
        // Nintendo Switch test id where browser sign-in is not available.
        let (flow_id, code) = state.service.start_microsoft_device_login().await?;
        initial_delay = code.interval.clamp(1, 60);
        MicrosoftLoginStart {
            method: "device".into(),
            flow_id,
            user_code: code.user_code,
            verification_uri: code.verification_uri,
            authorize_url: None,
            redirect_uri: None,
            opened: None,
            message: code.message,
            expires_in: code.expires_in,
            job: None,
        }
    };
    start.job = Some(spawn_poll_job(
        &app,
        &state,
        start.flow_id.clone(),
        initial_delay,
    ));
    Ok(start)
}

/// Re-opens the authorize URL of an active browser sign-in in the system
/// browser. Returns whether the browser launch command was started.
#[tauri::command(rename_all = "snake_case")]
pub async fn reopen_microsoft_login(
    state: State<'_, crate::AppState>,
    flow_id: String,
) -> IpcResult<bool> {
    Ok(state.service.reopen_microsoft_login_url(&flow_id)?)
}

/// Opens an https link in the system browser (for example the Microsoft
/// device sign-in page or the Azure portal). Only `https` URLs are accepted so
/// the webview can never ask the backend to launch local files or custom
/// schemes.
#[tauri::command(rename_all = "snake_case")]
pub async fn open_external_url(url: String) -> IpcResult<bool> {
    let parsed = url::Url::parse(url.trim()).map_err(|_| IpcError {
        code: "invalid_input".into(),
        message: "link is not a valid URL".into(),
    })?;
    if parsed.scheme() != "https" || parsed.host_str().is_none() {
        return Err(IpcError {
            code: "invalid_input".into(),
            message: "only https links can be opened in the system browser".into(),
        });
    }
    Ok(open::that_detached(parsed.as_str()).is_ok())
}

fn spawn_poll_job(
    app: &App,
    state: &State<'_, crate::AppState>,
    flow_id: String,
    initial_delay: u64,
) -> JobSnapshot {
    let registry = state.service.jobs().clone();
    let (job_id, _token) = registry.create("auth", "Signing in to Microsoft");
    registry.start(&job_id);
    let snapshot = registry.get(&job_id).expect("job exists");
    state
        .login_jobs
        .lock()
        .expect("login jobs lock")
        .insert(flow_id.clone(), job_id.clone());
    let app = app.clone();
    let service = state.service.clone();
    let task_job_id = job_id.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(initial_delay)).await;
        loop {
            if registry.is_cancelled(&task_job_id) {
                let _ = service.cancel_microsoft_login(&flow_id);
                registry.finish(
                    &task_job_id,
                    JobState::Cancelled,
                    Some("Sign-in cancelled".into()),
                );
                break;
            }
            match service.poll_microsoft_login(&flow_id).await {
                Ok(LoginPoll::Pending { interval }) => {
                    registry.progress(
                        &task_job_id,
                        0,
                        None,
                        Some("Waiting for sign-in in your browser...".into()),
                    );
                    tokio::time::sleep(Duration::from_secs(interval.clamp(1, 60))).await;
                }
                Ok(LoginPoll::Completed(account)) => {
                    registry.finish(
                        &task_job_id,
                        JobState::Completed,
                        Some(format!("Signed in as {}", account.username)),
                    );
                    if let Ok(accounts) = service.store.list_accounts().await {
                        crate::emit_to_window(&app, "auth://changed", accounts);
                    }
                    break;
                }
                Err(err) => {
                    let _ = service.cancel_microsoft_login(&flow_id);
                    let cancelled = registry.is_cancelled(&task_job_id);
                    registry.finish(
                        &task_job_id,
                        if cancelled {
                            JobState::Cancelled
                        } else {
                            JobState::Failed
                        },
                        if cancelled {
                            Some("Sign-in cancelled".into())
                        } else {
                            Some(err.to_string())
                        },
                    );
                    break;
                }
            }
        }
        if let Some(snapshot) = registry.get(&task_job_id) {
            crate::jobs::emit_job(&app, &snapshot);
        }
        app.state::<crate::AppState>()
            .login_jobs
            .lock()
            .expect("login jobs lock")
            .remove(&flow_id);
    });
    snapshot
}

#[tauri::command(rename_all = "snake_case")]
pub async fn cancel_microsoft_login(
    state: State<'_, crate::AppState>,
    flow_id: String,
) -> IpcResult<()> {
    state.service.cancel_microsoft_login(&flow_id)?;
    let job = state
        .login_jobs
        .lock()
        .expect("login jobs lock")
        .remove(&flow_id);
    if let Some(job) = job {
        state.service.jobs().cancel(&job);
    }
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn set_setting(
    state: State<'_, crate::AppState>,
    key: String,
    value: Value,
) -> IpcResult<()> {
    // The UI sends booleans for `reduced_motion` and strings for `theme`.
    let value = match value {
        Value::String(s) => s,
        Value::Bool(b) => b.to_string(),
        other => {
            return Err(IpcError {
                code: "invalid_input".into(),
                message: format!("unsupported setting value: {other}"),
            })
        }
    };
    state.service.set_setting(&key, &value).await?;
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_job_result(id: String) -> IpcResult<Option<Value>> {
    Ok(crate::jobs::result_for(&id))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn check_instance_health(
    state: State<'_, crate::AppState>,
    id: String,
) -> IpcResult<HealthReport> {
    Ok(state.service.check_instance_health(&id).await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn detect_conflicts(
    state: State<'_, crate::AppState>,
    instance_id: String,
) -> IpcResult<Vec<ConflictReport>> {
    Ok(state.service.detect_content_conflicts(&instance_id).await?)
}

fn value_to_u64(value: &Value, field: &str) -> std::result::Result<u64, IpcError> {
    match value {
        Value::Number(n) => n.as_u64().ok_or_else(|| IpcError {
            code: "invalid_input".into(),
            message: format!("{field} must be a positive integer"),
        }),
        Value::String(s) => s.trim().parse::<u64>().map_err(|_| IpcError {
            code: "invalid_input".into(),
            message: format!("{field} must be a numeric id, got '{s}'"),
        }),
        _ => Err(IpcError {
            code: "invalid_input".into(),
            message: format!("{field} must be a positive integer"),
        }),
    }
}

#[tauri::command(rename_all = "snake_case")]
pub async fn install_curseforge_file(
    app: App,
    state: State<'_, crate::AppState>,
    instance_id: String,
    project_id: Value,
    file_id: Value,
) -> IpcResult<JobSnapshot> {
    let mod_id = value_to_u64(&project_id, "project_id")?;
    let file = value_to_u64(&file_id, "file_id")?;
    Ok(spawn_job(
        &app,
        &state,
        "install",
        "Installing CurseForge file",
        move |service, cancel| async move {
            let outcome = service
                .install_curseforge_file(&instance_id, mod_id, file, ContentKind::Mod, &cancel)
                .await?;
            let message = if outcome.manual.is_empty() {
                format!("Installed {} file(s)", outcome.installed.len())
            } else {
                format!(
                    "Installed {} file(s); {} need a manual download",
                    outcome.installed.len(),
                    outcome.manual.len()
                )
            };
            Ok(JobOutcome {
                message: Some(message),
                manual: outcome.manual,
                warnings: outcome.warnings,
                data: None,
            })
        },
    ))
}


// ── Import from other launchers ────────────────────────────

#[tauri::command(rename_all = "snake_case")]
pub async fn scan_launcher_imports(
    state: State<'_, crate::AppState>,
) -> IpcResult<ExternalImportScan> {
    Ok(state.service.scan_launcher_imports().await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn import_external_instances(
    state: State<'_, crate::AppState>,
    ids: Vec<String>,
) -> IpcResult<ExternalImportResult> {
    Ok(state.service.import_external_instances(&ids).await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn import_external_skins(
    state: State<'_, crate::AppState>,
    ids: Vec<String>,
) -> IpcResult<ExternalSkinImportResult> {
    Ok(state.service.import_external_skins(&ids).await?)
}

// ── Custom themes ──────────────────────────────────────────

#[tauri::command(rename_all = "snake_case")]
pub async fn list_custom_themes(
    state: State<'_, crate::AppState>,
) -> IpcResult<Vec<crate::themes::ThemeInfo>> {
    Ok(crate::themes::list_custom_themes(&state.service.paths.root))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn pick_and_import_theme_zip(
    app: App,
    state: State<'_, crate::AppState>,
) -> IpcResult<Option<crate::themes::ThemeInfo>> {
    let picked = app
        .dialog()
        .file()
        .set_title("Choose a Verdant theme ZIP")
        .add_filter("Verdant theme", &["zip"])
        .blocking_pick_file()
        .and_then(|file| file.into_path().ok());
    let Some(path) = picked else { return Ok(None) };
    crate::themes::import_theme_zip(&state.service.paths.root, &path)
        .map(Some)
        .map_err(|message| IpcError { code: "invalid_input".into(), message })
}

#[tauri::command(rename_all = "snake_case")]
pub async fn delete_custom_theme(
    state: State<'_, crate::AppState>,
    id: String,
) -> IpcResult<()> {
    crate::themes::delete_custom_theme(&state.service.paths.root, &id)
        .map_err(|message| IpcError { code: "invalid_input".into(), message })?;
    let key = format!("custom:{}", id.trim().to_ascii_lowercase());
    if let Ok(Some(theme)) = state.service.store.setting("theme").await {
        if theme == key {
            let _ = state.service.set_setting("theme", "dark").await;
        }
    }
    Ok(())
}

// ── Bug reports ────────────────────────────────────────────

#[tauri::command(rename_all = "snake_case")]
pub async fn report_bug(
    state: State<'_, crate::AppState>,
    input: BugReportInput,
) -> IpcResult<BugReportResult> {
    let result = state.service.report_bug(&input).await?;
    if let Some(url) = result.mailto_url.as_deref() {
        open::that_detached(url)
            .map_err(|err| internal(format!("Could not open the email app: {err}")))?;
    }
    Ok(result)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn latest_log_info(
    state: State<'_, crate::AppState>,
) -> IpcResult<Option<Value>> {
    Ok(state
        .service
        .latest_log_info()
        .await
        .map(|(name, bytes)| serde_json::json!({ "name": name, "bytes": bytes })))
}
