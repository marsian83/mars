use std::sync::Arc;

use mars_install_proto::DiskEffect;
use mars_install_proto::EngineMsg;
use mars_install_proto::Machine;
use mars_install_proto::Plan;
use mars_install_proto::Progress;
use mars_install_proto::RequestRefusal;
use mars_install_proto::Secret;
use mars_install_proto::ShrinkCheckStatus;
use mars_install_proto::Step;
use mars_install_proto::UnfinishedAction;
use mars_install_proto::UnfinishedInstall;

use super::Confirmed;
use super::PlanRefusal;
use super::PlanRequest;
use super::PowerAction;
use super::ShrinkTarget;
use super::finish_step::FinishStep;
use crate::answers::FinalAnswers;
use crate::answers::TypableSet;
use crate::steps::StepError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ConnId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Requester {
    pub(super) conn: ConnId,
    pub(super) id: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct RunId(pub(super) u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Audience {
    All,
    One(ConnId),
}

pub(super) enum Effect {
    Send {
        to: Audience,
        msg: EngineMsg,
    },
    Reply {
        to: Requester,
        refused: Option<RequestRefusal>,
    },
    ShowRecoveryKey(Secret),
    Start(Job),
    StopWork,
}

pub(super) enum Job {
    Scan {
        requester: Option<Requester>,
    },
    Plan {
        requester: Requester,
        request: PlanRequest,
    },
    CheckShrink {
        target: ShrinkTarget,
    },
    LoadKeymap {
        keymap: String,
    },
    Commit {
        run: RunId,
        install: Arc<Confirmed>,
    },
    WriteImage {
        run: RunId,
        install: Arc<Confirmed>,
    },
    Keys {
        run: RunId,
        install: Arc<Confirmed>,
        change: KeyChange,
    },
    Finish {
        run: RunId,
        install: Arc<Confirmed>,
        answers: Arc<FinalAnswers>,
        from: FinishStep,
    },
    RollBack {
        requester: Requester,
        install: Arc<Confirmed>,
    },
    Unfinished {
        requester: Requester,
        found: UnfinishedInstall,
        action: UnfinishedAction,
    },
    SaveLog {
        requester: Requester,
        to: String,
    },
    Power {
        requester: Requester,
        action: PowerAction,
    },
}

pub(super) enum KeyChange {
    Enrol { passphrase: Arc<Secret> },
    Replace { old: Arc<Secret>, new: Arc<Secret> },
}

impl Job {
    #[must_use]
    pub(super) fn is_install_work(&self) -> bool {
        matches!(
            self,
            Self::Commit { .. } | Self::WriteImage { .. } | Self::Keys { .. } | Self::Finish { .. }
        )
    }
}

pub(super) enum Event {
    Scanned {
        requester: Option<Requester>,
        result: Result<Machine, StepError>,
    },
    Planned {
        requester: Requester,
        request: PlanRequest,
        result: Result<Plan, PlanRefusal>,
    },
    ShrinkChecked {
        target: ShrinkTarget,
        status: ShrinkCheckStatus,
    },
    KeymapRead {
        keymap: String,
        typable: Option<TypableSet>,
    },
    Step {
        run: RunId,
        step: Step,
        news: StepNews,
    },
    RecoveryKey {
        run: RunId,
        key: Secret,
    },
    RolledBack {
        requester: Requester,
        result: Result<DiskEffect, StepError>,
    },
    UnfinishedResolved {
        requester: Requester,
        action: UnfinishedAction,
        result: Result<DiskEffect, StepError>,
    },
    Answered {
        requester: Requester,
        result: Result<(), StepError>,
    },
}

pub(super) enum StepNews {
    Started,
    Progress(Progress),
    Done,
    Failed(StepError),
}
