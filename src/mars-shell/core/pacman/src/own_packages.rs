use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::Path;

use crate::desc::sections;
use crate::relation::Relation;

pub const LISTED_BY_A_CHECKOUT: &str = "mars/store/part-of-mars";
const LOCAL_FOLDER: &str = "local";
const DESC_FILE: &str = "desc";
const WHOLE_DESKTOP: &str = "mars";
const ALWAYS_KEPT: [&str; 11] = [
    WHOLE_DESKTOP,
    "base",
    "linux-zen",
    "linux-zen-headers",
    "linux-firmware",
    "amd-ucode",
    "intel-ucode",
    "btrfs-progs",
    "dosfstools",
    "efibootmgr",
    "sbctl",
];
const HARDWARE_FIX_PREFIX: &str = "mars-hw-";
const NEEDED_FIELD: &str = "DEPENDS";
const OPTIONAL_FIELD: &str = "OPTDEPENDS";
const OPTIONAL_MARK: &str = "optional";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OwnPackages {
    needed: HashSet<String>,
    optional: HashSet<String>,
    listed_by_a_checkout: bool,
}

impl OwnPackages {
    #[must_use]
    pub fn read(pacman_db: &Path, listed_by_a_checkout: &Path) -> OwnPackages {
        match installed_desktop(&pacman_db.join(LOCAL_FOLDER)) {
            Some(desc) => OwnPackages::of_desktop(&desc),
            None => OwnPackages::listed(&text_or_empty(listed_by_a_checkout)),
        }
    }

    #[must_use]
    pub fn is_needed(&self, package: &str) -> bool {
        self.needed.contains(package)
            || ALWAYS_KEPT.contains(&package)
            || package.starts_with(HARDWARE_FIX_PREFIX)
    }

    #[must_use]
    pub fn is_optional(&self, package: &str) -> bool {
        self.optional.contains(package)
    }

    #[must_use]
    pub fn is_listed_by_a_checkout(&self) -> bool {
        self.listed_by_a_checkout
    }

    fn of_desktop(desc: &str) -> OwnPackages {
        let mut own = OwnPackages::default();
        for section in sections(desc) {
            match section.key {
                NEEDED_FIELD => own.needed = names(section.value, |line| Relation::of(line).name),
                OPTIONAL_FIELD => {
                    own.optional = names(section.value, |line| {
                        line.split_once(": ").map_or(line, |(name, _why)| name)
                    });
                }
                _ => {}
            }
        }
        own
    }

    #[must_use]
    pub fn listed(text: &str) -> OwnPackages {
        let mut own = OwnPackages {
            listed_by_a_checkout: true,
            ..OwnPackages::default()
        };
        for line in text.lines() {
            let mut words = line.split_whitespace();
            let Some(name) = words.next() else { continue };
            if words.next() == Some(OPTIONAL_MARK) {
                own.optional.insert(name.to_string());
            } else {
                own.needed.insert(name.to_string());
            }
        }
        own
    }
}

fn names(list: &str, name: impl Fn(&str) -> &str) -> HashSet<String> {
    list.lines().map(|line| name(line).to_string()).collect()
}

fn installed_desktop(local: &Path) -> Option<String> {
    let folders = fs::read_dir(local)
        .inspect_err(|error| log::warn!("reading {}: {error}", local.display()))
        .ok()?;
    let folder = folders
        .flatten()
        .find(|entry| entry.file_name().to_str().and_then(package_of) == Some(WHOLE_DESKTOP))?;
    let desc = folder.path().join(DESC_FILE);
    fs::read_to_string(&desc)
        .inspect_err(|error| log::warn!("reading {}: {error}", desc.display()))
        .ok()
}

fn package_of(folder: &str) -> Option<&str> {
    let (rest, _release) = folder.rsplit_once('-')?;
    let (name, _version) = rest.rsplit_once('-')?;
    Some(name)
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
    use std::env;
    use std::path::PathBuf;
    use std::process;

    use super::*;

    const DESKTOP: &str = "%NAME%\nmars\n\n%VERSION%\n2026.12.24.3-1\n\n\
        %DEPENDS%\nmars-shell=2026.12.24.3\nfoot\nqt6-base>=6.10\n\n\
        %OPTDEPENDS%\nmpv: plays video and audio files\ndnsmasq\n\n";
    const LIST: &str = "hyprland\nmpv optional\n\n";

    fn machine(name: &str, packages: &[(&str, &str)]) -> PathBuf {
        let root = env::temp_dir().join(format!("mars-own-packages-{}-{name}", process::id()));
        fs::create_dir_all(root.join(LOCAL_FOLDER)).unwrap();
        for (folder, desc) in packages {
            let folder = root.join(LOCAL_FOLDER).join(folder);
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join(DESC_FILE), desc).unwrap();
        }
        root
    }

    fn own(needed: &[&str], optional: &[&str]) -> OwnPackages {
        let owned = |names: &[&str]| names.iter().map(ToString::to_string).collect();
        OwnPackages {
            needed: owned(needed),
            optional: owned(optional),
            listed_by_a_checkout: false,
        }
    }

    #[test]
    fn an_installed_machine_has_its_list_in_the_mars_package() {
        let desktop = ("mars-2026.12.24.3-1", DESKTOP);
        let other = ("mars-shell-2026.12.24.3-1", "%NAME%\nmars-shell\n\n");
        let root = machine("installed", &[other, desktop]);
        let read = OwnPackages::read(&root, &root.join("no-list"));
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(
            read,
            own(&["mars-shell", "foot", "qt6-base"], &["mpv", "dnsmasq"])
        );
    }

    #[test]
    fn what_the_root_helper_never_removes_is_needed_and_nothing_else_is_made_up() {
        const HELPER: &str = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../../root/etc/mars/store-helper"
        ));
        let (_, kept) = HELPER.split_once("KEPT = frozenset((").unwrap();
        let (kept, _) = kept.split_once("))").unwrap();
        let kept: HashSet<&str> = kept.split('"').skip(1).step_by(2).collect();
        assert_eq!(kept, ALWAYS_KEPT.into_iter().collect());
        let mars = OwnPackages::default();
        assert!(mars.is_needed("linux-zen"));
        assert!(mars.is_needed("mars-hw-lidless"));
        assert!(!mars.is_needed("mars-ext-notes"));
    }

    #[test]
    fn a_checkout_has_it_in_the_file_setup_wrote() {
        let root = machine("checkout", &[("mars-shell-1-1", "%NAME%\nmars-shell\n\n")]);
        let list = root.join("part-of-mars");
        fs::write(&list, LIST).unwrap();
        let read = OwnPackages::read(&root, &list);
        fs::remove_dir_all(&root).unwrap();
        assert!(read.is_listed_by_a_checkout());
        assert_eq!(
            read,
            OwnPackages {
                listed_by_a_checkout: true,
                ..own(&["hyprland"], &["mpv"])
            }
        );
    }
}
