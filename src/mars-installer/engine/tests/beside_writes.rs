#![expect(clippy::unwrap_used, reason = "tests stop at the first surprise")]

#[expect(
    dead_code,
    reason = "the scan, plan and write tests each use part of the shared rig"
)]
mod beside_support;

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

use beside_support::Ctx;
use beside_support::Rig;
use beside_support::SECTOR;
use beside_support::block_on;
use beside_support::disk_of;
use beside_support::free_region;
use beside_support::guid;
use beside_support::load_option;
use beside_support::partition_node;
use beside_support::partuuid;
use beside_support::plan_of;
use beside_support::scan_of;
use beside_support::windows_disk;
use mars_efi::BootNumber;
use mars_efi::FirmwareSnapshot;
use mars_efi::Variable;
use mars_efi::VariableName;
use mars_efi::VariableStore;
use mars_efi::encode_boot_numbers;
use mars_install_proto::DiskChange;
use mars_install_proto::DiskEffect;
use mars_install_proto::ErrorCode;
use mars_install_proto::InstallKind;
use mars_install_proto::Plan;
use mars_install_proto::PlanKind;
use mars_install_proto::PlannedPartition;
use mars_install_proto::Step;
use mars_installd::journal::DiskJournal;
use mars_installd::journal::EspWritten;
use mars_installd::journal::InstallId;
use mars_installd::journal::InstallMode;
use mars_installd::journal::JOURNAL_FORMAT;
use mars_installd::journal::JournalRecord;
use mars_installd::journal::NvramRecord;
use mars_installd::journal::Phase;
use mars_installd::journal::RecordedPartition;
use mars_installd::plan::ChosenDisk;
use mars_installd::steps::DiskLedger;
use mars_installd::steps::DiskWork;
use mars_installd::steps::FirmwareEntry;
use mars_installd::steps::Partitioned;
use mars_installd::steps::Removal;
use mars_installd::steps::StepError;
use mars_installd::steps::add_firmware_entry_on_shared_esp;
use mars_installd::steps::esp_windows::EspBooks;
use mars_installd::steps::esp_windows::EspFiles;
use mars_installd::steps::esp_windows::LOADER_CONF_FILE;
use mars_installd::steps::esp_windows::LOADER_FILE;
use mars_installd::steps::esp_windows::WindowsEsp;
use mars_installd::steps::esp_windows::picture_of;
use mars_installd::steps::esp_windows::put_loader_on_windows_esp;
use mars_installd::steps::esp_windows::recorded_of_written;
use mars_installd::steps::esp_windows::remove_ours_from_windows_esp;
use mars_installd::steps::firmware_entry::LOADER_PATH;
use mars_installd::steps::partition_beside;
use mars_installd::steps::undo_beside;
use mars_installd::table::Gpt;
use mars_installd::table::GptEntry;
use serde_json::Value;
use serde_json::json;

const DISK: &str = "/dev/vda";
const NO_AUTO_BIT: u64 = 1 << 63;
const WINDOWS_LOADER: &str = "EFI/Microsoft/Boot/bootmgfw.efi";
const SYSTEMD_BOOT: &[u8] = b"signed systemd-boot";
const LOADER_CONF: &str = "timeout 3\neditor no\n";

struct Beside {
    rig: Rig,
    ctx: Ctx,
    plan: Plan,
}

impl Beside {
    fn free_space() -> Self {
        let mut rig = Rig::new(vec![windows_disk(256 * 1024, 100 * 1024, true)]);
        rig.windows_ready();
        let mut ctx = rig.context();
        let vda = disk_of(&scan_of(&ctx, &rig.state), DISK);
        let request = rig.request(
            0,
            PlanKind::FreeSpace {
                region: free_region(&vda),
            },
        );
        let plan = plan_of(&ctx, &rig.state, &request).unwrap();
        ctx.runner.reply("/usr/bin/partx --update /dev/vda", 0, "");
        ctx.runner
            .reply("/usr/bin/udevadm settle --timeout=30", 0, "");
        Self { rig, ctx, plan }
    }

    fn chosen(&self) -> ChosenDisk {
        ChosenDisk {
            id: self.rig.specs[0].id(),
            sequence: self.rig.specs[0].sequence,
        }
    }

    fn gpt(&self) -> Gpt {
        self.rig.fake_disks.gpt(DISK)
    }

    fn partition(&self, ledger: &mut DiskLedger) -> Result<Partitioned, StepError> {
        block_on(partition_beside(
            &self.ctx,
            &self.plan,
            &self.chosen(),
            ledger,
        ))
        .map_err(|error| ledger.told(Step::Partition, error))
    }

    fn undo(&self, ledger: &mut DiskLedger) -> Result<DiskEffect, StepError> {
        block_on(undo_beside(&self.ctx, ledger, DISK, &self.chosen()))
    }

    fn times_run(&self, key: &str) -> usize {
        self.ctx
            .runner
            .command_lines()
            .iter()
            .filter(|line| *line == key)
            .count()
    }

    fn script_appends(&mut self, which: &[u32]) {
        let before = self.gpt();
        let dump = "/usr/bin/sfdisk --json /dev/vda";
        self.ctx.runner.reply(dump, 0, &sfdisk_json(&before));
        let mut after = before;
        for planned in self.plan.body.partitions.clone() {
            let key = append_key(planned.number);
            self.ctx.runner.reply(&key, 0, "");
            if !which.contains(&planned.number) {
                continue;
            }
            let added = entry_of(&planned);
            after.entries.push(added.clone());
            let disks = Arc::clone(&self.rig.fake_disks);
            let work = self.rig.work.path().to_path_buf();
            let partuuid = planned.partuuid.clone();
            self.ctx.runner.when_run(
                &key,
                Box::new(move || {
                    disks.change(DISK, |gpt| gpt.entries.push(added.clone()));
                    partition_node(&work, "vda", added.number, &partuuid);
                }),
            );
        }
        let last = append_key(self.plan.body.partitions[1].number);
        self.ctx
            .runner
            .reply_after(&last, dump, 0, &sfdisk_json(&after));
    }

    fn script_deletes(&mut self) {
        for planned in &self.plan.body.partitions {
            let number = planned.number;
            let key = format!("/usr/bin/sfdisk --lock=yes --no-reread --delete {DISK} {number}");
            self.ctx.runner.reply(&key, 0, "");
            let disks = Arc::clone(&self.rig.fake_disks);
            self.ctx.runner.when_run(
                &key,
                Box::new(move || {
                    disks.change(DISK, |gpt| {
                        gpt.entries.retain(|entry| entry.number != number);
                    });
                }),
            );
        }
    }
}

fn append_key(number: u32) -> String {
    format!("/usr/bin/sfdisk --lock=yes --no-reread -N {number} {DISK}")
}

fn entry_of(planned: &PlannedPartition) -> GptEntry {
    GptEntry {
        number: planned.number,
        type_guid: guid(&planned.type_guid),
        unique_guid: guid(&planned.partuuid),
        first_lba: planned.start_bytes / SECTOR,
        last_lba: (planned.start_bytes + planned.size_bytes) / SECTOR - 1,
        attributes: if planned.no_auto { NO_AUTO_BIT } else { 0 },
        name: planned.name.clone(),
    }
}

fn sfdisk_json(gpt: &Gpt) -> String {
    let partitions: Vec<Value> = gpt
        .entries
        .iter()
        .map(|entry| {
            json!({
                "node": format!("{DISK}{}", entry.number),
                "start": entry.first_lba,
                "size": entry.last_lba - entry.first_lba + 1,
                "type": entry.type_guid.to_string().to_ascii_uppercase(),
                "uuid": entry.unique_guid.to_string().to_ascii_uppercase(),
                "name": entry.name,
            })
        })
        .collect();
    json!({ "partitiontable": { "label": "gpt", "partitions": partitions } }).to_string()
}

#[test]
fn free_space_gets_exactly_the_two_planned_partitions_and_loses_them_on_undo() {
    let mut beside = Beside::free_space();
    let mut ledger = DiskLedger::new(InstallKind::Beside);
    let before = beside.gpt();
    beside.script_appends(&[5, 6]);
    beside.script_deletes();
    let made = beside.partition(&mut ledger).unwrap();
    assert_eq!(made.esp.kernel_name, "vda5");
    assert_eq!(made.root.kernel_name, "vda6");
    let after = beside.gpt();
    assert_eq!(after.entries[..before.entries.len()], before.entries[..]);
    let planned: Vec<GptEntry> = beside.plan.body.partitions.iter().map(entry_of).collect();
    assert_eq!(after.entries[before.entries.len()..], planned[..]);
    let undone = beside.undo(&mut ledger).unwrap();
    assert!(matches!(undone, DiskEffect::RolledBack));
    assert_eq!(beside.gpt(), before);
}

#[test]
fn an_append_that_reads_back_wrong_is_taken_back_out() {
    let mut beside = Beside::free_space();
    let mut ledger = DiskLedger::new(InstallKind::Beside);
    let before = beside.gpt();
    beside.script_appends(&[5]);
    beside.script_deletes();
    let error = beside.partition(&mut ledger).unwrap_err();
    assert_eq!(error.code, ErrorCode::VerifyFailed);
    assert!(matches!(error.disk_effect, DiskEffect::RolledBack));
    assert_eq!(beside.gpt(), before);
    let delete_root = format!("/usr/bin/sfdisk --lock=yes --no-reread --delete {DISK} 6");
    assert_eq!(beside.times_run(&delete_root), 0);
}

#[test]
fn free_space_that_filled_since_the_review_is_not_written() {
    let mut beside = Beside::free_space();
    let mut ledger = DiskLedger::new(InstallKind::Beside);
    beside.script_appends(&[5, 6]);
    let squatter = entry_of(&beside.plan.body.partitions[0]);
    beside.rig.fake_disks.change(DISK, |gpt| {
        gpt.entries.push(GptEntry {
            number: 7,
            unique_guid: guid("b0000000-0000-4000-8000-000000000007"),
            ..squatter
        });
    });
    let error = beside.partition(&mut ledger).unwrap_err();
    assert_eq!(error.code, ErrorCode::DiskChanged);
    assert!(matches!(error.disk_effect, DiskEffect::Untouched));
    assert_eq!(beside.times_run(&append_key(5)), 0);
}

struct SharedEsp {
    beside: Beside,
    esp: WindowsEsp,
    dir: PathBuf,
    journal: DiskJournal,
    record: NvramRecord,
    ledger: DiskLedger,
}

impl SharedEsp {
    fn new() -> Self {
        let mut beside = Beside::free_space();
        beside.rig.partition_node(0, 1);
        let esp = WindowsEsp::of_plan(&beside.plan.body).unwrap();
        assert_eq!(esp.partuuid, partuuid(0, 1));
        let dir = beside.rig.path("windows-esp");
        put_file(&dir, WINDOWS_LOADER, b"windows loader");
        put_file(&dir, "EFI/BOOT/BOOTX64.EFI", b"fallback loader");
        let work = dir.display().to_string();
        let device = "/dev/vda1";
        for options in ["ro", "rw"] {
            beside.ctx.runner.reply(
                &format!("/usr/bin/mount -t vfat -o {options},nodev,nosuid,noexec {device} {work}"),
                0,
                "",
            );
        }
        beside
            .ctx
            .runner
            .reply(&format!("/usr/bin/umount {work}"), 0, "");
        beside
            .ctx
            .runner
            .reply(&format!("/usr/bin/sync -f {work}"), 0, "");
        let journal = journal_for(&beside, Phase::Writing);
        let record = NvramRecord {
            install_id: journal.record().install_id.clone(),
            disk_guid: "d0000000-0000-4000-8000-000000000000".to_owned(),
            mode: InstallMode::Beside,
            phase: Phase::Boot,
            shrink: None,
            partitions: Vec::new(),
            esp: None,
            entry: None,
        };
        Self {
            beside,
            esp,
            dir,
            journal,
            record,
            ledger: DiskLedger::new(InstallKind::Beside),
        }
    }

    fn rw_mounts(&self) -> usize {
        self.beside.times_run(&format!(
            "/usr/bin/mount -t vfat -o rw,nodev,nosuid,noexec /dev/vda1 {}",
            self.dir.display()
        ))
    }

    fn put(&mut self) -> Result<EspWritten, StepError> {
        block_on(put_loader_on_windows_esp(
            &self.beside.ctx,
            &self.esp,
            &files(),
            EspBooks {
                journal: &mut self.journal,
                record: Some(&mut self.record),
                ledger: &mut self.ledger,
            },
        ))
    }

    fn remove(&self, written: &EspWritten) -> Result<Removal, StepError> {
        block_on(remove_ours_from_windows_esp(
            &self.beside.ctx,
            &self.esp,
            written,
        ))
    }
}

fn journal_for(beside: &Beside, phase: Phase) -> DiskJournal {
    let boot = beside.rig.path("mars-boot");
    fs::create_dir_all(&boot).unwrap();
    let record = JournalRecord {
        format: JOURNAL_FORMAT,
        install_id: InstallId::random(),
        iso_build: "2026.12.10".to_owned(),
        plan: beside.plan.body.clone(),
        plan_digest: beside.plan.digest.clone(),
        firmware: None,
        phase,
        finished: Vec::new(),
        windows_esp: None,
    };
    block_on(DiskJournal::create(&boot, record)).unwrap()
}

fn put_file(root: &std::path::Path, relative: &str, content: &[u8]) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn files() -> EspFiles<'static> {
    EspFiles {
        loader: SYSTEMD_BOOT,
        loader_conf: LOADER_CONF,
    }
}

#[test]
fn our_loader_goes_onto_windows_esp_beside_its_files_and_comes_back_off() {
    let mut shared = SharedEsp::new();
    let before = picture_of(&shared.dir).unwrap();
    let written = shared.put().unwrap();
    assert_eq!(written.before, before);
    assert_eq!(shared.journal.record().windows_esp.as_ref(), Some(&written));
    assert_eq!(shared.record.esp, recorded_of_written(&written));
    assert_eq!(
        NvramRecord::read(&*shared.beside.rig.efivars).unwrap(),
        Some(shared.record.clone())
    );
    assert_eq!(shared.ledger.windows_esp(), Some(&written));
    let dir = &shared.dir;
    assert_eq!(fs::read(dir.join(LOADER_FILE)).unwrap(), SYSTEMD_BOOT);
    assert_eq!(
        fs::read_to_string(dir.join(LOADER_CONF_FILE)).unwrap(),
        LOADER_CONF
    );
    assert_eq!(
        fs::read(dir.join(WINDOWS_LOADER)).unwrap(),
        b"windows loader"
    );
    shared.remove(&written).unwrap();
    assert_eq!(picture_of(&shared.dir).unwrap(), before);
    assert!(!shared.dir.join("EFI/systemd").exists());
    assert!(!shared.dir.join("loader").exists());
    assert!(shared.dir.join("EFI/Microsoft/Boot").is_dir());
}

#[test]
fn a_second_try_takes_off_what_the_first_left_before_writing_again() {
    let mut shared = SharedEsp::new();
    let before = picture_of(&shared.dir).unwrap();
    let first = shared.put().unwrap();
    let second = shared.put().unwrap();
    assert_eq!(first, second);
    assert_eq!(second.before, before);
    assert_eq!(shared.rw_mounts(), 3);
    assert_eq!(
        fs::read(shared.dir.join(LOADER_FILE)).unwrap(),
        SYSTEMD_BOOT
    );
}

#[test]
fn an_esp_that_already_holds_another_linux_loader_is_left_alone() {
    let mut shared = SharedEsp::new();
    put_file(&shared.dir, LOADER_FILE, b"another linux's systemd-boot");
    let before = picture_of(&shared.dir).unwrap();
    let error = shared.put().unwrap_err();
    assert_eq!(error.code, ErrorCode::DiskChanged);
    assert_eq!(shared.rw_mounts(), 0);
    assert_eq!(picture_of(&shared.dir).unwrap(), before);
    assert_eq!(shared.journal.record().windows_esp, None);
    assert!(shared.ledger.done().is_empty());
    assert_eq!(shared.record.esp, None);
}

#[test]
fn an_esp_that_windows_boot_manager_does_not_name_is_left_alone() {
    let mut shared = SharedEsp::new();
    shared
        .beside
        .rig
        .boot_entry(0, &partuuid(0, 1), "Linux Boot Manager", LOADER_PATH);
    let before = picture_of(&shared.dir).unwrap();
    let error = shared.put().unwrap_err();
    assert_eq!(error.code, ErrorCode::DiskChanged);
    assert_eq!(shared.rw_mounts(), 0);
    assert_eq!(picture_of(&shared.dir).unwrap(), before);
}

#[test]
fn an_esp_without_the_windows_loader_is_left_alone() {
    let mut shared = SharedEsp::new();
    fs::remove_file(shared.dir.join(WINDOWS_LOADER)).unwrap();
    let error = shared.put().unwrap_err();
    assert_eq!(error.code, ErrorCode::DiskChanged);
    assert_eq!(shared.rw_mounts(), 0);
}

#[test]
fn a_loader_someone_replaced_since_is_not_removed() {
    let mut shared = SharedEsp::new();
    let written = shared.put().unwrap();
    fs::write(shared.dir.join(LOADER_FILE), b"replaced since").unwrap();
    let error = shared.remove(&written).unwrap_err();
    assert_eq!(error.code, ErrorCode::DiskChanged);
    assert_eq!(
        fs::read(shared.dir.join(LOADER_FILE)).unwrap(),
        b"replaced since"
    );
}

#[test]
fn the_firmware_entry_on_a_shared_esp_never_takes_over_another_linux_entry() {
    let mut beside = Beside::free_space();
    beside.rig.partition_node(0, 1);
    let esp = partuuid(0, 1);
    beside
        .rig
        .boot_entry(1, &esp, "Linux Boot Manager", LOADER_PATH);
    beside.rig.boot_order(&[1, 0]);
    let other_linux = beside
        .rig
        .efivars
        .read(&BootNumber(1).variable_name())
        .unwrap();
    script_efibootmgr(&mut beside, &esp);
    let mut journal = journal_for(&beside, Phase::Checked);
    let entry = block_on(add_firmware_entry_on_shared_esp(
        &beside.ctx,
        &mut journal,
        &esp,
    ))
    .unwrap();
    assert!(matches!(entry, FirmwareEntry::Added(BootNumber(2))));
    let after = FirmwareSnapshot::take(&*beside.rig.efivars).unwrap();
    assert_eq!(after.order().unwrap()[0], BootNumber(2));
    assert_eq!(
        beside
            .rig
            .efivars
            .read(&BootNumber(1).variable_name())
            .unwrap(),
        other_linux
    );
}

fn script_efibootmgr(beside: &mut Beside, esp: &str) {
    let create = format!(
        "/usr/bin/efibootmgr --create-only --disk {DISK} --part 1 --loader {LOADER_PATH} --label Mars"
    );
    let writes: [(String, VariableName, Vec<u8>); 3] = [
        (
            create,
            BootNumber(2).variable_name(),
            load_option(esp, "Mars", LOADER_PATH),
        ),
        (
            "/usr/bin/efibootmgr --bootorder 0002,0001,0000".to_owned(),
            VariableName::global("BootOrder"),
            encode_boot_numbers(&[BootNumber(2), BootNumber(1), BootNumber(0)]),
        ),
        (
            "/usr/bin/efibootmgr --bootnext 0002".to_owned(),
            VariableName::global("BootNext"),
            encode_boot_numbers(&[BootNumber(2)]),
        ),
    ];
    for (key, name, data) in writes {
        beside.ctx.runner.reply(&key, 0, "");
        let efivars = Arc::clone(&beside.rig.efivars);
        beside.ctx.runner.when_run(
            &key,
            Box::new(move || {
                efivars.put(&name, &Variable::stored(data.clone())).unwrap();
            }),
        );
    }
}

#[test]
fn a_mounted_neighbour_does_not_stop_the_partitioning() {
    let mut beside = Beside::free_space();
    let mut ledger = DiskLedger::new(InstallKind::Beside);
    beside.rig.mounted(0, 1, "/mnt/esp");
    beside.script_appends(&[5, 6]);
    beside.script_deletes();
    let made = beside.partition(&mut ledger);
    assert!(made.is_ok());
}

#[test]
fn the_esp_is_mounted_by_the_kernel_name_the_check_found() {
    let mut shared = SharedEsp::new();
    shared.put().unwrap();
    let lines = shared.beside.ctx.runner.command_lines();
    let mounts: Vec<&String> = lines
        .iter()
        .filter(|line| line.starts_with("/usr/bin/mount "))
        .collect();
    assert!(!mounts.is_empty());
    assert!(mounts.iter().all(|line| line.contains(" /dev/vda1 ")));
}

#[test]
fn an_esp_whose_device_changed_after_the_check_is_not_mounted_again() {
    let mut shared = SharedEsp::new();
    let work = shared.dir.display().to_string();
    let number_file = shared
        .beside
        .rig
        .path("sys/devices/virtual/test/vda/vda1/dev");
    let unmounts = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&unmounts);
    shared.beside.ctx.runner.when_run(
        &format!("/usr/bin/umount {work}"),
        Box::new(move || {
            if counted.fetch_add(1, Ordering::SeqCst) == 1 {
                fs::write(&number_file, "254:99\n").unwrap();
            }
        }),
    );
    let error = shared.put().unwrap_err();
    assert_eq!(error.code, ErrorCode::DiskChanged);
    let told = error.detail.unwrap().stderr_tail.join(" ");
    assert!(told.contains("device changed"), "{told}");
}

#[test]
fn a_leftover_mount_of_the_esp_is_unmounted_before_the_next_try() {
    let mut shared = SharedEsp::new();
    let work = shared.dir.display().to_string();
    shared.beside.rig.mounted(0, 1, &work);
    shared.put().unwrap();
    let lines = shared.beside.ctx.runner.command_lines();
    let unmount = lines
        .iter()
        .position(|line| *line == format!("/usr/bin/umount {work}"))
        .unwrap();
    let mount = lines
        .iter()
        .position(|line| line.starts_with("/usr/bin/mount "))
        .unwrap();
    assert!(unmount < mount);
}

#[test]
fn a_failed_unmount_is_told_beside_the_error_it_followed() {
    let mut shared = SharedEsp::new();
    let work = shared.dir.display().to_string();
    let dir = shared.dir.clone();
    let unmounts = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&unmounts);
    let umount = format!("/usr/bin/umount {work}");
    shared.beside.ctx.runner.reply_then(&umount, 32, "");
    shared.beside.ctx.runner.when_run(
        &umount,
        Box::new(move || {
            if counted.fetch_add(1, Ordering::SeqCst) == 0 {
                put_file(&dir, "EFI/Other/other.efi", b"another loader");
            }
        }),
    );
    let error = shared.put().unwrap_err();
    assert_eq!(error.code, ErrorCode::DiskChanged);
    let tail = error.detail.unwrap().stderr_tail;
    assert!(
        tail.iter()
            .any(|line| line.contains("cleaning up failed too") && line.contains(&umount)),
        "{tail:?}"
    );
}

#[test]
fn partitions_cut_off_before_the_journal_are_removed_by_the_nvram_record_alone() {
    let mut beside = Beside::free_space();
    let mut ledger = DiskLedger::new(InstallKind::Beside);
    let before = beside.gpt();
    beside.script_appends(&[5, 6]);
    beside.script_deletes();
    beside.partition(&mut ledger).unwrap();
    let record = NvramRecord {
        install_id: InstallId::random(),
        disk_guid: "d0000000-0000-4000-8000-000000000000".to_owned(),
        mode: InstallMode::Beside,
        phase: Phase::PartitionsPlanned,
        shrink: None,
        partitions: RecordedPartition::of_plan(&beside.plan.body),
        esp: None,
        entry: None,
    };
    let mut found = DiskLedger::of_record(&record);
    let undone = beside.undo(&mut found).unwrap();
    assert_eq!(undone, DiskEffect::RolledBack);
    assert_eq!(beside.gpt(), before);
}

#[test]
fn a_removal_the_kernel_was_not_told_of_still_says_the_disk_is_as_before() {
    let mut beside = Beside::free_space();
    let mut ledger = DiskLedger::new(InstallKind::Beside);
    beside.script_appends(&[5, 6]);
    beside.script_deletes();
    beside.partition(&mut ledger).unwrap();
    beside
        .ctx
        .runner
        .complain("/usr/bin/partx --update /dev/vda", 1, "partx: busy\n");
    let error = beside.undo(&mut ledger).unwrap_err();
    assert_eq!(error.disk_effect, DiskEffect::RolledBack);
}

#[test]
fn a_partition_left_behind_by_a_failed_undo_is_named() {
    let mut beside = Beside::free_space();
    let mut ledger = DiskLedger::new(InstallKind::Beside);
    beside.script_appends(&[5]);
    let delete_boot = format!("/usr/bin/sfdisk --lock=yes --no-reread --delete {DISK} 5");
    beside
        .ctx
        .runner
        .complain(&delete_boot, 1, "sfdisk: busy\n");
    let error = beside.partition(&mut ledger).unwrap_err();
    assert_eq!(error.code, ErrorCode::VerifyFailed);
    assert_eq!(
        error.disk_effect,
        DiskEffect::ChangedSafely {
            changes: vec![DiskChange::PartitionCreated {
                partuuid: beside.plan.body.partitions[0].partuuid.clone()
            }],
        }
    );
}

#[test]
fn removing_by_the_nvram_record_alone_takes_our_files_and_entry_off_windows_esp() {
    let mut shared = SharedEsp::new();
    let before = picture_of(&shared.dir).unwrap();
    shared.put().unwrap();
    let recorded = NvramRecord::read(&*shared.beside.rig.efivars)
        .unwrap()
        .unwrap();
    assert!(recorded.esp.is_some());
    let esp = partuuid(0, 1);
    shared.beside.rig.boot_entry(2, &esp, "Mars", LOADER_PATH);
    let ours = BootNumber(2).variable_name();
    let delete = "/usr/bin/efibootmgr --bootnum 0002 --delete-bootnum";
    shared.beside.ctx.runner.reply(delete, 0, "");
    let efivars = Arc::clone(&shared.beside.rig.efivars);
    let deleted = ours.clone();
    shared.beside.ctx.runner.when_run(
        delete,
        Box::new(move || {
            efivars.delete(&deleted).unwrap();
        }),
    );
    let record = NvramRecord {
        phase: Phase::EntryWritten,
        ..recorded
    };
    let mut ledger = DiskLedger::of_record(&record);
    assert!(ledger.windows_esp().is_some());
    assert_eq!(ledger.firmware_entry(), Some((None, esp.as_str())));
    let undone = shared.beside.undo(&mut ledger).unwrap();
    assert_eq!(undone, DiskEffect::RolledBack);
    assert_eq!(picture_of(&shared.dir).unwrap(), before);
    assert_eq!(shared.beside.rig.efivars.read(&ours).unwrap(), None);
}

#[test]
fn undoing_files_that_never_reached_the_esp_is_not_a_rollback() {
    let mut shared = SharedEsp::new();
    let written = shared.put().unwrap();
    assert_eq!(shared.remove(&written).unwrap(), Removal::Removed);
    assert_eq!(shared.remove(&written).unwrap(), Removal::NothingThere);
    let mut ledger = DiskLedger::new(InstallKind::Beside);
    ledger.record(DiskWork::EspFiles(written));
    let undone = shared.beside.undo(&mut ledger).unwrap();
    assert_eq!(undone, DiskEffect::Untouched);
}
