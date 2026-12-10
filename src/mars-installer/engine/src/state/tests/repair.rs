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
use crate::state::UnlockFailed;
use crate::state::repair_steps::RepairOrder;
use crate::steps::StepError;
use crate::steps::StepErrorCode;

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

fn tool_failed() -> StepError {
    StepError {
        code: StepErrorCode::FirmwareRefused,
        disk_effect: mars_install_proto::DiskEffect::Untouched,
        tool: None,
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
        result: Err(tool_failed()),
    });
    assert!(driver.install.repair_task_running());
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
        result: Err(tool_failed()),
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
fn the_terminal_is_described_in_the_state() {
    let mut driver = Driver::unlocked(false);
    let effects = driver.send(Command::Repair(RepairAction::OpenTerminal));
    assert!(matches!(jobs(&effects)[..], [Job::OpenTerminal { .. }]));
    let requester = driver.requester();
    let terminal = Terminal {
        argv: vec!["/usr/bin/arch-chroot".to_owned(), "/target".to_owned()],
    };
    let effects = driver.event(Event::TerminalReady {
        requester,
        result: Ok(terminal.clone()),
    });
    assert!(replied_ok(&effects));
    assert_eq!(driver.repair_view().terminal, Some(terminal));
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
