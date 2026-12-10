use mars_install_proto::Availability;
use mars_install_proto::Contents;
use mars_install_proto::Disk;
use mars_install_proto::DiskId;
use mars_install_proto::Partition;
use mars_install_proto::PartitionRole;
use mars_install_proto::Refusal;
use mars_install_proto::Transport;
use mars_install_proto::TypedWord;
use mars_installd::plan::Fingerprint;
use mars_installd::plan::PartitionExtent;
use mars_installd::plan::PlanError;
use mars_installd::plan::TableSeen;
use mars_installd::plan::plan_whole_disk;
use mars_installd::scan::DeviceNumber;
use mars_installd::scan::ScannedDisk;

const GIB: u64 = 1024 * 1024 * 1024;
const MIB: u64 = 1024 * 1024;
const PARTITION_START: u64 = MIB;
const FIRST_PARTITION: PartitionExtent = PartitionExtent {
    number: 1,
    start_bytes: PARTITION_START,
    size_bytes: 10 * GIB,
};

fn scanned(size_bytes: u64, sector: u64) -> ScannedDisk {
    ScannedDisk {
        view: Disk {
            beside: Vec::new(),
            id: DiskId("serial-TEST1".to_owned()),
            path: "/dev/vda".to_owned(),
            model: "Test Disk".to_owned(),
            size_bytes,
            logical_sector_bytes: sector,
            physical_sector_bytes: sector,
            sequence: Some(7),
            transport: Transport::Virtio,
            removable: false,
            signature: None,
            partitions: vec![Partition {
                system: None,
                path: "/dev/vda1".to_owned(),
                number: Some(1),
                start_bytes: PARTITION_START,
                size_bytes: 10 * GIB,
                contents: Contents::Filesystem {
                    fs: "ext4".to_owned(),
                    label: None,
                },
            }],
            whole: Availability::Available,
        },
        device_number: DeviceNumber {
            major: 253,
            minor: 0,
        },
    }
}

fn fingerprint(disk: &ScannedDisk) -> Fingerprint {
    Fingerprint {
        device_number: disk.device_number,
        disk_seq: 7,
        size_bytes: disk.view.size_bytes,
        logical_sector_bytes: disk.view.logical_sector_bytes,
        physical_sector_bytes: disk.view.physical_sector_bytes,
        table: TableSeen::Gpt {
            partitions: vec![FIRST_PARTITION],
        },
        table_sha256: "00".repeat(32),
    }
}

#[test]
fn whole_disk_plan_fills_the_disk_on_mebibyte_boundaries() {
    for sector in [512, 4096] {
        let disk = scanned(64 * GIB + 12345 * 512, sector);
        let plan = plan_whole_disk(&disk, &fingerprint(&disk), true).unwrap();
        let [esp, root] = plan.body.partitions.as_slice() else {
            panic!("two partitions")
        };
        assert_eq!(
            (esp.role, esp.start_bytes, esp.size_bytes),
            (PartitionRole::Esp, MIB, 2 * GIB)
        );
        assert_eq!(root.role, PartitionRole::Root);
        assert_eq!(root.start_bytes, esp.start_bytes + esp.size_bytes);
        let root_end = root.start_bytes + root.size_bytes;
        assert_eq!(root_end % MIB, 0);
        let backup_gpt_bytes = 16 * 1024 + sector;
        assert!(root_end <= disk.view.size_bytes - backup_gpt_bytes);
        assert!(disk.view.size_bytes - root_end < MIB + backup_gpt_bytes);
        assert!(root.no_auto && !esp.no_auto);
        assert_eq!(root.name, "mars-installing");
    }
}

#[test]
fn a_whole_disk_plan_asks_for_erase_and_lists_what_is_lost() {
    let disk = scanned(40 * GIB, 512);
    let plan = plan_whole_disk(&disk, &fingerprint(&disk), false).unwrap();
    assert_eq!(plan.body.typed_word, Some(TypedWord::Erase));
    assert_eq!(plan.body.lost, disk.view.partitions);
    assert_eq!(plan.body.luks_uuid, None);
    assert_eq!(serde_json::to_value(&plan).unwrap()["typed_word"], "ERASE");
}

#[test]
fn every_plan_gets_fresh_ids_and_its_own_digest() {
    let disk = scanned(40 * GIB, 512);
    let first = plan_whole_disk(&disk, &fingerprint(&disk), true).unwrap();
    let second = plan_whole_disk(&disk, &fingerprint(&disk), true).unwrap();
    assert_ne!(
        first.body.partitions[1].partuuid,
        second.body.partitions[1].partuuid
    );
    assert_ne!(first.body.luks_uuid, second.body.luks_uuid);
    assert_ne!(first.digest, second.digest);
}

#[test]
fn another_device_under_the_same_name_gets_no_plan() {
    let disk = scanned(40 * GIB, 512);
    let changes: [fn(&mut Fingerprint); 5] = [
        |seen| {
            seen.device_number = DeviceNumber {
                major: 8,
                minor: 16,
            }
        },
        |seen| seen.disk_seq += 1,
        |seen| seen.size_bytes += 512,
        |seen| seen.logical_sector_bytes = 4096,
        |seen| seen.physical_sector_bytes = 4096,
    ];
    for change in changes {
        let mut seen = fingerprint(&disk);
        change(&mut seen);
        assert_eq!(
            plan_whole_disk(&disk, &seen, true),
            Err(PlanError::Mismatch)
        );
    }
}

#[test]
fn a_table_the_kernel_has_not_read_gets_no_plan() {
    let disk = scanned(40 * GIB, 512);
    let tables = [
        TableSeen::Gpt {
            partitions: vec![PartitionExtent {
                start_bytes: 2 * MIB,
                ..FIRST_PARTITION
            }],
        },
        TableSeen::Gpt {
            partitions: vec![PartitionExtent {
                size_bytes: 11 * GIB,
                ..FIRST_PARTITION
            }],
        },
        TableSeen::Nothing,
        TableSeen::Mbr {
            primaries: vec![],
            extended: vec![],
        },
    ];
    for table in tables {
        let seen = Fingerprint {
            table,
            ..fingerprint(&disk)
        };
        assert_eq!(
            plan_whole_disk(&disk, &seen, true),
            Err(PlanError::StaleKernelView)
        );
    }
}

#[test]
fn an_mbr_disk_compares_its_primaries_and_leaves_logical_ones() {
    let mut disk = scanned(40 * GIB, 512);
    let logical = Partition {
        system: None,
        path: "/dev/vda5".to_owned(),
        number: Some(5),
        start_bytes: 20 * GIB,
        size_bytes: GIB,
        contents: Contents::Unknown,
    };
    let extended = Partition {
        number: Some(2),
        size_bytes: 1024,
        ..logical.clone()
    };
    disk.view.partitions.extend([extended, logical]);
    let seen = Fingerprint {
        table: TableSeen::Mbr {
            primaries: vec![FIRST_PARTITION],
            extended: vec![2],
        },
        ..fingerprint(&disk)
    };
    assert!(plan_whole_disk(&disk, &seen, true).is_ok());
}

#[test]
fn a_kernel_partition_without_a_number_gets_no_plan() {
    let mut disk = scanned(40 * GIB, 512);
    disk.view.partitions[0].number = None;
    assert_eq!(
        plan_whole_disk(&disk, &fingerprint(&disk), true),
        Err(PlanError::StaleKernelView)
    );
}

#[test]
fn a_refused_disk_gets_no_plan() {
    let mut disk = scanned(40 * GIB, 512);
    disk.view.whole = Availability::Refused {
        why: Refusal::ReadOnly,
    };
    assert_eq!(
        plan_whole_disk(&disk, &fingerprint(&disk), true),
        Err(PlanError::Refused(Refusal::ReadOnly))
    );
}
