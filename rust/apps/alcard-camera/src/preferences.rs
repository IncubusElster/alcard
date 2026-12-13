//! Per-user capture choices. Recording and gallery state are never restored.
use super::still::Settings;
use std::{
    fs::{self, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::Path,
};

#[derive(Clone, Copy, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Preferences {
    #[serde(rename = "video_mode")]
    pub video: bool,
    #[serde(rename = "video_1080p")]
    pub hd: bool,
    pub photo: Settings,
}

impl Preferences {
    pub fn load(path: Option<&Path>) -> Self {
        let Some(path) = path else {
            return Self::default();
        };
        match Self::read(path) {
            Ok(prefs) => prefs,
            Err(err) => {
                if err.kind() != io::ErrorKind::NotFound {
                    eprintln!("Camera: cannot read {}: {err}", path.display());
                }
                Self::default()
            }
        }
    }

    fn read(path: &Path) -> io::Result<Self> {
        const LIMIT: u64 = 4096;
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(nix::libc::O_NOFOLLOW | nix::libc::O_NONBLOCK)
            .open(path)?;
        let mut text = String::new();
        if file.take(LIMIT + 1).read_to_string(&mut text)? as u64 > LIMIT {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "camera settings too large",
            ));
        }
        toml::from_str(&text).map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))
    }

    pub fn save(&self, path: Option<&Path>) -> io::Result<()> {
        let path = path.ok_or_else(|| io::Error::other("no configuration directory"))?;
        let dir = path
            .parent()
            .ok_or_else(|| io::Error::other("invalid configuration path"))?;
        fs::create_dir_all(dir)?;
        let mut temp = tempfile::NamedTempFile::new_in(dir)?;
        temp.write_all(toml::to_string(self).map_err(io::Error::other)?.as_bytes())?;
        temp.as_file().sync_all()?;
        temp.persist(path)?;
        Ok(())
    }
}
