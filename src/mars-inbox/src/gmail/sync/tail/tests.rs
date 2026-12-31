use std::collections::HashSet;

use super::Tail;

fn look(tail: &mut Tail, found: &[u32]) -> HashSet<u64> {
    let fetched: Vec<(u32, u64)> = tail
        .unknown(found)
        .into_iter()
        .map(|uid| (uid, u64::from(uid)))
        .collect();
    tail.slide(found, fetched);
    let left = tail.left().into_iter().collect();
    tail.all_looked_at();
    left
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
    assert_eq!(tail.criteria(), format!("UID 401:* {WHOLE}"));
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
    assert!(look(&mut tail, &inbox(401..=1501)).is_empty());
    assert_eq!(tail.criteria(), format!("UID 402:* {WHOLE}"));
}

#[test]
fn a_mail_that_left_the_tail_is_told() {
    let mut tail = Tail::default();
    look(&mut tail, &inbox(1..=1500));
    let mut found = inbox(401..=1500);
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
fn a_tail_that_ran_short_is_asked_for_whole_in_the_same_look() {
    let mut tail = Tail::default();
    look(&mut tail, &inbox(1..=1500));
    assert!(!tail.ran_short(&inbox(501..=1500)));
    assert_eq!(tail.criteria(), format!("UID 401:* {WHOLE}"));
    assert!(tail.ran_short(&inbox(502..=1500)));
    assert_eq!(tail.criteria(), WHOLE);
    look(&mut tail, &inbox(1..=1500));
    assert_eq!(tail.criteria(), format!("UID 401:* {WHOLE}"));
}

#[test]
fn a_mail_that_moves_up_into_the_window_is_known_at_once() {
    let mut tail = Tail::default();
    look(&mut tail, &inbox(1..=1500));
    let mut found = inbox(401..=1500);
    found.retain(|uid| !(1400..1460).contains(uid));
    assert!(!tail.ran_short(&found));
    let threads = tail.slide(&found, (441..=500).map(|uid| (uid, u64::from(uid))));
    assert_eq!(threads.len(), 1000);
    assert!(threads.contains(&441));
}

#[test]
fn a_thread_that_left_is_told_until_it_was_looked_at() {
    let mut tail = Tail::default();
    look(&mut tail, &inbox(1..=5));
    tail.slide(&[1, 2, 3], []);
    tail.slide(&[1, 2, 3], []);
    tail.looked_at(4);
    assert_eq!(tail.left(), [5]);
}

#[test]
fn a_mail_pushed_past_the_window_is_told_once_more() {
    let mut tail = Tail::default();
    look(&mut tail, &inbox(1..=1500));
    let new_mail = [(1501, 1501)];
    let threads = tail.slide(&inbox(401..=1501), new_mail);
    assert_eq!(threads.len(), 1001);
    assert_eq!(threads.last(), Some(&501));
    assert!(!tail.slide(&inbox(402..=1501), []).contains(&501));
}
