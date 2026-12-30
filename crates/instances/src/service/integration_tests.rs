//! Tests for credentials layered from environment + Settings (keyring and the
//! settings table), runtime reconfiguration and the full device-code login
//! flow driven through `LauncherService` against a wiremock server.

use super::*;
use crate::service::helpers::{self, effective_curseforge_config, is_client_id_guid};
use verdant_core::config::Paths;
use verdant_providers::curseforge::CurseForgeConfig;
use wiremock::matchers::{body_json_string, body_string_contains, header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const TEST_CLIENT_ID: &str = "11111111-2222-3333-4444-555555555555";

fn temp_keyring_service() -> String {
    format!("dev.verdant.launcher.test-{}", uuid::Uuid::new_v4())
}

fn service_config(server: &MockServer, keyring_service: &str) -> ServiceConfig {
    ServiceConfig {
        curseforge: Some(CurseForgeConfig {
            api_key: String::new(),
            base_url: server.uri(),
        }),
        microsoft_auth_base: Some(format!("{}/ms", server.uri())),
        load_saved_credentials: true,
        keyring_service: Some(keyring_service.to_string()),
        ..ServiceConfig::default()
    }
}

#[test]
fn effective_curseforge_config_prefers_environment_and_keeps_base_url() {
    let env = CurseForgeConfig {
        api_key: "env-key".into(),
        base_url: "https://env.example/v1/".into(),
    };
    let cfg = effective_curseforge_config(Some(&env), Some("saved-key")).unwrap();
    assert_eq!(cfg.api_key, "env-key");
    assert_eq!(cfg.base_url, "https://env.example/v1/");
    let cfg = effective_curseforge_config(Some(&env), None).unwrap();
    assert_eq!(cfg.api_key, "env-key");

    // Only a saved key, no env key: the base URL from the env block still applies.
    let blank_env = CurseForgeConfig {
        api_key: "  ".into(),
        base_url: "https://mock.example/v1".into(),
    };
    let cfg = effective_curseforge_config(Some(&blank_env), Some(" saved-key ")).unwrap();
    assert_eq!(cfg.api_key, "saved-key");
    assert_eq!(cfg.base_url, "https://mock.example/v1");

    // Nothing configured at all.
    assert!(effective_curseforge_config(None, None).is_none());
    assert!(effective_curseforge_config(Some(&blank_env), Some("   ")).is_none());

    // Saved key without any env block uses the official API URL.
    let cfg = effective_curseforge_config(None, Some("saved-key")).unwrap();
    assert_eq!(
        cfg.base_url,
        verdant_providers::curseforge::DEFAULT_BASE_URL
    );
}

#[tokio::test]
async fn orphaned_play_session_is_closed_at_startup_and_never_counted_twice() {
    use rusqlite::params;
    use verdant_core::model::{now_millis, Loader};

    let dir = tempfile::tempdir().unwrap();
    let root = Paths::from_root(dir.path());
    let config = || ServiceConfig {
        keyring_service: Some(temp_keyring_service()),
        ..ServiceConfig::default()
    };

    // A previous launcher process started a game 5 s ago and was killed after
    // writing its last log line, leaving the session row open.
    let (instance_id, session_id, started_ms) = {
        let service = LauncherService::new(root.clone(), config()).unwrap();
        let inst = service
            .create_instance("Orphaned", "1.21.1", Loader::Vanilla, None, None)
            .await
            .unwrap();
        let started_ms = now_millis() - 5_000;
        let session_id = "orphan-session".to_string();
        let (iid, sid) = (inst.id.clone(), session_id.clone());
        service
            .db
            .call(move |conn| {
                conn.execute(
                    "INSERT INTO play_sessions(id, instance_id, started_at) VALUES (?1, ?2, ?3)",
                    params![sid, iid, started_ms],
                )?;
                Ok(())
            })
            .await
            .unwrap();
        let log = crate::process::default_log_file(&root.game_dir(&inst.id));
        std::fs::create_dir_all(log.parent().unwrap()).unwrap();
        std::fs::write(
            &log,
            "[12:00:00] [main/INFO]: last line before the launcher died\n",
        )
        .unwrap();
        (inst.id, session_id, started_ms)
    };

    // Restart: the orphan is closed using the log write time and its playtime
    // is credited once.
    let service = LauncherService::new(root.clone(), config()).unwrap();
    let inst = service.store.get_instance(&instance_id).await.unwrap();
    let credited = inst.total_play_ms;
    assert!(
        (4_500..=7_000).contains(&credited),
        "expected about 5 s of playtime, got {credited} ms"
    );
    assert!(inst.last_played_at.is_some());
    let sid = session_id.clone();
    let (ended_at, exit_code): (Option<i64>, Option<i64>) = service
        .db
        .call(move |conn| {
            Ok(conn.query_row(
                "SELECT ended_at, exit_code FROM play_sessions WHERE id=?1",
                [&sid],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?)
        })
        .await
        .unwrap();
    assert!(ended_at.is_some(), "orphaned session must get an end time");
    assert!(exit_code.is_none(), "the exit code of an orphan is unknown");

    // A late finish call from a lingering watcher must not add the time again.
    service
        .store
        .finish_play_session(&session_id, &instance_id, started_ms, Some(0))
        .await
        .unwrap();
    assert_eq!(
        service
            .store
            .get_instance(&instance_id)
            .await
            .unwrap()
            .total_play_ms,
        credited
    );

    // Another restart finds nothing left to close.
    drop(service);
    let service = LauncherService::new(root.clone(), config()).unwrap();
    assert_eq!(
        service
            .store
            .get_instance(&instance_id)
            .await
            .unwrap()
            .total_play_ms,
        credited
    );
    assert_eq!(
        service
            .store
            .reconcile_orphaned_sessions_blocking()
            .unwrap(),
        0
    );
}

#[test]
fn client_id_validation_accepts_only_guids() {
    assert!(is_client_id_guid(TEST_CLIENT_ID));
    assert!(is_client_id_guid("a1b2c3d4-e5f6-7890-abcd-ef1234567890"));
    assert!(!is_client_id_guid("not-a-guid"));
    assert!(!is_client_id_guid("11111111-2222-3333-4444-55555555555")); // too short
    assert!(!is_client_id_guid("11111111-2222-3333-4444-5555555555555")); // too long
    assert!(!is_client_id_guid("11111111x2222-3333-4444-555555555555")); // wrong dash
    assert!(!is_client_id_guid("zzzzzzzz-2222-3333-4444-555555555555")); // non-hex
    assert!(!is_client_id_guid(""));
}

#[tokio::test]
async fn env_credentials_are_reported_and_checked_uncached() {
    let dir = tempfile::tempdir().unwrap();
    let server = MockServer::start().await;
    let config = ServiceConfig {
        curseforge: Some(CurseForgeConfig {
            api_key: "env-cf-key".into(),
            base_url: server.uri(),
        }),
        microsoft_auth_base: Some(server.uri()),
        ..ServiceConfig::default()
    };
    let service = LauncherService::new(Paths::from_root(dir.path()), config).unwrap();

    let state = service.integrations_config();
    assert!(state.curseforge_configured);
    assert_eq!(state.curseforge_source.as_deref(), Some("environment"));
    assert_eq!(
        state.curseforge_base_url.as_deref(),
        Some(server.uri().as_str())
    );
    assert!(!state.microsoft_client_configured);
    assert_eq!(state.microsoft_client_source, None);
    assert_eq!(state.microsoft_client_id, None);
    assert!(!state.microsoft_browser_supported);

    // Live check: accepted, then rejected, both reported as IntegrationTest.
    Mock::given(method("GET"))
        .and(path("/mods/search"))
        .and(header("x-api-key", "env-cf-key"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "data": [{"id": 1, "name": "JEI", "slug": "jei"}]
        })))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    let ok = service.test_curseforge().await;
    assert!(ok.ok, "{}", ok.message);
    assert!(ok.message.contains("CURSEFORGE_API_KEY"), "{}", ok.message);

    Mock::given(method("GET"))
        .and(path("/mods/search"))
        .respond_with(ResponseTemplate::new(403).set_body_string("Forbidden"))
        .mount(&server)
        .await;
    let rejected = service.test_curseforge().await;
    assert!(!rejected.ok);
    assert!(
        rejected.message.contains("rejected"),
        "{}",
        rejected.message
    );
    assert!(rejected.message.contains("401/403"), "{}", rejected.message);

    // No Microsoft client id configured: the check says so without a request.
    let ms = service.test_microsoft_client_id().await;
    assert!(!ms.ok);
    assert!(ms.message.contains("Azure"), "{}", ms.message);
}

#[tokio::test]
async fn saved_credentials_persist_and_apply_without_restart() {
    let dir = tempfile::tempdir().unwrap();
    let server = MockServer::start().await;
    let keyring_service = temp_keyring_service();
    let root = Paths::from_root(dir.path());

    {
        let service =
            LauncherService::new(root.clone(), service_config(&server, &keyring_service)).unwrap();
        assert!(!service.curseforge_configured());
        assert!(!service.microsoft_configured());

        // Malformed keys are rejected before touching the keyring.
        assert!(matches!(
            service.set_curseforge_key("short").await,
            Err(Error::InvalidInput(_))
        ));
        assert!(matches!(
            service.set_curseforge_key("has space inside").await,
            Err(Error::InvalidInput(_))
        ));
        assert!(!service.curseforge_configured());

        service
            .set_curseforge_key("  cf-saved-key-0123456789  ")
            .await
            .unwrap();
        let state = service.integrations_config();
        assert!(state.curseforge_configured);
        assert_eq!(state.curseforge_source.as_deref(), Some("keyring"));
        assert_eq!(
            helpers::load_credential(&keyring_service, helpers::CURSEFORGE_KEY_ENTRY)
                .unwrap()
                .as_deref(),
            Some("cf-saved-key-0123456789")
        );

        // The rebuilt client sends the saved key (trimmed) to the configured base URL.
        Mock::given(method("GET"))
            .and(path("/mods/search"))
            .and(header("x-api-key", "cf-saved-key-0123456789"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"data": []})))
            .expect(1)
            .mount(&server)
            .await;
        let tested = service.test_curseforge().await;
        assert!(tested.ok, "{}", tested.message);
        assert!(
            tested.message.contains("saved API key"),
            "{}",
            tested.message
        );

        // Invalid client ids are refused with an actionable message.
        let err = service
            .set_microsoft_client_id("not-a-guid")
            .await
            .unwrap_err();
        assert!(matches!(err, Error::InvalidInput(_)));
        assert!(err.to_string().contains("GUID"), "{err}");
        assert!(!service.microsoft_configured());

        service
            .set_microsoft_client_id(TEST_CLIENT_ID)
            .await
            .unwrap();
        let state = service.integrations_config();
        assert!(state.microsoft_client_configured);
        assert!(state.microsoft_browser_supported);
        assert_eq!(state.microsoft_client_source.as_deref(), Some("settings"));
        assert_eq!(state.microsoft_client_id.as_deref(), Some(TEST_CLIENT_ID));
        assert_eq!(
            service
                .store
                .setting(helpers::MICROSOFT_CLIENT_SETTING)
                .await
                .unwrap()
                .as_deref(),
            Some(TEST_CLIENT_ID)
        );

        // Test connection asks Microsoft for a device code with this client id.
        Mock::given(method("POST"))
            .and(path("/ms/devicecode"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "device_code": "d", "user_code": "ABCD-EFGH",
                "verification_uri": "https://microsoft.com/link", "expires_in": 900,
                "interval": 5, "message": "Go to link"
            })))
            .up_to_n_times(1)
            .mount(&server)
            .await;
        let tested = service.test_microsoft_client_id().await;
        assert!(tested.ok, "{}", tested.message);
        assert!(tested.message.contains("accepted"), "{}", tested.message);

        Mock::given(method("POST"))
            .and(path("/ms/devicecode"))
            .respond_with(ResponseTemplate::new(400).set_body_json(serde_json::json!({
                "error": "invalid_client",
                "error_description": "AADSTS700016: Application not found in the directory."
            })))
            .mount(&server)
            .await;
        let rejected = service.test_microsoft_client_id().await;
        assert!(!rejected.ok);
        assert!(
            rejected.message.contains("rejected"),
            "{}",
            rejected.message
        );
        assert!(
            rejected.message.contains("public client"),
            "{}",
            rejected.message
        );
    }

    // A fresh service on the same home picks both saved credentials up again.
    {
        let restarted =
            LauncherService::new(root.clone(), service_config(&server, &keyring_service)).unwrap();
        let state = restarted.integrations_config();
        assert!(state.curseforge_configured);
        assert_eq!(state.curseforge_source.as_deref(), Some("keyring"));
        assert!(state.microsoft_client_configured);
        assert!(state.microsoft_browser_supported);
        assert_eq!(state.microsoft_client_source.as_deref(), Some("settings"));
        assert_eq!(state.microsoft_client_id.as_deref(), Some(TEST_CLIENT_ID));

        // Clearing removes them from the keyring and the settings table.
        restarted.clear_curseforge_key().await.unwrap();
        restarted.clear_microsoft_client_id().await.unwrap();
        let state = restarted.integrations_config();
        assert!(!state.curseforge_configured);
        assert_eq!(state.curseforge_source, None);
        assert_eq!(state.curseforge_base_url, None);
        assert!(!state.microsoft_client_configured);
        assert!(!state.microsoft_browser_supported);
        assert_eq!(state.microsoft_client_source, None);
        assert_eq!(state.microsoft_client_id, None);
        assert_eq!(
            restarted
                .store
                .setting(helpers::MICROSOFT_CLIENT_SETTING)
                .await
                .unwrap(),
            None
        );
        assert_eq!(
            helpers::load_credential(&keyring_service, helpers::CURSEFORGE_KEY_ENTRY).unwrap(),
            None
        );
    }

    // And they stay cleared after another restart.
    let restarted = LauncherService::new(root, service_config(&server, &keyring_service)).unwrap();
    assert!(!restarted.curseforge_configured());
    assert!(!restarted.microsoft_configured());
}

#[tokio::test]
async fn env_key_wins_over_saved_key_but_clear_restores_saved_one() {
    let dir = tempfile::tempdir().unwrap();
    let server = MockServer::start().await;
    let keyring_service = temp_keyring_service();

    {
        let service = LauncherService::new(
            Paths::from_root(dir.path()),
            service_config(&server, &keyring_service),
        )
        .unwrap();
        service
            .set_curseforge_key("saved-key-0123456789")
            .await
            .unwrap();
    }

    let mut config = service_config(&server, &keyring_service);
    config.curseforge = Some(CurseForgeConfig {
        api_key: "env-key-0123456789".into(),
        base_url: server.uri(),
    });
    let service = LauncherService::new(Paths::from_root(dir.path()), config).unwrap();
    let state = service.integrations_config();
    assert_eq!(state.curseforge_source.as_deref(), Some("environment"));

    Mock::given(method("GET"))
        .and(path("/mods/search"))
        .and(header("x-api-key", "env-key-0123456789"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"data": []})))
        .expect(1)
        .mount(&server)
        .await;
    assert!(service.test_curseforge().await.ok);

    // Clearing the saved key must not disturb the environment key.
    service.clear_curseforge_key().await.unwrap();
    let state = service.integrations_config();
    assert!(state.curseforge_configured);
    assert_eq!(state.curseforge_source.as_deref(), Some("environment"));
}

async fn mount_minecraft_chain(server: &MockServer, expected_rps_ticket: &str, profile_name: &str) {
    Mock::given(method("POST"))
        .and(path("/ms/user/authenticate"))
        .and(body_json_string(
            serde_json::json!({
                "Properties": {
                    "AuthMethod": "RPS",
                    "SiteName": "user.auth.xboxlive.com",
                    "RpsTicket": expected_rps_ticket
                },
                "RelyingParty": "http://auth.xboxlive.com",
                "TokenType": "JWT"
            })
            .to_string(),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "Token": "xbl-token", "DisplayClaims": {"xui": [{"uhs": "user-hash"}]}
        })))
        .mount(server)
        .await;
    Mock::given(method("POST"))
        .and(path("/ms/xsts/authorize"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "Token": "xsts-token", "DisplayClaims": {"xui": [{"uhs": "user-hash"}]}
        })))
        .mount(server)
        .await;
    Mock::given(method("POST"))
        .and(path("/ms/authentication/login_with_xbox"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "access_token": "mc-access", "expires_in": 86400
        })))
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/ms/minecraft/profile"))
        .and(header("authorization", "Bearer mc-access"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id": "069a79f444e94726a5befca90e38aaf5", "name": profile_name
        })))
        .mount(server)
        .await;
}

#[tokio::test]
async fn browser_pkce_login_round_trip_through_loopback_listener() {
    let dir = tempfile::tempdir().unwrap();
    let server = MockServer::start().await;
    let keyring_service = temp_keyring_service();
    let mut config = service_config(&server, &keyring_service);
    config.microsoft_client_id = Some(TEST_CLIENT_ID.into());
    let service = LauncherService::new(Paths::from_root(dir.path()), config).unwrap();
    assert!(service.integrations_config().microsoft_browser_supported);

    let start = service.start_microsoft_browser_login(false).await.unwrap();
    assert!(!start.opened);
    assert_eq!(start.expires_in, BROWSER_LOGIN_TIMEOUT_SECS);
    assert!(start.redirect_uri.starts_with("http://localhost:"));
    let authorize = reqwest::Url::parse(&start.authorize_url).unwrap();
    assert_eq!(authorize.path(), "/ms/authorize");
    let query: std::collections::HashMap<String, String> =
        authorize.query_pairs().into_owned().collect();
    assert_eq!(
        query.get("client_id").map(String::as_str),
        Some(TEST_CLIENT_ID)
    );
    assert_eq!(query.get("response_type").map(String::as_str), Some("code"));
    assert_eq!(
        query.get("redirect_uri").map(String::as_str),
        Some(start.redirect_uri.as_str())
    );
    assert_eq!(
        query.get("code_challenge_method").map(String::as_str),
        Some("S256")
    );
    let challenge = query.get("code_challenge").cloned().unwrap();
    assert_eq!(
        challenge.len(),
        43,
        "SHA-256 base64url challenge is 43 chars"
    );
    let state = query.get("state").cloned().unwrap();
    let port = reqwest::Url::parse(&start.redirect_uri)
        .unwrap()
        .port()
        .unwrap();

    // No callback yet: polling reports Pending every second without hitting
    // the token endpoint.
    match service.poll_microsoft_login(&start.flow_id).await.unwrap() {
        LoginPoll::Pending { interval } => assert_eq!(interval, 1),
        other => panic!("expected Pending(1), got {other:?}"),
    }

    // The browser is redirected to the loopback listener on 127.0.0.1.
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let callback = client
        .get(format!(
            "http://127.0.0.1:{port}/?code=pkce-code-1&state={state}"
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(callback.status().as_u16(), 200);
    assert!(callback
        .text()
        .await
        .unwrap()
        .contains("Sign-in response received"));

    Mock::given(method("POST"))
        .and(path("/ms/token"))
        .and(body_string_contains("grant_type=authorization_code"))
        .and(body_string_contains("code=pkce-code-1"))
        .and(body_string_contains("code_verifier="))
        .and(body_string_contains(
            "redirect_uri=http%3A%2F%2Flocalhost%3A",
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "access_token": "pkce-ms-access", "refresh_token": "pkce-ms-refresh", "expires_in": 3600
        })))
        .expect(1)
        .mount(&server)
        .await;
    mount_minecraft_chain(&server, "d=pkce-ms-access", "PkcePlayer").await;

    let mut result = None;
    for _ in 0..20 {
        match service.poll_microsoft_login(&start.flow_id).await {
            Ok(LoginPoll::Pending { .. }) => {
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            other => {
                result = Some(other);
                break;
            }
        }
    }
    match result.expect("login should finish after the callback") {
        Ok(LoginPoll::Completed(account)) => {
            assert_eq!(account.username, "PkcePlayer");
            assert_eq!(account.uuid, "069a79f4-44e9-4726-a5be-fca90e38aaf5");
            assert_eq!(account.kind, AccountKind::Microsoft);
        }
        Ok(LoginPoll::Pending { .. }) => panic!("login should have completed"),
        Err(err) if err.to_string().contains("keyring") => {
            eprintln!("skipping browser login completion assertion: {err}");
        }
        Err(err) => panic!("unexpected browser login error: {err}"),
    }
    // The token exchange ran exactly once and the flow is gone.
    assert!(matches!(
        service.poll_microsoft_login(&start.flow_id).await,
        Err(Error::NotFound(_))
    ));
    let requests = server.received_requests().await.unwrap();
    let token_requests = requests
        .iter()
        .filter(|r| r.url.path() == "/ms/token")
        .count();
    assert_eq!(token_requests, 1);
    server.verify().await;

    if let Ok(accounts) = service.store.list_accounts().await {
        for account in accounts {
            let _ = service.remove_account(&account.id).await;
        }
    }
    let _ = helpers::delete_credential(&keyring_service, "069a79f4-44e9-4726-a5be-fca90e38aaf5");
}

#[tokio::test]
async fn browser_login_can_be_cancelled_and_callback_errors_surface() {
    let dir = tempfile::tempdir().unwrap();
    let server = MockServer::start().await;
    let keyring_service = temp_keyring_service();
    let mut config = service_config(&server, &keyring_service);
    config.microsoft_client_id = Some(TEST_CLIENT_ID.into());
    let service = LauncherService::new(Paths::from_root(dir.path()), config).unwrap();

    let start = service.start_microsoft_browser_login(false).await.unwrap();
    let port = reqwest::Url::parse(&start.redirect_uri)
        .unwrap()
        .port()
        .unwrap();
    service.cancel_microsoft_login(&start.flow_id).unwrap();
    assert!(matches!(
        service.poll_microsoft_login(&start.flow_id).await,
        Err(Error::NotFound(_))
    ));
    // Cancelling aborts the loopback listener: the port is no longer served.
    tokio::time::sleep(Duration::from_millis(80)).await;
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_millis(500))
        .build()
        .unwrap();
    let after_cancel = client.get(format!("http://127.0.0.1:{port}/")).send().await;
    assert!(
        after_cancel.is_err(),
        "listener should be closed after cancel"
    );

    // A callback carrying access_denied with the right state ends the flow
    // with a readable message and never calls the token endpoint.
    let start = service.start_microsoft_browser_login(false).await.unwrap();
    let authorize = reqwest::Url::parse(&start.authorize_url).unwrap();
    let state = authorize
        .query_pairs()
        .find(|(k, _)| k == "state")
        .map(|(_, v)| v.into_owned())
        .unwrap();
    let port = reqwest::Url::parse(&start.redirect_uri)
        .unwrap()
        .port()
        .unwrap();
    let response = client
        .get(format!(
            "http://127.0.0.1:{port}/?error=access_denied&state={state}"
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status().as_u16(), 200);
    let mut err_text = String::new();
    for _ in 0..20 {
        match service.poll_microsoft_login(&start.flow_id).await {
            Ok(LoginPoll::Pending { .. }) => {
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            Err(err) => {
                err_text = err.to_string();
                break;
            }
            Ok(other) => panic!("expected an error, got {other:?}"),
        }
    }
    assert!(err_text.contains("declined"), "{err_text}");
}

#[tokio::test]
async fn switch_test_client_id_is_device_code_only_and_uses_legacy_flow() {
    let dir = tempfile::tempdir().unwrap();
    let server = MockServer::start().await;
    let keyring_service = temp_keyring_service();
    let service = LauncherService::new(
        Paths::from_root(dir.path()),
        service_config(&server, &keyring_service),
    )
    .unwrap();

    service
        .set_microsoft_client_id(verdant_providers::auth::SWITCH_CLIENT_ID)
        .await
        .unwrap();
    let state = service.integrations_config();
    assert!(state.microsoft_client_configured);
    assert_eq!(
        state.microsoft_client_id.as_deref(),
        Some(verdant_providers::auth::SWITCH_CLIENT_ID)
    );
    assert!(
        !state.microsoft_browser_supported,
        "the Switch test id cannot use browser PKCE sign-in"
    );

    // Device code test works through the legacy Live Connect endpoint.
    Mock::given(method("POST"))
        .and(path("/ms/oauth20_connect.srf"))
        .and(body_string_contains("response_type=device_code"))
        .and(body_string_contains("client_id=00000000441cc96b"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "device_code": "switch-device", "user_code": "SWITCH-CODE",
            "verification_uri": "https://www.microsoft.com/link", "expires_in": 900, "interval": 5
        })))
        .mount(&server)
        .await;
    let tested = service.test_microsoft_client_id().await;
    assert!(tested.ok, "{}", tested.message);
    assert!(
        tested.message.contains("Nintendo Switch"),
        "{}",
        tested.message
    );

    // Browser sign-in is refused with guidance, not attempted.
    let err = service
        .start_microsoft_browser_login(false)
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Unsupported(_)));
    assert!(err.to_string().contains("Device Code"), "{err}");

    Mock::given(method("POST"))
        .and(path("/ms/oauth20_token.srf"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "access_token": "switch-ms-access", "refresh_token": "switch-ms-refresh", "expires_in": 3600
        })))
        .mount(&server)
        .await;
    mount_minecraft_chain(&server, "switch-ms-access", "SwitchPlayer").await;

    let code = service.start_microsoft_login().await.unwrap();
    assert_eq!(code.user_code, "SWITCH-CODE");
    let flow_id = service.pending_login_flow_id().unwrap();
    match service.poll_microsoft_login(&flow_id).await {
        Ok(LoginPoll::Completed(account)) => {
            assert_eq!(account.username, "SwitchPlayer");
            assert_eq!(account.kind, AccountKind::Microsoft);
        }
        Ok(LoginPoll::Pending { .. }) => panic!("login should have completed"),
        Err(err) if err.to_string().contains("keyring") => {
            eprintln!("skipping switch login completion assertion: {err}");
        }
        Err(err) => panic!("unexpected switch login error: {err}"),
    }

    if let Ok(accounts) = service.store.list_accounts().await {
        for account in accounts {
            let _ = service.remove_account(&account.id).await;
        }
    }
    let _ = helpers::delete_credential(&keyring_service, "069a79f4-44e9-4726-a5be-fca90e38aaf5");
}

#[tokio::test]
async fn device_code_login_slow_down_and_account_creation() {
    let dir = tempfile::tempdir().unwrap();
    let server = MockServer::start().await;
    let keyring_service = temp_keyring_service();
    let mut config = service_config(&server, &keyring_service);
    config.microsoft_client_id = Some(TEST_CLIENT_ID.into());
    let service = LauncherService::new(Paths::from_root(dir.path()), config).unwrap();
    let state = service.integrations_config();
    assert_eq!(
        state.microsoft_client_source.as_deref(),
        Some("environment")
    );

    // Starting without any mock for /ms/devicecode must fail cleanly.
    let unexpected = service.start_microsoft_login().await;
    assert!(unexpected.is_err());

    Mock::given(method("POST"))
        .and(path("/ms/devicecode"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "device_code": "dev-123", "user_code": "WXYZ-1234",
            "verification_uri": "https://microsoft.com/link", "expires_in": 900,
            "interval": 3, "message": "Go to link and enter WXYZ-1234"
        })))
        .mount(&server)
        .await;
    let code = service.start_microsoft_login().await.unwrap();
    assert_eq!(code.user_code, "WXYZ-1234");
    let flow_id = service.pending_login_flow_id().unwrap();

    // 1st poll: authorization_pending -> same interval (3s).
    Mock::given(method("POST"))
        .and(path("/ms/token"))
        .respond_with(ResponseTemplate::new(400).set_body_json(serde_json::json!({
            "error": "authorization_pending"
        })))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    match service.poll_microsoft_login(&flow_id).await.unwrap() {
        LoginPoll::Pending { interval } => assert_eq!(interval, 3),
        other => panic!("expected Pending(3), got {other:?}"),
    }

    // 2nd poll: slow_down -> interval grows by 5s and stays grown.
    Mock::given(method("POST"))
        .and(path("/ms/token"))
        .respond_with(ResponseTemplate::new(400).set_body_json(serde_json::json!({
            "error": "slow_down"
        })))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    match service.poll_microsoft_login(&flow_id).await.unwrap() {
        LoginPoll::Pending { interval } => assert_eq!(interval, 8),
        other => panic!("expected Pending(8), got {other:?}"),
    }

    // 3rd poll: tokens, then the Xbox chain and the Minecraft profile.
    Mock::given(method("POST"))
        .and(path("/ms/token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "access_token": "ms-access", "refresh_token": "ms-refresh", "expires_in": 3600
        })))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/ms/user/authenticate"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "Token": "xbl-token", "DisplayClaims": {"xui": [{"uhs": "user-hash"}]}
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/ms/xsts/authorize"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "Token": "xsts-token", "DisplayClaims": {"xui": [{"uhs": "user-hash"}]}
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/ms/authentication/login_with_xbox"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "access_token": "mc-access", "expires_in": 86400
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/ms/minecraft/profile"))
        .and(header("authorization", "Bearer mc-access"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id": "069a79f444e94726a5befca90e38aaf5", "name": "Notch"
        })))
        .mount(&server)
        .await;

    match service.poll_microsoft_login(&flow_id).await {
        Ok(LoginPoll::Completed(account)) => {
            assert_eq!(account.username, "Notch");
            assert_eq!(account.uuid, "069a79f4-44e9-4726-a5be-fca90e38aaf5");
            assert_eq!(account.kind, AccountKind::Microsoft);
        }
        Ok(LoginPoll::Pending { .. }) => panic!("login should have completed"),
        Err(err) if err.to_string().contains("keyring") => {
            // Headless sessions without an OS keyring cannot persist refresh
            // tokens; that failure is reported clearly and is the only skip.
            eprintln!("skipping login completion assertion: {err}");
        }
        Err(err) => panic!("unexpected login error: {err}"),
    }

    // Removing the flow makes further polls fail with not_found.
    let _ = service.cancel_microsoft_login(&flow_id);
    assert!(matches!(
        service.poll_microsoft_login(&flow_id).await,
        Err(Error::NotFound(_))
    ));

    // Clean up any account and keyring entry the test created.
    if let Ok(accounts) = service.store.list_accounts().await {
        for account in accounts {
            let _ = service.remove_account(&account.id).await;
        }
    }
    let _ = helpers::delete_credential(&keyring_service, "069a79f4-44e9-4726-a5be-fca90e38aaf5");
}

#[tokio::test]
async fn device_code_login_expires_and_xsts_errors_are_actionable() {
    let dir = tempfile::tempdir().unwrap();
    let server = MockServer::start().await;
    let keyring_service = temp_keyring_service();
    let mut config = service_config(&server, &keyring_service);
    config.microsoft_client_id = Some(TEST_CLIENT_ID.into());
    let service = LauncherService::new(Paths::from_root(dir.path()), config).unwrap();

    // Expired code: the flow reports it without waiting for the client timeout.
    Mock::given(method("POST"))
        .and(path("/ms/devicecode"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "device_code": "dev-exp", "user_code": "EXP-0001",
            "verification_uri": "https://microsoft.com/link", "expires_in": 900,
            "interval": 5, "message": "m"
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/ms/token"))
        .respond_with(ResponseTemplate::new(400).set_body_json(serde_json::json!({
            "error": "expired_token", "error_description": "AADSTS70019: code expired"
        })))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    service.start_microsoft_login().await.unwrap();
    let flow_id = service.pending_login_flow_id().unwrap();
    let err = service
        .poll_microsoft_login(&flow_id)
        .await
        .unwrap_err()
        .to_string();
    assert!(err.contains("expired"), "{err}");
    assert!(err.contains("Start sign-in again"), "{err}");

    // Child Xbox account: XSTS XErr is translated into an actionable message.
    Mock::given(method("POST"))
        .and(path("/ms/token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "access_token": "ms-access-2", "refresh_token": "ms-refresh-2", "expires_in": 3600
        })))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/ms/user/authenticate"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "Token": "xbl-token", "DisplayClaims": {"xui": [{"uhs": "user-hash"}]}
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/ms/xsts/authorize"))
        .respond_with(ResponseTemplate::new(401).set_body_json(serde_json::json!({
            "XErr": 2148916238u64, "Message": "Child account"
        })))
        .mount(&server)
        .await;
    service.start_microsoft_login().await.unwrap();
    let flow_id = service.pending_login_flow_id().unwrap();
    match service.poll_microsoft_login(&flow_id).await {
        Err(err) => {
            let text = err.to_string();
            assert!(text.contains("child"), "{text}");
            assert!(text.contains("Microsoft family"), "{text}");
        }
        Ok(other) => panic!("expected XSTS error, got {other:?}"),
    }
}

#[tokio::test]
async fn signed_in_account_can_upload_skin_and_switch_capes_over_http() {
    fn skin_png() -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut out, 64, 64);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(&vec![0x60u8; 64 * 64 * 4]).unwrap();
        }
        out
    }

    let profile = |variant: &str, active_cape: Option<&str>| {
        serde_json::json!({
            "id": "069a79f444e94726a5befca90e38aaf5",
            "name": "SkinPlayer",
            "skins": [{
                "id": "skin-1", "state": "ACTIVE",
                "url": "https://textures.minecraft.net/texture/abc",
                "variant": variant
            }],
            "capes": [
                {"id": "cape-1", "state": if active_cape == Some("cape-1") { "ACTIVE" } else { "INACTIVE" }, "url": "https://textures.minecraft.net/cape/1", "alias": "Migrator"},
                {"id": "cape-2", "state": if active_cape == Some("cape-2") { "ACTIVE" } else { "INACTIVE" }, "url": "https://textures.minecraft.net/cape/2", "alias": "Follower"}
            ]
        })
    };

    let dir = tempfile::tempdir().unwrap();
    let server = MockServer::start().await;
    let keyring_service = temp_keyring_service();
    let mut config = service_config(&server, &keyring_service);
    config.microsoft_client_id = Some(TEST_CLIENT_ID.into());
    config.skin_api_base_url = Some(format!("{}/ms", server.uri()));
    let service = LauncherService::new(Paths::from_root(dir.path()), config).unwrap();

    // 1. Device-code sign-in: tokens -> Xbox -> Minecraft profile.
    Mock::given(method("POST"))
        .and(path("/ms/devicecode"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "device_code": "dev-skin", "user_code": "SKIN-0001",
            "verification_uri": "https://microsoft.com/link", "expires_in": 900,
            "interval": 1, "message": "m"
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/ms/token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "access_token": "ms-access-login", "refresh_token": "ms-refresh-1", "expires_in": 3600
        })))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/ms/user/authenticate"))
        .and(body_string_contains("d=ms-access-login"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "Token": "xbl-login", "DisplayClaims": {"xui": [{"uhs": "user-hash"}]}
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/ms/xsts/authorize"))
        .and(body_string_contains("xbl-login"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "Token": "xsts-login", "DisplayClaims": {"xui": [{"uhs": "user-hash"}]}
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/ms/authentication/login_with_xbox"))
        .and(body_string_contains("xsts-login"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "access_token": "mc-access-login", "expires_in": 86400
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/ms/minecraft/profile"))
        .and(header("authorization", "Bearer mc-access-login"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id": "069a79f444e94726a5befca90e38aaf5", "name": "SkinPlayer"
        })))
        .mount(&server)
        .await;

    let _ = service.start_microsoft_login().await.unwrap();
    let flow_id = service.pending_login_flow_id().unwrap();
    let account = match service.poll_microsoft_login(&flow_id).await {
        Ok(LoginPoll::Completed(account)) => account,
        Ok(LoginPoll::Pending { .. }) => panic!("login should have completed"),
        Err(err) if err.to_string().contains("keyring") => {
            eprintln!("skipping skin apply test: OS keyring unavailable: {err}");
            return;
        }
        Err(err) => panic!("unexpected login error: {err}"),
    };
    assert_eq!(account.username, "SkinPlayer");

    // 2. Every skin/cape call refreshes the session token first.
    Mock::given(method("POST"))
        .and(path("/ms/token"))
        .and(body_string_contains("grant_type=refresh_token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "access_token": "ms-access-refreshed", "refresh_token": "ms-refresh-2", "expires_in": 3600
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/ms/user/authenticate"))
        .and(body_string_contains("d=ms-access-refreshed"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "Token": "xbl-refresh", "DisplayClaims": {"xui": [{"uhs": "user-hash"}]}
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/ms/xsts/authorize"))
        .and(body_string_contains("xbl-refresh"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "Token": "xsts-refresh", "DisplayClaims": {"xui": [{"uhs": "user-hash"}]}
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/ms/authentication/login_with_xbox"))
        .and(body_string_contains("xsts-refresh"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "access_token": "mc-access", "expires_in": 86400
        })))
        .mount(&server)
        .await;

    // 3. Skin upload must be a multipart POST and the returned profile must
    //    report the new active slim skin — the exact flow that was broken.
    Mock::given(method("PUT"))
        .and(path("/ms/minecraft/profile/skins"))
        .respond_with(ResponseTemplate::new(405).set_body_json(serde_json::json!({
            "error": "Method Not Allowed"
        })))
        .expect(0)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/ms/minecraft/profile/skins"))
        .and(header("authorization", "Bearer mc-access"))
        .and(header("accept", "application/json"))
        .respond_with(ResponseTemplate::new(200).set_body_json(profile("SLIM", Some("cape-1"))))
        .expect(1)
        .mount(&server)
        .await;
    let skin = service
        .import_skin("Slim test", "slim", &skin_png())
        .await
        .unwrap();
    service.apply_skin(&skin.id, None, None).await.unwrap();
    let uploads: Vec<_> = server
        .received_requests()
        .await
        .unwrap()
        .into_iter()
        .filter(|r| r.url.path() == "/ms/minecraft/profile/skins")
        .collect();
    assert_eq!(uploads.len(), 1);
    assert_eq!(uploads[0].method, "POST");
    let upload_body = String::from_utf8_lossy(&uploads[0].body);
    assert!(upload_body.contains("name=\"variant\""), "{upload_body}");
    assert!(upload_body.contains("slim"), "{upload_body}");
    assert!(
        upload_body.contains("filename=\"skin.png\""),
        "{upload_body}"
    );

    // 4. Capes come from GET /minecraft/profile and mutations are verified
    //    against the profile returned by Mojang.
    Mock::given(method("GET"))
        .and(path("/ms/minecraft/profile"))
        .and(header("authorization", "Bearer mc-access"))
        .respond_with(ResponseTemplate::new(200).set_body_json(profile("SLIM", Some("cape-1"))))
        .mount(&server)
        .await;
    Mock::given(method("PUT"))
        .and(path("/ms/minecraft/profile/capes/active"))
        .and(header("authorization", "Bearer mc-access"))
        .and(body_json_string(r#"{"capeId":"cape-2"}"#))
        .respond_with(ResponseTemplate::new(200).set_body_json(profile("SLIM", Some("cape-2"))))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("DELETE"))
        .and(path("/ms/minecraft/profile/capes/active"))
        .and(header("authorization", "Bearer mc-access"))
        .respond_with(ResponseTemplate::new(200).set_body_json(profile("SLIM", None)))
        .expect(1)
        .mount(&server)
        .await;

    let capes = service.list_capes(None).await.unwrap();
    assert_eq!(capes.len(), 2);
    assert_eq!(capes[0].state.as_deref(), Some("ACTIVE"));
    service.set_cape(Some("cape-2"), None).await.unwrap();
    service.set_cape(None, None).await.unwrap();

    server.verify().await;
    if let Ok(accounts) = service.store.list_accounts().await {
        for account in accounts {
            let _ = service.remove_account(&account.id).await;
        }
    }
    let _ = helpers::delete_credential(&keyring_service, &account.id);
}

#[tokio::test]
async fn settings_page_allowlist_does_not_expose_credential_keys() {
    let dir = tempfile::tempdir().unwrap();
    let service =
        LauncherService::new(Paths::from_root(dir.path()), ServiceConfig::default()).unwrap();
    // The generic set_setting command must not be able to write credential
    // keys; they have dedicated validating commands.
    for key in [
        "microsoft_client_id",
        helpers::CURSEFORGE_KEY_ENTRY,
        "curseforge_api_key",
    ] {
        assert!(matches!(
            service.set_setting(key, "value").await,
            Err(Error::InvalidInput(_))
        ));
    }

    service
        .set_setting("new_year_effects_enabled", "false")
        .await
        .unwrap();
    assert_eq!(
        service
            .store
            .setting("new_year_effects_enabled")
            .await
            .unwrap()
            .as_deref(),
        Some("false")
    );
    service
        .set_setting("new_year_seen_year", "2027")
        .await
        .unwrap();
    assert!(matches!(
        service
            .set_setting("new_year_effects_enabled", "maybe")
            .await,
        Err(Error::InvalidInput(_))
    ));
    assert!(matches!(
        service.set_setting("new_year_seen_year", "soon").await,
        Err(Error::InvalidInput(_))
    ));
}

#[tokio::test]
async fn skin_upload_targets_the_requested_microsoft_account() {
    let dir = tempfile::tempdir().unwrap();
    let service = LauncherService::new(
        Paths::from_root(dir.path()),
        ServiceConfig {
            keyring_service: Some(temp_keyring_service()),
            ..ServiceConfig::default()
        },
    )
    .unwrap();
    let first = AccountRecord {
        id: "acct-first".into(),
        username: "First".into(),
        uuid: "00000000000000000000000000000001".into(),
        kind: AccountKind::Microsoft,
        skin_variant: None,
        active: true,
        created_at: 1,
    };
    let second = AccountRecord {
        id: "acct-second".into(),
        username: "Second".into(),
        uuid: "00000000000000000000000000000002".into(),
        kind: AccountKind::Microsoft,
        skin_variant: None,
        active: false,
        created_at: 2,
    };
    service.store.insert_account(&first).await.unwrap();
    service.store.insert_account(&second).await.unwrap();

    assert_eq!(
        service.require_microsoft_account(None).await.unwrap().id,
        "acct-first"
    );
    assert_eq!(
        service
            .require_microsoft_account(Some("acct-second"))
            .await
            .unwrap()
            .id,
        "acct-second"
    );
}

#[tokio::test]
async fn list_screenshots_collects_and_filters_game_captures() {
    let dir = tempfile::tempdir().unwrap();
    let root = Paths::from_root(dir.path());
    let service = LauncherService::new(
        root.clone(),
        ServiceConfig {
            keyring_service: Some(temp_keyring_service()),
            ..ServiceConfig::default()
        },
    )
    .unwrap();
    let first = service
        .create_instance(
            "First Pack",
            "1.21.1",
            Loader::Fabric,
            Some("0.16.10"),
            None,
        )
        .await
        .unwrap();
    let second = service
        .create_instance(
            "Second Pack",
            "1.21.1",
            Loader::Fabric,
            Some("0.16.10"),
            None,
        )
        .await
        .unwrap();

    let first_dir = root.game_dir(&first.id).join("screenshots");
    tokio::fs::create_dir_all(&first_dir).await.unwrap();
    tokio::fs::write(first_dir.join("first.png"), b"png")
        .await
        .unwrap();
    tokio::fs::write(first_dir.join("notes.txt"), b"not an image")
        .await
        .unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    let second_dir = root.game_dir(&second.id).join("screenshots");
    tokio::fs::create_dir_all(&second_dir).await.unwrap();
    tokio::fs::write(second_dir.join("latest.png"), b"png")
        .await
        .unwrap();

    let all = service.list_screenshots(None).await.unwrap();
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].instance_name, "Second Pack");
    assert_eq!(all[0].filename, "latest.png");
    assert_eq!(all[1].instance_name, "First Pack");
    assert!(all[0].taken_at >= all[1].taken_at);

    let only_first = service.list_screenshots(Some(&first.id)).await.unwrap();
    assert_eq!(only_first.len(), 1);
    assert_eq!(only_first[0].instance_name, "First Pack");
    assert!(service.list_screenshots(Some("missing")).await.is_err());

    assert!(service
        .delete_screenshot(&first.id, "../verdant.db")
        .await
        .is_err());
    assert!(service
        .delete_screenshot(&first.id, "notes.txt")
        .await
        .is_err());
    assert!(service
        .delete_screenshot(&first.id, "missing.png")
        .await
        .is_err());
    service
        .delete_screenshot(&first.id, "first.png")
        .await
        .unwrap();
    assert!(!first_dir.join("first.png").exists());
    assert_eq!(service.list_screenshots(None).await.unwrap().len(), 1);
}

#[tokio::test]
async fn bundled_switch_client_id_enables_immediate_sign_in() {
    let dir = tempfile::tempdir().unwrap();
    let service = LauncherService::new(
        Paths::from_root(dir.path()),
        ServiceConfig {
            bundled_microsoft_client_id: true,
            ..ServiceConfig::default()
        },
    )
    .unwrap();
    let config = service.integrations_config();
    assert!(config.microsoft_client_configured);
    assert_eq!(
        config.microsoft_client_id.as_deref(),
        Some(verdant_providers::auth::SWITCH_CLIENT_ID)
    );
    assert_eq!(config.microsoft_client_source.as_deref(), Some("bundled"));
    assert!(!config.microsoft_browser_supported);
}
