use anyhow::{Context, Result};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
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
        let file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(self.data.join("app.lock"))?;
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
    let meta = fs::symlink_metadata(path)?;
    anyhow::ensure!(
        meta.is_dir() && !meta.file_type().is_symlink(),
        "App directory is not a real directory: {}",
        path.display()
    );
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    Ok(())
}
