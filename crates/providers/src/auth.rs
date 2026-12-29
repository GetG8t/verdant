use std::time::Duration;

use base64::Engine;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use verdant_core::net::HttpClient;
use verdant_core::{Error, Result};

pub const AUTHORIZE_URL: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/authorize";
pub const DEVICE_AUTH_URL: &str =
    "https://login.microsoftonline.com/consumers/oauth2/v2.0/devicecode";
pub const TOKEN_URL: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/token";
pub const XBL_URL: &str = "https://user.auth.xboxlive.com/user/authenticate";
pub const XSTS_URL: &str = "https://xsts.auth.xboxlive.com/xsts/authorize";
pub const MC_LOGIN_URL: &str = "https://api.minecraftservices.com/authentication/login_with_xbox";
pub const MC_ENTITLEMENTS_URL: &str = "https://api.minecraftservices.com/entitlements/mcstore";
pub const MC_PROFILE_URL: &str = "https://api.minecraftservices.com/minecraft/profile";
pub const SCOPE: &str = "XboxLive.signin offline_access";

/// Public client id used by the Nintendo Switch build and by open-source
/// launchers for development/testing. Microsoft's legacy Live Connect endpoint
/// is required for it, so it only supports Device Code sign-in and must not be
/// used in a public release (users see "Minecraft for Nintendo Switch").
pub const SWITCH_CLIENT_ID: &str = "00000000441cc96b";
pub const SWITCH_SCOPE: &str = "service::user.auth.xboxlive.com::MBI_SSL";
pub const LIVE_DEVICE_AUTH_URL: &str = "https://login.live.com/oauth20_connect.srf";
pub const LIVE_TOKEN_URL: &str = "https://login.live.com/oauth20_token.srf";

/// How long a browser (PKCE loopback) sign-in stays valid.
pub const BROWSER_LOGIN_TIMEOUT_SECS: u64 = 600;

pub fn is_switch_client_id(client_id: &str) -> bool {
    client_id.trim().eq_ignore_ascii_case(SWITCH_CLIENT_ID)
}

fn default_device_expires_in() -> u64 {
    900
}

fn default_device_interval() -> u64 {
    5
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DeviceCodeResponse {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    #[serde(default = "default_device_expires_in")]
    pub expires_in: u64,
    #[serde(default = "default_device_interval")]
    pub interval: u64,
    #[serde(default)]
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenResponse {
    #[serde(default)]
    pub access_token: Option<String>,
    #[serde(default)]
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub expires_in: Option<u64>,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub error_description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct XboxToken {
    pub token: String,
    pub user_hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct XboxError {
    #[serde(rename = "XErr")]
    pub xerr: Option<u64>,
    #[serde(rename = "Message")]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MinecraftSession {
    pub access_token: String,
    pub expires_in: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct McProfile {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub skins: Vec<Value>,
    #[serde(default)]
    pub capes: Vec<Value>,
}

use serde_json::Value;

/// Microsoft/Xbox Live/Minecraft Services chain. Supports both the OAuth 2.0
/// authorization code flow with PKCE (loopback `http://localhost:<port>` on
/// 127.0.0.1) and the device code flow, plus the legacy Live Connect device
/// code flow for the Nintendo Switch test client id. No client secret is used:
/// the caller supplies a public client id from configuration, so the project
/// ships no embedded production credential.
#[derive(Clone)]
pub struct MicrosoftAuth {
    http: HttpClient,
    client_id: String,
    /// True for the legacy Live Connect client id (`SWITCH_CLIENT_ID`): it uses
    /// login.live.com endpoints + `SWITCH_SCOPE` and no `d=` RpsTicket prefix.
    legacy_live: bool,
    scope: String,
    authorize_url: String,
    device_auth_url: String,
    token_url: String,
    xbl_url: String,
    xsts_url: String,
    mc_login_url: String,
    mc_entitlements_url: String,
    mc_profile_url: String,
}

impl MicrosoftAuth {
    pub fn new(http: HttpClient, client_id: impl Into<String>) -> Self {
        let client_id = client_id.into();
        let legacy_live = is_switch_client_id(&client_id);
        Self {
            http,
            client_id,
            legacy_live,
            scope: if legacy_live { SWITCH_SCOPE } else { SCOPE }.into(),
            authorize_url: AUTHORIZE_URL.into(),
            device_auth_url: if legacy_live {
                LIVE_DEVICE_AUTH_URL
            } else {
                DEVICE_AUTH_URL
            }
            .into(),
            token_url: if legacy_live {
                LIVE_TOKEN_URL
            } else {
                TOKEN_URL
            }
            .into(),
            xbl_url: XBL_URL.into(),
            xsts_url: XSTS_URL.into(),
            mc_login_url: MC_LOGIN_URL.into(),
            mc_entitlements_url: MC_ENTITLEMENTS_URL.into(),
            mc_profile_url: MC_PROFILE_URL.into(),
        }
    }

    /// Overrides endpoints for tests and compatible proxies.
    #[allow(clippy::too_many_arguments)]
    pub fn with_endpoints(
        mut self,
        device_auth_url: &str,
        token_url: &str,
        xbl_url: &str,
        xsts_url: &str,
        mc_login_url: &str,
        mc_entitlements_url: &str,
        mc_profile_url: &str,
    ) -> Self {
        self.device_auth_url = device_auth_url.into();
        self.token_url = token_url.into();
        self.xbl_url = xbl_url.into();
        self.xsts_url = xsts_url.into();
        self.mc_login_url = mc_login_url.into();
        self.mc_entitlements_url = mc_entitlements_url.into();
        self.mc_profile_url = mc_profile_url.into();
        self
    }

    /// Overrides the authorize endpoint (used by tests with `with_base`-style
    /// mock servers or a compatible proxy).
    pub fn with_authorize_url(mut self, url: &str) -> Self {
        self.authorize_url = url.into();
        self
    }

    /// Points every step of the chain at `base`, for tests and compatible
    /// proxies. Paths follow the official endpoints (see `DEVICE_AUTH_URL` and
    /// the legacy `LIVE_DEVICE_AUTH_URL`).
    pub fn with_base(mut self, base: &str) -> Self {
        let base = base.trim_end_matches('/');
        self.authorize_url = format!("{base}/authorize");
        if self.legacy_live {
            self.device_auth_url = format!("{base}/oauth20_connect.srf");
            self.token_url = format!("{base}/oauth20_token.srf");
        } else {
            self.device_auth_url = format!("{base}/devicecode");
            self.token_url = format!("{base}/token");
        }
        self.xbl_url = format!("{base}/user/authenticate");
        self.xsts_url = format!("{base}/xsts/authorize");
        self.mc_login_url = format!("{base}/authentication/login_with_xbox");
        self.mc_entitlements_url = format!("{base}/entitlements/mcstore");
        self.mc_profile_url = format!("{base}/minecraft/profile");
        self
    }

    pub fn client_id(&self) -> &str {
        &self.client_id
    }

    /// True when configured with the Nintendo Switch test client id. That id
    /// uses legacy Live Connect endpoints and supports device code sign-in only.
    pub fn is_switch_client(&self) -> bool {
        self.legacy_live
    }

    /// Browser sign-in (authorization code + PKCE with a 127.0.0.1 loopback
    /// listener) needs a modern Microsoft Entra app registration.
    pub fn supports_browser_login(&self) -> bool {
        !self.legacy_live && !self.client_id.trim().is_empty()
    }

    fn ensure_client_id(&self) -> Result<()> {
        if self.client_id.trim().is_empty() {
            return Err(Error::Unsupported(
                "Microsoft Client ID is not configured. Add your Azure client id in Settings → Integrations or set VERDANT_MS_CLIENT_ID.".into(),
            ));
        }
        Ok(())
    }

    pub async fn start_device_code(&self) -> Result<DeviceCodeResponse> {
        self.ensure_client_id()?;
        let mut params: Vec<(&str, &str)> = Vec::new();
        if self.legacy_live {
            // Live Connect expects response_type=device_code and its own scope.
            params.push(("scope", self.scope.as_str()));
            params.push(("client_id", self.client_id.as_str()));
            params.push(("response_type", "device_code"));
        } else {
            params.push(("client_id", self.client_id.as_str()));
            params.push(("scope", self.scope.as_str()));
        }
        let response = self
            .http
            .raw()
            .post(&self.device_auth_url)
            .form(&params)
            .send()
            .await?;
        let status = response.status();
        let body = response.text().await?;
        if !status.is_success() {
            let detail = oauth_error_detail(&body).unwrap_or_else(|| truncate(&body, 300));
            return Err(Error::http(format!(
                "Microsoft rejected the sign-in request ({}): {detail}",
                status.as_u16()
            )));
        }
        serde_json::from_str(&body)
            .map_err(|e| Error::invalid(format!("bad device code response: {e}")))
    }

    /// Polls the token endpoint once. `Pending` keeps the current interval,
    /// `SlowDown` tells the caller to increase it, `Ready` carries the tokens.
    pub async fn poll_device_token(&self, device_code: &str) -> Result<DevicePoll> {
        let params = [
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ("client_id", self.client_id.as_str()),
            ("device_code", device_code),
        ];
        let mut request = self.http.raw().post(&self.token_url);
        if self.legacy_live {
            request = request.query(&[("client_id", &self.client_id)]);
        }
        let response = request.form(&params).send().await?;
        let status = response.status();
        let text = response.text().await?;
        let parsed: Option<TokenResponse> = serde_json::from_str(&text).ok();
        if status.is_success() {
            let body = parsed.ok_or_else(|| {
                Error::invalid(format!(
                    "bad token response from Microsoft: {}",
                    truncate(&text, 200)
                ))
            })?;
            if body.access_token.is_none() {
                return Err(Error::http("Microsoft token response had no access_token"));
            }
            return Ok(DevicePoll::Ready(Box::new(body)));
        }
        let code = parsed.as_ref().and_then(|b| b.error.clone());
        match code.as_deref() {
            Some("authorization_pending") => Ok(DevicePoll::Pending),
            Some("slow_down") => Ok(DevicePoll::SlowDown),
            Some(code) => Err(Error::http(device_error_message(
                code,
                parsed.as_ref().and_then(|b| b.error_description.clone()),
            ))),
            None => Err(Error::http(format!(
                "Microsoft token request failed with HTTP {}: {}",
                status.as_u16(),
                truncate(&text, 200)
            ))),
        }
    }

    pub async fn refresh_token(&self, refresh_token: &str) -> Result<TokenResponse> {
        let params = [
            ("grant_type", "refresh_token"),
            ("client_id", self.client_id.as_str()),
            ("refresh_token", refresh_token),
            ("scope", self.scope.as_str()),
        ];
        let response = self
            .http
            .raw()
            .post(&self.token_url)
            .form(&params)
            .send()
            .await?;
        let status = response.status();
        let text = response.text().await?;
        let parsed: Option<TokenResponse> = serde_json::from_str(&text).ok();
        if status.is_success() {
            match parsed {
                Some(body) if body.access_token.is_some() => return Ok(body),
                Some(body) => {
                    let code = body.error.unwrap_or_default();
                    let description = body.error_description.unwrap_or_default();
                    let message = if code.is_empty() {
                        "Microsoft refresh response had no access token".to_string()
                    } else {
                        format!("Microsoft refresh failed: {code} {description}")
                    };
                    return Err(Error::http(message));
                }
                None => {
                    return Err(Error::invalid(format!(
                        "bad refresh response from Microsoft: {}",
                        truncate(&text, 200)
                    )))
                }
            }
        }
        let code = parsed.as_ref().and_then(|b| b.error.clone());
        let description = parsed.as_ref().and_then(|b| b.error_description.clone());
        let message = match code.as_deref() {
            Some("invalid_grant") => {
                "Microsoft sign-in expired or was revoked. Sign in again.".to_string()
            }
            Some("invalid_client") | Some("unauthorized_client") => {
                "Microsoft rejected the configured client id. Check the Azure app registration and try again.".to_string()
            }
            Some(other) => format!(
                "Microsoft refresh failed ({}): {}",
                other,
                description.unwrap_or_default()
            ),
            None => format!(
                "Microsoft refresh failed with HTTP {}: {}",
                status.as_u16(),
                truncate(&text, 200)
            ),
        };
        Err(Error::http(message))
    }

    /// Builds the Microsoft authorization URL for the Authorization Code flow
    /// with PKCE (S256). `redirect_uri` must be a loopback URI registered for
    /// the app, normally `http://localhost:<port>`.
    pub fn authorize_url(
        &self,
        redirect_uri: &str,
        code_challenge: &str,
        state: &str,
    ) -> Result<String> {
        if self.legacy_live {
            return Err(Error::Unsupported(
                "The Nintendo Switch test client id supports only Device Code sign-in. Add your own Azure app registration to use browser sign-in.".into(),
            ));
        }
        self.ensure_client_id()?;
        let mut url = url::Url::parse(&self.authorize_url)
            .map_err(|e| Error::invalid(format!("invalid Microsoft authorize endpoint: {e}")))?;
        url.query_pairs_mut()
            .append_pair("client_id", &self.client_id)
            .append_pair("response_type", "code")
            .append_pair("redirect_uri", redirect_uri)
            .append_pair("response_mode", "query")
            .append_pair("scope", &self.scope)
            .append_pair("state", state)
            .append_pair("code_challenge", code_challenge)
            .append_pair("code_challenge_method", "S256")
            .append_pair("prompt", "select_account");
        Ok(url.to_string())
    }

    /// Exchanges the authorization code returned to the loopback listener for
    /// Microsoft tokens (public client: `client_secret` is never sent).
    pub async fn exchange_code(
        &self,
        code: &str,
        code_verifier: &str,
        redirect_uri: &str,
    ) -> Result<TokenResponse> {
        self.ensure_client_id()?;
        let params = [
            ("client_id", self.client_id.as_str()),
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", redirect_uri),
            ("code_verifier", code_verifier),
            ("scope", self.scope.as_str()),
        ];
        let response = self
            .http
            .raw()
            .post(&self.token_url)
            .form(&params)
            .send()
            .await?;
        let status = response.status();
        let text = response.text().await?;
        let parsed: Option<TokenResponse> = serde_json::from_str(&text).ok();
        if status.is_success() {
            let body = parsed.ok_or_else(|| {
                Error::invalid(format!(
                    "bad token response from Microsoft: {}",
                    truncate(&text, 200)
                ))
            })?;
            if body.access_token.is_none() {
                return Err(Error::http("Microsoft token response had no access_token"));
            }
            return Ok(body);
        }
        let code = parsed.as_ref().and_then(|b| b.error.clone());
        let description = parsed.as_ref().and_then(|b| b.error_description.clone());
        let message = match code.as_deref() {
            Some("invalid_grant") => {
                "Microsoft sign-in expired or the authorization code was already used. Start sign-in again.".to_string()
            }
            Some(code) => device_error_message(code, description),
            None => format!(
                "Microsoft token request failed with HTTP {}: {}",
                status.as_u16(),
                truncate(&text, 200)
            ),
        };
        Err(Error::http(message))
    }

    pub async fn xbox_user_token(&self, ms_access_token: &str) -> Result<XboxToken> {
        // The Nintendo Switch test client id is special: Xbox Live expects the
        // raw Live Connect token, while Entra ID tokens need the `d=` prefix.
        let rps_ticket = if self.legacy_live {
            ms_access_token.to_string()
        } else {
            format!("d={ms_access_token}")
        };
        let payload = serde_json::json!({
            "Properties": {
                "AuthMethod": "RPS",
                "SiteName": "user.auth.xboxlive.com",
                "RpsTicket": rps_ticket
            },
            "RelyingParty": "http://auth.xboxlive.com",
            "TokenType": "JWT"
        });
        let value: Value = self.post_json(&self.xbl_url, &payload).await?;
        extract_xbox_token(&value).ok_or_else(|| Error::http("malformed Xbox Live response"))
    }

    pub async fn xsts_token(
        &self,
        xbox_token: &str,
    ) -> Result<std::result::Result<XboxToken, (u64, String)>> {
        let payload = serde_json::json!({
            "Properties": {
                "SandboxId": "RETAIL",
                "UserTokens": [xbox_token]
            },
            "RelyingParty": "rp://api.minecraftservices.com/",
            "TokenType": "JWT"
        });
        let response = self
            .http
            .raw()
            .post(&self.xsts_url)
            .json(&payload)
            .header("x-xbl-contract-version", "1")
            .send()
            .await?;
        let status = response.status();
        let body = response.text().await?;
        if !status.is_success() {
            if let Ok(err) = serde_json::from_str::<XboxError>(&body) {
                if let Some(code) = err.xerr {
                    return Ok(Err((code, xbox_xerr_message(code).to_string())));
                }
            }
            return Err(Error::http(format!(
                "XSTS failed ({}): {}",
                status.as_u16(),
                truncate(&body, 200)
            )));
        }
        let value: Value = serde_json::from_str(&body)
            .map_err(|e| Error::invalid(format!("malformed XSTS response: {e}")))?;
        match extract_xbox_token(&value) {
            Some(token) => Ok(Ok(token)),
            None => Err(Error::http("malformed XSTS response")),
        }
    }

    pub async fn minecraft_login(&self, token: &XboxToken) -> Result<MinecraftSession> {
        let payload = serde_json::json!({
            "identityToken": format!("XBL3.0 x={};{}", token.user_hash, token.token)
        });
        let value = self.post_json(&self.mc_login_url, &payload).await?;
        let access_token = value
            .get("access_token")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::http("Minecraft login response had no access_token"))?;
        Ok(MinecraftSession {
            access_token: access_token.to_string(),
            expires_in: value
                .get("expires_in")
                .and_then(Value::as_u64)
                .unwrap_or(86_400),
        })
    }

    /// Checks game ownership. Newer accounts may lack the legacy `game_mc`
    /// entry while still owning the game through Game Pass, so callers should
    /// treat an inconclusive answer as "continue to profile".
    pub async fn owns_minecraft(&self, mc_access_token: &str) -> Result<bool> {
        let auth = format!("Bearer {mc_access_token}");
        let response = self
            .http
            .raw()
            .get(&self.mc_entitlements_url)
            .header("authorization", auth)
            .send()
            .await?;
        if !response.status().is_success() {
            return Ok(false);
        }
        let value: Value = response.json().await?;
        let items = value
            .get("items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        Ok(items
            .iter()
            .any(|item| item.get("name").and_then(Value::as_str) == Some("game_mc")))
    }

    pub async fn profile(&self, mc_access_token: &str) -> Result<Option<McProfile>> {
        let auth = format!("Bearer {mc_access_token}");
        let response = self
            .http
            .raw()
            .get(&self.mc_profile_url)
            .header("authorization", auth)
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !response.status().is_success() {
            return Err(Error::http(format!(
                "profile request failed with HTTP {}",
                response.status().as_u16()
            )));
        }
        let value: Value = response.json().await?;
        let id = value
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::http("profile response had no id"))?
            .to_string();
        let name = value
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::http("profile response had no name"))?
            .to_string();
        Ok(Some(McProfile {
            id,
            name,
            skins: value
                .get("skins")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
            capes: value
                .get("capes")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
        }))
    }

    async fn post_json(&self, url: &str, payload: &Value) -> Result<Value> {
        let response = self.http.raw().post(url).json(payload).send().await?;
        let status = response.status();
        let text = response.text().await?;
        if !status.is_success() {
            if status.as_u16() == 429 {
                return Err(Error::http(
                    "Xbox/Minecraft sign-in was rate limited (HTTP 429). Wait a minute and try again.",
                ));
            }
            return Err(Error::http(format!(
                "POST {url} failed ({}): {}",
                status.as_u16(),
                truncate(&text, 300)
            )));
        }
        serde_json::from_str(&text).map_err(|e| Error::invalid(format!("malformed JSON: {e}")))
    }
}

/// PKCE pair for the OAuth 2.0 Authorization Code flow (RFC 7636, S256).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PkcePair {
    /// High-entropy verifier kept in memory until the code is exchanged.
    pub verifier: String,
    /// `BASE64URL(SHA256(verifier))` sent in the authorize URL.
    pub challenge: String,
}

/// Computes the S256 PKCE challenge for a verifier.
pub fn pkce_challenge(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(digest)
}

/// Generates a fresh PKCE verifier/challenge pair. The verifier is 64 URL-safe
/// characters (the RFC allows 43-128), built from two random UUIDv4 values.
pub fn generate_pkce() -> PkcePair {
    let verifier = format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    let challenge = pkce_challenge(&verifier);
    PkcePair {
        verifier,
        challenge,
    }
}

/// Waits for the browser redirect on the loopback listener, validates the
/// OAuth `state`, and returns the authorization code. Unrelated requests (for
/// example `/favicon.ico`) are answered with 404 and ignored; callbacks with a
/// wrong state are rejected without leaking anything to the caller.
pub async fn await_loopback_code(
    listener: TcpListener,
    expected_state: &str,
    timeout: Duration,
) -> Result<String> {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return Err(Error::http(
                "The sign-in request timed out. Start sign-in again.",
            ));
        }
        let (mut stream, _) = match tokio::time::timeout(remaining, listener.accept()).await {
            Ok(Ok(pair)) => pair,
            Ok(Err(err)) => {
                return Err(Error::other(format!(
                    "local sign-in listener failed: {err}"
                )))
            }
            Err(_) => {
                return Err(Error::http(
                    "The sign-in request timed out. Start sign-in again.",
                ))
            }
        };

        let mut buf = Vec::with_capacity(2048);
        let read = tokio::time::timeout(remaining.min(Duration::from_secs(5)), async {
            let mut tmp = [0u8; 2048];
            loop {
                let n = stream.read(&mut tmp).await?;
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&tmp[..n]);
                if buf.windows(4).any(|w| w == b"\r\n\r\n") || buf.len() >= 16 * 1024 {
                    break;
                }
            }
            Ok::<(), std::io::Error>(())
        })
        .await;
        if !matches!(read, Ok(Ok(()))) || !buf.windows(4).any(|w| w == b"\r\n\r\n") {
            continue;
        }

        let request_line = String::from_utf8_lossy(&buf)
            .lines()
            .next()
            .unwrap_or("")
            .trim()
            .to_string();
        let mut parts = request_line.split_whitespace();
        let method = parts.next().unwrap_or("");
        let target = parts.next().unwrap_or("");
        if method != "GET" || target.is_empty() {
            write_loopback_response(
                &mut stream,
                400,
                "Bad request",
                "Invalid sign-in callback. Return to Verdant and try again.",
            )
            .await;
            continue;
        }

        let query = target.strip_prefix("/?").unwrap_or("");
        let mut code: Option<String> = None;
        let mut state: Option<String> = None;
        let mut error: Option<String> = None;
        let mut error_description: Option<String> = None;
        for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
            match key.as_ref() {
                "code" => code = Some(value.into_owned()),
                "state" => state = Some(value.into_owned()),
                "error" => error = Some(value.into_owned()),
                "error_description" => error_description = Some(value.into_owned()),
                _ => {}
            }
        }
        if error.is_none() && code.is_none() {
            write_loopback_response(
                &mut stream,
                404,
                "Not found",
                "This is Verdant's local sign-in listener. Return to the launcher to continue.",
            )
            .await;
            continue;
        }
        if state.as_deref() != Some(expected_state) {
            write_loopback_response(
                &mut stream,
                400,
                "Sign-in state mismatch",
                "The sign-in response did not match this request. Return to Verdant and try again.",
            )
            .await;
            continue;
        }
        if let Some(error) = error {
            let message = device_error_message(&error, error_description);
            // Static body only: error_description comes from the query string
            // and must never be reflected into HTML.
            write_loopback_response(
                &mut stream,
                200,
                "Sign-in was not completed",
                "Microsoft did not complete sign-in. Return to Verdant to see the details.",
            )
            .await;
            return Err(Error::http(message));
        }
        match code.filter(|c| !c.is_empty()) {
            Some(code) => {
                write_loopback_response(
                    &mut stream,
                    200,
                    "Sign-in response received",
                    "Sign-in received. You can close this browser tab and return to Verdant.",
                )
                .await;
                return Ok(code);
            }
            None => {
                write_loopback_response(
                    &mut stream,
                    400,
                    "Missing sign-in code",
                    "The sign-in response did not contain an authorization code. Return to Verdant and try again.",
                )
                .await;
            }
        }
    }
}

async fn write_loopback_response(stream: &mut TcpStream, status: u16, title: &str, body: &str) {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        _ => "Not Found",
    };
    let html = format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>{title}</title><style>body{{font-family:system-ui,sans-serif;background:#0f1712;color:#e7f2ea;display:grid;place-items:center;min-height:100vh;margin:0}}main{{max-width:34rem;padding:2rem;text-align:center}}h1{{font-size:1.35rem;color:#8fdc9f}}</style></head><body><main><h1>{title}</h1><p>{body}</p></main></body></html>"
    );
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n{html}",
        html.len()
    );
    let _ = stream.write_all(response.as_bytes()).await;
    let _ = stream.shutdown().await;
}

fn extract_xbox_token(value: &Value) -> Option<XboxToken> {
    let token = value.get("Token")?.as_str()?.to_string();
    let user_hash = value
        .get("DisplayClaims")?
        .get("xui")?
        .as_array()?
        .first()?
        .get("uhs")?
        .as_str()?
        .to_string();
    Some(XboxToken { token, user_hash })
}

/// Human-readable explanations for XSTS XErr codes (from Xbox documentation).
pub fn xbox_xerr_message(code: u64) -> &'static str {
    match code {
        2148916233 => {
            "This Microsoft account has no Xbox profile. Sign in at xbox.com once, then retry."
        }
        2148916235 => "Xbox Live is not available in this country/region.",
        2148916236 | 2148916237 => "This account needs adult verification on xbox.com.",
        2148916238 => {
            "This is a child account. It must be added to a Microsoft family before it can be used."
        }
        _ => "Xbox Live sign-in was rejected.",
    }
}

/// Result of one device-code token poll.
#[derive(Debug, Clone)]
pub enum DevicePoll {
    /// The user has not finished in the browser yet; poll again after the
    /// current interval.
    Pending,
    /// RFC 8628 `slow_down`: add 5 seconds to the polling interval.
    SlowDown,
    /// The flow completed and Microsoft returned tokens (boxed to keep the
    /// enum small: `TokenResponse` holds several strings).
    Ready(Box<TokenResponse>),
}

/// Maps RFC 8628 device-flow error codes to messages a player can act on.
/// Unknown codes keep the raw OAuth code and description.
pub fn device_error_message(code: &str, description: Option<String>) -> String {
    match code {
        "expired_token" => "The sign-in code expired. Start sign-in again to get a new code.".into(),
        "authorization_declined" | "access_denied" => "Sign-in was declined in the browser.".into(),
        "interaction_required" | "consent_required" | "login_required" => {
            "Microsoft needs you to sign in again. Start sign-in and complete every prompt in the browser.".into()
        }
        "bad_verification_code" => {
            "Microsoft rejected the device code. Start sign-in again.".into()
        }
        "invalid_client" | "unauthorized_client" => {
            "Microsoft rejected the configured client id. Check the Azure app registration: personal Microsoft accounts must be allowed and public client flows enabled.".into()
        }
        other => {
            let description = description.unwrap_or_default();
            let first_line = description.lines().next().unwrap_or("").trim();
            if first_line.is_empty() {
                format!("Microsoft sign-in failed: {other}")
            } else {
                format!("{other}: {}", truncate(first_line, 240))
            }
        }
    }
}

/// Extracts a short `error: description` summary from an OAuth error body.
fn oauth_error_detail(body: &str) -> Option<String> {
    let value: Value = serde_json::from_str(body).ok()?;
    let error = value.get("error").and_then(Value::as_str)?;
    let description = value
        .get("error_description")
        .and_then(Value::as_str)
        .and_then(|d| d.lines().next())
        .map(str::trim)
        .filter(|d| !d.is_empty());
    Some(match description {
        Some(d) => format!("{error}: {}", truncate(d, 200)),
        None => error.to_string(),
    })
}

fn truncate(text: &str, max: usize) -> String {
    if text.len() <= max {
        text.to_string()
    } else {
        let mut end = max;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        format!("{}…", &text[..end])
    }
}

/// Deterministic offline UUID from a username: `UUIDv3(NS = "OfflinePlayer:" + name)`.
/// Same values as Java's `UUID.nameUUIDFromBytes`, so offline worlds and
/// servers keep stable player data.
pub fn offline_uuid(username: &str) -> String {
    let mut hasher = md5::Md5::new();
    use md5::Digest;
    hasher.update(format!("OfflinePlayer:{username}").as_bytes());
    let mut digest = hasher.finalize();
    digest[6] = (digest[6] & 0x0f) | 0x30;
    digest[8] = (digest[8] & 0x3f) | 0x80;
    let bytes: [u8; 16] = digest.into();
    let hex = hex::encode(bytes);
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use verdant_core::db::Db;
    use wiremock::matchers::{body_json_string, body_string_contains, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    async fn setup() -> (tempfile::TempDir, MockServer, MicrosoftAuth) {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Db::open(&dir.path().join("db.sqlite")).unwrap());
        let http = HttpClient::new(db).unwrap();
        let server = MockServer::start().await;
        let auth = MicrosoftAuth::new(http, "test-client").with_endpoints(
            &format!("{}/device", server.uri()),
            &format!("{}/token", server.uri()),
            &format!("{}/xbl", server.uri()),
            &format!("{}/xsts", server.uri()),
            &format!("{}/mclogin", server.uri()),
            &format!("{}/entitlements", server.uri()),
            &format!("{}/profile", server.uri()),
        );
        (dir, server, auth)
    }

    #[tokio::test]
    async fn missing_client_id_is_unsupported() {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Db::open(&dir.path().join("db.sqlite")).unwrap());
        let auth = MicrosoftAuth::new(HttpClient::new(db).unwrap(), "");
        assert!(matches!(
            auth.start_device_code().await,
            Err(Error::Unsupported(_))
        ));
    }

    #[tokio::test]
    async fn device_code_flow_and_pending_poll() {
        let (_dir, server, auth) = setup().await;
        Mock::given(method("POST"))
            .and(path("/device"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "device_code": "dev123", "user_code": "ABCD-EFGH",
                "verification_uri": "https://microsoft.com/link", "expires_in": 900,
                "interval": 5, "message": "Go to link"
            })))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/token"))
            .respond_with(
                ResponseTemplate::new(400)
                    .set_body_json(serde_json::json!({"error": "authorization_pending"})),
            )
            .mount(&server)
            .await;
        let code = auth.start_device_code().await.unwrap();
        assert_eq!(code.user_code, "ABCD-EFGH");
        assert!(matches!(
            auth.poll_device_token("dev123").await.unwrap(),
            DevicePoll::Pending
        ));
    }

    #[tokio::test]
    async fn device_code_flow_errors_are_surfaced() {
        let (_dir, server, auth) = setup().await;
        Mock::given(method("POST"))
            .and(path("/token"))
            .respond_with(ResponseTemplate::new(400).set_body_json(serde_json::json!({
                "error": "expired_token", "error_description": "The code expired"
            })))
            .mount(&server)
            .await;
        let err = auth.poll_device_token("dev").await.unwrap_err();
        assert!(err.to_string().contains("expired"));
        assert!(err.to_string().contains("Start sign-in again"));
    }

    #[tokio::test]
    async fn slow_down_and_declined_are_distinguished() {
        let (_dir, server, auth) = setup().await;
        Mock::given(method("POST"))
            .and(path("/token"))
            .respond_with(ResponseTemplate::new(400).set_body_json(serde_json::json!({
                "error": "slow_down", "error_description": "Polling too fast"
            })))
            .up_to_n_times(1)
            .mount(&server)
            .await;
        assert!(matches!(
            auth.poll_device_token("dev").await.unwrap(),
            DevicePoll::SlowDown
        ));

        Mock::given(method("POST"))
            .and(path("/token"))
            .respond_with(ResponseTemplate::new(400).set_body_json(serde_json::json!({
                "error": "authorization_declined", "error_description": "Declined"
            })))
            .mount(&server)
            .await;
        let err = auth.poll_device_token("dev").await.unwrap_err();
        assert!(err.to_string().contains("declined"), "{err}");
    }

    #[tokio::test]
    async fn ready_poll_returns_tokens() {
        let (_dir, server, auth) = setup().await;
        Mock::given(method("POST"))
            .and(path("/token"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "access_token": "ms-access", "refresh_token": "ms-refresh", "expires_in": 3600
            })))
            .mount(&server)
            .await;
        match auth.poll_device_token("dev").await.unwrap() {
            DevicePoll::Ready(tokens) => {
                assert_eq!(tokens.access_token.as_deref(), Some("ms-access"));
                assert_eq!(tokens.refresh_token.as_deref(), Some("ms-refresh"));
            }
            other => panic!("expected Ready, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn html_error_pages_and_invalid_client_are_readable() {
        let (_dir, server, auth) = setup().await;
        Mock::given(method("POST"))
            .and(path("/device"))
            .respond_with(ResponseTemplate::new(400).set_body_json(serde_json::json!({
                "error": "invalid_client",
                "error_description": "AADSTS700016: Application not found in the directory."
            })))
            .mount(&server)
            .await;
        let err = auth.start_device_code().await.unwrap_err().to_string();
        assert!(err.contains("invalid_client"), "{err}");
        assert!(err.contains("AADSTS700016"), "{err}");

        // A proxy or outage returning HTML must not surface as a JSON decode
        // error without the HTTP status.
        Mock::given(method("POST"))
            .and(path("/token"))
            .respond_with(
                ResponseTemplate::new(503).set_body_string("<html>Service Unavailable</html>"),
            )
            .mount(&server)
            .await;
        let err = auth.poll_device_token("dev").await.unwrap_err().to_string();
        assert!(err.contains("503"), "{err}");
    }

    #[tokio::test]
    async fn refresh_token_outcomes() {
        let (_dir, server, auth) = setup().await;
        Mock::given(method("POST"))
            .and(path("/token"))
            .and(body_string_contains("refresh_token=old"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "access_token": "fresh", "refresh_token": "rotated", "expires_in": 3600
            })))
            .mount(&server)
            .await;
        let ok = auth.refresh_token("old").await.unwrap();
        assert_eq!(ok.access_token.as_deref(), Some("fresh"));
        assert_eq!(ok.refresh_token.as_deref(), Some("rotated"));

        Mock::given(method("POST"))
            .and(path("/token"))
            .and(body_string_contains("refresh_token=stale"))
            .respond_with(ResponseTemplate::new(400).set_body_json(serde_json::json!({
                "error": "invalid_grant", "error_description": "AADSTS70000: token expired"
            })))
            .mount(&server)
            .await;
        let err = auth.refresh_token("stale").await.unwrap_err().to_string();
        assert!(
            err.contains("expired") && err.contains("Sign in again"),
            "{err}"
        );
    }

    #[tokio::test]
    async fn with_base_maps_every_official_endpoint() {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Db::open(&dir.path().join("db.sqlite")).unwrap());
        let http = HttpClient::new(db).unwrap();
        let server = MockServer::start().await;
        let auth =
            MicrosoftAuth::new(http, "test-client").with_base(&format!("{}/ms", server.uri()));
        Mock::given(method("POST"))
            .and(path("/ms/devicecode"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "device_code": "d", "user_code": "U", "verification_uri": "https://microsoft.com/link",
                "expires_in": 900, "interval": 5, "message": "m"
            })))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/ms/token"))
            .respond_with(ResponseTemplate::new(400).set_body_json(serde_json::json!({
                "error": "authorization_pending"
            })))
            .mount(&server)
            .await;
        assert_eq!(auth.start_device_code().await.unwrap().user_code, "U");
        assert!(matches!(
            auth.poll_device_token("d").await.unwrap(),
            DevicePoll::Pending
        ));
    }

    #[tokio::test]
    async fn full_xbox_to_minecraft_chain() {
        let (_dir, server, auth) = setup().await;
        Mock::given(method("POST"))
            .and(path("/xbl"))
            .and(body_json_string(
                serde_json::json!({
                    "Properties": {"AuthMethod": "RPS", "SiteName": "user.auth.xboxlive.com", "RpsTicket": "d=ms-token"},
                    "RelyingParty": "http://auth.xboxlive.com", "TokenType": "JWT"
                })
                .to_string(),
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "Token": "xbl-token", "DisplayClaims": {"xui": [{"uhs": "user-hash"}]}
            })))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/xsts"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "Token": "xsts-token", "DisplayClaims": {"xui": [{"uhs": "user-hash"}]}
            })))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/mclogin"))
            .and(body_json_string(
                serde_json::json!({"identityToken": "XBL3.0 x=user-hash;xsts-token"}).to_string(),
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "access_token": "mc-token", "expires_in": 86400
            })))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/profile"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "id": "069a79f444e94726a5befca90e38aaf5", "name": "Notch",
                "skins": [{"id": "x", "state": "ACTIVE", "url": "https://textures.minecraft.net/texture/abc"}],
                "capes": [{"id": "c1", "state": "ACTIVE", "url": "https://textures.minecraft.net/cape/c1"}]
            })))
            .mount(&server)
            .await;

        let xbl = auth.xbox_user_token("ms-token").await.unwrap();
        assert_eq!(xbl.user_hash, "user-hash");
        let xsts = auth.xsts_token(&xbl.token).await.unwrap().unwrap();
        let session = auth.minecraft_login(&xsts).await.unwrap();
        assert_eq!(session.access_token, "mc-token");
        let profile = auth.profile(&session.access_token).await.unwrap().unwrap();
        assert_eq!(profile.name, "Notch");
        assert_eq!(profile.skins.len(), 1);
    }

    #[tokio::test]
    async fn xsts_child_account_error_maps_to_message() {
        let (_dir, server, auth) = setup().await;
        Mock::given(method("POST"))
            .and(path("/xsts"))
            .respond_with(ResponseTemplate::new(401).set_body_json(serde_json::json!({
                "XErr": 2148916238u64, "Message": "Child"
            })))
            .mount(&server)
            .await;
        let result = auth.xsts_token("t").await.unwrap();
        let (code, message) = result.unwrap_err();
        assert_eq!(code, 2148916238);
        assert!(message.contains("child"));
    }

    #[test]
    fn pkce_challenge_matches_rfc7636_vector() {
        // RFC 7636 Appendix B.
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(
            pkce_challenge(verifier),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        let pair = generate_pkce();
        assert_eq!(pair.verifier.len(), 64);
        assert!(pair
            .verifier
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
        assert_eq!(pair.challenge, pkce_challenge(&pair.verifier));
        assert_ne!(generate_pkce().verifier, pair.verifier);
    }

    #[tokio::test]
    async fn browser_authorize_url_and_code_exchange() {
        let (_dir, server, auth) = setup().await;
        let pair = generate_pkce();
        let redirect = "http://localhost:41234";
        let authorize = auth
            .authorize_url(redirect, &pair.challenge, "state-1")
            .unwrap();
        let parsed = url::Url::parse(&authorize).unwrap();
        assert_eq!(parsed.host_str(), Some("login.microsoftonline.com"));
        assert_eq!(parsed.path(), "/consumers/oauth2/v2.0/authorize");
        let query: std::collections::HashMap<String, String> =
            parsed.query_pairs().into_owned().collect();
        assert_eq!(
            query.get("client_id").map(String::as_str),
            Some("test-client")
        );
        assert_eq!(query.get("response_type").map(String::as_str), Some("code"));
        assert_eq!(
            query.get("redirect_uri").map(String::as_str),
            Some(redirect)
        );
        assert_eq!(
            query.get("code_challenge").map(String::as_str),
            Some(pair.challenge.as_str())
        );
        assert_eq!(
            query.get("code_challenge_method").map(String::as_str),
            Some("S256")
        );
        assert_eq!(query.get("state").map(String::as_str), Some("state-1"));
        assert_eq!(query.get("scope").map(String::as_str), Some(SCOPE));
        assert_eq!(
            query.get("prompt").map(String::as_str),
            Some("select_account")
        );

        Mock::given(method("POST"))
            .and(path("/token"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "access_token": "ms-access", "refresh_token": "ms-refresh", "expires_in": 3600
            })))
            .expect(1)
            .mount(&server)
            .await;
        let tokens = auth
            .exchange_code("the-code", &pair.verifier, redirect)
            .await
            .unwrap();
        assert_eq!(tokens.access_token.as_deref(), Some("ms-access"));
        assert_eq!(tokens.refresh_token.as_deref(), Some("ms-refresh"));
        let requests = server.received_requests().await.unwrap();
        assert_eq!(requests.len(), 1);
        let body = String::from_utf8_lossy(&requests[0].body);
        assert!(body.contains("grant_type=authorization_code"), "{body}");
        assert!(body.contains("code=the-code"), "{body}");
        assert!(body.contains("code_verifier="), "{body}");
        assert!(
            body.contains(&format!(
                "code_verifier={}",
                url::form_urlencoded::byte_serialize(pair.verifier.as_bytes()).collect::<String>()
            )),
            "{body}"
        );
        assert!(
            body.contains("redirect_uri=http%3A%2F%2Flocalhost%3A41234"),
            "{body}"
        );
        assert!(
            !body.contains("client_secret"),
            "public client must not send a secret: {body}"
        );
    }

    #[tokio::test]
    async fn browser_code_exchange_errors_are_actionable() {
        let (_dir, server, auth) = setup().await;
        Mock::given(method("POST"))
            .and(path("/token"))
            .respond_with(ResponseTemplate::new(400).set_body_json(serde_json::json!({
                "error": "invalid_grant",
                "error_description": "AADSTS70000: authorization code expired"
            })))
            .mount(&server)
            .await;
        let err = auth
            .exchange_code("stale", "v", "http://localhost:1")
            .await
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("expired") && err.contains("Start sign-in again"),
            "{err}"
        );
    }

    #[tokio::test]
    async fn loopback_listener_ignores_noise_checks_state_and_returns_code() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let wait = tokio::spawn(await_loopback_code(
            listener,
            "good-state",
            Duration::from_secs(5),
        ));
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let base = format!("http://127.0.0.1:{port}");
        let noise = client
            .get(format!("{base}/favicon.ico"))
            .send()
            .await
            .unwrap();
        assert_eq!(noise.status().as_u16(), 404);
        let wrong = client
            .get(format!("{base}/?code=evil&state=wrong-state"))
            .send()
            .await
            .unwrap();
        assert_eq!(wrong.status().as_u16(), 400);
        let good = client
            .get(format!("{base}/?code=the-code&state=good-state"))
            .send()
            .await
            .unwrap();
        assert_eq!(good.status().as_u16(), 200);
        assert!(good
            .text()
            .await
            .unwrap()
            .contains("Sign-in response received"));
        assert_eq!(wait.await.unwrap().unwrap(), "the-code");
    }

    #[tokio::test]
    async fn loopback_listener_maps_access_denied_and_timeouts() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let wait = tokio::spawn(await_loopback_code(listener, "s", Duration::from_secs(5)));
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let response = client
            .get(format!(
                "http://127.0.0.1:{port}/?error=access_denied&error_description=%3Cscript%3E&state=s"
            ))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status().as_u16(), 200);
        let body = response.text().await.unwrap();
        assert!(
            !body.contains("<script>"),
            "query values must not be reflected: {body}"
        );
        let err = wait.await.unwrap().unwrap_err().to_string();
        assert!(err.contains("declined"), "{err}");

        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let err = await_loopback_code(listener, "s", Duration::from_millis(80))
            .await
            .unwrap_err()
            .to_string();
        assert!(err.contains("timed out"), "{err}");
    }

    #[tokio::test]
    async fn switch_client_id_uses_live_endpoints_scope_and_raw_rps_ticket() {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Db::open(&dir.path().join("db.sqlite")).unwrap());
        let http = HttpClient::new(db).unwrap();
        let server = MockServer::start().await;
        let auth =
            MicrosoftAuth::new(http, SWITCH_CLIENT_ID).with_base(&format!("{}/ms", server.uri()));
        assert!(auth.is_switch_client());
        assert!(!auth.supports_browser_login());
        assert!(matches!(
            auth.authorize_url("http://localhost:1", "c", "s"),
            Err(Error::Unsupported(_))
        ));

        Mock::given(method("POST"))
            .and(path("/ms/oauth20_connect.srf"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "device_code": "live-device", "user_code": "LIVE-CODE",
                "verification_uri": "https://www.microsoft.com/link",
                "expires_in": 900, "interval": 5
            })))
            .mount(&server)
            .await;
        let code = auth.start_device_code().await.unwrap();
        assert_eq!(code.user_code, "LIVE-CODE");
        assert_eq!(code.interval, 5);

        Mock::given(method("POST"))
            .and(path("/ms/oauth20_token.srf"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "access_token": "live-access", "refresh_token": "live-refresh", "expires_in": 3600
            })))
            .mount(&server)
            .await;
        let refreshed = auth.refresh_token("old-live-refresh").await.unwrap();
        assert_eq!(refreshed.access_token.as_deref(), Some("live-access"));

        Mock::given(method("POST"))
            .and(path("/ms/user/authenticate"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "Token": "xbl", "DisplayClaims": {"xui": [{"uhs": "hash"}]}
            })))
            .mount(&server)
            .await;
        let xbl = auth.xbox_user_token("live-access").await.unwrap();
        assert_eq!(xbl.token, "xbl");

        let requests = server.received_requests().await.unwrap();
        let connect = requests
            .iter()
            .find(|r| r.url.path() == "/ms/oauth20_connect.srf")
            .unwrap();
        let connect_body = String::from_utf8_lossy(&connect.body);
        assert!(
            connect_body.contains("client_id=00000000441cc96b"),
            "{connect_body}"
        );
        assert!(
            connect_body.contains("response_type=device_code"),
            "{connect_body}"
        );
        assert!(
            connect_body.contains("scope=service%3A%3Auser.auth.xboxlive.com%3A%3AMBI_SSL"),
            "{connect_body}"
        );
        let token = requests
            .iter()
            .find(|r| r.url.path() == "/ms/oauth20_token.srf")
            .unwrap();
        let token_body = String::from_utf8_lossy(&token.body);
        assert!(
            token_body.contains("scope=service%3A%3Auser.auth.xboxlive.com%3A%3AMBI_SSL"),
            "{token_body}"
        );
        assert!(!token_body.contains("XboxLive.signin"), "{token_body}");
        let xbl_req = requests
            .iter()
            .find(|r| r.url.path() == "/ms/user/authenticate")
            .unwrap();
        let xbl_json: Value = serde_json::from_slice(&xbl_req.body).unwrap();
        assert_eq!(
            xbl_json["Properties"]["RpsTicket"].as_str(),
            Some("live-access"),
            "the legacy Live Connect token must not get the d= prefix"
        );
    }

    #[test]
    fn offline_uuid_matches_java_name_uuid_from_bytes() {
        // Known reference value for "OfflinePlayer:Notch" (v3, MD5).
        assert_eq!(
            offline_uuid("Notch"),
            "b50ad385-829d-3141-a216-7e7d7539ba7f"
        );
        // Stable and version/variant bits are set.
        let id = offline_uuid("Player");
        assert_eq!(id, offline_uuid("Player"));
        assert_eq!(id.as_bytes()[14], b'3');
        assert!(matches!(id.as_bytes()[19], b'8' | b'9' | b'a' | b'b'));
        assert_ne!(offline_uuid("player"), id);
    }
}
