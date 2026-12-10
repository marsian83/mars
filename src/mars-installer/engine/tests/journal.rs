#![expect(clippy::unwrap_used, reason = "tests stop at the first surprise")]

use std::fs;
use std::path::Path;

use mars_efi::DirStore;
use mars_efi::Variable;
use mars_efi::VariableName;
use mars_efi::VariableStore;
use mars_install_proto::DiskId;
use mars_install_proto::PlanBody;
use mars_install_proto::PlannedShrink;
use mars_install_proto::ShrinkFs;
use mars_install_proto::TypedWord;
use mars_installd::journal::DiskJournal;
use mars_installd::journal::InstallId;
use mars_installd::journal::InstallMode;
use mars_installd::journal::JOURNAL_DIR;
use mars_installd::journal::JOURNAL_FORMAT;
use mars_installd::journal::JournalRecord;
use mars_installd::journal::NVRAM_VARIABLE;
use mars_installd::journal::NvramRecord;
use mars_installd::journal::Phase;
use mars_installd::journal::RecordedEsp;
use mars_installd::journal::RecordedPartition;
use mars_installd::journal::RootName;
use mars_installd::journal::StepName;
use mars_installd::journal::Unreadable;
use mars_installd::journal::newest_valid;
use tempfile::TempDir;

fn record() -> JournalRecord {
    JournalRecord {
        format: JOURNAL_FORMAT,
        install_id: InstallId::random(),
        iso_build: "2026.12.10".to_owned(),
        plan: PlanBody {
            disk: DiskId("serial-TEST1".to_owned()),
            path: "/dev/vda".to_owned(),
            model: "Test Disk".to_owned(),
            size_bytes: 64 << 30,
            typed_word: Some(TypedWord::Erase),
            encrypt: true,
            partitions: Vec::new(),
            esp_volume_id: "1a2b3c4d".to_owned(),
            luks_uuid: Some("0f7c4a1e-5b6d-4c3e-9a2b-1c0d9e8f7a6b".to_owned()),
            signature: None,
            lost: Vec::new(),
            beside: None,
        },
        plan_digest: "00".repeat(32),
        firmware: None,
        phase: Phase::Formatting,
        finished: vec![StepName::Preflight, StepName::Partition],
        windows_esp: None,
    }
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

fn slot(esp: &Path, name: &str) -> Vec<u8> {
    fs::read(esp.join(JOURNAL_DIR).join(name)).unwrap()
}

#[test]
fn each_write_goes_to_the_older_slot_and_the_newest_is_read_back() {
    let esp = TempDir::new().unwrap();
    runtime().block_on(async {
        let mut journal = DiskJournal::create(esp.path(), record()).await.unwrap();
        journal
            .finish(StepName::FormatAndOpen, Phase::Formatted)
            .await
            .unwrap();
        journal.set_phase(Phase::Writing).await.unwrap();
        let opened = DiskJournal::open(esp.path()).await.unwrap().unwrap();
        assert_eq!(opened.record().phase, Phase::Writing);
        assert_eq!(opened.record(), journal.record());
    });
    let a = slot(esp.path(), "journal-a.json");
    let b = slot(esp.path(), "journal-b.json");
    let (sequence, newest) = newest_valid([Some(a.as_slice()), Some(b.as_slice())]).unwrap();
    assert_eq!(sequence, 3);
    assert_eq!(newest.phase, Phase::Writing);
    let (older_sequence, older) = newest_valid([None, Some(b.as_slice())]).unwrap();
    assert_eq!(older_sequence, 2);
    assert_eq!(older.phase, Phase::Formatted);
}

#[test]
fn a_torn_write_falls_back_to_the_other_slot() {
    let esp = TempDir::new().unwrap();
    runtime().block_on(async {
        let mut journal = DiskJournal::create(esp.path(), record()).await.unwrap();
        journal
            .finish(StepName::FormatAndOpen, Phase::Formatted)
            .await
            .unwrap();
        journal.set_phase(Phase::Writing).await.unwrap();
    });
    let written = slot(esp.path(), "journal-a.json");
    for cut_at in [0, 1, written.len() / 2, written.len() - 1] {
        fs::write(
            esp.path().join(JOURNAL_DIR).join("journal-a.json"),
            &written[..cut_at],
        )
        .unwrap();
        let opened = runtime()
            .block_on(DiskJournal::open(esp.path()))
            .unwrap()
            .unwrap();
        assert_eq!(opened.record().phase, Phase::Formatted, "cut at {cut_at}");
    }
    let mut flipped = written;
    flipped[10] ^= 0x20;
    assert_eq!(
        newest_valid([
            Some(flipped.as_slice()),
            Some(slot(esp.path(), "journal-b.json").as_slice())
        ])
        .unwrap()
        .1
        .phase,
        Phase::Formatted
    );
    assert!(newest_valid([Some(flipped.as_slice()), None]).is_none());
}

#[test]
fn a_journal_after_reopening_keeps_writing_to_the_older_slot() {
    let esp = TempDir::new().unwrap();
    runtime().block_on(async {
        let mut journal = DiskJournal::create(esp.path(), record()).await.unwrap();
        journal.set_phase(Phase::Formatted).await.unwrap();
        let mut reopened = DiskJournal::open(esp.path()).await.unwrap().unwrap();
        reopened.set_phase(Phase::Applying).await.unwrap();
    });
    let a = slot(esp.path(), "journal-a.json");
    let b = slot(esp.path(), "journal-b.json");
    assert_eq!(
        newest_valid([Some(a.as_slice()), None]).unwrap().1.phase,
        Phase::Applying
    );
    assert_eq!(
        newest_valid([None, Some(b.as_slice())]).unwrap().1.phase,
        Phase::Formatted
    );
}

#[test]
fn removing_the_journal_leaves_nothing_on_the_esp() {
    let esp = TempDir::new().unwrap();
    runtime().block_on(async {
        let journal = DiskJournal::create(esp.path(), record()).await.unwrap();
        journal.remove().await.unwrap();
        assert!(DiskJournal::open(esp.path()).await.unwrap().is_none());
    });
    assert!(!esp.path().join(JOURNAL_DIR).exists());
}

#[test]
fn the_nvram_record_is_written_read_back_and_deleted() {
    let dir = TempDir::new().unwrap();
    let store = DirStore::new(dir.path().to_owned());
    let nvram = NvramRecord {
        install_id: InstallId::random(),
        disk_guid: "5d0f4b2a-3c1e-4f6a-8b9c-0d1e2f3a4b5c".to_owned(),
        mode: InstallMode::Beside,
        phase: Phase::Preflight,
        shrink: None,
        partitions: Vec::new(),
        esp: None,
        entry: None,
    };
    runtime().block_on(nvram.write(&store)).unwrap();
    assert_eq!(NvramRecord::read(&store).unwrap(), Some(nvram.clone()));
    let next = NvramRecord {
        phase: Phase::ShrinkPlanned,
        ..nvram
    };
    runtime().block_on(next.write(&store)).unwrap();
    assert_eq!(NvramRecord::read(&store).unwrap(), Some(next.clone()));
    NvramRecord::forget(&store, &InstallId::random(), Unreadable::Delete).unwrap();
    assert_eq!(NvramRecord::read(&store).unwrap(), Some(next.clone()));
    NvramRecord::forget(&store, &next.install_id, Unreadable::Keep).unwrap();
    assert_eq!(NvramRecord::read(&store).unwrap(), None);
    store.fill_up();
    let refused = NvramRecord {
        install_id: InstallId::random(),
        disk_guid: String::new(),
        mode: InstallMode::Beside,
        phase: Phase::Preflight,
        shrink: None,
        partitions: Vec::new(),
        esp: None,
        entry: None,
    };
    assert!(runtime().block_on(refused.write(&store)).is_err());
}

#[test]
fn an_unreadable_record_is_forgotten_only_when_asked() {
    let dir = TempDir::new().unwrap();
    let store = DirStore::new(dir.path().to_owned());
    let name = VariableName::mars(NVRAM_VARIABLE);
    store
        .write(&name, &Variable::stored(b"not json".to_vec()))
        .unwrap();
    let anyone = InstallId::random();
    NvramRecord::forget(&store, &anyone, Unreadable::Keep).unwrap();
    assert!(store.read(&name).unwrap().is_some());
    NvramRecord::forget(&store, &anyone, Unreadable::Delete).unwrap();
    assert!(store.read(&name).unwrap().is_none());
}

#[test]
fn a_beside_record_with_its_shrink_partitions_esp_files_and_entry_fits_the_firmware() {
    let dir = TempDir::new().unwrap();
    let store = DirStore::new(dir.path().to_owned());
    let partuuid = "5d0f4b2a-3c1e-4f6a-8b9c-0d1e2f3a4b5c";
    let partition = |number| RecordedPartition {
        number,
        partuuid: partuuid.to_owned(),
        start_bytes: u64::MAX,
        size_bytes: u64::MAX,
    };
    let record = NvramRecord {
        install_id: InstallId::random(),
        disk_guid: partuuid.to_owned(),
        mode: InstallMode::Beside,
        phase: Phase::PartitionsPlanned,
        shrink: Some(PlannedShrink {
            partition: 128,
            partuuid: partuuid.to_owned(),
            path: "/dev/nvme10n10p128".to_owned(),
            fs: ShrinkFs::Ntfs,
            start_bytes: u64::MAX,
            old_size_bytes: u64::MAX,
            new_fs_bytes: u64::MAX,
            new_size_bytes: u64::MAX,
            checked_superblock: Some("0".repeat(64)),
        }),
        partitions: vec![partition(129), partition(130)],
        esp: Some(RecordedEsp {
            partuuid: partuuid.to_owned(),
            loader_sha256: "0".repeat(64),
            conf_sha256: "0".repeat(64),
        }),
        entry: Some(u16::MAX),
    };
    runtime().block_on(record.write(&store)).unwrap();
    assert_eq!(NvramRecord::read(&store).unwrap(), Some(record));
}

#[test]
fn the_root_partition_name_is_the_third_marker() {
    assert_eq!(RootName::of("mars-installing"), Some(RootName::Installing));
    assert_eq!(RootName::of("mars-root"), Some(RootName::Finished));
    assert_eq!(RootName::of("Microsoft basic data"), None);
    assert_eq!(
        RootName::Finished.relabel("/dev/vda", 2).to_string(),
        "/usr/bin/sfdisk --lock=yes --part-label /dev/vda 2 mars-root"
    );
}

#[test]
fn only_an_unreadable_record_is_forgotten_as_unreadable() {
    let dir = TempDir::new().unwrap();
    let store = DirStore::new(dir.path().to_owned());
    let readable = NvramRecord {
        install_id: InstallId::random(),
        disk_guid: String::new(),
        mode: InstallMode::Beside,
        phase: Phase::ShrinkDone,
        shrink: None,
        partitions: Vec::new(),
        esp: None,
        entry: None,
    };
    runtime().block_on(readable.write(&store)).unwrap();
    NvramRecord::forget_unreadable(&store).unwrap();
    assert_eq!(NvramRecord::read(&store).unwrap(), Some(readable));
    let name = VariableName::mars(NVRAM_VARIABLE);
    store
        .write(&name, &Variable::stored(b"{\"install_id\"".to_vec()))
        .unwrap();
    NvramRecord::forget_unreadable(&store).unwrap();
    assert!(store.read(&name).unwrap().is_none());
}
