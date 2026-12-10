use mars_install_proto::AnswerKind;
use mars_install_proto::AnswerProblem;
use mars_install_proto::BusyKind;
use mars_install_proto::EngineMsg;
use mars_install_proto::RepairAction;
use mars_install_proto::StrengthFeedback;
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
        CommandKind::CheckPassphrase => Command::CheckPassphrase(PassphraseCheck::Typed(
            Secret::new("violet anchor".to_owned()),
        )),
        CommandKind::SuggestNames => Command::SuggestNames("Alice Example".to_owned()),
        CommandKind::Answer => Command::Answer(Answer::Wifi {
            copy_profile: false,
        }),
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
    driver.work_ends();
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
            driver.work_ends();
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

#[test]
fn the_machine_stays_on_while_the_copy_runs_after_a_failed_key_change() {
    let mut driver = Driver::asking(true).answered();
    driver.send(passphrase(keys::STRONG));
    driver.steps_pass(&[Step::Format]);
    driver.step(Step::WriteImage, StepNews::Started);
    driver.step(Step::Keys, StepNews::Started);
    driver.step(Step::Keys, StepNews::Failed(tool_error()));
    assert_eq!(driver.phase(), Phase::Failed);
    for leave in [Command::Restart, Command::PowerOff] {
        let effects = driver.send(leave);
        assert_eq!(refusal(&effects), Some(RequestRefusal::Busy));
        assert!(jobs(&effects).is_empty());
    }
    driver.work_ends();
    let effects = driver.send(Command::Restart);
    assert!(matches!(jobs(&effects).as_slice(), [Job::Power { .. }]));
}

#[test]
fn restart_is_taken_once_the_install_is_done_before_its_job_has_ended() {
    let mut driver = in_phase(Phase::Finalizing);
    driver.step(Step::Finalize, StepNews::Done);
    assert_eq!(driver.phase(), Phase::Done);
    assert!(driver.install.work_jobs > 0);
    let effects = driver.send(Command::Restart);
    assert!(matches!(
        jobs(&effects).as_slice(),
        [Job::Power {
            action: crate::state::PowerAction::Restart,
            ..
        }]
    ));
}

#[test]
fn one_log_save_at_a_time_and_no_power_action_during_it() {
    let mut driver = Driver::scanning();
    let effects = driver.send(Command::SaveLog("/dev/sdb1".to_owned()));
    assert!(matches!(jobs(&effects).as_slice(), [Job::SaveLog { .. }]));
    let saver = driver.requester();
    assert_eq!(driver.install.view().busy, Some(BusyKind::SaveLog));
    for again in [
        Command::SaveLog("/dev/sdb1".to_owned()),
        Command::Restart,
        Command::PowerOff,
    ] {
        assert_eq!(refusal(&driver.send(again)), Some(RequestRefusal::Busy));
    }
    let effects = driver.event(Event::LogSaved {
        requester: saver,
        result: Ok(()),
    });
    assert!(replied_ok(&effects));
    assert_ne!(driver.install.view().busy, Some(BusyKind::SaveLog));
    let effects = driver.send(Command::SaveLog("/dev/sdb1".to_owned()));
    assert!(matches!(jobs(&effects).as_slice(), [Job::SaveLog { .. }]));
}

#[test]
fn trying_mars_holds_every_request_and_forgets_the_secrets_once_it_worked() {
    let mut driver = Driver::scanning();
    for answer in needed_answers() {
        driver.send(Command::Answer(answer));
    }
    let effects = driver.send(Command::TryMars);
    assert!(matches!(jobs(&effects).as_slice(), [Job::TryMars { .. }]));
    let trier = driver.requester();
    assert_eq!(driver.install.view().busy, Some(BusyKind::TryMars));
    assert_eq!(
        refusal(&driver.send(Command::TryMars)),
        Some(RequestRefusal::Busy)
    );
    driver.event(Event::TriedMars {
        requester: trier,
        result: Err(tool_error()),
    });
    assert_eq!(driver.install.view().busy, None);
    assert!(
        driver
            .install
            .view()
            .answers
            .contains_key(&AnswerKind::User)
    );
    driver.send(Command::TryMars);
    let trier = driver.requester();
    driver.event(Event::TriedMars {
        requester: trier,
        result: Ok(()),
    });
    let view = driver.install.view();
    assert!(!view.answers.contains_key(&AnswerKind::User));
    assert_eq!(view.answer_values.user.unwrap().name, "alice");
}

#[test]
fn a_finished_install_keeps_no_secret() {
    let driver = in_phase(Phase::Done);
    assert!(driver.install.answers.final_answers().is_none());
    assert!(
        driver
            .install
            .work
            .as_ref()
            .is_some_and(|work| work.keys.enrolled.is_none())
    );
    assert_eq!(
        driver.install.view().answer_values.hostname.as_deref(),
        Some("alice-laptop")
    );
}

#[test]
fn a_same_as_login_check_needs_the_account_first() {
    let mut driver = Driver::scanning();
    let check = Command::CheckPassphrase(PassphraseCheck::SameAsLogin);
    assert_eq!(
        refusal(&driver.send(check)),
        Some(RequestRefusal::AnswerRejected {
            problems: vec![AnswerProblem::UserFirst]
        })
    );
    for answer in needed_answers() {
        driver.send(Command::Answer(answer));
    }
    let effects = driver.send(Command::CheckPassphrase(PassphraseCheck::SameAsLogin));
    let strength = effects.iter().find_map(|effect| match effect {
        Effect::Send {
            msg: EngineMsg::PassphraseStrength { strength, .. },
            ..
        } => Some(strength.clone()),
        _ => None,
    });
    let strength = strength.unwrap();
    assert!(strength.weak);
    assert!(!strength.feedback.contains(&StrengthFeedback::SameAsLogin));
}
