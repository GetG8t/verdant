//! Discord Rich Presence worker. Connects to the local Discord IPC socket and
//! shows the instance that is currently running. Disabled by default until a
//! Discord application id is configured in Settings.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use discord_rich_presence::activity::{Activity, Assets, Timestamps};
use discord_rich_presence::{DiscordIpc, DiscordIpcClient};

pub const DEFAULT_APPLICATION_ID: &str = "1587560655253274698";

#[derive(Clone, Debug)]
pub struct PlayingInfo {
    pub instance_name: String,
    pub mc_version: String,
    pub loader: String,
    pub started_at: i64,
}

#[derive(Clone, Default)]
struct Desired {
    enabled: bool,
    client_id: String,
    playing: Option<PlayingInfo>,
}

pub struct DiscordRpc {
    desired: Arc<Mutex<Desired>>,
}

impl DiscordRpc {
    pub fn new(enabled: bool, client_id: Option<String>) -> Self {
        let desired = Arc::new(Mutex::new(Desired {
            enabled,
            client_id: client_id.unwrap_or_default().trim().to_string(),
            playing: None,
        }));
        let worker = desired.clone();
        let _ = std::thread::Builder::new()
            .name("verdant-discord".into())
            .spawn(move || run(worker));
        Self { desired }
    }

    pub fn configure(&self, enabled: bool, client_id: Option<String>) {
        if let Ok(mut desired) = self.desired.lock() {
            desired.enabled = enabled;
            desired.client_id = client_id.unwrap_or_default().trim().to_string();
        }
    }

    pub fn set_playing(&self, playing: Option<PlayingInfo>) {
        if let Ok(mut desired) = self.desired.lock() {
            desired.playing = playing;
        }
    }
}

fn is_valid_client_id(id: &str) -> bool {
    (15..=25).contains(&id.len()) && id.chars().all(|c| c.is_ascii_digit())
}

fn run(desired: Arc<Mutex<Desired>>) {
    let mut client: Option<DiscordIpcClient> = None;
    let mut connected_id = String::new();
    let mut last_key = String::new();
    loop {
        std::thread::sleep(Duration::from_secs(1));
        let current = match desired.lock() {
            Ok(desired) => desired.clone(),
            Err(_) => continue,
        };
        if !current.enabled || !is_valid_client_id(&current.client_id) {
            if let Some(mut client) = client.take() {
                let _ = client.clear_activity();
                let _ = client.close();
            }
            connected_id.clear();
            last_key.clear();
            continue;
        }
        if client.is_none() || connected_id != current.client_id {
            if let Some(mut client) = client.take() {
                let _ = client.close();
            }
            connected_id.clear();
            last_key.clear();
            match DiscordIpcClient::new(&current.client_id) {
                Ok(mut next) => {
                    if next.connect().is_ok() {
                        client = Some(next);
                        connected_id = current.client_id.clone();
                    }
                }
                Err(_) => continue,
            }
        }
        let key = match &current.playing {
            Some(info) => format!(
                "playing|{}|{}|{}",
                info.instance_name, info.mc_version, info.loader
            ),
            None => "idle".into(),
        };
        if key == last_key {
            continue;
        }
        let Some(ipc) = client.as_mut() else {
            continue;
        };
        let result = if let Some(info) = &current.playing {
            let details = format!("Playing {}", info.instance_name);
            let state = format!("Minecraft {} · {}", info.mc_version, info.loader);
            let activity = Activity::new()
                .details(&details)
                .state(&state)
                .timestamps(Timestamps::new().start(info.started_at))
                .assets(
                    Assets::new()
                        .large_image(
                            "https://raw.githubusercontent.com/GetG8t/verdant/main/docs/assets/icon.png",
                        )
                        .large_text("Verdant Launcher"),
                );
            ipc.set_activity(activity)
        } else {
            ipc.clear_activity()
        };
        match result {
            Ok(()) => last_key = key,
            Err(_) => {
                if let Some(mut client) = client.take() {
                    let _ = client.close();
                }
                connected_id.clear();
                last_key.clear();
            }
        }
    }
}
