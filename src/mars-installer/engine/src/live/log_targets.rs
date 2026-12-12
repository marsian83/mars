use mars_install_proto::Contents;
use mars_install_proto::Disk;
use mars_install_proto::DiskId;
use mars_install_proto::LogFs;
use mars_install_proto::LogTarget;
use mars_install_proto::Machine;
use mars_install_proto::Transport;

const LOG_FILESYSTEMS: [(&str, LogFs); 3] = [
    ("vfat", LogFs::Vfat),
    ("exfat", LogFs::Exfat),
    ("ext4", LogFs::Ext4),
];

#[must_use]
pub fn log_targets(
    machine: &Machine,
    forbidden: &[DiskId],
    is_unmounted: impl Fn(&str) -> bool,
) -> Vec<LogTarget> {
    machine
        .disks
        .iter()
        .filter(|disk| is_removable(disk) && !forbidden.contains(&disk.id))
        .flat_map(|disk| &disk.partitions)
        .filter_map(|partition| {
            let Contents::Filesystem { fs, label } = &partition.contents else {
                return None;
            };
            let (_, kind) = LOG_FILESYSTEMS
                .iter()
                .find(|(name, _)| *name == fs.as_str())?;
            Some(LogTarget {
                device: partition.path.clone(),
                label: label.clone(),
                size_bytes: partition.size_bytes,
                fs: *kind,
            })
        })
        .filter(|target| is_unmounted(&target.device))
        .collect()
}

pub(super) fn disk_of<'machine>(
    machine: &'machine Machine,
    device: &str,
) -> Option<&'machine Disk> {
    machine.disks.iter().find(|disk| {
        disk.partitions
            .iter()
            .any(|partition| partition.path == device)
    })
}

#[must_use]
pub(super) fn mount_type(fs: LogFs) -> &'static str {
    LOG_FILESYSTEMS
        .iter()
        .find(|(_, listed)| *listed == fs)
        .map(|(name, _)| *name)
        .expect("every log filesystem is listed by its mount type")
}

fn is_removable(disk: &Disk) -> bool {
    disk.removable || disk.transport == Transport::Usb
}

#[cfg(test)]
mod tests {
    use mars_install_proto::Availability;
    use mars_install_proto::Firmware;
    use mars_install_proto::Partition;

    use super::*;

    fn disk(name: &str, transport: Transport, removable: bool, contents: Contents) -> Disk {
        Disk {
            id: DiskId(name.to_owned()),
            path: format!("/dev/{name}"),
            model: "Alice's stick".to_owned(),
            size_bytes: 16 << 30,
            logical_sector_bytes: 512,
            physical_sector_bytes: 512,
            sequence: Some(4),
            transport,
            removable,
            signature: None,
            partitions: vec![Partition {
                path: format!("/dev/{name}1"),
                number: Some(1),
                start_bytes: 1 << 20,
                size_bytes: 8 << 30,
                contents,
                system: None,
            }],
            whole: Availability::Available,
            beside: Vec::new(),
        }
    }

    fn filesystem(fs: &str) -> Contents {
        Contents::Filesystem {
            fs: fs.to_owned(),
            label: Some("STICK".to_owned()),
        }
    }

    fn machine() -> Machine {
        Machine {
            firmware: Firmware::Uefi,
            secure_boot: false,
            disks: vec![
                disk("nvme0n1", Transport::Nvme, false, filesystem("ext4")),
                disk("sda", Transport::Usb, false, filesystem("exfat")),
                disk("sdb", Transport::Sata, true, filesystem("vfat")),
                disk("sdc", Transport::Usb, true, filesystem("ntfs")),
                disk("sdd", Transport::Usb, true, Contents::Luks),
            ],
        }
    }

    fn devices(targets: &[LogTarget]) -> Vec<&str> {
        targets
            .iter()
            .map(|target| target.device.as_str())
            .collect()
    }

    #[test]
    fn only_removable_sticks_with_a_simple_filesystem_take_the_log() {
        let targets = log_targets(&machine(), &[], |_| true);
        assert_eq!(devices(&targets), ["/dev/sda1", "/dev/sdb1"]);
        assert_eq!(targets[0].fs, LogFs::Exfat);
        assert_eq!(mount_type(targets[1].fs), "vfat");
        assert_eq!(targets[0].label.as_deref(), Some("STICK"));
        assert_eq!(targets[0].size_bytes, 8 << 30);
    }

    #[test]
    fn a_disk_the_engine_works_on_or_a_mounted_partition_is_never_offered() {
        let forbidden = [DiskId("sda".to_owned())];
        let targets = log_targets(&machine(), &forbidden, |device| device != "/dev/sdb1");
        assert!(targets.is_empty());
    }

    #[test]
    fn a_partition_is_found_on_its_disk() {
        let machine = machine();
        assert_eq!(
            disk_of(&machine, "/dev/sdb1").map(|disk| disk.path.as_str()),
            Some("/dev/sdb")
        );
        assert!(disk_of(&machine, "/dev/sdb").is_none());
    }
}
