#![expect(clippy::unwrap_used, reason = "tests stop at the first surprise")]

#[expect(
    dead_code,
    reason = "the scan and plan tests each use part of the shared rig"
)]
mod beside_support;

use std::collections::HashSet;

use beside_support::BTRFS;
use beside_support::Ctx;
use beside_support::DiskSpec;
use beside_support::ESP_TYPE;
use beside_support::EXT4;
use beside_support::GIB;
use beside_support::LINUX_TYPE;
use beside_support::MIB;
use beside_support::PartSpec;
use beside_support::ROOT_TYPE;
use beside_support::Rig;
use beside_support::VFAT;
use beside_support::XBOOTLDR_TYPE;
use beside_support::block_on;
use beside_support::disk;
use beside_support::disk_of;
use beside_support::ext_super_text;
use beside_support::free_option;
use beside_support::free_region;
use beside_support::hiberfil_head;
use beside_support::part;
use beside_support::partuuid;
use beside_support::plan_of;
use beside_support::scan_of;
use beside_support::shrink_option;
use beside_support::why;
use beside_support::windows_disk;
use mars_install_proto::BesideKind;
use mars_install_proto::BootPlace;
use mars_install_proto::DiskEffect;
use mars_install_proto::NamedSystem;
use mars_install_proto::PartitionRole;
use mars_install_proto::Plan;
use mars_install_proto::PlanKind;
use mars_install_proto::PlannedShrink;
use mars_install_proto::Refusal;
use mars_install_proto::Region;
use mars_install_proto::ShrinkFs;
use mars_install_proto::SystemKind;
use mars_install_proto::TypedWord;
use mars_installd::plan::BesideState;
use mars_installd::plan::ChosenDisk;
use mars_installd::plan::check_shrink_now;
use mars_installd::plan::rejudge_beside;
use mars_installd::state::PlanRefusal;
use mars_installd::state::PlanRequest;
use mars_installd::state::ShrinkBounds;
use mars_installd::state::ShrinkTarget;
use mars_installd::steps::StepErrorCode;
use mars_installd::units;
use sha2::Digest;
use sha2::Sha256;

const DISK_MIB: u64 = 256 * 1024;
const C_MIB: u64 = 100 * 1024;
const BLOCKS: u64 = 50 * 1024 * 256;
const FREE_BLOCKS: u64 = 25 * 1024 * 256;
const EXT_DEVICE: &str = "/dev/vda2";

fn clean_windows() -> Rig {
    let mut rig = Rig::new(vec![windows_disk(DISK_MIB, C_MIB, true)]);
    rig.windows_ready();
    rig
}

fn linux_disk(extra: Vec<PartSpec>) -> DiskSpec {
    let mut parts = vec![part(1, 1, 512, ESP_TYPE, "EFI", VFAT)];
    parts.extend(extra);
    disk("/dev/vda", 200 * 1024, parts)
}

fn root_part(blkid: &str) -> PartSpec {
    part(2, 513, 50 * 1024, LINUX_TYPE, "root", blkid)
}

fn free_request(rig: &Rig, ctx: &Ctx) -> PlanRequest {
    let vda = disk_of(&scan_of(ctx, &rig.state), "/dev/vda");
    rig.request(
        0,
        PlanKind::FreeSpace {
            region: free_region(&vda),
        },
    )
}

fn shrink_request(rig: &Rig, partition: u32, keeps_bytes: u64) -> PlanRequest {
    rig.request(
        0,
        PlanKind::Shrink {
            partition,
            keeps_bytes,
        },
    )
}

fn target(rig: &Rig, partition: u32) -> ShrinkTarget {
    ShrinkTarget {
        disk: rig.specs[0].id(),
        sequence: rig.specs[0].sequence,
        partition,
    }
}

fn check(ctx: &Ctx, state: &BesideState, target: &ShrinkTarget) -> Result<ShrinkBounds, Refusal> {
    block_on(check_shrink_now(ctx, state, target, &|_| {}))
}

fn chosen(rig: &Rig) -> ChosenDisk {
    ChosenDisk {
        id: rig.specs[0].id(),
        sequence: rig.specs[0].sequence,
    }
}

fn shrink_of(plan: &Plan) -> PlannedShrink {
    plan.body.beside.as_ref().unwrap().shrink.clone().unwrap()
}

fn ext_rig() -> Rig {
    let mut rig = Rig::new(vec![linux_disk(vec![root_part(EXT4)])]);
    rig.ext(EXT_DEVICE, "clean", "", BLOCKS, FREE_BLOCKS);
    rig.runner.reply("/usr/bin/e2fsck -fn /dev/vda2", 0, "");
    rig.runner.reply(
        "/usr/bin/resize2fs -P /dev/vda2",
        0,
        "resize2fs 1.47.2\nEstimated minimum size of the filesystem: 6553600\n",
    );
    rig
}

fn btrfs_rig(min_dev_size: &str, allocated: u64) -> Rig {
    let mut rig = Rig::new(vec![linux_disk(vec![root_part(BTRFS)])]);
    rig.btrfs(EXT_DEVICE, "AAAA-1", 1, 0, 10 * GIB, 50 * GIB);
    rig.neighbour_root(EXT_DEVICE, "btrfs", &[]);
    rig.runner
        .reply("/usr/bin/btrfs check --readonly /dev/vda2", 0, "");
    let at = rig.path("neighbour-mount/vda2").display().to_string();
    rig.runner.reply(
        &format!("/usr/bin/btrfs inspect-internal min-dev-size {at}"),
        0,
        min_dev_size,
    );
    rig.runner.reply(
        "/usr/bin/btrfs filesystem show --raw /dev/vda2",
        0,
        &format!(
            "Label: none  uuid: aaaa\n\tTotal devices 1 FS bytes used {}\n\tdevid    1 size {} used {allocated} path /dev/vda2\n\n",
            10 * GIB,
            50 * GIB
        ),
    );
    rig
}

fn round_up(bytes: u64) -> u64 {
    bytes.div_ceil(MIB) * MIB
}

fn min_keep(floor: u64, size: u64) -> u64 {
    round_up(floor + (10 * GIB).max(size / 10))
}

#[test]
fn a_free_space_plan_asks_for_no_word_and_shares_the_windows_boot_partition() {
    let mut rig = clean_windows();
    let ctx = rig.context();
    let request = free_request(&rig, &ctx);
    let plan = plan_of(&ctx, &rig.state, &request).unwrap();
    assert_eq!(plan.body.typed_word, None);
    assert!(plan.body.lost.is_empty());
    let beside = plan.body.beside.as_ref().unwrap();
    assert_eq!(beside.shrink, None);
    assert_eq!(
        beside.boot,
        BootPlace::WindowsEsp {
            partuuid: partuuid(0, 1),
            path: "/dev/vda1".to_owned()
        }
    );
    assert_eq!(
        beside.neighbours,
        [NamedSystem {
            kind: SystemKind::Windows,
            name: "Windows".to_owned()
        }]
    );
    assert_eq!(beside.kept.len(), 4);
    let [boot, root] = plan.body.partitions.as_slice() else {
        panic!("a beside plan has a boot and a root partition")
    };
    let region_start = (277 + C_MIB + 1024) * MIB;
    assert_eq!((boot.number, boot.role), (5, PartitionRole::Xbootldr));
    assert_eq!(boot.type_guid, XBOOTLDR_TYPE);
    assert_eq!(boot.name, "mars-boot");
    assert_eq!((boot.start_bytes, boot.size_bytes), (region_start, 2 * GIB));
    assert!(!boot.no_auto);
    assert_eq!((root.number, root.role), (6, PartitionRole::Root));
    assert_eq!(root.type_guid, ROOT_TYPE);
    assert_eq!(root.name, "mars-installing");
    assert!(root.no_auto);
    assert_eq!(root.start_bytes, region_start + 2 * GIB);
    assert_eq!(root.start_bytes + root.size_bytes, (DISK_MIB - 1) * MIB);
}

#[test]
fn new_partitions_get_ids_nothing_on_the_machine_has() {
    let mut rig = clean_windows();
    let ctx = rig.context();
    let request = free_request(&rig, &ctx);
    let plan = plan_of(&ctx, &rig.state, &request).unwrap();
    let existing: HashSet<String> = (1..=4).map(|number| partuuid(0, number)).collect();
    let fresh: HashSet<String> = plan
        .body
        .partitions
        .iter()
        .map(|planned| planned.partuuid.clone())
        .collect();
    assert_eq!(fresh.len(), 2);
    assert!(fresh.is_disjoint(&existing));
    assert_eq!(plan.body.esp_volume_id.len(), 8);
}

#[test]
fn a_shrink_plan_asks_for_the_shrink_word_and_says_what_it_will_do() {
    let mut rig = clean_windows();
    let ctx = rig.context();
    let keeps = 60 * GIB + 1000;
    let plan = plan_of(&ctx, &rig.state, &shrink_request(&rig, 3, keeps)).unwrap();
    assert_eq!(plan.body.typed_word, Some(TypedWord::Shrink));
    let shrink = shrink_of(&plan);
    assert_eq!(shrink.partition, 3);
    assert_eq!(shrink.partuuid, partuuid(0, 3));
    assert_eq!(shrink.path, "/dev/vda3");
    assert_eq!(shrink.fs, ShrinkFs::Ntfs);
    assert_eq!(shrink.start_bytes, 277 * MIB);
    assert_eq!(shrink.old_size_bytes, C_MIB * MIB);
    assert_eq!(shrink.new_fs_bytes, keeps);
    assert_eq!(shrink.new_size_bytes, 60 * GIB + MIB);
    assert_eq!(shrink.checked_superblock, None);
    let boot = &plan.body.partitions[0];
    assert_eq!(boot.start_bytes, shrink.new_end_bytes());
    let root = &plan.body.partitions[1];
    assert_eq!(root.start_bytes + root.size_bytes, (277 + C_MIB) * MIB);
}

#[test]
fn a_keep_outside_the_offered_bounds_is_not_offered() {
    let mut rig = clean_windows();
    let ctx = rig.context();
    let size = C_MIB * MIB;
    let below = min_keep(40 * GIB, size) - MIB;
    let above = size - 32 * GIB + MIB;
    for keeps in [below, above] {
        let refused = plan_of(&ctx, &rig.state, &shrink_request(&rig, 3, keeps));
        assert_eq!(refused, Err(PlanRefusal::NotOffered), "{keeps}");
    }
}

#[test]
fn a_region_that_was_not_offered_is_not_offered() {
    let mut rig = clean_windows();
    let ctx = rig.context();
    let region = Region {
        start_bytes: MIB,
        size_bytes: 64 * GIB,
    };
    let request = rig.request(0, PlanKind::FreeSpace { region });
    assert_eq!(
        plan_of(&ctx, &rig.state, &request),
        Err(PlanRefusal::NotOffered)
    );
}

#[test]
fn a_hibernated_windows_gets_no_plan() {
    let mut rig = clean_windows();
    rig.hiberfil("/dev/vda3", &hiberfil_head("HIBR"));
    let ctx = rig.context();
    let request = rig.request(
        0,
        PlanKind::FreeSpace {
            region: Region {
                start_bytes: MIB,
                size_bytes: 64 * GIB,
            },
        },
    );
    assert_eq!(
        plan_of(&ctx, &rig.state, &request),
        Err(PlanRefusal::Refused(Refusal::Hibernated {
            device: "/dev/vda3".to_owned()
        }))
    );
}

#[test]
fn on_battery_the_shrink_plan_is_refused_and_free_space_is_not() {
    let mut rig = clean_windows();
    rig.power(true);
    let ctx = rig.context();
    let free = free_request(&rig, &ctx);
    assert!(plan_of(&ctx, &rig.state, &free).is_ok());
    let shrink = plan_of(&ctx, &rig.state, &shrink_request(&rig, 3, 60 * GIB));
    assert_eq!(shrink, Err(PlanRefusal::Refused(Refusal::OnBattery)));
}

#[test]
fn a_disk_with_linux_on_it_gets_its_own_boot_partition() {
    let mut spec = windows_disk(DISK_MIB, C_MIB, true);
    spec.parts.push(part(
        5,
        277 + C_MIB + 1024,
        10 * 1024,
        LINUX_TYPE,
        "linux",
        EXT4,
    ));
    let mut rig = Rig::new(vec![spec]);
    rig.windows_ready();
    rig.ext("/dev/vda5", "clean", "", 10 * 1024 * 256, 5 * 1024 * 256);
    let ctx = rig.context();
    let request = free_request(&rig, &ctx);
    let plan = plan_of(&ctx, &rig.state, &request).unwrap();
    assert_eq!(plan.body.beside.as_ref().unwrap().boot, BootPlace::OwnEsp);
    let boot = &plan.body.partitions[0];
    assert_eq!((boot.number, boot.role), (6, PartitionRole::Esp));
    assert_eq!(boot.type_guid, ESP_TYPE);
    assert_eq!(boot.name, "mars-efi");
    assert_eq!(plan.body.partitions[1].number, 7);
}

#[test]
fn a_windows_boot_partition_that_already_boots_something_else_is_not_shared() {
    let listings = [
        "::/EFI/Microsoft/Boot/bootmgfw.efi\n::/EFI/systemd/systemd-bootx64.efi\n",
        "::/EFI/Microsoft/Boot/bootmgfw.efi\n::/loader/loader.conf\n",
        "::/EFI/Microsoft/Boot/bootmgfw.efi\n::/EFI/ubuntu/shimx64.efi\n",
        "::/EFI/Microsoft/Boot/bootmgfw.efi\n::/EFI/Linux/arch.efi\n",
    ];
    for listing in listings {
        let mut rig = clean_windows();
        rig.esp_files("/dev/vda1", listing, 200 * MIB);
        let ctx = rig.context();
        let request = free_request(&rig, &ctx);
        let plan = plan_of(&ctx, &rig.state, &request).unwrap();
        assert_eq!(
            plan.body.beside.unwrap().boot,
            BootPlace::OwnEsp,
            "{listing}"
        );
    }
}

#[test]
fn a_windows_boot_partition_without_room_is_not_shared() {
    let mut rig = clean_windows();
    rig.esp_files("/dev/vda1", "::/EFI/Microsoft/Boot/bootmgfw.efi\n", 4 * MIB);
    let ctx = rig.context();
    let request = free_request(&rig, &ctx);
    let plan = plan_of(&ctx, &rig.state, &request).unwrap();
    assert_eq!(plan.body.beside.unwrap().boot, BootPlace::OwnEsp);
}

#[test]
fn a_boot_partition_that_firmware_does_not_name_is_not_shared() {
    let mut rig = clean_windows();
    rig.boot_entry(
        0,
        &partuuid(0, 2),
        "Windows Boot Manager",
        "\\EFI\\Microsoft\\Boot\\bootmgfw.efi",
    );
    let ctx = rig.context();
    let request = free_request(&rig, &ctx);
    let plan = plan_of(&ctx, &rig.state, &request).unwrap();
    assert_eq!(plan.body.beside.unwrap().boot, BootPlace::OwnEsp);
}

fn neighbour_rig(fstab: &str) -> Rig {
    let mut rig = Rig::new(vec![linux_disk(vec![root_part(EXT4)])]);
    rig.ext(EXT_DEVICE, "clean", "", BLOCKS, FREE_BLOCKS);
    rig.neighbour_root(
        EXT_DEVICE,
        "ext4",
        &[
            ("etc/os-release", "PRETTY_NAME=\"Test Linux 1\"\n"),
            ("etc/fstab", fstab),
        ],
    );
    rig
}

#[test]
fn partition_numbers_a_neighbour_names_are_left_alone() {
    let mut rig = neighbour_rig("/dev/vda3 /data ext4 defaults 0 2\n/dev/vda4 none swap sw 0 0\n");
    let ctx = rig.context();
    let request = free_request(&rig, &ctx);
    let plan = plan_of(&ctx, &rig.state, &request).unwrap();
    let numbers: Vec<u32> = plan
        .body
        .partitions
        .iter()
        .map(|planned| planned.number)
        .collect();
    assert_eq!(numbers, [5, 6]);
    assert_eq!(
        plan.body.beside.unwrap().neighbours,
        [NamedSystem {
            kind: SystemKind::Linux,
            name: "Test Linux 1".to_owned()
        }]
    );
}

#[test]
fn without_a_neighbour_naming_them_the_numbers_follow_the_highest() {
    let mut rig = neighbour_rig("UUID=1234 / ext4 defaults 0 1\n");
    let ctx = rig.context();
    let request = free_request(&rig, &ctx);
    let plan = plan_of(&ctx, &rig.state, &request).unwrap();
    let numbers: Vec<u32> = plan
        .body
        .partitions
        .iter()
        .map(|planned| planned.number)
        .collect();
    assert_eq!(numbers, [3, 4]);
}

#[test]
fn a_neighbour_using_our_partition_names_gets_no_plan() {
    let mut rig = neighbour_rig("PARTLABEL=mars-efi /boot vfat defaults 0 2\n");
    let ctx = rig.context();
    let request = rig.request(
        0,
        PlanKind::FreeSpace {
            region: Region {
                start_bytes: MIB,
                size_bytes: 64 * GIB,
            },
        },
    );
    assert_eq!(
        plan_of(&ctx, &rig.state, &request),
        Err(PlanRefusal::Refused(Refusal::NameCollision))
    );
}

#[test]
fn an_ext_shrink_must_be_checked_before_it_is_planned() {
    let mut rig = ext_rig();
    let ctx = rig.context();
    let vda = disk_of(&scan_of(&ctx, &rig.state), "/dev/vda");
    let option = shrink_option(&vda, 2);
    assert_eq!(why(&option), None);
    let used = 25 * GIB;
    let estimate = used + used / 5 + 512 * MIB;
    assert!(matches!(
        option.kind,
        BesideKind::Shrink { min_keep_bytes, needs_check: true, .. }
            if min_keep_bytes == min_keep(estimate, 50 * GIB)
    ));
    let refused = plan_of(&ctx, &rig.state, &shrink_request(&rig, 2, 45 * GIB));
    assert_eq!(
        refused,
        Err(PlanRefusal::Refused(Refusal::ShrinkNotChecked))
    );
}

#[test]
fn a_clean_ext_check_gives_bounds_from_the_resize_floor() {
    let mut rig = ext_rig();
    let ctx = rig.context();
    let bounds = check(&ctx, &rig.state, &target(&rig, 2)).unwrap();
    assert_eq!(bounds.min_keep_bytes, min_keep(25 * GIB, 50 * GIB));
    assert_eq!(bounds.max_keep_bytes, 50 * GIB);
    let vda = disk_of(&scan_of(&ctx, &rig.state), "/dev/vda");
    assert!(matches!(
        shrink_option(&vda, 2).kind,
        BesideKind::Shrink {
            needs_check: false,
            ..
        }
    ));
}

#[test]
fn an_ext_check_falls_back_to_the_estimate_when_resize2fs_will_not_say() {
    let mut rig = ext_rig();
    rig.runner
        .complain("/usr/bin/resize2fs -P /dev/vda2", 1, "needs fsck");
    let ctx = rig.context();
    let bounds = check(&ctx, &rig.state, &target(&rig, 2)).unwrap();
    let used = 25 * GIB;
    let estimate = used + used / 5 + 512 * MIB;
    assert_eq!(bounds.min_keep_bytes, min_keep(estimate, 50 * GIB));
}

#[test]
fn an_ext_check_that_finds_errors_fails_and_one_that_cannot_run_cannot_tell() {
    for (exit_code, expected) in [
        (
            4,
            Refusal::ShrinkCheckFailed {
                device: EXT_DEVICE.to_owned(),
            },
        ),
        (
            8,
            Refusal::CantTell {
                what: EXT_DEVICE.to_owned(),
            },
        ),
    ] {
        let mut rig = ext_rig();
        rig.runner
            .reply("/usr/bin/e2fsck -fn /dev/vda2", exit_code, "");
        let ctx = rig.context();
        let refused = check(&ctx, &rig.state, &target(&rig, 2));
        assert_eq!(refused, Err(expected), "exit {exit_code}");
    }
}

#[test]
fn an_ext_superblock_that_changes_during_the_check_is_stale() {
    let mut rig = ext_rig();
    let before = ext_super_text("clean", "", BLOCKS, FREE_BLOCKS);
    let after = ext_super_text("clean", "", BLOCKS, FREE_BLOCKS - 100);
    let key = "/usr/bin/dumpe2fs -h /dev/vda2";
    rig.runner.reply_then(key, 0, &before);
    rig.runner.reply_then(key, 0, &after);
    let ctx = rig.context();
    let stale = check(&ctx, &rig.state, &target(&rig, 2));
    assert_eq!(stale, Err(Refusal::ShrinkCheckStale));
}

#[test]
fn a_plan_after_a_clean_ext_check_names_the_superblock_it_was_checked_against() {
    let mut rig = ext_rig();
    let ctx = rig.context();
    check(&ctx, &rig.state, &target(&rig, 2)).unwrap();
    let keeps = 40 * GIB + MIB + 100;
    let plan = plan_of(&ctx, &rig.state, &shrink_request(&rig, 2, keeps)).unwrap();
    assert_eq!(plan.body.typed_word, Some(TypedWord::Shrink));
    let shrink = shrink_of(&plan);
    let text = ext_super_text("clean", "", BLOCKS, FREE_BLOCKS);
    assert_eq!(
        shrink.checked_superblock,
        Some(units::hex(&Sha256::digest(text.as_bytes())))
    );
    assert_eq!(shrink.fs, ShrinkFs::Ext4);
    assert_eq!(shrink.new_fs_bytes, 40 * GIB + MIB);
    assert_eq!(shrink.new_size_bytes, 40 * GIB + 2 * MIB);
    assert_eq!(shrink.new_fs_bytes % 4096, 0);
    assert_eq!(shrink.old_size_bytes, 50 * GIB);
}

#[test]
fn a_check_does_not_carry_over_to_a_filesystem_that_changed_since() {
    let state = BesideState::new();
    let mut checked = ext_rig();
    let ctx = checked.context();
    check(&ctx, &state, &target(&checked, 2)).unwrap();
    let mut changed = ext_rig();
    changed.ext(EXT_DEVICE, "clean", "", BLOCKS, FREE_BLOCKS - 100);
    let ctx = changed.context();
    let stale = plan_of(&ctx, &state, &shrink_request(&changed, 2, 40 * GIB));
    assert_eq!(stale, Err(PlanRefusal::Refused(Refusal::ShrinkCheckStale)));
}

#[test]
fn a_btrfs_floor_is_the_larger_of_the_minimum_device_size_and_what_is_allocated() {
    for (min_dev, allocated, floor) in [
        ("8589934592 (8.00GiB)\n", 20 * GIB, 20 * GIB),
        ("26843545600 (25.00GiB)\n", 20 * GIB, 25 * GIB),
    ] {
        let mut rig = btrfs_rig(min_dev, allocated);
        let ctx = rig.context();
        let bounds = check(&ctx, &rig.state, &target(&rig, 2)).unwrap();
        assert_eq!(
            bounds.min_keep_bytes,
            min_keep(floor, 50 * GIB),
            "{min_dev}"
        );
        assert_eq!(bounds.max_keep_bytes, 50 * GIB);
    }
}

#[test]
fn an_unchecked_btrfs_is_estimated_from_its_use_plus_a_margin() {
    let mut rig = btrfs_rig("8589934592\n", 20 * GIB);
    let ctx = rig.context();
    let vda = disk_of(&scan_of(&ctx, &rig.state), "/dev/vda");
    let used = 10 * GIB;
    let estimate = used + used * 15 / 100;
    assert!(matches!(
        shrink_option(&vda, 2).kind,
        BesideKind::Shrink { min_keep_bytes, needs_check: true, .. }
            if min_keep_bytes == min_keep(estimate, 50 * GIB)
    ));
}

#[test]
fn a_plan_after_a_clean_btrfs_check_names_the_checked_superblock() {
    let mut rig = btrfs_rig("8589934592\n", 20 * GIB);
    let ctx = rig.context();
    check(&ctx, &rig.state, &target(&rig, 2)).unwrap();
    let plan = plan_of(&ctx, &rig.state, &shrink_request(&rig, 2, 40 * GIB)).unwrap();
    let shrink = shrink_of(&plan);
    let text = beside_support::btrfs_super_text("AAAA-1", 1, 0, 10 * GIB, 50 * GIB);
    assert_eq!(
        shrink.checked_superblock,
        Some(units::hex(&Sha256::digest(text.as_bytes())))
    );
    assert_eq!(shrink.fs, ShrinkFs::Btrfs);
    assert_eq!(shrink.new_fs_bytes, 40 * GIB);
}

#[test]
fn a_btrfs_check_that_finds_errors_fails() {
    let mut rig = btrfs_rig("8589934592\n", 20 * GIB);
    rig.runner
        .reply("/usr/bin/btrfs check --readonly /dev/vda2", 1, "");
    let ctx = rig.context();
    let refused = check(&ctx, &rig.state, &target(&rig, 2));
    assert_eq!(
        refused,
        Err(Refusal::ShrinkCheckFailed {
            device: EXT_DEVICE.to_owned()
        })
    );
}

#[test]
fn a_plan_is_judged_again_unchanged_when_nothing_moved() {
    let mut rig = clean_windows();
    let ctx = rig.context();
    let request = free_request(&rig, &ctx);
    let plan = plan_of(&ctx, &rig.state, &request).unwrap();
    let rejudged = block_on(rejudge_beside(&ctx, &rig.state, &plan, &chosen(&rig))).unwrap();
    assert_eq!(rejudged.disk.view.path, "/dev/vda");
    assert_eq!(rejudged.disk_guid, "d0000000-0000-4000-8000-000000000000");
    let shrink = plan_of(&ctx, &rig.state, &shrink_request(&rig, 3, 60 * GIB)).unwrap();
    assert!(block_on(rejudge_beside(&ctx, &rig.state, &shrink, &chosen(&rig))).is_ok());
}

#[test]
fn a_plan_is_not_the_one_reviewed_once_the_table_changed() {
    let mut rig = clean_windows();
    let ctx = rig.context();
    let request = free_request(&rig, &ctx);
    let plan = plan_of(&ctx, &rig.state, &request).unwrap();
    rig.fake_disks.touch("/dev/vda");
    let changed = block_on(rejudge_beside(&ctx, &rig.state, &plan, &chosen(&rig)));
    let error = changed.unwrap_err();
    assert_eq!(error.code, StepErrorCode::DiskChanged);
    assert!(matches!(error.disk_effect, DiskEffect::Untouched));
}

#[test]
fn a_shrink_plan_is_not_the_one_reviewed_once_the_filesystem_changed() {
    let state = BesideState::new();
    let mut checked = ext_rig();
    let ctx = checked.context();
    check(&ctx, &state, &target(&checked, 2)).unwrap();
    let plan = plan_of(&ctx, &state, &shrink_request(&checked, 2, 40 * GIB)).unwrap();
    let mut changed = ext_rig();
    changed.ext(EXT_DEVICE, "clean", "", BLOCKS, FREE_BLOCKS - 100);
    let ctx = changed.context();
    let error = block_on(rejudge_beside(&ctx, &state, &plan, &chosen(&changed))).unwrap_err();
    assert_eq!(error.code, StepErrorCode::DiskChanged);
    assert!(matches!(error.disk_effect, DiskEffect::Untouched));
}

#[test]
fn a_replugged_disk_is_not_the_one_reviewed() {
    let mut rig = clean_windows();
    let ctx = rig.context();
    let request = free_request(&rig, &ctx);
    let plan = plan_of(&ctx, &rig.state, &request).unwrap();
    let other = ChosenDisk {
        id: rig.specs[0].id(),
        sequence: rig.specs[0].sequence + 1,
    };
    let error = block_on(rejudge_beside(&ctx, &rig.state, &plan, &other)).unwrap_err();
    assert_eq!(error.code, StepErrorCode::DiskChanged);
}

#[test]
fn the_free_space_option_matches_the_plan_it_leads_to() {
    let mut rig = clean_windows();
    let ctx = rig.context();
    let vda = disk_of(&scan_of(&ctx, &rig.state), "/dev/vda");
    assert_eq!(why(&free_option(&vda)), None);
    let request = free_request(&rig, &ctx);
    assert!(plan_of(&ctx, &rig.state, &request).is_ok());
}

#[test]
fn a_shrink_plan_whose_new_size_fell_below_the_floor_is_not_the_one_reviewed() {
    let mut rig = clean_windows();
    let ctx = rig.context();
    let plan = plan_of(&ctx, &rig.state, &shrink_request(&rig, 3, 60 * GIB)).unwrap();
    let mut grown = clean_windows();
    grown.ntfs("/dev/vda3", C_MIB * MIB, 70 * GIB);
    let ctx = grown.context();
    let error = block_on(rejudge_beside(&ctx, &rig.state, &plan, &chosen(&grown))).unwrap_err();
    assert_eq!(error.code, StepErrorCode::DiskChanged);
}
