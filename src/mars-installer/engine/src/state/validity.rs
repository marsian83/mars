use mars_install_proto::ErrorAction;
use mars_install_proto::Phase;

use super::CommandKind;
use super::Install;
use super::install::Recovery;

pub(super) fn accepts(install: &Install, kind: CommandKind) -> bool {
    let phase = install.phase;
    match kind {
        CommandKind::Rescan | CommandKind::Plan | CommandKind::CheckShrink => {
            matches!(phase, Phase::Scanning | Phase::Reviewing)
        }
        CommandKind::Confirm => phase == Phase::Reviewing,
        CommandKind::Answer | CommandKind::CheckPassphrase | CommandKind::SuggestNames => {
            !install.finish_pressed() && takes_answers(phase)
        }
        CommandKind::RecoveryKeySaved => {
            phase == Phase::Asking
                && install
                    .work
                    .as_ref()
                    .is_some_and(|work| work.keys.recovery == Recovery::Shown)
        }
        CommandKind::Finish => phase == Phase::Asking,
        CommandKind::Retry => failure_offers(install, ErrorAction::Retry),
        CommandKind::Cancel => match phase {
            Phase::Reviewing | Phase::Asking | Phase::Writing => true,
            Phase::Failed => failure_offers(install, ErrorAction::Cancel),
            _ => false,
        },
        CommandKind::Unfinished => {
            let offered = phase == Phase::Unfinished
                || (repairing_idle(install) && install.unfinished.is_some());
            offered && !install.mars_unlocked()
        }
        CommandKind::Repair => matches!(
            phase,
            Phase::Booting | Phase::Scanning | Phase::Unfinished | Phase::Repairing
        ),
        CommandKind::SaveLog => true,
        CommandKind::TryMars => matches!(
            phase,
            Phase::Booting | Phase::Scanning | Phase::Reviewing
        ),
        CommandKind::Restart | CommandKind::PowerOff => {
            nothing_running(phase) || repairing_idle(install)
        }
    }
}

fn repairing_idle(install: &Install) -> bool {
    install.phase == Phase::Repairing && !install.repair_occupied()
}

fn takes_answers(phase: Phase) -> bool {
    matches!(
        phase,
        Phase::Booting
            | Phase::Scanning
            | Phase::Reviewing
            | Phase::Committing
            | Phase::Asking
            | Phase::Failed
    )
}

fn nothing_running(phase: Phase) -> bool {
    matches!(
        phase,
        Phase::Booting
            | Phase::Scanning
            | Phase::Reviewing
            | Phase::Unfinished
            | Phase::Done
            | Phase::Failed
    )
}

fn failure_offers(install: &Install, action: ErrorAction) -> bool {
    install
        .stopped
        .as_ref()
        .is_some_and(|stopped| stopped.failure.actions.contains(&action))
}
