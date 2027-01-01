use mars_install_proto::AnswerKind;
use mars_install_proto::AnswerProblem;
use mars_install_proto::AnswerStatus;
use mars_install_proto::ErrorAction;
use mars_install_proto::Need;
use mars_install_proto::StepStatus;

use super::*;
use crate::state::effect::KeyChange;

pub(super) const STRONG: &str = "violet anchor drifts under copper lanterns";
const STRONGER: &str = "seven quiet herons fold maps beside the kiln";

enum Change {
    Enrol(String),
    Replace(String, String),
}

fn key_changes(effects: &[Effect]) -> Vec<Change> {
    jobs(effects)
        .into_iter()
        .filter_map(|job| match job {
            Job::Keys { change, .. } => Some(match change {
                KeyChange::Enrol { passphrase } => Change::Enrol(passphrase.expose().to_owned()),
                KeyChange::Replace { old, new } => {
                    Change::Replace(old.expose().to_owned(), new.expose().to_owned())
                }
            }),
            _ => None,
        })
        .collect()
}

fn enrolled(effects: &[Effect]) -> Option<String> {
    match key_changes(effects).as_slice() {
        [Change::Enrol(passphrase)] => Some(passphrase.clone()),
        _ => None,
    }
}

fn replaced(effects: &[Effect]) -> Option<(String, String)> {
    match key_changes(effects).as_slice() {
        [Change::Replace(old, new)] => Some((old.clone(), new.clone())),
        _ => None,
    }
}

fn show_key(driver: &mut Driver) {
    let run = driver.run();
    let effects = driver.event(Event::RecoveryKey {
        run,
        key: Secret::new("recovery".to_owned()),
    });
    assert!(matches!(effects.as_slice(), [Effect::ShowRecoveryKey(_)]));
}

#[test]
fn keys_wait_for_the_formatted_disk() {
    let mut driver = Driver::asking(true).answered();
    assert!(key_changes(&driver.send(passphrase(STRONG))).is_empty());
    let effects = driver.steps_pass(&[Step::Format]);
    assert_eq!(enrolled(&effects).as_deref(), Some(STRONG));
}

#[test]
fn a_passphrase_given_after_formatting_is_enrolled_at_once() {
    let mut driver = Driver::asking(true).answered();
    driver.steps_pass(&[Step::Format]);
    let effects = driver.send(passphrase(STRONG));
    assert_eq!(enrolled(&effects).as_deref(), Some(STRONG));
}

#[test]
fn keys_wait_for_the_keyboard_to_be_known() {
    let mut driver = Driver::asking(true);
    driver.steps_pass(&[Step::Format]);
    let keyboard = needed_answers().into_iter().next().unwrap();
    driver.send(Command::Answer(keyboard));
    assert!(key_changes(&driver.send(passphrase(STRONG))).is_empty());
    assert_eq!(
        driver.install.view().answers[&AnswerKind::DiskPassphrase],
        AnswerStatus::Checking
    );
    let effects = driver.event(Event::KeymapRead {
        keymap: "us".to_owned(),
        typable: Some(TypableSet::printable_ascii()),
    });
    assert_eq!(enrolled(&effects).as_deref(), Some(STRONG));
}

#[test]
fn a_changed_passphrase_replaces_the_enrolled_one_after_the_running_change() {
    let mut driver = Driver::asking(true).answered();
    driver.steps_pass(&[Step::Format]);
    driver.send(passphrase(STRONG));
    assert!(key_changes(&driver.send(passphrase(STRONGER))).is_empty());
    let effects = driver.steps_pass(&[Step::Keys]);
    assert_eq!(
        replaced(&effects),
        Some((STRONG.to_owned(), STRONGER.to_owned()))
    );
    let effects = driver.steps_pass(&[Step::Keys]);
    assert!(key_changes(&effects).is_empty());
    assert!(key_changes(&driver.send(passphrase(STRONGER))).is_empty());
}

#[test]
fn a_weak_passphrase_is_refused_unless_accepted() {
    let mut driver = Driver::asking(true).answered();
    let refused = refusal(&driver.send(passphrase("password")));
    let Some(RequestRefusal::AnswerRejected { problems }) = refused else {
        panic!("weak passphrase accepted: {refused:?}")
    };
    assert!(problems.contains(&AnswerProblem::Weak));
    let effects = driver.send(Command::Answer(Answer::DiskPassphrase {
        value: Secret::new("password".to_owned()),
        repeat: Secret::new("password".to_owned()),
        accept_weak: true,
        accept_untypable: false,
    }));
    assert!(replied_ok(&effects));
}

#[test]
fn a_mistyped_repeat_is_refused() {
    let mut driver = Driver::asking(true).answered();
    let effects = driver.send(Command::Answer(Answer::DiskPassphrase {
        value: Secret::new(STRONG.to_owned()),
        repeat: Secret::new(STRONGER.to_owned()),
        accept_weak: false,
        accept_untypable: false,
    }));
    let Some(RequestRefusal::AnswerRejected { problems }) = refusal(&effects) else {
        panic!("a mismatch was accepted")
    };
    assert!(problems.contains(&AnswerProblem::Mismatch));
}

#[test]
fn finish_waits_until_the_recovery_key_is_saved() {
    let mut driver = Driver::asking(true).answered();
    driver.send(passphrase(STRONG));
    driver.steps_pass(&[Step::Format]);
    let refused = refusal(&driver.send(Command::Finish));
    assert_eq!(
        refused,
        Some(RequestRefusal::AnswersMissing {
            needs: vec![Need::RecoveryKeySaved]
        })
    );
    show_key(&mut driver);
    assert!(replied_ok(&driver.send(Command::RecoveryKeySaved)));
    assert!(replied_ok(&driver.send(Command::Finish)));
    assert_eq!(driver.phase(), Phase::Writing);
}

#[test]
fn applying_waits_for_both_the_copy_and_the_keys() {
    let mut driver = Driver::asking(true).answered();
    driver.send(passphrase(STRONG));
    driver.steps_pass(&[Step::Format]);
    driver.step(Step::Keys, StepNews::Started);
    show_key(&mut driver);
    driver.send(Command::RecoveryKeySaved);
    driver.send(Command::Finish);
    let effects = driver.steps_pass(&[Step::WriteImage]);
    assert!(jobs(&effects).is_empty());
    assert_eq!(driver.phase(), Phase::Writing);
    let effects = driver.step(Step::Keys, StepNews::Done);
    assert!(matches!(jobs(&effects).as_slice(), [Job::Finish { .. }]));
    assert_eq!(driver.phase(), Phase::Applying);
}

#[test]
fn a_disk_track_retry_enrols_the_keys_again() {
    let mut driver = Driver::asking(true).answered();
    driver.send(passphrase(STRONG));
    driver.steps_pass(&[Step::Format]);
    driver.step(Step::WriteImage, StepNews::Started);
    driver.step(Step::WriteImage, StepNews::Failed(tool_error()));
    driver.send(Command::Retry);
    let effects = driver.steps_pass(&[Step::Format]);
    assert_eq!(enrolled(&effects).as_deref(), Some(STRONG));
}

#[test]
fn a_failed_key_change_keeps_the_copy_and_a_retry_enrols_again() {
    let mut driver = Driver::asking(true).answered();
    driver.send(passphrase(STRONG));
    driver.steps_pass(&[Step::Format]);
    driver.step(Step::WriteImage, StepNews::Started);
    driver.step(Step::Keys, StepNews::Started);
    let effects = driver.step(Step::Keys, StepNews::Failed(tool_error()));
    assert!(
        !effects
            .iter()
            .any(|effect| matches!(effect, Effect::Stop(_)))
    );
    assert_eq!(driver.phase(), Phase::Failed);
    let failure = driver.install.view().failure.unwrap();
    assert_eq!(failure.step, Some(Step::Keys));
    assert_eq!(
        failure.actions,
        [
            ErrorAction::Retry,
            ErrorAction::Cancel,
            ErrorAction::SaveLog
        ]
    );
    driver.step(Step::WriteImage, StepNews::Done);
    assert_eq!(
        driver.install.view().steps[&Step::WriteImage],
        StepStatus::Done
    );
    let effects = driver.send(Command::Retry);
    assert!(replied_ok(&effects));
    assert_eq!(enrolled(&effects).as_deref(), Some(STRONG));
    assert_eq!(driver.phase(), Phase::Asking);
    assert_eq!(driver.install.view().failure, None);
}

#[test]
fn cancelling_after_a_failed_key_change_rolls_back() {
    let mut driver = Driver::asking(true).answered();
    driver.send(passphrase(STRONG));
    driver.steps_pass(&[Step::Format]);
    driver.step(Step::Keys, StepNews::Started);
    driver.step(Step::Keys, StepNews::Failed(tool_error()));
    let effects = driver.send(Command::Cancel);
    assert!(matches!(jobs(&effects).as_slice(), [Job::RollBack { .. }]));
}

#[test]
fn a_keyboard_read_during_a_rollback_enrols_no_key() {
    let mut driver = Driver::asking(true);
    driver.steps_pass(&[Step::Format]);
    let keyboard = needed_answers().into_iter().next().unwrap();
    driver.send(Command::Answer(keyboard));
    driver.send(passphrase(STRONG));
    driver.send(Command::Cancel);
    let effects = driver.event(Event::KeymapRead {
        keymap: "us".to_owned(),
        typable: Some(TypableSet::printable_ascii()),
    });
    assert!(key_changes(&effects).is_empty());
}

#[test]
fn a_recovery_key_arriving_after_a_failure_is_not_shown() {
    let mut driver = Driver::asking(true).answered();
    driver.send(passphrase(STRONG));
    driver.steps_pass(&[Step::Format]);
    let run = driver.run();
    driver.step(Step::WriteImage, StepNews::Started);
    driver.step(Step::WriteImage, StepNews::Failed(tool_error()));
    let effects = driver.event(Event::RecoveryKey {
        run,
        key: Secret::new("late".to_owned()),
    });
    assert!(effects.is_empty());
    assert!(driver.install.unsaved_recovery_key().is_none());
    let late_step = driver.event(Event::Step {
        run,
        step: Step::Keys,
        news: StepNews::Done,
    });
    assert!(late_step.is_empty());
}

#[test]
fn the_disk_passphrase_can_be_the_login_password() {
    let mut driver = Driver::asking(true).answered();
    let effects = driver.send(Command::Answer(Answer::DiskPassphraseSameAsLogin {
        accept_weak: true,
    }));
    assert!(replied_ok(&effects));
    assert!(driver.install.view().passphrase_same_as_login);
    assert_eq!(
        driver.install.view().answers[&AnswerKind::DiskPassphrase],
        AnswerStatus::Valid
    );
    let effects = driver.steps_pass(&[Step::Format]);
    assert_eq!(enrolled(&effects).as_deref(), Some("hunter2"));
}

#[test]
fn the_login_password_cannot_be_the_disk_passphrase_before_the_user_is_known() {
    let mut driver = Driver::asking(true);
    let keyboard = needed_answers().into_iter().next().unwrap();
    driver.send(Command::Answer(keyboard));
    driver.event(Event::KeymapRead {
        keymap: "us".to_owned(),
        typable: Some(TypableSet::printable_ascii()),
    });
    driver.send(Command::Answer(Answer::DiskPassphraseSameAsLogin {
        accept_weak: true,
    }));
    assert_eq!(
        driver.install.view().answers[&AnswerKind::DiskPassphrase],
        AnswerStatus::Invalid {
            problems: vec![AnswerProblem::UserFirst]
        }
    );
}
