use std::collections::{HashMap, HashSet};
use std::fs;
use std::num::NonZeroUsize;
use std::path::Path;
use std::thread;

use mars_pacman::desc::sections;
use mars_pacman::{OwnPackages, Record, launchers_in};

use super::super::themed_browser;
use crate::util::installed_package;

const DESC_FILE: &str = "desc";
const FILES_FILE: &str = "files";
const PROGRAMS_FOLDER: &str = "usr/bin/";
const MOST_READERS: usize = 4;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Package {
    pub record: Record,
    pub themed_browser: Option<&'static str>,
    pub launchers: Vec<String>,
}

impl Package {
    fn is_a_bundle(&self) -> bool {
        self.launchers.is_empty()
    }
}

#[derive(Debug, Default)]
pub(super) struct Packages {
    all: Vec<Package>,
    owners: HashMap<String, usize>,
}

impl Packages {
    #[must_use]
    pub(super) fn read(local_database: &Path) -> Packages {
        let folders: Vec<_> = installed_package::folders(local_database).collect();
        let readers = thread::available_parallelism().map_or(1, NonZeroUsize::get);
        let share = folders.len().div_ceil(readers.min(MOST_READERS)).max(1);
        let all = thread::scope(|scope| {
            let reading: Vec<_> = folders
                .chunks(share)
                .map(|folders| {
                    scope.spawn(move || {
                        let read = folders.iter().filter_map(|folder| package(&folder.path));
                        read.collect::<Vec<Package>>()
                    })
                })
                .collect();
            reading
                .into_iter()
                .flat_map(|reader| {
                    reader.join().unwrap_or_else(|_| {
                        log::warn!("apps: a part of pacman's records couldn't be read");
                        Vec::new()
                    })
                })
                .collect()
        });
        Packages::of(all)
    }

    #[must_use]
    fn of(all: Vec<Package>) -> Packages {
        let owners = all
            .iter()
            .enumerate()
            .flat_map(|(at, package)| package.launchers.iter().map(move |id| (id.clone(), at)))
            .collect();
        Packages { all, owners }
    }

    #[must_use]
    pub(super) fn owner_of(&self, launcher: &str) -> Option<&Package> {
        self.owners.get(launcher).map(|&at| &self.all[at])
    }

    #[must_use]
    pub(super) fn asked_for_in_bundles(&self, own: &OwnPackages) -> HashSet<&str> {
        let mut answers: HashMap<&str, Vec<&Package>> = HashMap::new();
        for package in &self.all {
            for name in package.record.answers_to() {
                answers.entry(name).or_default().push(package);
            }
        }
        let mut to_open: Vec<&Package> = self
            .all
            .iter()
            .filter(|package| package.is_a_bundle() && !package.record.is_dependency)
            .filter(|bundle| !own.is_needed(&bundle.record.name))
            .collect();
        let mut asked_for = HashSet::new();
        while let Some(bundle) = to_open.pop() {
            let needs = bundle.record.needs.iter();
            for package in needs
                .filter_map(|name| answers.get(name.as_str()))
                .flatten()
            {
                if asked_for.insert(package.record.name.as_str()) && package.is_a_bundle() {
                    to_open.push(package);
                }
            }
        }
        asked_for
    }
}

#[must_use]
fn package(folder: &Path) -> Option<Package> {
    let files = fs::read(folder.join(FILES_FILE)).ok()?;
    let files = String::from_utf8_lossy(&files);
    let launchers: Vec<String> = launchers_in(&files)
        .map(|path| path.replace('/', "-"))
        .collect();
    let holds_files = sections(&files).any(|section| !section.value.is_empty());
    if launchers.is_empty() && holds_files {
        return None;
    }
    let desc = fs::read(folder.join(DESC_FILE)).ok()?;
    Some(Package {
        themed_browser: themed_browser_in(&files),
        launchers,
        record: Record::of(&String::from_utf8_lossy(&desc)),
    })
}

fn themed_browser_in(files: &str) -> Option<&'static str> {
    files
        .lines()
        .filter_map(|path| path.strip_prefix(PROGRAMS_FOLDER))
        .find_map(themed_browser)
}
