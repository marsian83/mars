use super::card::{Card, CardAction, Doing};
use super::choice::Restart;
use super::facts::Facts;
use super::makers;
use super::nvidia::{self, Missing};
use super::pci_function::PciFunction;
use super::trial_file::{Off, OffReason, TrialStage};

const OWN: &str = "nvidia";
const BUILT_IN: &str = "builtin";
pub(super) const REST: &str = "rest";
const REMOVE: &str = "Remove NVIDIA's driver";
const DARK_SCREEN: &str = "If the screen stays dark, hold the power button to turn the computer \
                           off, then start it again. Mars goes back to the built-in driver.";
const GOES_BACK: &str = "If you don't keep it, Mars goes back at the next restart.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Standing<'facts> {
    OffFromElsewhere(&'facts Off),
    FromElsewhere,
    UnusedFromElsewhere,
    TooOld,
    SignedOnly,
    Offered,
    RemovedUntilRestart,
    WaitsForTrial,
    Trying,
    DidNotStart,
    Off(&'facts Off),
    Running,
    WaitsForRestart,
    NotRunning,
}

impl<'facts> Standing<'facts> {
    #[must_use]
    pub(super) fn of(
        facts: &'facts Facts,
        function: &PciFunction,
        installed: bool,
        restart: Restart,
    ) -> Standing<'facts> {
        if facts.nvidia_from_elsewhere {
            return match &facts.trial.off {
                Some(off) => Standing::OffFromElsewhere(off),
                None if runs(function) => Standing::FromElsewhere,
                None => Standing::UnusedFromElsewhere,
            };
        }
        if !nvidia::has_open_module(function) {
            return Standing::TooOld;
        }
        if !installed {
            return if restart == Restart::ToFinish {
                Standing::RemovedUntilRestart
            } else if facts.machine.signed_only {
                Standing::SignedOnly
            } else {
                Standing::Offered
            };
        }
        let trial = facts.trial.trial.as_ref().zip(facts.trial_stage());
        if let Some((_, trial_stage)) = trial.filter(|(trial, _)| trial.address == function.address)
        {
            return match trial_stage {
                TrialStage::ToRestart => Standing::WaitsForTrial,
                TrialStage::Running => Standing::Trying,
                TrialStage::NotRunning => Standing::DidNotStart,
            };
        }
        if let Some(off) = &facts.trial.off {
            return Standing::Off(off);
        }
        if runs(function) {
            Standing::Running
        } else if restart == Restart::ToUse {
            Standing::WaitsForRestart
        } else {
            Standing::NotRunning
        }
    }
}

#[must_use]
pub(super) fn card(facts: &Facts, function: &PciFunction, standing: Standing<'_>) -> Card {
    match standing {
        Standing::OffFromElsewhere(off) => off_from_elsewhere_card(function, off),
        Standing::FromElsewhere => Card::new(
            "Uses an NVIDIA driver that Mars didn't install. To use another one, remove it the \
             way you installed it.",
            vec![],
        ),
        Standing::UnusedFromElsewhere => Card::new(
            "An NVIDIA driver that Mars didn't install is on this computer, but this card isn't \
             using it. If you just installed it, restart.",
            vec![CardAction::restart()],
        ),
        Standing::TooOld => Card::new(
            "Uses the built-in driver. NVIDIA no longer makes a driver for this card that Mars \
             can use.",
            vec![],
        ),
        Standing::SignedOnly => Card::new(
            "Uses the built-in driver. NVIDIA's own can't be used here, because this computer \
             only starts signed drivers.",
            vec![],
        )
        .with_note(Some("Games and 3D apps still work, but slower.")),
        Standing::Offered => Card::new(
            "NVIDIA's own driver is faster in games and 3D apps. You can go back at any time.",
            vec![CardAction::change(OWN, "Install NVIDIA's driver").primary()],
        )
        .with_note(desktop_note(facts, function)),
        Standing::RemovedUntilRestart => Card::new(
            "NVIDIA's driver is removed. Restart to go back to the built-in one.",
            vec![CardAction::restart()],
        ),
        Standing::WaitsForTrial => Card::new(
            "NVIDIA's driver is installed. Restart to try it.",
            vec![go_back("Remove"), CardAction::restart()],
        )
        .with_note(Some(DARK_SCREEN)),
        Standing::Trying => Card::new(
            "You're trying NVIDIA's driver. Does everything look right?",
            vec![
                go_back("Go back"),
                CardAction::plain(Doing::Keep, "Keep it").primary(),
            ],
        )
        .with_note(Some(GOES_BACK)),
        Standing::DidNotStart => did_not_start_card(function.driver.is_none()),
        Standing::Off(off) => off_card(facts, off, runs(function)),
        Standing::Running => Card::new(
            running_words(facts),
            vec![go_back("Go back to the built-in driver")],
        )
        .with_note(sleep_note(facts, function)),
        Standing::WaitsForRestart => Card::new(
            "NVIDIA's driver is installed. Restart to use it.",
            vec![go_back("Remove"), CardAction::restart()],
        ),
        Standing::NotRunning => not_running_card(function.driver.is_none()),
    }
}

fn off_from_elsewhere_card(function: &PciFunction, off: &Off) -> Card {
    let (why, back_on) = match off.why {
        OffReason::NoModule => (
            format!("isn't ready for {}", kernel_words(off)),
            "Mars turns it back on once it's ready.",
        ),
        OffReason::ByHand | OffReason::Unkept | OffReason::SessionFailed => (
            "is turned off".to_string(),
            "To turn it back on, run mars-drivers on in a terminal, then restart.",
        ),
    };
    let (now, actions) = if runs(function) {
        (
            "From the next restart this card uses the built-in one.",
            vec![CardAction::restart()],
        )
    } else if function.driver.is_none() {
        (
            "This card has no driver right now. Restart to use the built-in one.",
            vec![CardAction::restart()],
        )
    } else {
        ("This card uses the built-in one.", vec![])
    };
    Card::new(
        format!("The NVIDIA driver that Mars didn't install {why}. {now}"),
        actions,
    )
    .with_note(Some(back_on))
}

fn kernel_words(off: &Off) -> String {
    off.kernel
        .as_ref()
        .map_or("the new Linux".to_string(), |kernel| {
            format!("Linux {kernel}")
        })
}

fn go_back(label: &str) -> CardAction {
    CardAction::change(BUILT_IN, label)
}

fn did_not_start_card(has_no_driver: bool) -> Card {
    if has_no_driver {
        return Card::new(
            "NVIDIA's driver didn't start, so this card has no driver right now. Restart to go \
             back to the built-in one.",
            vec![go_back(REMOVE), CardAction::restart()],
        );
    }
    Card::new(
        "NVIDIA's driver didn't start. You're still on the built-in one, and nothing else changed.",
        vec![go_back(REMOVE)],
    )
}

fn not_running_card(has_no_driver: bool) -> Card {
    let words = if has_no_driver {
        "NVIDIA's driver is installed but isn't running, so this card has no driver. Remove it to \
         use the built-in one."
    } else {
        "NVIDIA's driver is installed but isn't running, so this card uses the built-in one."
    };
    Card::new(words, vec![go_back(REMOVE)])
}

fn off_card(facts: &Facts, off: &Off, still_runs: bool) -> Card {
    let remove = go_back(REMOVE);
    let again = |label: &str| CardAction::plain(Doing::TryAgain, label);
    match off.why {
        OffReason::NoModule => no_module_card(facts, off, still_runs, remove),
        OffReason::ByHand if still_runs => Card::new(
            "NVIDIA's driver is turned off. Restart to go back to the built-in one.",
            vec![remove, CardAction::restart()],
        ),
        OffReason::ByHand => Card::new(
            "NVIDIA's driver is turned off, so this card uses the built-in one.",
            vec![remove, again("Try it again…").primary()],
        ),
        OffReason::Unkept => Card::new(
            "You're back on the built-in driver, because NVIDIA's wasn't kept after the restart.",
            vec![remove, again("Try again…").primary()],
        ),
        OffReason::SessionFailed => Card::new(
            "You're back on the built-in driver, because the desktop couldn't start with NVIDIA's.",
            vec![remove, again("Try again…").primary()],
        ),
    }
}

fn no_module_card(facts: &Facts, off: &Off, still_runs: bool, remove: CardAction) -> Card {
    let kernel = kernel_words(off);
    let now = if still_runs {
        "From the next restart this card uses the built-in one."
    } else {
        "This card uses the built-in one."
    };
    let missing = nvidia::missing_for_kernels(&facts.machine.kernels, &facts.installed);
    match missing {
        Missing::Nothing => Card::new(
            format!("NVIDIA's driver isn't ready for {kernel} yet. {now}"),
            vec![remove],
        )
        .with_note(Some("Mars turns it back on once an update makes it ready.")),
        Missing::Packages(_) => Card::new(
            format!("NVIDIA's driver isn't installed for {kernel}. {now}"),
            vec![
                remove,
                CardAction::change(REST, "Install it for this Linux").primary(),
            ],
        ),
        Missing::OtherPackages => Card::new(
            format!("NVIDIA's driver isn't installed for {kernel}. {now}"),
            vec![remove],
        )
        .with_note(Some(
            "To add it, remove NVIDIA's driver, then install it again here.",
        )),
    }
}

fn runs(function: &PciFunction) -> bool {
    function.driver.as_deref() == Some(nvidia::MODULE)
}

fn running_words(facts: &Facts) -> String {
    match &facts.loaded.nvidia_version {
        Some(version) => format!("Uses NVIDIA's driver, version {version}."),
        None => "Uses NVIDIA's driver.".to_string(),
    }
}

fn desktop_note(facts: &Facts, function: &PciFunction) -> Option<String> {
    if !facts.graphics.has_battery {
        return None;
    }
    let desktop = facts.graphics.desktop_card.as_ref()?;
    if *desktop == function.address {
        return None;
    }
    let maker = facts
        .machine
        .functions
        .iter()
        .find(|other| other.address == *desktop)
        .and_then(|other| makers::name_of(other.id.vendor))
        .unwrap_or("other");
    Some(format!(
        "The desktop stays on the {maker} chip. This card uses battery only while an app needs it."
    ))
}

fn sleep_note(facts: &Facts, function: &PciFunction) -> Option<&'static str> {
    if !facts.graphics.has_battery || !facts.machine.is_hybrid() {
        return None;
    }
    Some(if facts.graphics.asleep.contains(&function.address) {
        "Asleep right now, so it uses almost no battery. It wakes when an app needs it."
    } else {
        "Awake right now, which uses more battery."
    })
}
