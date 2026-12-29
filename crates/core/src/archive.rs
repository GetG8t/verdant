use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};
use zip::ZipArchive;

use crate::path_guard::{collision_key, normalize_relative, safe_join};
use crate::{Error, Result};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArchiveLimits {
    pub max_entries: usize,
    pub max_total_bytes: u64,
    pub max_entry_bytes: u64,
    pub max_compression_ratio: u64,
}

impl Default for ArchiveLimits {
    fn default() -> Self {
        Self {
            max_entries: 20_000,
            max_total_bytes: 4 * 1024 * 1024 * 1024,
            max_entry_bytes: 512 * 1024 * 1024,
            max_compression_ratio: 1_000,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ExtractionStats {
    pub files: usize,
    pub bytes: u64,
    pub skipped: usize,
}

/// Streams a zip archive into `dest`, validating every entry before writing.
///
/// `dest` should be a fresh staging directory: on error the caller removes it.
/// Nothing is ever written outside `dest`; symlink entries, duplicate paths
/// (including case-insensitive collisions) and oversized payloads are rejected.
pub fn extract_zip_safe(
    zip_path: &Path,
    dest: &Path,
    limits: &ArchiveLimits,
) -> Result<ExtractionStats> {
    let file = File::open(zip_path)?;
    let mut archive = ZipArchive::new(file)?;
    if archive.len() > limits.max_entries {
        return Err(Error::Archive(format!(
            "archive has {} entries, limit is {}",
            archive.len(),
            limits.max_entries
        )));
    }
    fs::create_dir_all(dest)?;
    let mut seen: HashSet<String> = HashSet::new();
    let mut stats = ExtractionStats::default();

    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        let raw_name = entry.name().to_string();
        let normalized = normalize_relative(&raw_name)?;
        let key = collision_key(&normalized);
        if !seen.insert(key) {
            return Err(Error::Archive(format!(
                "duplicate or case-colliding entry: {raw_name}"
            )));
        }
        if let Some(mode) = entry.unix_mode() {
            // S_IFLNK = 0o120000
            if mode & 0o170000 == 0o120000 {
                return Err(Error::Archive(format!(
                    "symlink entry rejected: {raw_name}"
                )));
            }
        }
        let target = safe_join(dest, &normalized)?;
        if raw_name.ends_with('/') || entry.is_dir() {
            fs::create_dir_all(&target)?;
            stats.skipped += 1;
            continue;
        }
        let declared = entry.size();
        if declared > limits.max_entry_bytes {
            return Err(Error::Archive(format!(
                "entry {raw_name} is {declared} bytes, limit is {}",
                limits.max_entry_bytes
            )));
        }
        let compressed = entry.compressed_size().max(1);
        if declared / compressed > limits.max_compression_ratio {
            return Err(Error::Archive(format!(
                "entry {raw_name} has suspicious compression ratio"
            )));
        }
        if stats.bytes.saturating_add(declared) > limits.max_total_bytes {
            return Err(Error::Archive(format!(
                "archive expands beyond {} bytes",
                limits.max_total_bytes
            )));
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut out = File::create(&target)?;
        // Trust bytes actually read, not only the declared size.
        let allowed = limits
            .max_entry_bytes
            .min(limits.max_total_bytes.saturating_sub(stats.bytes))
            .saturating_add(1);
        let mut limited = (&mut entry).take(allowed);
        let copied = std::io::copy(&mut limited, &mut out)?;
        if copied > limits.max_entry_bytes
            || stats.bytes.saturating_add(copied) > limits.max_total_bytes
        {
            return Err(Error::Archive(format!(
                "entry {raw_name} expands beyond the configured size limit"
            )));
        }
        out.flush()?;
        stats.files += 1;
        stats.bytes += copied;
    }
    Ok(stats)
}

/// Streams a gzip-compressed tar archive (used for Adoptium JDK/JRE tarballs on
/// Linux/macOS) with the same path, symlink and size protections as zip
/// extraction. Only regular files and directories are accepted.
pub fn extract_tar_gz_safe(
    archive_path: &Path,
    dest: &Path,
    limits: &ArchiveLimits,
) -> Result<ExtractionStats> {
    let file = File::open(archive_path)?;
    let decoder = flate2::read::GzDecoder::new(file);
    let mut archive = tar::Archive::new(decoder);
    fs::create_dir_all(dest)?;
    let mut seen: HashSet<String> = HashSet::new();
    let mut stats = ExtractionStats::default();
    let mut count = 0usize;
    for entry in archive.entries()? {
        let mut entry = entry?;
        count += 1;
        if count > limits.max_entries {
            return Err(Error::Archive(format!(
                "archive has more than {} entries",
                limits.max_entries
            )));
        }
        let entry_type = entry.header().entry_type();
        // Metadata entries emitted by GNU/PAX tar are handled by the tar crate
        // itself and must not be materialized as files.
        if entry_type.is_gnu_longname()
            || entry_type.is_gnu_longlink()
            || entry_type.is_pax_global_extensions()
            || entry_type.is_pax_local_extensions()
        {
            continue;
        }
        if entry_type.is_symlink() || entry_type.is_hard_link() {
            return Err(Error::Archive(
                "links are not allowed in runtime archives".into(),
            ));
        }
        let path = entry.path()?.to_string_lossy().replace('\\', "/");
        let normalized = normalize_relative(&path)?;
        if !seen.insert(collision_key(&normalized)) {
            return Err(Error::Archive(format!("duplicate entry: {path}")));
        }
        let target = safe_join(dest, &normalized)?;
        if entry_type.is_dir() {
            fs::create_dir_all(&target)?;
            stats.skipped += 1;
            continue;
        }
        let size = entry.size();
        if size > limits.max_entry_bytes {
            return Err(Error::Archive(format!("entry {path} is too large")));
        }
        if stats.bytes.saturating_add(size) > limits.max_total_bytes {
            return Err(Error::Archive(format!(
                "archive expands beyond {} bytes",
                limits.max_total_bytes
            )));
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut out = File::create(&target)?;
        let allowed = limits
            .max_entry_bytes
            .min(limits.max_total_bytes.saturating_sub(stats.bytes))
            .saturating_add(1);
        let copied = std::io::copy(&mut (&mut entry).take(allowed), &mut out)?;
        if copied > limits.max_entry_bytes
            || stats.bytes.saturating_add(copied) > limits.max_total_bytes
        {
            return Err(Error::Archive(format!("entry {path} exceeds size limits")));
        }
        out.flush()?;
        stats.files += 1;
        stats.bytes += copied;
    }
    Ok(stats)
}

#[cfg(test)]
mod tests {
    use super::*;
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    fn zip_with(entries: &[(&str, &[u8])]) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.zip");
        let mut writer = ZipWriter::new(File::create(&path).unwrap());
        for (name, body) in entries {
            writer
                .start_file(
                    *name,
                    SimpleFileOptions::default()
                        .compression_method(zip::CompressionMethod::Deflated),
                )
                .unwrap();
            writer.write_all(body).unwrap();
        }
        writer.finish().unwrap();
        (dir, path)
    }

    #[test]
    fn extracts_regular_archive() {
        let (dir, archive) = zip_with(&[("mods/a.jar", b"jar"), ("config/app.toml", b"cfg")]);
        let out = dir.path().join("out");
        let stats = extract_zip_safe(&archive, &out, &ArchiveLimits::default()).unwrap();
        assert_eq!(stats.files, 2);
        assert_eq!(fs::read(out.join("mods/a.jar")).unwrap(), b"jar");
        assert_eq!(fs::read(out.join("config/app.toml")).unwrap(), b"cfg");
    }

    #[test]
    fn rejects_parent_traversal() {
        let (dir, archive) = zip_with(&[("../escape.txt", b"evil")]);
        let out = dir.path().join("out");
        let err = extract_zip_safe(&archive, &out, &ArchiveLimits::default()).unwrap_err();
        assert!(matches!(err, Error::UnsafePath(_)));
        assert!(!dir.path().join("escape.txt").exists());
    }

    #[test]
    fn rejects_absolute_and_drive_paths() {
        for bad in ["/abs.txt", "C:/evil.txt", "mods\\..\\..\\evil.txt"] {
            let (dir, archive) = zip_with(&[(bad, b"evil")]);
            let out = dir.path().join("out");
            assert!(
                extract_zip_safe(&archive, &out, &ArchiveLimits::default()).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn rejects_case_insensitive_duplicates() {
        let (dir, archive) = zip_with(&[("mods/Foo.jar", b"1"), ("mods/foo.jar", b"2")]);
        let out = dir.path().join("out");
        let err = extract_zip_safe(&archive, &out, &ArchiveLimits::default()).unwrap_err();
        assert!(matches!(err, Error::Archive(_)));
    }

    #[test]
    fn enforces_total_uncompressed_limit() {
        let big = vec![b'a'; 200_000];
        let (dir, archive) = zip_with(&[("big.bin", &big)]);
        let out = dir.path().join("out");
        let limits = ArchiveLimits {
            max_total_bytes: 100_000,
            max_entry_bytes: 1_000_000,
            ..ArchiveLimits::default()
        };
        assert!(extract_zip_safe(&archive, &out, &limits).is_err());
    }

    #[test]
    fn rejects_symlink_entries() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("link.zip");
        let mut writer = ZipWriter::new(File::create(&archive).unwrap());
        writer
            .add_symlink("link", "/etc/passwd", SimpleFileOptions::default())
            .unwrap();
        writer.finish().unwrap();
        let out = dir.path().join("out");
        let err = extract_zip_safe(&archive, &out, &ArchiveLimits::default()).unwrap_err();
        assert!(matches!(err, Error::Archive(_)));
    }
}
