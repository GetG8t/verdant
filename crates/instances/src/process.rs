use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::broadcast;

use verdant_core::{Error, Result};

pub const LOG_CAPACITY: usize = 5000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LogLine {
    pub instance_id: String,
    pub seq: u64,
    /// stdout | stderr | system
    pub stream: String,
    /// INFO | WARN | ERROR | DEBUG | TRACE | FATAL
    pub level: String,
    pub logger: String,
    pub message: String,
}

impl LogLine {
    pub fn text(&self) -> String {
        if self.logger.is_empty() {
            self.message.clone()
        } else {
            format!("[{}] [{}] {}", self.level, self.logger, self.message)
        }
    }
}

/// Parses common Minecraft/Log4j line shapes:
/// `[12:34:56] [Render thread/INFO] [minecraft/Minecraft]: message`
/// and falls back to keyword detection for plain stdout lines.
pub fn parse_log_line(raw: &str) -> (String, String, String) {
    let mut rest = raw.trim_end_matches(['\r', '\n']);
    // Strip timestamp prefix `[HH:MM:SS...]`.
    if rest.starts_with('[') {
        if let Some(end) = rest.find(']') {
            let inside = &rest[1..end];
            let looks_like_time = inside.contains(':') && inside.len() <= 24;
            if looks_like_time {
                rest = rest[end + 1..].trim_start();
            }
        }
    }
    // Thread/level group.
    let mut level = String::new();
    let mut logger = String::new();
    if rest.starts_with('[') {
        if let Some(end) = rest.find(']') {
            let group = &rest[1..end];
            if let Some((_, lvl)) = group.rsplit_once('/') {
                level = lvl.trim().to_ascii_uppercase();
            }
            rest = rest[end + 1..].trim_start();
            // `[main/WARN]: message` has no logger group; drop the separator.
            if let Some(stripped) = rest.strip_prefix(':') {
                rest = stripped.trim_start();
            }
        }
    }
    // Optional logger group.
    if rest.starts_with('[') {
        if let Some(end) = rest.find(']') {
            let group = &rest[1..end];
            // Only treat as logger when followed by ':' or ']' conventions.
            let after = rest[end + 1..].trim_start();
            if after.starts_with(':') {
                logger = group.to_string();
                rest = after.trim_start_matches(':').trim_start();
            }
        }
    }
    if level.is_empty() {
        let upper = raw.to_ascii_uppercase();
        level = if upper.contains("ERROR") || upper.contains("EXCEPTION") || upper.contains("FATAL")
        {
            "ERROR".into()
        } else if upper.contains("WARN") {
            "WARN".into()
        } else if upper.contains("DEBUG") {
            "DEBUG".into()
        } else {
            "INFO".into()
        };
    }
    (level, logger, rest.to_string())
}

#[derive(Debug)]
struct InstanceLogs {
    buffer: VecDeque<LogLine>,
    next_seq: u64,
    running: bool,
}

/// Bounded per-instance ring buffers plus a broadcast channel for live UIs.
/// Only the last `LOG_CAPACITY` lines stay in memory; the complete log is
/// written to disk by the process runner.
pub struct LogHub {
    instances: Mutex<HashMap<String, InstanceLogs>>,
    sender: broadcast::Sender<LogLine>,
}

impl Default for LogHub {
    fn default() -> Self {
        Self::new()
    }
}

impl LogHub {
    pub fn new() -> Self {
        let (sender, _) = broadcast::channel(1024);
        Self {
            instances: Mutex::new(HashMap::new()),
            sender,
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<LogLine> {
        self.sender.subscribe()
    }

    pub fn clear(&self, instance_id: &str) {
        let mut map = self.instances.lock().expect("logs lock");
        let entry = map
            .entry(instance_id.to_string())
            .or_insert_with(|| InstanceLogs {
                buffer: VecDeque::new(),
                next_seq: 0,
                running: false,
            });
        entry.buffer.clear();
        entry.next_seq = 0;
    }

    pub fn push(&self, instance_id: &str, stream: &str, raw: &str) -> LogLine {
        let (level, logger, message) = parse_log_line(raw);
        let line = {
            let mut map = self.instances.lock().expect("logs lock");
            let entry = map
                .entry(instance_id.to_string())
                .or_insert_with(|| InstanceLogs {
                    buffer: VecDeque::new(),
                    next_seq: 0,
                    running: false,
                });
            let line = LogLine {
                instance_id: instance_id.to_string(),
                seq: entry.next_seq,
                stream: stream.to_string(),
                level,
                logger,
                message,
            };
            entry.next_seq += 1;
            entry.buffer.push_back(line.clone());
            while entry.buffer.len() > LOG_CAPACITY {
                entry.buffer.pop_front();
            }
            line
        };
        let _ = self.sender.send(line.clone());
        line
    }

    pub fn system(&self, instance_id: &str, message: &str) -> LogLine {
        self.push(instance_id, "system", &format!("[Verdant/INFO] {message}"))
    }

    pub fn set_running(&self, instance_id: &str, running: bool) {
        let mut map = self.instances.lock().expect("logs lock");
        map.entry(instance_id.to_string())
            .or_insert_with(|| InstanceLogs {
                buffer: VecDeque::new(),
                next_seq: 0,
                running,
            })
            .running = running;
    }

    pub fn is_running(&self, instance_id: &str) -> bool {
        self.instances
            .lock()
            .expect("logs lock")
            .get(instance_id)
            .map(|entry| entry.running)
            .unwrap_or(false)
    }

    /// Returns lines with `seq > after_seq` (bounded by the ring buffer) along
    /// with the next cursor and whether the instance is currently running.
    pub fn lines_after(&self, instance_id: &str, after_seq: u64) -> (Vec<LogLine>, u64, bool) {
        let map = self.instances.lock().expect("logs lock");
        match map.get(instance_id) {
            Some(entry) => (
                entry
                    .buffer
                    .iter()
                    .filter(|line| line.seq > after_seq)
                    .cloned()
                    .collect(),
                entry.next_seq,
                entry.running,
            ),
            None => (Vec::new(), after_seq.saturating_add(1), false),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameExit {
    pub code: Option<i32>,
    pub success: bool,
    pub elapsed_ms: i64,
}

pub struct RunningGame {
    pub pid: Option<u32>,
    pub started_ms: i64,
    pub completion: tokio::task::JoinHandle<Result<GameExit>>,
}

/// Spawns the game process, streams stdout/stderr into the bounded ring buffer
/// and a log file, and resolves when the process exits.
pub fn spawn_game(
    instance_id: &str,
    program: &Path,
    args: &[String],
    cwd: &Path,
    log_file: &Path,
    hub: Arc<LogHub>,
) -> Result<RunningGame> {
    std::fs::create_dir_all(cwd)?;
    if let Some(parent) = log_file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let started_ms = verdant_core::model::now_millis();
    let started = Instant::now();
    let mut command = Command::new(program);
    command
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(false);
    #[cfg(windows)]
    {
        // CREATE_NO_WINDOW: don't flash a console for the Java process.
        command.creation_flags(0x0800_0000);
    }
    let mut child: Child = command
        .spawn()
        .map_err(|e| Error::Process(format!("failed to start {}: {e}", program.display())))?;
    let pid = child.id();
    let instance_id = instance_id.to_string();
    hub.set_running(&instance_id, true);
    hub.clear(&instance_id);
    hub.system(
        &instance_id,
        &format!(
            "Launching {} (PID {})",
            program
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("java"),
            pid.map(|p| p.to_string()).unwrap_or_else(|| "?".into())
        ),
    );

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let file = std::fs::File::create(log_file)?;

    let completion = tokio::spawn(async move {
        let file = Arc::new(tokio::sync::Mutex::new(tokio::fs::File::from_std(file)));
        let read_stdout = stdout.map(|out| {
            let hub = hub.clone();
            let instance_id = instance_id.clone();
            let file = file.clone();
            tokio::spawn(async move {
                read_stream(out, "stdout", &instance_id, &hub, file).await;
            })
        });
        let read_stderr = stderr.map(|err| {
            let hub = hub.clone();
            let instance_id = instance_id.clone();
            let file = file.clone();
            tokio::spawn(async move {
                read_stream(err, "stderr", &instance_id, &hub, file).await;
            })
        });

        // Wait for the process to exit, then let the readers drain the pipes.
        // A game window that was closed (WM_CLOSE etc.) has already exited,
        // but a console-less child can briefly keep its inherited stdout/stderr
        // handles open, so cap the drain instead of letting the job hang.
        let status = child.wait().await;
        // Readers end at EOF when the pipes close. If a grandchild kept the
        // pipe open, they would otherwise never resolve and the job would
        // stay "running" forever; abort them after a 5 s flush window.
        let mut readers: Vec<tokio::task::JoinHandle<()>> =
            [read_stdout, read_stderr].into_iter().flatten().collect();
        let drain = tokio::time::timeout(Duration::from_secs(5), async {
            for handle in readers.iter_mut() {
                let _ = handle.await;
            }
        })
        .await;
        if drain.is_err() {
            for handle in &readers {
                handle.abort();
            }
        }
        let elapsed_ms = started.elapsed().as_millis() as i64;
        hub.set_running(&instance_id, false);
        match status {
            Ok(status) => {
                let code = status.code();
                let success = status.success();
                hub.system(
                    &instance_id,
                    &format!(
                        "Game process exited with {} after {:.1}s",
                        code.map(|c| c.to_string())
                            .unwrap_or_else(|| "signal".into()),
                        elapsed_ms as f64 / 1000.0
                    ),
                );
                Ok(GameExit {
                    code,
                    success,
                    elapsed_ms,
                })
            }
            Err(err) => {
                hub.system(
                    &instance_id,
                    &format!("Failed to wait for game process: {err}"),
                );
                Err(Error::Process(err.to_string()))
            }
        }
    });

    Ok(RunningGame {
        pid,
        started_ms,
        completion,
    })
}

async fn read_stream<R: tokio::io::AsyncRead + Unpin>(
    reader: R,
    stream: &'static str,
    instance_id: &str,
    hub: &LogHub,
    file: Arc<tokio::sync::Mutex<tokio::fs::File>>,
) {
    let mut lines = BufReader::new(reader).lines();
    loop {
        match lines.next_line().await {
            Ok(Some(raw)) => {
                hub.push(instance_id, stream, &raw);
                let mut file = file.lock().await;
                let _ = file.write_all(raw.as_bytes()).await;
                let _ = file.write_all(b"\n").await;
            }
            Ok(None) => break,
            Err(_) => break,
        }
    }
    let mut file = file.lock().await;
    let _ = file.flush().await;
}

/// Lists crash report file names, newest first. Only regular files inside
/// `<game_dir>/crash-reports` with `.txt`/`.log` extensions are returned.
pub fn list_crash_reports(game_dir: &Path) -> Vec<String> {
    let dir = game_dir.join("crash-reports");
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut reports: Vec<(std::time::SystemTime, String)> = entries
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            let lower = name.to_ascii_lowercase();
            if lower.ends_with(".txt") || lower.ends_with(".log") {
                let modified = e
                    .metadata()
                    .and_then(|m| m.modified())
                    .unwrap_or(std::time::UNIX_EPOCH);
                Some((modified, name))
            } else {
                None
            }
        })
        .collect();
    reports.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    reports.into_iter().map(|(_, name)| name).collect()
}

pub fn read_crash_report(game_dir: &Path, name: &str) -> Result<String> {
    let normalized = verdant_core::path_guard::normalize_relative(name)?;
    if normalized.contains('/') {
        return Err(Error::UnsafePath(
            "crash report name must not contain a path".into(),
        ));
    }
    let lower = normalized.to_ascii_lowercase();
    if !lower.ends_with(".txt") && !lower.ends_with(".log") {
        return Err(Error::invalid(
            "only .txt or .log crash reports can be read",
        ));
    }
    let path = verdant_core::path_guard::safe_join(&game_dir.join("crash-reports"), &normalized)?;
    let meta = std::fs::metadata(&path)?;
    if meta.len() > 4 * 1024 * 1024 {
        return Err(Error::invalid("crash report is too large to display"));
    }
    // Verify canonical containment after resolving symlinks.
    let canonical_root = game_dir.join("crash-reports").canonicalize()?;
    let canonical = path.canonicalize()?;
    if !canonical.starts_with(&canonical_root) {
        return Err(Error::UnsafePath(
            "crash report escapes its directory".into(),
        ));
    }
    Ok(std::fs::read_to_string(&path).unwrap_or_else(|_| {
        String::from_utf8_lossy(&std::fs::read(&path).unwrap_or_default()).to_string()
    }))
}

/// Removes session secrets from log/crash text before copying or sharing.
/// Handles `--accessToken <token>`, `--session <token>`, JSON `accessToken`
/// fields, and `Authorization: Bearer ...` headers.
pub fn redact_secrets(text: &str) -> String {
    let mut out = Vec::new();
    for line in text.lines() {
        let mut current = line.to_string();
        for flag in ["--accessToken ", "--session ", "--password "] {
            current = redact_after_flag(&current, flag);
        }
        current = redact_json_field(&current, "accessToken");
        current = redact_json_field(&current, "refresh_token");
        current = redact_bearer(&current);
        out.push(current);
    }
    let mut result = out.join("\n");
    if text.ends_with('\n') {
        result.push('\n');
    }
    result
}

fn redact_after_flag(line: &str, flag: &str) -> String {
    let mut result = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(pos) = rest.find(flag) {
        result.push_str(&rest[..pos + flag.len()]);
        let after = &rest[pos + flag.len()..];
        let token_len = after.find(char::is_whitespace).unwrap_or(after.len());
        if token_len > 0 {
            result.push_str("<redacted>");
            rest = &after[token_len..];
        } else {
            rest = after;
        }
    }
    result.push_str(rest);
    result
}

fn redact_json_field(line: &str, field: &str) -> String {
    let needle = format!("\"{field}\"");
    let mut result = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(pos) = rest.find(&needle) {
        let after_key = &rest[pos + needle.len()..];
        result.push_str(&rest[..pos + needle.len()]);
        if let Some(colon) = after_key.find(':') {
            let after_colon = &after_key[colon + 1..];
            let ws_len = after_colon.len() - after_colon.trim_start().len();
            let value = after_colon.trim_start();
            if let Some(quoted) = value.strip_prefix('"') {
                result.push_str(&after_key[..colon + 1 + ws_len]);
                result.push('"');
                result.push_str("<redacted>");
                if let Some(end_quote) = quoted.find('"') {
                    rest = &quoted[end_quote + 1..];
                    result.push('"');
                    continue;
                }
            }
        }
        rest = after_key;
    }
    result.push_str(rest);
    result
}

fn redact_bearer(line: &str) -> String {
    let lower = line.to_ascii_lowercase();
    let Some(pos) = lower.find("bearer ") else {
        return line.to_string();
    };
    let after = &line[pos + 7..];
    let token_len = after.find(char::is_whitespace).unwrap_or(after.len());
    if token_len < 8 {
        return line.to_string();
    }
    format!("{}<redacted>{}", &line[..pos + 7], &after[token_len..])
}

/// Builds a shareable plain-text bundle for a crash report plus nearby log
/// lines, always passed through `redact_secrets`.
pub fn crash_share_text(game_dir: &Path, name: &str) -> Result<String> {
    let report = read_crash_report(game_dir, name)?;
    let log_tail = std::fs::read_to_string(game_dir.join("logs").join("latest.log"))
        .ok()
        .map(|text| {
            let lines: Vec<&str> = text.lines().collect();
            let start = lines.len().saturating_sub(120);
            lines[start..].join("\n")
        })
        .unwrap_or_default();
    let mut bundle = format!("# Verdant crash bundle\n\n## Crash report: {name}\n\n{report}\n");
    if !log_tail.is_empty() {
        bundle.push_str("\n## Latest game log (tail, 120 lines)\n\n");
        bundle.push_str(&log_tail);
        bundle.push('\n');
    }
    Ok(redact_secrets(&bundle))
}

pub fn default_log_file(game_dir: &Path) -> PathBuf {
    game_dir.join("logs").join("verdant-launch.log")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_log4j_shapes() {
        let (level, logger, message) = parse_log_line(
            "[12:34:56] [Render thread/INFO] [minecraft/Minecraft]: Setting user: Steve",
        );
        assert_eq!(level, "INFO");
        assert_eq!(logger, "minecraft/Minecraft");
        assert_eq!(message, "Setting user: Steve");

        let (level, logger, message) = parse_log_line("[12:34:56] [main/WARN]: Something odd");
        assert_eq!(level, "WARN");
        assert!(logger.is_empty());
        assert_eq!(message, "Something odd");

        let (level, _, _) = parse_log_line("java.lang.NullPointerException: boom");
        assert_eq!(level, "ERROR");
        let (level, _, _) = parse_log_line("plain line");
        assert_eq!(level, "INFO");
    }

    #[test]
    fn ring_buffer_caps_memory_and_tracks_cursor() {
        let hub = LogHub::new();
        for i in 0..(LOG_CAPACITY + 50) {
            hub.push("inst", "stdout", &format!("[main/INFO]: line {i}"));
        }
        let (lines, next, running) = hub.lines_after("inst", 0);
        assert_eq!(lines.len(), LOG_CAPACITY);
        assert_eq!(lines.first().unwrap().seq, 50);
        assert_eq!(next, (LOG_CAPACITY + 50) as u64);
        assert!(!running);
        let (tail, _, _) = hub.lines_after("inst", next - 5);
        assert_eq!(tail.len(), 4);
        assert_eq!(tail.last().unwrap().seq, next - 1);
    }

    #[test]
    fn broadcast_delivers_new_lines() {
        let hub = LogHub::new();
        let mut rx = hub.subscribe();
        let pushed = hub.system("inst", "hello");
        let received = rx.try_recv().unwrap();
        assert_eq!(pushed, received);
        assert_eq!(received.message, "hello");
    }

    #[test]
    fn redaction_removes_tokens_but_keeps_context() {
        let text = "args: --username Steve --accessToken secret-token-123 --version 1.21.1\nAuthorization: Bearer abcdefghijklmnop\n{\"accessToken\":\"json-secret\",\"name\":\"Steve\"}\n";
        let redacted = redact_secrets(text);
        assert!(!redacted.contains("secret-token-123"));
        assert!(!redacted.contains("abcdefghijklmnop"));
        assert!(!redacted.contains("json-secret"));
        assert!(redacted.contains("--username Steve"));
        assert!(redacted.contains("--version 1.21.1"));
        assert!(redacted.contains("\"name\":\"Steve\""));
        assert!(redacted.contains("<redacted>"));
    }

    #[test]
    fn crash_reports_are_listed_and_path_confined() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path().join(".minecraft");
        let crash = game.join("crash-reports");
        std::fs::create_dir_all(&crash).unwrap();
        std::fs::write(crash.join("crash-2026-01-01_00.00.00-client.txt"), "boom").unwrap();
        std::fs::write(crash.join("notes.md"), "ignored").unwrap();
        let reports = list_crash_reports(&game);
        assert_eq!(reports, vec!["crash-2026-01-01_00.00.00-client.txt"]);
        assert_eq!(
            read_crash_report(&game, "crash-2026-01-01_00.00.00-client.txt").unwrap(),
            "boom"
        );
        assert!(read_crash_report(&game, "../logs/latest.log").is_err());
        assert!(read_crash_report(&game, "notes.md").is_err());
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn spawns_process_streams_logs_and_reports_exit() {
        let dir = tempfile::tempdir().unwrap();
        let hub = Arc::new(LogHub::new());
        let log_file = dir.path().join("launch.log");
        let running = spawn_game(
            "inst",
            Path::new("cmd.exe"),
            &[
                "/C".into(),
                "echo [12:00:00] [main/INFO]: hello from test & exit /b 3".into(),
            ],
            dir.path(),
            &log_file,
            hub.clone(),
        )
        .unwrap();
        let exit = running.completion.await.unwrap().unwrap();
        assert_eq!(exit.code, Some(3));
        assert!(!exit.success);
        let (lines, _, is_running) = hub.lines_after("inst", 0);
        assert!(!is_running);
        assert!(lines.iter().any(|l| l.message.contains("hello from test")));
        assert!(lines.iter().any(|l| l.message.contains("exited with 3")));
        let file_text = std::fs::read_to_string(&log_file).unwrap();
        assert!(file_text.contains("hello from test"));
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn exit_is_reported_even_when_a_grandchild_holds_the_pipes_open() {
        // The shell exits immediately, but the background `ping` it started
        // inherits stdout/stderr and keeps the pipes open for ~60 s. The job
        // must still finish (after the bounded drain window) instead of
        // staying "running" until the grandchild dies.
        let dir = tempfile::tempdir().unwrap();
        let hub = Arc::new(LogHub::new());
        let log_file = dir.path().join("launch.log");
        let started = std::time::Instant::now();
        let running = spawn_game(
            "inst",
            Path::new("cmd.exe"),
            &[
                "/C".into(),
                "start /B cmd /C ping -n 60 127.0.0.1 >NUL 2>&1 & echo [12:00:00] [main/INFO]: parent done & exit /b 4".into(),
            ],
            dir.path(),
            &log_file,
            hub.clone(),
        )
        .unwrap();
        let exit = tokio::time::timeout(std::time::Duration::from_secs(60), running.completion)
            .await
            .expect("completion must not hang on inherited pipes")
            .unwrap()
            .unwrap();
        assert_eq!(exit.code, Some(4));
        assert!(
            started.elapsed() < std::time::Duration::from_secs(60),
            "took {:?}",
            started.elapsed()
        );
        let (_, _, is_running) = hub.lines_after("inst", 0);
        assert!(!is_running);
    }
}
