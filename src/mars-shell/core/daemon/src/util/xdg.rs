use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use crate::options;

#[must_use]
pub fn home() -> PathBuf {
    PathBuf::from(env::var_os("HOME").unwrap_or_default())
}

#[must_use]
fn dir(variable: &str, under_home: &str) -> PathBuf {
    env::var_os(variable)
        .filter(|dir| !dir.is_empty())
        .map_or_else(|| home().join(under_home), PathBuf::from)
}

#[must_use]
pub fn tilde(path: &Path) -> String {
    let home = home();
    match path.strip_prefix(&home) {
        Ok(rest) if !home.as_os_str().is_empty() => format!("~/{}", rest.display()),
        _ => path.display().to_string(),
    }
}

#[must_use]
pub fn config() -> PathBuf {
    dir("XDG_CONFIG_HOME", ".config")
}

#[must_use]
pub fn data() -> PathBuf {
    dir("XDG_DATA_HOME", ".local/share")
}

#[must_use]
pub fn state() -> PathBuf {
    dir("XDG_STATE_HOME", ".local/state")
}

#[must_use]
pub fn cache() -> PathBuf {
    dir("XDG_CACHE_HOME", ".cache")
}

#[must_use]
pub fn user_state() -> PathBuf {
    user_dir("XDG_STATE_HOME", ".local/state")
}

#[must_use]
pub fn user_cache() -> PathBuf {
    user_dir("XDG_CACHE_HOME", ".cache")
}

#[must_use]
pub fn runtime() -> PathBuf {
    mars_core_proto::paths::runtime_dir()
}

pub struct UserDir {
    pub key: String,
    pub path: PathBuf,
}

#[must_use]
fn user_dirs_file() -> PathBuf {
    config().join("user-dirs.dirs")
}

#[must_use]
pub fn user_dirs() -> Vec<UserDir> {
    let home = home();
    let Ok(text) = fs::read_to_string(user_dirs_file()) else {
        return Vec::new();
    };
    text.lines()
        .filter_map(|line| {
            let (variable, value) = line.trim().split_once('=')?;
            let key = variable.strip_prefix("XDG_")?.strip_suffix("_DIR")?;
            let quoted = value.trim().trim_matches('"');
            let path = match quoted.strip_prefix("$HOME") {
                Some(rest) => home.join(rest.trim_start_matches('/')),
                None => PathBuf::from(quoted),
            };
            Some(UserDir {
                key: key.to_string(),
                path,
            })
        })
        .collect()
}

#[must_use]
pub fn user_dir_named(key: &str) -> Option<PathBuf> {
    user_dirs()
        .into_iter()
        .find(|dir| dir.key == key)
        .map(|dir| dir.path)
}

fn user_dir(variable: &str, under_home: &str) -> PathBuf {
    options::user_dir(variable)
        .filter(|dir| !dir.is_empty())
        .map_or_else(|| home().join(under_home), PathBuf::from)
}
