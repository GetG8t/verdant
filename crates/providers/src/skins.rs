use std::io::Cursor;
use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use verdant_core::config::Paths;
use verdant_core::db::Db;
use verdant_core::fsutil::write_atomic;
use verdant_core::hash::sha256_hex;
use verdant_core::model::{now_millis, parse_skin_tags, SkinRecord, SkinTag, SKIN_TAG_COLORS};
use verdant_core::net::HttpClient;
use verdant_core::{Error, Result};

pub const MAX_SKIN_BYTES: usize = 1024 * 1024; // 1 MiB is far above any valid 64x64 PNG
pub const SKIN_VARIANT_CLASSIC: &str = "classic";
pub const SKIN_VARIANT_SLIM: &str = "slim";
const SKIN_SELECT: &str =
    "SELECT id, name, variant, hash, filename, created_at, tags_json FROM skins";

fn skin_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<SkinRecord> {
    let tags_json: String = row.get(6)?;
    let tags = parse_skin_tags(&tags_json);
    Ok(SkinRecord {
        id: row.get(0)?,
        name: row.get(1)?,
        variant: row.get(2)?,
        hash: row.get(3)?,
        filename: row.get(4)?,
        created_at: row.get(5)?,
        tags,
    })
}

fn normalize_tags(tags: &[SkinTag]) -> Result<Vec<SkinTag>> {
    let mut normalized: Vec<SkinTag> = Vec::new();
    for raw in tags {
        let name = raw.name.trim();
        if name.is_empty() {
            continue;
        }
        if name.chars().count() > 24 {
            return Err(Error::invalid("skin tags must be 1..=24 characters"));
        }
        if name.chars().any(|c| c.is_control()) {
            return Err(Error::invalid("skin tags contain control characters"));
        }
        if !SKIN_TAG_COLORS.contains(&raw.color.as_str()) {
            return Err(Error::invalid("skin tag color is not supported"));
        }
        if !normalized
            .iter()
            .any(|existing| existing.name.eq_ignore_ascii_case(name))
        {
            normalized.push(SkinTag {
                name: name.to_string(),
                color: raw.color.clone(),
            });
        }
    }
    if normalized.len() > 12 {
        return Err(Error::invalid("a skin can have at most 12 tags"));
    }
    Ok(normalized)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SkinInfo {
    pub width: u32,
    pub height: u32,
    pub legacy: bool,
    pub sha256: String,
    pub size: usize,
}

/// Decodes and validates a skin PNG in memory before anything is persisted.
///
/// Only 64x64 (modern) and 64x32 (legacy) skins are accepted. The PNG is fully
/// decoded to RGBA so truncated/corrupt payloads, absurd dimensions and files
/// with hidden extra frames fail here rather than in the 3D renderer.
pub fn validate_skin_png(bytes: &[u8]) -> Result<SkinInfo> {
    if bytes.len() > MAX_SKIN_BYTES {
        return Err(Error::invalid(format!(
            "skin file is too large ({} bytes, max {MAX_SKIN_BYTES})",
            bytes.len()
        )));
    }
    if bytes.len() < 8 || &bytes[..8] != b"\x89PNG\r\n\x1a\n" {
        return Err(Error::invalid("skin must be a PNG image"));
    }
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder
        .read_info()
        .map_err(|e| Error::invalid(format!("invalid PNG: {e}")))?;
    let info = reader.info();
    let (width, height) = (info.width, info.height);
    if !matches!((width, height), (64, 64) | (64, 32)) {
        return Err(Error::invalid(format!(
            "skin must be 64x64 or 64x32 pixels, got {width}x{height}"
        )));
    }
    let buffer_size = reader.output_buffer_size();
    let mut buffer = vec![0u8; buffer_size];
    let frame = reader
        .next_frame(&mut buffer)
        .map_err(|e| Error::invalid(format!("corrupt PNG data: {e}")))?;
    if frame.width != width || frame.height != height {
        return Err(Error::invalid(
            "PNG frame dimensions do not match the header",
        ));
    }
    Ok(SkinInfo {
        width,
        height,
        legacy: height == 32,
        sha256: sha256_hex(bytes),
        size: bytes.len(),
    })
}

/// Local skin library stored under `<root>/skins` with metadata in SQLite.
/// Imported files are copied into content-named files, so callers never control
/// filesystem paths directly.
#[derive(Clone)]
pub struct SkinStore {
    dir: PathBuf,
    db: Arc<Db>,
}

impl SkinStore {
    pub fn new(paths: &Paths, db: Arc<Db>) -> Self {
        Self {
            dir: paths.skins_dir.clone(),
            db,
        }
    }

    pub async fn list(&self) -> Result<Vec<SkinRecord>> {
        self.db
            .call(|conn| {
                let mut stmt = conn.prepare(&format!(
                    "{SKIN_SELECT} ORDER BY sort_order ASC, created_at DESC"
                ))?;
                let rows = stmt.query_map([], skin_from_row)?;
                let mut skins = Vec::new();
                for row in rows {
                    skins.push(row?);
                }
                Ok(skins)
            })
            .await
    }

    pub async fn import(&self, name: &str, bytes: &[u8], variant: &str) -> Result<SkinRecord> {
        let trimmed = name.trim();
        if trimmed.is_empty() || trimmed.chars().count() > 80 {
            return Err(Error::invalid("skin name must be 1..=80 characters"));
        }
        if trimmed.chars().any(|c| c.is_control()) {
            return Err(Error::invalid("skin name contains control characters"));
        }
        if !matches!(variant, SKIN_VARIANT_CLASSIC | SKIN_VARIANT_SLIM) {
            return Err(Error::invalid("skin variant must be 'classic' or 'slim'"));
        }
        let info = validate_skin_png(bytes)?;
        let record = SkinRecord {
            id: uuid::Uuid::new_v4().to_string(),
            name: trimmed.to_string(),
            variant: variant.to_string(),
            hash: info.sha256.clone(),
            filename: format!("{}.png", info.sha256),
            created_at: now_millis(),
            tags: Vec::new(),
        };
        let dir = self.dir.clone();
        let file_bytes = bytes.to_vec();
        let filename = record.filename.clone();
        tokio::task::spawn_blocking(move || {
            std::fs::create_dir_all(&dir)?;
            let target = dir.join(&filename);
            if !target.exists() {
                write_atomic(&target, &file_bytes)?;
            }
            Ok::<(), Error>(())
        })
        .await??;
        let record_for_db = record.clone();
        self.db
            .call(move |conn| {
                let sort_order: i64 = conn.query_row(
                    "SELECT COALESCE(MIN(sort_order), 1) - 1 FROM skins",
                    [],
                    |row| row.get(0),
                )?;
                let tags_json =
                    serde_json::to_string(&record_for_db.tags).unwrap_or_else(|_| "[]".into());
                conn.execute(
                    "INSERT INTO skins(id, name, variant, hash, filename, created_at, tags_json, sort_order) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    rusqlite::params![
                        record_for_db.id,
                        record_for_db.name,
                        record_for_db.variant,
                        record_for_db.hash,
                        record_for_db.filename,
                        record_for_db.created_at,
                        tags_json,
                        sort_order
                    ],
                )?;
                Ok(())
            })
            .await?;
        Ok(record)
    }

    pub async fn rename(&self, skin_id: &str, name: &str) -> Result<SkinRecord> {
        let trimmed = name.trim();
        if trimmed.is_empty() || trimmed.chars().count() > 80 {
            return Err(Error::invalid("skin name must be 1..=80 characters"));
        }
        if trimmed.chars().any(|c| c.is_control()) {
            return Err(Error::invalid("skin name contains control characters"));
        }
        let id = skin_id.to_string();
        let new_name = trimmed.to_string();
        let record = self
            .db
            .call(move |conn| {
                use rusqlite::OptionalExtension;
                let changed = conn.execute(
                    "UPDATE skins SET name=?2 WHERE id=?1",
                    rusqlite::params![id, new_name],
                )?;
                if changed == 0 {
                    return Ok(None);
                }
                Ok(conn
                    .query_row(&format!("{SKIN_SELECT} WHERE id=?1"), [&id], skin_from_row)
                    .optional()?)
            })
            .await?
            .ok_or_else(|| Error::NotFound(format!("skin {skin_id}")))?;
        Ok(record)
    }

    pub async fn set_variant(&self, skin_id: &str, variant: &str) -> Result<SkinRecord> {
        if !matches!(variant, SKIN_VARIANT_CLASSIC | SKIN_VARIANT_SLIM) {
            return Err(Error::invalid("skin variant must be 'classic' or 'slim'"));
        }
        let id = skin_id.to_string();
        let new_variant = variant.to_string();
        let record = self
            .db
            .call(move |conn| {
                use rusqlite::OptionalExtension;
                let changed = conn.execute(
                    "UPDATE skins SET variant=?2 WHERE id=?1",
                    rusqlite::params![id, new_variant],
                )?;
                if changed == 0 {
                    return Ok(None);
                }
                Ok(conn
                    .query_row(&format!("{SKIN_SELECT} WHERE id=?1"), [&id], skin_from_row)
                    .optional()?)
            })
            .await?
            .ok_or_else(|| Error::NotFound(format!("skin {skin_id}")))?;
        Ok(record)
    }

    pub async fn set_tags(&self, skin_id: &str, tags: &[SkinTag]) -> Result<SkinRecord> {
        let tags = normalize_tags(tags)?;
        let tags_json = serde_json::to_string(&tags)?;
        let id = skin_id.to_string();
        let record = self
            .db
            .call(move |conn| {
                use rusqlite::OptionalExtension;
                let changed = conn.execute(
                    "UPDATE skins SET tags_json=?2 WHERE id=?1",
                    rusqlite::params![id, tags_json],
                )?;
                if changed == 0 {
                    return Ok(None);
                }
                Ok(conn
                    .query_row(&format!("{SKIN_SELECT} WHERE id=?1"), [&id], skin_from_row)
                    .optional()?)
            })
            .await?
            .ok_or_else(|| Error::NotFound(format!("skin {skin_id}")))?;
        Ok(record)
    }

    pub async fn reorder(&self, ids: &[String]) -> Result<()> {
        let ids = ids.to_vec();
        self.db
            .call(move |conn| {
                let tx = conn.transaction()?;
                let existing: Vec<String> = {
                    let mut stmt = tx.prepare("SELECT id FROM skins")?;
                    let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
                    rows.collect::<rusqlite::Result<Vec<_>>>()?
                };
                let mut seen = std::collections::HashSet::new();
                if ids.len() != existing.len()
                    || ids.iter().any(|id| !seen.insert(id))
                    || ids.iter().any(|id| !existing.contains(id))
                {
                    return Err(Error::invalid(
                        "skin order did not match the saved wardrobe",
                    ));
                }
                for (index, id) in ids.iter().enumerate() {
                    tx.execute(
                        "UPDATE skins SET sort_order=?2 WHERE id=?1",
                        rusqlite::params![id, index as i64],
                    )?;
                }
                tx.commit()?;
                Ok(())
            })
            .await
    }

    /// Returns the validated PNG bytes for a library entry.
    pub async fn read(&self, skin_id: &str) -> Result<Vec<u8>> {
        let id = skin_id.to_string();
        let record = self
            .db
            .call(move |conn| {
                use rusqlite::OptionalExtension;
                let row = conn
                    .query_row(&format!("{SKIN_SELECT} WHERE id=?1"), [&id], skin_from_row)
                    .optional()?;
                Ok(row)
            })
            .await?
            .ok_or_else(|| Error::NotFound(format!("skin {skin_id}")))?;
        // Filenames in the DB are derived from validated content hashes, but
        // still resolve through safe_join as defence in depth.
        let path = verdant_core::path_guard::safe_join(&self.dir, &record.filename)?;
        let bytes = tokio::fs::read(&path).await?;
        let info = validate_skin_png(&bytes)?;
        if info.sha256 != record.hash {
            return Err(Error::Integrity(format!(
                "skin {} on disk no longer matches its hash",
                record.id
            )));
        }
        Ok(bytes)
    }

    pub async fn delete(&self, skin_id: &str) -> Result<()> {
        let id = skin_id.to_string();
        let record = self
            .db
            .call(move |conn| {
                use rusqlite::OptionalExtension;
                let row = conn
                    .query_row(&format!("{SKIN_SELECT} WHERE id=?1"), [&id], skin_from_row)
                    .optional()?;
                if let Some(record) = &row {
                    conn.execute("DELETE FROM skins WHERE id=?1", [&id])?;
                    let _ = record;
                }
                Ok(row)
            })
            .await?
            .ok_or_else(|| Error::NotFound(format!("skin {skin_id}")))?;
        let path = verdant_core::path_guard::safe_join(&self.dir, &record.filename)?;
        // Shared content files may be referenced by another library row; only
        // remove when no row points at the same filename.
        let filename = record.filename.clone();
        let still_used: i64 = self
            .db
            .call(move |conn| {
                Ok(conn.query_row(
                    "SELECT COUNT(*) FROM skins WHERE filename=?1",
                    [&filename],
                    |row| row.get(0),
                )?)
            })
            .await?;
        if still_used == 0 && path.is_file() {
            let _ = tokio::fs::remove_file(path).await;
        }
        Ok(())
    }
}

/// One of the capes owned by the signed-in account.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Cape {
    pub id: String,
    pub state: Option<String>,
    pub url: Option<String>,
    #[serde(default)]
    pub alias: Option<String>,
}

/// One of the skins stored on the Minecraft profile.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProfileSkin {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub variant: String,
}

/// The profile returned by `GET /minecraft/profile` and by every successful
/// skin/cape mutation. Verifying the returned active skin or cape is what
/// proves Mojang actually switched it instead of silently keeping the old one.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MinecraftProfile {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub skins: Vec<ProfileSkin>,
    #[serde(default)]
    pub capes: Vec<Cape>,
}

/// Normalises UUIDs and case so profile IDs compare reliably regardless of
/// hyphenation or casing differences in Mojang responses.
fn same_id(a: &str, b: &str) -> bool {
    let strip = |s: &str| {
        s.chars()
            .filter(|c| *c != '-')
            .flat_map(char::to_lowercase)
            .collect::<String>()
    };
    strip(a) == strip(b)
}

/// Client for the Minecraft Services profile skin/cape endpoints. These
/// endpoints require a real Microsoft/Minecraft access token obtained through
/// `MicrosoftAuth`; errors (401 expiry, 403 ownership, 429 rate limit) are
/// mapped to actionable messages instead of being swallowed.
#[derive(Clone)]
pub struct SkinApi {
    http: HttpClient,
    base_url: String,
}

impl SkinApi {
    pub fn new(http: HttpClient) -> Self {
        Self {
            http,
            base_url: "https://api.minecraftservices.com".into(),
        }
    }

    pub fn with_base_url(http: HttpClient, base_url: impl Into<String>) -> Self {
        Self {
            http,
            base_url: base_url.into().trim_end_matches('/').to_string(),
        }
    }

    fn map_error(status: reqwest::StatusCode, body: &str, action: &str) -> Error {
        match status.as_u16() {
            401 => Error::http(format!(
                "{action}: access token expired or invalid; sign in again"
            )),
            403 => Error::http(format!(
                "{action}: not allowed for this account (does it own Minecraft?)"
            )),
            429 => Error::http(format!(
                "{action}: rate limited by Minecraft Services; wait a moment and retry"
            )),
            code => Error::http(format!(
                "{action} failed with HTTP {code}: {}",
                body.chars().take(200).collect::<String>()
            )),
        }
    }

    /// Uploads a skin to the account. `variant` is classic or slim, derived
    /// from the user's selection in the wardrobe rather than guessed silently.
    ///
    /// Minecraft Services only accepts `POST` on `/minecraft/profile/skins`
    /// (a `PUT` is answered with HTTP 405 Method Not Allowed, which is why the
    /// old upload never reached the profile). On success the endpoint returns
    /// the updated profile; when present we verify that an ACTIVE skin with
    /// the requested variant is actually reported, so a silently-ignored
    /// upload is surfaced as an error instead of a fake success.
    pub async fn apply_skin(
        &self,
        access_token: &str,
        png: &[u8],
        variant: &str,
        expected_profile_id: Option<&str>,
    ) -> Result<()> {
        validate_skin_png(png)?;
        if !matches!(variant, SKIN_VARIANT_CLASSIC | SKIN_VARIANT_SLIM) {
            return Err(Error::invalid("skin variant must be 'classic' or 'slim'"));
        }
        let part = reqwest::multipart::Part::bytes(png.to_vec())
            .file_name("skin.png")
            .mime_str("image/png")
            .map_err(|_| Error::invalid("could not set skin MIME type"))?;
        let form = reqwest::multipart::Form::new()
            .text("variant", variant.to_string())
            .part("file", part);
        let response = self
            .http
            .raw()
            .post(format!("{}/minecraft/profile/skins", self.base_url))
            .bearer_auth(access_token)
            .header(reqwest::header::ACCEPT, "application/json")
            .multipart(form)
            .send()
            .await?;
        let status = response.status();
        if !status.is_success() {
            let body = response.text().await.unwrap_or_default();
            return Err(Self::map_error(status, &body, "apply skin"));
        }
        if let Ok(profile) = response.json::<MinecraftProfile>().await {
            if let Some(expected) = expected_profile_id {
                if !profile.id.is_empty() && !same_id(&profile.id, expected) {
                    return Err(Error::http(format!(
                        "apply skin: Minecraft applied the upload to profile {} instead of the selected profile {}; sign in with the right account",
                        profile.id, expected
                    )));
                }
            }
            if profile.skins.is_empty() {
                return Err(Error::http(
                    "apply skin: Minecraft accepted the upload but the profile has no skins",
                ));
            }
            match profile
                .skins
                .iter()
                .find(|skin| skin.state.eq_ignore_ascii_case("ACTIVE"))
            {
                Some(active) if active.variant.eq_ignore_ascii_case(variant) => {}
                Some(active) => {
                    return Err(Error::http(format!(
                        "apply skin: Minecraft kept the previous skin (active variant is {}, requested {variant})",
                        active.variant
                    )));
                }
                None => {
                    return Err(Error::http(
                        "apply skin: Minecraft accepted the upload but the profile reports no active skin",
                    ));
                }
            }
        }
        Ok(())
    }

    /// Lists the capes owned by the account. Mojang exposes capes on
    /// `GET /minecraft/profile` (the profile also carries skins and identity).
    pub async fn list_capes(&self, access_token: &str) -> Result<Vec<Cape>> {
        Ok(self.profile(access_token).await?.capes)
    }

    /// Fetches the signed-in account's Minecraft profile.
    pub async fn profile(&self, access_token: &str) -> Result<MinecraftProfile> {
        let response = self
            .http
            .raw()
            .get(format!("{}/minecraft/profile", self.base_url))
            .bearer_auth(access_token)
            .header(reqwest::header::ACCEPT, "application/json")
            .send()
            .await?;
        let status = response.status();
        if !status.is_success() {
            let body = response.text().await.unwrap_or_default();
            return Err(Self::map_error(status, &body, "fetch profile"));
        }
        response
            .json::<MinecraftProfile>()
            .await
            .map_err(|e| Error::http(format!("fetch profile: invalid response: {e}")))
    }

    /// `None` hides the cape.
    pub async fn set_cape(&self, access_token: &str, cape_id: Option<&str>) -> Result<()> {
        let url = format!("{}/minecraft/profile/capes/active", self.base_url);
        let request = match cape_id {
            Some(id) => self
                .http
                .raw()
                .put(url)
                .bearer_auth(access_token)
                .header(reqwest::header::ACCEPT, "application/json")
                .json(&serde_json::json!({"capeId": id})),
            None => self
                .http
                .raw()
                .delete(url)
                .bearer_auth(access_token)
                .header(reqwest::header::ACCEPT, "application/json"),
        };
        let response = request.send().await?;
        let status = response.status();
        if !status.is_success() {
            let body = response.text().await.unwrap_or_default();
            return Err(Self::map_error(status, &body, "set cape"));
        }
        if let Ok(profile) = response.json::<MinecraftProfile>().await {
            let active = profile.capes.iter().find(|cape| {
                cape.state
                    .as_deref()
                    .is_some_and(|s| s.eq_ignore_ascii_case("ACTIVE"))
            });
            match (cape_id, active) {
                (Some(wanted), Some(actual)) if same_id(&actual.id, wanted) => {}
                (None, None) => {}
                (Some(wanted), Some(actual)) => {
                    return Err(Error::http(format!(
                        "set cape: Minecraft kept cape {} instead of {wanted}",
                        actual.id
                    )));
                }
                (Some(_), None) => {
                    return Err(Error::http(
                        "set cape: Minecraft accepted the request but no cape is active",
                    ));
                }
                (None, Some(actual)) => {
                    return Err(Error::http(format!(
                        "set cape: Minecraft kept cape {} active",
                        actual.id
                    )));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn encode_png(width: u32, height: u32) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut out, width, height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            let pixels = vec![0x80u8; (width * height * 4) as usize];
            writer.write_image_data(&pixels).unwrap();
        }
        out
    }

    #[test]
    fn accepts_modern_and_legacy_skins() {
        let modern = validate_skin_png(&encode_png(64, 64)).unwrap();
        assert!(!modern.legacy);
        let legacy = validate_skin_png(&encode_png(64, 32)).unwrap();
        assert!(legacy.legacy);
        assert_eq!(modern.sha256.len(), 64);
    }

    #[test]
    fn rejects_bad_dimensions_signature_and_truncation() {
        assert!(validate_skin_png(b"not a png").is_err());
        assert!(validate_skin_png(&encode_png(128, 128)).is_err());
        assert!(validate_skin_png(&encode_png(64, 65)).is_err());
        let png = encode_png(64, 64);
        assert!(validate_skin_png(&png[..png.len() / 2]).is_err());
        let mut trailing = png.clone();
        trailing.extend_from_slice(&[0u8; 16]);
        // A PNG parser must stop at IEND; trailing bytes do not change the image.
        assert!(validate_skin_png(&trailing).is_ok());
        let oversized = vec![0u8; MAX_SKIN_BYTES + 1];
        assert!(validate_skin_png(&oversized).is_err());
    }

    #[test]
    fn attacker_controlled_name_cannot_escape_library() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::from_root(dir.path());
        paths.ensure().unwrap();
        let db = Arc::new(Db::open(&paths.db_path).unwrap());
        let store = SkinStore::new(&paths, db);
        let rt = tokio::runtime::Runtime::new().unwrap();
        let png = encode_png(64, 64);
        // Names are metadata only; they never become filenames.
        let record = rt
            .block_on(store.import("../../evil", &png, "classic"))
            .unwrap();
        assert!(record.filename.ends_with(".png"));
        assert!(!record.filename.contains('/') && !record.filename.contains(".."));
        let path = paths.skins_dir.join(&record.filename);
        assert!(path.is_file());
        assert!(!dir.path().join("evil").exists());
    }

    #[tokio::test]
    async fn library_roundtrip_deduplicates_files_and_rejects_corruption() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::from_root(dir.path());
        paths.ensure().unwrap();
        let db = Arc::new(Db::open(&paths.db_path).unwrap());
        let store = SkinStore::new(&paths, db);
        let png = encode_png(64, 64);
        let a = store.import("First", &png, "classic").await.unwrap();
        let b = store.import("Second", &png, "slim").await.unwrap();
        assert_eq!(a.filename, b.filename);
        assert_eq!(store.list().await.unwrap().len(), 2);
        assert_eq!(store.read(&a.id).await.unwrap(), png);

        // Corrupt the file on disk: read must detect the integrity failure.
        let mut perms = std::fs::metadata(paths.skins_dir.join(&a.filename))
            .unwrap()
            .permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        perms.set_readonly(false);
        std::fs::set_permissions(paths.skins_dir.join(&a.filename), perms).unwrap();
        std::fs::write(paths.skins_dir.join(&a.filename), b"corrupted").unwrap();
        assert!(matches!(
            store.read(&a.id).await,
            Err(Error::Integrity(_)) | Err(Error::InvalidInput(_))
        ));
    }

    #[tokio::test]
    async fn rename_and_variant_updates_persist() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::from_root(dir.path());
        paths.ensure().unwrap();
        let db = Arc::new(Db::open(&paths.db_path).unwrap());
        let store = SkinStore::new(&paths, db);
        let png = encode_png(64, 64);
        let a = store.import("First", &png, "classic").await.unwrap();
        let renamed = store.rename(&a.id, "  Summer outfit  ").await.unwrap();
        assert_eq!(renamed.name, "Summer outfit");
        assert!(store.rename(&a.id, "   ").await.is_err());
        assert!(store.rename("missing", "Name").await.is_err());
        let slim = store.set_variant(&a.id, "slim").await.unwrap();
        assert_eq!(slim.variant, "slim");
        assert!(store.set_variant(&a.id, "robot").await.is_err());
        let listed = store.list().await.unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "Summer outfit");
        assert_eq!(listed[0].variant, "slim");
    }

    #[tokio::test]
    async fn tags_and_manual_order_persist() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::from_root(dir.path());
        paths.ensure().unwrap();
        let db = Arc::new(Db::open(&paths.db_path).unwrap());
        let store = SkinStore::new(&paths, db);
        let png = encode_png(64, 64);
        let a = store.import("A", &png, "classic").await.unwrap();
        let b = store.import("B", &png, "classic").await.unwrap();
        assert_eq!(
            store
                .list()
                .await
                .unwrap()
                .into_iter()
                .map(|skin| skin.id)
                .collect::<Vec<_>>(),
            vec![b.id.clone(), a.id.clone()]
        );

        let winter = SkinTag {
            name: "  Winter  ".into(),
            color: "#4fb4f6".into(),
        };
        let event = SkinTag {
            name: "event".into(),
            color: "#f7b04a".into(),
        };
        let tagged = store
            .set_tags(
                &a.id,
                &[
                    winter.clone(),
                    event.clone(),
                    SkinTag {
                        name: "winter".into(),
                        color: "#f26d6d".into(),
                    },
                    SkinTag {
                        name: "".into(),
                        color: "#1bd96a".into(),
                    },
                ],
            )
            .await
            .unwrap();
        let expected = vec![
            SkinTag {
                name: "Winter".into(),
                color: "#4fb4f6".into(),
            },
            event.clone(),
        ];
        assert_eq!(tagged.tags, expected);
        assert!(store
            .set_tags(
                &a.id,
                &[SkinTag {
                    name: "x".repeat(25),
                    color: "#1bd96a".into(),
                }]
            )
            .await
            .is_err());
        assert!(store
            .set_tags(
                &a.id,
                &[SkinTag {
                    name: "bad".into(),
                    color: "#000000".into(),
                }]
            )
            .await
            .is_err());

        store.reorder(&[a.id.clone(), b.id.clone()]).await.unwrap();
        let listed = store.list().await.unwrap();
        assert_eq!(listed[0].id, a.id);
        assert_eq!(listed[0].tags, expected);
        assert!(store.reorder(std::slice::from_ref(&a.id)).await.is_err());
        assert!(store.reorder(&[a.id.clone(), a.id.clone()]).await.is_err());
    }

    #[tokio::test]
    async fn delete_last_reference_removes_only_unshared_file() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::from_root(dir.path());
        paths.ensure().unwrap();
        let db = Arc::new(Db::open(&paths.db_path).unwrap());
        let store = SkinStore::new(&paths, db);
        let png = encode_png(64, 64);
        let a = store.import("A", &png, "classic").await.unwrap();
        let b = store.import("B", &png, "classic").await.unwrap();
        store.delete(&a.id).await.unwrap();
        assert!(paths.skins_dir.join(&b.filename).is_file());
        store.delete(&b.id).await.unwrap();
        assert!(!paths.skins_dir.join(&b.filename).is_file());
    }

    #[test]
    fn import_rejects_invalid_variant_and_name() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::from_root(dir.path());
        paths.ensure().unwrap();
        let db = Arc::new(Db::open(&paths.db_path).unwrap());
        let store = SkinStore::new(&paths, db);
        let png = encode_png(64, 64);
        let rt = tokio::runtime::Runtime::new().unwrap();
        assert!(rt.block_on(store.import("ok", &png, "robot")).is_err());
        assert!(rt.block_on(store.import("   ", &png, "classic")).is_err());
        assert!(rt
            .block_on(store.import("bad\nname", &png, "classic"))
            .is_err());
    }

    async fn api_setup() -> (tempfile::TempDir, MockServer, SkinApi) {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Db::open(&dir.path().join("db.sqlite")).unwrap());
        let http = HttpClient::new(db).unwrap();
        let server = MockServer::start().await;
        let api = SkinApi::with_base_url(http, server.uri());
        (dir, server, api)
    }

    fn profile_json(active_skin: &str, active_cape: Option<&str>) -> serde_json::Value {
        let capes: Vec<serde_json::Value> = ["cape-1", "cape-2"]
            .iter()
            .map(|id| {
                serde_json::json!({
                    "id": id,
                    "state": if active_cape == Some(id) { "ACTIVE" } else { "INACTIVE" },
                    "url": format!("https://textures.minecraft.net/cape/{id}"),
                    "alias": format!("Alias {id}"),
                })
            })
            .collect();
        serde_json::json!({
            "id": "069a79f444e94726a5befca90e38aaf5",
            "name": "Player",
            "skins": [{
                "id": "skin-1",
                "state": "ACTIVE",
                "url": "https://textures.minecraft.net/texture/abc",
                "variant": active_skin,
            }],
            "capes": capes,
        })
    }

    #[tokio::test]
    async fn apply_skin_posts_multipart_and_maps_errors() {
        let (_dir, server, api) = api_setup().await;
        let png = encode_png(64, 64);
        // PUT is not supported by Minecraft Services; regression guard for the
        // old bug where the upload got HTTP 405 and never changed the skin.
        Mock::given(method("PUT"))
            .and(path("/minecraft/profile/skins"))
            .respond_with(ResponseTemplate::new(405))
            .expect(0)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/minecraft/profile/skins"))
            .and(header("authorization", "Bearer token"))
            .and(header("accept", "application/json"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(profile_json("SLIM", Some("cape-1"))),
            )
            .expect(1)
            .mount(&server)
            .await;
        api.apply_skin("token", &png, "slim", None).await.unwrap();
        let reqs = server.received_requests().await.unwrap();
        let upload = reqs
            .iter()
            .find(|r| r.method == "POST")
            .expect("skin upload must use POST");
        let content_type = upload
            .headers
            .get("content-type")
            .unwrap()
            .to_str()
            .unwrap();
        assert!(content_type.starts_with("multipart/form-data"));
        let body = String::from_utf8_lossy(&upload.body);
        assert!(body.contains("name=\"variant\""));
        assert!(body.contains("slim"));
        assert!(body.contains("filename=\"skin.png\""));

        Mock::given(method("POST"))
            .and(path("/minecraft/profile/skins"))
            .and(header("authorization", "Bearer expired"))
            .respond_with(ResponseTemplate::new(401))
            .mount(&server)
            .await;
        let err = api
            .apply_skin("expired", &png, "classic", None)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("sign in again"));

        Mock::given(method("POST"))
            .and(path("/minecraft/profile/skins"))
            .and(header("authorization", "Bearer limited"))
            .respond_with(ResponseTemplate::new(429))
            .mount(&server)
            .await;
        let err = api
            .apply_skin("limited", &png, "classic", None)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("rate limited"));

        // A 2xx whose profile still reports the old model must not pass as success.
        Mock::given(method("POST"))
            .and(path("/minecraft/profile/skins"))
            .and(header("authorization", "Bearer stale"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(profile_json("CLASSIC", Some("cape-1"))),
            )
            .mount(&server)
            .await;
        let err = api
            .apply_skin("stale", &png, "slim", None)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("kept the previous skin"), "{err}");

        // An accepted upload with no skins on the returned profile is also an error.
        Mock::given(method("POST"))
            .and(path("/minecraft/profile/skins"))
            .and(header("authorization", "Bearer empty"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "id": "069a79f444e94726a5befca90e38aaf5",
                "name": "Player",
                "skins": [],
                "capes": []
            })))
            .mount(&server)
            .await;
        let err = api
            .apply_skin("empty", &png, "slim", None)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("no skins"), "{err}");

        // A token that belongs to a different Minecraft profile must not be
        // reported as applied to the selected account.
        Mock::given(method("POST"))
            .and(path("/minecraft/profile/skins"))
            .and(header("authorization", "Bearer other-profile"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(profile_json("SLIM", Some("cape-1"))),
            )
            .mount(&server)
            .await;
        let err = api
            .apply_skin(
                "other-profile",
                &png,
                "slim",
                Some("11111111222233334444555555555555"),
            )
            .await
            .unwrap_err();
        assert!(err.to_string().contains("selected profile"), "{err}");
    }

    #[tokio::test]
    async fn list_and_set_capes_use_profile_and_verify_active_cape() {
        let (_dir, server, api) = api_setup().await;
        // Capes are listed through GET /minecraft/profile, not a separate
        // /profile/capes collection (that path is not part of the API).
        Mock::given(method("GET"))
            .and(path("/minecraft/profile"))
            .and(header("authorization", "Bearer token"))
            .and(header("accept", "application/json"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(profile_json("CLASSIC", Some("cape-1"))),
            )
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("PUT"))
            .and(path("/minecraft/profile/capes/active"))
            .and(header("authorization", "Bearer token"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(profile_json("CLASSIC", Some("cape-2"))),
            )
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("DELETE"))
            .and(path("/minecraft/profile/capes/active"))
            .and(header("authorization", "Bearer token"))
            .respond_with(ResponseTemplate::new(200).set_body_json(profile_json("CLASSIC", None)))
            .expect(1)
            .mount(&server)
            .await;
        let capes = api.list_capes("token").await.unwrap();
        assert_eq!(capes.len(), 2);
        assert_eq!(capes[0].state.as_deref(), Some("ACTIVE"));
        assert_eq!(capes[0].alias.as_deref(), Some("Alias cape-1"));
        api.set_cape("token", Some("cape-2")).await.unwrap();
        api.set_cape("token", None).await.unwrap();
        let reqs = server.received_requests().await.unwrap();
        let put = reqs.iter().find(|r| r.method == "PUT").unwrap();
        let body: serde_json::Value = serde_json::from_slice(&put.body).unwrap();
        assert_eq!(body["capeId"], "cape-2");

        // A 2xx response that keeps the old cape must fail loudly.
        Mock::given(method("PUT"))
            .and(path("/minecraft/profile/capes/active"))
            .and(header("authorization", "Bearer stale"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(profile_json("CLASSIC", Some("cape-1"))),
            )
            .mount(&server)
            .await;
        let err = api.set_cape("stale", Some("cape-2")).await.unwrap_err();
        assert!(err.to_string().contains("kept cape cape-1"), "{err}");
    }
}
