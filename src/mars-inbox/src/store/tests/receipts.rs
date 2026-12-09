use super::support::message;
use crate::store::{ReceiptMark, Store, Vote, status};

fn mark(who: &str, what: u32, ts: i64) -> ReceiptMark<'_> {
    ReceiptMark { who, what, ts }
}

fn vote<'a>(voter: &'a str, options: &'a [Vec<u8>], ts: i64) -> Vote<'a> {
    Vote { voter, options, ts }
}

#[test]
fn receipts_keep_each_persons_first_times() {
    let store = Store::in_memory().unwrap();
    store
        .add_receipt("g@g.us", "m1", mark("a@lid", status::DELIVERED, 100))
        .unwrap();
    store
        .add_receipt("g@g.us", "m1", mark("a@lid", status::READ, 200))
        .unwrap();
    store
        .add_receipt("g@g.us", "m1", mark("a@lid", status::DELIVERED, 300))
        .unwrap();
    store
        .add_receipt("g@g.us", "m1", mark("b@lid", status::PLAYED, 150))
        .unwrap();
    let got = store.receipts("g@g.us", "m1").unwrap();
    assert_eq!(got.len(), 2);
    let a = got.iter().find(|r| r.0 == "a@lid").unwrap();
    assert_eq!((a.2, a.3, a.4), (100, 200, 0));
    let b = got.iter().find(|r| r.0 == "b@lid").unwrap();
    assert_eq!((b.2, b.3, b.4), (150, 150, 150));
    assert_eq!(store.readers("g@g.us", "m1").unwrap(), 2);
    assert_eq!(store.readers("g@g.us", "m2").unwrap(), 0);
}

#[test]
fn a_voters_latest_choice_counts() {
    let store = Store::in_memory().unwrap();
    store
        .add_message(
            message("c@s.whatsapp.net", "p1", "", "", true, 10, "Poll: lunch?"),
            false,
            true,
        )
        .unwrap();
    assert!(
        store
            .set_vote("c@s.whatsapp.net", "p1", vote("a@lid", &[vec![1, 2]], 200))
            .unwrap()
    );
    store
        .set_vote("c@s.whatsapp.net", "p1", vote("a@lid", &[vec![3]], 100))
        .unwrap();
    store
        .set_vote("c@s.whatsapp.net", "p1", vote("", &[], 300))
        .unwrap();
    let mut votes = store.votes("c@s.whatsapp.net", "p1").unwrap();
    votes.sort();
    assert_eq!(votes[0].0, "");
    assert_eq!(votes[0].1, "You");
    assert!(votes[0].2.is_empty());
    assert_eq!(votes[1].2, vec!["0102".to_string()]);
    assert!(
        !store
            .set_vote("c@s.whatsapp.net", "nope", vote("a@lid", &[], 1))
            .unwrap()
    );
}
