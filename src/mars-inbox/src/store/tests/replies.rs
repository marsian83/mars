use super::support::{message, thread};
use crate::store::{Store, ThreadSummary};

fn summary(
    count: u32,
    last_ts: i64,
    repliers: &[String],
    following: Option<bool>,
) -> ThreadSummary<'_> {
    ThreadSummary {
        count,
        last_ts,
        repliers,
        following,
    }
}

fn lunch_thread(store: &Store) {
    store.quiet_groups();
    let c = "C1";
    store
        .add_message(
            message(c, "100.1", "U1", "Alice", false, 100, "lunch?"),
            true,
            false,
        )
        .unwrap();
    store.set_person("U2", Some("Frank Brown"), None).unwrap();
    store
        .set_replies(
            c,
            "100.1",
            summary(2, 120, &["U2".into(), "U1".into()], Some(true)),
        )
        .unwrap();
}

#[test]
fn a_reply_stays_out_of_the_chat_and_its_unread_and_last_line() {
    let store = Store::in_memory().unwrap();
    lunch_thread(&store);
    let c = "C1";
    assert!(
        store
            .add_reply(
                message(c, "110.1", "U2", "Frank", false, 110, "yes"),
                thread("100.1", false),
                true,
                true
            )
            .unwrap()
    );
    assert!(
        !store
            .add_reply(
                message(c, "110.1", "U2", "Frank", false, 110, "yes"),
                thread("100.1", false),
                true,
                true
            )
            .unwrap()
    );
    let chat = store.chat(c).unwrap().unwrap();
    assert_eq!((chat.unread, chat.last.as_str()), (0, "Alice: lunch?"));
    assert_eq!(
        store
            .messages(c, 0, 10)
            .unwrap()
            .iter()
            .map(|m| m.id.as_str())
            .collect::<Vec<_>>(),
        ["100.1"]
    );
}

#[test]
fn a_reply_sent_to_the_chat_too_is_in_both_and_counts_there() {
    let store = Store::in_memory().unwrap();
    lunch_thread(&store);
    let c = "C1";
    store
        .add_reply(
            message(c, "110.1", "U2", "Frank", false, 110, "yes"),
            thread("100.1", false),
            true,
            true,
        )
        .unwrap();
    store
        .add_reply(
            message(c, "120.1", "U1", "Alice", false, 120, "where?"),
            thread("100.1", true),
            true,
            true,
        )
        .unwrap();
    let shown = store.messages(c, 0, 10).unwrap();
    assert_eq!(
        shown
            .iter()
            .map(|m| (m.id.as_str(), m.in_chat))
            .collect::<Vec<_>>(),
        [("100.1", false), ("120.1", true)]
    );
    assert_eq!(shown[1].parent, "100.1");
    assert_eq!(store.chat(c).unwrap().unwrap().unread, 1);
    let replies = store.replies(c, "100.1", 0, 10).unwrap();
    assert_eq!(
        replies.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
        ["110.1", "120.1"]
    );
    assert_eq!(store.replies(c, "100.1", 115, 10).unwrap().len(), 1);
    assert_eq!(store.held_replies(c, "100.1"), 2);
}

#[test]
fn the_parent_carries_a_summary_of_its_replies_and_their_unread_count() {
    let store = Store::in_memory().unwrap();
    lunch_thread(&store);
    let c = "C1";
    store
        .add_reply(
            message(c, "110.1", "U2", "Frank", false, 110, "yes"),
            thread("100.1", false),
            true,
            true,
        )
        .unwrap();
    store
        .add_reply(
            message(c, "120.1", "U1", "Alice", false, 120, "where?"),
            thread("100.1", true),
            true,
            true,
        )
        .unwrap();
    let parent = store.message(c, "100.1").unwrap().unwrap();
    assert_eq!(
        (
            parent.replies,
            parent.last_reply,
            parent.following,
            parent.unread_replies
        ),
        (2, 120, true, 2)
    );
    assert_eq!(
        parent.repliers,
        [
            ("Frank Brown".to_string(), String::new()),
            ("~\u{202f}Alice".to_string(), String::new())
        ]
    );
    assert_eq!(store.unread_replies(), (2, false));
}

#[test]
fn reading_a_threads_replies_clears_their_unread_and_mention() {
    let store = Store::in_memory().unwrap();
    lunch_thread(&store);
    let c = "C1";
    store
        .add_reply(
            message(c, "110.1", "U2", "Frank", false, 110, "yes"),
            thread("100.1", false),
            true,
            true,
        )
        .unwrap();
    store
        .add_reply(
            message(c, "120.1", "U1", "Alice", false, 120, "where?"),
            thread("100.1", true),
            true,
            true,
        )
        .unwrap();
    store.set_replies_mentioned(c, "100.1").unwrap();
    assert_eq!(store.unread_replies(), (2, true));
    store.set_replies_read(c, "100.1", "120.1", 0).unwrap();
    assert_eq!(store.unread_replies(), (0, false));
    assert_eq!(store.replies_of(c, "100.1").unwrap().read_ts, "120.1");
    store
        .add_reply(
            message(c, "130.1", "U2", "Frank", false, 130, "at 1"),
            thread("100.1", false),
            true,
            true,
        )
        .unwrap();
    assert_eq!(store.unread_replies(), (1, false));
    store
        .add_reply(
            message(c, "140.1", "", "", true, 140, "ok"),
            thread("100.1", false),
            true,
            true,
        )
        .unwrap();
    assert_eq!(store.unread_replies(), (0, false));
}

#[test]
fn followed_replies_list_unread_ones_first_and_unfollowed_ones_do_not_count() {
    let store = Store::in_memory().unwrap();
    lunch_thread(&store);
    let c = "C1";
    store
        .add_message(
            message(c, "200.1", "U1", "Alice", false, 200, "another"),
            true,
            false,
        )
        .unwrap();
    store
        .set_replies(c, "200.1", summary(1, 210, &["U1".into()], None))
        .unwrap();
    store
        .add_reply(
            message(c, "210.1", "U1", "Alice", false, 210, "x"),
            thread("200.1", false),
            true,
            true,
        )
        .unwrap();
    assert_eq!(store.unread_replies(), (0, false));
    assert_eq!(
        store.followed_replies(10).unwrap(),
        [("C1".to_string(), "100.1".to_string())]
    );
    store.set_following(c, "200.1", true).unwrap();
    store
        .add_reply(
            message(c, "220.1", "U1", "Alice", false, 220, "y"),
            thread("200.1", false),
            true,
            true,
        )
        .unwrap();
    store
        .set_replies(c, "100.1", summary(4, 300, &["U2".into()], None))
        .unwrap();
    let followed = store.followed_replies(10).unwrap();
    assert_eq!(
        followed.iter().map(|(_, p)| p.as_str()).collect::<Vec<_>>(),
        ["200.1", "100.1"]
    );
    assert_eq!(store.newest(c), Some(("200.1".to_string(), 200)));
    assert_eq!(
        store.newest_reply(c, "200.1"),
        Some(("220.1".to_string(), 220))
    );
    assert_eq!(store.oldest_in_chat(c), Some(("100.1".to_string(), 100)));
    store.set_following(c, "200.1", false).unwrap();
    assert_eq!(store.unread_replies(), (0, false));
    store.delete_chat(c).unwrap();
    assert!(store.replies_of(c, "100.1").is_none());
}

#[test]
fn a_chats_unread_followed_replies_and_the_newest_of_them() {
    let store = Store::in_memory().unwrap();
    let c = "C1";
    store
        .add_message(
            message(c, "100.1", "U1", "Alice", false, 100, "lunch?"),
            true,
            false,
        )
        .unwrap();
    store
        .add_message(
            message(c, "200.1", "U1", "Alice", false, 200, "plans?"),
            true,
            false,
        )
        .unwrap();
    assert_eq!(store.unread_replies_in(c), (0, None));
    store.set_following(c, "100.1", true).unwrap();
    store.set_following(c, "200.1", true).unwrap();
    store
        .add_reply(
            message(c, "150.1", "U2", "Frank", false, 150, "yes"),
            thread("100.1", false),
            true,
            true,
        )
        .unwrap();
    store
        .add_reply(
            message(c, "250.1", "U2", "Frank", false, 250, "at 1"),
            thread("200.1", false),
            true,
            true,
        )
        .unwrap();
    store
        .add_reply(
            message(c, "260.1", "U3", "Mei", false, 260, "me too"),
            thread("100.1", false),
            true,
            true,
        )
        .unwrap();
    assert_eq!(
        store.unread_replies_in(c),
        (3, Some(("100.1".to_string(), "260.1".to_string(), 260)))
    );
    store.set_replies_read(c, "100.1", "260.1", 0).unwrap();
    assert_eq!(
        store.unread_replies_in(c),
        (1, Some(("200.1".to_string(), "250.1".to_string(), 250)))
    );
    store.set_following(c, "200.1", false).unwrap();
    assert_eq!(store.unread_replies_in(c), (0, None));
}
