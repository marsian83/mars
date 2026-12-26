use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use mars_wallpaper_collections::MAX_PICTURE_BYTES;
use serde_json::{Value, json};

use super::{failed, invalid};
use crate::mailbox::CmdError;
use crate::modules::theme::settings_file::profile::{self, Profile};
use crate::modules::wallpaper;
use crate::util::xdg;

pub(super) struct Archive {
    pub profile: Profile,
    pub picture: Vec<u8>,
}

pub(super) fn picture(path: &Path) -> Result<Vec<u8>, CmdError> {
    let mut bytes = Vec::new();
    profile::reader(path)?
        .take(MAX_PICTURE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(failed)?;
    wallpaper::profile_picture(&bytes)?;
    Ok(bytes)
}

impl Archive {
    pub(super) fn read(path: &Path) -> Result<Self, CmdError> {
        let mut file = profile::reader(path)?;
        let profile = Profile::header(&mut file)?;
        let mut picture = Vec::new();
        file.take(profile.picture_bytes + 1)
            .read_to_end(&mut picture)
            .map_err(failed)?;
        if picture.len() as u64 != profile.picture_bytes {
            return Err(invalid());
        }
        if !picture.is_empty() {
            wallpaper::profile_picture(&picture)?;
        }
        Ok(Self { profile, picture })
    }

    pub(super) fn named(name: &str) -> Result<Self, CmdError> {
        let archive = Self::read(&profile::local(name)?)?;
        if archive.profile.name != name {
            return Err(invalid());
        }
        Ok(archive)
    }

    pub(super) fn save(&self) -> Result<(), CmdError> {
        self.write(&profile::local(&self.profile.name)?)
    }

    pub(super) fn export(&self) -> Result<Value, CmdError> {
        let folder =
            xdg::user_dir_named("DOWNLOAD").unwrap_or_else(|| xdg::home().join("Downloads"));
        let path = folder.join(format!("{}.mars-profile", self.profile.name));
        self.write(&path)?;
        Ok(json!({"path": path}))
    }

    fn write(&self, path: &Path) -> Result<(), CmdError> {
        self.profile.validate()?;
        let header = serde_json::to_vec(&self.profile).map_err(failed)?;
        if header.len() as u64 >= profile::MAX_HEADER {
            return Err(invalid());
        }
        fs::create_dir_all(path.parent().ok_or_else(invalid)?).map_err(failed)?;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .mode(0o600)
            .create_new(true)
            .open(path)
            .map_err(|error| {
                if error.kind() == io::ErrorKind::AlreadyExists {
                    CmdError::new("exists", format!("{} already exists.", path.display()))
                } else {
                    failed(error)
                }
            })?;
        let result = file
            .write_all(&header)
            .and_then(|()| file.write_all(b"\n"))
            .and_then(|()| file.write_all(&self.picture))
            .and_then(|()| file.sync_all());
        if let Err(error) = result {
            if let Err(cleanup) = fs::remove_file(path) {
                log::warn!("{}: {cleanup}", path.display());
            }
            return Err(failed(error));
        }
        Ok(())
    }
}
