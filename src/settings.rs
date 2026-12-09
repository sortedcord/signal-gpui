use anyhow::{Context, Result};
use directories::ProjectDirs;
use rustix::{fs::OFlags, process::geteuid};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{ErrorKind, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Dark,
    Light,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct Appearance {
    pub theme: Mode,
    pub accent: String,
    pub compact: bool,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: Mode::Dark,
            accent: "#84aaff".into(),
            compact: false,
        }
    }
}

impl Appearance {
    pub fn accent(&self) -> u32 {
        self.accent
            .strip_prefix('#')
            .filter(|s| s.len() == 6)
            .and_then(|s| u32::from_str_radix(s, 16).ok())
            .unwrap_or(0x84aaff)
    }

    pub fn load(path: &Path) -> Result<Self> {
        match fs::read_to_string(path) {
            Ok(s) => toml::from_str(&s).context("Could not parse settings.toml"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let dir = path.parent().context("invalid config path")?;
        private_dir(dir)?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        tmp.write_all(toml::to_string_pretty(self)?.as_bytes())?;
        tmp.persist(path)?;
        Ok(())
    }
}

pub struct Paths {
    pub data: PathBuf,
    pub settings: PathBuf,
}

impl Paths {
    pub fn new() -> Result<Self> {
        let dirs =
            ProjectDirs::from("", "", "signal-gpui").context("Could not locate XDG directories")?;
        let data = dirs.data_local_dir().to_path_buf();
        Ok(Self {
            data,
            settings: dirs.config_dir().join("settings.toml"),
        })
    }

    pub fn lock(&self) -> Result<fs::File> {
        private_dir(&self.data)?;
        private_dir(&self.data.join("signal-cli"))?;
        let file = private_file(&self.data.join("app.lock"), true)?
            .context("Could not create the app lock file")?;
        file.try_lock()
            .context("Another Signal GPUI process is already using this data directory")?;
        Ok(file)
    }
}

fn private_dir(path: &Path) -> Result<()> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)?;
    let dir = fs::OpenOptions::new()
        .read(true)
        .custom_flags((OFlags::DIRECTORY | OFlags::NOFOLLOW).bits() as i32)
        .open(path)?;
    let meta = dir.metadata()?;
    anyhow::ensure!(
        meta.is_dir() && meta.uid() == geteuid().as_raw(),
        "App directory must be owned by the current user"
    );
    dir.set_permissions(fs::Permissions::from_mode(0o700))?;
    Ok(())
}

pub(crate) fn private_file(path: &Path, create: bool) -> Result<Option<fs::File>> {
    fn validate(meta: &fs::Metadata) -> Result<()> {
        anyhow::ensure!(
            meta.is_file() && meta.uid() == geteuid().as_raw() && meta.nlink() == 1,
            "App file must be a regular file owned by the current user with no other links"
        );
        Ok(())
    }
    match fs::symlink_metadata(path) {
        Ok(meta) => validate(&meta)?,
        Err(err) if err.kind() == ErrorKind::NotFound => {}
        Err(err) => return Err(err.into()),
    }
    let file = match fs::OpenOptions::new()
        .read(true)
        .write(create)
        .create(create)
        .truncate(false)
        .mode(0o600)
        .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32)
        .open(path)
    {
        Ok(file) => file,
        Err(err) if !create && err.kind() == ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err.into()),
    };
    validate(&file.metadata()?)?;
    file.set_permissions(fs::Permissions::from_mode(0o600))?;
    Ok(Some(file))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn lock_and_credential_paths_are_private() -> Result<()> {
        let root = tempfile::tempdir()?;
        let paths = Paths {
            data: root.path().join("data"),
            settings: root.path().join("settings.toml"),
        };
        let lock_path = paths.data.join("app.lock");
        let credentials = paths.data.join("signal-cli");
        let lock = paths.lock()?;
        assert!(paths.lock().is_err());
        for (path, mode) in [
            (&paths.data, 0o700),
            (&credentials, 0o700),
            (&lock_path, 0o600),
        ] {
            let meta = fs::symlink_metadata(path)?;
            assert_eq!(meta.uid(), geteuid().as_raw());
            assert_eq!(meta.permissions().mode() & 0o777, mode);
        }
        drop(lock);
        fs::set_permissions(&lock_path, fs::Permissions::from_mode(0o644))?;
        assert_eq!(
            paths.lock()?.metadata()?.permissions().mode() & 0o777,
            0o600
        );

        let target = root.path().join("sentinel");
        fs::write(&target, b"fixture")?;
        fs::remove_file(&lock_path)?;
        symlink(&target, &lock_path)?;
        assert!(paths.lock().is_err());
        fs::remove_file(&lock_path)?;
        fs::hard_link(&target, &lock_path)?;
        assert!(paths.lock().is_err());
        assert_eq!(fs::read(&target)?, b"fixture");

        fs::remove_file(&lock_path)?;
        fs::remove_dir(&credentials)?;
        symlink(root.path(), &credentials)?;
        assert!(paths.lock().is_err());
        assert!(!lock_path.exists());
        Ok(())
    }
}
