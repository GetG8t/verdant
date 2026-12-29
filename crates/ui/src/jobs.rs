//! Background job plumbing shared by Tauri commands.

use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::Serialize;
use tokio_util::sync::CancellationToken;

use verdant_core::jobs::{JobSnapshot, JobState};
use verdant_core::Error;
use verdant_instances::service::helpers::ManualDownload;
use verdant_instances::LauncherService;

use crate::{emit_to_window, AppState};

/// Results of finished jobs, retrievable by the UI via `get_job_result`.
/// Bounded by job count per app session (jobs are user-initiated and few).
static JOB_RESULTS: OnceLock<Mutex<HashMap<String, serde_json::Value>>> = OnceLock::new();

fn results() -> &'static Mutex<HashMap<String, serde_json::Value>> {
    JOB_RESULTS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn result_for(job_id: &str) -> Option<serde_json::Value> {
    results().lock().ok()?.get(job_id).cloned()
}

pub fn forget_results(ids: &[String]) {
    if let Ok(mut map) = results().lock() {
        for id in ids {
            map.remove(id);
        }
    }
}

fn manual_to_ui(manual: &ManualDownload) -> serde_json::Value {
    match manual {
        ManualDownload::AuthorDisallowed {
            project_id,
            file_id,
            filename,
            web_url,
            message,
        } => serde_json::json!({
            "name": filename,
            "url": web_url,
            "filename": filename,
            "reason": "author_disallowed",
            "project_id": project_id.to_string(),
            "file_id": file_id.to_string(),
            "message": message,
        }),
        ManualDownload::External {
            project_id,
            file_id,
            filename,
            url,
        } => serde_json::json!({
            "name": filename,
            "url": url,
            "filename": filename,
            "reason": "external",
            "project_id": project_id.to_string(),
            "file_id": file_id.to_string(),
        }),
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct JobOutcome {
    pub message: Option<String>,
    #[serde(default)]
    pub manual: Vec<ManualDownload>,
    #[serde(default)]
    pub warnings: Vec<String>,
    pub data: Option<serde_json::Value>,
}

impl JobOutcome {
    pub fn message(message: impl Into<String>) -> Self {
        Self {
            message: Some(message.into()),
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, Serialize)]
struct JobResultEvent {
    job_id: String,
    message: Option<String>,
    manual: Vec<serde_json::Value>,
    warnings: Vec<String>,
    data: Option<serde_json::Value>,
}

pub fn emit_job(app: &tauri::AppHandle, snapshot: &JobSnapshot) {
    emit_to_window(app, "job://progress", snapshot.clone());
}

/// Starts a cancellable background job and returns its initial snapshot.
/// Progress events are emitted as `job://progress`; the final payload is also
/// emitted as `job://result` so surfaces can show manual-download instructions.
pub fn spawn_job<F, Fut>(
    app: &tauri::AppHandle,
    state: &AppState,
    kind: &str,
    label: &str,
    f: F,
) -> JobSnapshot
where
    F: FnOnce(Arc<LauncherService>, CancellationToken) -> Fut + Send + 'static,
    Fut: Future<Output = Result<JobOutcome, Error>> + Send + 'static,
{
    let registry = state.service.jobs().clone();
    let (id, cancel) = registry.create(kind, label);
    registry.start(&id);
    let snapshot = registry
        .get(&id)
        .expect("job registry entry exists immediately after creation");
    emit_job(app, &snapshot);
    let app = app.clone();
    let service = state.service.clone();
    let progress_app = app.clone();
    let progress_registry = registry.clone();
    let progress_id = id.clone();
    let last_emit = Mutex::new(Instant::now() - Duration::from_millis(500));
    let reporter: verdant_core::jobs::ProgressReporter =
        Arc::new(move |current, total, message| {
            progress_registry.progress(&progress_id, current, total, message);
            let should_emit = last_emit
                .lock()
                .map(|mut last| {
                    if last.elapsed() >= Duration::from_millis(120) {
                        *last = Instant::now();
                        true
                    } else {
                        false
                    }
                })
                .unwrap_or(false);
            if should_emit {
                if let Some(snapshot) = progress_registry.get(&progress_id) {
                    emit_job(&progress_app, &snapshot);
                }
            }
        });
    tauri::async_runtime::spawn(async move {
        let outcome =
            verdant_core::jobs::with_progress_reporter(reporter, f(service, cancel)).await;
        let (status, outcome) = match outcome {
            Ok(outcome) => (JobState::Completed, outcome),
            Err(Error::Cancelled) => (JobState::Cancelled, JobOutcome::message("Cancelled")),
            Err(err) => (JobState::Failed, JobOutcome::message(err.to_string())),
        };
        let result = JobResultEvent {
            job_id: id.clone(),
            message: outcome.message,
            manual: outcome.manual.iter().map(manual_to_ui).collect(),
            warnings: outcome.warnings,
            data: outcome.data,
        };
        if let Ok(mut map) = results().lock() {
            map.insert(id.clone(), serde_json::json!(result));
        }
        registry.finish(&id, status, result.message.clone());
        if let Some(snapshot) = registry.get(&id) {
            emit_job(&app, &snapshot);
            emit_to_window(&app, "job://result", result);
        }
    });
    snapshot
}

/// Forward the in-memory log ring buffer to the WebView as `log://line`.
/// Keeping this in Rust means no polling and no extra copies in the UI store.
pub fn start_event_bridges(handle: tauri::AppHandle, service: Arc<LauncherService>) {
    let mut rx = service.logs().subscribe();
    tauri::async_runtime::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(line) => emit_to_window(&handle, "log://line", line),
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });
}
