use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use super::autostart_file::AutostartFile;
use super::places::Places;

const DESKTOP_SUFFIX: &str = ".desktop";
const SKIPPED_NAMES: [&str; 3] = ["lost+found", "aquota.user", "aquota.group"];
const BACKUP_EXTENSIONS: [&str; 17] = [
    "rpmnew",
    "rpmsave",
    "rpmorig",
    "dpkg-old",
    "dpkg-new",
    "dpkg-tmp",
    "dpkg-dist",
    "dpkg-bak",
    "dpkg-backup",
    "dpkg-remove",
    "ucf-new",
    "ucf-old",
    "ucf-dist",
    "swp",
    "bak",
    "old",
    "new",
];

#[derive(Debug)]
pub(super) struct Found {
    pub name: String,
    pub user: Option<AutostartFile>,
    pub system: Vec<AutostartFile>,
}

impl Found {
    #[must_use]
    pub(super) fn in_effect(&self) -> Option<&AutostartFile> {
        self.user.as_ref().or(self.system.first())
    }

    #[must_use]
    pub(super) fn unit_stem(&self) -> &str {
        unit_stem(&self.name)
    }

    #[must_use]
    pub(super) fn desktop_ids(&self) -> Vec<String> {
        let mut ids = vec![format!("{}{DESKTOP_SUFFIX}", self.unit_stem())];
        let linked_to = self
            .user
            .iter()
            .chain(&self.system)
            .filter_map(|file| fs::canonicalize(&file.path).ok())
            .filter_map(|target| Some(target.file_name()?.to_string_lossy().into_owned()));
        ids.extend(linked_to);
        ids
    }
}

#[must_use]
pub(super) fn found(places: &Places) -> Vec<Found> {
    let mut by_unit: BTreeMap<String, Found> = BTreeMap::new();
    for (name, path) in regular_files(&places.user) {
        by_unit
            .entry(unit_stem(&name).to_string())
            .or_insert_with(|| Found {
                name,
                user: Some(AutostartFile::read(path)),
                system: Vec::new(),
            });
    }
    for folder in &places.system {
        for (name, path) in regular_files(folder) {
            by_unit
                .entry(unit_stem(&name).to_string())
                .or_insert_with(|| Found {
                    name,
                    user: None,
                    system: Vec::new(),
                })
                .system
                .push(AutostartFile::read(path));
        }
    }
    by_unit.into_values().collect()
}

fn regular_files(folder: &Path) -> Vec<(String, PathBuf)> {
    let Ok(listing) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut files: Vec<(String, PathBuf)> = listing
        .flatten()
        .filter_map(|item| {
            let name = item.file_name().into_string().ok()?;
            let path = item.path();
            let regular = fs::metadata(&path).is_ok_and(|metadata| metadata.is_file());
            (regular && !skipped_name(&name)).then_some((name, path))
        })
        .collect();
    files.sort();
    files
}

fn skipped_name(name: &str) -> bool {
    if name.starts_with('.') || name.ends_with('~') || SKIPPED_NAMES.contains(&name) {
        return true;
    }
    name.rsplit_once('.')
        .is_some_and(|(_, extension)| BACKUP_EXTENSIONS.contains(&extension))
}

fn unit_stem(name: &str) -> &str {
    name.strip_suffix(DESKTOP_SUFFIX).unwrap_or(name)
}
