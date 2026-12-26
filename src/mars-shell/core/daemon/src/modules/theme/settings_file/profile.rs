use std::fmt::Display;
use std::fs;
use std::io::{self, BufRead, BufReader, Read};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use mars_wallpaper_collections::MAX_PICTURE_BYTES;
use rustix::fs::OFlags;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::mailbox::CmdError;
use crate::modules::theme::schemes;
use crate::modules::theme::settings_file::text_size::TextSize;
use crate::modules::theme::settings_file::{EFFECT_PERCENTS, FontChoice};
use crate::util::xdg;

pub const MAX_HEADER: u64 = 16 * 1024;
const EXTENSION: &str = "mars-profile";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub version: u8,
    pub name: String,
    pub scheme: String,
    pub accent: String,
    pub pointer: Value,
    pub text: Option<FontChoice>,
    pub code: Option<FontChoice>,
    pub size: f64,
    pub darken: i64,
    pub blur: i64,
    pub follow: bool,
    pub picture_bytes: u64,
}

fn folder() -> PathBuf {
    xdg::data().join("mars/profiles")
}

pub fn check_name(name: &str) -> Result<(), CmdError> {
    if name.trim() != name
        || name.is_empty()
        || name.starts_with('.')
        || name.chars().count() > 48
        || name
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\'))
    {
        return Err(CmdError::bad_request(
            "Use a name of up to 48 characters without slashes or a leading dot.".into(),
        ));
    }
    Ok(())
}

pub fn local(name: &str) -> Result<PathBuf, CmdError> {
    check_name(name)?;
    Ok(folder().join(format!("{name}.{EXTENSION}")))
}

pub fn reader(path: &Path) -> Result<BufReader<fs::File>, CmdError> {
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits().cast_signed())
        .open(path)
        .map_err(failed)?;
    if !file.metadata().map_err(failed)?.is_file() {
        return Err(invalid());
    }
    Ok(BufReader::new(file))
}

impl Profile {
    pub fn validate(&self) -> Result<(), CmdError> {
        check_name(&self.name)?;
        if self.version != 1
            || !schemes::is_scheme_id(&self.scheme)
            || !(self.accent.is_empty() || schemes::is_scheme_id(&self.accent))
            || !self.pointer.is_object()
            || TextSize::from_factor(self.size).is_none()
            || !EFFECT_PERCENTS.contains(&self.darken)
            || !EFFECT_PERCENTS.contains(&self.blur)
            || self.picture_bytes > MAX_PICTURE_BYTES
        {
            return Err(invalid());
        }
        Ok(())
    }

    pub fn header(file: &mut BufReader<fs::File>) -> Result<Self, CmdError> {
        let mut line = Vec::new();
        file.take(MAX_HEADER)
            .read_until(b'\n', &mut line)
            .map_err(failed)?;
        if !line.ends_with(b"\n") {
            return Err(invalid());
        }
        let profile: Self = serde_json::from_slice(&line).map_err(|_| invalid())?;
        profile.validate()?;
        Ok(profile)
    }

    fn summary(&self) -> Value {
        json!({
            "name": self.name, "scheme": self.scheme, "accent": self.accent,
            "wallpaper": self.picture_bytes != 0,
        })
    }
}

fn headers() -> Result<Vec<Profile>, CmdError> {
    let items = match fs::read_dir(folder()) {
        Ok(items) => items,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(Vec::new());
        }
        Err(error) => return Err(failed(error)),
    };
    let mut profiles = Vec::new();
    for item in items {
        let path = item.map_err(failed)?.path();
        if path.extension().is_none_or(|ext| ext != EXTENSION) {
            continue;
        }
        match reader(&path).and_then(|mut file| Profile::header(&mut file)) {
            Ok(profile) if path == local(&profile.name)? => profiles.push(profile),
            Ok(_) => log::warn!("{} has a different profile name", path.display()),
            Err(error) => log::warn!("{}: {}", path.display(), error.msg),
        }
    }
    Ok(profiles)
}

pub fn list() -> Result<Value, CmdError> {
    let mut profiles = headers()?;
    profiles.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(json!({"profiles": profiles.iter().map(Profile::summary).collect::<Vec<_>>()}))
}

#[must_use]
pub fn saved_font_ids(kind: &str) -> Vec<String> {
    let profiles = match headers() {
        Ok(profiles) => profiles,
        Err(error) => {
            log::warn!("reading the fonts of saved profiles: {}", error.msg);
            return Vec::new();
        }
    };
    profiles
        .into_iter()
        .filter_map(|profile| match kind {
            "text" => profile.text,
            "code" => profile.code,
            _ => None,
        })
        .map(|choice| choice.id)
        .collect()
}

fn failed(error: impl Display) -> CmdError {
    CmdError::new("failed", error.to_string())
}

fn invalid() -> CmdError {
    CmdError::bad_request("This isn't a supported Mars appearance profile.".into())
}
