use std::collections::BTreeMap;

use serde::Deserialize;
use serde::Serialize;

use crate::answer::AnswerKind;
use crate::answer_values::AnswerValues;
use crate::effect::DiskEffect;
use crate::failure::Failure;
use crate::repair::RepairState;
use crate::reply::AnswerProblem;
use crate::shrink_check::ShrinkCheckStatus;

#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a separate wire field the front ends read on its own"
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallState {
    pub phase: Phase,
    pub steps: BTreeMap<Step, StepStatus>,
    pub answers: BTreeMap<AnswerKind, AnswerStatus>,
    #[serde(default)]
    pub answer_values: AnswerValues,
    pub needs: Vec<Need>,
    pub passphrase_same_as_login: bool,
    pub disk_effect: DiskEffect,
    pub can_cancel: bool,
    pub critical: bool,
    pub finish_pressed: bool,
    pub medium: MediumCheck,
    #[serde(default)]
    pub shrink_checks: BTreeMap<String, ShrinkCheckStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub busy: Option<BusyKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<Failure>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repair: Option<RepairState>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BusyKind {
    Unlock,
    Lock,
    Rollback,
    UnfinishedAction,
    Scan,
    ShrinkCheck,
    Power,
    SaveLog,
    TryMars,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediumCheck {
    #[default]
    Checking,
    Passed,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Booting,
    Scanning,
    Reviewing,
    Committing,
    Asking,
    Writing,
    Applying,
    Checking,
    FirmwareEntry,
    Finalizing,
    Done,
    Failed,
    Unfinished,
    Repairing,
}

impl Phase {
    pub const ALL: [Self; 14] = [
        Self::Booting,
        Self::Scanning,
        Self::Reviewing,
        Self::Committing,
        Self::Asking,
        Self::Writing,
        Self::Applying,
        Self::Checking,
        Self::FirmwareEntry,
        Self::Finalizing,
        Self::Done,
        Self::Failed,
        Self::Unfinished,
        Self::Repairing,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    Preflight,
    Shrink,
    Partition,
    Format,
    WriteImage,
    Keys,
    ApplyAnswers,
    MachinePackages,
    BootSetup,
    Checks,
    FirmwareEntry,
    Finalize,
}

impl Step {
    pub const ALL: [Self; 12] = [
        Self::Preflight,
        Self::Shrink,
        Self::Partition,
        Self::Format,
        Self::WriteImage,
        Self::Keys,
        Self::ApplyAnswers,
        Self::MachinePackages,
        Self::BootSetup,
        Self::Checks,
        Self::FirmwareEntry,
        Self::Finalize,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum StepStatus {
    Pending,
    Running { progress: Option<Progress> },
    Done,
    Failed,
    Skipped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    pub done: u64,
    pub total: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum AnswerStatus {
    Checking,
    Valid,
    Invalid { problems: Vec<AnswerProblem> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "need", rename_all = "snake_case")]
pub enum Need {
    Answer { kind: AnswerKind },
    RecoveryKeySaved,
    Finish,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_state() -> InstallState {
        InstallState {
            phase: Phase::Asking,
            steps: BTreeMap::from([
                (
                    Step::WriteImage,
                    StepStatus::Running {
                        progress: Some(Progress { done: 1, total: 4 }),
                    },
                ),
                (Step::Shrink, StepStatus::Skipped),
            ]),
            answers: BTreeMap::from([(
                AnswerKind::DiskPassphrase,
                AnswerStatus::Invalid {
                    problems: vec![AnswerProblem::Untypable],
                },
            )]),
            answer_values: AnswerValues {
                hostname: Some("alice-laptop".to_owned()),
                ..AnswerValues::default()
            },
            needs: vec![Need::Answer {
                kind: AnswerKind::Hostname,
            }],
            passphrase_same_as_login: false,
            disk_effect: DiskEffect::Untouched,
            can_cancel: true,
            critical: false,
            finish_pressed: false,
            medium: MediumCheck::Passed,
            shrink_checks: BTreeMap::from([(
                "serial-A/3".to_owned(),
                ShrinkCheckStatus::Running {
                    progress: Some(Progress { done: 2, total: 5 }),
                },
            )]),
            busy: Some(BusyKind::Scan),
            failure: None,
            plan_id: None,
            repair: None,
        }
    }

    #[test]
    fn step_statuses_and_answers_are_keyed_objects_so_merge_patches_reach_one_entry() {
        let state = sample_state();
        let wire = serde_json::to_value(&state).unwrap();
        assert_eq!(
            wire["steps"]["write_image"],
            serde_json::json!({"state": "running", "progress": {"done": 1, "total": 4}})
        );
        assert_eq!(wire["steps"]["shrink"]["state"], "skipped");
        assert_eq!(
            wire["answers"]["disk_passphrase"]["problems"][0],
            "untypable"
        );
        assert_eq!(
            wire["needs"][0],
            serde_json::json!({"need": "answer", "kind": "hostname"})
        );
        assert_eq!(
            wire["shrink_checks"]["serial-A/3"],
            serde_json::json!({"state": "running", "progress": {"done": 2, "total": 5}})
        );
        assert_eq!(wire["busy"], "scan");
        assert_eq!(
            wire["answer_values"],
            serde_json::json!({"hostname": "alice-laptop"})
        );
        assert_eq!(wire["medium"], "passed");
        assert!(wire.get("plan_id").is_none());
        assert!(wire.get("failure").is_none());
        assert!(wire.get("repair").is_none());
        let back: InstallState = serde_json::from_value(wire).unwrap();
        assert_eq!(back, state);
    }
}
