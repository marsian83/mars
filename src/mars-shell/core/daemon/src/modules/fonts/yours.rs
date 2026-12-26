use std::fs;
use std::io;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use mars_fetch::http;
use serde_json::{Value, json};
use sha1::{Digest, Sha1};

use super::catalog::PICKED_FILE_ID;
use super::font_kind::FontKind;
use super::install_error::InstallError;
use crate::util::fontconfig;
use crate::util::xdg;

const YOURS_FOLDER: &str = "mars/fonts";
const YOURS_ID_PREFIX: &str = "file:";
const FONT_EXTENSIONS: [&str; 2] = ["ttf", "otf"];
const PART: &str = "part";
const HASHED_CHUNK_BYTES: usize = 64 * 1024;
const DIGEST_LENGTH: usize = 40;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct YourFont {
    pub id: String,
    pub family: String,
    pub file: PathBuf,
}

impl YourFont {
    #[must_use]
    pub(super) fn json(&self) -> Value {
        json!({"id": self.id, "family": self.family, "file": self.file})
    }
}

#[must_use]
pub(super) fn yours_folder(kind: FontKind) -> PathBuf {
    xdg::data().join(YOURS_FOLDER).join(kind.as_str())
}

#[must_use]
pub(super) fn is_picked_id(id: &str) -> bool {
    id == PICKED_FILE_ID || id.starts_with(YOURS_ID_PREFIX)
}

#[must_use]
pub(super) fn id_of(file: &Path) -> String {
    let stem = file.file_stem().unwrap_or_default().to_string_lossy();
    format!("{YOURS_ID_PREFIX}{stem}")
}

#[must_use]
pub(super) fn is_font_of(file: &Path, picked_id: &str) -> bool {
    let named_as_font = file
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(is_kept_name);
    named_as_font && (picked_id == PICKED_FILE_ID || id_of(file) == picked_id)
}

pub(super) fn digest(id: &str) -> Option<&str> {
    let digest = id.strip_prefix(YOURS_ID_PREFIX)?;
    (digest.len() == DIGEST_LENGTH
        && digest
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')))
    .then_some(digest)
}

pub(super) fn file_names(id: &str) -> impl Iterator<Item = String> {
    digest(id)
        .into_iter()
        .flat_map(|digest| FONT_EXTENSIONS.map(|extension| format!("{digest}.{extension}")))
}

pub(super) fn installed_file(folder: &Path, id: &str) -> Option<PathBuf> {
    file_names(id)
        .map(|name| folder.join(name))
        .find(|path| path.symlink_metadata().is_ok_and(|info| info.is_file()))
}

pub(super) async fn removed_copies(folder: &Path, id: &str) -> Result<bool, InstallError> {
    let mut removed = false;
    for name in file_names(id) {
        let file = folder.join(name);
        match tokio::fs::remove_file(&file).await {
            Ok(()) => removed = true,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(InstallError::io(&file)(error)),
        }
    }
    Ok(removed)
}

fn is_kept_name(name: &str) -> bool {
    !name.starts_with('.')
        && Path::new(name)
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| FONT_EXTENSIONS.contains(&extension))
}

fn newest_first(folder: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut files: Vec<(SystemTime, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_str().is_some_and(is_kept_name))
        .filter_map(|entry| {
            let modified = entry.metadata().ok()?.modified().ok()?;
            Some((modified, entry.path()))
        })
        .collect();
    files.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    files.into_iter().map(|(_, file)| file).collect()
}

pub(super) async fn listed(folder: PathBuf) -> Vec<YourFont> {
    let files = tokio::task::spawn_blocking(move || newest_first(&folder))
        .await
        .unwrap_or_default();
    let mut yours = Vec::with_capacity(files.len());
    for file in files {
        let Some(family) = fontconfig::font_family(&file).await else {
            continue;
        };
        yours.push(YourFont {
            id: id_of(&file),
            family,
            file,
        });
    }
    yours
}

fn font_extension(file: &Path) -> Option<String> {
    let extension = file.extension()?.to_str()?.to_ascii_lowercase();
    FONT_EXTENSIONS
        .contains(&extension.as_str())
        .then_some(extension)
}

fn not_font(file: &Path) -> InstallError {
    let name = file.file_name().unwrap_or(file.as_os_str());
    InstallError::NotFont(name.to_string_lossy().into_owned())
}

pub(super) async fn kept(folder: &Path, chosen: &Path) -> Result<PathBuf, InstallError> {
    let extension = font_extension(chosen).ok_or_else(|| not_font(chosen))?;
    let hashed = chosen.to_path_buf();
    let sha = tokio::task::spawn_blocking(move || content_sha1(&hashed))
        .await?
        .map_err(InstallError::io(chosen))?;
    let kept = folder.join(format!("{sha}.{extension}"));
    if tokio::fs::try_exists(&kept).await.unwrap_or(false) {
        let touched = kept.clone();
        tokio::task::spawn_blocking(move || brought_forward(&touched)).await?;
        return Ok(kept);
    }
    tokio::fs::create_dir_all(folder)
        .await
        .map_err(InstallError::io(folder))?;
    let part = folder.join(format!(".{sha}.{PART}"));
    let copied = tokio::fs::copy(chosen, &part).await;
    let checked = match copied {
        Ok(_) => fontconfig::font_family(&part)
            .await
            .ok_or_else(|| not_font(chosen)),
        Err(error) => Err(InstallError::io(chosen)(error)),
    };
    let moved_in = match checked {
        Ok(_) => tokio::fs::rename(&part, &kept)
            .await
            .map_err(InstallError::io(&kept)),
        Err(error) => Err(error),
    };
    if let Err(error) = moved_in {
        removed(&part).await;
        return Err(error);
    }
    Ok(kept)
}

fn brought_forward(file: &Path) {
    let touched = fs::File::options()
        .append(true)
        .open(file)
        .and_then(|opened| opened.set_modified(SystemTime::now()));
    if let Err(error) = touched {
        log::debug!("{}: {error}", file.display());
    }
}

pub(super) async fn removed(file: &Path) {
    match tokio::fs::remove_file(file).await {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => log::warn!("{}: {error}", file.display()),
    }
}

pub(super) fn content_sha1(file: &Path) -> io::Result<String> {
    let mut reader = fs::File::open(file)?;
    let mut hasher = Sha1::new();
    let mut chunk = vec![0; HASHED_CHUNK_BYTES];
    loop {
        let read = reader.read(&mut chunk)?;
        if read == 0 {
            return Ok(http::hex(&hasher.finalize()));
        }
        hasher.update(&chunk[..read]);
    }
}
