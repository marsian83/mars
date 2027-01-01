#![expect(clippy::unwrap_used, reason = "tests stop at the first surprise")]

#[expect(
    dead_code,
    reason = "the scan and plan tests each use part of the shared rig"
)]
mod beside_support;

use beside_support::BITLOCKER;
use beside_support::DiskSpec;
use beside_support::ESP_TYPE;
use beside_support::EXT4;
use beside_support::F2FS;
use beside_support::GIB;
use beside_support::LDM_TYPE;
use beside_support::LINUX_TYPE;
use beside_support::LUKS;
use beside_support::LUKS_TYPE;
use beside_support::LVM;
use beside_support::LVM_TYPE;
use beside_support::MIB;
use beside_support::NOTHING;
use beside_support::PartSpec;
use beside_support::Rig;
use beside_support::SWAP;
use beside_support::SWAP_HIBERNATED;
use beside_support::SWAP_TYPE;
use beside_support::TableChoice;
use beside_support::VFAT;
use beside_support::WINDOWS_TYPE;
use beside_support::XBOOTLDR_TYPE;
use beside_support::XFS;
use beside_support::block_on;
use beside_support::disk;
use beside_support::disk_of;
use beside_support::every_option_refused_with;
use beside_support::free_option;
use beside_support::free_region;
use beside_support::full_windows_disk;
use beside_support::hiberfil_head;
use beside_support::part;
use beside_support::plan_of;
use beside_support::scan_of;
use beside_support::shrink_option;
use beside_support::why;
use beside_support::windows_disk;
use mars_install_proto::BesideKind;
use mars_install_proto::Disk;
use mars_install_proto::NamedSystem;
use mars_install_proto::PlanKind;
use mars_install_proto::Refusal;
use mars_install_proto::SystemKind;
use mars_installd::plan::check_shrink_now;
use mars_installd::state::PlanRefusal;
use mars_installd::state::ShrinkTarget;

const DISK_MIB: u64 = 256 * 1024;
const C_MIB: u64 = 100 * 1024;
const VDA3: &str = "/dev/vda3";

fn scanned(rig: &mut Rig) -> Disk {
    let ctx = rig.context();
    disk_of(&scan_of(&ctx, &rig.state), "/dev/vda")
}

fn clean_windows() -> Rig {
    let mut rig = Rig::new(vec![windows_disk(DISK_MIB, C_MIB, true)]);
    rig.windows_ready();
    rig
}

fn hibernated(device: &str) -> Refusal {
    Refusal::Hibernated {
        device: device.to_owned(),
    }
}

fn windows_with_head(head: &str) -> Disk {
    let mut rig = clean_windows();
    rig.hiberfil(VDA3, head);
    scanned(&mut rig)
}

fn linux_disk(extra: Vec<PartSpec>) -> DiskSpec {
    let mut parts = vec![part(1, 1, 512, ESP_TYPE, "EFI", VFAT)];
    parts.extend(extra);
    disk("/dev/vda", 200 * 1024, parts)
}

fn root_part(blkid: &str) -> PartSpec {
    part(2, 513, 50 * 1024, LINUX_TYPE, "root", blkid)
}

fn clean_ext(rig: &mut Rig, device: &str) {
    rig.ext(device, "clean", "", 50 * 1024 * 256, 25 * 1024 * 256);
}

#[test]
fn a_clean_windows_disk_offers_free_space_and_a_shrink() {
    let mut rig = clean_windows();
    let vda = scanned(&mut rig);
    assert_eq!(why(&free_option(&vda)), None);
    let region = free_region(&vda);
    assert_eq!(region.start_bytes, (277 + C_MIB + 1024) * MIB);
    assert_eq!(region.start_bytes + region.size_bytes, (DISK_MIB - 1) * MIB);
    let shrink = shrink_option(&vda, 3);
    assert_eq!(why(&shrink), None);
    let BesideKind::Shrink {
        min_keep_bytes,
        max_keep_bytes,
        needs_check,
        ..
    } = shrink.kind
    else {
        unreachable!("shrink_option returns a shrink")
    };
    let size = C_MIB * MIB;
    let floor = 40 * GIB;
    let margin = (10 * GIB).max(size / 10);
    assert_eq!(min_keep_bytes, (floor + margin).div_ceil(MIB) * MIB);
    assert_eq!(max_keep_bytes, size - 32 * GIB);
    assert!(!needs_check);
}

#[test]
fn windows_is_named_on_its_partition() {
    let mut rig = clean_windows();
    let vda = scanned(&mut rig);
    let windows = vda
        .partitions
        .iter()
        .find(|partition| partition.number == Some(3))
        .unwrap();
    assert_eq!(
        windows.system,
        Some(NamedSystem {
            kind: SystemKind::Windows,
            name: "Windows".to_owned()
        })
    );
}

#[test]
fn a_full_windows_disk_has_no_free_space_but_can_shrink() {
    let mut rig = Rig::new(vec![full_windows_disk(DISK_MIB)]);
    rig.windows_ready();
    let vda = scanned(&mut rig);
    assert!(
        vda.beside
            .iter()
            .all(|option| !matches!(option.kind, BesideKind::FreeSpace { .. }))
    );
    assert_eq!(why(&shrink_option(&vda, 3)), None);
}

#[test]
fn a_hibernated_windows_is_refused() {
    let vda = windows_with_head(&hiberfil_head("HIBR"));
    assert!(every_option_refused_with(&vda, &hibernated(VDA3)));
}

#[test]
fn a_fast_startup_image_is_refused() {
    let vda = windows_with_head(&hiberfil_head("rstr"));
    assert!(every_option_refused_with(&vda, &hibernated(VDA3)));
}

#[test]
fn a_hiberfil_that_cannot_be_read_is_refused() {
    for head in [hiberfil_head("zzzz"), "HIBR".to_owned(), String::new()] {
        let vda = windows_with_head(&head);
        assert!(
            every_option_refused_with(&vda, &hibernated(VDA3)),
            "{head:?}"
        );
    }
}

#[test]
fn a_hiberfil_that_was_wiped_is_not_a_hibernation() {
    let vda = windows_with_head(&hiberfil_head(""));
    assert_eq!(why(&shrink_option(&vda, 3)), None);
}

#[test]
fn a_dirty_ntfs_is_refused() {
    let mut rig = clean_windows();
    rig.ntfs_flags(VDA3, 1);
    let vda = scanned(&mut rig);
    let dirty = Refusal::NtfsDirty {
        device: VDA3.to_owned(),
    };
    assert!(every_option_refused_with(&vda, &dirty));
}

#[test]
fn an_ntfs_that_ntfsresize_will_not_describe_is_refused() {
    let mut rig = clean_windows();
    rig.runner.complain(
        "/usr/bin/ntfsresize --info --no-progress-bar /dev/vda3",
        1,
        "NTFS is inconsistent",
    );
    let vda = scanned(&mut rig);
    let dirty = Refusal::NtfsDirty {
        device: VDA3.to_owned(),
    };
    assert!(every_option_refused_with(&vda, &dirty));
}

#[test]
fn bitlocker_on_the_target_disk_refuses_beside_but_not_the_whole_disk() {
    let mut spec = windows_disk(DISK_MIB, C_MIB, true);
    spec.parts[2].blkid = BITLOCKER.to_owned();
    let mut rig = Rig::new(vec![spec]);
    rig.windows_ready();
    let vda = scanned(&mut rig);
    let locked = Refusal::Bitlocker {
        device: VDA3.to_owned(),
    };
    assert!(every_option_refused_with(&vda, &locked));
    assert_eq!(vda.whole, mars_install_proto::Availability::Available);
}

#[test]
fn bitlocker_on_another_disk_does_not_refuse_the_target() {
    let locked_disk = disk(
        "/dev/vdb",
        200 * 1024,
        vec![part(1, 1, 100 * 1024, WINDOWS_TYPE, "Data", BITLOCKER)],
    );
    let mut rig = Rig::new(vec![windows_disk(DISK_MIB, C_MIB, true), locked_disk]);
    rig.windows_ready();
    let ctx = rig.context();
    let scan = scan_of(&ctx, &rig.state);
    assert_eq!(why(&free_option(&disk_of(&scan, "/dev/vda"))), None);
    let vdb = disk_of(&scan, "/dev/vdb");
    let locked = Refusal::Bitlocker {
        device: "/dev/vdb1".to_owned(),
    };
    assert!(every_option_refused_with(&vdb, &locked));
}

#[test]
fn a_foreign_boot_partition_is_refused_but_ours_is_not() {
    for (name, refused) in [("boot", true), ("mars-boot", false)] {
        let mut spec = windows_disk(DISK_MIB, C_MIB, true);
        spec.parts
            .push(part(5, 277 + C_MIB + 1024, 1024, XBOOTLDR_TYPE, name, VFAT));
        let mut rig = Rig::new(vec![spec]);
        rig.windows_ready();
        let vda = scanned(&mut rig);
        let foreign = Refusal::ForeignXbootldr {
            device: "/dev/vda5".to_owned(),
        };
        assert_eq!(every_option_refused_with(&vda, &foreign), refused, "{name}");
    }
}

#[test]
fn a_hybrid_mbr_is_refused() {
    let spec = windows_disk(DISK_MIB, C_MIB, true).with_table(TableChoice::Hybrid);
    let mut rig = Rig::new(vec![spec]);
    rig.windows_ready();
    let vda = scanned(&mut rig);
    assert!(every_option_refused_with(&vda, &Refusal::HybridMbr));
}

#[test]
fn tables_beside_cannot_use_are_refused_by_name() {
    for (table, expected) in [
        (TableChoice::Damaged, Refusal::DamagedGpt),
        (TableChoice::Mbr, Refusal::MbrTable),
        (TableChoice::Nothing, Refusal::NoTable),
    ] {
        let mut rig = Rig::new(vec![
            disk("/dev/vda", DISK_MIB, Vec::new()).with_table(table),
        ]);
        let request = rig.request(
            0,
            PlanKind::FreeSpace {
                region: mars_install_proto::Region {
                    start_bytes: MIB,
                    size_bytes: 64 * GIB,
                },
            },
        );
        let ctx = rig.context();
        let refused = plan_of(&ctx, &rig.state, &request);
        assert_eq!(refused, Err(PlanRefusal::Refused(expected)), "{table:?}");
    }
}

#[test]
fn a_dynamic_disk_is_refused() {
    let mut spec = windows_disk(DISK_MIB, C_MIB, true);
    spec.parts
        .push(part(5, 277 + C_MIB + 1024, 2048, LDM_TYPE, "LDM", NOTHING));
    let mut rig = Rig::new(vec![spec]);
    rig.windows_ready();
    let vda = scanned(&mut rig);
    assert!(every_option_refused_with(&vda, &Refusal::DynamicDisk));
}

#[test]
fn an_nvram_that_cannot_be_written_is_refused() {
    let mut rig = clean_windows();
    rig.efivars.fill_up();
    let vda = scanned(&mut rig);
    assert!(every_option_refused_with(&vda, &Refusal::NvramNotWritable));
}

#[test]
fn a_laptop_on_its_battery_may_still_take_free_space() {
    let mut rig = clean_windows();
    rig.power(true);
    let vda = scanned(&mut rig);
    assert_eq!(why(&free_option(&vda)), None);
    assert_eq!(why(&shrink_option(&vda, 3)), Some(Refusal::OnBattery));
}

#[test]
fn a_laptop_on_its_charger_may_shrink() {
    let mut rig = clean_windows();
    rig.power(false);
    let vda = scanned(&mut rig);
    assert_eq!(why(&shrink_option(&vda, 3)), None);
}

#[test]
fn an_ntfs_check_reports_its_bounds_without_a_fix_up() {
    let mut rig = clean_windows();
    let target = ShrinkTarget {
        disk: rig.specs[0].id(),
        sequence: rig.specs[0].sequence,
        partition: 3,
    };
    let ctx = rig.context();
    let bounds = block_on(check_shrink_now(&ctx, &rig.state, &target, &|_| {})).unwrap();
    let size = C_MIB * MIB;
    assert_eq!(
        bounds.min_keep_bytes,
        (40 * GIB + (10 * GIB).max(size / 10)).div_ceil(MIB) * MIB
    );
    assert_eq!(bounds.max_keep_bytes, size - 32 * GIB);
}

fn refused_shrink(spec: DiskSpec, script: impl Fn(&mut Rig)) -> Option<Refusal> {
    let mut rig = Rig::new(vec![spec]);
    script(&mut rig);
    let vda = scanned(&mut rig);
    assert_eq!(why(&free_option(&vda)), None);
    why(&shrink_option(&vda, 2))
}

#[test]
fn filesystems_that_cannot_shrink_say_so() {
    let xfs = refused_shrink(linux_disk(vec![root_part(XFS)]), |rig| {
        rig.runner.reply("/usr/bin/xfs_repair -n /dev/vda2", 0, "");
    });
    assert_eq!(
        xfs,
        Some(Refusal::CantShrinkFs {
            fs: "xfs".to_owned()
        })
    );
    let f2fs = refused_shrink(linux_disk(vec![root_part(F2FS)]), |_| {});
    assert_eq!(
        f2fs,
        Some(Refusal::CantShrinkFs {
            fs: "f2fs".to_owned()
        })
    );
}

#[test]
fn an_xfs_with_a_log_to_replay_is_unclean_and_a_damaged_one_cannot_be_told() {
    let checked = |exit_code: i32, stderr: &str| {
        let mut rig = Rig::new(vec![linux_disk(vec![root_part(XFS)])]);
        rig.runner
            .complain("/usr/bin/xfs_repair -n /dev/vda2", exit_code, stderr);
        scanned(&mut rig)
    };
    let unclean = Refusal::LinuxUnclean {
        device: "/dev/vda2".to_owned(),
    };
    for exit_code in [0, 1] {
        let dirty = checked(
            exit_code,
            "ALERT: The filesystem has valuable metadata changes in a log which is being\n\
             ignored because the -n option was used.  Expect spurious inconsistencies\n",
        );
        assert!(every_option_refused_with(&dirty, &unclean), "{exit_code}");
    }
    let damaged = checked(1, "bad primary superblock - bad magic number !!!\n");
    let unknown = Refusal::CantTell {
        what: "/dev/vda2".to_owned(),
    };
    assert!(every_option_refused_with(&damaged, &unknown));
}

#[test]
fn encrypted_and_lvm_partitions_cannot_shrink() {
    let luks = refused_shrink(
        linux_disk(vec![part(2, 513, 50 * 1024, LUKS_TYPE, "crypt", LUKS)]),
        |_| {},
    );
    assert_eq!(luks, Some(Refusal::CantShrinkEncrypted));
    let lvm = refused_shrink(
        linux_disk(vec![part(2, 513, 50 * 1024, LVM_TYPE, "lvm", LVM)]),
        |_| {},
    );
    assert_eq!(lvm, Some(Refusal::CantShrinkLvm));
}

#[test]
fn a_hibernated_swap_partition_refuses_every_option() {
    let mut rig = Rig::new(vec![linux_disk(vec![part(
        2,
        513,
        8 * 1024,
        SWAP_TYPE,
        "swap",
        SWAP_HIBERNATED,
    )])]);
    let vda = scanned(&mut rig);
    let expected = Refusal::LinuxHibernated {
        device: "/dev/vda2".to_owned(),
    };
    assert!(every_option_refused_with(&vda, &expected));
}

#[test]
fn a_plain_swap_partition_is_no_obstacle() {
    let mut rig = Rig::new(vec![linux_disk(vec![part(
        2,
        513,
        8 * 1024,
        SWAP_TYPE,
        "swap",
        SWAP,
    )])]);
    let vda = scanned(&mut rig);
    assert_eq!(why(&free_option(&vda)), None);
}

#[test]
fn an_ext_filesystem_that_is_not_clean_or_needs_recovery_is_refused() {
    let unclean = Refusal::LinuxUnclean {
        device: "/dev/vda2".to_owned(),
    };
    for (state, features) in [("not clean", ""), ("clean", "needs_recovery")] {
        let mut rig = Rig::new(vec![linux_disk(vec![root_part(EXT4)])]);
        rig.ext("/dev/vda2", state, features, 1000, 500);
        let vda = scanned(&mut rig);
        assert!(
            every_option_refused_with(&vda, &unclean),
            "{state} {features}"
        );
    }
}

#[test]
fn a_btrfs_with_a_log_to_replay_is_unclean() {
    let mut rig = Rig::new(vec![linux_disk(vec![root_part(beside_support::BTRFS)])]);
    rig.btrfs("/dev/vda2", "AAAA-1", 1, 4096, 1000, 2000);
    let vda = scanned(&mut rig);
    let unclean = Refusal::LinuxUnclean {
        device: "/dev/vda2".to_owned(),
    };
    assert!(every_option_refused_with(&vda, &unclean));
}

#[test]
fn a_multi_device_btrfs_only_refuses_the_shrink() {
    let spec = linux_disk(vec![root_part(beside_support::BTRFS)]);
    let refusal = refused_shrink(spec, |rig| {
        rig.btrfs("/dev/vda2", "AAAA-1", 2, 0, 1000, 2000);
    });
    assert_eq!(refusal, Some(Refusal::BtrfsMultiDevice));
}

#[test]
fn two_btrfs_filesystems_with_one_id_refuse_the_shrink() {
    let spec = linux_disk(vec![
        root_part(beside_support::BTRFS),
        part(
            3,
            513 + 50 * 1024,
            20 * 1024,
            LINUX_TYPE,
            "other",
            beside_support::BTRFS,
        ),
    ]);
    let refusal = refused_shrink(spec, |rig| {
        rig.btrfs("/dev/vda2", "AAAA-1", 1, 0, 1000, 2000);
        rig.btrfs("/dev/vda3", "AAAA-1", 1, 0, 1000, 2000);
    });
    assert_eq!(refusal, Some(Refusal::BtrfsDuplicateFsid));
}

#[test]
fn a_neighbour_linux_is_named_by_its_os_release() {
    let mut rig = Rig::new(vec![linux_disk(vec![root_part(EXT4)])]);
    clean_ext(&mut rig, "/dev/vda2");
    rig.neighbour_root(
        "/dev/vda2",
        "ext4",
        &[(
            "etc/os-release",
            "NAME=\"Test\"\nPRETTY_NAME=\"Test Linux 1\"\n",
        )],
    );
    let vda = scanned(&mut rig);
    let root = vda
        .partitions
        .iter()
        .find(|partition| partition.number == Some(2))
        .unwrap();
    assert_eq!(
        root.system,
        Some(NamedSystem {
            kind: SystemKind::Linux,
            name: "Test Linux 1".to_owned()
        })
    );
    assert_eq!(why(&free_option(&vda)), None);
}

fn btrfs_neighbour(files: &[(&str, &str)]) -> Disk {
    let mut rig = Rig::new(vec![linux_disk(vec![root_part(beside_support::BTRFS)])]);
    rig.btrfs("/dev/vda2", "AAAA-1", 1, 0, 1000, 2000);
    rig.neighbour_root("/dev/vda2", "btrfs", files);
    scanned(&mut rig)
}

#[test]
fn a_btrfs_neighbour_is_read_from_the_subvolume_that_holds_its_system() {
    for subvolume in ["@", "root", "@rootfs"] {
        let release = format!("{subvolume}/etc/os-release");
        let vda = btrfs_neighbour(&[
            ("@home/alice/notes.txt", "a file Alice keeps"),
            (release.as_str(), "PRETTY_NAME=\"Test Linux 1\"\n"),
        ]);
        let root = vda
            .partitions
            .iter()
            .find(|partition| partition.number == Some(2))
            .unwrap();
        assert_eq!(
            root.system.as_ref().map(|system| system.name.as_str()),
            Some("Test Linux 1"),
            "{subvolume}"
        );
        assert_eq!(why(&free_option(&vda)), None);
    }
}

#[test]
fn every_system_on_a_btrfs_neighbour_is_checked_for_our_partition_labels() {
    let vda = btrfs_neighbour(&[
        ("@/etc/os-release", "PRETTY_NAME=\"Test Linux 1\"\n"),
        ("@other/etc/os-release", "PRETTY_NAME=\"Test Linux 2\"\n"),
        (
            "@other/etc/fstab",
            "PARTLABEL=mars-efi /boot vfat defaults 0 2\n",
        ),
    ]);
    assert!(every_option_refused_with(&vda, &Refusal::NameCollision));
}

fn swap_file(signature: &str) -> String {
    format!("{}{signature:\0<10}", "\0".repeat(4086))
}

#[test]
fn a_hibernated_swap_file_beside_a_btrfs_system_refuses_every_option() {
    let swap_file = swap_file("S1SUSPEND");
    let vda = btrfs_neighbour(&[
        ("@/etc/os-release", "PRETTY_NAME=\"Test Linux 1\"\n"),
        ("@/etc/fstab", "/swapfile none swap defaults 0 0\n"),
        ("@/swapfile", swap_file.as_str()),
    ]);
    let hibernated = Refusal::LinuxHibernated {
        device: "/dev/vda2".to_owned(),
    };
    assert!(every_option_refused_with(&vda, &hibernated));
}

fn btrfs_with_swap_mounted(swap_mount: &str, on_top: &[(&str, &str)]) -> Disk {
    let fstab = format!(
        "UUID=AAAA-1 / btrfs subvol=/@ 0 0\n{swap_mount}\n/swap/swapfile none swap defaults 0 0\n"
    );
    let mut files = vec![
        ("@/etc/os-release", "PRETTY_NAME=\"Test Linux 1\"\n"),
        ("@/etc/fstab", fstab.as_str()),
        ("@/swap/under-the-mount", ""),
        ("@swap/notes.txt", "a file Alice keeps"),
    ];
    files.extend(on_top);
    btrfs_neighbour(&files)
}

#[test]
fn a_swap_file_in_a_subvolume_of_its_own_is_found_through_its_mount() {
    let mount = "UUID=AAAA-1 /swap btrfs noatime,subvol=/@swap 0 0";
    let hibernated = swap_file("S1SUSPEND");
    let vda = btrfs_with_swap_mounted(mount, &[("@swap/swapfile", hibernated.as_str())]);
    let refusal = Refusal::LinuxHibernated {
        device: "/dev/vda2".to_owned(),
    };
    assert!(every_option_refused_with(&vda, &refusal));

    let awake = swap_file("SWAPSPACE2");
    let vda = btrfs_with_swap_mounted(mount, &[("@swap/swapfile", awake.as_str())]);
    assert_eq!(why(&free_option(&vda)), None);
}

#[test]
fn a_swap_file_on_a_mount_that_is_not_found_cannot_be_told() {
    let unknown = Refusal::CantTell {
        what: "/dev/vda2".to_owned(),
    };
    for mount in [
        "UUID=BBBB-2 /swap btrfs subvol=/@swap 0 0",
        "UUID=AAAA-1 /swap btrfs subvol=/@gone 0 0",
        "UUID=AAAA-1 /swap btrfs subvolid=259 0 0",
    ] {
        let vda = btrfs_with_swap_mounted(mount, &[]);
        assert!(every_option_refused_with(&vda, &unknown), "{mount}");
    }
}

#[test]
fn a_deleted_swap_file_still_listed_keeps_the_free_space_option() {
    let vda = btrfs_with_swap_mounted("UUID=AAAA-1 /swap btrfs subvol=/@swap 0 0", &[]);
    assert_eq!(why(&free_option(&vda)), None);
    let vda = btrfs_neighbour(&[
        ("@/etc/os-release", "PRETTY_NAME=\"Test Linux 1\"\n"),
        ("@/etc/fstab", "/swapfile none swap defaults 0 0\n"),
    ]);
    assert_eq!(why(&free_option(&vda)), None);
}

fn ext4_with_swap_file(fstab: &str, on_top: &[(&str, &str)]) -> Disk {
    let mut rig = Rig::new(vec![linux_disk(vec![root_part(EXT4)])]);
    clean_ext(&mut rig, "/dev/vda2");
    let mut files = vec![
        ("etc/os-release", "PRETTY_NAME=\"Test Linux 1\"\n"),
        ("etc/fstab", fstab),
        ("home/under-the-mount", ""),
    ];
    files.extend(on_top);
    rig.neighbour_root("/dev/vda2", "ext4", &files);
    scanned(&mut rig)
}

#[test]
fn a_swap_file_on_another_partition_than_an_ext4_root_cannot_be_told() {
    let vda = ext4_with_swap_file(
        "UUID=AAAA-1 / ext4 defaults 0 1\nUUID=BBBB-2 /home ext4 defaults 0 2\n\
         /home/swapfile none swap defaults 0 0\n",
        &[],
    );
    let unknown = Refusal::CantTell {
        what: "/dev/vda2".to_owned(),
    };
    assert!(every_option_refused_with(&vda, &unknown));
}

#[test]
fn a_swap_file_on_an_ext4_root_is_read_there() {
    let fstab = "UUID=AAAA-1 / ext4 defaults 0 1\nUUID=BBBB-2 /home ext4 defaults 0 2\n\
                 /swapfile none swap defaults 0 0\n";
    let awake = swap_file("SWAPSPACE2");
    let vda = ext4_with_swap_file(fstab, &[("swapfile", awake.as_str())]);
    assert_eq!(why(&free_option(&vda)), None);

    let hibernated = swap_file("S1SUSPEND");
    let vda = ext4_with_swap_file(fstab, &[("swapfile", hibernated.as_str())]);
    let refusal = Refusal::LinuxHibernated {
        device: "/dev/vda2".to_owned(),
    };
    assert!(every_option_refused_with(&vda, &refusal));
}

#[test]
fn a_neighbour_that_names_our_partition_labels_collides() {
    let mut rig = Rig::new(vec![linux_disk(vec![root_part(EXT4)])]);
    clean_ext(&mut rig, "/dev/vda2");
    rig.neighbour_root(
        "/dev/vda2",
        "ext4",
        &[
            ("etc/os-release", "PRETTY_NAME=\"Test Linux 1\"\n"),
            ("etc/fstab", "PARTLABEL=mars-efi /boot vfat defaults 0 2\n"),
        ],
    );
    let vda = scanned(&mut rig);
    assert!(every_option_refused_with(&vda, &Refusal::NameCollision));
}

fn mounted_windows() -> Rig {
    let rig = clean_windows();
    rig.mounted(0, 1, "/mnt/esp");
    rig
}

#[test]
fn a_mounted_partition_is_no_obstacle_unless_it_is_the_one_to_shrink() {
    let mut rig = mounted_windows();
    let vda = scanned(&mut rig);
    assert_eq!(why(&free_option(&vda)), None);
    assert_eq!(why(&shrink_option(&vda, 3)), None);
}

#[test]
fn a_mounted_partition_does_not_hide_that_the_one_to_shrink_is_mounted_too() {
    let mut rig = mounted_windows();
    rig.mounted(0, 3, "/mnt/windows");
    let vda = scanned(&mut rig);
    assert_eq!(why(&free_option(&vda)), None);
    assert_eq!(
        why(&shrink_option(&vda, 3)),
        Some(Refusal::Mounted {
            device: VDA3.to_owned(),
            at: "/mnt/windows".to_owned()
        })
    );
}

#[test]
fn a_partition_held_open_elsewhere_refuses_only_its_own_shrink() {
    let mut rig = mounted_windows();
    rig.busy(VDA3);
    let vda = scanned(&mut rig);
    assert_eq!(why(&free_option(&vda)), None);
    assert_eq!(
        why(&shrink_option(&vda, 3)),
        Some(Refusal::Busy {
            device: VDA3.to_owned()
        })
    );
}

#[test]
fn a_mounted_partition_does_not_hide_one_that_cannot_be_read() {
    let mut rig = mounted_windows();
    rig.runner
        .reply("/usr/bin/blkid -p -o export /dev/vda4", 4, "");
    let vda = scanned(&mut rig);
    assert!(every_option_refused_with(
        &vda,
        &Refusal::CantTell {
            what: "/dev/vda4".to_owned()
        }
    ));
}

fn two_disks() -> Rig {
    let mut rig = Rig::new(vec![
        windows_disk(DISK_MIB, C_MIB, true),
        disk(
            "/dev/vdb",
            DISK_MIB,
            vec![part(1, 1, 512, ESP_TYPE, "EFI", VFAT)],
        ),
    ]);
    rig.windows_ready();
    rig
}

#[test]
fn two_disks_with_one_disk_guid_refuse_beside() {
    let mut rig = two_disks();
    let shared = rig.fake_disks.gpt("/dev/vda").disk_guid;
    rig.fake_disks
        .change("/dev/vdb", |gpt| gpt.disk_guid = shared);
    let ctx = rig.context();
    let machine = scan_of(&ctx, &rig.state);
    assert!(every_option_refused_with(
        &disk_of(&machine, "/dev/vda"),
        &Refusal::SharedId
    ));
}

#[test]
fn two_partitions_with_one_partuuid_refuse_beside() {
    let mut rig = two_disks();
    let shared = beside_support::guid(&beside_support::partuuid(0, 1));
    rig.fake_disks
        .change("/dev/vdb", |gpt| gpt.entries[0].unique_guid = shared);
    let ctx = rig.context();
    let machine = scan_of(&ctx, &rig.state);
    assert!(every_option_refused_with(
        &disk_of(&machine, "/dev/vda"),
        &Refusal::SharedId
    ));
}

fn neighbour_rig() -> Rig {
    let mut rig = Rig::new(vec![linux_disk(vec![root_part(EXT4)])]);
    clean_ext(&mut rig, "/dev/vda2");
    rig.neighbour_root(
        "/dev/vda2",
        "ext4",
        &[("etc/os-release", "PRETTY_NAME=\"Test Linux 1\"\n")],
    );
    rig
}

#[test]
fn a_neighbour_that_stays_mounted_after_reading_cannot_be_told() {
    let mut rig = neighbour_rig();
    let at = rig.path("neighbour-mount/vda2").display().to_string();
    rig.runner
        .complain(&format!("/usr/bin/umount {at}"), 32, "target is busy");
    let vda = scanned(&mut rig);
    assert!(every_option_refused_with(
        &vda,
        &Refusal::CantTell {
            what: "/dev/vda2".to_owned()
        }
    ));
}

#[test]
fn a_mount_left_by_an_earlier_scan_is_unmounted_before_the_next_one() {
    let mut rig = neighbour_rig();
    let at = rig.path("neighbour-mount/vda2").display().to_string();
    rig.mounted(0, 2, &at);
    let ctx = rig.context();
    scan_of(&ctx, &rig.state);
    let lines = ctx.runner.command_lines();
    let unmount = lines
        .iter()
        .position(|line| *line == format!("/usr/bin/umount {at}"))
        .unwrap();
    let mount = lines
        .iter()
        .position(|line| line.starts_with("/usr/bin/mount ") && line.ends_with(&at))
        .unwrap();
    assert!(unmount < mount);
}
