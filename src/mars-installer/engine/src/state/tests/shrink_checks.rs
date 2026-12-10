use mars_install_proto::BusyKind;
use mars_install_proto::Progress;
use mars_install_proto::Refusal;
use mars_install_proto::ShrinkCheckStatus;

use super::*;
use crate::state::ShrinkTarget;
use crate::state::effect::JobGroup;

const KEY: &str = "serial-B/3";

fn target() -> ShrinkTarget {
    ShrinkTarget {
        disk: DiskId("serial-B".to_owned()),
        sequence: 3,
        partition: 3,
    }
}

fn check_run(effects: &[Effect]) -> RunId {
    let started = jobs(effects);
    let [Job::CheckShrink { run, .. }] = started.as_slice() else {
        panic!("one shrink check starts")
    };
    *run
}

fn checked(driver: &mut Driver, run: RunId, status: ShrinkCheckStatus) {
    driver.event(Event::ShrinkChecked {
        run,
        target: target(),
        status,
    });
}

fn status(driver: &Driver) -> Option<ShrinkCheckStatus> {
    driver.install.view().shrink_checks.get(KEY).cloned()
}

#[test]
fn a_shrink_check_lives_in_the_state_from_start_to_result() {
    let mut driver = Driver::scanning();
    let effects = driver.send(Command::CheckShrink(target()));
    assert!(replied_ok(&effects));
    let run = check_run(&effects);
    assert_eq!(
        status(&driver),
        Some(ShrinkCheckStatus::Running { progress: None })
    );
    assert_eq!(driver.install.view().busy, Some(BusyKind::ShrinkCheck));
    let progress = Progress { done: 1, total: 4 };
    checked(
        &mut driver,
        run,
        ShrinkCheckStatus::Running {
            progress: Some(progress),
        },
    );
    assert_eq!(
        status(&driver),
        Some(ShrinkCheckStatus::Running {
            progress: Some(progress)
        })
    );
    let done = ShrinkCheckStatus::Done {
        min_keep_bytes: 1 << 30,
        max_keep_bytes: 1 << 40,
    };
    checked(&mut driver, run, done.clone());
    assert_eq!(status(&driver), Some(done));
    assert_eq!(driver.install.view().busy, None);
}

#[test]
fn a_second_request_for_a_running_check_starts_nothing() {
    let mut driver = Driver::scanning();
    driver.send(Command::CheckShrink(target()));
    let effects = driver.send(Command::CheckShrink(target()));
    assert!(replied_ok(&effects));
    assert!(jobs(&effects).is_empty());
}

#[test]
fn a_result_from_an_older_check_does_not_overwrite_the_newer_one() {
    let mut driver = Driver::scanning();
    let first = check_run(&driver.send(Command::CheckShrink(target())));
    let failed = ShrinkCheckStatus::Failed {
        why: Refusal::NtfsDirty {
            device: "/dev/sda3".to_owned(),
        },
    };
    checked(&mut driver, first, failed.clone());
    let second = check_run(&driver.send(Command::CheckShrink(target())));
    checked(
        &mut driver,
        first,
        ShrinkCheckStatus::Done {
            min_keep_bytes: 1,
            max_keep_bytes: 2,
        },
    );
    assert_eq!(
        status(&driver),
        Some(ShrinkCheckStatus::Running { progress: None })
    );
    checked(&mut driver, second, failed.clone());
    assert_eq!(status(&driver), Some(failed));
}

#[test]
fn confirm_stops_the_running_checks_and_forgets_them() {
    let mut driver = Driver::reviewing(true);
    let run = check_run(&driver.send(Command::CheckShrink(target())));
    let effects = driver.send(Command::Confirm(right_confirmation()));
    assert!(replied_ok(&effects));
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, Effect::Stop(JobGroup::ShrinkChecks)))
    );
    assert!(driver.install.view().shrink_checks.is_empty());
    checked(
        &mut driver,
        run,
        ShrinkCheckStatus::Done {
            min_keep_bytes: 1,
            max_keep_bytes: 2,
        },
    );
    assert!(driver.install.view().shrink_checks.is_empty());
}
