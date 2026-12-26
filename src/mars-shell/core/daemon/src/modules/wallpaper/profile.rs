use std::fs;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;

use super::depth_files::ORIGINAL_SUFFIX;
use super::download::MAX_PICTURE_BYTES;
use super::setting::{format_of, picture_cleared, text_entry};
use super::state::{file_origin, wallpaper_dir};
use crate::mailbox::CmdError;
use crate::modules::theme::settings_file::Entry;
use crate::util;

pub fn profile_picture(picture: &[u8]) -> Result<&'static str, CmdError> {
    if picture.len() as u64 > MAX_PICTURE_BYTES {
        return Err(CmdError::bad_request("The picture is over 40 MB".into()));
    }
    format_of(picture)
}

pub struct ProfileWallpaper {
    pub entries: Vec<(&'static str, Entry)>,
    pub copy: Option<PathBuf>,
}

pub fn profile_wallpaper(picture: &[u8], name: &str) -> Result<ProfileWallpaper, CmdError> {
    if picture.is_empty() {
        return Ok(ProfileWallpaper {
            entries: picture_cleared(),
            copy: None,
        });
    }
    let extension = profile_picture(picture)?;
    let folder = wallpaper_dir();
    let failed = |error: std::io::Error| CmdError::new("failed", error.to_string());
    fs::create_dir_all(&folder).map_err(failed)?;
    let file = folder.join(format!("{}{ORIGINAL_SUFFIX}.{extension}", util::now_ms()));
    let mut created = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&file)
        .map_err(failed)?;
    if let Err(error) = created.write_all(picture) {
        if let Err(cleanup) = fs::remove_file(&file) {
            log::warn!("cleaning up a profile picture: {cleanup}");
        }
        return Err(failed(error));
    }
    let entries = vec![
        ("file", text_entry(&file)),
        ("original", text_entry(&file)),
        ("origin", Entry::Text(file_origin(&file))),
        ("name", Entry::Text(name.to_string())),
        ("strength", Entry::Absent),
        ("made_for", Entry::Absent),
    ];
    Ok(ProfileWallpaper {
        entries,
        copy: Some(file),
    })
}
