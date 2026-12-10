use mars_install_proto::BusyKind;
use mars_install_proto::EngineMsg;
use mars_install_proto::MediumCheck;
use mars_install_proto::UnfinishedAction;
use mars_install_proto::UnfinishedStage;

use super::*;
use crate::state::effect::Audience;

fn scan_started(effects: &[Effect]) -> bool {
    jobs(effects)
        .iter()
        .any(|job| matches!(job, Job::Scan { requester: None }))
}

fn unfinished() -> UnfinishedInstall {
    UnfinishedInstall {
        disk: DiskId("serial-C".to_owned()),
        model: "Example SSD".to_owned(),
        stage: UnfinishedStage::Partial,
        offers: vec![UnfinishedAction::InstallAgain, UnfinishedAction::Leave],
    }
}

#[test]
fn names_are_suggested_to_the_one_who_asked() {
    let mut driver = Driver::scanning();
    let effects = driver.send(Command::SuggestNames("Zoë Ångström".to_owned()));
    let id = driver.requester().id;
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Send {
            to: Audience::One(ALICE),
            msg: EngineMsg::SuggestedNames { id: asked, username, hostname },
        } if *asked == id && username == "zoeangstrom" && hostname == "zoeangstrom-mars"
    )));
    assert!(replied_ok(&effects));
}

#[test]
fn trying_mars_is_offered_until_the_disk_is_touched() {
    let mut driver = Driver::reviewing(false);
    let effects = driver.send(Command::TryMars);
    assert!(matches!(jobs(&effects).as_slice(), [Job::TryMars { .. }]));
    let mut driver = Driver::committing(false);
    assert_eq!(
        refusal(&driver.send(Command::TryMars)),
        Some(RequestRefusal::WrongState)
    );
}

#[test]
fn leaving_an_unfinished_install_scans_again_when_the_first_scan_failed() {
    let mut driver = Driver::starting_with(Some(unfinished()));
    driver.event(Event::Scanned {
        requester: None,
        result: Err(tool_error()),
    });
    assert_eq!(driver.phase(), Phase::Unfinished);
    assert_eq!(driver.install.view().failure, None);
    let effects = driver.send(Command::Unfinished(UnfinishedAction::Leave));
    assert!(replied_ok(&effects));
    assert!(scan_started(&effects));
    assert_eq!(driver.phase(), Phase::Booting);
    driver = driver.scanned_with(machine(Vec::new()));
    assert_eq!(driver.phase(), Phase::Scanning);
}

#[test]
fn leaving_repair_scans_again_when_the_scan_failed_meanwhile() {
    let mut driver = Driver::booting();
    driver.send(Command::Repair(RepairAction::Start));
    driver.event(Event::Scanned {
        requester: None,
        result: Err(tool_error()),
    });
    assert_eq!(driver.phase(), Phase::Repairing);
    let requester = driver.requester();
    let run = driver.install.repair.as_ref().unwrap().run;
    driver.event(Event::MarsFound {
        requester,
        run,
        result: Ok(Vec::new()),
    });
    let effects = driver.send(Command::Repair(RepairAction::Leave));
    assert!(replied_ok(&effects));
    assert!(scan_started(&effects));
    assert_eq!(driver.phase(), Phase::Booting);
}

#[test]
fn a_restart_under_way_shows_as_busy_and_holds_other_requests() {
    let mut driver = Driver::scanning();
    let effects = driver.send(Command::Restart);
    assert!(matches!(jobs(&effects).as_slice(), [Job::Power { .. }]));
    assert_eq!(driver.install.view().busy, Some(BusyKind::Power));
    assert_eq!(
        refusal(&driver.send(Command::Rescan)),
        Some(RequestRefusal::Busy)
    );
    let requester = driver.requester();
    let effects = driver.event(Event::Powered {
        requester: Some(requester),
        result: Err(tool_error()),
    });
    assert!(refusal(&effects).is_some());
    assert_eq!(driver.install.view().busy, None);
}

#[test]
fn the_medium_check_is_told_in_the_state() {
    let mut driver = Driver::with_unchecked_medium(None);
    assert_eq!(driver.install.view().medium, MediumCheck::Checking);
    driver.event(Event::MediumChecked {
        result: Err(tool_error()),
    });
    assert_eq!(driver.install.view().medium, MediumCheck::Failed);
}
