use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use reqwest::StatusCode;
use serde::de::DeserializeOwned;

use crate::db::Db;
use crate::model::now_millis;
use crate::{Error, Result};

pub const USER_AGENT: &str = concat!(
    "VerdantLauncher/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/verdant-launcher/verdant; launcher)"
);

#[derive(Debug, Clone)]
pub struct CachedResponse {
    pub body: Bytes,
    /// Served from SQLite without any network request (fresh cache hit).
    pub from_cache: bool,
    /// Network request was made and the server answered 304.
    pub revalidated: bool,
    pub content_type: Option<String>,
}

#[derive(Debug, Clone)]
struct CacheRow {
    etag: Option<String>,
    last_modified: Option<String>,
    content_type: Option<String>,
    body: Vec<u8>,
    expires_at: Option<i64>,
}

/// Shared HTTP client. Constructed once and cloned cheaply (the inner reqwest
/// client owns the connection pool). Public GET responses are cached in SQLite
/// using ETag / Last-Modified and Cache-Control freshness.
#[derive(Clone)]
pub struct HttpClient {
    client: reqwest::Client,
    db: Arc<Db>,
}

impl HttpClient {
    pub fn new(db: Arc<Db>) -> Result<Self> {
        let client = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .connect_timeout(Duration::from_secs(15))
            .pool_idle_timeout(Duration::from_secs(30))
            .pool_max_idle_per_host(16)
            .build()?;
        Ok(Self { client, db })
    }

    pub fn raw(&self) -> &reqwest::Client {
        &self.client
    }

    pub fn db(&self) -> &Arc<Db> {
        &self.db
    }

    fn headers_map(headers: &[(&str, &str)]) -> Result<HeaderMap> {
        let mut map = HeaderMap::new();
        for (name, value) in headers {
            let name = HeaderName::from_bytes(name.as_bytes())
                .map_err(|e| Error::invalid(format!("bad header name {name}: {e}")))?;
            let value = HeaderValue::from_str(value)
                .map_err(|e| Error::invalid(format!("bad header value for {name}: {e}")))?;
            map.insert(name, value);
        }
        Ok(map)
    }

    async fn load_cache(&self, url: &str) -> Result<Option<CacheRow>> {
        let url = url.to_string();
        self.db
            .call(move |conn| {
                use rusqlite::OptionalExtension;
                let row = conn
                    .query_row(
                        "SELECT etag, last_modified, content_type, body, expires_at FROM http_cache WHERE url=?1",
                        [&url],
                        |row| {
                            Ok(CacheRow {
                                etag: row.get(0)?,
                                last_modified: row.get(1)?,
                                content_type: row.get(2)?,
                                body: row.get(3)?,
                                expires_at: row.get(4)?,
                            })
                        },
                    )
                    .optional()?;
                Ok(row)
            })
            .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn store_cache(
        &self,
        url: &str,
        etag: Option<&str>,
        last_modified: Option<&str>,
        content_type: Option<&str>,
        body: &[u8],
        expires_at: Option<i64>,
    ) -> Result<()> {
        let url = url.to_string();
        let etag = etag.map(str::to_string);
        let last_modified = last_modified.map(str::to_string);
        let content_type = content_type.map(str::to_string);
        let body = body.to_vec();
        let fetched_at = now_millis();
        self.db
            .call(move |conn| {
                conn.execute(
                    "INSERT INTO http_cache(url, etag, last_modified, content_type, body, fetched_at, expires_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                     ON CONFLICT(url) DO UPDATE SET
                        etag=excluded.etag, last_modified=excluded.last_modified,
                        content_type=excluded.content_type, body=excluded.body,
                        fetched_at=excluded.fetched_at, expires_at=excluded.expires_at",
                    rusqlite::params![url, etag, last_modified, content_type, body, fetched_at, expires_at],
                )?;
                Ok(())
            })
            .await
    }

    async fn refresh_cache_meta(&self, url: &str, expires_at: Option<i64>) -> Result<()> {
        let url = url.to_string();
        let now = now_millis();
        self.db
            .call(move |conn| {
                conn.execute(
                    "UPDATE http_cache SET fetched_at=?2, expires_at=?3 WHERE url=?1",
                    rusqlite::params![url, now, expires_at],
                )?;
                Ok(())
            })
            .await
    }

    fn expiry_from_headers(headers: &HeaderMap, now: i64) -> Option<i64> {
        let cache_control = headers.get(reqwest::header::CACHE_CONTROL)?.to_str().ok()?;
        let mut max_age: Option<i64> = None;
        for directive in cache_control.split(',') {
            let directive = directive.trim().to_ascii_lowercase();
            if directive == "no-store" || directive == "no-cache" {
                return None;
            }
            if let Some(value) = directive.strip_prefix("max-age=") {
                max_age = value.trim_matches('"').parse::<i64>().ok();
            }
            if let Some(value) = directive.strip_prefix("s-maxage=") {
                max_age = value.trim_matches('"').parse::<i64>().ok();
            }
        }
        max_age.map(|seconds| now + seconds.clamp(0, 86_400) * 1000)
    }

    /// Fetches a public resource through the ETag cache.
    ///
    /// Requests carrying an `Authorization` header always bypass the cache so
    /// account-specific responses can never leak into shared cache entries.
    pub async fn get_cached(&self, url: &str, headers: &[(&str, &str)]) -> Result<CachedResponse> {
        let private = headers
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("authorization"));
        let header_map = Self::headers_map(headers)?;
        let now = now_millis();
        let cached = if private {
            None
        } else {
            self.load_cache(url).await?
        };

        if let Some(row) = &cached {
            if row.expires_at.is_some_and(|exp| exp > now) {
                return Ok(CachedResponse {
                    body: Bytes::from(row.body.clone()),
                    from_cache: true,
                    revalidated: false,
                    content_type: row.content_type.clone(),
                });
            }
        }

        let mut conditional = header_map.clone();
        if let Some(row) = &cached {
            if let Some(etag) = &row.etag {
                if let Ok(value) = HeaderValue::from_str(etag) {
                    conditional.insert(reqwest::header::IF_NONE_MATCH, value);
                }
            }
            if let Some(modified) = &row.last_modified {
                if let Ok(value) = HeaderValue::from_str(modified) {
                    conditional.insert(reqwest::header::IF_MODIFIED_SINCE, value);
                }
            }
        }

        let mut attempt = 0u32;
        loop {
            attempt += 1;
            let response = self
                .client
                .get(url)
                .headers(conditional.clone())
                .send()
                .await;
            let response = match response {
                Ok(resp) => resp,
                Err(err) if attempt < 3 && (err.is_timeout() || err.is_connect()) => {
                    tokio::time::sleep(backoff(attempt)).await;
                    continue;
                }
                Err(err) => return Err(Error::http(format!("GET {url}: {err}"))),
            };
            let status = response.status();
            if (status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error()) && attempt < 3
            {
                tokio::time::sleep(retry_after(&response).unwrap_or_else(|| backoff(attempt)))
                    .await;
                continue;
            }
            if status == StatusCode::NOT_MODIFIED {
                let row = cached
                    .as_ref()
                    .ok_or_else(|| Error::http(format!("GET {url}: 304 without a cached body")))?;
                if !private {
                    let expires = Self::expiry_from_headers(response.headers(), now_millis());
                    self.refresh_cache_meta(url, expires).await?;
                }
                return Ok(CachedResponse {
                    body: Bytes::from(row.body.clone()),
                    from_cache: false,
                    revalidated: true,
                    content_type: row.content_type.clone(),
                });
            }
            if status == StatusCode::NOT_FOUND {
                return Err(Error::NotFound(format!("GET {url} returned 404")));
            }
            if !status.is_success() {
                return Err(Error::http(format!(
                    "GET {url} returned HTTP {}",
                    status.as_u16()
                )));
            }
            let etag = header_string(response.headers(), reqwest::header::ETAG);
            let last_modified = header_string(response.headers(), reqwest::header::LAST_MODIFIED);
            let content_type = header_string(response.headers(), reqwest::header::CONTENT_TYPE);
            let expires = Self::expiry_from_headers(response.headers(), now_millis());
            let body = response.bytes().await?;
            if !private {
                self.store_cache(
                    url,
                    etag.as_deref(),
                    last_modified.as_deref(),
                    content_type.as_deref(),
                    &body,
                    expires,
                )
                .await?;
            }
            return Ok(CachedResponse {
                body,
                from_cache: false,
                revalidated: false,
                content_type,
            });
        }
    }

    pub async fn get_json<T: DeserializeOwned>(
        &self,
        url: &str,
        headers: &[(&str, &str)],
    ) -> Result<T> {
        let response = self.get_cached(url, headers).await?;
        serde_json::from_slice(&response.body)
            .map_err(|e| Error::invalid(format!("invalid JSON from {url}: {e}")))
    }

    /// Sends a request that should not touch the public cache (POST/PUT, etc.).
    pub async fn send_checked(
        &self,
        request: reqwest::RequestBuilder,
    ) -> Result<reqwest::Response> {
        let response = request.send().await?;
        let status = response.status();
        if status.is_success() {
            Ok(response)
        } else {
            Err(Error::http(format!(
                "request failed with HTTP {}",
                status.as_u16()
            )))
        }
    }
}

fn header_string(headers: &HeaderMap, name: reqwest::header::HeaderName) -> Option<String> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string)
}

fn backoff(attempt: u32) -> Duration {
    let base = 250u64.saturating_mul(1 << attempt.min(4));
    let jitter = now_millis().unsigned_abs() % 200;
    Duration::from_millis(base + jitter)
}

fn retry_after(response: &reqwest::Response) -> Option<Duration> {
    response
        .headers()
        .get(reqwest::header::RETRY_AFTER)?
        .to_str()
        .ok()?
        .trim()
        .parse::<u64>()
        .ok()
        .map(|secs| Duration::from_secs(secs.min(300)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    async fn client() -> (tempfile::TempDir, HttpClient) {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Db::open(&dir.path().join("test.db")).unwrap());
        (dir, HttpClient::new(db).unwrap())
    }

    #[tokio::test]
    async fn revalidates_with_etag_and_reuses_body_on_304() {
        let (_dir, client) = client().await;
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/data"))
            .and(header("if-none-match", "\"v1\""))
            .respond_with(ResponseTemplate::new(304))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/data"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("etag", "\"v1\"")
                    .insert_header("cache-control", "no-cache")
                    .set_body_string("payload-v1"),
            )
            .expect(1)
            .mount(&server)
            .await;

        let url = format!("{}/data", server.uri());
        let first = client.get_cached(&url, &[]).await.unwrap();
        assert_eq!(first.body.as_ref(), b"payload-v1");
        assert!(!first.from_cache && !first.revalidated);

        let second = client.get_cached(&url, &[]).await.unwrap();
        assert_eq!(second.body.as_ref(), b"payload-v1");
        assert!(second.revalidated);
    }

    #[tokio::test]
    async fn respects_cache_control_max_age_without_network() {
        let (_dir, client) = client().await;
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/fresh"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("etag", "\"v1\"")
                    .insert_header("cache-control", "public, max-age=3600")
                    .set_body_string("cached"),
            )
            .expect(1)
            .mount(&server)
            .await;
        let url = format!("{}/fresh", server.uri());
        client.get_cached(&url, &[]).await.unwrap();
        let second = client.get_cached(&url, &[]).await.unwrap();
        assert!(second.from_cache);
        assert_eq!(second.body.as_ref(), b"cached");
    }

    #[tokio::test]
    async fn authorization_requests_bypass_cache() {
        let (_dir, client) = client().await;
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/me"))
            .respond_with(ResponseTemplate::new(200).set_body_string("secret"))
            .expect(2)
            .mount(&server)
            .await;
        let url = format!("{}/me", server.uri());
        client
            .get_cached(&url, &[("Authorization", "Bearer a")])
            .await
            .unwrap();
        client
            .get_cached(&url, &[("Authorization", "Bearer b")])
            .await
            .unwrap();
        let cached = client.load_cache(&url).await.unwrap();
        assert!(cached.is_none());
    }

    #[tokio::test]
    async fn not_found_is_reported_as_not_found() {
        let (_dir, client) = client().await;
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/missing"))
            .respond_with(ResponseTemplate::new(404))
            .mount(&server)
            .await;
        let err = client
            .get_cached(&format!("{}/missing", server.uri()), &[])
            .await
            .unwrap_err();
        assert!(matches!(err, Error::NotFound(_)));
    }

    #[tokio::test]
    async fn parses_json_and_retries_transient_500() {
        let (_dir, client) = client().await;
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/flaky"))
            .respond_with(ResponseTemplate::new(500))
            .up_to_n_times(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/flaky"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"ok": true})))
            .mount(&server)
            .await;
        let value: serde_json::Value = client
            .get_json(&format!("{}/flaky", server.uri()), &[])
            .await
            .unwrap();
        assert_eq!(value["ok"], true);
    }
}
