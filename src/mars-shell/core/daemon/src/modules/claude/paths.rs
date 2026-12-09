use std::path::PathBuf;

use crate::util::xdg;

pub(super) const SEEN_FILE_NAME: &str = "claude-seen.json";

pub(super) struct Paths {
    pub(super) sessions: PathBuf,
    pub(super) projects: PathBuf,
    pub(super) seen: PathBuf,
}

pub(super) fn paths() -> Paths {
    let config = std::env::var_os("CLAUDE_CONFIG_DIR")
        .filter(|v| !v.is_empty())
        .map_or_else(|| xdg::home().join(".claude"), PathBuf::from);
    Paths {
        sessions: config.join("sessions"),
        projects: config.join("projects"),
        seen: mars_core_proto::paths::runtime_dir()
            .join("mars-shell")
            .join(SEEN_FILE_NAME),
    }
}
