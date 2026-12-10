#![expect(clippy::unwrap_used, reason = "tests stop at the first surprise")]

#[expect(
    dead_code,
    reason = "the scan, plan and write tests each use part of the shared rig"
)]
mod beside_support;

use std::sync::Arc;

use beside_support::BTRFS;
use beside_support::BTRFS_DEVID;
use beside_support::Ctx;
use beside_support::ESP_TYPE;
use beside_support::EXT4;
use beside_support::GIB;
use beside_support::LINUX_TYPE;
use beside_support::Rig;
use beside_support::SECTOR;
use beside_support::VFAT;
use beside_support::block_on;
use beside_support::btrfs_super_text;
use beside_support::disk;
use beside_support::ext_super_text;
use beside_support::ntfs_info;
use beside_support::part;
use beside_support::plan_of;
use beside_support::windows_disk;
use mars_install_proto::DiskChange;
use mars_install_proto::DiskEffect;
use mars_install_proto::ErrorCode;
use mars_install_proto::InstallKind;
use mars_install_proto::Plan;
use mars_install_proto::PlanKind;
use mars_install_proto::PlannedShrink;
use mars_install_proto::Progress;
use mars_install_proto::Step;
use mars_installd::journal::InstallId;
use mars_installd::journal::InstallMode;
use mars_installd::journal::NvramRecord;
use mars_installd::journal::Phase;
use mars_installd::plan::ChosenDisk;
use mars_installd::plan::check_shrink_now;
use mars_installd::runner::Interruption;
use mars_installd::state::ShrinkTarget;
use mars_installd::steps::DiskLedger;
use mars_installd::steps::StepError;
use mars_installd::steps::shrink_neighbour;
use mars_installd::table::GptEntry;

const DISK: &str = "/dev/vda";
const LINUX_DEVICE: &str = "/dev/vda2";
const WINDOWS_DEVICE: &str = "/dev/vda3";
const BLOCKS: u64 = 50 * 1024 * 256;
const FREE_BLOCKS: u64 = 25 * 1024 * 256;
const BLOCK_BYTES: u64 = 4096;
const PARTX: &str = "/usr/bin/partx --update /dev/vda";
const SETTLE: &str = "/usr/bin/udevadm settle --timeout=30";

struct Shrinking {
    rig: Rig,
    ctx: Ctx,
    plan: Plan,
}

impl Shrinking {
    fn new(mut rig: Rig, partition: u32, keeps_bytes: u64, checked: bool) -> Self {
        let mut ctx = rig.context();
        if checked {
            let target = ShrinkTarget {
                disk: rig.specs[0].id(),
                sequence: rig.specs[0].sequence,
                partition,
            };
            block_on(check_shrink_now(&ctx, &rig.state, &target, &|_| {})).unwrap();
        }
        let request = rig.request(
            0,
            PlanKind::Shrink {
                partition,
                keeps_bytes,
            },
        );
        let plan = plan_of(&ctx, &rig.state, &request).unwrap();
        script_table_edit(&mut ctx, &rig, &shrink_of(&plan));
        Self { rig, ctx, plan }
    }

    fn shrink(&self) -> PlannedShrink {
        shrink_of(&self.plan)
    }

    fn run(&self) -> Result<(), StepError> {
        let record = NvramRecord {
            install_id: InstallId::random(),
            disk_guid: "d0000000-0000-4000-8000-000000000000".to_owned(),
            mode: InstallMode::Beside,
            phase: Phase::Preflight,
            shrink: Some(self.shrink()),
            partitions: Vec::new(),
            esp: None,
            entry: None,
        };
        let chosen = ChosenDisk {
            id: self.rig.specs[0].id(),
            sequence: self.rig.specs[0].sequence,
        };
        let report = |_: Progress| {};
        let mut ledger = DiskLedger::new(InstallKind::Beside);
        block_on(shrink_neighbour(
            &self.ctx,
            &self.rig.state,
            &self.plan,
            &chosen,
            &record,
            &mut ledger,
            &report,
        ))
        .map_err(|error| ledger.told(Step::Shrink, error))
    }

    fn times_run(&self, key: &str) -> usize {
        self.ctx
            .runner
            .command_lines()
            .iter()
            .filter(|line| *line == key)
            .count()
    }

    fn order_of(&self, keys: &[&str]) -> Vec<usize> {
        let lines = self.ctx.runner.command_lines();
        let mut from = 0;
        keys.iter()
            .map(|key| {
                let first = lines.iter().position(|line| line == key);
                let next = lines[from..].iter().position(|line| line == key);
                let at = next
                    .map(|offset| from + offset)
                    .or(first)
                    .unwrap_or_else(|| panic!("{key} never ran"));
                from = at + 1;
                at
            })
            .collect()
    }

    fn entries(&self) -> Vec<GptEntry> {
        self.rig.fake_disks.gpt(DISK).entries
    }

    fn phase(&self) -> Phase {
        NvramRecord::read(&*self.rig.efivars)
            .unwrap()
            .unwrap()
            .phase
    }

    fn assert_only_the_shrunk_partition_moved(&self, before: &[GptEntry]) {
        let shrink = self.shrink();
        let after = self.entries();
        assert_eq!(after.len(), before.len());
        for (was, now) in before.iter().zip(&after) {
            if was.number == shrink.partition {
                assert_eq!(now.first_lba, was.first_lba);
                assert_eq!((now.last_lba + 1) * SECTOR, shrink.new_end_bytes());
                assert_eq!(now.unique_guid, was.unique_guid);
            } else {
                assert_eq!(now, was);
            }
        }
    }
}

fn shrink_of(plan: &Plan) -> PlannedShrink {
    plan.body.beside.as_ref().unwrap().shrink.clone().unwrap()
}

fn table_edit_key(shrink: &PlannedShrink) -> String {
    format!(
        "/usr/bin/sfdisk --lock=yes --no-reread -N {} {DISK}",
        shrink.partition
    )
}

fn script_table_edit(ctx: &mut Ctx, rig: &Rig, shrink: &PlannedShrink) {
    let key = table_edit_key(shrink);
    ctx.runner.reply(&key, 0, "");
    let disks = Arc::clone(&rig.fake_disks);
    let number = shrink.partition;
    let last_lba = shrink.new_end_bytes() / SECTOR - 1;
    ctx.runner.when_run(
        &key,
        Box::new(move || {
            disks.change(DISK, |gpt| {
                for entry in gpt.entries.iter_mut().filter(|e| e.number == number) {
                    entry.last_lba = last_lba;
                }
            });
        }),
    );
    ctx.runner.reply(PARTX, 0, "");
    ctx.runner.reply(SETTLE, 0, "");
}

fn ntfs_shrinking() -> Shrinking {
    let mut rig = Rig::new(vec![windows_disk(256 * 1024, 100 * 1024, true)]);
    rig.windows_ready();
    let mut shrinking = Shrinking::new(rig, 3, 60 * GIB + 1000, false);
    let new_fs = shrinking.shrink().new_fs_bytes;
    let runner = &mut shrinking.ctx.runner;
    let info = format!("/usr/bin/ntfsresize --info --force --no-progress-bar {WINDOWS_DEVICE}");
    runner.reply(
        &format!("/usr/bin/ntfsresize --no-action --size {new_fs} {WINDOWS_DEVICE}"),
        0,
        "",
    );
    let resize = ntfs_resize_key(new_fs);
    runner.reply(&resize, 0, "");
    runner.reply_after(&resize, &info, 0, &ntfs_info(new_fs, 40 * GIB));
    shrinking
}

fn ntfs_resize_key(new_fs: u64) -> String {
    format!("/usr/bin/ntfsresize --size {new_fs} {WINDOWS_DEVICE}")
}

fn linux_rig(blkid: &str) -> Rig {
    let parts = vec![
        part(1, 1, 512, ESP_TYPE, "EFI", VFAT),
        part(2, 513, 50 * 1024, LINUX_TYPE, "root", blkid),
    ];
    Rig::new(vec![disk(DISK, 200 * 1024, parts)])
}

fn ext_shrinking() -> Shrinking {
    let mut rig = linux_rig(EXT4);
    rig.ext(LINUX_DEVICE, "clean", "", BLOCKS, FREE_BLOCKS);
    rig.runner.reply("/usr/bin/e2fsck -fn /dev/vda2", 0, "");
    rig.runner.reply(
        "/usr/bin/resize2fs -P /dev/vda2",
        0,
        "resize2fs 1.47.2\nEstimated minimum size of the filesystem: 6553600\n",
    );
    let mut shrinking = Shrinking::new(rig, 2, 40 * GIB + 1024 * 1024 + 100, true);
    let new_fs = shrinking.shrink().new_fs_bytes;
    let new_blocks = new_fs / BLOCK_BYTES;
    let runner = &mut shrinking.ctx.runner;
    runner.reply("/usr/bin/e2fsck -f -p /dev/vda2", 0, "");
    runner.reply("/usr/bin/e2fsck -f -n /dev/vda2", 0, "");
    let resize = format!("/usr/bin/resize2fs {LINUX_DEVICE} {}K", new_fs / 1024);
    runner.reply(&resize, 0, "");
    runner.reply_after(
        &resize,
        "/usr/bin/dumpe2fs -h /dev/vda2",
        0,
        &ext_super_text("clean", "", new_blocks, FREE_BLOCKS - (BLOCKS - new_blocks)),
    );
    shrinking
}

fn btrfs_shrinking() -> Shrinking {
    let mut rig = linux_rig(BTRFS);
    rig.btrfs(LINUX_DEVICE, "AAAA-1", 1, 0, 10 * GIB, 50 * GIB);
    rig.neighbour_root(LINUX_DEVICE, "btrfs", &[]);
    rig.runner
        .reply("/usr/bin/btrfs check --readonly /dev/vda2", 0, "");
    let looked_at = rig.path("neighbour-mount/vda2").display().to_string();
    rig.runner.reply(
        &format!("/usr/bin/btrfs inspect-internal min-dev-size {looked_at}"),
        0,
        "8589934592\n",
    );
    rig.runner.reply(
        "/usr/bin/btrfs filesystem show --raw /dev/vda2",
        0,
        &format!(
            "Label: none  uuid: aaaa\n\tTotal devices 1 FS bytes used {}\n\tdevid    1 size {} used {} path /dev/vda2\n\n",
            10 * GIB,
            50 * GIB,
            20 * GIB
        ),
    );
    let mut shrinking = Shrinking::new(rig, 2, 40 * GIB, true);
    script_btrfs_resize(&mut shrinking);
    shrinking
}

fn script_btrfs_resize(shrinking: &mut Shrinking) {
    let new_fs = shrinking.shrink().new_fs_bytes;
    let at = shrinking.rig.path("neighbour-mount").display().to_string();
    let runner = &mut shrinking.ctx.runner;
    runner.reply(
        &format!(
            "/usr/bin/mount -t btrfs -o rw,subvolid=5,noatime,skip_balance,nodiscard {LINUX_DEVICE} {at}"
        ),
        0,
        "",
    );
    let resize = format!("/usr/bin/btrfs filesystem resize {BTRFS_DEVID}:{new_fs} {at}");
    runner.reply(&resize, 0, "");
    runner.reply_after(
        &resize,
        "/usr/bin/btrfs inspect-internal dump-super /dev/vda2",
        0,
        &btrfs_super_text("AAAA-1", 1, 0, 10 * GIB, new_fs),
    );
    runner.reply(&format!("/usr/bin/sync -f {at}"), 0, "");
    runner.reply(&format!("/usr/bin/umount {at}"), 0, "");
}

#[test]
fn an_ntfs_shrink_resizes_the_filesystem_before_the_partition() {
    let shrinking = ntfs_shrinking();
    let before = shrinking.entries();
    let shrink = shrinking.shrink();
    shrinking.run().unwrap();
    let dry_run = format!(
        "/usr/bin/ntfsresize --no-action --size {} {WINDOWS_DEVICE}",
        shrink.new_fs_bytes
    );
    let order = shrinking.order_of(&[
        &dry_run,
        &ntfs_resize_key(shrink.new_fs_bytes),
        &table_edit_key(&shrink),
        PARTX,
    ]);
    assert!(order.is_sorted(), "{order:?}");
    shrinking.assert_only_the_shrunk_partition_moved(&before);
    assert_eq!(shrinking.phase(), Phase::ShrinkDone);
}

#[test]
fn an_ext4_shrink_checks_the_filesystem_then_resizes_it_then_the_partition() {
    let shrinking = ext_shrinking();
    let before = shrinking.entries();
    let shrink = shrinking.shrink();
    shrinking.run().unwrap();
    let order = shrinking.order_of(&[
        "/usr/bin/e2fsck -f -p /dev/vda2",
        &format!(
            "/usr/bin/resize2fs {LINUX_DEVICE} {}K",
            shrink.new_fs_bytes / 1024
        ),
        &table_edit_key(&shrink),
        "/usr/bin/e2fsck -f -n /dev/vda2",
    ]);
    assert!(order.is_sorted(), "{order:?}");
    shrinking.assert_only_the_shrunk_partition_moved(&before);
    assert_eq!(shrinking.phase(), Phase::ShrinkDone);
}

#[test]
fn a_btrfs_shrink_resizes_while_mounted_and_unmounts_before_the_partition() {
    let shrinking = btrfs_shrinking();
    let before = shrinking.entries();
    let shrink = shrinking.shrink();
    shrinking.run().unwrap();
    let at = shrinking.rig.path("neighbour-mount").display().to_string();
    let order = shrinking.order_of(&[
        &format!(
            "/usr/bin/btrfs filesystem resize {BTRFS_DEVID}:{} {at}",
            shrink.new_fs_bytes
        ),
        &format!("/usr/bin/umount {at}"),
        &table_edit_key(&shrink),
        "/usr/bin/btrfs check --readonly /dev/vda2",
    ]);
    assert!(order.is_sorted(), "{order:?}");
    shrinking.assert_only_the_shrunk_partition_moved(&before);
    assert_eq!(shrinking.phase(), Phase::ShrinkDone);
}

#[test]
fn a_partition_already_shrunk_is_not_shrunk_again() {
    let shrinking = ntfs_shrinking();
    let shrink = shrinking.shrink();
    shrinking.run().unwrap();
    let after_first = shrinking.entries();
    let again = shrinking.run().unwrap_err();
    assert_eq!(again.code, ErrorCode::DiskChanged);
    assert_eq!(again.disk_effect, DiskEffect::Untouched);
    assert_eq!(
        shrinking.times_run(&ntfs_resize_key(shrink.new_fs_bytes)),
        1
    );
    assert_eq!(shrinking.times_run(&table_edit_key(&shrink)), 1);
    assert_eq!(shrinking.entries(), after_first);
}

#[test]
fn every_resize_of_the_neighbour_runs_to_its_end() {
    for shrinking in [ntfs_shrinking(), ext_shrinking(), btrfs_shrinking()] {
        shrinking.run().unwrap();
        let rewrites: Vec<String> = shrinking
            .ctx
            .runner
            .calls()
            .into_iter()
            .filter(|call| call.interruption == Interruption::Never)
            .map(|call| call.command_line)
            .collect();
        let resizes = rewrites
            .iter()
            .filter(|line| line.contains("resize") && !line.contains("--no-action"))
            .count();
        assert_eq!(resizes, 1, "{rewrites:?}");
    }
}

#[test]
fn an_ext4_check_that_repaired_the_filesystem_stops_the_shrink() {
    let mut shrinking = ext_shrinking();
    let shrink = shrinking.shrink();
    shrinking
        .ctx
        .runner
        .reply("/usr/bin/e2fsck -f -p /dev/vda2", 1, "");
    let error = shrinking.run().unwrap_err();
    assert_eq!(error.code, ErrorCode::VerifyFailed);
    assert_eq!(
        error.disk_effect,
        DiskEffect::ChangedSafely {
            changes: vec![DiskChange::FilesystemRepaired {
                partuuid: shrink.partuuid.clone()
            }],
        }
    );
    assert_eq!(
        shrinking.times_run(&format!(
            "/usr/bin/resize2fs {LINUX_DEVICE} {}K",
            shrink.new_fs_bytes / 1024
        )),
        0
    );
}

#[test]
fn a_neighbour_that_does_not_read_back_after_the_shrink_is_not_called_safe() {
    let mut shrinking = ext_shrinking();
    let shrink = shrinking.shrink();
    shrinking
        .ctx
        .runner
        .reply("/usr/bin/e2fsck -f -n /dev/vda2", 4, "");
    let error = shrinking.run().unwrap_err();
    let DiskEffect::ChangedSafely { changes } = error.disk_effect else {
        panic!("{:?}", error.disk_effect);
    };
    assert_eq!(
        changes,
        [
            shrunk_change(&shrink),
            DiskChange::NeighbourUnverified {
                partuuid: shrink.partuuid.clone()
            }
        ]
    );
}

fn shrunk_change(shrink: &PlannedShrink) -> DiskChange {
    DiskChange::PartitionShrunk {
        partuuid: shrink.partuuid.clone(),
        from_bytes: shrink.old_size_bytes,
        to_bytes: shrink.new_size_bytes,
    }
}

#[test]
fn a_table_edit_the_kernel_was_not_told_of_still_names_the_shrunk_partition() {
    let mut shrinking = ntfs_shrinking();
    let shrink = shrinking.shrink();
    shrinking
        .ctx
        .runner
        .complain(PARTX, 1, "partx: failed to update\n");
    let error = shrinking.run().unwrap_err();
    assert_eq!(error.code, ErrorCode::ToolFailed);
    assert_eq!(
        error.disk_effect,
        DiskEffect::ChangedSafely {
            changes: vec![shrunk_change(&shrink)],
        }
    );
}

#[test]
fn a_table_edit_that_never_landed_says_only_the_filesystem_shrank() {
    let mut shrinking = ntfs_shrinking();
    let shrink = shrinking.shrink();
    let key = table_edit_key(&shrink);
    shrinking.ctx.runner.when_run(&key, Box::new(|| {}));
    shrinking
        .ctx
        .runner
        .complain(&key, 1, "sfdisk: failed to write\n");
    let error = shrinking.run().unwrap_err();
    assert_eq!(error.code, ErrorCode::ToolFailed);
    let DiskEffect::ChangedSafely { changes } = error.disk_effect else {
        panic!("{:?}", error.disk_effect);
    };
    let [
        DiskChange::FilesystemShrunk {
            partuuid,
            from_bytes,
            to_bytes,
        },
    ] = changes.as_slice()
    else {
        panic!("{changes:?}");
    };
    assert_eq!(*partuuid, shrink.partuuid);
    assert_eq!(*to_bytes, shrink.new_fs_bytes);
    assert!(from_bytes > to_bytes);
}

#[test]
fn a_btrfs_mount_that_changed_its_read_only_features_fails_the_shrink() {
    let mut shrinking = btrfs_shrinking();
    let new_fs = shrinking.shrink().new_fs_bytes;
    let at = shrinking.rig.path("neighbour-mount").display().to_string();
    let changed = btrfs_super_text("AAAA-1", 1, 0, 10 * GIB, new_fs)
        .replace("compat_ro_flags\t\t0x0", "compat_ro_flags\t\t0x3");
    shrinking.ctx.runner.reply_after(
        &format!("/usr/bin/btrfs filesystem resize {BTRFS_DEVID}:{new_fs} {at}"),
        "/usr/bin/btrfs inspect-internal dump-super /dev/vda2",
        0,
        &changed,
    );
    let error = shrinking.run().unwrap_err();
    assert_eq!(error.code, ErrorCode::VerifyFailed);
}

#[test]
fn a_disk_that_changed_after_the_review_is_not_shrunk() {
    let shrinking = ntfs_shrinking();
    let before = shrinking.entries();
    let shrink = shrinking.shrink();
    shrinking.rig.fake_disks.touch(DISK);
    let error = shrinking.run().unwrap_err();
    assert_eq!(error.code, ErrorCode::DiskChanged);
    assert!(matches!(error.disk_effect, DiskEffect::Untouched));
    let writes = [
        format!(
            "/usr/bin/ntfsresize --no-action --size {} {WINDOWS_DEVICE}",
            shrink.new_fs_bytes
        ),
        ntfs_resize_key(shrink.new_fs_bytes),
        table_edit_key(&shrink),
    ];
    for write in writes {
        assert_eq!(shrinking.times_run(&write), 0, "{write}");
    }
    assert_eq!(shrinking.entries(), before);
}

#[test]
fn a_partition_that_moved_since_the_review_is_not_shrunk() {
    let shrinking = ntfs_shrinking();
    let shrink = shrinking.shrink();
    shrinking.rig.fake_disks.change(DISK, |gpt| {
        for entry in gpt.entries.iter_mut().filter(|e| e.number == 3) {
            entry.last_lba -= 2048;
        }
    });
    let error = shrinking.run().unwrap_err();
    assert_eq!(error.code, ErrorCode::DiskChanged);
    assert!(matches!(error.disk_effect, DiskEffect::Untouched));
    assert_eq!(
        shrinking.times_run(&ntfs_resize_key(shrink.new_fs_bytes)),
        0
    );
}
