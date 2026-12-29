use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use futures_util::StreamExt;
use reqwest::header::{ACCEPT_ENCODING, CONTENT_RANGE, RANGE};
use serde::{Deserialize, Serialize};
use tokio::io::AsyncWriteExt;
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

use crate::hash::{sha1_file, sha512_file};
use crate::{Error, Result};

pub fn cas_blob_path(cas_dir: &Path, sha512_hex: &str) -> PathBuf {
    let lower = sha512_hex.to_ascii_lowercase();
    cas_dir
        .join(&lower[..2])
        .join(&lower[2..4])
        .join(format!("{lower}.blob"))
}

/// Content-addressed store for immutable artifacts (libraries, assets, jars,
/// mods). Files are named by SHA-512 and marked read-only; instances receive
/// hardlinks (or copies across volumes).
#[derive(Debug, Clone)]
pub struct ContentStore {
    root: PathBuf,
}

impl ContentStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn blob_path(&self, sha512_hex: &str) -> PathBuf {
        cas_blob_path(&self.root, sha512_hex)
    }

    pub fn has(&self, sha512_hex: &str) -> bool {
        self.blob_path(sha512_hex).is_file()
    }

    /// Inserts a file into the store. Returns its SHA-512. If an identical blob
    /// already exists the incoming file is removed.
    pub async fn insert_file(&self, file: &Path, verify_sha512: Option<&str>) -> Result<String> {
        let file = file.to_path_buf();
        let verify = verify_sha512.map(str::to_ascii_lowercase);
        let root = self.root.clone();
        tokio::task::spawn_blocking(move || insert_file_blocking(&root, &file, verify.as_deref()))
            .await?
    }

    pub async fn insert_bytes(&self, bytes: &[u8]) -> Result<String> {
        let root = self.root.clone();
        let bytes = bytes.to_vec();
        tokio::task::spawn_blocking(move || {
            let digest = crate::hash::sha512_hex(&bytes);
            let store = Self::new(&root);
            let target = store.blob_path(&digest);
            if !target.is_file() {
                if let Some(parent) = target.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                crate::fsutil::write_atomic(&target, &bytes)?;
                make_readonly(&target)?;
            }
            Ok(digest)
        })
        .await?
    }

    /// Materializes a blob at `dest` as a hardlink when the file system allows
    /// it, otherwise copies the bytes. Existing destinations are replaced.
    pub async fn materialize(&self, sha512_hex: &str, dest: &Path) -> Result<()> {
        let blob = self.blob_path(sha512_hex);
        let dest = dest.to_path_buf();
        tokio::task::spawn_blocking(move || link_or_copy(&blob, &dest)).await?
    }
}

fn insert_file_blocking(root: &Path, file: &Path, verify: Option<&str>) -> Result<String> {
    let digest = crate::hash::sha512_file_blocking(file)?;
    if let Some(expected) = verify {
        if !digest.eq_ignore_ascii_case(expected) {
            return Err(Error::Integrity(format!(
                "sha512 mismatch: expected {expected}, got {digest}"
            )));
        }
    }
    let store = ContentStore::new(root);
    let target = store.blob_path(&digest);
    if target.is_file() {
        // Trust but verify: instance files are hardlinks to this blob, so
        // corrupting one in place also corrupts the shared blob. Only keep an
        // existing target whose bytes still hash to its name; otherwise
        // replace it with the freshly verified file.
        let existing_ok = crate::hash::sha512_file_blocking(&target)
            .map(|actual| actual.eq_ignore_ascii_case(&digest))
            .unwrap_or(false);
        if existing_ok {
            let _ = std::fs::remove_file(file);
            return Ok(digest);
        }
        let _ = make_writable(&target);
        let _ = std::fs::remove_file(&target);
    }
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)?;
    }
    make_readonly(file)?;
    match std::fs::rename(file, &target) {
        Ok(()) => Ok(digest),
        Err(_) => {
            std::fs::copy(file, &target)?;
            make_readonly(&target)?;
            let _ = std::fs::remove_file(file);
            Ok(digest)
        }
    }
}

fn link_or_copy(src: &Path, dst: &Path) -> Result<()> {
    if !src.is_file() {
        return Err(Error::NotFound(format!(
            "CAS blob {} is missing",
            src.display()
        )));
    }
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if dst.exists() {
        // The read-only attribute is shared by all hardlinks; clear it, drop
        // this link, then restore it after relinking. The blob itself is never
        // deleted here.
        let _ = make_writable(dst);
        std::fs::remove_file(dst)?;
    }
    match std::fs::hard_link(src, dst) {
        Ok(()) => {
            make_readonly(dst)?;
            Ok(())
        }
        Err(_) => {
            std::fs::copy(src, dst)?;
            make_readonly(dst)?;
            Ok(())
        }
    }
}

fn make_readonly(path: &Path) -> Result<()> {
    let mut perms = std::fs::metadata(path)?.permissions();
    perms.set_readonly(true);
    std::fs::set_permissions(path, perms)?;
    Ok(())
}

fn make_writable(path: &Path) -> Result<()> {
    let mut perms = std::fs::metadata(path)?.permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    perms.set_readonly(false);
    std::fs::set_permissions(path, perms)?;
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadSpec {
    pub url: String,
    /// Destination path. The file is written to `<dest>.part` and renamed on success.
    pub dest: PathBuf,
    pub sha1: Option<String>,
    pub sha512: Option<String>,
    pub size: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct JobProgress {
    pub current: u64,
    pub total: Option<u64>,
}

/// Bounded download queue: global semaphore + per-host semaphore, resumable
/// `.part` files with `Range`, retries with backoff and mandatory integrity
/// verification when hashes are known.
pub struct Downloader {
    client: reqwest::Client,
    global: Arc<Semaphore>,
    host_semaphores: Arc<Mutex<HashMap<String, Arc<Semaphore>>>>,
    per_host_limit: usize,
    max_retries: u32,
}

impl Clone for Downloader {
    fn clone(&self) -> Self {
        Self {
            client: self.client.clone(),
            global: self.global.clone(),
            host_semaphores: self.host_semaphores.clone(),
            per_host_limit: self.per_host_limit,
            max_retries: self.max_retries,
        }
    }
}

impl Downloader {
    pub fn new(client: reqwest::Client, max_concurrent: usize, per_host_limit: usize) -> Self {
        Self {
            client,
            global: Arc::new(Semaphore::new(max_concurrent.max(1))),
            host_semaphores: Arc::new(Mutex::new(HashMap::new())),
            per_host_limit: per_host_limit.max(1),
            max_retries: 3,
        }
    }

    pub fn with_retries(mut self, retries: u32) -> Self {
        self.max_retries = retries;
        self
    }

    pub async fn download(
        &self,
        spec: &DownloadSpec,
        cancel: &CancellationToken,
        progress: impl FnMut(u64, Option<u64>) + Send,
    ) -> Result<()> {
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        if spec.dest.is_file() && self.verify_existing(spec).await? {
            return Ok(());
        }
        let _permit = self
            .global
            .acquire()
            .await
            .map_err(|_| Error::other("download semaphore closed"))?;
        let host = url::Url::parse(&spec.url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_string))
            .unwrap_or_else(|| "unknown".into());
        let host_sem = self.host_semaphore(&host);
        let _host_permit = host_sem
            .acquire()
            .await
            .map_err(|_| Error::other("host semaphore closed"))?;
        self.download_inner(spec, cancel, progress).await
    }

    fn host_semaphore(&self, host: &str) -> Arc<Semaphore> {
        let mut map = self.host_semaphores.lock().expect("host semaphores");
        map.entry(host.to_string())
            .or_insert_with(|| Arc::new(Semaphore::new(self.per_host_limit)))
            .clone()
    }

    async fn verify_existing(&self, spec: &DownloadSpec) -> Result<bool> {
        if let Some(expected) = &spec.sha512 {
            if sha512_file(&spec.dest)
                .await?
                .eq_ignore_ascii_case(expected)
            {
                return Ok(true);
            }
            return Ok(false);
        }
        if let Some(expected) = &spec.sha1 {
            if sha1_file(&spec.dest).await?.eq_ignore_ascii_case(expected) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    async fn download_inner(
        &self,
        spec: &DownloadSpec,
        cancel: &CancellationToken,
        mut progress: impl FnMut(u64, Option<u64>) + Send,
    ) -> Result<()> {
        let part = part_path(&spec.dest);
        if let Some(parent) = part.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        let mut last_error = Error::other("download did not start");
        for attempt in 0..=self.max_retries {
            if cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            match self.download_once(spec, &part, cancel, &mut progress).await {
                Ok(()) => {
                    if let Err(err) = self.verify_part(spec, &part).await {
                        let _ = tokio::fs::remove_file(&part).await;
                        last_error = err;
                        continue;
                    }
                    replace_dest(&part, &spec.dest)?;
                    return Ok(());
                }
                Err(Error::Cancelled) => return Err(Error::Cancelled),
                Err(Error::Integrity(msg)) => {
                    let _ = tokio::fs::remove_file(&part).await;
                    last_error = Error::Integrity(msg);
                }
                Err(err) => {
                    last_error = err;
                    if attempt < self.max_retries {
                        tokio::time::sleep(std::time::Duration::from_millis(200 * (1 << attempt)))
                            .await;
                    }
                }
            }
        }
        Err(last_error)
    }

    async fn verify_part(&self, spec: &DownloadSpec, part: &Path) -> Result<()> {
        if let Some(size) = spec.size {
            let actual = tokio::fs::metadata(part).await?.len();
            if actual != size {
                return Err(Error::Integrity(format!(
                    "size mismatch for {}: expected {size}, got {actual}",
                    spec.url
                )));
            }
        }
        if let Some(expected) = &spec.sha512 {
            let actual = sha512_file(part).await?;
            if !actual.eq_ignore_ascii_case(expected) {
                return Err(Error::Integrity(format!(
                    "sha512 mismatch for {}: expected {expected}, got {actual}",
                    spec.url
                )));
            }
        } else if let Some(expected) = &spec.sha1 {
            let actual = sha1_file(part).await?;
            if !actual.eq_ignore_ascii_case(expected) {
                return Err(Error::Integrity(format!(
                    "sha1 mismatch for {}: expected {expected}, got {actual}",
                    spec.url
                )));
            }
        }
        Ok(())
    }

    async fn download_once(
        &self,
        spec: &DownloadSpec,
        part: &Path,
        cancel: &CancellationToken,
        progress: &mut (impl FnMut(u64, Option<u64>) + Send),
    ) -> Result<()> {
        let existing = tokio::fs::metadata(part)
            .await
            .map(|m| m.len())
            .unwrap_or(0);
        let mut request = self
            .client
            .get(&spec.url)
            .header(ACCEPT_ENCODING, "identity");
        if existing > 0 {
            request = request.header(RANGE, format!("bytes={existing}-"));
        }
        let response = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(Error::Cancelled),
            resp = request.send() => resp?,
        };
        let status = response.status();
        if status == reqwest::StatusCode::RANGE_NOT_SATISFIABLE && existing > 0 {
            let _ = tokio::fs::remove_file(part).await;
            return Err(Error::http("range not satisfiable, restarting download"));
        }
        if !status.is_success() {
            return Err(Error::http(format!(
                "GET {} returned HTTP {}",
                spec.url,
                status.as_u16()
            )));
        }
        let (mut file, already) = if status == reqwest::StatusCode::PARTIAL_CONTENT && existing > 0
        {
            let start = content_range_start(&response)
                .ok_or_else(|| Error::http("206 response without Content-Range"))?;
            if start != existing {
                return Err(Error::http(format!(
                    "server resumed at {start}, expected {existing}"
                )));
            }
            (
                tokio::fs::OpenOptions::new()
                    .append(true)
                    .open(part)
                    .await?,
                existing,
            )
        } else {
            (tokio::fs::File::create(part).await?, 0)
        };
        let total = if already > 0 && status == reqwest::StatusCode::PARTIAL_CONTENT {
            response.content_length().map(|len| len + already)
        } else {
            response.content_length().or(spec.size)
        };
        let mut current = already;
        let mut stream = response.bytes_stream();
        let mut last_emit = std::time::Instant::now();
        while let Some(chunk) = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(Error::Cancelled),
            chunk = stream.next() => chunk,
        } {
            let chunk = chunk?;
            file.write_all(&chunk).await?;
            current += chunk.len() as u64;
            if last_emit.elapsed() >= std::time::Duration::from_millis(100) {
                progress(current, total);
                last_emit = std::time::Instant::now();
            }
        }
        file.flush().await?;
        file.sync_all().await?;
        progress(current, total.or(Some(current)));
        Ok(())
    }
}

fn content_range_start(response: &reqwest::Response) -> Option<u64> {
    let value = response.headers().get(CONTENT_RANGE)?.to_str().ok()?;
    let range = value.trim().strip_prefix("bytes ")?;
    let (start, _) = range.split_once('-')?;
    start.parse().ok()
}

pub fn part_path(dest: &Path) -> PathBuf {
    let mut file_name = dest
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    file_name.push(".part");
    dest.with_file_name(file_name)
}

fn replace_dest(src: &Path, dst: &Path) -> Result<()> {
    if dst.exists() {
        let _ = make_writable(dst);
        std::fs::remove_file(dst)?;
    }
    match std::fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(err) => {
            std::fs::copy(src, dst)?;
            let _ = std::fs::remove_file(src);
            let _ = err;
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn make_downloader(dir: &Path, concurrency: usize) -> Downloader {
        let _ = dir;
        let client = reqwest::Client::builder().build().unwrap();
        Downloader::new(client, concurrency, concurrency)
    }

    #[tokio::test]
    async fn downloads_and_verifies() {
        let dir = tempfile::tempdir().unwrap();
        let downloader = make_downloader(dir.path(), 2);
        let server = MockServer::start().await;
        let body = b"hello minecraft launcher";
        Mock::given(method("GET"))
            .and(path("/file"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(body.to_vec()))
            .mount(&server)
            .await;
        let dest = dir.path().join("out/file.jar");
        let spec = DownloadSpec {
            url: format!("{}/file", server.uri()),
            dest: dest.clone(),
            sha1: Some(crate::hash::sha1_hex(body)),
            sha512: Some(crate::hash::sha512_hex(body)),
            size: Some(body.len() as u64),
        };
        downloader
            .download(&spec, &CancellationToken::new(), |_, _| {})
            .await
            .unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), body);
        assert!(!part_path(&dest).exists());
    }

    #[tokio::test]
    async fn resumes_from_existing_part_with_range() {
        let dir = tempfile::tempdir().unwrap();
        let downloader = make_downloader(dir.path(), 2);
        let server = MockServer::start().await;
        let body = b"0123456789abcdef";
        let split = 8usize;
        Mock::given(method("GET"))
            .and(path("/file"))
            .and(header("range", format!("bytes={split}-").as_str()))
            .respond_with(
                ResponseTemplate::new(206)
                    .insert_header(
                        "content-range",
                        format!("bytes {split}-{}/{}", body.len() - 1, body.len()).as_str(),
                    )
                    .set_body_bytes(body[split..].to_vec()),
            )
            .expect(1)
            .mount(&server)
            .await;
        let dest = dir.path().join("file.bin");
        std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
        std::fs::write(part_path(&dest), &body[..split]).unwrap();
        let spec = DownloadSpec {
            url: format!("{}/file", server.uri()),
            dest: dest.clone(),
            sha1: Some(crate::hash::sha1_hex(body)),
            sha512: Some(crate::hash::sha512_hex(body)),
            size: Some(body.len() as u64),
        };
        downloader
            .download(&spec, &CancellationToken::new(), |_, _| {})
            .await
            .unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), body);
    }

    #[tokio::test]
    async fn replaces_corrupted_partial_with_full_download() {
        let dir = tempfile::tempdir().unwrap();
        let downloader = make_downloader(dir.path(), 2);
        let server = MockServer::start().await;
        let body = b"complete body bytes that is long";
        Mock::given(method("GET"))
            .and(path("/file"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(body.to_vec()))
            .mount(&server)
            .await;
        let dest = dir.path().join("file.bin");
        std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
        std::fs::write(part_path(&dest), &body[..5]).unwrap();
        let spec = DownloadSpec {
            url: format!("{}/file", server.uri()),
            dest: dest.clone(),
            sha1: Some(crate::hash::sha1_hex(body)),
            sha512: None,
            size: Some(body.len() as u64),
        };
        // Server ignores Range (answers 200), so bytes are replaced, verified, then renamed.
        downloader
            .download(&spec, &CancellationToken::new(), |_, _| {})
            .await
            .unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), body);
    }

    #[tokio::test]
    async fn hash_mismatch_fails_and_leaves_no_dest() {
        let dir = tempfile::tempdir().unwrap();
        let downloader = make_downloader(dir.path(), 2).with_retries(0);
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/file"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(b"tampered".to_vec()))
            .mount(&server)
            .await;
        let dest = dir.path().join("file.bin");
        let spec = DownloadSpec {
            url: format!("{}/file", server.uri()),
            dest: dest.clone(),
            sha1: Some("0".repeat(40)),
            sha512: None,
            size: None,
        };
        let err = downloader
            .download(&spec, &CancellationToken::new(), |_, _| {})
            .await
            .unwrap_err();
        assert!(matches!(err, Error::Integrity(_)));
        assert!(!dest.exists());
        assert!(!part_path(&dest).exists());
    }

    #[tokio::test]
    async fn cancellation_stops_download_quickly() {
        let dir = tempfile::tempdir().unwrap();
        let downloader = make_downloader(dir.path(), 2);
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/slow"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_delay(std::time::Duration::from_secs(30))
                    .set_body_bytes(b"later".to_vec()),
            )
            .mount(&server)
            .await;
        let dest = dir.path().join("slow.bin");
        let spec = DownloadSpec {
            url: format!("{}/slow", server.uri()),
            dest: dest.clone(),
            sha1: None,
            sha512: None,
            size: None,
        };
        let cancel = CancellationToken::new();
        let cancel2 = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(150)).await;
            cancel2.cancel();
        });
        let started = std::time::Instant::now();
        let err = downloader
            .download(&spec, &cancel, |_, _| {})
            .await
            .unwrap_err();
        assert!(matches!(err, Error::Cancelled));
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
        assert!(!dest.exists());
    }

    #[tokio::test]
    async fn global_semaphore_limits_concurrency() {
        let dir = tempfile::tempdir().unwrap();
        let downloader = make_downloader(dir.path(), 2);
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_delay(std::time::Duration::from_millis(250))
                    .set_body_bytes(b"x".to_vec()),
            )
            .mount(&server)
            .await;
        let started = std::time::Instant::now();
        let mut handles = Vec::new();
        for i in 0..4 {
            let downloader = downloader.clone();
            let url = format!("{}/f{i}", server.uri());
            let dest = dir.path().join(format!("f{i}"));
            handles.push(tokio::spawn(async move {
                let spec = DownloadSpec {
                    url,
                    dest,
                    sha1: None,
                    sha512: None,
                    size: None,
                };
                downloader
                    .download(&spec, &CancellationToken::new(), |_, _| {})
                    .await
            }));
        }
        for h in handles {
            h.await.unwrap().unwrap();
        }
        // 4 downloads, 2 at a time, each >=250ms: at least ~500ms total.
        assert!(started.elapsed() >= std::time::Duration::from_millis(430));
    }

    #[tokio::test]
    async fn content_store_deduplicates_and_materializes() {
        let dir = tempfile::tempdir().unwrap();
        let store = ContentStore::new(dir.path().join("cas"));
        let source = dir.path().join("source.bin");
        std::fs::write(&source, b"blob-data").unwrap();
        let hash = store.insert_file(&source, None).await.unwrap();
        assert!(store.has(&hash));
        assert!(!source.exists());

        // Inserting the same content again deduplicates.
        let source2 = dir.path().join("source2.bin");
        std::fs::write(&source2, b"blob-data").unwrap();
        let hash2 = store.insert_file(&source2, Some(&hash)).await.unwrap();
        assert_eq!(hash, hash2);

        let dest = dir.path().join("instance/mods/mod.jar");
        store.materialize(&hash, &dest).await.unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"blob-data");
        assert!(store.has(&hash));

        // Re-materializing replaces an existing read-only link safely.
        store.materialize(&hash, &dest).await.unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"blob-data");
        assert!(store.has(&hash));
    }

    #[tokio::test]
    async fn content_store_rejects_wrong_hash() {
        let dir = tempfile::tempdir().unwrap();
        let store = ContentStore::new(dir.path().join("cas"));
        let source = dir.path().join("source.bin");
        std::fs::write(&source, b"blob-data").unwrap();
        let err = store
            .insert_file(&source, Some(&"0".repeat(128)))
            .await
            .unwrap_err();
        assert!(matches!(err, Error::Integrity(_)));
        assert!(!store.has(&"0".repeat(128)));
    }
}
