use std::env;
use std::path::PathBuf;

#[must_use]
pub fn system_root() -> PathBuf {
    env::var_os("MARS_SYSROOT")
        .filter(|root| !root.is_empty())
        .map_or_else(|| PathBuf::from("/"), PathBuf::from)
}
