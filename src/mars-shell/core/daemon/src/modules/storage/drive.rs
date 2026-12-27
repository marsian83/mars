use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use tokio::task;

use super::disks::{BLOCK_DEVICES, Machine};
use super::warnings::{Health, Warnings, this_machine};
use crate::util::sysfs;

pub(super) const DRIVE: &str = "storage.drive";
const RECORDS: &str = "run/udev/data";
const SECTOR: u64 = 512;
const SMALLEST_UNUSED: u64 = 1_000_000_000;
const FILE_SYSTEM: &str = "E:ID_FS_TYPE=";
const PARTITION_TYPE: &str = "E:ID_PART_ENTRY_TYPE=";
const START_UP_TYPES: [&str; 2] = ["c12a7328-f81f-11d2-ba4b-00a0c93ec93b", "0xef"];
const SWAP_TYPES: [&str; 2] = ["0657fd6d-a4ab-43c4-84e5-0933c84b4f4f", "0x82"];
const ONLY_WINDOWS_MAKES: &str = "BitLocker";
const WINDOWS_TYPES: [&str; 3] = [
    "e3c9e316-0b5c-4db8-817d-f92df00215ae",
    "de94bba4-06d1-4d40-a16a-bfd50179d6ac",
    "0x27",
];
const WINDOWS_FILE_SYSTEMS: [&str; 2] = ["ntfs", ONLY_WINDOWS_MAKES];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Holds {
    StartUp,
    Windows,
    Mars,
    Other,
    Unused,
}

impl Holds {
    #[must_use]
    fn as_str(self) -> &'static str {
        match self {
            Holds::StartUp => "start_up",
            Holds::Windows => "windows",
            Holds::Mars => "mars",
            Holds::Other => "other",
            Holds::Unused => "unused",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Part {
    holds: Holds,
    bytes: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct HomeDrive {
    partitions: BTreeSet<String>,
    parts: Vec<Part>,
}

struct Partition {
    starts_at: u64,
    part: Part,
}

pub(super) async fn told(warnings: &Warnings) -> anyhow::Result<Value> {
    let read = task::spawn_blocking(|| HomeDrive::read(&this_machine())).await?;
    let drive = read.unwrap_or_else(|error| {
        log::info!("storage: the drive's parts can't be read: {error}");
        HomeDrive::default()
    });
    let health = warnings.health_of(&drive.partitions).await;
    Ok(drive.to_wire(health.as_ref()))
}

impl HomeDrive {
    fn read(machine: &Machine) -> io::Result<HomeDrive> {
        let partitions = machine.partitions_under(&machine.home)?;
        let of_the_system = machine.partitions_under(Path::new("/"))?;
        let own: BTreeSet<&String> = partitions.iter().chain(&of_the_system).collect();
        let blocks = machine.root.join(BLOCK_DEVICES);
        let drives: BTreeSet<PathBuf> = partitions
            .iter()
            .filter_map(|name| drive_of(&blocks.join(name)))
            .collect();
        let shared = match drives.first() {
            Some(drive) if drives.len() == 1 => parts_of(&machine.root, drive, &own),
            _ => Vec::new(),
        };
        Ok(HomeDrive {
            partitions,
            parts: shared,
        })
    }

    #[must_use]
    fn to_wire(&self, health: Option<&Health>) -> Value {
        let parts = self
            .parts
            .iter()
            .map(|part| json!({"kind": part.holds.as_str(), "bytes": part.bytes}));
        json!({"parts": parts.collect::<Vec<_>>(), "health": health})
    }
}

fn drive_of(block: &Path) -> Option<PathBuf> {
    let device = fs::canonicalize(block).ok()?;
    let is_a_partition = device.join("partition").exists();
    is_a_partition
        .then(|| device.parent().map(Path::to_path_buf))
        .flatten()
}

fn bytes_of(device: &Path) -> u64 {
    number(device, "size").saturating_mul(SECTOR)
}

fn number(device: &Path, name: &str) -> u64 {
    let text = sysfs::text(&device.join(name)).unwrap_or_default();
    text.parse().unwrap_or_default()
}

fn parts_of(root: &Path, drive: &Path, own: &BTreeSet<&String>) -> Vec<Part> {
    let mut has_windows = false;
    let mut partitions: Vec<Partition> = sysfs::sorted_entries(drive)
        .into_iter()
        .filter(|entry| entry.join("partition").exists())
        .map(|partition| {
            let record = record_of(root, &partition);
            has_windows |= is_made_by_windows(&record);
            let name = partition.file_name().unwrap_or_default().to_string_lossy();
            let is_own = own.iter().any(|own| ***own == *name);
            Partition {
                starts_at: number(&partition, "start"),
                part: Part {
                    holds: what_it_holds(&record, is_own),
                    bytes: bytes_of(&partition),
                },
            }
        })
        .collect();
    if !has_windows {
        return Vec::new();
    }
    partitions.sort_by_key(|partition| partition.starts_at);
    let mut parts: Vec<Part> = Vec::new();
    for Partition { part, .. } in partitions {
        match parts.iter_mut().find(|known| known.holds == part.holds) {
            Some(known) => known.bytes += part.bytes,
            None => parts.push(part),
        }
    }
    let taken: u64 = parts.iter().map(|part| part.bytes).sum();
    let unused = bytes_of(drive).saturating_sub(taken);
    if unused >= SMALLEST_UNUSED {
        parts.push(Part {
            holds: Holds::Unused,
            bytes: unused,
        });
    }
    parts
}

fn record_of(root: &Path, partition: &Path) -> String {
    let number = sysfs::text(&partition.join("dev")).unwrap_or_default();
    fs::read_to_string(root.join(RECORDS).join(format!("b{number}"))).unwrap_or_default()
}

fn says(record: &str, name: &str, one_of: &[&str]) -> bool {
    record
        .lines()
        .filter_map(|line| line.strip_prefix(name))
        .any(|value| one_of.contains(&value))
}

fn is_made_by_windows(record: &str) -> bool {
    says(record, PARTITION_TYPE, &WINDOWS_TYPES) || says(record, FILE_SYSTEM, &[ONLY_WINDOWS_MAKES])
}

fn what_it_holds(record: &str, is_own: bool) -> Holds {
    let says = |name: &str, one_of: &[&str]| says(record, name, one_of);
    if is_own {
        Holds::Mars
    } else if says(PARTITION_TYPE, &START_UP_TYPES) {
        Holds::StartUp
    } else if says(FILE_SYSTEM, &WINDOWS_FILE_SYSTEMS) || says(PARTITION_TYPE, &WINDOWS_TYPES) {
        Holds::Windows
    } else if says(PARTITION_TYPE, &SWAP_TYPES) {
        Holds::Mars
    } else {
        Holds::Other
    }
}

#[cfg(test)]
mod tests;
