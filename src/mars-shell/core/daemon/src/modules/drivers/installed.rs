use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use mars_pacman::Relation;

use crate::util::installed_package;

const DESC: &str = "desc";
const NAME_FIELD: &str = "%NAME%";
const VERSION_FIELD: &str = "%VERSION%";
const INSTALL_DATE_FIELD: &str = "%INSTALLDATE%";
const PROVIDES_FIELD: &str = "%PROVIDES%";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct InstalledPackage {
    pub(super) version: String,
    pub(super) installed_at: i64,
    provides: Vec<String>,
}

#[derive(Debug, Default)]
pub(super) struct Installed {
    names: HashSet<String>,
    read: HashMap<String, InstalledPackage>,
}

impl Installed {
    #[must_use]
    pub(super) fn has(&self, name: &str) -> bool {
        self.names.contains(name)
    }

    #[must_use]
    pub(super) fn package(&self, name: &str) -> Option<&InstalledPackage> {
        self.read.get(name)
    }

    #[must_use]
    pub(super) fn has_provider_of(&self, provided: &str) -> bool {
        self.read
            .values()
            .flat_map(|package| &package.provides)
            .any(|provides| Relation::of(provides).name == provided)
    }

    pub(super) fn versions(&self) -> impl Iterator<Item = (&str, &str)> {
        self.read
            .iter()
            .map(|(name, package)| (name.as_str(), package.version.as_str()))
    }
}

#[must_use]
pub(super) fn read(local: &Path, wanted: impl Fn(&str) -> bool) -> Installed {
    let mut installed = Installed::default();
    for folder in installed_package::folders(local) {
        if wanted(&folder.name)
            && let Some(package) = described(&folder.path.join(DESC), &folder.name)
        {
            installed.read.insert(folder.name.clone(), package);
        }
        installed.names.insert(folder.name);
    }
    installed
}

fn described(desc: &Path, name: &str) -> Option<InstalledPackage> {
    let text = fs::read_to_string(desc).ok()?;
    let field = |header: &str| {
        let mut lines = text.lines();
        lines.find(|line| *line == header)?;
        lines.next()
    };
    if field(NAME_FIELD)? != name {
        return None;
    }
    let provides = text
        .lines()
        .skip_while(|line| *line != PROVIDES_FIELD)
        .skip(1)
        .take_while(|line| !line.is_empty())
        .map(String::from)
        .collect();
    Some(InstalledPackage {
        version: field(VERSION_FIELD)?.to_string(),
        installed_at: field(INSTALL_DATE_FIELD)?.parse().ok()?,
        provides,
    })
}
