use std::env;
use std::fs;
use std::path::PathBuf;

use super::xdg;

const MARS_THEME_FROM_HOME: &str = ".local/share/mars/bin/mars-theme";
const REPO_ABOVE_MARS_THEME: usize = 6;

#[must_use]
pub fn repo_dir() -> Option<PathBuf> {
    if let Some(repo) = env::var_os("MARS_DOTFILES").filter(|repo| !repo.is_empty()) {
        return Some(PathBuf::from(repo));
    }
    let script = fs::canonicalize(xdg::home().join(MARS_THEME_FROM_HOME)).ok()?;
    Some(script.ancestors().nth(REPO_ABOVE_MARS_THEME)?.to_path_buf())
}
