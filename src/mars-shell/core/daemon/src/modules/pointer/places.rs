use std::path::PathBuf;

use crate::util::xdg;

const CACHE_FOLDER: &str = "mars/pointers";
const ARCHIVES: &str = "archives";
const CARDS: &str = "cards";
const WORK: &str = "work";
const ICONS: &str = "icons";
const DEFAULT_THEME_FILE: &str = "default/index.theme";
const STATE_FILE: &str = "mars/pointer";

#[derive(Clone, Debug)]
pub(super) struct Places {
    pub archives: PathBuf,
    pub cards: PathBuf,
    pub work: PathBuf,
    pub icons: PathBuf,
    pub imports: PathBuf,
    pub default_theme_file: PathBuf,
    pub state_file: PathBuf,
}

impl Places {
    #[must_use]
    pub(super) fn of_this_core() -> Places {
        let cache = xdg::cache().join(CACHE_FOLDER);
        let icons = xdg::data().join(ICONS);
        Places {
            archives: cache.join(ARCHIVES),
            cards: cache.join(CARDS),
            work: cache.join(WORK),
            default_theme_file: icons.join(DEFAULT_THEME_FILE),
            icons,
            imports: xdg::data().join("mars/pointers"),
            state_file: xdg::user_state().join(STATE_FILE),
        }
    }
}
