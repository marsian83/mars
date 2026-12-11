use std::env;
use std::fs;
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::Path;
use std::path::PathBuf;

use mars_link_core::write_private_atomic;
use serde::Serialize;
use serde::de::DeserializeOwned;

const PRIVATE_DIR: u32 = 0o700;
const RUNTIME_DIR: &str = "XDG_RUNTIME_DIR";
const RUNTIME_FOLDER: &str = "mars-link";

pub(crate) fn runtime_file(name: &str) -> Option<PathBuf> {
    let folder = PathBuf::from(env::var_os(RUNTIME_DIR)?).join(RUNTIME_FOLDER);
    Some(folder.join(name))
}

pub(crate) fn read_json<T: DeserializeOwned>(path: &Path) -> io::Result<Option<T>> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

pub(crate) fn write_private_json<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    let text = serde_json::to_vec_pretty(value).map_err(io::Error::other)?;
    if let Some(dir) = path.parent() {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(PRIVATE_DIR)
            .create(dir)?;
    }
    write_private_atomic(path, &text)
}
