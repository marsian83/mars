use mars_install_proto::BusyKind;
use mars_install_proto::ErrorCode;
use mars_install_proto::Progress;
use mars_install_proto::RepairJob;
use mars_install_proto::RepairState;
use mars_install_proto::RepairTaskStatus;
use mars_install_proto::Terminal;
use mars_install_proto::UndoPoint;
use mars_install_proto::UndoPointKind;
use mars_install_proto::UndoWhen;
use mars_install_proto::UnfinishedAction;
use mars_install_proto::UnfinishedStage;
use mars_install_proto::UnlockedMars;

use super::*;
use crate::state::PowerAction;
use crate::state::TerminalClose;
use crate::state::UnlockFailed;
use crate::state::repair_steps::RepairOrder;
use crate::steps::StepError;

const PASSPHRASE: &str = "violet anchor drifts under copper lanterns";

fn found_mars() -> FoundMars {
    FoundMars {
        disk: DiskId("serial-A".to_owned()),
        model: "Example SSD".to_owned(),
        root_path: "/dev/nvme0n1p2".to_owned(),
        encrypted: true,
    }
}

fn unlocked_mars(hibernated: bool) -> UnlockedMars {
    UnlockedMars {
        disk: DiskId("serial-A".to_owned()),
        hibernated,
        undo_points: vec![UndoPoint {
            number: 4,
            when: 1_765_000_000,
            kind: UndoPointKind::Update,
            kernel: Some("6.18.1-arch1-1".to_owned()),
        }],
    }
}

fn unlock(secret: &str) -> Command {
    Command::Repair(RepairAction::Unlock {
        disk: DiskId("serial-A".to_owned()),
        secret: Some(Secret::new(secret.to_owned())),
    })
}

fn firmware_refused() -> StepError {
    StepError {
        code: ErrorCode::FirmwareRefused,
        ..tool_error()
    }
}

impl Driver {
    fn repair_view(&self) -> RepairState {
        self.install.view().repair.unwrap()
    }

    fn repair_run(&self) -> RunId {
        self.install.repair.as_ref().unwrap().run
    }

    fn unlocked_with(found: Vec<FoundMars>, mars: UnlockedMars) -> Self {
        let mut driver = Self::repairing(found);
        driver.send(unlock(PASSPHRASE));
        let requester = driver.requester();
        let effects = driver.event(Event::Unlocked {
            requester,
            result: Ok(mars),
        });
        assert!(replied_ok(&effects));
        driver
    }

    fn unlocked(hibernated: bool) -> Self {
        Self::unlocked_with(vec![found_mars()], unlocked_mars(hibernated))
    }
}

#[test]
fn starting_repair_looks_for_mars_and_answers_once_it_has_looked() {
    let mut driver = Driver::scanning();
    let effects = driver.send(Command::Repair(RepairAction::Start));
    assert_eq!(driver.phase(), Phase::Repairing);
    assert!(matches!(jobs(&effects)[..], [Job::FindMars { .. }]));
    assert!(!replied_ok(&effects));
    assert!(driver.repair_view().looking);
    let requester = driver.requester();
    let run = driver.repair_run();
    let effects = driver.event(Event::MarsFound {
        requester,
        run,
        result: Ok(vec![found_mars()]),
    });
    assert!(replied_ok(&effects));
    let view = driver.repair_view();
    assert!(!view.looking);
    assert_eq!(view.found, [found_mars()]);
}

#[test]
fn only_a_found_mars_is_unlocked_and_everything_waits_for_the_unlock() {
    let mut driver = Driver::repairing(vec![found_mars()]);
    let elsewhere = Command::Repair(RepairAction::Unlock {
        disk: DiskId("serial-B".to_owned()),
        secret: None,
    });
    assert_eq!(
        refusal(&driver.send(elsewhere)),
        Some(RequestRefusal::NotOffered)
    );
    let effects = driver.send(unlock(PASSPHRASE));
    assert!(matches!(jobs(&effects)[..], [Job::Unlock { .. }]));
    let requester = driver.requester();
    assert_eq!(
        refusal(&driver.send(Command::SaveLog("/dev/sdb1".to_owned()))),
        Some(RequestRefusal::Busy)
    );
    driver.event(Event::Unlocked {
        requester,
        result: Ok(unlocked_mars(false)),
    });
    assert_eq!(driver.repair_view().unlocked, Some(unlocked_mars(false)));
}

#[test]
fn a_wrong_secret_is_its_own_refusal_and_leaves_mars_locked() {
    let mut driver = Driver::repairing(vec![found_mars()]);
    driver.send(unlock("not it"));
    let requester = driver.requester();
    let effects = driver.event(Event::Unlocked {
        requester,
        result: Err(UnlockFailed::WrongSecret),
    });
    assert_eq!(refusal(&effects), Some(RequestRefusal::WrongSecret));
    assert_eq!(driver.repair_view().unlocked, None);
    assert_eq!(jobs(&driver.send(unlock(PASSPHRASE))).len(), 1);
}

#[test]
fn a_hibernated_mars_takes_no_write() {
    let mut driver = Driver::unlocked(true);
    let writes = [
        RepairAction::FixStartup,
        RepairAction::UndoToSnapshot {
            snapshot: 4,
            when: UndoWhen::NextStart,
        },
        RepairAction::UndoToSnapshot {
            snapshot: 4,
            when: UndoWhen::Now,
        },
        RepairAction::ReinstallKeepFiles,
        RepairAction::OpenTerminal,
    ];
    for action in writes {
        let effects = driver.send(Command::Repair(action));
        assert_eq!(refusal(&effects), Some(RequestRefusal::MarsHibernated));
        assert!(jobs(&effects).is_empty());
    }
    assert_eq!(driver.repair_view().task, None);
}

#[test]
fn a_repair_task_runs_alone_and_ends_in_the_state() {
    let mut driver = Driver::unlocked(false);
    let effects = driver.send(Command::Repair(RepairAction::FixStartup));
    assert!(replied_ok(&effects));
    assert!(matches!(jobs(&effects)[..], [Job::Repair { .. }]));
    let task = driver.repair_view().task.unwrap();
    assert_eq!(task.job, RepairJob::FixStartup);
    assert_eq!(task.status, RepairTaskStatus::Running { progress: None });
    assert_eq!(
        refusal(&driver.send(Command::Repair(RepairAction::ReinstallKeepFiles))),
        Some(RequestRefusal::Busy)
    );
    assert_eq!(
        refusal(&driver.send(Command::Repair(RepairAction::Leave))),
        Some(RequestRefusal::Busy)
    );
    assert_eq!(
        refusal(&driver.send(Command::PowerOff)),
        Some(RequestRefusal::WrongState)
    );
    let run = driver.repair_run();
    driver.event(Event::Repaired {
        run: RunId(run.0 + 1),
        result: Err(firmware_refused()),
    });
    assert!(driver.install.repair_occupied());
    driver.event(Event::Repaired {
        run,
        result: Ok(unlocked_mars(false)),
    });
    assert_eq!(
        driver.repair_view().task.unwrap().status,
        RepairTaskStatus::Done
    );
    assert_eq!(driver.phase(), Phase::Repairing);
}

#[test]
fn a_failed_task_names_what_failed_and_stays_in_repair() {
    let mut driver = Driver::unlocked(false);
    driver.send(Command::Repair(RepairAction::ReinstallKeepFiles));
    let run = driver.repair_run();
    let progress = Progress { done: 3, total: 9 };
    driver.event(Event::RepairProgress { run, progress });
    assert_eq!(
        driver.repair_view().task.unwrap().status,
        RepairTaskStatus::Running {
            progress: Some(progress)
        }
    );
    driver.event(Event::Repaired {
        run,
        result: Err(firmware_refused()),
    });
    let RepairTaskStatus::Failed { failure } = driver.repair_view().task.unwrap().status else {
        panic!("a failed task")
    };
    assert_eq!(failure.code, ErrorCode::FirmwareRefused);
    assert_eq!(driver.phase(), Phase::Repairing);
    let again = driver.send(Command::Repair(RepairAction::FixStartup));
    assert!(replied_ok(&again));
}

#[test]
fn only_a_listed_undo_point_is_offered() {
    let mut driver = Driver::unlocked(false);
    let missing = RepairAction::UndoToSnapshot {
        snapshot: 9,
        when: UndoWhen::Now,
    };
    assert_eq!(
        refusal(&driver.send(Command::Repair(missing))),
        Some(RequestRefusal::NotOffered)
    );
    let listed = RepairAction::UndoToSnapshot {
        snapshot: 4,
        when: UndoWhen::NextStart,
    };
    let effects = driver.send(Command::Repair(listed));
    assert!(matches!(
        jobs(&effects)[..],
        [Job::Repair {
            order: RepairOrder::UndoTo {
                snapshot: 4,
                when: UndoWhen::NextStart
            },
            ..
        }]
    ));
}

#[test]
fn the_terminal_is_described_in_the_state_and_holds_repair_while_open() {
    let mut driver = Driver::unlocked(false);
    let effects = driver.send(Command::Repair(RepairAction::OpenTerminal));
    assert!(matches!(jobs(&effects)[..], [Job::OpenTerminal { .. }]));
    let requester = driver.requester();
    let run = driver.repair_run();
    let effects = driver.event(Event::TerminalOpened {
        requester,
        run,
        vt: 3,
    });
    assert!(replied_ok(&effects));
    assert_eq!(
        driver.repair_view().terminal,
        Some(Terminal {
            open: true,
            vt: 3,
            failed: None
        })
    );
    assert!(driver.install.repair_occupied());
    assert_eq!(
        refusal(&driver.send(Command::Repair(RepairAction::Leave))),
        Some(RequestRefusal::Busy)
    );
    let effects = driver.event(Event::TerminalClosed {
        requester,
        run,
        result: Ok(()),
    });
    assert!(effects.is_empty());
    assert_eq!(
        driver.repair_view().terminal,
        Some(Terminal {
            open: false,
            vt: 3,
            failed: None
        })
    );
    assert!(!driver.install.repair_occupied());
}

#[test]
fn a_terminal_that_never_opened_refuses_the_request() {
    let mut driver = Driver::unlocked(false);
    driver.send(Command::Repair(RepairAction::OpenTerminal));
    let requester = driver.requester();
    let run = driver.repair_run();
    let effects = driver.event(Event::TerminalClosed {
        requester,
        run,
        result: Err(tool_error()),
    });
    assert!(refusal(&effects).is_some());
    assert_eq!(driver.repair_view().terminal, None);
    assert!(!driver.install.repair_occupied());
}

#[test]
fn unfinished_actions_wait_until_mars_is_locked_again() {
    let found = UnfinishedInstall {
        disk: DiskId("serial-C".to_owned()),
        model: "Example SSD".to_owned(),
        stage: UnfinishedStage::Partial,
        offers: vec![UnfinishedAction::InstallAgain, UnfinishedAction::Leave],
    };
    let mut driver = Driver::unlocked(false);
    driver.install.unfinished = Some(found);
    assert_eq!(
        refusal(&driver.send(Command::Unfinished(UnfinishedAction::Leave))),
        Some(RequestRefusal::WrongState)
    );
}

#[test]
fn leaving_locks_mars_first_and_returns_to_the_scan() {
    let mut driver = Driver::unlocked(false);
    let effects = driver.send(Command::Repair(RepairAction::Leave));
    assert!(matches!(jobs(&effects)[..], [Job::Lock { .. }]));
    assert_eq!(driver.phase(), Phase::Repairing);
    let requester = driver.requester();
    let effects = driver.event(Event::Locked {
        requester,
        result: Ok(()),
    });
    assert!(replied_ok(&effects));
    assert_eq!(driver.phase(), Phase::Scanning);
    assert_eq!(driver.install.view().repair, None);
}

#[test]
fn leaving_with_nothing_unlocked_needs_no_job() {
    let mut driver = Driver::repairing(Vec::new());
    let effects = driver.send(Command::Repair(RepairAction::Leave));
    assert!(replied_ok(&effects) && jobs(&effects).is_empty());
    assert_eq!(driver.phase(), Phase::Scanning);
}

#[test]
fn an_unfinished_install_is_on_the_repair_list_and_stays_there() {
    let unfinished = UnfinishedInstall {
        disk: DiskId("serial-B".to_owned()),
        model: "Example SSD".to_owned(),
        stage: UnfinishedStage::Partial,
        offers: vec![UnfinishedAction::InstallAgain, UnfinishedAction::Leave],
    };
    let mut driver = Driver::starting_with(Some(unfinished));
    driver.send(Command::Repair(RepairAction::Start));
    assert_eq!(driver.phase(), Phase::Repairing);
    let effects = driver.send(Command::Unfinished(UnfinishedAction::Leave));
    assert!(replied_ok(&effects));
    assert_eq!(driver.phase(), Phase::Repairing);
    assert_eq!(driver.install.unfinished, None);
}

fn opened_terminal(driver: &mut Driver) -> (Requester, RunId, TerminalClose) {
    let effects = driver.send(Command::Repair(RepairAction::OpenTerminal));
    let mut effects = effects.into_iter();
    let close = effects
        .find_map(|effect| match effect {
            Effect::Start(Job::OpenTerminal { close, .. }) => Some(close),
            _ => None,
        })
        .unwrap();
    let requester = driver.requester();
    let run = driver.repair_run();
    driver.event(Event::TerminalOpened {
        requester,
        run,
        vt: 3,
    });
    (requester, run, close)
}

#[test]
fn closing_the_terminal_signals_the_shell_and_answers_once_it_has_ended() {
    let mut driver = Driver::unlocked(false);
    let (opener, run, mut close) = opened_terminal(&mut driver);
    assert!(close.try_recv().is_err());
    let effects = driver.send(Command::Repair(RepairAction::CloseTerminal));
    assert!(effects.is_empty());
    assert_eq!(close.try_recv(), Ok(()));
    let closer = driver.requester();
    assert_eq!(
        refusal(&driver.send(Command::Repair(RepairAction::CloseTerminal))),
        Some(RequestRefusal::Busy)
    );
    let effects = driver.event(Event::TerminalClosed {
        requester: opener,
        run,
        result: Ok(()),
    });
    assert!(matches!(
        effects[..],
        [Effect::Reply { to, refused: None }] if to == closer
    ));
    assert_eq!(
        refusal(&driver.send(Command::Repair(RepairAction::CloseTerminal))),
        Some(RequestRefusal::WrongState)
    );
}

#[test]
fn a_terminal_that_left_the_system_mounted_says_so() {
    let mut driver = Driver::unlocked(false);
    let (opener, run, _close) = opened_terminal(&mut driver);
    driver.send(Command::Repair(RepairAction::CloseTerminal));
    let closer = driver.requester();
    let effects = driver.event(Event::TerminalClosed {
        requester: opener,
        run,
        result: Err(StepError {
            code: ErrorCode::VerifyFailed,
            ..tool_error()
        }),
    });
    assert!(matches!(
        effects[..],
        [Effect::Reply { to, refused: Some(RequestRefusal::StepFailed { .. }) }] if to == closer
    ));
    let terminal = driver.repair_view().terminal.unwrap();
    assert!(!terminal.open);
    assert_eq!(terminal.failed.unwrap().code, ErrorCode::VerifyFailed);
    assert!(!driver.install.repair_occupied());
}

#[test]
fn an_undo_now_restarts_the_machine_once_it_is_armed() {
    let mut driver = Driver::unlocked(false);
    let now = RepairAction::UndoToSnapshot {
        snapshot: 4,
        when: UndoWhen::Now,
    };
    driver.send(Command::Repair(now));
    let run = driver.repair_run();
    let effects = driver.event(Event::Repaired {
        run,
        result: Ok(unlocked_mars(false)),
    });
    assert!(matches!(
        jobs(&effects)[..],
        [Job::Power {
            requester: None,
            action: PowerAction::Restart
        }]
    ));
    assert_eq!(driver.install.view().busy, Some(BusyKind::Power));
    driver.event(Event::Powered {
        requester: None,
        result: Err(tool_error()),
    });
    let task = driver.repair_view().task.unwrap();
    assert!(matches!(task.status, RepairTaskStatus::Failed { .. }));
    assert_eq!(driver.install.view().busy, None);
}

#[test]
fn an_undo_now_waits_for_a_log_save_before_it_restarts() {
    let mut driver = Driver::unlocked(false);
    driver.send(Command::Repair(RepairAction::UndoToSnapshot {
        snapshot: 4,
        when: UndoWhen::Now,
    }));
    let run = driver.repair_run();
    driver.send(Command::SaveLog("/dev/sdb1".to_owned()));
    let saver = driver.requester();
    let effects = driver.event(Event::Repaired {
        run,
        result: Ok(unlocked_mars(false)),
    });
    assert!(jobs(&effects).is_empty());
    assert_eq!(driver.install.view().busy, Some(BusyKind::SaveLog));
    let effects = driver.event(Event::LogSaved {
        requester: saver,
        result: Ok(()),
    });
    assert!(replied_ok(&effects));
    assert!(matches!(
        jobs(&effects)[..],
        [Job::Power {
            requester: None,
            action: PowerAction::Restart
        }]
    ));
}

#[test]
fn nothing_new_starts_while_a_restart_waits_for_a_log_save() {
    let mut driver = Driver::unlocked(false);
    driver.send(Command::Repair(RepairAction::UndoToSnapshot {
        snapshot: 4,
        when: UndoWhen::Now,
    }));
    let run = driver.repair_run();
    driver.send(Command::SaveLog("/dev/sdb1".to_owned()));
    let saver = driver.requester();
    driver.event(Event::Repaired {
        run,
        result: Ok(unlocked_mars(false)),
    });
    for action in [
        RepairAction::ReinstallKeepFiles,
        RepairAction::FixStartup,
        RepairAction::OpenTerminal,
        RepairAction::Leave,
    ] {
        let effects = driver.send(Command::Repair(action));
        assert_eq!(refusal(&effects), Some(RequestRefusal::Busy));
        assert!(jobs(&effects).is_empty());
    }
    let effects = driver.event(Event::LogSaved {
        requester: saver,
        result: Ok(()),
    });
    assert!(matches!(
        jobs(&effects)[..],
        [Job::Power {
            requester: None,
            action: PowerAction::Restart
        }]
    ));
}

#[test]
fn an_undo_at_the_next_start_leaves_the_restart_to_the_person() {
    let mut driver = Driver::unlocked(false);
    let later = RepairAction::UndoToSnapshot {
        snapshot: 4,
        when: UndoWhen::NextStart,
    };
    driver.send(Command::Repair(later));
    let run = driver.repair_run();
    let effects = driver.event(Event::Repaired {
        run,
        result: Ok(unlocked_mars(false)),
    });
    assert!(jobs(&effects).is_empty());
    let task = driver.repair_view().task.unwrap();
    assert_eq!(task.status, RepairTaskStatus::Done);
}

#[test]
fn an_encrypted_mars_needs_a_secret_to_unlock() {
    let mut driver = Driver::repairing(vec![found_mars()]);
    let bare = RepairAction::Unlock {
        disk: DiskId("serial-A".to_owned()),
        secret: None,
    };
    let effects = driver.send(Command::Repair(bare));
    assert_eq!(refusal(&effects), Some(RequestRefusal::BadMessage));
    assert!(jobs(&effects).is_empty());
}
