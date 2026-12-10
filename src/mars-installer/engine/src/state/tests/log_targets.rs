use mars_install_proto::EngineMsg;
use mars_install_proto::LogFs;
use mars_install_proto::LogTarget;
use mars_install_proto::UnfinishedAction;
use mars_install_proto::UnfinishedStage;

use super::*;
use crate::state::effect::Audience;

fn asked_for(effects: &[Effect]) -> Option<(RunId, Vec<DiskId>)> {
    effects.iter().find_map(|effect| match effect {
        Effect::Start(Job::LogTargets { run, in_use }) => Some((*run, in_use.clone())),
        _ => None,
    })
}

fn stick() -> LogTarget {
    LogTarget {
        device: "/dev/sdc1".to_owned(),
        label: Some("STICK".to_owned()),
        size_bytes: 1 << 34,
        fs: LogFs::Vfat,
    }
}

fn disk_ids(ids: &[&str]) -> Vec<DiskId> {
    ids.iter().map(|id| DiskId((*id).to_owned())).collect()
}

#[test]
fn each_scan_asks_again_for_the_log_targets_and_they_go_to_everyone() {
    let mut driver = Driver::booting();
    let effects = driver.event(Event::Scanned {
        requester: None,
        result: Ok(machine(Vec::new())),
    });
    let (run, in_use) = asked_for(&effects).expect("the scan asks for log targets");
    assert!(in_use.is_empty());
    let effects = driver.event(Event::LogTargetsRead {
        run,
        result: Ok(vec![stick()]),
    });
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Send {
            to: Audience::All,
            msg: EngineMsg::LogTargets { targets },
        } if *targets == [stick()]
    )));
    assert!(
        driver
            .install
            .facts()
            .contains(&EngineMsg::LogTargets {
                targets: vec![stick()]
            })
    );
    driver.send(Command::Rescan);
    let effects = driver.event(Event::Scanned {
        requester: None,
        result: Ok(machine(Vec::new())),
    });
    assert!(asked_for(&effects).is_some());
}

#[test]
fn the_planned_disk_the_unfinished_disk_and_an_unlocked_mars_are_kept_off() {
    let found = UnfinishedInstall {
        disk: DiskId("serial-C".to_owned()),
        model: "Example SSD".to_owned(),
        stage: UnfinishedStage::Partial,
        offers: vec![UnfinishedAction::InstallAgain, UnfinishedAction::Leave],
    };
    let mut driver = Driver::starting_with(Some(found)).scanned_with(machine(Vec::new()));
    assert_eq!(driver.install.disks_in_use(), disk_ids(&["serial-C"]));
    let effects = driver.send(Command::Unfinished(UnfinishedAction::Leave));
    assert_eq!(asked_for(&effects).map(|(_, in_use)| in_use), Some(Vec::new()));
    let effects = driver.send(Command::Plan(PlanRequest {
        disk: DiskId("serial-A".to_owned()),
        sequence: 3,
        kind: PlanKind::Whole,
        encrypt: true,
    }));
    assert!(asked_for(&effects).is_none());
    let requester = driver.requester();
    let effects = driver.event(Event::Planned {
        requester,
        request: PlanRequest {
            disk: DiskId("serial-A".to_owned()),
            sequence: 3,
            kind: PlanKind::Whole,
            encrypt: true,
        },
        result: Ok(plan(true)),
    });
    assert_eq!(
        asked_for(&effects).map(|(_, in_use)| in_use),
        Some(disk_ids(&["serial-A"]))
    );
    let effects = driver.send(Command::SaveLog("/dev/sdc1".to_owned()));
    let started = jobs(&effects);
    let [Job::SaveLog { in_use, .. }] = started.as_slice() else {
        panic!("saving the log starts")
    };
    assert_eq!(*in_use, disk_ids(&["serial-A"]));
}

#[test]
fn an_answer_from_an_older_ask_is_dropped_and_an_unreadable_list_offers_nothing() {
    let mut driver = Driver::booting();
    let (first, _) = asked_for(&driver.event(Event::Scanned {
        requester: None,
        result: Ok(machine(Vec::new())),
    }))
    .unwrap();
    driver.send(Command::Rescan);
    let (second, _) = asked_for(&driver.event(Event::Scanned {
        requester: None,
        result: Ok(machine(Vec::new())),
    }))
    .unwrap();
    assert!(
        driver
            .event(Event::LogTargetsRead {
                run: first,
                result: Ok(vec![stick()]),
            })
            .is_empty()
    );
    driver.event(Event::LogTargetsRead {
        run: second,
        result: Err(tool_error()),
    });
    assert!(
        driver
            .install
            .facts()
            .contains(&EngineMsg::LogTargets {
                targets: Vec::new()
            })
    );
}
