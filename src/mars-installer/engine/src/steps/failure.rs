use mars_install_proto::Check;
use mars_install_proto::DiskChange;
use mars_install_proto::DiskEffect;
use mars_install_proto::ErrorCode;
use mars_install_proto::ErrorDetail;
use mars_install_proto::FailureReason;
use mars_install_proto::InstallKind;
use mars_install_proto::PlanBody;
use mars_install_proto::Step;
use mars_install_proto::UnfinishedAction;

use super::StepError;
use super::shrink_guard::shrunk_change;
use crate::journal::EspWritten;
use crate::runner::RunError;
use crate::runner::ToolCall;
use crate::runner::ToolOutput;

const STDERR_TAIL_LINES: usize = 5;

impl StepError {
    pub(crate) fn new(code: ErrorCode, disk_effect: DiskEffect) -> Self {
        Self {
            code,
            disk_effect,
            detail: None,
        }
    }

    pub(crate) fn tool_failed(
        call: &ToolCall<'_>,
        output: &ToolOutput,
        effect: DiskEffect,
    ) -> Self {
        Self {
            code: ErrorCode::ToolFailed,
            disk_effect: effect,
            detail: Some(ErrorDetail {
                tool: Some(call.to_string()),
                exit_code: Some(output.exit_code),
                stderr_tail: stderr_tail(&output.stderr),
                ..ErrorDetail::default()
            }),
        }
    }

    pub(crate) fn could_not_run(call: &ToolCall<'_>, error: &RunError, effect: DiskEffect) -> Self {
        Self {
            code: ErrorCode::ToolFailed,
            disk_effect: effect,
            detail: Some(ErrorDetail {
                tool: Some(call.to_string()),
                stderr_tail: vec![error.to_string()],
                ..ErrorDetail::default()
            }),
        }
    }

    pub(crate) fn with_code(self, code: ErrorCode) -> Self {
        Self { code, ..self }
    }

    pub(crate) fn because(mut self, reason: FailureReason) -> Self {
        self.detail_mut().reason = Some(reason);
        self
    }

    pub(crate) fn with_line(mut self, line: impl Into<String>) -> Self {
        self.detail_mut().stderr_tail.push(line.into());
        self
    }

    pub(crate) fn of_check(mut self, check: Check) -> Self {
        self.detail_mut().check = Some(check);
        self
    }

    pub(crate) fn detail_mut(&mut self) -> &mut ErrorDetail {
        self.detail.get_or_insert_with(ErrorDetail::default)
    }
}

pub(crate) fn erased_and_unfinished() -> DiskEffect {
    DiskEffect::left_unfinished(InstallKind::WholeDisk)
}

pub(crate) fn told_for_plan(
    step: Step,
    error: StepError,
    plan: &PlanBody,
    windows_esp: Option<&EspWritten>,
) -> StepError {
    if !writes_only_inside_our_partitions(step) {
        return error;
    }
    match changed_beside(plan, windows_esp) {
        Some(changed) => StepError {
            disk_effect: changed,
            ..error
        },
        None => error,
    }
}

fn writes_only_inside_our_partitions(step: Step) -> bool {
    match step {
        Step::Format
        | Step::WriteImage
        | Step::Keys
        | Step::ApplyAnswers
        | Step::MachinePackages
        | Step::BootSetup
        | Step::Checks => true,
        Step::Preflight | Step::Shrink | Step::Partition | Step::FirmwareEntry | Step::Finalize => {
            false
        }
    }
}

fn changed_beside(plan: &PlanBody, windows_esp: Option<&EspWritten>) -> Option<DiskEffect> {
    let beside = plan.beside.as_ref()?;
    let shrunk = beside.shrink.iter().map(shrunk_change);
    let created = plan
        .partitions
        .iter()
        .map(|partition| DiskChange::PartitionCreated {
            partuuid: partition.partuuid.clone(),
        });
    let added = windows_esp
        .into_iter()
        .flat_map(|written| &written.files)
        .map(|file| DiskChange::FileAddedToEsp {
            path: file.path.clone(),
        });
    Some(DiskEffect::ChangedSafely {
        changes: shrunk.chain(created).chain(added).collect(),
    })
}

pub(crate) fn complete_but_not_started() -> DiskEffect {
    DiskEffect::Unfinished {
        next_boot_offers: vec![UnfinishedAction::Finish, UnfinishedAction::Leave],
    }
}

pub(crate) fn startup_order_may_have_changed() -> DiskEffect {
    DiskEffect::ChangedSafely {
        changes: vec![DiskChange::StartupOrderMayHaveChanged],
    }
}

fn stderr_tail(stderr: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(stderr);
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    let start = lines.len().saturating_sub(STDERR_TAIL_LINES);
    lines[start..]
        .iter()
        .map(|line| (*line).to_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use mars_install_proto::BesidePlan;
    use mars_install_proto::BootPlace;
    use mars_install_proto::DiskId;
    use mars_install_proto::PartitionRole;
    use mars_install_proto::PlannedPartition;
    use mars_install_proto::PlannedShrink;
    use mars_install_proto::ShrinkFs;

    use super::*;
    use crate::journal::EspFile;

    fn partition(role: PartitionRole, partuuid: &str) -> PlannedPartition {
        PlannedPartition {
            number: 5,
            role,
            start_bytes: 0,
            size_bytes: 0,
            type_guid: String::new(),
            name: String::new(),
            partuuid: partuuid.to_owned(),
            no_auto: false,
        }
    }

    fn plan(beside: Option<BesidePlan>) -> PlanBody {
        PlanBody {
            disk: DiskId("vda".to_owned()),
            path: "/dev/vda".to_owned(),
            model: "Alice's disk".to_owned(),
            size_bytes: 1 << 40,
            typed_word: None,
            encrypt: false,
            partitions: vec![
                partition(PartitionRole::Xbootldr, "b0"),
                partition(PartitionRole::Root, "r0"),
            ],
            esp_volume_id: "ABCD1234".to_owned(),
            luks_uuid: None,
            signature: None,
            lost: Vec::new(),
            beside,
        }
    }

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

    fn generic_failure() -> StepError {
        StepError::new(ErrorCode::ToolFailed, erased_and_unfinished())
    }

    #[test]
    fn a_whole_disk_plan_has_no_beside_account() {
        let told = told_for_plan(Step::Format, generic_failure(), &plan(None), None);
        assert_eq!(told.disk_effect, erased_and_unfinished());
    }

    #[test]
    fn a_shrink_failure_keeps_its_own_account_even_when_it_reads_like_the_generic_one() {
        let beside = BesidePlan {
            boot: BootPlace::OwnEsp,
            shrink: Some(shrink()),
            neighbours: Vec::new(),
            kept: Vec::new(),
        };
        let told = told_for_plan(Step::Shrink, generic_failure(), &plan(Some(beside)), None);
        assert_eq!(told.disk_effect, erased_and_unfinished());
    }

    #[test]
    fn beside_windows_the_account_names_the_shrink_our_partitions_and_our_esp_files() {
        let beside = BesidePlan {
            boot: BootPlace::WindowsEsp {
                partuuid: "e1".to_owned(),
                path: "/dev/vda1".to_owned(),
            },
            shrink: Some(shrink()),
            neighbours: Vec::new(),
            kept: Vec::new(),
        };
        let written = EspWritten {
            partuuid: "e1".to_owned(),
            files: vec![EspFile {
                path: "EFI/systemd/systemd-bootx64.efi".to_owned(),
                sha256: "00".to_owned(),
            }],
            before: BTreeMap::new(),
        };
        let told = told_for_plan(
            Step::Checks,
            generic_failure(),
            &plan(Some(beside)),
            Some(&written),
        );
        assert_eq!(
            told.disk_effect,
            DiskEffect::ChangedSafely {
                changes: vec![
                    DiskChange::PartitionShrunk {
                        partuuid: "w3".to_owned(),
                        from_bytes: 400 << 30,
                        to_bytes: 300 << 30,
                    },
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
}
