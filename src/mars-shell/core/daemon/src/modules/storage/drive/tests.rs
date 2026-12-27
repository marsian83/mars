use std::os::unix::fs::symlink;

use super::*;

const GIB: u64 = 1024 * 1024 * 1024;
const START_UP: &str =
    "E:ID_FS_TYPE=vfat\nE:ID_PART_ENTRY_TYPE=c12a7328-f81f-11d2-ba4b-00a0c93ec93b\n";
const RESERVED: &str = "E:ID_PART_ENTRY_TYPE=e3c9e316-0b5c-4db8-817d-f92df00215ae\n";
const LOCKED: &str = "E:ID_FS_TYPE=crypto_LUKS\n";
const NTFS: &str = "E:ID_FS_TYPE=ntfs\nE:ID_PART_ENTRY_TYPE=ebd0a0a2-b9e5-4433-87c0-68b6b72699c7\n";

struct Laptop {
    machine: Machine,
    drive: PathBuf,
}

impl Drop for Laptop {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.machine.root).unwrap();
    }
}

impl Laptop {
    fn with_home_on(name: &str, source: &str) -> Laptop {
        let root = std::env::temp_dir().join(format!("mars-drive-{name}-{}", std::process::id()));
        let drive = root.join("sys/devices/pci/nvme0n1");
        fs::create_dir_all(&drive).unwrap();
        for folder in ["sys/class/block", "run/udev/data", "proc/self"] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        fs::write(drive.join("size"), format!("{}\n", 512 * GIB / SECTOR)).unwrap();
        let mounts = format!("1 0 0:1 / / rw - btrfs {source} rw\n");
        fs::write(root.join("proc/self/mountinfo"), mounts).unwrap();
        let machine = Machine {
            root,
            home: PathBuf::from("/home/alice"),
        };
        Laptop { machine, drive }
    }

    fn partition(&self, number: u64, gib: u64, record: &str) {
        let name = format!("nvme0n1p{number}");
        let partition = self.drive.join(&name);
        fs::create_dir_all(&partition).unwrap();
        let facts = [
            ("partition", number),
            ("start", number * 100),
            ("size", gib * GIB / SECTOR),
        ];
        for (fact, value) in facts {
            fs::write(partition.join(fact), format!("{value}\n")).unwrap();
        }
        fs::write(partition.join("dev"), format!("259:{number}\n")).unwrap();
        let records = self.machine.root.join(RECORDS);
        fs::write(records.join(format!("b259:{number}")), record).unwrap();
        symlink(&partition, self.machine.root.join(BLOCK_DEVICES).join(name)).unwrap();
    }

    fn mapped(&self, name: &str, onto: &str) {
        let slaves = self
            .machine
            .root
            .join(BLOCK_DEVICES)
            .join(name)
            .join("slaves");
        fs::create_dir_all(slaves.join(onto)).unwrap();
    }

    fn read(&self) -> (Vec<String>, Vec<(&'static str, u64)>) {
        let drive = HomeDrive::read(&self.machine).unwrap();
        let parts = drive.parts.iter();
        (
            drive.partitions.iter().cloned().collect(),
            parts
                .map(|part| (part.holds.as_str(), part.bytes / GIB))
                .collect(),
        )
    }
}

#[test]
fn a_drive_shared_with_windows_says_how_it_is_split() {
    let laptop = Laptop::with_home_on("shared", "/dev/dm-0");
    laptop.partition(1, 1, START_UP);
    laptop.partition(2, 1, RESERVED);
    laptop.partition(3, 239, NTFS);
    laptop.partition(5, 1, NTFS);
    laptop.partition(4, 250, LOCKED);
    laptop.mapped("dm-0", "nvme0n1p4");
    let parts = vec![
        ("start_up", 1),
        ("windows", 241),
        ("mars", 250),
        ("unused", 20),
    ];
    assert_eq!(laptop.read(), (vec!["nvme0n1p4".to_string()], parts));
}

#[test]
fn a_drive_without_windows_says_nothing_about_its_parts() {
    let laptop = Laptop::with_home_on("alone", "/dev/nvme0n1p2");
    laptop.partition(1, 1, START_UP);
    laptop.partition(2, 400, "");
    laptop.partition(3, 100, NTFS);
    let home = vec!["nvme0n1p2".to_string()];
    assert_eq!(laptop.read(), (home, Vec::new()));
}

#[test]
fn home_on_two_drives_lies_on_both() {
    let laptop = Laptop::with_home_on("two", "/dev/nvme0n1p2");
    let devices = laptop.machine.root.join("sys/fs/btrfs/an-id/devices");
    for device in ["nvme0n1p2", "sda1"] {
        fs::create_dir_all(devices.join(device)).unwrap();
    }
    assert_eq!(laptop.read().0, ["nvme0n1p2", "sda1"]);
}

#[test]
fn a_disk_nobody_can_find_has_no_parts() {
    let laptop = Laptop::with_home_on("pool", "pool/home");
    assert!(HomeDrive::read(&laptop.machine).unwrap().parts.is_empty());
}
