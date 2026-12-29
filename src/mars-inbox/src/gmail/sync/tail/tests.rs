use std::collections::HashSet;

use super::Tail;

fn look(tail: &mut Tail, found: &[u32]) -> HashSet<u64> {
    let fetched: Vec<(u32, u64)> = tail
        .unknown(found)
        .into_iter()
        .map(|uid| (uid, u64::from(uid)))
        .collect();
    tail.slide(found, fetched).1
}

fn inbox(uids: std::ops::RangeInclusive<u32>) -> Vec<u32> {
    uids.collect()
}

const WHOLE: &str = "X-GM-RAW \"in:inbox\"";

#[test]
fn after_the_first_search_only_the_tail_is_asked_for() {
    let mut tail = Tail::default();
    assert_eq!(tail.criteria(), WHOLE);
    look(&mut tail, &inbox(1..=1500));
    assert_eq!(tail.criteria(), format!("UID 501:* {WHOLE}"));
}

#[test]
fn a_small_inbox_is_asked_for_whole() {
    let mut tail = Tail::default();
    look(&mut tail, &inbox(1..=1000));
    assert_eq!(tail.criteria(), WHOLE);
}

#[test]
fn a_mail_pushed_past_the_window_has_not_left() {
    let mut tail = Tail::default();
    look(&mut tail, &inbox(1..=1500));
    assert!(look(&mut tail, &inbox(501..=1501)).is_empty());
    assert_eq!(tail.criteria(), format!("UID 502:* {WHOLE}"));
}

#[test]
fn a_mail_that_left_the_tail_is_told() {
    let mut tail = Tail::default();
    look(&mut tail, &inbox(1..=1500));
    let mut found = inbox(501..=1500);
    found.retain(|uid| *uid != 700);
    assert_eq!(look(&mut tail, &found), HashSet::from([700]));
}

#[test]
fn the_newest_mail_a_range_always_brings_is_not_taken_below_the_floor() {
    let mut tail = Tail::default();
    look(&mut tail, &inbox(1..=1500));
    assert!(tail.unknown(&[400]).is_empty());
    let left = look(&mut tail, &[400]);
    assert_eq!(left.len(), 1000);
    assert!(tail.is_empty());
}

#[test]
fn a_tail_that_ran_short_is_filled_by_a_whole_search() {
    let mut tail = Tail::default();
    look(&mut tail, &inbox(1..=1500));
    look(&mut tail, &inbox(602..=1500));
    assert_eq!(tail.criteria(), WHOLE);
    look(&mut tail, &inbox(1..=1500));
    assert_eq!(tail.criteria(), format!("UID 501:* {WHOLE}"));
}
