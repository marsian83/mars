#![expect(clippy::unwrap_used, reason = "tests stop at the first surprise")]

use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;

use mars_install_proto::Availability;
use mars_install_proto::Contents;
use mars_install_proto::Disk;
use mars_install_proto::DiskId;
use mars_install_proto::Firmware;
use mars_install_proto::Machine;
use mars_install_proto::Refusal;
use mars_install_proto::Transport;
use mars_installd::devices::ExclusiveOpen;
use mars_installd::devices::FakeDevices;
use mars_installd::plan::ChosenDisk;
use mars_installd::plan::FreshPlanError;
use mars_installd::plan::plan_whole_disk_now;
use mars_installd::runner::FakeRunner;
use mars_installd::scan::DeviceNumber;
use mars_installd::scan::SystemView;
use mars_installd::scan::scan;
use serde_json::Value;
use tempfile::TempDir;

const LSBLK: &str = "/usr/bin/lsblk --json --bytes --tree -o NAME,KNAME,PATH,TYPE,SIZE,START,RO,RM,TRAN,MODEL,SERIAL,WWN,LOG-SEC,PHY-SEC,PARTN,UUID,LABEL,MOUNTPOINTS,MAJ:MIN,DISK-SEQ";
const FIXTURE: &str = include_str!("fixtures/laptop-and-stick.json");
const BOOT_MOUNT_LINE: &str =
    "30 22 8:1 / /run/archiso/bootmnt ro shared:2 - iso9660 /dev/sda1 ro\n";
const DATA_MOUNT_LINE: &str =
    "40 22 254:0 / /run/media/mars/data rw shared:4 - ext4 /dev/mapper/data rw\n";
const BASE_MOUNTS: &str = "\
22 1 0:20 / / rw shared:1 - overlay airootfs rw
31 22 7:0 / /run/archiso/airootfs ro shared:3 - squashfs /dev/loop0 ro
";

struct Rig {
    _root: TempDir,
    system: SystemView,
    runner: FakeRunner,
    devices: FakeDevices,
}

impl Rig {
    fn new() -> Self {
        let root = TempDir::new().unwrap();
        let system = SystemView {
            sys: root.path().join("sys"),
            proc: root.path().join("proc"),
            root: root.path().join("root"),
            power_supplies: root.path().join("sys/class/power_supply"),
            held_read_only: BTreeSet::new(),
        };
        fs::create_dir_all(system.proc.join("self")).unwrap();
        fs::create_dir_all(system.sys.join("firmware/efi")).unwrap();
        fs::create_dir_all(system.sys.join("block/loop0/loop")).unwrap();
        fs::create_dir_all(system.root.join("dev")).unwrap();
        let mut rig = Self {
            _root: root,
            system,
            runner: FakeRunner::default(),
            devices: FakeDevices::default(),
        };
        rig.write_sys(
            "block/loop0/loop/backing_file",
            "/run/archiso/bootmnt/arch/airootfs.sfs\n",
        );
        rig.write_proc(
            "self/mountinfo",
            &format!("{BASE_MOUNTS}{BOOT_MOUNT_LINE}{DATA_MOUNT_LINE}"),
        );
        rig.write_proc(
            "swaps",
            "Filename Type Size Used Priority\n/dev/zram0 partition 4 0 100\n",
        );
        rig.write_proc(
            "cmdline",
            "archisobasedir=arch archisosearchuuid=2026-12-07-10-00-00-00\n",
        );
        rig.lsblk(&serde_json::from_str(FIXTURE).unwrap());
        for device in ["/dev/nvme0n1", "/dev/sdb", "/dev/vda"] {
            rig.blkid(device, 0, "PTUUID=0b8c1c3e\nPTTYPE=gpt\n");
        }
        rig.blkid(
            "/dev/nvme0n1p1",
            0,
            "TYPE=vfat\nUSAGE=filesystem\nLABEL=SYSTEM\n",
        );
        rig.blkid(
            "/dev/nvme0n1p3",
            0,
            "TYPE=ntfs\nUSAGE=filesystem\nLABEL=Windows\n",
        );
        rig.blkid("/dev/sdb1", 0, "TYPE=crypto_LUKS\nUSAGE=crypto\n");
        rig
    }

    fn write_proc(&self, name: &str, text: &str) {
        fs::write(self.system.proc.join(name), text).unwrap();
    }

    fn write_sys(&self, name: &str, text: &str) {
        let path = self.system.sys.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn lsblk(&mut self, tree: &Value) {
        self.runner.reply(LSBLK, 0, &tree.to_string());
        attach_all(&mut self.devices, &tree["blockdevices"]);
    }

    fn blkid(&mut self, device: &str, exit_code: i32, export: &str) {
        self.runner.reply(
            &format!("/usr/bin/blkid -p -o export {device}"),
            exit_code,
            export,
        );
    }

    fn scanned(&self) -> Machine {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        runtime
            .block_on(scan(&self.runner, &self.devices, &self.system))
            .unwrap()
            .machine()
    }

    fn refusal(&self, path: &str) -> Refusal {
        match disk(&self.scanned(), path).whole {
            Availability::Refused { why } => why,
            Availability::Available => panic!("{path} was offered"),
        }
    }
}

fn attach_all(devices: &mut FakeDevices, nodes: &Value) {
    for node in nodes.as_array().unwrap() {
        let number: DeviceNumber = node["maj:min"].as_str().unwrap().parse().unwrap();
        devices.attach(node["path"].as_str().unwrap(), number);
        if let Some(children) = node.get("children") {
            attach_all(devices, children);
        }
    }
}

fn disk(machine: &Machine, path: &str) -> Disk {
    machine
        .disks
        .iter()
        .find(|disk| disk.path == path)
        .cloned()
        .unwrap()
}

fn listed_paths(machine: &Machine) -> Vec<String> {
    machine.disks.iter().map(|disk| disk.path.clone()).collect()
}

fn fixture_with(change: impl Fn(&mut Value)) -> Value {
    let mut tree: Value = serde_json::from_str(FIXTURE).unwrap();
    change(&mut tree);
    tree
}

fn node<'tree>(tree: &'tree mut Value, path: &[usize]) -> &'tree mut Value {
    let (last, parents) = path.split_last().unwrap();
    let mut at = &mut tree["blockdevices"];
    for index in parents {
        at = &mut at[*index]["children"];
    }
    &mut at[*last]
}

#[test]
fn the_live_stick_and_non_disks_are_not_listed() {
    assert_eq!(
        listed_paths(&Rig::new().scanned()),
        ["/dev/nvme0n1", "/dev/sdb", "/dev/vda"]
    );
}

#[test]
fn the_live_stick_is_found_by_its_boot_mount_alone() {
    let rig = Rig::new();
    rig.write_proc("cmdline", "archisobasedir=arch\n");
    assert!(!listed_paths(&rig.scanned()).contains(&"/dev/sda".to_owned()));
}

#[test]
fn the_live_stick_is_found_by_its_uuid_alone() {
    let rig = Rig::new();
    rig.write_proc("self/mountinfo", BASE_MOUNTS);
    assert!(!listed_paths(&rig.scanned()).contains(&"/dev/sda".to_owned()));
}

#[test]
fn the_live_stick_is_found_by_its_label_alone() {
    let rig = Rig::new();
    rig.write_proc("self/mountinfo", BASE_MOUNTS);
    rig.write_proc("cmdline", "archisolabel=MARS_202612 copytoram\n");
    assert!(!listed_paths(&rig.scanned()).contains(&"/dev/sda".to_owned()));
}

#[test]
fn the_live_stick_is_found_by_the_device_link_alone() {
    let rig = Rig::new();
    rig.write_proc("self/mountinfo", BASE_MOUNTS);
    rig.write_proc(
        "cmdline",
        "archisodevice=/dev/disk/by-uuid/stick copytoram\n",
    );
    let links = rig.system.root.join("dev/disk/by-uuid");
    fs::create_dir_all(&links).unwrap();
    fs::write(rig.system.root.join("dev/sda1"), "").unwrap();
    symlink(Path::new("../../sda1"), links.join("stick")).unwrap();
    assert!(!listed_paths(&rig.scanned()).contains(&"/dev/sda".to_owned()));
}

#[test]
fn the_stick_holding_the_iso_file_is_the_live_stick() {
    let mut rig = Rig::new();
    rig.write_proc(
        "self/mountinfo",
        &format!(
            "{BASE_MOUNTS}\
             30 22 8:1 / /run/archiso/img_dev ro shared:2 - exfat /dev/sda1 ro\n\
             32 22 7:1 / /run/archiso/bootmnt ro shared:5 - iso9660 /dev/loop1 ro\n"
        ),
    );
    rig.lsblk(&fixture_with(|tree| {
        let partition = node(tree, &[0, 0]);
        partition["uuid"] = Value::String("8F37-4BB9".to_owned());
        partition["label"] = Value::String("Ventoy".to_owned());
        partition["mountpoints"] =
            Value::Array(vec![Value::String("/run/archiso/img_dev".to_owned())]);
    }));
    assert!(!listed_paths(&rig.scanned()).contains(&"/dev/sda".to_owned()));
}

#[test]
fn a_windows_disk_is_offered_with_its_contents_named() {
    let nvme = disk(&Rig::new().scanned(), "/dev/nvme0n1");
    assert_eq!(nvme.id.0, "wwn-eui.0025388b91b2c3d4");
    assert_eq!(nvme.transport, Transport::Nvme);
    assert_eq!(nvme.whole, Availability::Available);
    assert_eq!(nvme.signature, None);
    assert_eq!(nvme.partitions[1].number, Some(3));
    assert_eq!(
        nvme.partitions[1].start_bytes,
        (2048 + 532_480 + 32_768) * 512
    );
    assert_eq!(
        nvme.partitions[1].contents,
        Contents::Filesystem {
            fs: "ntfs".to_owned(),
            label: Some("Windows".to_owned())
        }
    );
}

#[test]
fn a_disk_with_an_open_and_mounted_container_is_refused_with_where() {
    assert_eq!(
        Rig::new().refusal("/dev/sdb"),
        Refusal::Mounted {
            device: "/dev/sdb1".to_owned(),
            at: "/run/media/mars/data".to_owned()
        }
    );
}

#[test]
fn an_open_container_that_is_not_mounted_holds_its_disk() {
    let mut rig = Rig::new();
    rig.write_proc("self/mountinfo", &format!("{BASE_MOUNTS}{BOOT_MOUNT_LINE}"));
    rig.lsblk(&fixture_with(|tree| {
        node(tree, &[2, 0, 0])["mountpoints"] = Value::Array(vec![Value::Null]);
    }));
    assert_eq!(
        rig.refusal("/dev/sdb"),
        Refusal::Held {
            device: "/dev/sdb1".to_owned(),
            holder: "data".to_owned()
        }
    );
}

#[test]
fn active_swap_on_a_partition_refuses_its_disk() {
    let rig = Rig::new();
    rig.write_proc(
        "swaps",
        "Filename Type Size Used Priority\n/dev/nvme0n1p3 partition 4 0 -2\n",
    );
    assert_eq!(
        rig.refusal("/dev/nvme0n1"),
        Refusal::SwapOn {
            device: "/dev/nvme0n1p3".to_owned()
        }
    );
}

#[test]
fn a_loop_device_on_the_disk_holds_it() {
    let rig = Rig::new();
    rig.write_sys("block/loop1/loop/backing_file", "/dev/nvme0n1\n");
    assert_eq!(
        rig.refusal("/dev/nvme0n1"),
        Refusal::Held {
            device: "/dev/nvme0n1".to_owned(),
            holder: "loop1".to_owned()
        }
    );
}

#[test]
fn firmware_raid_metadata_on_the_raw_disk_refuses_it() {
    let mut rig = Rig::new();
    rig.blkid("/dev/nvme0n1", 0, "TYPE=isw_raid_member\nUSAGE=raid\n");
    assert_eq!(
        rig.refusal("/dev/nvme0n1"),
        Refusal::FirmwareRaid {
            device: "/dev/nvme0n1".to_owned()
        }
    );
}

#[test]
fn a_filesystem_on_the_raw_disk_is_named() {
    let mut rig = Rig::new();
    rig.blkid("/dev/vda", 0, "TYPE=btrfs\nUSAGE=filesystem\nLABEL=old\n");
    let vda = disk(&rig.scanned(), "/dev/vda");
    assert_eq!(
        vda.signature,
        Some(Contents::Filesystem {
            fs: "btrfs".to_owned(),
            label: Some("old".to_owned())
        })
    );
}

#[test]
fn a_read_only_disk_is_refused() {
    let mut rig = Rig::new();
    rig.lsblk(&fixture_with(|tree| {
        node(tree, &[1])["ro"] = Value::Bool(true);
    }));
    assert_eq!(rig.refusal("/dev/nvme0n1"), Refusal::ReadOnly);
}

#[test]
fn a_disk_read_only_only_because_the_engine_holds_it_is_offered() {
    let mut rig = Rig::new();
    rig.lsblk(&fixture_with(|tree| {
        node(tree, &[1])["ro"] = Value::Bool(true);
    }));
    rig.system.held_read_only.insert("/dev/nvme0n1".to_owned());
    let nvme = disk(&rig.scanned(), "/dev/nvme0n1");
    assert_eq!(nvme.whole, Availability::Available);
}

#[test]
fn a_small_disk_says_how_much_is_needed() {
    let vda = disk(&Rig::new().scanned(), "/dev/vda");
    assert_eq!(vda.transport, Transport::Virtio);
    assert!(matches!(
        vda.whole,
        Availability::Refused {
            why: Refusal::TooSmall { .. }
        }
    ));
}

#[test]
fn legacy_boot_refuses_every_disk() {
    let rig = Rig::new();
    fs::remove_dir(rig.system.sys.join("firmware/efi")).unwrap();
    let machine = rig.scanned();
    assert_eq!(machine.firmware, Firmware::Bios);
    assert!(machine.disks.iter().all(|disk| disk.whole
        == Availability::Refused {
            why: Refusal::NotUefi
        }));
}

#[test]
fn secure_boot_is_on_only_when_the_firmware_enforces_it() {
    let rig = Rig::new();
    assert!(!rig.scanned().secure_boot);
    let variable = "firmware/efi/efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c";
    fs::create_dir_all(rig.system.sys.join("firmware/efi/efivars")).unwrap();
    fs::write(rig.system.sys.join(variable), [6, 0, 0, 0, 0]).unwrap();
    assert!(!rig.scanned().secure_boot);
    fs::write(rig.system.sys.join(variable), [6, 0, 0, 0, 1]).unwrap();
    assert!(rig.scanned().secure_boot);
}

#[test]
fn a_partition_blkid_may_not_open_refuses_the_disk_though_blkid_says_nothing_found() {
    let mut rig = Rig::new();
    rig.runner.complain(
        "/usr/bin/blkid -p -o export /dev/nvme0n1p3",
        2,
        "blkid: error: /dev/nvme0n1p3: Permission denied\n",
    );
    assert_eq!(
        rig.refusal("/dev/nvme0n1"),
        Refusal::CantTell {
            what: "/dev/nvme0n1p3".to_owned()
        }
    );
}

#[test]
fn several_signatures_on_a_partition_refuse_the_disk() {
    let mut rig = Rig::new();
    rig.blkid("/dev/nvme0n1p3", 8, "");
    assert_eq!(
        rig.refusal("/dev/nvme0n1"),
        Refusal::CantTell {
            what: "/dev/nvme0n1p3".to_owned()
        }
    );
}

#[test]
fn a_partition_with_no_signature_is_unknown_data() {
    let mut rig = Rig::new();
    rig.blkid("/dev/nvme0n1p3", 2, "");
    let nvme = disk(&rig.scanned(), "/dev/nvme0n1");
    assert_eq!(nvme.whole, Availability::Available);
    assert_eq!(nvme.partitions[1].contents, Contents::Unknown);
}

#[test]
fn two_disks_with_one_id_are_both_refused() {
    let mut rig = Rig::new();
    rig.lsblk(&fixture_with(|tree| {
        node(tree, &[2])["wwn"] = "eui.0025388b91b2c3d4".into();
    }));
    let machine = rig.scanned();
    for path in ["/dev/nvme0n1", "/dev/sdb"] {
        assert_eq!(
            disk(&machine, path).whole,
            Availability::Refused {
                why: Refusal::SharedId
            }
        );
    }
}

#[test]
fn an_impossible_sector_size_refuses_the_disk() {
    let mut rig = Rig::new();
    rig.lsblk(&fixture_with(|tree| {
        node(tree, &[1])["log-sec"] = 520.into();
    }));
    assert_eq!(
        rig.refusal("/dev/nvme0n1"),
        Refusal::CantTell {
            what: "/dev/nvme0n1".to_owned()
        }
    );
}

#[test]
fn a_device_the_engine_cannot_open_refuses_the_disk() {
    let mut rig = Rig::new();
    rig.devices
        .answer("/dev/nvme0n1p1", ExclusiveOpen::Unreadable);
    assert_eq!(
        rig.refusal("/dev/nvme0n1"),
        Refusal::CantTell {
            what: "/dev/nvme0n1p1".to_owned()
        }
    );
}

#[test]
fn a_device_held_open_elsewhere_refuses_the_disk() {
    let mut rig = Rig::new();
    rig.devices.answer("/dev/nvme0n1p3", ExclusiveOpen::Busy);
    assert_eq!(
        rig.refusal("/dev/nvme0n1"),
        Refusal::Busy {
            device: "/dev/nvme0n1p3".to_owned()
        }
    );
}

#[test]
fn a_path_that_now_names_another_device_refuses_the_disk() {
    let mut rig = Rig::new();
    rig.devices
        .answer("/dev/nvme0n1", ExclusiveOpen::NotThatDevice);
    assert_eq!(
        rig.refusal("/dev/nvme0n1"),
        Refusal::CantTell {
            what: "/dev/nvme0n1".to_owned()
        }
    );
}

#[test]
fn a_mount_only_mountinfo_knows_refuses_the_disk() {
    let mut rig = Rig::new();
    rig.lsblk(&fixture_with(|tree| {
        node(tree, &[2, 0, 0])["mountpoints"] = Value::Array(vec![Value::Null]);
    }));
    assert_eq!(
        rig.refusal("/dev/sdb"),
        Refusal::Mounted {
            device: "/dev/sdb1".to_owned(),
            at: "/run/media/mars/data".to_owned()
        }
    );
}

#[test]
fn a_btrfs_mount_is_matched_by_its_source() {
    let rig = Rig::new();
    rig.write_proc(
        "self/mountinfo",
        &format!("{BASE_MOUNTS}{BOOT_MOUNT_LINE}36 22 0:42 / /mnt rw - btrfs /dev/nvme0n1p3 rw\n"),
    );
    assert_eq!(
        rig.refusal("/dev/nvme0n1"),
        Refusal::Mounted {
            device: "/dev/nvme0n1p3".to_owned(),
            at: "/mnt".to_owned()
        }
    );
}

#[test]
fn blkid_complaining_even_on_success_is_cant_tell() {
    let mut rig = Rig::new();
    rig.runner.complain(
        "/usr/bin/blkid -p -o export /dev/nvme0n1p3",
        0,
        "blkid: warning\n",
    );
    assert_eq!(
        rig.refusal("/dev/nvme0n1"),
        Refusal::CantTell {
            what: "/dev/nvme0n1p3".to_owned()
        }
    );
}

#[test]
fn a_disk_without_a_sequence_number_is_cant_tell() {
    let mut rig = Rig::new();
    rig.lsblk(&fixture_with(|tree| {
        node(tree, &[1])["disk-seq"] = Value::Null;
    }));
    assert_eq!(
        rig.refusal("/dev/nvme0n1"),
        Refusal::CantTell {
            what: "/dev/nvme0n1".to_owned()
        }
    );
}

#[test]
fn the_disk_holding_the_iso_file_is_hidden() {
    let mut rig = Rig::new();
    rig.blkid("/dev/sda", 0, "PTTYPE=dos\n");
    rig.blkid("/dev/sda1", 0, "TYPE=iso9660\nUSAGE=filesystem\n");
    rig.write_proc("self/mountinfo", BASE_MOUNTS);
    rig.write_proc(
        "cmdline",
        "img_dev=/dev/disk/by-uuid/data img_loop=/mars.iso copytoram\n",
    );
    let links = rig.system.root.join("dev/disk/by-uuid");
    fs::create_dir_all(&links).unwrap();
    fs::write(rig.system.root.join("dev/nvme0n1p3"), "").unwrap();
    symlink(Path::new("../../nvme0n1p3"), links.join("data")).unwrap();
    assert!(!listed_paths(&rig.scanned()).contains(&"/dev/nvme0n1".to_owned()));
}

#[test]
fn a_plan_for_a_disk_replugged_since_the_person_looked_is_refused() {
    let rig = Rig::new();
    let chosen = ChosenDisk {
        id: DiskId("wwn-eui.0025388b91b2c3d4".to_owned()),
        sequence: 99,
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let planned = runtime.block_on(plan_whole_disk_now(
        &rig.runner,
        &rig.devices,
        &rig.system,
        &chosen,
        true,
    ));
    assert!(matches!(planned, Err(FreshPlanError::DiskGone(id)) if id == chosen.id));
}
