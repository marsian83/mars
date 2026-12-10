mod news;
mod pacman_print;
mod planner;
mod private_sync;

use std::env;
use std::path::PathBuf;

pub(crate) use news::mark_read;
pub(crate) use planner::Change;
pub(crate) use planner::KeptPlans;
pub(crate) use planner::Planned;
pub(crate) use planner::Planner;

const CURATED_FILE: &str = "mars/store/curated.toml";

pub(crate) fn curated_file() -> PathBuf {
    user_folder("XDG_DATA_HOME", ".local/share").join(CURATED_FILE)
}

pub(crate) fn user_folder(variable: &str, under_home: &str) -> PathBuf {
    env::var_os(variable)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(under_home))
}
