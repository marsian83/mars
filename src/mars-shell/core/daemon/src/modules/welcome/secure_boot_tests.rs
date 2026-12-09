use std::collections::BTreeSet;

use serde_json::{Value, json};

use super::rows::{self, Found, Now, RowId};
use super::secure_boot_asks::SecureBootAsks;

fn secure_boot(state: &str, applies: bool, enrolling: bool) -> Option<Now> {
    let told = json!({"applies": applies, "state": state, "enrolling": enrolling, "message": null});
    rows::secure_boot_found(Some(&told)).map(|found| found.now)
}

#[test]
fn secure_boot_shows_only_where_it_applies() {
    assert_eq!(secure_boot("off", false, false), None);
    assert_eq!(rows::secure_boot_found(None), None);
    assert_eq!(secure_boot("off", true, false), Some(Now::Todo));
}

#[test]
fn secure_boot_is_left_until_on_and_busy_while_turning_on() {
    assert_eq!(secure_boot("setup_mode", true, false), Some(Now::Todo));
    assert_eq!(secure_boot("pending", true, false), Some(Now::Todo));
    assert_eq!(secure_boot("switch_off", true, false), Some(Now::Todo));
    assert_eq!(secure_boot("setup_mode", true, true), Some(Now::Busy));
    assert_eq!(
        secure_boot("on", true, false),
        Some(Now::Done { detail: None })
    );
}

#[test]
fn a_secure_boot_state_this_build_doesnt_know_is_still_left_to_do() {
    assert_eq!(
        secure_boot("waiting_for_firmware", true, false),
        Some(Now::Todo)
    );
}

#[test]
fn a_secure_boot_row_serializes_under_its_id() {
    let found = [Found {
        id: RowId::SecureBoot,
        now: Now::Todo,
    }];
    let none = BTreeSet::new();
    let listed = rows::rows(&found, &none, &none);
    assert_eq!(
        serde_json::to_value(&listed[0]).unwrap(),
        json!({"id": "secureboot", "state": "todo"})
    );
}

fn failed_read() -> Value {
    json!({"read": true, "applies": false, "unavailable": "Secure Boot didn't answer."})
}

#[test]
fn secure_boot_is_asked_to_read_only_while_unread() {
    let mut asks = SecureBootAsks::default();
    assert!(asks.read_now(Some(&json!({"read": false, "unavailable": null}))));
    assert!(asks.read_now(Some(&json!({"read": false, "unavailable": null}))));
    assert!(!asks.read_now(Some(&json!({"read": true, "unavailable": null}))));
    assert!(!asks.read_now(None));
}

#[test]
fn a_failed_read_is_asked_again_once_per_welcome_open() {
    let mut asks = SecureBootAsks::default();
    assert!(!asks.read_now(Some(&failed_read())));
    asks.welcome_opened();
    assert!(asks.read_now(Some(&failed_read())));
    assert!(!asks.read_now(Some(&failed_read())));
    assert!(!asks.read_now(Some(&failed_read())));
    asks.welcome_opened();
    assert!(asks.read_now(Some(&failed_read())));
    assert!(!asks.read_now(Some(&failed_read())));
}

#[test]
fn opening_with_a_good_read_keeps_the_retry_for_a_failure_while_open() {
    let mut asks = SecureBootAsks::default();
    asks.welcome_opened();
    assert!(!asks.read_now(Some(&json!({"read": true, "unavailable": null}))));
    assert!(asks.read_now(Some(&failed_read())));
    assert!(!asks.read_now(Some(&failed_read())));
}
