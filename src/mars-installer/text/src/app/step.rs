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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct StepsShown {
    pub(crate) unfinished: bool,
    pub(crate) encrypt: bool,
    pub(crate) wifi: bool,
    pub(crate) look: bool,
}

#[must_use]
pub(crate) fn steps(shown: StepsShown) -> Vec<Step> {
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
