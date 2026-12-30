use anyhow::{Result, anyhow};

use super::{MOST, REFUSED_THREADS, Refusals, parsed, written};
use crate::gmail::imap::Declined;
use crate::store::Store;

fn declined() -> Result<()> {
    Err(Declined("searching: refused".into()).into())
}

#[test]
fn a_refused_thread_is_remembered_and_the_look_goes_on() {
    let store = Store::in_memory().unwrap();
    let mut refusals = Refusals::remembered(&store);
    assert!(!refusals.note(7, 40, declined()).unwrap());
    assert!(refusals.note(8, 40, Ok(())).unwrap());
    refusals.remember(&store).unwrap();
    assert!(refusals.first().unwrap().is::<Declined>());
    assert_eq!(Refusals::remembered(&store).waiting(), [7]);
}

#[test]
fn a_thread_refused_again_still_counts_mail_from_the_first_refusal() {
    let store = Store::in_memory().unwrap();
    let mut refusals = Refusals::remembered(&store);
    refusals.note(7, 40, declined()).unwrap();
    refusals.remember(&store).unwrap();
    let later = Refusals::remembered(&store);
    assert_eq!(later.arrived_after(7, 90), 40);
    assert_eq!(later.arrived_after(8, 90), 90);
}

#[test]
fn a_thread_refused_across_a_renumbering_keeps_the_new_number() {
    let store = Store::in_memory().unwrap();
    store.set_meta(REFUSED_THREADS, "7:40").unwrap();
    let mut refusals = Refusals::remembered(&store).counted_from(12);
    let after = refusals.arrived_after(7, 90);
    refusals.note(7, after, declined()).unwrap();
    refusals.remember(&store).unwrap();
    assert_eq!(store.meta(REFUSED_THREADS).unwrap(), "7:12");
}

#[test]
fn a_thread_looked_at_again_is_forgotten() {
    let store = Store::in_memory().unwrap();
    let mut refusals = Refusals::remembered(&store);
    refusals.note(7, 40, declined()).unwrap();
    refusals.remember(&store).unwrap();
    let mut later = Refusals::remembered(&store);
    assert!(later.note(7, 40, Ok(())).unwrap());
    later.remember(&store).unwrap();
    assert!(Refusals::remembered(&store).waiting().is_empty());
}

#[test]
fn gmail_refusing_everything_ends_the_look() {
    let mut refusals = Refusals::default();
    for thread in 0..MOST as u64 {
        assert!(!refusals.note(thread, 1, declined()).unwrap());
    }
    assert!(refusals.note(99, 1, declined()).is_err());
}

#[test]
fn what_is_not_a_refusal_ends_the_look() {
    let mut refusals = Refusals::default();
    assert!(refusals.note(7, 1, Err(anyhow!("disk full"))).is_err());
    assert!(refusals.first().is_none());
}

#[test]
fn a_kept_list_reads_back() {
    let threads = parsed("7:40 8:12");
    assert_eq!(written(&threads), "7:40 8:12");
    assert!(parsed("").is_empty());
}
