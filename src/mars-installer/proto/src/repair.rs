use serde::Deserialize;
use serde::Serialize;

use crate::failure::Failure;
use crate::install_state::Progress;
use crate::scan::DiskId;
use crate::secret::Secret;

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RepairAction {
    Start,
    Unlock {
        disk: DiskId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        secret: Option<Secret>,
    },
    FixStartup,
    UndoToSnapshot {
        snapshot: u32,
        when: UndoWhen,
    },
    ReinstallKeepFiles,
    OpenTerminal,
    CloseTerminal,
    Leave,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UndoWhen {
    NextStart,
    Now,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepairState {
    pub looking: bool,
    pub found: Vec<FoundMars>,
    pub unlocked: Option<UnlockedMars>,
    pub task: Option<RepairTask>,
    pub terminal: Option<Terminal>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoundMars {
    pub disk: DiskId,
    pub model: String,
    pub root_path: String,
    pub encrypted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnlockedMars {
    pub disk: DiskId,
    pub hibernated: bool,
    pub undo_points: Vec<UndoPoint>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UndoPoint {
    pub number: u32,
    pub when: u64,
    pub kind: UndoPointKind,
    pub kernel: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UndoPointKind {
    Update,
    Install,
    Remove,
    Undid,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepairTask {
    pub job: RepairJob,
    pub status: RepairTaskStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RepairJob {
    FixStartup,
    UndoToSnapshot,
    ReinstallKeepFiles,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum RepairTaskStatus {
    Running { progress: Option<Progress> },
    Done,
    Failed { failure: Failure },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Terminal {
    pub open: bool,
    pub vt: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<Failure>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effect::DiskEffect;
    use crate::failure::ErrorAction;
    use crate::failure::ErrorCode;

    #[test]
    fn a_failed_task_carries_its_failure_under_its_status() {
        let task = RepairTask {
            job: RepairJob::FixStartup,
            status: RepairTaskStatus::Failed {
                failure: Failure {
                    code: ErrorCode::FirmwareRefused,
                    step: None,
                    disk_effect: DiskEffect::Untouched,
                    detail: None,
                    actions: vec![ErrorAction::SaveLog],
                },
            },
        };
        let wire = serde_json::to_value(&task).unwrap();
        assert_eq!(wire["job"], "fix_startup");
        assert_eq!(wire["status"]["state"], "failed");
        assert_eq!(wire["status"]["failure"]["code"], "firmware_refused");
        let back: RepairTask = serde_json::from_value(wire).unwrap();
        assert_eq!(back, task);
    }

    #[test]
    fn a_terminal_that_closed_badly_carries_its_failure() {
        let clean = Terminal {
            open: false,
            vt: 3,
            failed: None,
        };
        assert_eq!(
            serde_json::to_value(&clean).unwrap(),
            serde_json::json!({"open": false, "vt": 3})
        );
        let failed = Terminal {
            failed: Some(Failure {
                code: ErrorCode::VerifyFailed,
                step: None,
                disk_effect: DiskEffect::Untouched,
                detail: None,
                actions: vec![ErrorAction::SaveLog],
            }),
            ..clean
        };
        let wire = serde_json::to_value(&failed).unwrap();
        assert_eq!(wire["failed"]["code"], "verify_failed");
        assert_eq!(serde_json::from_value::<Terminal>(wire).unwrap(), failed);
    }

    #[test]
    fn an_unlock_without_a_secret_opens_an_unencrypted_mars() {
        let line = r#"{"kind":"unlock","disk":"serial-A"}"#;
        let action: RepairAction = serde_json::from_str(line).unwrap();
        assert!(
            action
                == RepairAction::Unlock {
                    disk: DiskId("serial-A".to_owned()),
                    secret: None
                }
        );
        assert_eq!(serde_json::to_string(&action).unwrap(), line);
    }
}
