use mars_install_proto::AnswerKind;
use mars_install_proto::AnswerProblem;
use mars_install_proto::DiskEffect;
use mars_install_proto::EngineMsg;
use mars_install_proto::ErrorAction;
use mars_install_proto::Failure;
use mars_install_proto::Need;
use mars_install_proto::Progress;
use mars_install_proto::StepStatus;
use mars_install_proto::UnfinishedAction;
use mars_install_proto::UnfinishedStage;

use super::*;
use crate::state::effect::Audience;
use crate::state::effect::JobGroup;

fn tool_failed(disk_effect: DiskEffect) -> StepNews {
    StepNews::Failed(StepError {
        disk_effect,
        ..tool_error()
    })
}

fn failure_of(driver: &Driver) -> Failure {
    driver
        .install
        .view()
        .failure
        .expect("a failure in the state")
}

#[test]
fn the_copy_starts_once_the_disk_is_partitioned_and_questions_run_beside_it() {
    let mut driver = Driver::committing(false);
    let effects = driver.steps_pass(&[Step::Preflight]);
    assert!(jobs(&effects).is_empty());
    assert_eq!(driver.phase(), Phase::Committing);
    let effects = driver.steps_pass(&[Step::Partition]);
    assert_eq!(driver.phase(), Phase::Asking);
    assert!(matches!(
        jobs(&effects).as_slice(),
        [Job::WriteImage { .. }]
    ));
    assert!(replied_ok(&driver.send(Command::Answer(Answer::Wifi {
        copy_profile: false,
    }))));
}

#[test]
fn copying_wifi_answers_once_the_connected_network_is_read() {
    let mut driver = Driver::asking(false);
    let effects = driver.send(Command::Answer(Answer::Wifi { copy_profile: true }));
    assert!(refusal(&effects).is_none() && !replied_ok(&effects));
    let started = jobs(&effects);
    let [Job::ReadWifi { requester, asked }] = started.as_slice() else {
        panic!("a wifi read")
    };
    let (requester, asked) = (*requester, *asked);
    let effects = driver.event(Event::WifiRead {
        requester,
        asked,
        connected: None,
    });
    assert_eq!(
        refusal(&effects),
        Some(RequestRefusal::AnswerRejected {
            problems: vec![AnswerProblem::NotConnected]
        })
    );
    assert_eq!(driver.install.view().answer_values.wifi_ssid, None);
    let effects = driver.event(Event::WifiRead {
        requester,
        asked,
        connected: Some("Home".to_owned()),
    });
    assert!(replied_ok(&effects));
    assert_eq!(
        driver.install.view().answer_values.wifi_ssid.as_deref(),
        Some("Home")
    );
}

#[test]
fn finish_before_the_copy_is_done_waits_in_writing() {
    let mut driver = Driver::writing();
    assert_eq!(driver.phase(), Phase::Writing);
    assert!(driver.install.view().finish_pressed);
    driver.steps_pass(&[Step::Format]);
    driver.step(Step::WriteImage, StepNews::Started);
    let half = Progress { done: 1, total: 2 };
    driver.step(Step::WriteImage, StepNews::Progress(half));
    assert_eq!(
        driver.install.view().steps[&Step::WriteImage],
        StepStatus::Running {
            progress: Some(half)
        }
    );
    let effects = driver.step(Step::WriteImage, StepNews::Done);
    assert_eq!(driver.phase(), Phase::Applying);
    assert!(matches!(jobs(&effects).as_slice(), [Job::Finish { .. }]));
}

#[test]
fn a_copy_done_before_finish_waits_for_finish() {
    let mut driver = Driver::asking(false).answered();
    let effects = driver.steps_pass(&[Step::Format, Step::WriteImage]);
    assert!(jobs(&effects).is_empty());
    assert_eq!(driver.phase(), Phase::Asking);
    let effects = driver.send(Command::Finish);
    assert_eq!(driver.phase(), Phase::Applying);
    assert!(matches!(jobs(&effects).as_slice(), [Job::Finish { .. }]));
}

#[test]
fn finish_is_refused_with_what_is_still_needed() {
    let mut driver = Driver::asking(false);
    let refused = refusal(&driver.send(Command::Finish));
    let Some(RequestRefusal::AnswersMissing { needs }) = refused else {
        panic!("answers missing, got {refused:?}")
    };
    assert_eq!(needs.len(), 5);
    assert!(needs.contains(&Need::Answer {
        kind: AnswerKind::Hostname
    }));
    assert_eq!(driver.phase(), Phase::Asking);
}

#[test]
fn the_finish_track_walks_through_its_phases_to_done() {
    let mut driver = Driver::applying();
    driver.steps_pass(&[Step::ApplyAnswers, Step::MachinePackages]);
    assert_eq!(driver.phase(), Phase::Applying);
    driver.steps_pass(&[Step::BootSetup, Step::Checks]);
    driver.step(Step::FirmwareEntry, StepNews::Started);
    assert_eq!(driver.phase(), Phase::FirmwareEntry);
    driver.step(Step::FirmwareEntry, StepNews::Done);
    driver.steps_pass(&[Step::Finalize]);
    assert_eq!(driver.phase(), Phase::Done);
    let DiskEffect::ChangedSafely { changes } = driver.install.view().disk_effect else {
        panic!("a done install changed the disk")
    };
    assert_eq!(changes.len(), 3);
}

#[test]
fn the_shrink_is_the_critical_section() {
    let mut driver = Driver::reviewing(true);
    let shrink = driver.install.survey.plan.as_mut().unwrap();
    shrink.kind = PlanKind::Shrink {
        partition: 3,
        keeps_bytes: 1 << 40,
    };
    driver.send(Command::Confirm(right_confirmation()));
    assert_eq!(
        driver.install.view().steps[&Step::Shrink],
        StepStatus::Pending
    );
    driver.steps_pass(&[Step::Preflight]);
    assert!(!driver.install.view().critical);
    assert_eq!(driver.install.view().disk_effect, DiskEffect::Untouched);
    driver.step(Step::Shrink, StepNews::Started);
    let view = driver.install.view();
    assert!(view.critical && !view.can_cancel);
    assert!(matches!(view.disk_effect, DiskEffect::Unfinished { .. }));
    driver.step(Step::Shrink, StepNews::Done);
    assert!(!driver.install.view().critical);
}

#[test]
fn a_whole_disk_install_skips_the_shrink_and_an_unencrypted_one_skips_the_keys() {
    let driver = Driver::committing(false);
    let steps = driver.install.view().steps;
    assert_eq!(steps[&Step::Shrink], StepStatus::Skipped);
    assert_eq!(steps[&Step::Keys], StepStatus::Skipped);
    assert_eq!(steps[&Step::Partition], StepStatus::Pending);
}

#[test]
fn a_failed_copy_mid_questions_offers_retry_and_cancel() {
    let mut driver = Driver::asking(false).answered();
    driver.steps_pass(&[Step::Format]);
    driver.step(Step::WriteImage, StepNews::Started);
    let effects = driver.step(Step::WriteImage, tool_failed(DiskEffect::Untouched));
    assert_eq!(driver.phase(), Phase::Failed);
    assert!(matches!(
        effects.first(),
        Some(Effect::Stop(JobGroup::InstallWork))
    ));
    let failure = failure_of(&driver);
    assert_eq!(failure.step, Some(Step::WriteImage));
    assert_eq!(
        failure.actions,
        [
            ErrorAction::Retry,
            ErrorAction::Cancel,
            ErrorAction::SaveLog
        ]
    );

    let old_run = driver.run();
    let effects = driver.send(Command::Retry);
    assert!(replied_ok(&effects));
    assert!(matches!(
        jobs(&effects).as_slice(),
        [Job::WriteImage { .. }]
    ));
    assert_eq!(driver.phase(), Phase::Asking);
    assert_eq!(driver.install.view().failure, None);
    assert_eq!(
        driver.install.view().steps[&Step::Format],
        StepStatus::Pending
    );
    driver.event(Event::Step {
        run: old_run,
        step: Step::Format,
        news: StepNews::Done,
    });
    assert_eq!(
        driver.install.view().steps[&Step::Format],
        StepStatus::Pending
    );
}

#[test]
fn a_commit_failure_can_only_be_left_and_leaving_forgets_the_install() {
    let mut driver = Driver::committing(false);
    driver.step(Step::Preflight, StepNews::Started);
    driver.step(Step::Preflight, tool_failed(DiskEffect::Untouched));
    let failure = failure_of(&driver);
    assert_eq!(failure.actions, [ErrorAction::Cancel, ErrorAction::SaveLog]);
    assert_eq!(
        refusal(&driver.send(Command::Retry)),
        Some(RequestRefusal::WrongState)
    );
    let effects = driver.send(Command::Cancel);
    assert!(replied_ok(&effects));
    assert!(matches!(
        jobs(&effects).as_slice(),
        [Job::ForgetInstall { .. }, Job::Scan { .. }]
    ));
    assert_eq!(driver.phase(), Phase::Scanning);
    assert_eq!(driver.install.view().failure, None);
}

#[test]
fn a_failure_after_finish_retries_from_the_failed_step() {
    let mut driver = Driver::applying();
    driver.steps_pass(&[Step::ApplyAnswers, Step::MachinePackages]);
    driver.step(Step::BootSetup, StepNews::Started);
    driver.step(Step::BootSetup, tool_failed(DiskEffect::Untouched));
    assert_eq!(
        failure_of(&driver).actions,
        [ErrorAction::Retry, ErrorAction::SaveLog]
    );
    assert_eq!(
        refusal(&driver.send(Command::Cancel)),
        Some(RequestRefusal::WrongState)
    );
    let effects = driver.send(Command::Retry);
    let started = jobs(&effects);
    let [Job::Finish { from, .. }] = started.as_slice() else {
        panic!("the finish track starts again")
    };
    assert_eq!(from.step(), Step::BootSetup);
    let steps = driver.install.view().steps;
    assert_eq!(steps[&Step::MachinePackages], StepStatus::Done);
    assert_eq!(steps[&Step::BootSetup], StepStatus::Pending);
}

#[test]
fn cancel_while_asking_stops_the_copy_and_rolls_back() {
    let mut driver = Driver::asking(false);
    let effects = driver.send(Command::Cancel);
    assert!(matches!(
        effects.first(),
        Some(Effect::Stop(JobGroup::InstallWork))
    ));
    assert!(matches!(jobs(&effects).as_slice(), [Job::RollBack { .. }]));
    assert!(!replied_ok(&effects));
    assert!(!driver.install.view().can_cancel);
    let requester = driver.requester();
    let effects = driver.event(Event::RolledBack {
        requester,
        result: Ok(DiskEffect::RolledBack),
    });
    assert!(replied_ok(&effects));
    assert_eq!(driver.phase(), Phase::Scanning);
    let view = driver.install.view();
    assert_eq!(view.disk_effect, DiskEffect::RolledBack);
    assert!(view.steps.is_empty() && view.plan_id.is_none());
}

#[test]
fn a_copy_that_ended_just_before_cancel_starts_nothing_during_the_rollback() {
    let mut driver = Driver::writing();
    driver.steps_pass(&[Step::Format]);
    driver.step(Step::WriteImage, StepNews::Started);
    let run = driver.run();
    driver.send(Command::Cancel);
    let effects = driver.event(Event::Step {
        run,
        step: Step::WriteImage,
        news: StepNews::Done,
    });
    assert!(jobs(&effects).is_empty());
    assert_eq!(driver.phase(), Phase::Writing);
}

#[test]
fn a_failed_rollback_is_a_failure_that_only_saves_the_log() {
    let mut driver = Driver::asking(false);
    driver.send(Command::Cancel);
    let requester = driver.requester();
    let effects = driver.event(Event::RolledBack {
        requester,
        result: Err(StepError {
            disk_effect: DiskEffect::unfinished(vec![UnfinishedAction::InstallAgain]),
            ..tool_error()
        }),
    });
    assert_eq!(driver.phase(), Phase::Failed);
    assert_eq!(failure_of(&driver).actions, [ErrorAction::SaveLog]);
    assert!(matches!(
        refusal(&effects),
        Some(RequestRefusal::StepFailed { .. })
    ));
}

#[test]
fn a_failed_boot_scan_can_be_retried() {
    let mut driver = Driver::booting();
    driver.event(Event::Scanned {
        requester: None,
        result: Err(tool_error()),
    });
    assert_eq!(
        failure_of(&driver).actions,
        [ErrorAction::Retry, ErrorAction::SaveLog]
    );
    let effects = driver.send(Command::Retry);
    assert!(matches!(jobs(&effects).as_slice(), [Job::Scan { .. }]));
    assert_eq!(driver.phase(), Phase::Booting);
}

#[test]
fn an_unfinished_install_offers_only_its_own_actions() {
    let found = UnfinishedInstall {
        disk: DiskId("serial-A".to_owned()),
        model: "Example SSD".to_owned(),
        stage: UnfinishedStage::Complete,
        offers: vec![UnfinishedAction::Finish, UnfinishedAction::Leave],
    };
    let mut driver = Driver::starting_with(Some(found)).scanned_with(machine(Vec::new()));
    assert_eq!(driver.phase(), Phase::Unfinished);
    assert_eq!(
        refusal(&driver.send(Command::Unfinished(UnfinishedAction::Remove))),
        Some(RequestRefusal::NotOffered)
    );
    let effects = driver.send(Command::Unfinished(UnfinishedAction::Finish));
    assert!(matches!(
        jobs(&effects).as_slice(),
        [Job::Unfinished { .. }]
    ));
    let requester = driver.requester();
    driver.event(Event::UnfinishedResolved {
        requester,
        action: UnfinishedAction::Finish,
        result: Ok(DiskEffect::ChangedSafely {
            changes: Vec::new(),
        }),
    });
    assert_eq!(driver.phase(), Phase::Done);
}

#[test]
fn leaving_an_unfinished_install_goes_to_the_disk_screen() {
    let found = UnfinishedInstall {
        disk: DiskId("serial-A".to_owned()),
        model: "Example SSD".to_owned(),
        stage: UnfinishedStage::NothingChanged,
        offers: vec![UnfinishedAction::Leave],
    };
    let mut driver = Driver::starting_with(Some(found)).scanned_with(machine(Vec::new()));
    assert!(replied_ok(
        &driver.send(Command::Unfinished(UnfinishedAction::Leave))
    ));
    assert_eq!(driver.phase(), Phase::Scanning);
    assert!(
        driver
            .install
            .facts()
            .iter()
            .all(|fact| !matches!(fact, EngineMsg::Unfinished { .. }))
    );
}

#[test]
fn a_record_left_by_a_shrink_is_forgotten_before_the_disk_screen() {
    let cases = [
        (UnfinishedStage::ShrunkOnly, UnfinishedAction::InstallAgain),
        (UnfinishedStage::ShrunkOnly, UnfinishedAction::Leave),
        (UnfinishedStage::ShrinkInterrupted, UnfinishedAction::Leave),
        (UnfinishedStage::UnreadableRecord, UnfinishedAction::Forget),
        (UnfinishedStage::UnreadableRecord, UnfinishedAction::Leave),
    ];
    for (stage, action) in cases {
        let found = UnfinishedInstall {
            disk: DiskId("serial-A".to_owned()),
            model: "Example SSD".to_owned(),
            stage,
            offers: vec![action],
        };
        let mut driver = Driver::starting_with(Some(found)).scanned_with(machine(Vec::new()));
        let effects = driver.send(Command::Unfinished(action));
        assert!(
            matches!(jobs(&effects).as_slice(), [Job::Unfinished { action: asked, .. }] if *asked == action),
            "{stage:?} {action:?}"
        );
        assert!(!replied_ok(&effects));
        assert_eq!(
            refusal(&driver.send(Command::Rescan)),
            Some(RequestRefusal::Busy)
        );
        let requester = driver.requester();
        let effects = driver.event(Event::UnfinishedResolved {
            requester,
            action,
            result: Ok(DiskEffect::Untouched),
        });
        assert!(replied_ok(&effects), "{stage:?} {action:?}");
        assert_eq!(driver.phase(), Phase::Scanning, "{stage:?} {action:?}");
        assert_eq!(driver.install.unfinished, None);
    }
}

#[test]
fn a_record_that_cannot_be_forgotten_stays_offered() {
    let found = UnfinishedInstall {
        disk: DiskId("serial-A".to_owned()),
        model: "Example SSD".to_owned(),
        stage: UnfinishedStage::UnreadableRecord,
        offers: vec![UnfinishedAction::Forget, UnfinishedAction::Leave],
    };
    let mut driver = Driver::starting_with(Some(found)).scanned_with(machine(Vec::new()));
    driver.send(Command::Unfinished(UnfinishedAction::Forget));
    let requester = driver.requester();
    let effects = driver.event(Event::UnfinishedResolved {
        requester,
        action: UnfinishedAction::Forget,
        result: Err(tool_error()),
    });
    assert!(matches!(
        refusal(&effects),
        Some(RequestRefusal::StepFailed { .. })
    ));
    assert_eq!(driver.phase(), Phase::Unfinished);
    assert!(driver.install.unfinished.is_some());
}

#[test]
fn the_passphrase_meter_answers_only_who_asked() {
    let mut driver = Driver::scanning();
    let check = PassphraseCheck::Typed(Secret::new("password".to_owned()));
    let effects = driver.send(Command::CheckPassphrase(check));
    let sent = effects.iter().find_map(|effect| match effect {
        Effect::Send {
            to,
            msg: EngineMsg::PassphraseStrength { id, strength },
        } => Some((*to, *id, strength.weak)),
        _ => None,
    });
    assert_eq!(sent, Some((Audience::One(ALICE), driver.requests, true)));
}

#[test]
fn a_rejected_answer_says_why() {
    let mut driver = Driver::scanning();
    let effects = driver.send(Command::Answer(Answer::Hostname {
        name: "alice_laptop".to_owned(),
    }));
    assert_eq!(
        refusal(&effects),
        Some(RequestRefusal::AnswerRejected {
            problems: vec![AnswerProblem::BadCharacter]
        })
    );
}

#[test]
fn finish_waits_while_a_new_keyboard_is_still_loading() {
    let mut driver = Driver::asking(false).answered();
    let effects = driver.send(Command::Answer(Answer::Keyboard {
        layout: "de".to_owned(),
        variant: String::new(),
        keymap: "de".to_owned(),
    }));
    assert!(matches!(
        jobs(&effects).as_slice(),
        [Job::LoadKeymap { .. }]
    ));
    assert!(matches!(
        refusal(&driver.send(Command::Finish)),
        Some(RequestRefusal::AnswersMissing { .. })
    ));
    assert_eq!(driver.phase(), Phase::Asking);
    driver.event(Event::KeymapRead {
        keymap: "de".to_owned(),
        typable: Some(TypableSet::printable_ascii()),
    });
    assert!(replied_ok(&driver.send(Command::Finish)));
    let effects = driver.steps_pass(&[Step::Format, Step::WriteImage]);
    assert!(matches!(jobs(&effects).as_slice(), [Job::Finish { .. }]));
    assert_eq!(driver.phase(), Phase::Applying);
}

#[test]
fn a_failed_remove_stays_on_the_unfinished_install_and_says_why() {
    let found = UnfinishedInstall {
        disk: DiskId("serial-A".to_owned()),
        model: "Example SSD".to_owned(),
        stage: UnfinishedStage::Partial,
        offers: vec![UnfinishedAction::Remove, UnfinishedAction::Leave],
    };
    let mut driver = Driver::starting_with(Some(found)).scanned_with(machine(Vec::new()));
    let effects = driver.send(Command::Unfinished(UnfinishedAction::Remove));
    assert!(matches!(
        jobs(&effects).as_slice(),
        [Job::Unfinished { .. }]
    ));
    assert_eq!(
        refusal(&driver.send(Command::Rescan)),
        Some(RequestRefusal::Busy)
    );
    let requester = driver.requester();
    let effects = driver.event(Event::UnfinishedResolved {
        requester,
        action: UnfinishedAction::Remove,
        result: Err(tool_error()),
    });
    assert!(matches!(
        refusal(&effects),
        Some(RequestRefusal::StepFailed { .. })
    ));
    assert_eq!(driver.phase(), Phase::Unfinished);
    assert_eq!(failure_of(&driver).code, ErrorCode::ToolFailed);
    let effects = driver.send(Command::Unfinished(UnfinishedAction::Leave));
    assert!(replied_ok(&effects));
    assert_eq!(driver.phase(), Phase::Scanning);
    assert_eq!(driver.install.view().failure, None);
}
