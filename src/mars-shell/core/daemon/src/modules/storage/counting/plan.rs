use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rustix::fs::{FileType, Stat};

use super::owners::{Owner, Owners};
use super::places::{Look, Place, Programs};
use super::rows::Row;
use super::slots::Slot;
use crate::modules::storage::disks::{BLOCK_DEVICES, device_name, is_reached_locally};
use crate::util::mount_table::{Mount, mount_of, mounts};
use crate::util::tree_walk::{file_type, is_folder};

const MOUNT_TABLE: &str = "proc/self/mountinfo";
const MANY_IN_ONE: &str = "btrfs";
const KEEPS_ROOM_BACK: &str = "ext";
const TURNS: &str = "queue/rotational";
const SUBVOLUME: &str = "subvol=";
const MOST_LINKS: usize = 40;

pub(super) struct SameDisk {
    table: Vec<Mount>,
    home: Option<Mount>,
}

fn subvolume(mount: &Mount) -> Option<&str> {
    let mut options = mount.super_options.split(',');
    options.find_map(|option| option.strip_prefix(SUBVOLUME))
}

impl SameDisk {
    #[must_use]
    pub(super) fn as_home(root: &Path, home: &Path) -> SameDisk {
        let table = fs::read(root.join(MOUNT_TABLE)).unwrap_or_default();
        SameDisk::in_table(mounts(table), home)
    }

    fn in_table(table: Vec<Mount>, home: &Path) -> SameDisk {
        let home = mount_of(&table, home).cloned();
        SameDisk { table, home }
    }

    #[must_use]
    pub(super) fn has(&self, path: &Path) -> bool {
        let source = |mount: &Mount| mount.source.clone();
        mount_of(&self.table, path).map(source) == self.home.as_ref().map(source)
    }

    #[must_use]
    pub(super) fn top(&self) -> &Path {
        self.home
            .as_ref()
            .map_or(Path::new("/"), |mount| &mount.top)
    }

    #[must_use]
    pub(super) fn is_reached_locally(&self, path: &Path) -> bool {
        is_reached_locally(&self.table, path, false)
    }

    #[must_use]
    pub(super) fn real_path(&self, path: &Path) -> Option<PathBuf> {
        let parts = |path: &Path| -> Vec<OsString> {
            let parts = path.components().rev();
            parts.map(|part| part.as_os_str().to_os_string()).collect()
        };
        let mut left = parts(path);
        let mut real = PathBuf::from("/");
        let mut links = 0;
        while let Some(part) = left.pop() {
            if part == ".." {
                real.pop();
                continue;
            }
            let next = real.join(part);
            if !self.has(&next) && !self.is_reached_locally(&next) {
                return None;
            }
            let stat = rustix::fs::lstat(&next).ok()?;
            if file_type(&stat) != FileType::Symlink {
                real = next;
                continue;
            }
            links += 1;
            if links > MOST_LINKS {
                return None;
            }
            left.extend(parts(&fs::read_link(&next).ok()?));
        }
        Some(real)
    }

    #[must_use]
    pub(super) fn holds_subvolumes(&self) -> bool {
        self.home
            .as_ref()
            .is_some_and(|mount| mount.file_system == MANY_IN_ONE)
    }

    #[must_use]
    pub(super) fn keeps_room_back(&self) -> bool {
        self.home
            .as_ref()
            .is_some_and(|mount| mount.file_system.starts_with(KEEPS_ROOM_BACK))
    }

    #[must_use]
    pub(super) fn turns(&self, root: &Path) -> bool {
        let Some(home) = &self.home else {
            return false;
        };
        let block = root.join(BLOCK_DEVICES).join(device_name(&home.source));
        let Ok(device) = fs::canonicalize(block) else {
            return false;
        };
        let of_the_drive = [Some(device.as_path()), device.parent()]
            .into_iter()
            .flatten()
            .find_map(|drive| fs::read_to_string(drive.join(TURNS)).ok());
        of_the_drive.is_some_and(|turns| turns.trim_end() == "1")
    }

    fn tops_to_leave_out(&self) -> impl Iterator<Item = &Path> {
        self.table
            .iter()
            .filter(|mount| !self.is_another_part_of_the_disk(mount))
            .map(|mount| mount.top.as_path())
    }

    fn is_another_part_of_the_disk(&self, mount: &Mount) -> bool {
        self.holds_subvolumes()
            && self.has(&mount.top)
            && self
                .home
                .as_ref()
                .is_some_and(|home| subvolume(home) != subvolume(mount))
    }
}

pub(super) struct Part {
    pub(super) slot: Arc<Slot>,
    pub(super) programs: Programs,
    pub(super) folders: Vec<PathBuf>,
}

pub(super) struct Root {
    pub(super) path: PathBuf,
    pub(super) slot: Arc<Slot>,
    pub(super) stat: Stat,
    pub(super) look: Look,
}

pub(super) struct Plan {
    pub(super) owners: Owners,
    pub(super) parts: Vec<Part>,
    pub(super) roots: Vec<Root>,
    empty_and_not_safe: Vec<PathBuf>,
}

type PartKey = (Row, Option<String>, Programs);

impl Plan {
    #[must_use]
    pub(super) fn of(places: Vec<Place>, disk: &SameDisk) -> Plan {
        let mut plan = Plan {
            owners: Owners::new(),
            parts: Vec::new(),
            roots: Vec::new(),
            empty_and_not_safe: Vec::new(),
        };
        let mut known: BTreeMap<PartKey, usize> = BTreeMap::new();
        for place in places {
            if !disk.has(&place.path) {
                continue;
            }
            let Some(path) = disk.real_path(&place.path) else {
                continue;
            };
            let is_reached_through_a_link = path != place.path;
            if !disk.has(&path) || (place.row.is_safe() && is_reached_through_a_link) {
                continue;
            }
            let Ok(stat) = rustix::fs::lstat(&path) else {
                continue;
            };
            if !is_folder(&stat) {
                continue;
            }
            if is_empty(&path) {
                if !place.row.is_safe() {
                    plan.empty_and_not_safe.push(path);
                }
                continue;
            }
            if !plan.owners.takes(&path, Owner::Itself) {
                continue;
            }
            let key = (place.row, place.item.clone(), place.programs);
            let at = *known.entry(key).or_insert(plan.parts.len());
            if at == plan.parts.len() {
                plan.parts.push(Part {
                    slot: Arc::new(Slot::new(place.row, place.item)),
                    programs: place.programs,
                    folders: Vec::new(),
                });
            }
            let part = &mut plan.parts[at];
            part.folders.push(path.clone());
            let slot = Arc::clone(&part.slot);
            plan.roots.push(Root {
                path,
                slot,
                stat,
                look: place.look,
            });
        }
        for top in disk.tops_to_leave_out() {
            let _whoever_has_it_keeps_it = plan.owners.takes(top, Owner::Nobody);
        }
        plan
    }

    #[must_use]
    pub(super) fn holds_what_isnt_safe(&self, folder: &Path) -> bool {
        let counted = self.roots.iter().filter(|root| !root.slot.row.is_safe());
        let counted = counted.map(|root| &root.path);
        let mut all = counted.chain(&self.empty_and_not_safe);
        all.any(|path| path.starts_with(folder))
    }
}

fn is_empty(folder: &Path) -> bool {
    fs::read_dir(folder).is_ok_and(|mut inside| inside.next().is_none())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mount(top: &str, source: &str, subvolume: &str) -> Mount {
        Mount {
            top: PathBuf::from(top),
            file_system: MANY_IN_ONE.to_string(),
            source: source.to_string(),
            super_options: format!("rw,subvol={subvolume}"),
            read_only: false,
        }
    }

    #[test]
    fn parts_of_one_disk_are_one_and_a_second_look_at_a_part_is_left_out() {
        let table = vec![
            mount("/", "/dev/a", "/@"),
            mount("/home", "/dev/a", "/@home"),
            mount("/var/log", "/dev/a", "/@log"),
            mount("/home/alice/work", "/dev/a", "/@work"),
            mount("/home/alice/again", "/dev/a", "/@home"),
            mount("/home/alice/films", "/dev/b", "/"),
        ];
        let disk = SameDisk::in_table(table, Path::new("/home/alice"));
        assert!(disk.has(Path::new("/var/log/journal")));
        assert!(!disk.has(Path::new("/home/alice/films/new")));
        let left_out: Vec<_> = disk.tops_to_leave_out().collect();
        assert!(left_out.contains(&Path::new("/home/alice/films")));
        assert!(left_out.contains(&Path::new("/home/alice/again")));
        assert!(!left_out.contains(&Path::new("/home/alice/work")));
        assert!(!left_out.contains(&Path::new("/var/log")));
    }

    #[test]
    fn a_part_of_a_drive_that_turns_is_known_by_its_drive() {
        let root = std::env::temp_dir().join(format!("mars-turns-{}", std::process::id()));
        for (drive, turns) in [("sda", "1\n"), ("sdb", "0\n")] {
            let drive_folder = root.join("sys/devices").join(drive);
            let part = drive_folder.join(format!("{drive}1"));
            fs::create_dir_all(&part).unwrap();
            fs::create_dir_all(drive_folder.join("queue")).unwrap();
            fs::write(drive_folder.join(TURNS), turns).unwrap();
            let blocks = root.join(BLOCK_DEVICES);
            fs::create_dir_all(&blocks).unwrap();
            std::os::unix::fs::symlink(part, blocks.join(format!("{drive}1"))).unwrap();
        }
        let turns = |source: &str| {
            SameDisk::in_table(vec![mount("/", source, "/@")], Path::new("/home/alice"))
                .turns(&root)
        };
        assert!(turns("/dev/sda1"));
        assert!(!turns("/dev/sdb1"));
        assert!(!turns("/dev/sdc1"));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_link_to_a_network_folder_is_never_followed() {
        let root = std::env::temp_dir().join(format!("mars-links-{}", std::process::id()));
        fs::create_dir_all(root.join("home/films")).unwrap();
        fs::create_dir_all(root.join("nas/films")).unwrap();
        let root = fs::canonicalize(root).unwrap();
        for (link, target) in [
            ("far", "../nas/films"),
            ("near", "films"),
            ("round", "round"),
        ] {
            std::os::unix::fs::symlink(target, root.join("home").join(link)).unwrap();
        }
        let nas = Mount {
            file_system: "nfs4".to_string(),
            ..mount(&root.join("nas").to_string_lossy(), "server:/films", "")
        };
        let table = vec![mount("/", "/dev/a", "/@"), nas];
        let disk = SameDisk::in_table(table, &root.join("home"));
        assert_eq!(disk.real_path(&root.join("home/far")), None);
        assert_eq!(disk.real_path(&root.join("home/round")), None);
        assert_eq!(disk.real_path(&root.join("home/gone")), None);
        let near = disk.real_path(&root.join("home/near/../near"));
        assert_eq!(near, Some(root.join("home/films")));
        fs::remove_dir_all(&root).unwrap();
    }
}
