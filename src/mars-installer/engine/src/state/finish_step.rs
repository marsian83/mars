use mars_install_proto::Step;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FinishStep {
    ApplyAnswers,
    MachinePackages,
    BootSetup,
    Checks,
    FirmwareEntry,
    Finalize,
}

impl FinishStep {
    pub(super) const ALL: [Self; 6] = [
        Self::ApplyAnswers,
        Self::MachinePackages,
        Self::BootSetup,
        Self::Checks,
        Self::FirmwareEntry,
        Self::Finalize,
    ];

    #[must_use]
    pub(super) fn step(self) -> Step {
        match self {
            Self::ApplyAnswers => Step::ApplyAnswers,
            Self::MachinePackages => Step::MachinePackages,
            Self::BootSetup => Step::BootSetup,
            Self::Checks => Step::Checks,
            Self::FirmwareEntry => Step::FirmwareEntry,
            Self::Finalize => Step::Finalize,
        }
    }

    pub(super) fn from_on(self) -> impl Iterator<Item = Self> {
        Self::ALL
            .into_iter()
            .skip_while(move |finish| *finish != self)
    }
}
