#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    Unfinished,
    Hello,
    Disk,
    Confirm,
    Keyboard,
    Account,
    Passphrase,
    Recovery,
    Wifi,
    Zone,
    Look,
    Review,
    Finish,
    Repair,
    RepairUnlock,
    RepairActions,
    RepairUndo,
    RepairReinstall,
    RepairTask,
}

const REPAIR_STEPS: [Step; 6] = [
    Step::Repair,
    Step::RepairUnlock,
    Step::RepairActions,
    Step::RepairUndo,
    Step::RepairReinstall,
    Step::RepairTask,
];

impl Step {
    #[must_use]
    pub(crate) fn repairs(self) -> bool {
        REPAIR_STEPS.contains(&self)
    }
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag switches one step on or off independently"
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct StepsShown {
    pub(crate) repair: bool,
    pub(crate) unfinished: bool,
    pub(crate) encrypt: bool,
    pub(crate) wifi: bool,
    pub(crate) look: bool,
}

#[must_use]
pub(crate) fn steps(shown: StepsShown) -> Vec<Step> {
    if shown.repair {
        return REPAIR_STEPS.to_vec();
    }
    let mut steps = Vec::new();
    if shown.unfinished {
        steps.push(Step::Unfinished);
    }
    steps.extend([
        Step::Hello,
        Step::Disk,
        Step::Confirm,
        Step::Keyboard,
        Step::Account,
    ]);
    if shown.encrypt {
        steps.extend([Step::Passphrase, Step::Recovery]);
    }
    if shown.wifi {
        steps.push(Step::Wifi);
    }
    steps.push(Step::Zone);
    if shown.look {
        steps.push(Step::Look);
    }
    steps.extend([Step::Review, Step::Finish]);
    steps
}
