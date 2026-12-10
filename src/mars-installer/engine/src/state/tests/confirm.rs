use mars_install_proto::BitlockerAck;
use mars_install_proto::EngineMsg;

use super::*;

fn confirming(confirmation: Confirmation) -> (Driver, Option<RequestRefusal>) {
    let mut driver = Driver::reviewing(true);
    let refused = refusal(&driver.send(Command::Confirm(confirmation)));
    (driver, refused)
}

#[test]
fn the_reviewed_plan_with_its_word_starts_the_commit() {
    let mut driver = Driver::reviewing(true);
    let effects = driver.send(Command::Confirm(right_confirmation()));
    assert!(replied_ok(&effects));
    assert_eq!(driver.phase(), Phase::Committing);
    assert!(matches!(jobs(&effects).as_slice(), [Job::Commit { .. }]));
}

#[test]
fn a_confirm_for_another_plan_or_digest_is_refused() {
    let stale = Confirmation {
        plan_id: 2,
        ..right_confirmation()
    };
    let (driver, refused) = confirming(stale);
    assert_eq!(refused, Some(RequestRefusal::StalePlan));
    assert_eq!(driver.phase(), Phase::Reviewing);

    let forged = Confirmation {
        plan_digest: "0".repeat(64),
        ..right_confirmation()
    };
    assert_eq!(confirming(forged).1, Some(RequestRefusal::DigestMismatch));
}

#[test]
fn the_typed_word_must_match_exactly() {
    for typed in [
        "erase", "Erase", " ERASE", "ERASE ", "ERASE\n", "", "SHRINK",
    ] {
        let confirmation = Confirmation {
            typed: typed.to_owned(),
            ..right_confirmation()
        };
        let (driver, refused) = confirming(confirmation);
        assert_eq!(refused, Some(RequestRefusal::TypedWordWrong), "{typed:?}");
        assert_eq!(driver.phase(), Phase::Reviewing);
    }
}

fn with_bitlocker_on_the_other_disk() -> Driver {
    let bitlocker = partition("/dev/sda3", 3, Contents::BitLocker);
    Driver::booting()
        .scanned_with(machine(vec![bitlocker]))
        .planned(true)
}

#[test]
fn a_bitlocker_volume_that_survives_needs_the_tick() {
    let mut driver = with_bitlocker_on_the_other_disk();
    let facts = driver.install.facts();
    let asked = facts.iter().any(|fact| {
        matches!(fact, EngineMsg::Plan { bitlocker_ack: Some(BitlockerAck { volumes }), .. }
            if volumes == &["/dev/sda3".to_owned()])
    });
    assert!(asked);
    let refused = refusal(&driver.send(Command::Confirm(right_confirmation())));
    assert_eq!(refused, Some(RequestRefusal::BitlockerAckMissing));
    let ticked = Confirmation {
        bitlocker_key_ack: true,
        ..right_confirmation()
    };
    assert!(replied_ok(&driver.send(Command::Confirm(ticked))));
}

#[test]
fn a_tick_that_was_not_asked_for_is_refused() {
    let ticked = Confirmation {
        bitlocker_key_ack: true,
        ..right_confirmation()
    };
    assert_eq!(
        confirming(ticked).1,
        Some(RequestRefusal::BitlockerAckNotAsked)
    );
}

#[test]
fn erasing_the_disk_that_holds_bitlocker_needs_no_tick() {
    let bitlocker = partition("/dev/nvme0n1p3", 3, Contents::BitLocker);
    let mut scanned = machine(Vec::new());
    scanned.disks[0].partitions.push(bitlocker);
    let mut driver = Driver::booting().scanned_with(scanned).planned(true);
    assert!(replied_ok(
        &driver.send(Command::Confirm(right_confirmation()))
    ));
}

#[test]
fn a_rescan_that_sees_the_planned_disk_change_drops_the_plan() {
    let mut driver = Driver::reviewing(true);
    let mut changed = machine(Vec::new());
    changed.disks[0].sequence = Some(4);
    driver.send(Command::Rescan);
    let requester = driver.requester();
    driver.event(Event::Scanned {
        requester: Some(requester),
        result: Ok(changed),
    });
    assert_eq!(driver.phase(), Phase::Scanning);
    let refused = refusal(&driver.send(Command::Confirm(right_confirmation())));
    assert_eq!(refused, Some(RequestRefusal::WrongState));
}

#[test]
fn a_rescan_of_an_unchanged_machine_keeps_the_plan() {
    let mut driver = Driver::reviewing(true);
    driver.send(Command::Rescan);
    driver.event(Event::Scanned {
        requester: None,
        result: Ok(machine(Vec::new())),
    });
    assert_eq!(driver.phase(), Phase::Reviewing);
    assert!(replied_ok(
        &driver.send(Command::Confirm(right_confirmation()))
    ));
}

#[test]
fn a_new_plan_gets_a_new_id_and_the_old_confirm_is_stale() {
    let mut driver = Driver::reviewing(true).planned(true);
    let refused = refusal(&driver.send(Command::Confirm(right_confirmation())));
    assert_eq!(refused, Some(RequestRefusal::StalePlan));
    let second = Confirmation {
        plan_id: 2,
        ..right_confirmation()
    };
    assert!(replied_ok(&driver.send(Command::Confirm(second))));
}

#[test]
fn cancel_on_review_drops_the_plan_and_writes_nothing() {
    let mut driver = Driver::reviewing(true);
    let effects = driver.send(Command::Cancel);
    assert!(replied_ok(&effects) && jobs(&effects).is_empty());
    assert_eq!(driver.phase(), Phase::Scanning);
    assert_eq!(driver.install.view().plan_id, None);
}
