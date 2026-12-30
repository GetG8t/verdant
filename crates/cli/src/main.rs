//! `verdant` — headless command-line interface for the launcher core.
//!
//! Every subcommand operates on a launcher home directory (`VERDANT_HOME` or
//! `--home`). The CLI is the primary integration surface for self-checks and
//! scripting; the desktop UI calls the same `LauncherService` methods.

use std::path::PathBuf;
use std::time::Duration;

use base64::Engine;
use clap::{Parser, Subcommand};
use tokio_util::sync::CancellationToken;

use verdant_core::config::Paths;
use verdant_core::jobs::JobState;
use verdant_core::model::{ContentKind, Loader, Provider};
use verdant_core::{Error, Result};
use verdant_instances::service::helpers::ServiceConfig;
use verdant_instances::LauncherService;

#[derive(Parser)]
#[command(
    name = "verdant",
    version,
    about = "Verdant Launcher command-line interface"
)]
struct Cli {
    /// Launcher home directory (overrides VERDANT_HOME).
    #[arg(long, global = true)]
    home: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Show launcher home paths and provider configuration status.
    Info,
    /// Start the long-lived JSON-RPC bridge on stdin/stdout (used by the UI shell).
    Rpc,
    /// Download and verify the Mojang / loader metadata for an instance (no launch).
    Prepare { instance_id: String },
    Instance {
        #[command(subcommand)]
        command: InstanceCommand,
    },
    Account {
        #[command(subcommand)]
        command: AccountCommand,
    },
    Skin {
        #[command(subcommand)]
        command: SkinCommand,
    },
    Content {
        #[command(subcommand)]
        command: ContentCommand,
    },
    Browse {
        #[command(subcommand)]
        command: BrowseCommand,
    },
    /// Benchmark synchronous launcher operations (prepare, unpack, hashing)
    /// and report the process RSS before/after.
    Bench {
        #[arg(long, default_value_t = 3)]
        rounds: u32,
        #[arg(long, default_value_t = 16)]
        size_mb: u32,
        /// Keep the temporary benchmark home (default: delete after run).
        #[arg(long)]
        keep: bool,
    },
    /// Run the mock-backed end-to-end flow and print a JSON summary.
    #[command(hide = true)]
    Dev {
        #[command(subcommand)]
        command: DevCommand,
    },
}

#[derive(Subcommand)]
enum DevCommand {
    /// Serve fixture endpoints on 127.0.0.1 for tests (prints the base URL).
    FixtureServer {
        #[arg(long)]
        port: Option<u16>,
    },
}

#[derive(Subcommand)]
enum InstanceCommand {
    List,
    Create {
        #[arg(long)]
        name: String,
        #[arg(long)]
        mc_version: String,
        #[arg(long, default_value = "vanilla")]
        loader: String,
        #[arg(long)]
        loader_version: Option<String>,
        #[arg(long)]
        max_memory_mb: Option<u32>,
    },
    Show {
        id: String,
    },
    Delete {
        id: String,
    },
    Clone {
        id: String,
    },
    Export {
        id: String,
        #[arg(long)]
        out: PathBuf,
    },
    Import {
        #[arg(long)]
        zip: PathBuf,
    },
    /// Prepare metadata, Java and files without launching.
    Install {
        id: String,
    },
    /// Re-verify every prepared file and re-download anything missing or corrupt.
    Repair {
        id: String,
    },
    /// Launch the game and stream logs until it exits (Ctrl+C stops watching).
    Launch {
        id: String,
        #[arg(long)]
        account_id: Option<String>,
        /// Cancel the launch preparation after this many seconds (test hook).
        #[arg(long)]
        cancel_after: Option<u64>,
    },
    Logs {
        id: String,
        #[arg(long, default_value_t = 200)]
        tail: usize,
    },
    /// Install a Modrinth project or a pack zip into an instance and print JSON.
    AddContent {
        id: String,
        /// Modrinth project id/slug, or path to a .mrpack / CurseForge zip.
        #[arg(long)]
        project: Option<String>,
        #[arg(long)]
        pack: Option<PathBuf>,
        /// For CurseForge packs/files this is the numeric project id; for
        /// Modrinth it is the project id.
        #[arg(long)]
        source: Option<String>,
        /// Numeric CurseForge file id (defaults to the newest compatible file).
        #[arg(long)]
        file_id: Option<u64>,
        #[arg(long, default_value = "mod")]
        kind: String,
        #[arg(long)]
        version_id: Option<String>,
        #[arg(long)]
        provider: Option<String>,
    },
    ListContent {
        id: String,
    },
    SetContentEnabled {
        content_id: String,
        #[arg(long)]
        enabled: bool,
    },
    RemoveContent {
        content_id: String,
    },
    SwitchContent {
        content_id: String,
        version_id: String,
    },
    UpdateContent {
        content_id: String,
    },
}

#[derive(Subcommand)]
enum AccountCommand {
    List,
    AddOffline {
        #[arg(long)]
        username: String,
    },
    SetActive {
        id: String,
    },
    Remove {
        id: String,
    },
    MicrosoftLogin {
        /// Sign-in flow: `auto` (browser PKCE when the client id supports it, otherwise device code), `browser`, or `device`.
        #[arg(long, default_value = "auto")]
        method: String,
        /// Print the browser sign-in URL instead of opening it automatically.
        #[arg(long)]
        no_browser: bool,
        /// Wait for device sign-in to complete (browser sign-in always waits).
        #[arg(long)]
        wait: bool,
    },
}

#[derive(Subcommand)]
enum SkinCommand {
    List,
    /// Import a local PNG file into the library.
    Import {
        #[arg(long)]
        path: PathBuf,
        #[arg(long)]
        name: Option<String>,
        #[arg(long, default_value = "classic")]
        variant: String,
    },
    Delete {
        id: String,
    },
    /// Print a library skin as base64 PNG for verification.
    Export {
        id: String,
    },
    Apply {
        id: String,
        #[arg(long)]
        variant: Option<String>,
    },
    Capes {
        #[command(subcommand)]
        command: CapeCommand,
    },
}

#[derive(Subcommand)]
enum CapeCommand {
    List,
    Set { cape_id: String },
    Hide,
}

#[derive(Subcommand)]
enum ContentCommand {
    /// Print the resolved dependency/version list without downloading.
    Resolve {
        #[arg(long)]
        provider: String,
        #[arg(long)]
        project: String,
        #[arg(long)]
        mc_version: String,
        #[arg(long)]
        loader: String,
        #[arg(long, default_value = "mod")]
        kind: String,
    },
    Search {
        #[arg(long)]
        provider: String,
        #[arg(long)]
        query: String,
        #[arg(long, default_value = "mod")]
        kind: String,
        #[arg(long)]
        mc_version: Option<String>,
        #[arg(long)]
        loader: Option<String>,
    },
}

#[derive(Subcommand)]
enum BrowseCommand {
    Search {
        #[arg(long)]
        provider: String,
        #[arg(long)]
        query: String,
        #[arg(long, default_value = "mod")]
        kind: String,
        #[arg(long)]
        mc_version: Option<String>,
        #[arg(long)]
        loader: Option<String>,
        #[arg(long, default_value_t = 20)]
        limit: u32,
    },
}

struct Ctx {
    service: LauncherService,
}

async fn run() -> std::result::Result<(), CliError> {
    let cli = Cli::parse();
    if let Some(home) = &cli.home {
        std::env::set_var("VERDANT_HOME", home);
    }
    std::env::set_var(
        "RUST_LOG",
        std::env::var("RUST_LOG").unwrap_or_else(|_| "warn".into()),
    );
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_writer(std::io::stderr)
        .try_init();

    let paths = Paths::discover().map_err(CliError::msg)?;
    let service = LauncherService::new(paths, ServiceConfig::from_env()).map_err(CliError::msg)?;
    let ctx = Ctx { service };

    match cli.command {
        Command::Info => print_json(&info_json(&ctx.service)).map_err(CliError::msg)?,
        Command::Rpc => {
            verdant_cli::rpc::serve(ctx.service)
                .await
                .map_err(CliError::msg)?;
        }
        Command::Prepare { instance_id } => {
            let prepared = ctx
                .service
                .prepare_instance(&instance_id, &CancellationToken::new())
                .await
                .map_err(CliError::msg)?;
            print_json(&prepared_summary(&prepared)).map_err(CliError::msg)?;
        }
        Command::Instance { command } => instance_command(&ctx, command)
            .await
            .map_err(CliError::msg)?,
        Command::Account { command } => account_command(&ctx, command)
            .await
            .map_err(CliError::msg)?,
        Command::Skin { command } => skin_command(&ctx, command).await.map_err(CliError::msg)?,
        Command::Content { command } => content_command(&ctx, command)
            .await
            .map_err(CliError::msg)?,
        Command::Browse { command } => {
            browse_command(&ctx, command).await.map_err(CliError::msg)?
        }
        Command::Bench {
            rounds,
            size_mb,
            keep,
        } => {
            verdant_cli::bench::run(rounds, size_mb, keep)
                .await
                .map_err(CliError::msg)?;
        }
        Command::Dev { command } => match command {
            DevCommand::FixtureServer { port } => {
                verdant_cli::fixture::serve(port.unwrap_or(0))
                    .await
                    .map_err(CliError::msg)?;
            }
        },
    }
    Ok(())
}

fn info_json(service: &LauncherService) -> serde_json::Value {
    serde_json::json!({
        "version": env!("CARGO_PKG_VERSION"),
        "home": service.paths.root,
        "db": service.paths.db_path,
        "providers": {
            "modrinth": service.config.modrinth_base_url.clone().unwrap_or_else(|| verdant_providers::modrinth::DEFAULT_BASE_URL.to_string()),
            "curseforge_configured": service.curseforge_configured(),
            "microsoft_client_configured": service.microsoft_configured(),
        }
    })
}

fn prepared_summary(
    prepared: &verdant_instances::service::helpers::PreparedProfile,
) -> serde_json::Value {
    serde_json::json!({
        "instance_id": prepared.instance.id,
        "leaf_profile": prepared.leaf_id,
        "vanilla_profile": prepared.vanilla_id,
        "java_major": prepared.java_major,
        "assets_index": prepared.assets_index,
        "classpath": prepared.classpath,
        "natives_dir": prepared.natives_dir,
        "game_dir": prepared.game_dir,
    })
}

async fn instance_command(ctx: &Ctx, command: InstanceCommand) -> Result<()> {
    let service = &ctx.service;
    match command {
        InstanceCommand::List => print_json(&service.store.list_instances().await?),
        InstanceCommand::Create {
            name,
            mc_version,
            loader,
            loader_version,
            max_memory_mb,
        } => {
            let loader: Loader = loader.parse()?;
            let rec = service
                .create_instance(
                    &name,
                    &mc_version,
                    loader,
                    loader_version.as_deref(),
                    max_memory_mb,
                )
                .await?;
            print_json(&rec)
        }
        InstanceCommand::Show { id } => print_json(&service.store.get_instance(&id).await?),
        InstanceCommand::Delete { id } => {
            service.delete_instance(&id).await?;
            print_json(&serde_json::json!({"deleted": id}))
        }
        InstanceCommand::Clone { id } => print_json(&service.clone_instance(&id).await?),
        InstanceCommand::Export { id, out } => {
            service.export_instance(&id, &out).await?;
            print_json(&serde_json::json!({"exported": id, "path": out}))
        }
        InstanceCommand::Import { zip } => print_json(&service.import_instance(&zip).await?),
        InstanceCommand::Install { id } => {
            let prepared = service
                .prepare_instance(&id, &CancellationToken::new())
                .await?;
            print_json(&prepared_summary(&prepared))
        }
        InstanceCommand::Repair { id } => {
            let prepared = service
                .repair_instance(&id, &CancellationToken::new())
                .await?;
            print_json(&prepared_summary(&prepared))
        }
        InstanceCommand::Launch {
            id,
            account_id,
            cancel_after,
        } => {
            let (job_id, cancel) = service.jobs.create("launch", "Launching game");
            service.jobs.start(&job_id);
            if let Some(secs) = cancel_after {
                let token = cancel.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_secs(secs)).await;
                    token.cancel();
                });
            }
            // Subscribe before starting so no early log lines are missed.
            let mut rx = service.logs.subscribe();
            let printer = tokio::spawn(async move {
                loop {
                    match rx.recv().await {
                        Ok(line) => eprintln!("{}", line.text()),
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(_) => break,
                    }
                }
            });
            let running = match service
                .launch_instance(&id, account_id.as_deref(), &cancel)
                .await
            {
                Ok(running) => running,
                Err(err) => {
                    let state = if matches!(err, Error::Cancelled) {
                        JobState::Cancelled
                    } else {
                        JobState::Failed
                    };
                    service.jobs.finish(&job_id, state, Some(err.to_string()));
                    printer.abort();
                    return Err(err);
                }
            };
            let pid = running.pid;
            let joined = running.completion.await?;
            printer.abort();
            match joined {
                Ok(exit) => {
                    service.jobs.finish(
                        &job_id,
                        if exit.success {
                            JobState::Completed
                        } else {
                            JobState::Failed
                        },
                        if exit.success {
                            None
                        } else {
                            Some(format!("Game exited with {:?}", exit.code))
                        },
                    );
                    print_json(&serde_json::json!({"pid": pid, "exit": exit}))
                }
                Err(err) => {
                    service
                        .jobs
                        .finish(&job_id, JobState::Failed, Some(err.to_string()));
                    Err(err)
                }
            }
        }
        InstanceCommand::Logs { id, tail } => {
            let (mut lines, next, running) = service.logs_after(&id, 0);
            // A new CLI process has an empty in-memory ring buffer; fall back
            // to the launch log file on disk so logs survive between commands.
            if lines.is_empty() {
                let log_file = service
                    .paths
                    .game_dir(&id)
                    .join("logs")
                    .join("verdant-launch.log");
                if let Ok(text) = std::fs::read_to_string(log_file) {
                    for (seq, raw) in text.lines().enumerate() {
                        let (level, logger, message) =
                            verdant_instances::process::parse_log_line(raw);
                        lines.push(verdant_instances::process::LogLine {
                            instance_id: id.clone(),
                            seq: seq as u64,
                            stream: "stdout".into(),
                            level,
                            logger,
                            message,
                        });
                    }
                }
            }
            let start = lines.len().saturating_sub(tail);
            print_json(
                &serde_json::json!({"running": running, "next_seq": next, "lines": lines[start..]}),
            )
        }
        InstanceCommand::AddContent {
            id,
            project,
            pack,
            source,
            file_id,
            kind,
            version_id,
            provider,
        } => {
            let kind = ContentKind::from_loose(&kind);
            let provider = provider.map(|p| p.parse::<Provider>()).transpose()?;
            let outcome = if let Some(path) = pack {
                service
                    .install_pack_zip(&id, &path, &CancellationToken::new())
                    .await?
            } else {
                let project = project
                    .ok_or_else(|| Error::invalid("either --project or --pack is required"))?;
                let provider = provider.unwrap_or_else(|| {
                    if source
                        .as_deref()
                        .is_some_and(|s| s.chars().all(|c| c.is_ascii_digit()))
                    {
                        Provider::CurseForge
                    } else {
                        Provider::Modrinth
                    }
                });
                match provider {
                    Provider::Modrinth => {
                        service
                            .install_modrinth_project(
                                &id,
                                &project,
                                kind,
                                version_id.as_deref(),
                                &CancellationToken::new(),
                            )
                            .await?
                    }
                    Provider::Local => {
                        return Err(Error::invalid(
                            "local content is discovered from the instance folder and cannot be installed from a provider",
                        ));
                    }
                    Provider::CurseForge => {
                        let mod_id: u64 = source
                            .as_deref()
                            .and_then(|s| s.parse::<u64>().ok())
                            .or_else(|| project.parse::<u64>().ok())
                            .ok_or_else(|| {
                                Error::invalid("a numeric CurseForge project id is required")
                            })?;
                        let file_id: u64 = match file_id {
                            Some(f) => f,
                            None => {
                                let inst = service.store.get_instance(&id).await?;
                                service
                                    .curseforge()
                                    .mod_files(mod_id, Some(&inst.mc_version), Some(inst.loader))
                                    .await?
                                    .into_iter()
                                    .next()
                                    .ok_or_else(|| {
                                        Error::NotFound("no compatible CurseForge file".into())
                                    })?
                                    .id
                            }
                        };
                        service
                            .install_curseforge_file(
                                &id,
                                mod_id,
                                file_id,
                                kind,
                                &CancellationToken::new(),
                            )
                            .await?
                    }
                }
            };
            print_json(&outcome)
        }
        InstanceCommand::ListContent { id } => print_json(&service.store.list_content(&id).await?),
        InstanceCommand::SetContentEnabled {
            content_id,
            enabled,
        } => print_json(&service.set_content_enabled(&content_id, enabled).await?),
        InstanceCommand::RemoveContent { content_id } => {
            print_json(&service.remove_content(&content_id).await?)
        }
        InstanceCommand::SwitchContent {
            content_id,
            version_id,
        } => print_json(
            &service
                .switch_content_version(&content_id, &version_id, &CancellationToken::new())
                .await?,
        ),
        InstanceCommand::UpdateContent { content_id } => print_json(
            &service
                .update_content(&content_id, &CancellationToken::new())
                .await?,
        ),
    }
}

async fn account_command(ctx: &Ctx, command: AccountCommand) -> Result<()> {
    let service = &ctx.service;
    match command {
        AccountCommand::List => {
            print_json(&service.store.list_accounts().await?)?;
        }
        AccountCommand::AddOffline { username } => {
            print_json(&service.add_offline_account(&username).await?)?;
        }
        AccountCommand::SetActive { id } => {
            service.set_active_account(&id).await?;
            print_json(&serde_json::json!({"active": id}))?;
        }
        AccountCommand::Remove { id } => {
            service.remove_account(&id).await?;
            print_json(&serde_json::json!({"removed": id}))?;
        }
        AccountCommand::MicrosoftLogin {
            method,
            no_browser,
            wait,
        } => {
            let mode = method.to_ascii_lowercase();
            if !matches!(mode.as_str(), "auto" | "browser" | "device") {
                return Err(Error::invalid("--method must be auto, browser or device"));
            }
            let browser_supported = service.integrations_config().microsoft_browser_supported;
            if mode == "browser" && !browser_supported {
                return Err(Error::Unsupported(
                    "Browser sign-in needs your own Azure app registration; the Nintendo Switch test client id supports only --method device.".into(),
                ));
            }
            if mode == "browser" || (mode == "auto" && browser_supported) {
                let start = service.start_microsoft_browser_login(!no_browser).await?;
                print_json(&serde_json::json!({
                    "method": "browser",
                    "flow_id": start.flow_id,
                    "authorize_url": start.authorize_url,
                    "redirect_uri": start.redirect_uri,
                    "opened": start.opened,
                    "message": start.message,
                    "expires_in": start.expires_in,
                }))?;
                wait_for_microsoft_login(service, &start.flow_id, 1).await?;
            } else {
                let (flow_id, code) = service.start_microsoft_device_login().await?;
                print_json(&serde_json::json!({
                    "method": "device",
                    "flow_id": flow_id,
                    "user_code": code.user_code,
                    "verification_uri": code.verification_uri,
                    "message": code.message,
                    "expires_in": code.expires_in,
                    "interval": code.interval,
                }))?;
                if wait {
                    wait_for_microsoft_login(service, &flow_id, code.interval).await?;
                }
            }
        }
    }
    Ok(())
}

async fn wait_for_microsoft_login(
    service: &LauncherService,
    flow_id: &str,
    mut interval: u64,
) -> Result<()> {
    use verdant_instances::service::LoginPoll;

    loop {
        tokio::time::sleep(Duration::from_secs(interval.clamp(1, 60))).await;
        match service.poll_microsoft_login(flow_id).await? {
            LoginPoll::Pending { interval: next } => interval = next,
            LoginPoll::Completed(account) => return print_json(&*account),
        }
    }
}

async fn skin_command(ctx: &Ctx, command: SkinCommand) -> Result<()> {
    let service = &ctx.service;
    match command {
        SkinCommand::List => print_json(&service.list_skins().await?),
        SkinCommand::Import {
            path,
            name,
            variant,
        } => {
            let bytes = std::fs::read(&path)?;
            let name = name.unwrap_or_else(|| {
                path.file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Imported skin")
                    .to_string()
            });
            print_json(&service.import_skin(&name, &variant, &bytes).await?)
        }
        SkinCommand::Delete { id } => {
            service.delete_skin(&id).await?;
            print_json(&serde_json::json!({"deleted": id}))
        }
        SkinCommand::Export { id } => {
            let bytes = service.read_skin(&id).await?;
            print_json(&serde_json::json!({
                "id": id,
                "png_base64": base64::engine::general_purpose::STANDARD.encode(bytes),
            }))
        }
        SkinCommand::Apply { id, variant } => {
            service.apply_skin(&id, variant.as_deref(), None).await?;
            print_json(&serde_json::json!({"applied": id}))
        }
        SkinCommand::Capes { command } => match command {
            CapeCommand::List => print_json(&service.list_capes(None).await?),
            CapeCommand::Set { cape_id } => {
                service.set_cape(Some(&cape_id), None).await?;
                print_json(&serde_json::json!({"cape": cape_id}))
            }
            CapeCommand::Hide => {
                service.set_cape(None, None).await?;
                print_json(&serde_json::json!({"cape": null}))
            }
        },
    }
}

async fn content_command(ctx: &Ctx, command: ContentCommand) -> Result<()> {
    let service = &ctx.service;
    match command {
        ContentCommand::Search {
            provider,
            query,
            kind,
            mc_version,
            loader,
        } => {
            let provider: Provider = provider.parse()?;
            let kind = ContentKind::from_loose(&kind);
            let loader = loader.map(|l| l.parse::<Loader>()).transpose()?;
            match provider {
                Provider::Modrinth => {
                    let results = service
                        .modrinth
                        .search(&verdant_providers::modrinth::SearchQuery {
                            query,
                            project_type: Some(kind),
                            game_version: mc_version,
                            loader,
                            index: None,
                            offset: 0,
                            limit: 20,
                        })
                        .await?;
                    print_json(&results)
                }
                Provider::CurseForge => {
                    let page = service
                        .curseforge()
                        .search(&query, kind, mc_version.as_deref(), loader, 0, 20)
                        .await?;
                    print_json(&page)
                }
                Provider::Local => Err(Error::invalid("local is not a remote content provider")),
            }
        }
        ContentCommand::Resolve {
            provider,
            project,
            mc_version,
            loader,
            kind,
        } => {
            let provider: Provider = provider.parse()?;
            let loader: Loader = loader.parse()?;
            let kind = ContentKind::from_loose(&kind);
            match provider {
                Provider::Modrinth => {
                    let plan = service
                        .modrinth
                        .plan_project(&project, kind, &mc_version, loader)
                        .await?;
                    print_json(&plan)
                }
                Provider::Local => Err(Error::invalid("local is not a remote content provider")),
                Provider::CurseForge => {
                    let mod_id: u64 = project.parse().map_err(|_| {
                        Error::invalid("CurseForge resolve requires a numeric project id")
                    })?;
                    let files = service
                        .curseforge()
                        .mod_files(mod_id, Some(&mc_version), Some(loader))
                        .await?;
                    print_json(&serde_json::json!({
                        "files": files.iter().map(|f| serde_json::json!({
                            "id": f.id, "name": f.display_name, "file_name": f.file_name,
                            "download_url": f.download_url, "hashes": f.hashes,
                            "dependencies": f.dependencies.iter().map(|d| serde_json::json!({"mod_id": d.mod_id, "relation_type": d.relation_type})).collect::<Vec<_>>(),
                        })).collect::<Vec<_>>(),
                    }))
                }
            }
        }
    }
}

async fn browse_command(ctx: &Ctx, command: BrowseCommand) -> Result<()> {
    let BrowseCommand::Search {
        provider,
        query,
        kind,
        mc_version,
        loader,
        limit: _,
    } = command;
    content_command(
        ctx,
        ContentCommand::Search {
            provider,
            query,
            kind,
            mc_version,
            loader,
        },
    )
    .await
}

fn print_json<T: serde::Serialize>(value: &T) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}

#[derive(Debug)]
struct CliError(String);

impl CliError {
    fn msg(err: impl std::fmt::Display) -> Self {
        Self(err.to_string())
    }
}

impl From<Error> for CliError {
    fn from(err: Error) -> Self {
        Self(err.to_string())
    }
}

impl std::fmt::Display for CliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for CliError {}

#[tokio::main]
async fn main() {
    match run().await {
        Ok(()) => {}
        Err(err) => {
            eprintln!("error: {err}");
            std::process::exit(1);
        }
    }
}
