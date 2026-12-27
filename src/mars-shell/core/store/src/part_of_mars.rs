use std::collections::HashSet;
use std::env;
use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;

use mars_pacman::OwnPackages;

const LISTED_FILE: &str = "mars/store/part-of-mars";
const REMOVED_FILE: &str = "/var/lib/mars-store/removed";
const REMOVED_FILE_OVERRIDE: &str = "MARS_STORE_REMOVED";

#[derive(Default)]
pub(crate) struct PartOfMars {
    own: OwnPackages,
    removed: HashSet<String>,
}

impl PartOfMars {
    #[must_use]
    pub(crate) fn read(pacman_db: &Path) -> PartOfMars {
        let state_home = env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .unwrap_or_else(|| {
                PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".local/state")
            });
        PartOfMars::of(
            OwnPackages::read(pacman_db, &state_home.join(LISTED_FILE)),
            &text_or_empty(&removed_file()),
        )
    }

    fn of(own: OwnPackages, removed: &str) -> PartOfMars {
        PartOfMars {
            own,
            removed: removed.split_whitespace().map(String::from).collect(),
        }
    }

    #[must_use]
    pub(crate) fn includes(&self, package: &str) -> bool {
        (self.own.is_needed(package) || self.own.is_optional(package))
            && !self.removed.contains(package)
    }

    #[must_use]
    pub(crate) fn lets_remove(&self, package: &str) -> bool {
        !self.own.is_needed(package)
    }
}

fn removed_file() -> PathBuf {
    env::var_os(REMOVED_FILE_OVERRIDE).map_or_else(|| PathBuf::from(REMOVED_FILE), PathBuf::from)
}

fn text_or_empty(path: &Path) -> String {
    match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => {
            log::warn!("reading {}: {error}", path.display());
            String::new()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn optional_and_unlisted_packages_may_go_and_removed_ones_leave_mars() {
        let own = OwnPackages::listed("hyprland\nmpv optional\nzen-browser-bin optional\n");
        let mars = PartOfMars::of(own, "mpv\n");
        assert!(mars.includes("hyprland"));
        assert!(mars.includes("zen-browser-bin"));
        assert!(!mars.includes("mpv"));
        assert!(!mars.includes("firefox"));
        assert!(!mars.lets_remove("hyprland"));
        assert!(mars.lets_remove("zen-browser-bin"));
        assert!(mars.lets_remove("firefox"));
    }
}
