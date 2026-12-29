//! Long-lived JSON-lines bridge used by thin shells: one JSON object per line
//! on stdin, one JSON response per line on stdout. No initiate/event
//! bookkeeping is needed for the CLI; the Tauri shell uses its own commands.

use std::collections::HashMap;
use std::sync::Arc;

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio_util::sync::CancellationToken;

use verdant_core::model::ContentKind;
use verdant_core::Result;
use verdant_instances::LauncherService;

pub async fn serve(service: LauncherService) -> Result<()> {
    let service = Arc::new(service);
    let stdin = BufReader::new(tokio::io::stdin());
    let mut lines = stdin.lines();
    let mut stdout = tokio::io::stdout();
    let mut cancels: HashMap<String, CancellationToken> = HashMap::new();
    while let Some(line) = lines.next_line().await? {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let request: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(err) => {
                write_line(
                    &mut stdout,
                    json!({"ok": false, "error": format!("invalid JSON: {err}")}),
                )
                .await?;
                continue;
            }
        };
        let id = request.get("id").cloned().unwrap_or(Value::Null);
        let method = request
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let params = request.get("params").cloned().unwrap_or_else(|| json!({}));
        let response = match dispatch(&service, &method, &params, &mut cancels).await {
            Ok(result) => json!({"id": id, "ok": true, "result": result}),
            Err(err) => json!({"id": id, "ok": false, "error": err.to_string()}),
        };
        write_line(&mut stdout, response).await?;
    }
    Ok(())
}

async fn write_line(stdout: &mut tokio::io::Stdout, value: Value) -> Result<()> {
    stdout.write_all(value.to_string().as_bytes()).await?;
    stdout.write_all(b"\n").await?;
    stdout.flush().await?;
    Ok(())
}

fn arg_str<'a>(params: &'a Value, key: &str) -> Result<&'a str> {
    params
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| verdant_core::Error::invalid(format!("missing parameter '{key}'")))
}

async fn dispatch(
    service: &Arc<LauncherService>,
    method: &str,
    params: &Value,
    cancels: &mut HashMap<String, CancellationToken>,
) -> Result<Value> {
    match method {
        "info" => Ok(json!({
            "version": env!("CARGO_PKG_VERSION"),
            "home": service.paths.root,
            "providers": {
                "curseforge_configured": service.curseforge_configured(),
                "microsoft_client_configured": service.microsoft_configured(),
            }
        })),
        "instances.list" => Ok(serde_json::to_value(service.store.list_instances().await?)?),
        "instances.create" => {
            let loader = arg_str(params, "loader")?.parse()?;
            let rec = service
                .create_instance(
                    arg_str(params, "name")?,
                    arg_str(params, "mc_version")?,
                    loader,
                    params.get("loader_version").and_then(Value::as_str),
                    params
                        .get("max_memory_mb")
                        .and_then(Value::as_u64)
                        .map(|v| v as u32),
                )
                .await?;
            Ok(serde_json::to_value(rec)?)
        }
        "instances.delete" => {
            service.delete_instance(arg_str(params, "id")?).await?;
            Ok(json!({"deleted": true}))
        }
        "instances.clone" => Ok(serde_json::to_value(
            service.clone_instance(arg_str(params, "id")?).await?,
        )?),
        "instances.prepare" => {
            let prepared = service
                .prepare_instance(arg_str(params, "id")?, &CancellationToken::new())
                .await?;
            Ok(json!({
                "leaf_profile": prepared.leaf_id,
                "java_major": prepared.java_major,
                "classpath_count": prepared.classpath.len(),
            }))
        }
        "accounts.addOffline" => Ok(serde_json::to_value(
            service
                .add_offline_account(arg_str(params, "username")?)
                .await?,
        )?),
        "accounts.list" => Ok(serde_json::to_value(service.store.list_accounts().await?)?),
        "skins.list" => Ok(serde_json::to_value(service.list_skins().await?)?),
        "skins.import" => {
            let bytes = base64::Engine::decode(
                &base64::engine::general_purpose::STANDARD,
                arg_str(params, "png_base64")?,
            )
            .map_err(|e| verdant_core::Error::invalid(format!("invalid base64: {e}")))?;
            let rec = service
                .import_skin(
                    params.get("name").and_then(Value::as_str).unwrap_or("Skin"),
                    params
                        .get("variant")
                        .and_then(Value::as_str)
                        .unwrap_or("classic"),
                    &bytes,
                )
                .await?;
            Ok(serde_json::to_value(rec)?)
        }
        "content.installModrinth" => {
            let kind = ContentKind::from_loose(
                params.get("kind").and_then(Value::as_str).unwrap_or("mod"),
            );
            let outcome = service
                .install_modrinth_project(
                    arg_str(params, "instance_id")?,
                    arg_str(params, "project_id")?,
                    kind,
                    params.get("version_id").and_then(Value::as_str),
                    &CancellationToken::new(),
                )
                .await?;
            Ok(serde_json::to_value(outcome)?)
        }
        "content.installPack" => {
            let outcome = service
                .install_pack_zip(
                    arg_str(params, "instance_id")?,
                    std::path::Path::new(arg_str(params, "zip_path")?),
                    &CancellationToken::new(),
                )
                .await?;
            Ok(serde_json::to_value(outcome)?)
        }
        "content.list" => Ok(serde_json::to_value(
            service
                .store
                .list_content(arg_str(params, "instance_id")?)
                .await?,
        )?),
        "progress.start" => {
            // A shell-side cancellable long operation placeholder: creates a
            // token the caller can cancel through `progress.cancel`.
            let (_, token) = service.jobs.create("progress", "External job");
            cancels.insert(arg_str(params, "key")?.to_string(), token);
            Ok(json!({"ok": true}))
        }
        "progress.cancel" => {
            let cancelled = cancels
                .remove(arg_str(params, "key")?)
                .map(|token| {
                    token.cancel();
                    true
                })
                .unwrap_or(false);
            Ok(json!({"cancelled": cancelled}))
        }
        other => Err(verdant_core::Error::invalid(format!(
            "unknown RPC method: {other}"
        ))),
    }
}
