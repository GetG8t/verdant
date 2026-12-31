//! In-app bug reports.
//!
//! The launcher posts a report to a configurable endpoint. By default it uses
//! FormSubmit's AJAX relay (`https://formsubmit.co/ajax/<recipient>`), so only
//! a recipient address is required — no SMTP password lives in the app.
//! Set `VERDANT_BUG_REPORT_ENDPOINT` to use your own relay instead, or
//! `VERDANT_BUG_REPORT_EMAIL` to override the built-in recipient.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};
use serde_json::json;

use verdant_core::{Error, Result};

use super::LauncherService;
use crate::process::redact_secrets;

/// Support inbox for in-app bug reports. Overridden by `VERDANT_BUG_REPORT_EMAIL`.
pub const BUG_REPORT_EMAIL: &str = "verdantlauncher@outlook.com";

const MAX_LOG_BYTES: u64 = 96 * 1024;
const MAX_DESCRIPTION_CHARS: usize = 4000;

#[derive(Debug, Clone, Deserialize, Default)]
pub struct BugReportInput {
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub attach_log: bool,
    #[serde(default)]
    pub include_system: bool,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub app_version: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BugReportResult {
    pub delivered: bool,
    pub channel: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub log_file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub log_bytes: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mailto_url: Option<String>,
}

fn percent_encode(input: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(input.len() * 2);
    for byte in input.as_bytes() {
        match *byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char);
            }
            other => {
                out.push('%');
                out.push(HEX[(other >> 4) as usize] as char);
                out.push(HEX[(other & 0x0f) as usize] as char);
            }
        }
    }
    out
}

fn collect_files(root: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth == 0 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(ty) = entry.file_type() else { continue };
        if ty.is_file() {
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if name.ends_with(".log") || name.ends_with(".txt") || name.ends_with(".log.gz") {
                out.push(path);
            }
        } else if ty.is_dir() {
            collect_files(&path, depth - 1, out);
        }
    }
}

fn tail_text(path: &Path, limit: u64) -> Option<String> {
    let file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let mut file = file;
    if len > limit {
        use std::io::Seek;
        file.seek(std::io::SeekFrom::Start(len - limit)).ok()?;
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn latest_log(paths: &verdant_core::config::Paths, instance_ids: &[String]) -> Option<(String, String)> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    collect_files(&paths.logs_dir, 2, &mut candidates);
    for id in instance_ids {
        let game_dir = paths.game_dir(id);
        collect_files(&game_dir.join("logs"), 2, &mut candidates);
        collect_files(&game_dir.join("crash-reports"), 1, &mut candidates);
    }
    candidates.sort_by_key(|path| {
        std::fs::metadata(path)
            .ok()
            .and_then(|meta| meta.modified().ok())
            .unwrap_or(SystemTime::UNIX_EPOCH)
    });
    let path = candidates.pop()?;
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("latest.log")
        .to_string();
    let parent = path
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .unwrap_or("");
    let label = if parent.is_empty() { file_name } else { format!("{parent}/{file_name}") };
    let text = tail_text(&path, MAX_LOG_BYTES)?;
    Some((label, redact_secrets(&text)))
}

impl LauncherService {
    async fn read_latest_log(&self) -> Option<(String, String)> {
        let paths = self.paths.clone();
        let ids: Vec<String> = self
            .store
            .list_instances()
            .await
            .ok()?
            .into_iter()
            .map(|instance| instance.id)
            .collect();
        tokio::task::spawn_blocking(move || latest_log(&paths, &ids))
            .await
            .ok()
            .flatten()
    }

    /// Returns the most recent log's file name and byte length without sending
    /// it anywhere. Used by Settings to show what "Attach latest log" includes.
    pub async fn latest_log_info(&self) -> Option<(String, usize)> {
        self.read_latest_log()
            .await
            .map(|(name, text)| (name, text.len()))
    }

    pub async fn report_bug(&self, input: &BugReportInput) -> Result<BugReportResult> {
        let description = input.description.trim();
        if description.chars().count() < 10 {
            return Err(Error::invalid("please describe the bug in at least 10 characters"));
        }
        if description.chars().count() > MAX_DESCRIPTION_CHARS {
            return Err(Error::invalid(format!(
                "bug description is too long (max {MAX_DESCRIPTION_CHARS} characters)"
            )));
        }

        let recipient = std::env::var("VERDANT_BUG_REPORT_EMAIL")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| BUG_REPORT_EMAIL.to_string());
        let endpoint = std::env::var("VERDANT_BUG_REPORT_ENDPOINT")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());

        if endpoint.is_none() && recipient.is_empty() {
            return Err(Error::invalid(
                "bug report delivery is not configured; set VERDANT_BUG_REPORT_EMAIL or VERDANT_BUG_REPORT_ENDPOINT",
            ));
        }

        let mut log_info = None;
        let log_text = if input.attach_log {
            match self.read_latest_log().await {
                Some((name, text)) => {
                    log_info = Some((name, text.len()));
                    Some(text)
                }
                None => None,
            }
        } else {
            None
        };

        let version = input
            .app_version
            .clone()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string());
        let os = format!("{} {}", std::env::consts::OS, std::env::consts::ARCH);
        let language = input.language.clone().unwrap_or_else(|| "unknown".into());
        let subject = format!("Verdant Launcher {version} bug report");
        let system = if input.include_system {
            format!("app_version: {version}
os: {os}
language: {language}")
        } else {
            String::new()
        };
        let mut email_body = description.to_string();
        if !system.is_empty() {
            email_body.push_str("

--- System ---
");
            email_body.push_str(&system);
        }
        if let (Some((name, _)), Some(text)) = (log_info.as_ref(), log_text.as_deref()) {
            let tail: String = text.chars().rev().take(2000).collect::<String>().chars().rev().collect();
            email_body.push_str(&format!(
                "

--- Latest log ({name}) — last 2000 characters ---
{tail}"
            ));
        }
        email_body.push_str(if log_text.is_some() {
            "

The full latest log is included in the report."
        } else {
            "

No log was attached."
        });

        let log_file = log_info.as_ref().map(|(name, _)| name.clone());
        let log_bytes = log_info.as_ref().map(|(_, bytes)| *bytes);

        if let Some(endpoint_url) = endpoint {
            let payload = json!({
                "name": "Verdant Launcher Bug Report",
                "email": "",
                "_subject": subject,
                "_template": "table",
                "message": description,
                "details": email_body,
                "app_version": version,
                "os": os,
                "language": language,
                "log": log_text.clone().unwrap_or_default(),
                "log_file": log_file,
            });
            let response = self
                .http
                .raw()
                .post(&endpoint_url)
                .json(&payload)
                .timeout(Duration::from_secs(25))
                .send()
                .await
                .map_err(|err| Error::Http(format!("could not send bug report: {err}")))?;
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            if !status.is_success() {
                return Err(Error::Http(format!(
                    "bug report service returned {}: {}",
                    status.as_u16(),
                    body.chars().take(200).collect::<String>()
                )));
            }
            return Ok(BugReportResult {
                delivered: true,
                channel: "webhook".into(),
                message: "Bug report sent. Thank you for helping Verdant get better!".into(),
                log_file,
                log_bytes,
                mailto_url: None,
            });
        }

        let mailto = format!(
            "mailto:{}?subject={}&body={}",
            recipient,
            percent_encode(&subject),
            percent_encode(&email_body)
        );
        Ok(BugReportResult {
            delivered: true,
            channel: "mailto".into(),
            message: "Email app opened with the prepared bug report.".into(),
            log_file,
            log_bytes,
            mailto_url: Some(mailto),
        })
    }
}
