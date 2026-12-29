use std::path::{Path, PathBuf};

use crate::{Error, Result};

/// Resolves and validates relative archive paths before anything touches disk.
///
/// This blocks classic zip-slip (`..`), absolute and drive-qualified paths, NTFS
/// alternate data streams, reserved DOS device names and names Windows would
/// silently rewrite (trailing dots/spaces). Keeping the check purely lexical
/// makes it usable for paths that do not exist yet.
pub fn normalize_relative(raw: &str) -> Result<String> {
    if raw.is_empty() {
        return Err(Error::UnsafePath("empty path".into()));
    }
    let unified = raw.replace('\\', "/");
    if unified.starts_with('/') {
        return Err(Error::UnsafePath(format!("absolute path: {raw}")));
    }
    let mut parts = Vec::new();
    for part in unified.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            return Err(Error::UnsafePath(format!("parent traversal: {raw}")));
        }
        validate_component(part).map_err(|reason| Error::UnsafePath(format!("{raw}: {reason}")))?;
        parts.push(part);
    }
    if parts.is_empty() {
        return Err(Error::UnsafePath(format!("path has no file name: {raw}")));
    }
    Ok(parts.join("/"))
}

fn validate_component(part: &str) -> std::result::Result<(), &'static str> {
    if part.chars().any(|c| (c as u32) < 0x20) {
        return Err("control character in path");
    }
    if part.contains(':') {
        return Err("drive letter or alternate data stream");
    }
    if part
        .chars()
        .any(|c| matches!(c, '<' | '>' | '"' | '|' | '?' | '*'))
    {
        return Err("character not allowed on Windows");
    }
    if part.ends_with(' ') || part.ends_with('.') {
        return Err("trailing dot or space");
    }
    let stem = part
        .split('.')
        .next()
        .unwrap_or(part)
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && stem.as_bytes()[3].is_ascii_digit()
            && stem.as_bytes()[3] != b'0');
    if reserved {
        return Err("reserved DOS device name");
    }
    Ok(())
}

/// Joins a validated relative path to `root`.
pub fn safe_join(root: &Path, raw: &str) -> Result<PathBuf> {
    let rel = normalize_relative(raw)?;
    // `normalize_relative` guarantees every component is a plain normal component.
    Ok(root.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR)))
}

/// Case-insensitive, dot/space-trimmed key used to detect collisions between
/// archive entries on Windows/macOS file systems.
pub fn collision_key(raw: &str) -> String {
    normalize_relative(raw)
        .unwrap_or_else(|_| raw.replace('\\', "/"))
        .trim_end_matches(['.', ' '])
        .to_lowercase()
}

/// Canonicalizes an existing file and verifies it is inside `root`.
pub fn ensure_within(root: &Path, candidate: &Path) -> Result<PathBuf> {
    let root = root.canonicalize()?;
    let candidate = candidate.canonicalize()?;
    if !candidate.starts_with(&root) {
        return Err(Error::UnsafePath(format!(
            "{} escapes {}",
            candidate.display(),
            root.display()
        )));
    }
    Ok(candidate)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_plain_relative_paths() {
        assert_eq!(
            normalize_relative("config/a.toml").unwrap(),
            "config/a.toml"
        );
        assert_eq!(
            normalize_relative("./mods\\foo.jar").unwrap(),
            "mods/foo.jar"
        );
    }

    #[test]
    fn rejects_traversal_and_absolute_paths() {
        for bad in [
            "../evil",
            "mods/../../evil",
            "/etc/passwd",
            "C:\\Windows\\evil",
            "C:evil",
            "mods/file.jar:stream",
            "mods/CON",
            "mods/nul.txt",
            "mods/trailing.",
            "mods/trailing ",
            "mods/a<b>.jar",
            "",
        ] {
            assert!(
                normalize_relative(bad).is_err(),
                "expected rejection: {bad}"
            );
        }
    }

    #[test]
    fn collision_key_is_case_and_separator_insensitive() {
        assert_eq!(
            collision_key("Mods\\Foo.jar"),
            collision_key("mods/foo.jar")
        );
    }
}
