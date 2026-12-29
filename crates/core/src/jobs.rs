use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex, RwLock};

use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JobState {
    Pending,
    Running,
    Completed,
    Failed,
    Cancelled,
}

impl JobState {
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Cancelled)
    }
}

pub type ProgressReporter = Arc<dyn Fn(u64, Option<u64>, Option<String>) + Send + Sync>;

tokio::task_local! {
    static PROGRESS_REPORTER: ProgressReporter;
}

/// Runs `fut` with a job-scoped progress reporter available through
/// [`report_progress`]. Nested work in the same task can publish stage and
/// item progress without threading a reporter through every service call.
pub async fn with_progress_reporter<F: Future>(reporter: ProgressReporter, fut: F) -> F::Output {
    PROGRESS_REPORTER.scope(reporter, fut).await
}

pub fn report_progress(current: u64, total: Option<u64>, message: Option<String>) {
    let _ = PROGRESS_REPORTER.try_with(|reporter| reporter(current, total, message));
}

/// Reports an indeterminate stage with a human-readable message.
pub fn report_stage(message: impl Into<String>) {
    report_progress(0, None, Some(message.into()));
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobSnapshot {
    pub id: String,
    pub kind: String,
    pub label: String,
    pub state: JobState,
    /// 0.0..=1.0, or negative when indeterminate.
    pub progress: f64,
    pub message: Option<String>,
    pub current: u64,
    pub total: Option<u64>,
    pub created_at: i64,
}

/// In-memory registry powering cancel buttons and progress toasts. Durable job
/// history lives in SQLite; this registry only tracks live work for the UI.
#[derive(Default)]
pub struct JobRegistry {
    jobs: RwLock<HashMap<String, JobSnapshot>>,
    cancels: Mutex<HashMap<String, CancellationToken>>,
}

impl JobRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn create(&self, kind: &str, label: &str) -> (String, CancellationToken) {
        let id = uuid::Uuid::new_v4().to_string();
        let cancel = CancellationToken::new();
        let snapshot = JobSnapshot {
            id: id.clone(),
            kind: kind.to_string(),
            label: label.to_string(),
            state: JobState::Pending,
            progress: 0.0,
            message: None,
            current: 0,
            total: None,
            created_at: crate::model::now_millis(),
        };
        self.jobs
            .write()
            .expect("jobs lock")
            .insert(id.clone(), snapshot);
        self.cancels
            .lock()
            .expect("cancels lock")
            .insert(id.clone(), cancel.clone());
        (id, cancel)
    }

    pub fn start(&self, id: &str) {
        self.mutate(id, |job| {
            job.state = JobState::Running;
            job.message = None;
        });
    }

    /// Progress updates are intentionally cheap; callers coalesce them (the
    /// download manager emits at most ~10 per second per job).
    pub fn progress(&self, id: &str, current: u64, total: Option<u64>, message: Option<String>) {
        self.mutate(id, |job| {
            job.state = JobState::Running;
            job.current = current;
            job.total = total;
            job.progress = match total {
                Some(0) => 0.0,
                Some(t) => (current as f64 / t as f64).clamp(0.0, 1.0),
                None => -1.0,
            };
            if message.is_some() {
                job.message = message;
            }
        });
    }

    pub fn finish(&self, id: &str, state: JobState, message: Option<String>) {
        self.mutate(id, |job| {
            job.state = state;
            if state == JobState::Completed {
                job.progress = 1.0;
            }
            job.message = message;
        });
        self.cancels.lock().expect("cancels lock").remove(id);
    }

    pub fn cancel(&self, id: &str) -> bool {
        let token = self.cancels.lock().expect("cancels lock").get(id).cloned();
        if let Some(token) = token {
            token.cancel();
            self.mutate(id, |job| {
                if !job.state.is_terminal() {
                    job.message = Some("Cancelling...".into());
                }
            });
            true
        } else {
            false
        }
    }

    pub fn is_cancelled(&self, id: &str) -> bool {
        self.cancels
            .lock()
            .expect("cancels lock")
            .get(id)
            .map(|token| token.is_cancelled())
            .unwrap_or(false)
    }

    pub fn get(&self, id: &str) -> Option<JobSnapshot> {
        self.jobs.read().expect("jobs lock").get(id).cloned()
    }

    pub fn list(&self) -> Vec<JobSnapshot> {
        let mut jobs: Vec<_> = self
            .jobs
            .read()
            .expect("jobs lock")
            .values()
            .cloned()
            .collect();
        jobs.sort_by_key(|job| std::cmp::Reverse(job.created_at));
        jobs
    }

    pub fn clear_finished(&self) -> Vec<String> {
        let mut removed = Vec::new();
        self.jobs.write().expect("jobs lock").retain(|id, job| {
            if job.state.is_terminal() {
                removed.push(id.clone());
                false
            } else {
                true
            }
        });
        let mut cancels = self.cancels.lock().expect("cancels lock");
        for id in &removed {
            cancels.remove(id);
        }
        removed
    }

    fn mutate(&self, id: &str, f: impl FnOnce(&mut JobSnapshot)) {
        if let Some(job) = self.jobs.write().expect("jobs lock").get_mut(id) {
            f(job);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clearing_finished_preserves_active_jobs_and_cancellation() {
        let registry = JobRegistry::new();
        let (running, token) = registry.create("install", "Running");
        registry.start(&running);
        let (pending, _) = registry.create("install", "Pending");
        for state in [JobState::Completed, JobState::Failed, JobState::Cancelled] {
            let (finished, _) = registry.create("install", "Finished");
            registry.finish(&finished, state, None);
            assert_eq!(registry.clear_finished(), vec![finished]);
        }
        assert_eq!(registry.list().len(), 2);
        assert_eq!(registry.get(&pending).unwrap().state, JobState::Pending);
        assert!(registry.cancel(&running));
        assert!(token.is_cancelled());
    }

    #[test]
    fn cancellation_token_is_observable() {
        let registry = JobRegistry::new();
        let (id, token) = registry.create("install", "Installing pack");
        registry.start(&id);
        assert!(!token.is_cancelled());
        assert!(registry.cancel(&id));
        assert!(token.is_cancelled());
        registry.finish(&id, JobState::Cancelled, Some("Cancelled by user".into()));
        let snapshot = registry.get(&id).unwrap();
        assert_eq!(snapshot.state, JobState::Cancelled);
        assert!(!registry.cancel(&id));
    }

    #[test]
    fn progress_is_clamped() {
        let registry = JobRegistry::new();
        let (id, _token) = registry.create("download", "Downloading");
        registry.progress(&id, 150, Some(100), None);
        assert_eq!(registry.get(&id).unwrap().progress, 1.0);
        registry.progress(&id, 10, None, Some("waiting".into()));
        assert_eq!(registry.get(&id).unwrap().progress, -1.0);
    }
}
