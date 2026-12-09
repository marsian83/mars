use std::cmp::Ordering;
use std::collections::HashMap;
use std::env;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use super::vercmp::vercmp;

const HELD_FILE: &str = "/var/lib/mars-boot/held";
const HELD_FILE_OVERRIDE: &str = "MARS_STORE_HELD";
const FIELD_SEPARATOR: char = '\t';

#[derive(Default)]
pub(crate) struct HeldPackages {
    versions: HashMap<String, String>,
}

impl HeldPackages {
    #[must_use]
    pub(crate) fn read_now() -> HeldPackages {
        let path =
            env::var_os(HELD_FILE_OVERRIDE).map_or_else(|| PathBuf::from(HELD_FILE), PathBuf::from);
        HeldPackages::read(&path)
    }

    fn read(path: &Path) -> HeldPackages {
        match fs::read_to_string(path) {
            Ok(text) => HeldPackages::parse(&text),
            Err(error) => {
                if error.kind() != ErrorKind::NotFound {
                    log::warn!("reading {}: {error}", path.display());
                }
                HeldPackages::default()
            }
        }
    }

    #[must_use]
    pub(crate) fn parse(text: &str) -> HeldPackages {
        let versions = text
            .lines()
            .filter_map(|line| line.split_once(FIELD_SEPARATOR))
            .map(|(name, version)| (name.to_string(), version.to_string()))
            .collect();
        HeldPackages { versions }
    }

    #[must_use]
    pub(crate) fn holds_back(&self, name: &str, offered_version: &str) -> bool {
        self.undone_version_holding_back(name, offered_version)
            .is_some()
    }

    #[must_use]
    pub(crate) fn undone_version_holding_back(
        &self,
        name: &str,
        offered_version: &str,
    ) -> Option<&str> {
        self.versions
            .get(name)
            .map(String::as_str)
            .filter(|&undone| vercmp(offered_version, undone) != Ordering::Greater)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_package_is_held_until_a_newer_version_is_offered() {
        let held = HeldPackages::parse("alice\t2.0-1\nbob\t1:1.0-1\n");
        assert!(held.holds_back("alice", "2.0-1"));
        assert!(held.holds_back("alice", "1.9-3"));
        assert!(!held.holds_back("alice", "2.0-2"));
        assert!(held.holds_back("bob", "1:1.0-1"));
        assert!(!held.holds_back("bob", "2:0.1-1"));
        assert!(!held.holds_back("carol", "1.0-1"));
    }

    #[test]
    fn a_held_package_names_the_undone_version() {
        let held = HeldPackages::parse("alice\t2.0-1\n");
        assert_eq!(
            held.undone_version_holding_back("alice", "1.9-3"),
            Some("2.0-1")
        );
        assert_eq!(held.undone_version_holding_back("alice", "2.0-2"), None);
    }

    #[test]
    fn lines_without_a_version_are_ignored() {
        assert!(!HeldPackages::parse("alice\n\n").holds_back("alice", "1-1"));
    }
}
