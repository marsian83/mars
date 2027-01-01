use std::sync::Arc;

use mars_install_proto::DiskEffect;
use mars_install_proto::DiskId;
use mars_install_proto::EngineMsg;
use mars_install_proto::FoundMars;
use mars_install_proto::LogTarget;
use mars_install_proto::Machine;
use mars_install_proto::Plan;
use mars_install_proto::Progress;
use mars_install_proto::RequestRefusal;
use mars_install_proto::Secret;
use mars_install_proto::ShrinkCheckStatus;
use mars_install_proto::Step;
use mars_install_proto::UnfinishedAction;
use mars_install_proto::UnfinishedInstall;
use mars_install_proto::UnlockedMars;

use super::Confirmed;
use super::PlanRefusal;
use super::PlanRequest;
use super::PowerAction;
use super::ShrinkTarget;
use super::TerminalClose;
use super::UnlockFailed;
use super::finish_step::FinishStep;
use super::repair_steps::RepairOrder;
use crate::answers::FinalAnswers;
use crate::answers::TypableSet;
use crate::answers::WifiAsk;
use crate::log_report::LogFacts;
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

#[expect(
    clippy::large_enum_variant,
    reason = "an effect is built, handled once and dropped, and the tests match on the message inside Send, which a Box would hide"
)]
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
    Stop(JobGroup),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum JobGroup {
    InstallWork,
    ShrinkChecks,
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
        run: RunId,
        target: ShrinkTarget,
    },
    CheckMedium,
    LogTargets {
        run: RunId,
        in_use: Vec<DiskId>,
    },
    LoadKeymap {
        keymap: String,
    },
    ReadWifi {
        requester: Requester,
        asked: WifiAsk,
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
        in_use: Vec<DiskId>,
    },
    LogReport {
        requester: Requester,
    },
    TryMars {
        requester: Requester,
    },
    ForgetInstall {
        install: Arc<Confirmed>,
    },
    Power {
        requester: Option<Requester>,
        action: PowerAction,
    },
    FindMars {
        requester: Requester,
        run: RunId,
    },
    Unlock {
        requester: Requester,
        mars: FoundMars,
        secret: Option<Secret>,
    },
    Repair {
        run: RunId,
        mars: UnlockedMars,
        order: RepairOrder,
    },
    OpenTerminal {
        requester: Requester,
        run: RunId,
        mars: UnlockedMars,
        close: TerminalClose,
    },
    Lock {
        requester: Requester,
    },
}

pub(super) enum KeyChange {
    Enrol { passphrase: Arc<Secret> },
    Replace { old: Arc<Secret>, new: Arc<Secret> },
}

impl Job {
    #[must_use]
    pub(super) fn group(&self) -> Option<JobGroup> {
        match self {
            Self::Commit { .. }
            | Self::WriteImage { .. }
            | Self::Keys { .. }
            | Self::Finish { .. } => Some(JobGroup::InstallWork),
            Self::CheckShrink { .. } => Some(JobGroup::ShrinkChecks),
            Self::Scan { .. }
            | Self::Plan { .. }
            | Self::CheckMedium
            | Self::LogTargets { .. }
            | Self::LoadKeymap { .. }
            | Self::ReadWifi { .. }
            | Self::RollBack { .. }
            | Self::Unfinished { .. }
            | Self::SaveLog { .. }
            | Self::LogReport { .. }
            | Self::TryMars { .. }
            | Self::ForgetInstall { .. }
            | Self::Power { .. }
            | Self::FindMars { .. }
            | Self::Unlock { .. }
            | Self::Repair { .. }
            | Self::OpenTerminal { .. }
            | Self::Lock { .. } => None,
        }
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
        result: Box<Result<Plan, PlanRefusal>>,
    },
    ShrinkChecked {
        run: RunId,
        target: ShrinkTarget,
        status: ShrinkCheckStatus,
    },
    MediumChecked {
        result: Result<(), StepError>,
    },
    LogTargetsRead {
        run: RunId,
        result: Result<Vec<LogTarget>, StepError>,
    },
    KeymapRead {
        keymap: String,
        typable: Option<TypableSet>,
    },
    WifiRead {
        requester: Requester,
        asked: WifiAsk,
        connected: Option<String>,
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
    LogSaved {
        requester: Requester,
        result: Result<(), StepError>,
    },
    LogReportRead {
        requester: Requester,
        result: Result<LogFacts, StepError>,
        connected_wifi: Option<String>,
    },
    TriedMars {
        requester: Requester,
        result: Result<(), StepError>,
    },
    Powered {
        requester: Option<Requester>,
        result: Result<(), StepError>,
    },
    JobEnded {
        group: JobGroup,
    },
    MarsFound {
        requester: Requester,
        run: RunId,
        result: Result<Vec<FoundMars>, StepError>,
    },
    Unlocked {
        requester: Requester,
        result: Result<UnlockedMars, UnlockFailed>,
    },
    RepairProgress {
        run: RunId,
        progress: Progress,
    },
    Repaired {
        run: RunId,
        result: Result<UnlockedMars, StepError>,
    },
    TerminalOpened {
        requester: Requester,
        run: RunId,
        vt: u8,
    },
    TerminalClosed {
        requester: Requester,
        run: RunId,
        result: Result<(), StepError>,
    },
    Locked {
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
