use mars_efi::BootNumber;
use mars_install_proto::DiskChange;
use mars_install_proto::DiskEffect;
use mars_install_proto::InstallKind;
use mars_install_proto::PlannedShrink;
use mars_install_proto::Step;

use super::StepError;
use super::esp_windows::written_of_recorded;
use super::shrink_guard::shrunk_change;
use super::target::layout::firmware_esp_partuuid;
use crate::journal::EspWritten;
use crate::journal::JournalRecord;
use crate::journal::NvramRecord;
use crate::journal::Phase;
use crate::journal::RecordedPartition;

pub(crate) const NOTHING_IN_FLIGHT: DiskEffect = DiskEffect::Untouched;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiskWork {
    Erased,
    FilesystemShrunk {
        partuuid: String,
        from_bytes: u64,
        to_bytes: u64,
    },
    Shrunk(PlannedShrink),
    PartitionCreated(RecordedPartition),
    EspFiles(EspWritten),
    FirmwareEntry {
        number: Option<BootNumber>,
        esp_partuuid: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Removal {
    Removed,
    NothingThere,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiskLedger {
    kind: InstallKind,
    done: Vec<DiskWork>,
    undone: bool,
}

impl DiskWork {
    fn changes(&self) -> Vec<DiskChange> {
        match self {
            Self::Erased | Self::FirmwareEntry { number: None, .. } => Vec::new(),
            Self::FilesystemShrunk {
                partuuid,
                from_bytes,
                to_bytes,
            } => vec![DiskChange::FilesystemShrunk {
                partuuid: partuuid.clone(),
                from_bytes: *from_bytes,
                to_bytes: *to_bytes,
            }],
            Self::Shrunk(shrink) => vec![shrunk_change(shrink)],
            Self::PartitionCreated(partition) => vec![DiskChange::PartitionCreated {
                partuuid: partition.partuuid.clone(),
            }],
            Self::EspFiles(written) => written
                .files
                .iter()
                .map(|file| DiskChange::FileAddedToEsp {
                    path: file.path.clone(),
                })
                .collect(),
            Self::FirmwareEntry {
                number: Some(number),
                ..
            } => {
                vec![DiskChange::FirmwareEntryAdded { number: number.0 }]
            }
        }
    }

    fn supersedes(&self, earlier: &Self) -> bool {
        match (self, earlier) {
            (Self::Shrunk(shrink), Self::FilesystemShrunk { partuuid, .. }) => {
                shrink.partuuid == *partuuid
            }
            _ => false,
        }
    }
}

impl DiskLedger {
    #[must_use]
    pub fn new(kind: InstallKind) -> Self {
        Self {
            kind,
            done: Vec::new(),
            undone: false,
        }
    }

    #[must_use]
    pub fn of_journal(journal: &JournalRecord) -> Self {
        let mut ledger = Self::new(InstallKind::Beside);
        let shrunk = journal
            .plan
            .beside
            .as_ref()
            .and_then(|beside| beside.shrink.clone());
        ledger.done.extend(shrunk.map(DiskWork::Shrunk));
        ledger.done.extend(
            RecordedPartition::of_plan(&journal.plan)
                .into_iter()
                .map(DiskWork::PartitionCreated),
        );
        ledger
            .done
            .extend(journal.windows_esp.clone().map(DiskWork::EspFiles));
        let entry_may_exist = matches!(journal.phase, Phase::EntryWriting | Phase::EntryWritten);
        if let Some(esp_partuuid) = firmware_esp_partuuid(&journal.plan).filter(|_| entry_may_exist)
        {
            ledger.done.push(DiskWork::FirmwareEntry {
                number: None,
                esp_partuuid,
            });
        }
        ledger
    }

    #[must_use]
    pub fn of_record(record: &NvramRecord) -> Self {
        let mut ledger = Self::new(InstallKind::Beside);
        if record.phase >= Phase::ShrinkDone {
            ledger
                .done
                .extend(record.shrink.clone().map(DiskWork::Shrunk));
        }
        if record.phase >= Phase::PartitionsPlanned {
            ledger.done.extend(
                record
                    .partitions
                    .iter()
                    .cloned()
                    .map(DiskWork::PartitionCreated),
            );
        }
        ledger.done.extend(
            record
                .esp
                .as_ref()
                .map(|esp| DiskWork::EspFiles(written_of_recorded(esp))),
        );
        let number = record.entry.map(BootNumber);
        let esp_partuuid = record
            .esp
            .as_ref()
            .map(|esp| esp.partuuid.clone())
            .or_else(|| record.partitions.first().map(|esp| esp.partuuid.clone()));
        let entry_may_exist = number.is_some() || record.phase >= Phase::EntryWriting;
        if let Some(esp_partuuid) = esp_partuuid.filter(|_| entry_may_exist) {
            ledger.done.push(DiskWork::FirmwareEntry {
                number,
                esp_partuuid,
            });
        }
        ledger
    }

    pub fn record(&mut self, work: DiskWork) {
        self.done.retain(|earlier| !work.supersedes(earlier));
        if !self.done.contains(&work) {
            self.done.push(work);
        }
    }

    pub fn settle(&mut self, work: &DiskWork, removal: Removal) {
        match removal {
            Removal::Removed => self.undone(work),
            Removal::NothingThere => self.never_made(work),
        }
    }

    pub(crate) fn undone(&mut self, work: &DiskWork) {
        let before = self.done.len();
        self.done.retain(|done| done != work);
        self.undone |= self.done.len() != before;
    }

    pub(crate) fn never_made(&mut self, work: &DiskWork) {
        self.done.retain(|done| done != work);
    }

    #[must_use]
    pub fn done(&self) -> &[DiskWork] {
        &self.done
    }

    #[must_use]
    pub fn shrunk(&self) -> Option<&PlannedShrink> {
        self.done.iter().find_map(|work| match work {
            DiskWork::Shrunk(shrink) => Some(shrink),
            _ => None,
        })
    }

    #[must_use]
    pub fn created(&self) -> Vec<RecordedPartition> {
        self.done
            .iter()
            .filter_map(|work| match work {
                DiskWork::PartitionCreated(partition) => Some(partition.clone()),
                _ => None,
            })
            .collect()
    }

    #[must_use]
    pub fn windows_esp(&self) -> Option<&EspWritten> {
        self.done.iter().find_map(|work| match work {
            DiskWork::EspFiles(written) => Some(written),
            _ => None,
        })
    }

    #[must_use]
    pub fn firmware_entry(&self) -> Option<(Option<BootNumber>, &str)> {
        self.done.iter().find_map(|work| match work {
            DiskWork::FirmwareEntry {
                number,
                esp_partuuid,
            } => Some((*number, esp_partuuid.as_str())),
            _ => None,
        })
    }

    #[must_use]
    pub fn effect(&self) -> DiskEffect {
        if self.kind == InstallKind::WholeDisk && self.done.contains(&DiskWork::Erased) {
            return DiskEffect::left_unfinished(InstallKind::WholeDisk);
        }
        let changes = self.changes();
        match (changes.is_empty(), self.undone) {
            (false, _) => DiskEffect::ChangedSafely { changes },
            (true, true) => DiskEffect::RolledBack,
            (true, false) => DiskEffect::Untouched,
        }
    }

    #[must_use]
    pub fn told(&self, step: Step, error: StepError) -> StepError {
        let disk_effect = self.told_effect(step, &error.disk_effect);
        StepError {
            disk_effect,
            ..error
        }
    }

    #[must_use]
    pub fn leaves_nothing(&self, step: Step, error: &StepError) -> bool {
        matches!(
            self.told_effect(step, &error.disk_effect),
            DiskEffect::Untouched | DiskEffect::RolledBack
        )
    }

    pub(crate) fn left(&self, error: StepError) -> StepError {
        StepError {
            disk_effect: self.effect(),
            ..error
        }
    }

    fn told_effect(&self, step: Step, in_flight: &DiskEffect) -> DiskEffect {
        if !has_changes_of_its_own(step) {
            return self.effect();
        }
        match in_flight {
            DiskEffect::Untouched | DiskEffect::RolledBack => self.effect(),
            DiskEffect::Unfinished {
                changes,
                next_boot_offers,
            } => DiskEffect::Unfinished {
                changes: self.with_changes(changes),
                next_boot_offers: next_boot_offers.clone(),
            },
            DiskEffect::ChangedSafely { changes } => DiskEffect::ChangedSafely {
                changes: self.with_changes(changes),
            },
        }
    }

    fn changes(&self) -> Vec<DiskChange> {
        self.done.iter().flat_map(DiskWork::changes).collect()
    }

    fn with_changes(&self, step_changes: &[DiskChange]) -> Vec<DiskChange> {
        self.changes()
            .into_iter()
            .chain(step_changes.iter().cloned())
            .collect()
    }
}

fn has_changes_of_its_own(step: Step) -> bool {
    match step {
        Step::Preflight | Step::Shrink | Step::Partition | Step::FirmwareEntry | Step::Finalize => {
            true
        }
        Step::Format
        | Step::WriteImage
        | Step::Keys
        | Step::ApplyAnswers
        | Step::MachinePackages
        | Step::BootSetup
        | Step::Checks => false,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use mars_install_proto::ErrorCode;
    use mars_install_proto::ShrinkFs;
    use mars_install_proto::UnfinishedAction;

    use super::*;
    use crate::journal::EspFile;
    use crate::steps::failure::erased_and_unfinished;

    fn shrink() -> PlannedShrink {
        PlannedShrink {
            partition: 3,
            partuuid: "w3".to_owned(),
            path: "/dev/vda3".to_owned(),
            fs: ShrinkFs::Ntfs,
            start_bytes: 1 << 20,
            old_size_bytes: 400 << 30,
            new_fs_bytes: 300 << 30,
            new_size_bytes: 300 << 30,
            checked_superblock: None,
        }
    }

    fn partition(partuuid: &str) -> RecordedPartition {
        RecordedPartition {
            number: 5,
            partuuid: partuuid.to_owned(),
            start_bytes: 0,
            size_bytes: 1 << 30,
        }
    }

    fn esp_files() -> EspWritten {
        EspWritten {
            partuuid: "e1".to_owned(),
            files: vec![EspFile {
                path: "EFI/systemd/systemd-bootx64.efi".to_owned(),
                sha256: "00".to_owned(),
            }],
            before: BTreeMap::new(),
        }
    }

    fn generic_failure() -> StepError {
        StepError::new(ErrorCode::ToolFailed, erased_and_unfinished())
    }

    fn shrunk() -> DiskChange {
        DiskChange::PartitionShrunk {
            partuuid: "w3".to_owned(),
            from_bytes: 400 << 30,
            to_bytes: 300 << 30,
        }
    }

    #[test]
    fn a_whole_disk_install_is_unfinished_once_the_disk_is_erased() {
        let mut ledger = DiskLedger::new(InstallKind::WholeDisk);
        assert_eq!(
            ledger.told(Step::Format, generic_failure()).disk_effect,
            DiskEffect::Untouched
        );
        ledger.record(DiskWork::Erased);
        assert_eq!(
            ledger.told(Step::Format, generic_failure()).disk_effect,
            erased_and_unfinished()
        );
    }

    #[test]
    fn beside_a_failure_inside_our_partitions_names_every_change_made() {
        let mut ledger = DiskLedger::new(InstallKind::Beside);
        ledger.record(DiskWork::Shrunk(shrink()));
        ledger.record(DiskWork::PartitionCreated(partition("b0")));
        ledger.record(DiskWork::PartitionCreated(partition("r0")));
        ledger.record(DiskWork::EspFiles(esp_files()));
        assert_eq!(
            ledger.told(Step::Checks, generic_failure()).disk_effect,
            DiskEffect::ChangedSafely {
                changes: vec![
                    shrunk(),
                    DiskChange::PartitionCreated {
                        partuuid: "b0".to_owned()
                    },
                    DiskChange::PartitionCreated {
                        partuuid: "r0".to_owned()
                    },
                    DiskChange::FileAddedToEsp {
                        path: "EFI/systemd/systemd-bootx64.efi".to_owned()
                    },
                ],
            }
        );
    }

    #[test]
    fn a_step_that_left_its_own_change_unfinished_says_so() {
        let ledger = DiskLedger::new(InstallKind::Beside);
        let cut = DiskEffect::unfinished(vec![UnfinishedAction::Leave]);
        let error = StepError::new(ErrorCode::ToolFailed, cut.clone());
        assert_eq!(ledger.told(Step::Shrink, error).disk_effect, cut);
    }

    #[test]
    fn a_change_in_flight_is_added_after_the_ledger() {
        let mut ledger = DiskLedger::new(InstallKind::Beside);
        ledger.record(DiskWork::Shrunk(shrink()));
        let unverified = DiskChange::NeighbourUnverified {
            partuuid: "w3".to_owned(),
        };
        let error = StepError::new(
            ErrorCode::VerifyFailed,
            DiskEffect::ChangedSafely {
                changes: vec![unverified.clone()],
            },
        );
        assert_eq!(
            ledger.told(Step::Shrink, error).disk_effect,
            DiskEffect::ChangedSafely {
                changes: vec![shrunk(), unverified],
            }
        );
    }

    #[test]
    fn undone_work_leaves_the_ledger_and_says_rolled_back() {
        let mut ledger = DiskLedger::new(InstallKind::Beside);
        ledger.record(DiskWork::PartitionCreated(partition("b0")));
        ledger.undone(&DiskWork::PartitionCreated(partition("b0")));
        assert_eq!(ledger.effect(), DiskEffect::RolledBack);
        let mut never = DiskLedger::new(InstallKind::Beside);
        never.record(DiskWork::PartitionCreated(partition("b0")));
        never.never_made(&DiskWork::PartitionCreated(partition("b0")));
        assert_eq!(never.effect(), DiskEffect::Untouched);
    }

    #[test]
    fn a_shrink_stays_after_our_partitions_are_undone() {
        let mut ledger = DiskLedger::new(InstallKind::Beside);
        ledger.record(DiskWork::Shrunk(shrink()));
        ledger.record(DiskWork::PartitionCreated(partition("b0")));
        ledger.undone(&DiskWork::PartitionCreated(partition("b0")));
        assert_eq!(
            ledger.effect(),
            DiskEffect::ChangedSafely {
                changes: vec![shrunk()],
            }
        );
    }

    #[test]
    fn a_shrunk_filesystem_gives_way_to_the_shrunk_partition() {
        let mut ledger = DiskLedger::new(InstallKind::Beside);
        ledger.record(DiskWork::FilesystemShrunk {
            partuuid: "w3".to_owned(),
            from_bytes: 400 << 30,
            to_bytes: 300 << 30,
        });
        assert_eq!(
            ledger.effect(),
            DiskEffect::ChangedSafely {
                changes: vec![DiskChange::FilesystemShrunk {
                    partuuid: "w3".to_owned(),
                    from_bytes: 400 << 30,
                    to_bytes: 300 << 30,
                }],
            }
        );
        ledger.record(DiskWork::Shrunk(shrink()));
        assert_eq!(
            ledger.effect(),
            DiskEffect::ChangedSafely {
                changes: vec![shrunk()],
            }
        );
    }

    #[test]
    fn a_step_cut_off_mid_change_keeps_its_offers_and_tells_what_was_changed_before() {
        let mut ledger = DiskLedger::new(InstallKind::Beside);
        ledger.record(DiskWork::Shrunk(shrink()));
        ledger.record(DiskWork::PartitionCreated(partition("b0")));
        let offers = vec![UnfinishedAction::Finish, UnfinishedAction::Leave];
        let cut = DiskEffect::unfinished(offers.clone());
        let error = StepError::new(ErrorCode::FirmwareRefused, cut);
        assert!(!ledger.leaves_nothing(Step::FirmwareEntry, &error));
        assert_eq!(
            ledger.told(Step::FirmwareEntry, error).disk_effect,
            DiskEffect::Unfinished {
                changes: vec![
                    shrunk(),
                    DiskChange::PartitionCreated {
                        partuuid: "b0".to_owned()
                    },
                ],
                next_boot_offers: offers,
            }
        );
    }

    #[test]
    fn only_a_failure_that_left_nothing_on_the_disk_leaves_nothing() {
        let mut ledger = DiskLedger::new(InstallKind::Beside);
        let untouched = StepError::new(ErrorCode::ToolFailed, DiskEffect::Untouched);
        assert!(ledger.leaves_nothing(Step::Shrink, &untouched));
        ledger.record(DiskWork::PartitionCreated(partition("b0")));
        ledger.undone(&DiskWork::PartitionCreated(partition("b0")));
        assert!(ledger.leaves_nothing(Step::Partition, &untouched));
        ledger.record(DiskWork::Shrunk(shrink()));
        assert!(!ledger.leaves_nothing(Step::Partition, &untouched));
    }

    #[test]
    fn work_that_was_never_there_is_not_rolled_back() {
        let mut ledger = DiskLedger::new(InstallKind::Beside);
        ledger.record(DiskWork::EspFiles(esp_files()));
        ledger.settle(&DiskWork::EspFiles(esp_files()), Removal::NothingThere);
        assert_eq!(ledger.effect(), DiskEffect::Untouched);
        ledger.record(DiskWork::EspFiles(esp_files()));
        ledger.settle(&DiskWork::EspFiles(esp_files()), Removal::Removed);
        assert_eq!(ledger.effect(), DiskEffect::RolledBack);
    }
}
