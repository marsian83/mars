use std::env;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

pub const VARIABLE: &str = "MARS_PREFIX";
const DEFAULT: &str = "/usr";

static PREFIX: LazyLock<PathBuf> = LazyLock::new(|| {
    env::var_os(VARIABLE)
        .filter(|prefix| !prefix.is_empty())
        .map_or_else(|| PathBuf::from(DEFAULT), PathBuf::from)
});

#[must_use]
pub fn prefix() -> &'static Path {
    &PREFIX
}

#[must_use]
pub fn share() -> PathBuf {
    prefix().join("share/mars")
}

#[must_use]
pub fn lib() -> PathBuf {
    prefix().join("lib/mars")
}

#[must_use]
pub fn bin() -> PathBuf {
    prefix().join("bin")
}

#[must_use]
pub fn libexec() -> PathBuf {
    lib().join("libexec")
}

#[must_use]
pub fn plugins() -> PathBuf {
    lib().join("plugins")
}

#[must_use]
pub fn scripts() -> PathBuf {
    lib().join("bin")
}

#[must_use]
pub fn shims() -> PathBuf {
    lib().join("shims")
}
