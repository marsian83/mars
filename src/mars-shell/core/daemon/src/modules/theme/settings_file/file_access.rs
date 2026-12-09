use std::fs;
use std::io::{self, Write};
use std::os::fd::OwnedFd;
use std::path::{Path, PathBuf};

use rustix::fs::{FlockOperation, Mode, OFlags};
use toml_edit::DocumentMut;

use super::keys::FILE_NAME;
use super::types::SettingsError;
use crate::util::xdg;

#[must_use]
pub(in crate::modules) fn settings_path() -> PathBuf {
    xdg::config().join("mars").join(FILE_NAME)
}

pub(super) fn io_error(path: &Path) -> impl FnOnce(io::Error) -> SettingsError + '_ {
    move |source| SettingsError::Io {
        path: path.to_path_buf(),
        source,
    }
}

pub(super) fn document(path: &Path) -> Result<DocumentMut, SettingsError> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(io_error(path)(error)),
    };
    text.parse().map_err(|source| SettingsError::Broken {
        path: path.to_path_buf(),
        source,
    })
}

pub(crate) fn locked_folder(path: &Path) -> Result<OwnedFd, SettingsError> {
    let folder = path.parent().expect("a settings file is in a folder");
    fs::create_dir_all(folder).map_err(io_error(folder))?;
    let folder_lock = rustix::fs::open(
        folder,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(|errno| io_error(folder)(errno.into()))?;
    rustix::fs::flock(&folder_lock, FlockOperation::LockExclusive)
        .map_err(|errno| io_error(folder)(errno.into()))?;
    Ok(folder_lock)
}

pub(crate) fn copied_tables(to: &Path, from: &Path, names: &[&str]) -> Result<(), SettingsError> {
    let source = document(from)?;
    let folder_lock = locked_folder(to)?;
    let mut document = document(to)?;
    for name in names {
        match source.get(name) {
            Some(table) => {
                document.insert(name, table.clone());
            }
            None => {
                document.remove(name);
            }
        }
    }
    replace_atomically(to, &document.to_string())?;
    drop(folder_lock);
    Ok(())
}

pub(super) fn replace_atomically(path: &Path, text: &str) -> Result<(), SettingsError> {
    let temporary = path.with_file_name(format!(".{FILE_NAME}.{}.tmp", std::process::id()));
    let written = fs::File::create(&temporary).and_then(|mut file| {
        file.write_all(text.as_bytes())?;
        file.sync_all()
    });
    let renamed = written.and_then(|()| fs::rename(&temporary, path));
    if let Err(error) = renamed {
        if let Err(cleanup) = fs::remove_file(&temporary) {
            log::debug!("{}: {cleanup}", temporary.display());
        }
        return Err(io_error(path)(error));
    }
    Ok(())
}
