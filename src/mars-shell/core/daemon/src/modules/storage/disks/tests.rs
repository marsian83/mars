use std::env;
use std::fs;
use std::os::unix::fs::symlink;
use std::process;

use super::*;

fn line(top: &str, options: &str, file_system: &str, source: &str) -> String {
    format!("36 35 0:32 / {top} {options} shared:1 - {file_system} {source} {options}\n")
}

fn found(table: &str, home: &str) -> Vec<(String, PathBuf, Holds)> {
    disks_in(&mounts(table), Path::new(home), |source| {
        !source.contains("stick")
    })
    .into_iter()
    .map(|disk| (disk.source, disk.top, disk.holds))
    .collect()
}

fn disk(source: &str, top: &str, holds: Holds) -> (String, PathBuf, Holds) {
    (source.to_string(), PathBuf::from(top), holds)
}

#[test]
fn subvolumes_of_one_disk_are_one_disk() {
    let table = [
        line("/", "rw", "btrfs", "/dev/mapper/root"),
        line("/home", "rw", "btrfs", "/dev/mapper/root"),
        line("/var/log", "rw", "btrfs", "/dev/mapper/root"),
        line("/boot", "rw", "vfat", "/dev/nvme0n1p1"),
    ]
    .concat();
    assert_eq!(
        found(&table, "/home/alice"),
        [disk("/dev/mapper/root", "/", Holds::SystemAndHome)]
    );
}

#[test]
fn a_home_on_its_own_disk_is_watched_beside_the_system() {
    let table = [
        line("/", "rw", "ext4", "/dev/sda2"),
        line("/home", "rw", "ext4", "/dev/sdb1"),
        line("/mnt/Films", "rw", "xfs", "/dev/sdc1"),
    ]
    .concat();
    assert_eq!(
        found(&table, "/home/alice"),
        [
            disk("/dev/sda2", "/", Holds::System),
            disk("/dev/sdb1", "/home", Holds::Home),
            disk("/dev/sdc1", "/mnt/Films", Holds::Neither),
        ]
    );
}

#[test]
fn what_cannot_fill_up_or_be_filled_is_left_out() {
    let table = [
        line("/", "rw", "ext4", "/dev/stick1"),
        line("/run/media/alice/Stick", "rw", "exfat", "/dev/stick2"),
        line("/mnt/old", "ro", "ext4", "/dev/sdb1"),
        line("/boot", "rw", "ext4", "/dev/sda1"),
        line("/mnt/windows", "rw", "fuseblk", "/dev/sdc1"),
        line("/mnt/windows2", "rw", "ntfs3", "/dev/sdc2"),
        line("/mnt/nas", "rw", "nfs4", "nas:/films"),
        line("/tmp", "rw", "tmpfs", "tmpfs"),
        line("/mnt/disc", "rw", "iso9660", "/dev/sr0"),
    ]
    .concat();
    assert_eq!(
        found(&table, "/home/alice"),
        [disk("/dev/stick1", "/", Holds::SystemAndHome)]
    );
}

#[test]
fn a_disk_behind_a_network_place_or_mounted_on_demand_is_left_alone() {
    let table = [
        line("/", "rw", "ext4", "/dev/sda2"),
        line("/home", "rw", "autofs", "systemd-1"),
        line("/home", "rw", "ext4", "/dev/sdb1"),
        line("/mnt/Data", "rw", "autofs", "systemd-1"),
        line("/mnt/Data", "rw", "ext4", "/dev/sdc1"),
        line("/srv", "rw", "nfs4", "nas:/srv"),
        line("/srv/scratch", "rw", "ext4", "/dev/sdd1"),
        line("/run", "rw", "tmpfs", "tmpfs"),
        line("/run/media/alice/Films", "rw", "ext4", "/dev/sde1"),
    ]
    .concat();
    assert_eq!(
        found(&table, "/home/alice"),
        [
            disk("/dev/sda2", "/", Holds::System),
            disk("/dev/sdb1", "/home", Holds::Home),
            disk("/dev/sde1", "/run/media/alice/Films", Holds::Neither),
        ]
    );
}

#[test]
fn a_zfs_pool_is_one_disk() {
    let table = [
        line("/", "rw", "zfs", "rpool/ROOT/mars"),
        line("/home", "rw", "zfs", "rpool/home"),
    ]
    .concat();
    assert_eq!(
        found(&table, "/home/alice"),
        [disk("rpool", "/", Holds::SystemAndHome)]
    );
}

#[test]
fn a_system_in_memory_is_no_disk() {
    let table = line("/", "rw", "overlay", "airootfs");
    assert_eq!(found(&table, "/home/alice"), []);
}

#[test]
fn a_disk_goes_by_its_file_systems_id_when_it_has_one() {
    let root = env::temp_dir().join(format!("mars-storage-ids-{}", process::id()));
    let ids = root.join("dev/disk/by-uuid");
    fs::create_dir_all(&ids).expect("the ids");
    fs::create_dir_all(root.join("proc/self")).expect("proc");
    symlink("../../mars-test-a", ids.join("1234-abcd")).expect("a link");
    let table = [
        line("/", "rw", "ext4", "/dev/mars-test-a"),
        line("/home", "rw", "ext4", "/dev/mars-test-b"),
    ];
    fs::write(root.join("proc/self/mountinfo"), table.concat()).expect("the table");
    let machine = Machine {
        root: root.clone(),
        home: PathBuf::from("/home/alice"),
    };
    let disks = machine.disks().expect("disks");
    fs::remove_dir_all(&root).expect("removed");
    let ids: Vec<&str> = disks.iter().map(|disk| disk.id.as_str()).collect();
    assert_eq!(ids, ["1234-abcd", "/dev/mars-test-b"]);
}

#[test]
fn a_fixed_drive_is_known_through_a_partition_and_encryption() {
    let root = env::temp_dir().join(format!("mars-storage-blocks-{}", process::id()));
    let block = root.join("sys/class/block");
    let device = |path: &str, files: &[(&str, &str)]| {
        let folder = root.join("sys/devices").join(path);
        fs::create_dir_all(&folder).expect("a device");
        for (name, text) in files {
            let file = folder.join(name);
            fs::create_dir_all(file.parent().expect("a folder")).expect("a folder");
            fs::write(file, text).expect("a file");
        }
        fs::create_dir_all(&block).expect("the list of devices");
        let name = folder.file_name().expect("a name").to_os_string();
        symlink(&folder, block.join(name)).expect("a link");
        folder
    };
    device("pci0/nvme0n1", &[("removable", "0\n")]);
    device("pci0/nvme0n1/nvme0n1p2", &[("partition", "2\n")]);
    let on_usb = device("pci0/usb2/sdb/sdb1", &[("partition", "1\n")]);
    device("pci0/sdc", &[("removable", "1\n")]);
    device("pci0/sdc/sdc1", &[("partition", "1\n")]);
    device(
        "pci0/mmcblk0",
        &[("removable", "0\n"), ("device/type", "SD\n")],
    );
    device("virtual/loop0", &[("removable", "0\n")]);
    device("pci0/ata3/host2/sdd", &[("removable", "0\n")]);
    let unlocked = device("virtual/dm-3", &[("removable", "0\n")]);
    fs::create_dir_all(unlocked.join("slaves")).expect("what is under it");
    symlink(&on_usb, unlocked.join("slaves/sdb1")).expect("a link");

    let machine = Machine {
        root: root.clone(),
        home: PathBuf::new(),
    };
    let is_fixed = |name: &str| machine.is_a_fixed_drive(&format!("/dev/mars-test/{name}"));
    let fixed = ["nvme0n1p2", "sdd", "missing"].map(is_fixed);
    let not_fixed = ["sdb1", "sdc1", "mmcblk0", "dm-3", "loop0"].map(is_fixed);
    let tells_its_health = machine.has_a_drive_that_tells_its_health();
    fs::remove_dir_all(&root).expect("removed");
    assert_eq!(fixed, [true; 3]);
    assert_eq!(not_fixed, [false; 5]);
    assert!(tells_its_health);
}
