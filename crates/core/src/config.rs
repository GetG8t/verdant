use std::path::{Path, PathBuf};

use crate::Result;

/// All on-disk locations used by Verdant. Every path is derived from `root`,
/// which makes tests and portable installs trivial (`VERDANT_HOME`).
#[derive(Debug, Clone)]
pub struct Paths {
    pub root: PathBuf,
    pub db_path: PathBuf,
    pub instances_dir: PathBuf,
    pub cas_dir: PathBuf,
    pub runtimes_dir: PathBuf,
    pub assets_dir: PathBuf,
    pub skins_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub temp_dir: PathBuf,
}

impl Paths {
    pub fn from_root(root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        Self {
            db_path: root.join("verdant.db"),
            instances_dir: root.join("instances"),
            cas_dir: root.join("cas"),
            runtimes_dir: root.join("runtimes"),
            assets_dir: root.join("assets"),
            skins_dir: root.join("skins"),
            logs_dir: root.join("logs"),
            temp_dir: root.join("tmp"),
            root,
        }
    }

    /// `VERDANT_HOME` overrides the platform data directory. This is what CLI
    /// smoke tests and the README use for throwaway launcher homes.
    pub fn discover() -> Result<Self> {
        if let Some(value) = std::env::var_os("VERDANT_HOME") {
            if !value.is_empty() {
                return Ok(Self::from_root(PathBuf::from(value)));
            }
        }
        let dirs = directories::ProjectDirs::from("dev", "Verdant", "Verdant Launcher")
            .ok_or_else(|| crate::Error::other("could not determine a data directory"))?;
        Ok(Self::from_root(dirs.data_local_dir().to_path_buf()))
    }

    pub fn ensure(&self) -> Result<()> {
        for dir in [
            &self.root,
            &self.instances_dir,
            &self.cas_dir,
            &self.runtimes_dir,
            &self.assets_dir,
            &self.skins_dir,
            &self.logs_dir,
            &self.temp_dir,
        ] {
            std::fs::create_dir_all(dir)?;
        }
        Ok(())
    }

    pub fn instance_dir(&self, id: &str) -> PathBuf {
        self.instances_dir.join(id)
    }

    pub fn game_dir(&self, id: &str) -> PathBuf {
        self.instance_dir(id).join(".minecraft")
    }

    pub fn instance_logs_dir(&self, id: &str) -> PathBuf {
        self.game_dir(id).join("logs")
    }

    pub fn is_owned(&self, candidate: &Path) -> bool {
        candidate.starts_with(&self.root)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derivations_stay_under_root() {
        let paths = Paths::from_root("C:/verdant-home");
        assert!(paths.db_path.starts_with(&paths.root));
        assert!(paths.game_dir("abc").starts_with(&paths.instances_dir));
        let dir = tempfile::tempdir().unwrap();
        let temp_paths = Paths::from_root(dir.path());
        temp_paths.ensure().unwrap();
        assert!(temp_paths.cas_dir.is_dir());
        assert!(temp_paths.is_owned(&temp_paths.game_dir("abc")));
    }
}
