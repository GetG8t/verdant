//! Launch flow: account/session resolution, Java selection, command-line
//! construction, process start and post-exit bookkeeping.

use std::path::Path;

use tokio_util::sync::CancellationToken;

use verdant_core::model::{now_millis, AccountKind, AccountRecord, InstanceRecord};
use verdant_core::{Error, Result};
use verdant_providers::java::resolve_java;
use verdant_providers::mojang::RuleContext;

use super::helpers::*;
use super::LauncherService;
use crate::launch::{build_launch_spec, validate_plan};
use crate::process::{
    crash_share_text, default_log_file, list_crash_reports, read_crash_report, spawn_game,
    RunningGame,
};

impl LauncherService {
    /// Ensures the Java major required by an instance is usable. A custom
    /// executable is verified, otherwise the managed Temurin runtime is
    /// downloaded once and reused. Called during installation as well as
    /// launch so the first play never waits on a Java download.
    pub async fn ensure_java_runtime(
        &self,
        instance: &InstanceRecord,
        major: u32,
        cancel: &CancellationToken,
    ) -> Result<verdant_providers::java::JavaInstall> {
        match instance
            .java_path
            .as_deref()
            .map(str::trim)
            .filter(|path| !path.is_empty())
        {
            Some(path) => java_satisfies(Path::new(path), major).await,
            None => {
                resolve_java(
                    None,
                    major,
                    &self.paths.runtimes_dir,
                    &self.adoptium,
                    &self.downloader,
                    cancel,
                )
                .await
            }
        }
    }

    /// Prepares and launches an instance. The returned `RunningGame` resolves
    /// when the game exits; playtime and last-played are updated in the
    /// database at that point. Logs stream through `self.logs`.
    pub async fn launch_instance(
        &self,
        instance_id: &str,
        account_id: Option<&str>,
        cancel: &CancellationToken,
    ) -> Result<RunningGame> {
        if self.logs.is_running(instance_id) {
            return Err(Error::Conflict("this instance is already running".into()));
        }
        let prepared = self.prepare_instance(instance_id, cancel).await?;
        let inst = prepared.instance.clone();

        let java = self
            .ensure_java_runtime(&inst, prepared.java_major, cancel)
            .await?;
        let (account, session_token) = self.select_launch_account(account_id).await?;

        let classpath: Vec<String> = prepared
            .classpath
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        let natives_str = prepared.natives_dir.to_string_lossy().into_owned();
        let assets_str = prepared.assets_dir.to_string_lossy().into_owned();
        let game_str = prepared.game_dir.to_string_lossy().into_owned();
        let ctx = RuleContext::current();
        let spec = build_launch_spec(
            &inst,
            &account,
            &session_token,
            &prepared.versions,
            &classpath,
            &natives_str,
            &assets_str,
            &game_str,
            std::slice::from_ref(&natives_str),
            &ctx,
        )?;
        validate_plan(&spec)?;
        // Never log `args`: it contains the session token and UUID.
        let mut args = Vec::with_capacity(spec.jvm_args.len() + 1 + spec.game_args.len());
        args.extend(spec.jvm_args.iter().cloned());
        args.push(spec.main_class.clone());
        args.extend(spec.game_args.iter().cloned());
        write_launcher_profiles(&prepared.game_dir)?;

        let log_file = default_log_file(&prepared.game_dir);
        let session_id = self.store.start_play_session(instance_id).await?;
        let started_ms = now_millis();
        let running = match spawn_game(
            instance_id,
            &java.path,
            &args,
            &prepared.game_dir,
            &log_file,
            self.logs.clone(),
        ) {
            Ok(running) => running,
            Err(err) => {
                let _ = self
                    .store
                    .finish_play_session(&session_id, instance_id, started_ms, None)
                    .await;
                return Err(err);
            }
        };
        let crate::process::RunningGame {
            pid,
            completion: inner,
            ..
        } = running;
        let store = self.store.clone();
        let hub = self.logs.clone();
        let instance_id_owned = instance_id.to_string();
        let game_dir = prepared.game_dir.clone();
        let completion = tokio::spawn(async move {
            let exit = match inner.await {
                Ok(Ok(exit)) => exit,
                Ok(Err(err)) => {
                    let _ = store
                        .finish_play_session(&session_id, &instance_id_owned, started_ms, None)
                        .await;
                    return Err(err);
                }
                Err(join_err) => {
                    let _ = store
                        .finish_play_session(&session_id, &instance_id_owned, started_ms, None)
                        .await;
                    return Err(Error::other(format!("game watcher failed: {join_err}")));
                }
            };
            let _ = store
                .finish_play_session(&session_id, &instance_id_owned, started_ms, exit.code)
                .await;
            if !exit.success {
                let latest = list_crash_reports(&game_dir).into_iter().next();
                if let Some(latest) = latest {
                    hub.system(
                        &instance_id_owned,
                        &format!("Crash report saved: crash-reports/{latest} (open the Crash reports tab to copy it)"),
                    );
                }
            }
            Ok(exit)
        });
        Ok(RunningGame {
            pid,
            started_ms,
            completion,
        })
    }

    async fn select_launch_account(
        &self,
        account_id: Option<&str>,
    ) -> Result<(AccountRecord, String)> {
        let accounts = self.store.list_accounts().await?;
        let account = match account_id {
            Some(id) => accounts
                .into_iter()
                .find(|a| a.id == id)
                .ok_or_else(|| Error::NotFound(format!("account {id}")))?,
            None => accounts
                .iter()
                .find(|a| a.active)
                .cloned()
                .or_else(|| accounts.first().cloned())
                .ok_or_else(|| Error::invalid("Add an account before launching the game"))?,
        };
        match account.kind {
            AccountKind::Offline => Ok((account, "0".to_string())),
            AccountKind::Microsoft => {
                let session = self.microsoft_access_token(&account.id).await?;
                Ok((account, session.access_token))
            }
        }
    }

    // ------------------------------------------------------------------
    // Logs and crash reports
    // ------------------------------------------------------------------

    pub fn logs_after(
        &self,
        instance_id: &str,
        after_seq: u64,
    ) -> (Vec<crate::process::LogLine>, u64, bool) {
        self.logs.lines_after(instance_id, after_seq)
    }

    pub fn crash_reports(&self, instance_id: &str) -> Vec<String> {
        list_crash_reports(&self.paths.game_dir(instance_id))
    }

    pub fn read_crash_report(&self, instance_id: &str, name: &str) -> Result<String> {
        read_crash_report(&self.paths.game_dir(instance_id), name)
    }

    /// Builds a shareable crash bundle with secrets redacted.
    pub fn share_crash_report(&self, instance_id: &str, name: &str) -> Result<String> {
        crash_share_text(&self.paths.game_dir(instance_id), name)
    }
}
