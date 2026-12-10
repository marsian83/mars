use std::path::PathBuf;

use crate::modules::theme::settings_file;
use crate::util::xdg;

const LAYOUT_FILE: &str = "arrangement.toml";
const MONITORS_FILE: &str = "hypr/monitors.lua";

#[must_use]
pub(super) fn layout_path() -> PathBuf {
    settings_file::settings_path().with_file_name(LAYOUT_FILE)
}

#[must_use]
pub(super) fn monitors_path() -> PathBuf {
    xdg::config().join(MONITORS_FILE)
}
