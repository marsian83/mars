use mars_install_proto::RepairAction;
use mars_install_proto::UnfinishedAction;
use mars_install_proto::UnfinishedStage;

use super::*;
use crate::state::CommandKind;
use crate::state::ShrinkTarget;

const ALL_KINDS: [CommandKind; 17] = [
    CommandKind::Rescan,
    CommandKind::Plan,
    CommandKind::CheckShrink,
    CommandKind::Confirm,
    CommandKind::CheckPassphrase,
    CommandKind::SuggestNames,
    CommandKind::Answer,
    CommandKind::RecoveryKeySaved,
    CommandKind::Finish,
    CommandKind::Retry,
    CommandKind::Cancel,
    CommandKind::Unfinished,
    CommandKind::Repair,
    CommandKind::SaveLog,
    CommandKind::TryMars,
    CommandKind::Restart,
    CommandKind::PowerOff,
];

fn sample(kind: CommandKind) -> Command {
    match kind {
        CommandKind::Rescan => Command::Rescan,
        CommandKind::Plan => Command::Plan(PlanRequest {
            disk: DiskId("serial-A".to_owned()),
            sequence: 3,
            kind: PlanKind::Whole,
            encrypt: true,
        }),
        CommandKind::CheckShrink => Command::CheckShrink(ShrinkTarget {
            disk: DiskId("serial-A".to_owned()),
            sequence: 3,
            partition: 3,
        }),
        CommandKind::Confirm => Command::Confirm(Confirmation {
            plan_id: 99,
            plan_digest: String::new(),
            typed: String::new(),
            bitlocker_key_ack: false,
        }),
        CommandKind::CheckPassphrase => {
            Command::CheckPassphrase(Secret::new("violet anchor".to_owned()))
        }
        CommandKind::SuggestNames => Command::SuggestNames("Alice Example".to_owned()),
        CommandKind::Answer => Command::Answer(Answer::Wifi { copy_profile: true }),
        CommandKind::RecoveryKeySaved => Command::RecoveryKeySaved,
        CommandKind::Finish => Command::Finish,
        CommandKind::Retry => Command::Retry,
        CommandKind::Cancel => Command::Cancel,
        CommandKind::Unfinished => Command::Unfinished(UnfinishedAction::Leave),
        CommandKind::Repair => Command::Repair(RepairAction::Start),
        CommandKind::SaveLog => Command::SaveLog("/dev/sdb1".to_owned()),
        CommandKind::TryMars => Command::TryMars,
        CommandKind::Restart => Command::Restart,
        CommandKind::PowerOff => Command::PowerOff,
    }
}

fn unfinished() -> UnfinishedInstall {
    UnfinishedInstall {
        disk: DiskId("serial-A".to_owned()),
        model: "Example SSD".to_owned(),
        stage: UnfinishedStage::Partial,
        offers: vec![UnfinishedAction::InstallAgain, UnfinishedAction::Leave],
    }
}

fn failed_while_asking() -> Driver {
    let mut driver = Driver::asking(false);
    driver.step(Step::Format, StepNews::Started);
    driver.step(Step::Format, StepNews::Failed(tool_error()));
    driver
}

fn in_phase(phase: Phase) -> Driver {
    let mut driver = match phase {
        Phase::Booting => Driver::booting(),
        Phase::Scanning => Driver::scanning(),
        Phase::Reviewing => Driver::reviewing(true),
        Phase::Committing => Driver::committing(true),
        Phase::Asking => Driver::asking(false),
        Phase::Writing => Driver::writing(),
        Phase::Applying => Driver::applying(),
        Phase::Checking => {
            let mut driver = Driver::applying();
            driver.steps_pass(&[Step::ApplyAnswers, Step::MachinePackages, Step::BootSetup]);
            driver.step(Step::Checks, StepNews::Started);
            driver
        }
        Phase::FirmwareEntry => {
            let mut driver = in_phase(Phase::Checking);
            driver.step(Step::Checks, StepNews::Done);
            driver.step(Step::FirmwareEntry, StepNews::Started);
            driver
        }
        Phase::Finalizing => {
            let mut driver = in_phase(Phase::FirmwareEntry);
            driver.step(Step::FirmwareEntry, StepNews::Done);
            driver.step(Step::Finalize, StepNews::Started);
            driver
        }
        Phase::Done => {
            let mut driver = in_phase(Phase::Finalizing);
            driver.step(Step::Finalize, StepNews::Done);
            driver
        }
        Phase::Failed => failed_while_asking(),
        Phase::Unfinished => Driver::starting_with(Some(unfinished())),
        Phase::Repairing => Driver::repairing(Vec::new()),
    };
    assert_eq!(driver.phase(), phase);
    driver.requests += 100;
    driver
}

#[expect(
    clippy::too_many_lines,
    reason = "it is the table of which commands each phase accepts, one arm each"
)]
fn accepted_in(phase: Phase) -> &'static [CommandKind] {
    use CommandKind as K;
    match phase {
        Phase::Booting => &[
            K::CheckPassphrase,
            K::SuggestNames,
            K::Answer,
            K::Repair,
            K::SaveLog,
            K::TryMars,
            K::Restart,
            K::PowerOff,
        ],
        Phase::Scanning => &[
            K::Rescan,
            K::Plan,
            K::CheckShrink,
            K::CheckPassphrase,
            K::SuggestNames,
            K::Answer,
            K::Repair,
            K::SaveLog,
            K::TryMars,
            K::Restart,
            K::PowerOff,
        ],
        Phase::Reviewing => &[
            K::Rescan,
            K::Plan,
            K::CheckShrink,
            K::Confirm,
            K::CheckPassphrase,
            K::SuggestNames,
            K::Answer,
            K::Cancel,
            K::SaveLog,
            K::TryMars,
            K::Restart,
            K::PowerOff,
        ],
        Phase::Committing => &[K::CheckPassphrase, K::SuggestNames, K::Answer, K::SaveLog],
        Phase::Asking => &[
            K::CheckPassphrase,
            K::SuggestNames,
            K::Answer,
            K::Finish,
            K::Cancel,
            K::SaveLog,
        ],
        Phase::Writing => &[K::Cancel, K::SaveLog],
        Phase::Applying | Phase::Checking | Phase::FirmwareEntry | Phase::Finalizing => {
            &[K::SaveLog]
        }
        Phase::Done => &[K::SaveLog, K::Restart, K::PowerOff],
        Phase::Failed => &[
            K::CheckPassphrase,
            K::SuggestNames,
            K::Answer,
            K::Retry,
            K::Cancel,
            K::SaveLog,
            K::Restart,
            K::PowerOff,
        ],
        Phase::Unfinished => &[
            K::Unfinished,
            K::Repair,
            K::SaveLog,
            K::Restart,
            K::PowerOff,
        ],
        Phase::Repairing => &[K::Repair, K::SaveLog, K::Restart, K::PowerOff],
    }
}

#[test]
fn every_command_is_taken_or_refused_as_wrong_state_in_every_phase() {
    for phase in Phase::ALL {
        for kind in ALL_KINDS {
            let mut driver = in_phase(phase);
            let effects = driver.send(sample(kind));
            let wrong_state = refusal(&effects) == Some(RequestRefusal::WrongState);
            let expected = accepted_in(phase).contains(&kind);
            assert_eq!(!wrong_state, expected, "{kind:?} in {phase:?}");
            if wrong_state {
                assert_eq!(
                    driver.phase(),
                    phase,
                    "{kind:?} in {phase:?} changed the phase"
                );
                assert!(
                    jobs(&effects).is_empty(),
                    "{kind:?} in {phase:?} started work"
                );
            }
        }
    }
}

#[test]
fn the_recovery_key_can_be_marked_saved_only_once_shown() {
    let mut driver = Driver::asking(true).answered();
    assert_eq!(
        refusal(&driver.send(Command::RecoveryKeySaved)),
        Some(RequestRefusal::WrongState)
    );
    driver.send(passphrase(keys::STRONG));
    driver.steps_pass(&[Step::Format]);
    let run = driver.run();
    driver.event(Event::RecoveryKey {
        run,
        key: Secret::new("key".to_owned()),
    });
    assert!(replied_ok(&driver.send(Command::RecoveryKeySaved)));
}

#[test]
fn everything_waits_while_a_rollback_runs() {
    let mut driver = Driver::asking(false);
    driver.send(Command::Cancel);
    for kind in ALL_KINDS {
        let effects = driver.send(sample(kind));
        assert_eq!(refusal(&effects), Some(RequestRefusal::Busy), "{kind:?}");
    }
}
