use std::fs;
use std::io::{self, ErrorKind};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::util::atomic_file::{Link, write_atomically};

const ONLY_THE_USERS: u32 = 0o600;

#[must_use]
pub(super) fn load<T: Default + DeserializeOwned>(path: &Path) -> T {
    let text = match fs::read(path) {
        Ok(text) => text,
        Err(error) => {
            if error.kind() != ErrorKind::NotFound {
                log::warn!("storage: {}: {error}", path.display());
            }
            return T::default();
        }
    };
    serde_json::from_slice(&text).unwrap_or_else(|error| {
        log::warn!("storage: {}: {error}", path.display());
        T::default()
    })
}

pub(super) fn save(path: &Path, what: &impl Serialize) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::OpenOptions::new()
        .append(true)
        .create(true)
        .mode(ONLY_THE_USERS)
        .open(path)?;
    let text = serde_json::to_vec(what).map_err(io::Error::other)?;
    write_atomically(path, &text, Link::Replace)
}
