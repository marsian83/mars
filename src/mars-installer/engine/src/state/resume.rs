use mars_install_proto::ErrorAction;
use mars_install_proto::Step;

use super::finish_step::FinishStep;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Resume {
    Scan,
    DiskTrack,
    Keys,
    Finish(FinishStep),
    Abandon,
    Nothing,
}

impl Resume {
    pub(super) fn after(step: Step) -> Self {
        match step {
            Step::Preflight | Step::Shrink | Step::Partition => Self::Abandon,
            Step::Format | Step::WriteImage => Self::DiskTrack,
            Step::Keys => Self::Keys,
            Step::ApplyAnswers => Self::Finish(FinishStep::ApplyAnswers),
            Step::MachinePackages => Self::Finish(FinishStep::MachinePackages),
            Step::BootSetup => Self::Finish(FinishStep::BootSetup),
            Step::Checks => Self::Finish(FinishStep::Checks),
            Step::FirmwareEntry => Self::Finish(FinishStep::FirmwareEntry),
            Step::Finalize => Self::Finish(FinishStep::Finalize),
        }
    }

    pub(super) fn actions(self) -> Vec<ErrorAction> {
        match self {
            Self::Scan | Self::Finish(_) => vec![ErrorAction::Retry, ErrorAction::SaveLog],
            Self::DiskTrack | Self::Keys => vec![
                ErrorAction::Retry,
                ErrorAction::Cancel,
                ErrorAction::SaveLog,
            ],
            Self::Abandon => vec![ErrorAction::Cancel, ErrorAction::SaveLog],
            Self::Nothing => vec![ErrorAction::SaveLog],
        }
    }
}
