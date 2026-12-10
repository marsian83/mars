use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;

use crate::answer::Answer;
use crate::effect::UnfinishedAction;
use crate::failure::Failure;
use crate::install_state::InstallState;
use crate::plan::BitlockerAck;
use crate::plan::Plan;
use crate::plan::PlanKind;
use crate::repair::RepairAction;
use crate::reply::RequestRefusal;
use crate::scan::DiskId;
use crate::scan::Machine;
use crate::secret::Secret;
use crate::shrink_check::ShrinkCheckStatus;
use crate::strength::PassphraseStrength;
use crate::unfinished::UnfinishedInstall;

#[derive(Serialize, Deserialize, PartialEq, Eq)]
pub struct ClientMsg {
    pub id: u64,
    #[serde(flatten)]
    pub request: Request,
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Request {
    Hello {
        proto: u32,
        role: String,
    },
    TakeControl,
    Rescan,
    Plan {
        disk: DiskId,
        sequence: u64,
        #[serde(flatten)]
        kind: PlanKind,
        encrypt: bool,
    },
    CheckShrink {
        disk: DiskId,
        sequence: u64,
        partition: u32,
    },
    Confirm {
        plan_id: u64,
        plan_digest: String,
        typed: String,
        #[serde(default)]
        bitlocker_key_ack: bool,
    },
    CheckPassphrase {
        value: Secret,
    },
    Answer {
        answer: Answer,
    },
    RecoveryKeySaved,
    Finish,
    Retry,
    Cancel,
    Unfinished {
        action: UnfinishedAction,
    },
    Repair {
        action: RepairAction,
    },
    SaveLog {
        to: String,
    },
    Restart,
    PowerOff,
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum EngineMsg {
    Reply {
        id: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        refused: Option<RequestRefusal>,
    },
    Control {
        yours: bool,
    },
    State {
        state: InstallState,
    },
    StatePatch {
        patch: Value,
    },
    Scan {
        machine: Machine,
    },
    Plan {
        plan_id: u64,
        plan: Plan,
        bitlocker_ack: Option<BitlockerAck>,
    },
    ShrinkCheck {
        disk: DiskId,
        partition: u32,
        status: ShrinkCheckStatus,
    },
    PassphraseStrength {
        id: u64,
        #[serde(flatten)]
        strength: PassphraseStrength,
    },
    RecoveryKey {
        key: Secret,
    },
    Error {
        #[serde(flatten)]
        failure: Failure,
    },
    Unfinished {
        found: UnfinishedInstall,
    },
}

#[cfg(test)]
mod tests;
