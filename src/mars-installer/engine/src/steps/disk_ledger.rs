use mars_efi::BootNumber;
use mars_install_proto::DiskChange;
use mars_install_proto::DiskEffect;
use mars_install_proto::InstallKind;
use mars_install_proto::PlannedShrink;
use mars_install_proto::Step;

use super::StepError;
use super::shrink_guard::shrunk_change;
use crate::journal::EspWritten;
use crate::journal::RecordedPartition;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiskWork {
    Erased,
    Shrunk(PlannedShrink),
    PartitionCreated(RecordedPartition),
    EspFiles(EspWritten),
    FirmwareEntry {
        number: BootNumber,
        esp_partuuid: String,
    },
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
            Self::Erased => Vec::new(),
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
            Self::FirmwareEntry { number, .. } => {
                vec![DiskChange::FirmwareEntryAdded { number: number.0 }]
            }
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
    pub fn of_unfinished(
        shrunk: Option<PlannedShrink>,
        partitions: Vec<RecordedPartition>,
        windows_esp: Option<EspWritten>,
    ) -> Self {
        let mut ledger = Self::new(InstallKind::Beside);
        ledger.done.extend(shrunk.map(DiskWork::Shrunk));
        ledger
            .done
            .extend(partitions.into_iter().map(DiskWork::PartitionCreated));
        ledger.done.extend(windows_esp.map(DiskWork::EspFiles));
        ledger
    }

    pub fn record(&mut self, work: DiskWork) {
        if !self.done.contains(&work) {
            self.done.push(work);
        }
    }

    pub fn set_windows_esp(&mut self, written: Option<&EspWritten>) {
        let had = self.windows_esp().cloned();
        if had.as_ref() == written {
            return;
        }
        if let Some(had) = had {
            self.undone(&DiskWork::EspFiles(had));
        }
        if let Some(written) = written {
            self.done.push(DiskWork::EspFiles(written.clone()));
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
    pub fn firmware_entry(&self) -> Option<(BootNumber, &str)> {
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
        let StepError {
            code,
            disk_effect: in_flight,
            detail,
        } = error;
        let disk_effect = if has_changes_of_its_own(step) {
            self.with_in_flight(in_flight)
        } else {
            self.effect()
        };
        StepError {
            code,
            disk_effect,
            detail,
        }
    }

    pub(crate) fn left(&self, error: StepError) -> StepError {
        StepError {
            disk_effect: self.effect(),
            ..error
        }
    }

    fn with_in_flight(&self, in_flight: DiskEffect) -> DiskEffect {
        match in_flight {
            DiskEffect::Untouched | DiskEffect::RolledBack => self.effect(),
            DiskEffect::Unfinished { .. } => in_flight,
            DiskEffect::ChangedSafely { changes } => DiskEffect::ChangedSafely {
                changes: self.changes().into_iter().chain(changes).collect(),
            },
        }
    }

    fn changes(&self) -> Vec<DiskChange> {
        self.done.iter().flat_map(DiskWork::changes).collect()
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
        ledger.set_windows_esp(Some(&esp_files()));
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
        let cut = DiskEffect::Unfinished {
            next_boot_offers: vec![UnfinishedAction::Leave],
        };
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
        let mut ledger = DiskLedger::of_unfinished(Some(shrink()), vec![partition("b0")], None);
        ledger.undone(&DiskWork::PartitionCreated(partition("b0")));
        assert_eq!(
            ledger.effect(),
            DiskEffect::ChangedSafely {
                changes: vec![shrunk()],
            }
        );
    }
}
