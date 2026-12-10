use super::step::Step;

pub(crate) struct Asked {
    pub(crate) pending: Pending,
    pub(crate) step: Step,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Pending {
    Hello,
    TakeControl,
    Language,
    Plan,
    CheckShrink,
    Confirm,
    Keyboard,
    User,
    Hostname,
    Passphrase,
    CheckPassphrase,
    RecoverySaved,
    Wifi,
    Timezone,
    Theme,
    Finish,
    Retry,
    Cancel,
    PowerOff,
    TryMars,
    SuggestNames,
    Restart,
    SaveLog { name: String },
    Rescan,
    Unfinished,
    StartRepair,
    Unlock,
    RepairOrder,
    OpenTerminal,
    CloseTerminal,
    LeaveRepair,
}

impl Pending {
    #[must_use]
    pub(crate) fn belongs_to_its_step(&self) -> bool {
        !matches!(self, Self::Hello | Self::TakeControl)
    }

    #[must_use]
    pub(crate) fn holds_the_page(&self) -> bool {
        !matches!(
            self,
            Self::CheckPassphrase
                | Self::CheckShrink
                | Self::Rescan
                | Self::SuggestNames
                | Self::SaveLog { .. }
        )
    }
}
