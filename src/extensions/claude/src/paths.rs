use std::path::PathBuf;

use crate::places::Places;

pub(super) const SEEN_FILE_NAME: &str = "claude-seen.json";

pub(super) struct Paths {
    pub(super) config: PathBuf,
    pub(super) sessions: PathBuf,
    pub(super) projects: PathBuf,
    pub(super) seen: PathBuf,
    pub(super) own: PathBuf,
    pub(super) home: String,
    pub(super) runtime: PathBuf,
    pub(super) ssh_config: PathBuf,
}

impl Paths {
    #[must_use]
    pub(super) fn of(places: &Places) -> Paths {
        Paths {
            config: places.claude_config.clone(),
            sessions: places.claude_config.join("sessions"),
            projects: places.claude_config.join("projects"),
            seen: places.state.join(SEEN_FILE_NAME),
            own: places.state.clone(),
            home: places.home.to_string_lossy().into_owned(),
            runtime: places.runtime.clone(),
            ssh_config: places.home.join(".ssh/config"),
        }
    }
}
