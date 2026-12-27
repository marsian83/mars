use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use mars_pacman::vercmp;

use super::in_use::Running;

const DOWNLOADS: &str = "var/cache/pacman/pkg";
const INSTALLED: &str = "var/lib/pacman/local";
const LOCK: &str = "var/lib/pacman/db.lck";
const JOB_NOTE: &str = "var/lib/mars-store/job";
const CUT_OFF: &str = "var/lib/mars-boot/cut-off";
const JOBS: &str = "sys/fs/cgroup/system.slice";
const JOB: &str = "mars-store-job-";
const PACKAGE_FILE: &str = ".pkg.tar";
const SIGNATURE: &str = ".sig";
const NEWEST_KEPT: usize = 2;
const WRITTEN_BY_OTHERS: u32 = 0o022;
const BLOCK_BYTES: u64 = 512;
pub(super) const PACMAN: &str = "pacman";
const REPAIR: &str = "repair";
const LOCKED: &str = "locked";

struct Package {
    name: String,
    version: String,
}

impl Package {
    fn of_a_file(file: &str) -> Option<Package> {
        let (named, packed) = file.rsplit_once(PACKAGE_FILE)?;
        let is_whole = packed.is_empty()
            || packed.strip_prefix('.').is_some_and(|kind| {
                !kind.is_empty()
                    && kind
                        .bytes()
                        .all(|byte| byte == b'_' || byte.is_ascii_alphanumeric())
            });
        let (named, built_for) = named.rsplit_once('-')?;
        (is_whole && !built_for.is_empty())
            .then(|| Package::of_a_folder(named))
            .flatten()
    }

    fn of_a_folder(folder: &str) -> Option<Package> {
        let (rest, release) = folder.rsplit_once('-')?;
        let (name, version) = rest.rsplit_once('-')?;
        let is_whole = [name, version, release].iter().all(|part| !part.is_empty());
        is_whole.then(|| Package {
            name: name.to_string(),
            version: format!("{version}-{release}"),
        })
    }
}

#[must_use]
pub(super) fn held_by(root: &Path, running: Option<&Running>) -> Option<&'static str> {
    let jobs = names_in(&root.join(JOBS));
    let has_a_note = root.join(JOB_NOTE).exists();
    if has_a_note && jobs.iter().any(|unit| unit.starts_with(JOB)) {
        return Some(PACMAN);
    }
    if has_a_note || root.join(CUT_OFF).exists() {
        return Some(REPAIR);
    }
    root.join(LOCK).exists().then(|| {
        if running.is_none_or(Running::has_pacman) {
            PACMAN
        } else {
            LOCKED
        }
    })
}

#[must_use]
pub(super) fn to_spare(root: &Path) -> u64 {
    let installed = installed(root);
    if installed.is_empty() || !belongs_to_the_system_alone(root) {
        return 0;
    }
    downloads(root)
        .into_iter()
        .map(|(name, versions)| match installed.get(&name) {
            Some(installed) => behind_the_way_back(versions, installed),
            None => versions.values().sum(),
        })
        .sum()
}

fn behind_the_way_back(versions: BTreeMap<String, u64>, installed: &str) -> u64 {
    let mut versions: Vec<_> = versions.into_iter().collect();
    versions.sort_by(|(one, _), (other, _)| vercmp(other, one));
    let before = versions
        .iter()
        .position(|(version, _)| vercmp(version, installed).is_lt());
    let others = versions.iter().enumerate().skip(NEWEST_KEPT);
    others
        .filter(|(at, (version, _))| Some(*at) != before && version != installed)
        .map(|(_, (_, bytes))| bytes)
        .sum()
}

fn belongs_to_the_system_alone(root: &Path) -> bool {
    let Ok(owner) = fs::symlink_metadata(root).map(|root| root.uid()) else {
        return false;
    };
    let folder = root.join(DOWNLOADS);
    let mut steps = folder.ancestors().take_while(|step| step.starts_with(root));
    steps.all(|step| {
        fs::symlink_metadata(step).is_ok_and(|step| {
            step.is_dir() && step.uid() == owner && step.mode() & WRITTEN_BY_OTHERS == 0
        })
    })
}

fn names_in(folder: &Path) -> Vec<String> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    entries
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect()
}

fn downloads(root: &Path) -> BTreeMap<String, BTreeMap<String, u64>> {
    let folder = root.join(DOWNLOADS);
    let mut downloads: BTreeMap<String, BTreeMap<String, u64>> = BTreeMap::new();
    for file in names_in(&folder) {
        let Some(package) = Package::of_a_file(&file) else {
            continue;
        };
        let path = folder.join(&file);
        if !fs::symlink_metadata(&path).is_ok_and(|known| known.is_file()) {
            continue;
        }
        let bytes = freed_by(&path) + freed_by(&folder.join(format!("{file}{SIGNATURE}")));
        let versions = downloads.entry(package.name).or_default();
        *versions.entry(package.version).or_default() += bytes;
    }
    downloads
}

fn freed_by(file: &Path) -> u64 {
    fs::symlink_metadata(file)
        .ok()
        .filter(|known| known.is_file() && known.nlink() == 1)
        .map_or(0, |known| known.blocks() * BLOCK_BYTES)
}

fn installed(root: &Path) -> HashMap<String, String> {
    names_in(&root.join(INSTALLED))
        .iter()
        .filter_map(|folder| Package::of_a_folder(folder))
        .map(|package| (package.name, package.version))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::fs::Permissions;
    use std::os::unix::fs::PermissionsExt;

    use super::*;
    use crate::modules::storage::counting::made_up_home::World;

    fn with_downloads(name: &str, files: &[&str]) -> World {
        let world = World::new(name);
        for file in files {
            world.file(&format!(".root/{DOWNLOADS}/{file}"), 1);
        }
        for package in ["alice-2-1", "bob-1-1", "charlie-10-1", "dave-9-1"] {
            world.text(&format!(".root/{INSTALLED}/{package}/desc"), "");
        }
        world
    }

    fn megabytes(world: &World) -> u64 {
        to_spare(&world.home.join(".root")) / 1_000_000
    }

    #[test]
    fn the_way_back_from_an_update_is_never_to_spare() {
        let stays = [
            "alice-1-1-any.pkg.tar.zst",
            "alice-2-1-any.pkg.tar.zst",
            "bob-1-1-any.pkg.tar.zst",
            "bob-3-1-any.pkg.tar.zst",
            "bob-4-1-any.pkg.tar.zst",
            "charlie-9-1-any.pkg.tar.xz",
            "charlie-10-1-any.pkg.tar.xz",
            "dave-1:1-1-any.pkg.tar.zst",
            "dave-8-1-any.pkg.tar.zst",
            "dave-9-1-any.pkg.tar.zst",
            "dave-10-1-any.pkg.tar.zst",
            "erin-1-1-any.pkg.tar.zst.part",
            "notes.txt",
        ];
        let world = with_downloads("downloads-kept", &stays);
        assert_eq!(megabytes(&world), 0);
        let goes = [
            "bob-2-1-any.pkg.tar.zst",
            "charlie-8-1-any.pkg.tar.xz",
            "charlie-8-1-any.pkg.tar.xz.sig",
            "dave-7-1-any.pkg.tar.zst",
            "erin-1-1-any.pkg.tar.zst",
        ];
        let world = with_downloads("downloads-to-spare", &[&stays[..], &goes[..]].concat());
        assert_eq!(megabytes(&world), 5);
    }

    #[test]
    fn nothing_is_to_spare_when_nobody_knows_what_is_installed() {
        let world = World::new("downloads-unknown");
        world.file(&format!(".root/{DOWNLOADS}/erin-1-1-any.pkg.tar.zst"), 1);
        assert_eq!(megabytes(&world), 0);
    }

    #[test]
    fn a_folder_others_can_change_is_left_alone() {
        let world = with_downloads("downloads-open", &["erin-2-1-any.pkg.tar.zst"]);
        assert_eq!(megabytes(&world), 1);
        let folder = world.home.join(".root/var/cache/pacman");
        fs::set_permissions(folder, Permissions::from_mode(0o777)).unwrap();
        assert_eq!(megabytes(&world), 0);
    }

    #[test]
    fn what_is_cut_off_needs_repair_and_what_runs_only_time() {
        let world = World::new("downloads-held");
        let root = world.home.join(".root");
        let held = || held_by(&root, Running::now(&root).ok().as_ref());
        world.text(".root/proc/7/comm", "bash\n");
        assert_eq!(held(), None);
        world.text(".root/var/lib/pacman/db.lck", "");
        assert_eq!(held(), Some(LOCKED));
        world.text(".root/proc/8/comm", "pacman\n");
        assert_eq!(held(), Some(PACMAN));
        world.text(&format!(".root/{CUT_OFF}"), "");
        assert_eq!(held(), Some(REPAIR));
        world.text(&format!(".root/{JOBS}/{JOB}7.scope/cgroup.procs"), "");
        assert_eq!(held(), Some(REPAIR));
        world.text(&format!(".root/{JOB_NOTE}"), "{}");
        assert_eq!(held(), Some(PACMAN));
        fs::remove_dir_all(root.join(JOBS)).unwrap();
        assert_eq!(held(), Some(REPAIR));
    }

    #[test]
    fn a_file_is_read_as_the_helper_reads_it() {
        let read = |file: &str| {
            let package = Package::of_a_file(file)?;
            Some(format!("{} {}", package.name, package.version))
        };
        let lib = read("lib32-gcc-libs-15.1.1+r7-1-x86_64.pkg.tar.zst");
        assert_eq!(lib.as_deref(), Some("lib32-gcc-libs 15.1.1+r7-1"));
        assert_eq!(read("a-1:2-1-any.pkg.tar").as_deref(), Some("a 1:2-1"));
        for not_one in [
            "a-1-any.pkg.tar.zst",
            "a--1-any.pkg.tar.zst",
            "a-1-1-.pkg.tar.zst",
            "a-1-1-any.pkg.tar.zst~",
            "a-1-1-any.pkg.tar.zst.sig",
            "a-1-1-any.zip",
        ] {
            assert_eq!(read(not_one), None, "{not_one}");
        }
    }
}
