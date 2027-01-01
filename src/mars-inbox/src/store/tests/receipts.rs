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

fn someones_answers(store: &Store, chat: &str) {
    store
        .add_message(message(chat, "m1", "", "", true, 10, "hi"), false, true)
        .unwrap();
    store
        .add_receipt(chat, "m1", mark(chat, status::READ, 100))
        .unwrap();
    store
        .set_vote(chat, "m1", vote("a@lid", &[vec![1]], 200))
        .unwrap();
    store.set_pin(chat, "m1", i64::MAX, 10).unwrap();
    assert!(store.reask(chat, "m1").unwrap());
}

fn assert_nothing_is_left(store: &Store, chat: &str) {
    assert!(store.receipts(chat, "m1").unwrap().is_empty());
    assert!(store.votes(chat, "m1").unwrap().is_empty());
    assert!(store.pins(chat).unwrap().is_empty());
    assert!(store.reask(chat, "m1").unwrap());
}

#[test]
fn signing_out_leaves_no_receipts_votes_pins_or_asked_again_files() {
    let store = Store::in_memory().unwrap();
    someones_answers(&store, "7@lid");
    store.wipe().unwrap();
    assert_nothing_is_left(&store, "7@lid");
}

#[test]
fn deleting_a_chat_takes_its_receipts_votes_pins_and_asked_again_files() {
    let store = Store::in_memory().unwrap();
    someones_answers(&store, "7@lid");
    store.delete_chat("7@lid").unwrap();
    assert_nothing_is_left(&store, "7@lid");
}

#[test]
fn merging_two_ids_of_one_person_keeps_who_got_and_read_a_message_once() {
    let store = Store::in_memory().unwrap();
    let (pn, lid) = ("91@s.whatsapp.net", "7@lid");
    for id in ["m1", "m2"] {
        store
            .add_message(message(pn, id, "", "", true, 10, "hi"), false, true)
            .unwrap();
        store
            .add_receipt(pn, id, mark(pn, status::DELIVERED, 100))
            .unwrap();
    }
    store
        .add_receipt(lid, "m2", mark(lid, status::READ, 200))
        .unwrap();
    store.merge_chat(pn, lid).unwrap();
    store
        .add_receipt(lid, "m1", mark(lid, status::READ, 300))
        .unwrap();
    let times = |id: &str| -> Vec<(String, i64, i64, i64)> {
        let receipts = store.receipts(lid, id).unwrap();
        receipts
            .into_iter()
            .map(|(who, _, delivered, read, played)| (who, delivered, read, played))
            .collect()
    };
    assert_eq!(times("m1"), [(lid.to_string(), 100, 300, 0)]);
    assert_eq!(times("m2"), [(lid.to_string(), 100, 200, 0)]);
    assert!(store.receipts(pn, "m1").unwrap().is_empty());
}
