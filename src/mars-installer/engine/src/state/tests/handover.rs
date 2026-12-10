use super::*;

fn unsaved_key(driver: &Driver) -> Option<String> {
    driver
        .install
        .unsaved_recovery_key()
        .map(|key| key.expose().to_owned())
}

#[test]
fn the_recovery_key_is_kept_for_the_next_controller_until_it_is_saved() {
    let mut driver = Driver::asking(true).answered();
    driver.send(passphrase(super::keys::STRONG));
    driver.steps_pass(&[Step::Format]);
    assert_eq!(unsaved_key(&driver), None);
    let run = driver.run();
    driver.event(Event::RecoveryKey {
        run,
        key: Secret::new("recovery".to_owned()),
    });
    assert_eq!(unsaved_key(&driver).as_deref(), Some("recovery"));
    assert_eq!(unsaved_key(&driver).as_deref(), Some("recovery"));
    assert!(replied_ok(&driver.send(Command::RecoveryKeySaved)));
    assert_eq!(unsaved_key(&driver), None);
}

#[test]
fn a_key_from_an_old_run_is_not_kept() {
    let mut driver = Driver::asking(true).answered();
    let run = driver.run();
    driver.event(Event::RecoveryKey {
        run: RunId(run.0 + 1),
        key: Secret::new("stale".to_owned()),
    });
    assert_eq!(unsaved_key(&driver), None);
}
