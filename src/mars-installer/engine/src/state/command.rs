use mars_install_proto::Answer;
use mars_install_proto::RepairAction;
use mars_install_proto::Request;
use mars_install_proto::Secret;
use mars_install_proto::UnfinishedAction;

use super::PlanRequest;
use super::ShrinkTarget;

pub(super) enum Routed {
    Hello { proto: u32, role: String },
    TakeControl,
    Install(Command),
    Malformed,
}

pub(super) enum Command {
    Rescan,
    Plan(PlanRequest),
    CheckShrink(ShrinkTarget),
    Confirm(Confirmation),
    CheckPassphrase(PassphraseCheck),
    SuggestNames(String),
    Answer(Answer),
    RecoveryKeySaved,
    Finish,
    Retry,
    Cancel,
    Unfinished(UnfinishedAction),
    Repair(RepairAction),
    SaveLog(String),
    TryMars,
    Restart,
    PowerOff,
}

pub(super) enum PassphraseCheck {
    Typed(Secret),
    SameAsLogin,
}

pub(super) struct Confirmation {
    pub(super) plan_id: u64,
    pub(super) plan_digest: String,
    pub(super) typed: String,
    pub(super) bitlocker_key_ack: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum CommandKind {
    Rescan,
    Plan,
    CheckShrink,
    Confirm,
    CheckPassphrase,
    SuggestNames,
    Answer,
    RecoveryKeySaved,
    Finish,
    Retry,
    Cancel,
    Unfinished,
    Repair,
    SaveLog,
    TryMars,
    Restart,
    PowerOff,
}

impl Command {
    #[must_use]
    pub(super) fn kind(&self) -> CommandKind {
        match self {
            Self::Rescan => CommandKind::Rescan,
            Self::Plan(_) => CommandKind::Plan,
            Self::CheckShrink(_) => CommandKind::CheckShrink,
            Self::Confirm(_) => CommandKind::Confirm,
            Self::CheckPassphrase(_) => CommandKind::CheckPassphrase,
            Self::SuggestNames(_) => CommandKind::SuggestNames,
            Self::Answer(_) => CommandKind::Answer,
            Self::RecoveryKeySaved => CommandKind::RecoveryKeySaved,
            Self::Finish => CommandKind::Finish,
            Self::Retry => CommandKind::Retry,
            Self::Cancel => CommandKind::Cancel,
            Self::Unfinished(_) => CommandKind::Unfinished,
            Self::Repair(_) => CommandKind::Repair,
            Self::SaveLog(_) => CommandKind::SaveLog,
            Self::TryMars => CommandKind::TryMars,
            Self::Restart => CommandKind::Restart,
            Self::PowerOff => CommandKind::PowerOff,
        }
    }
}

impl From<Request> for Routed {
    fn from(request: Request) -> Self {
        let command = match request {
            Request::Hello { proto, role } => return Self::Hello { proto, role },
            Request::TakeControl => return Self::TakeControl,
            Request::Rescan => Command::Rescan,
            Request::Plan {
                disk,
                sequence,
                kind,
                encrypt,
            } => Command::Plan(PlanRequest {
                disk,
                sequence,
                kind,
                encrypt,
            }),
            Request::CheckShrink {
                disk,
                sequence,
                partition,
            } => Command::CheckShrink(ShrinkTarget {
                disk,
                sequence,
                partition,
            }),
            Request::Confirm {
                plan_id,
                plan_digest,
                typed,
                bitlocker_key_ack,
            } => Command::Confirm(Confirmation {
                plan_id,
                plan_digest,
                typed,
                bitlocker_key_ack,
            }),
            Request::CheckPassphrase {
                value,
                same_as_login,
            } => match (value, same_as_login) {
                (Some(value), false) => Command::CheckPassphrase(PassphraseCheck::Typed(value)),
                (None, true) => Command::CheckPassphrase(PassphraseCheck::SameAsLogin),
                (Some(_), true) | (None, false) => return Self::Malformed,
            },
            Request::SuggestNames { full_name } => Command::SuggestNames(full_name),
            Request::Answer { answer } => Command::Answer(answer),
            Request::RecoveryKeySaved => Command::RecoveryKeySaved,
            Request::Finish => Command::Finish,
            Request::Retry => Command::Retry,
            Request::Cancel => Command::Cancel,
            Request::Unfinished { action } => Command::Unfinished(action),
            Request::Repair { action } => Command::Repair(action),
            Request::SaveLog { to } => Command::SaveLog(to),
            Request::TryMars => Command::TryMars,
            Request::Restart => Command::Restart,
            Request::PowerOff => Command::PowerOff,
        };
        Self::Install(command)
    }
}
