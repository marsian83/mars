use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::util::disk_space::DiskSpace;
use crate::util::mount_table::{Mount, mount_of, mounts};
use crate::util::sysfs;

const SPACE_FILE_VAR: &str = "MARS_STORAGE_SPACE";
const MOUNT_TABLE: &str = "proc/self/mountinfo";
pub(super) const BLOCK_DEVICES: &str = "sys/class/block";
const MANY_DRIVES_IN_ONE: &str = "sys/fs/btrfs";
const FILE_SYSTEM_IDS: &str = "dev/disk/by-uuid";
const DEVICE_FOLDER: &str = "/dev/";
const START_UP_FOLDERS: [&str; 2] = ["/boot", "/efi"];
const AUTOMOUNT: &str = "autofs";
const POOLED: &str = "zfs";
const IN_MEMORY: [&str; 3] = ["overlay", "ramfs", "tmpfs"];
const NEVER_FILL: [&str; 9] = [
    "erofs", "fuseblk", "iso9660", "msdos", "ntfs", "ntfs3", "squashfs", "udf", "vfat",
];
const NOT_A_DRIVE: [&str; 3] = ["loop", "nbd", "zram"];
const MOST_LAYERS: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Holds {
    SystemAndHome,
    System,
    Home,
    Neither,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Disk {
    pub(super) id: String,
    pub(super) source: String,
    pub(super) top: PathBuf,
    pub(super) holds: Holds,
}

pub(super) struct Machine {
    pub(super) root: PathBuf,
    pub(super) home: PathBuf,
}

impl Machine {
    pub(super) fn disks(&self) -> io::Result<Vec<Disk>> {
        let table = mounts(fs::read(self.root.join(MOUNT_TABLE))?);
        let ids = self.file_system_ids();
        let mut disks = disks_in(&table, &self.home, |source| self.is_a_fixed_drive(source));
        for disk in &mut disks {
            if let Some(id) = ids.get(&device_name(&disk.source)) {
                disk.id.clone_from(id);
            }
        }
        Ok(disks)
    }

    pub(super) fn space(disk: &Disk) -> io::Result<DiskSpace> {
        match env::var_os(SPACE_FILE_VAR) {
            Some(file) => space_said_in(&fs::read_to_string(file)?, &disk.source),
            None => DiskSpace::of(&disk.top),
        }
    }

    pub(super) fn has_a_drive_that_tells_its_health(&self) -> bool {
        sysfs::sorted_entries(&self.root.join(BLOCK_DEVICES))
            .iter()
            .filter_map(|block| fs::canonicalize(block).ok())
            .any(|device| {
                device.iter().any(|part| {
                    let part = part.to_string_lossy();
                    part.starts_with("nvme") || is_numbered(&part, "ata")
                })
            })
    }

    pub(super) fn partitions_under(&self, folder: &Path) -> io::Result<BTreeSet<String>> {
        let table = mounts(fs::read(self.root.join(MOUNT_TABLE))?);
        let mut partitions = BTreeSet::new();
        if let Some(mount) = mount_of(&table, folder) {
            for device in self.devices_with(device_name(source_of(mount))) {
                let block = self.root.join(BLOCK_DEVICES).join(device);
                add_what_it_lies_on(&block, MOST_LAYERS, &mut partitions);
            }
        }
        Ok(partitions)
    }

    fn devices_with(&self, device: String) -> Vec<String> {
        let groups = sysfs::sorted_entries(&self.root.join(MANY_DRIVES_IN_ONE));
        let mut groups = groups.iter().map(|group| {
            let devices = sysfs::sorted_entries(&group.join("devices"));
            let names = devices.iter().filter_map(|device| device.file_name());
            names
                .map(|name| name.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
        });
        groups
            .find(|devices| devices.contains(&device))
            .unwrap_or_else(|| vec![device])
    }

    fn file_system_ids(&self) -> BTreeMap<String, String> {
        sysfs::sorted_entries(&self.root.join(FILE_SYSTEM_IDS))
            .iter()
            .filter_map(|link| {
                let device = fs::read_link(link).ok()?;
                let device = device.file_name()?.to_string_lossy().into_owned();
                Some((device, link.file_name()?.to_string_lossy().into_owned()))
            })
            .collect()
    }

    fn is_a_fixed_drive(&self, source: &str) -> bool {
        let block = self.root.join(BLOCK_DEVICES).join(device_name(source));
        is_a_fixed_block(&block, MOST_LAYERS)
    }
}

fn is_numbered(name: &str, kind: &str) -> bool {
    name.strip_prefix(kind).is_some_and(|number| {
        !number.is_empty() && number.bytes().all(|digit| digit.is_ascii_digit())
    })
}

#[must_use]
pub(super) fn device_name(source: &str) -> String {
    let device = fs::canonicalize(source).unwrap_or_else(|_| PathBuf::from(source));
    device
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn space_said_in(text: &str, source: &str) -> io::Result<DiskSpace> {
    text.lines()
        .find_map(|line| {
            let mut words = line.split_whitespace();
            (words.next() == Some(source)).then_some(())?;
            Some(DiskSpace {
                total: words.next()?.parse().ok()?,
                free: words.next()?.parse().ok()?,
            })
        })
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no space is said for it"))
}

fn is_a_fixed_block(block: &Path, layers: usize) -> bool {
    let under = sysfs::sorted_entries(&block.join("slaves"));
    if !under.is_empty() && layers > 0 {
        return under
            .iter()
            .all(|slave| is_a_fixed_block(slave, layers - 1));
    }
    let name = block.file_name().unwrap_or_default().to_string_lossy();
    if NOT_A_DRIVE.iter().any(|kind| name.starts_with(kind)) {
        return false;
    }
    let Ok(device) = fs::canonicalize(block) else {
        return true;
    };
    let drive = match device.parent() {
        Some(parent) if device.join("partition").exists() => parent,
        _ => &device,
    };
    let comes_out = sysfs::text(&drive.join("removable")).as_deref() == Some("1")
        || sysfs::text(&drive.join("device/type")).as_deref() == Some("SD")
        || device
            .iter()
            .any(|part| part.to_string_lossy().starts_with("usb"));
    !comes_out
}

fn add_what_it_lies_on(block: &Path, layers: usize, partitions: &mut BTreeSet<String>) {
    let under = sysfs::sorted_entries(&block.join("slaves"));
    if under.is_empty() || layers == 0 {
        let name = block.file_name().unwrap_or_default().to_string_lossy();
        partitions.insert(name.into_owned());
    }
    for slave in under.iter().filter(|_| layers > 0) {
        add_what_it_lies_on(slave, layers - 1, partitions);
    }
}

fn source_of(mount: &Mount) -> &str {
    if mount.file_system == POOLED {
        mount.source.split('/').next().unwrap_or_default()
    } else {
        &mount.source
    }
}

fn disks_in(table: &[Mount], home: &Path, is_a_fixed_drive: impl Fn(&str) -> bool) -> Vec<Disk> {
    let holding = |path: &Path| mount_of(table, path).map(source_of);
    let (system, home) = (holding(Path::new("/")), holding(home));
    let mut tops: BTreeMap<&str, &Path> = BTreeMap::new();
    for mount in table.iter().filter(|mount| can_fill(mount)) {
        let top = tops.entry(source_of(mount)).or_insert(&mount.top);
        if mount.top.as_os_str().len() < top.as_os_str().len() {
            *top = &mount.top;
        }
    }
    tops.into_iter()
        .map(|(source, top)| Disk {
            id: source.to_string(),
            source: source.to_string(),
            top: top.to_path_buf(),
            holds: match (system == Some(source), home == Some(source)) {
                (true, true) => Holds::SystemAndHome,
                (true, false) => Holds::System,
                (false, true) => Holds::Home,
                (false, false) => Holds::Neither,
            },
        })
        .filter(|disk| {
            let may_be_automounted = disk.holds != Holds::Neither;
            is_reached_locally(table, &disk.top, may_be_automounted)
                && (disk.holds != Holds::Neither || is_a_fixed_drive(&disk.source))
        })
        .collect()
}

fn can_fill(mount: &Mount) -> bool {
    let read_only = mount.read_only || mount.super_options.split(',').any(|option| option == "ro");
    is_local(mount)
        && !read_only
        && !IN_MEMORY.contains(&mount.file_system.as_str())
        && !NEVER_FILL.contains(&mount.file_system.as_str())
        && !START_UP_FOLDERS
            .iter()
            .any(|folder| mount.top.starts_with(folder))
}

fn is_local(mount: &Mount) -> bool {
    let file_system = mount.file_system.as_str();
    file_system == POOLED
        || IN_MEMORY.contains(&file_system)
        || (mount.source.starts_with(DEVICE_FOLDER) && !file_system.starts_with("fuse"))
}

#[must_use]
pub(super) fn is_reached_locally(table: &[Mount], top: &Path, may_be_automounted: bool) -> bool {
    table
        .iter()
        .filter(|mount| top.starts_with(&mount.top))
        .all(|mount| is_local(mount) || (may_be_automounted && mount.file_system == AUTOMOUNT))
}

#[cfg(test)]
mod tests;
