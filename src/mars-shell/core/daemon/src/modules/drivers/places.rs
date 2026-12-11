use std::path::{Path, PathBuf};

use crate::util;
use crate::util::installed_package;

const STATE_FOLDER: &str = "var/lib/mars-drivers";

#[derive(Clone, Debug)]
pub(super) struct Places {
    root: PathBuf,
    pacman_db: PathBuf,
}

impl Places {
    #[must_use]
    pub(super) fn from_env() -> Places {
        let root = util::system_root();
        let pacman_db = installed_package::pacman_database(&root);
        Places { root, pacman_db }
    }

    #[cfg(test)]
    #[must_use]
    pub(super) fn under(root: PathBuf) -> Places {
        let pacman_db = root.join(installed_package::PACMAN_DATABASE);
        Places { root, pacman_db }
    }

    #[must_use]
    pub(super) fn system(&self, absolute: &str) -> PathBuf {
        self.root.join(absolute.trim_start_matches('/'))
    }

    #[must_use]
    pub(super) fn pacman_db(&self) -> &Path {
        &self.pacman_db
    }

    #[must_use]
    pub(super) fn pacman_local(&self) -> PathBuf {
        installed_package::local_database(&self.pacman_db)
    }

    #[must_use]
    pub(super) fn state_folder(&self) -> PathBuf {
        self.root.join(STATE_FOLDER)
    }
}
