//! Tauri v2 shell for Verdant.
//!
//! Commands are thin adapters: they validate/convert IPC arguments, run the
//! work through `LauncherService` or a background job, and emit compact DTOs
//! and events. No blocking I/O or long computations run on the UI thread.

mod commands;
mod discord;
mod jobs;
mod themes;
mod updater;

use std::sync::Arc;

use serde::Serialize;
use tauri::{Emitter, Manager};

use verdant_core::config::Paths;
use verdant_instances::service::helpers::ServiceConfig;
use verdant_instances::LauncherService;

pub struct AppState {
    pub service: Arc<LauncherService>,
    pub discord: Arc<discord::DiscordRpc>,
    /// Maps a device-code `flow_id` to the job id used for cancellation.
    pub login_jobs: std::sync::Mutex<std::collections::HashMap<String, String>>,
}

/// Lightweight bootstrap payload for the first paint.
#[derive(Serialize)]
pub struct Bootstrap {
    pub instances: Vec<verdant_core::model::InstanceRecord>,
    pub accounts: Vec<verdant_core::model::AccountRecord>,
    pub skins: Vec<verdant_core::model::SkinRecord>,
    pub settings: SettingsDto,
    pub jobs: Vec<verdant_core::jobs::JobSnapshot>,
    pub paths: PathsDto,
    pub config: ConfigDto,
}

#[derive(Serialize, Default)]
pub struct SettingsDto {
    pub theme: String,
    pub language: Option<String>,
    pub reduced_motion: bool,
    pub curseforge_base_url: Option<String>,
    pub discord_rpc_enabled: bool,
    pub discord_client_id: Option<String>,
    pub new_year_effects_enabled: bool,
    pub new_year_seen_year: Option<i32>,
}

#[derive(Serialize)]
pub struct PathsDto {
    pub data_dir: String,
}

/// Integration state includes where each credential comes from
/// (`environment`, `keyring`, `settings`) so the UI can explain precedence.
pub type ConfigDto = verdant_instances::service::IntegrationsConfig;

/// Errors are serialized as `{ code, message }` so the UI can show a precise,
/// localized message instead of a raw Rust debug string.
#[derive(Debug, Serialize)]
pub struct IpcError {
    pub code: String,
    pub message: String,
}

impl From<verdant_core::Error> for IpcError {
    fn from(err: verdant_core::Error) -> Self {
        Self {
            code: err.code().to_string(),
            message: err.to_string(),
        }
    }
}

impl From<tauri::Error> for IpcError {
    fn from(err: tauri::Error) -> Self {
        Self {
            code: "tauri".into(),
            message: err.to_string(),
        }
    }
}

impl From<tokio::task::JoinError> for IpcError {
    fn from(err: tokio::task::JoinError) -> Self {
        Self {
            code: "task".into(),
            message: format!("background task failed: {err}"),
        }
    }
}

type IpcResult<T> = std::result::Result<T, IpcError>;

/// WebView2 flags for a launcher that sits idle in the background most of the
/// time: disable browser services we never use (component updates, sync,
/// domain reliability reports, SmartScreen phishing lookups), shrink the
/// Chromium disk/media caches, and composite the mostly static UI in software
/// to cut the process tree's private memory by roughly 40%. Page network
/// requests (`fetch`, `<img>`) and WebGL (via its software fallback) still work.
///
/// `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` is preserved (our live E2E scripts
/// pass `--remote-debugging-port=9222` through it); our flags are appended.
#[cfg(windows)]
fn tune_webview2_background_cost() {
    const FLAGS: &str = "--disable-gpu --disable-background-networking --disable-component-update \
        --disable-sync --no-first-run --disable-domain-reliability \
        --disable-client-side-phishing-detection --disk-cache-size=1 --media-cache-size=1 \
        --renderer-process-limit=1 --process-per-site --disable-extensions \
        --disable-back-forward-cache \
        --js-flags=--max-old-space-size=96";
    let existing = std::env::var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS").unwrap_or_default();
    if existing.contains("--disable-background-networking") {
        return;
    }
    let merged = if existing.trim().is_empty() {
        FLAGS.to_string()
    } else {
        format!("{} {}", existing.trim(), FLAGS)
    };
    std::env::set_var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", merged);
}

pub fn run() {
    #[cfg(windows)]
    tune_webview2_background_cost();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let handle = app.handle().clone();
            // Service construction reads config from the environment and opens
            // SQLite off the main thread.
            let (tx, rx) = std::sync::mpsc::sync_channel::<
                std::result::Result<Arc<LauncherService>, String>,
            >(1);
            std::thread::Builder::new()
                .name("verdant-boot".into())
                .spawn(move || {
                    let result = (|| -> verdant_core::Result<LauncherService> {
                        let paths = Paths::discover()?;
                        LauncherService::new(paths, ServiceConfig::from_env())
                    })();
                    let _ = tx.send(result.map(Arc::new).map_err(|e| e.to_string()));
                })
                .expect("spawn boot thread");
            let service = rx
                .recv()
                .map_err(|_| "service init channel closed".to_string())?
                .map_err(std::io::Error::other)?;
            let discord_enabled = service
                .store
                .setting_blocking("discord_rpc_enabled")
                .ok()
                .flatten()
                .map(|value| value == "true")
                .unwrap_or(true);
            let discord_client_id = Some(discord::DEFAULT_APPLICATION_ID.to_string());
            let discord = Arc::new(discord::DiscordRpc::new(discord_enabled, discord_client_id));
            jobs::start_event_bridges(handle.clone(), service.clone());
            app.manage(AppState {
                service,
                discord,
                login_jobs: std::sync::Mutex::new(std::collections::HashMap::new()),
            });
            #[cfg(windows)]
            if let Some(window) = app.get_webview_window("main") {
                commands::set_webview_memory_target(&window, true);
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::bootstrap,
            commands::list_instances,
            commands::create_instance,
            commands::update_instance,
            commands::delete_instance,
            commands::clone_instance,
            commands::export_instance,
            commands::import_instance,
            commands::pick_pack_file,
            commands::install_pack_archive,
            commands::install_instance,
            commands::repair_instance,
            commands::launch_instance,
            commands::list_jobs,
            commands::clear_finished_jobs,
            commands::list_minecraft_versions,
            commands::list_loader_versions,
            commands::install_modrinth_modpack,
            commands::install_curseforge_modpack,
            commands::cancel_job,
            commands::get_job_result,
            commands::check_instance_health,
            commands::detect_conflicts,
            commands::list_content,
            commands::set_content_enabled,
            commands::remove_content,
            commands::switch_content_version,
            commands::update_content,
            commands::install_modrinth_project,
            commands::install_local_content,
            commands::install_pack_zip,
            commands::install_curseforge_file,
            commands::search_modrinth,
            commands::get_modrinth_project,
            commands::get_modrinth_versions,
            commands::search_curseforge,
            commands::get_curseforge_project,
            commands::get_curseforge_files,
            commands::list_logs,
            commands::get_modrinth_project_icons,
            commands::list_screenshots,
            commands::get_cape_png,
            commands::pick_backup_file,
            commands::pick_export_destination,
            commands::set_discord_rpc,
            commands::check_for_update,
            commands::install_update,
            commands::open_instance_folder,
            commands::screenshot_thumbnail,
            commands::delete_screenshot,
            commands::set_window_background_mode,
            commands::list_crash_reports,
            commands::read_crash_report,
            commands::share_crash_report,
            commands::get_skin_png,
            commands::import_skin,
            commands::delete_skin,
            commands::rename_skin,
            commands::set_skin_variant,
            commands::set_skin_tags,
            commands::reorder_skins,
            commands::apply_skin,
            commands::list_capes,
            commands::set_cape,
            commands::add_offline_account,
            commands::remove_account,
            commands::set_active_account,
            commands::start_microsoft_login,
            commands::reopen_microsoft_login,
            commands::cancel_microsoft_login,
            commands::open_external_url,
            commands::set_setting,
            commands::set_curseforge_key,
            commands::clear_curseforge_key,
            commands::test_curseforge,
            commands::set_microsoft_client_id,
            commands::clear_microsoft_client_id,
            commands::test_microsoft_client_id,
            commands::scan_launcher_imports,
            commands::import_external_instances,
            commands::import_external_skins,
            commands::list_custom_themes,
            commands::pick_and_import_theme_zip,
            commands::delete_custom_theme,
            commands::report_bug,
            commands::latest_log_info,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Verdant");
}

/// Emits a `name` event to the main window if it exists. Used by job runners.
pub fn emit_to_window(handle: &tauri::AppHandle, name: &str, payload: impl Serialize + Clone) {
    if let Some(window) = handle.get_webview_window("main") {
        let _ = window.emit(name, payload);
    } else {
        let _ = handle.emit(name, payload);
    }
}
