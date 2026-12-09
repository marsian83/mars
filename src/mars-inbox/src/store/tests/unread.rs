use super::support::message;
use crate::store::{ChatFacts, Store, now_ms};

#[test]
fn unread_counts_and_resets() {
    let store = Store::in_memory().unwrap();
    let a = "1@lid";
    assert!(
        store
            .add_message(message(a, "m1", a, "Alice", false, 10, "hi"), false, true)
            .unwrap()
    );
    assert!(
        store
            .add_message(
                message(a, "m2", a, "Alice", false, 11, "there"),
                false,
                true
            )
            .unwrap()
    );
    assert!(
        !store
            .add_message(
                message(a, "m2", a, "Alice", false, 11, "there"),
                false,
                true
            )
            .unwrap()
    );
    assert_eq!(store.unread(), 1);
    let chat = store.chat(a).unwrap().unwrap();
    assert_eq!(
        (chat.name.as_str(), chat.unread, chat.last.as_str(), chat.ts),
        ("~\u{202f}Alice", 2, "there", 11)
    );
    assert_eq!(store.unread_messages(a).unwrap().len(), 2);
    store
        .add_message(message(a, "m3", "", "", true, 12, "yo"), false, true)
        .unwrap();
    assert_eq!(store.unread(), 0);
    assert_eq!(store.chat(a).unwrap().unwrap().last, "You: yo");
}

#[test]
fn history_does_not_count_as_unread_or_move_the_last_line_back() {
    let store = Store::in_memory().unwrap();
    let a = "1@lid";
    store
        .add_message(message(a, "new", a, "", false, 100, "new"), false, true)
        .unwrap();
    store
        .add_message(message(a, "old", a, "", false, 50, "old"), false, false)
        .unwrap();
    let chat = store.chat(a).unwrap().unwrap();
    assert_eq!((chat.unread, chat.last.as_str(), chat.ts), (1, "new", 100));
    let shown = store.messages(a, 0, 10).unwrap();
    assert_eq!(
        shown.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
        ["old", "new"]
    );
    assert_eq!(store.messages(a, 99, 10).unwrap().len(), 1);
    assert_eq!(store.messages(a, 100, 10).unwrap().len(), 2);
}

#[test]
fn muted_and_archived_chats_stay_out_of_the_count() {
    let store = Store::in_memory().unwrap();
    for (chat, id) in [
        ("1@lid", "a"),
        ("2@lid", "b"),
        ("3@lid", "c"),
        ("4@lid", "d"),
    ] {
        store
            .add_message(message(chat, id, chat, "", false, 10, "x"), false, true)
            .unwrap();
    }
    store
        .describe_chat("1@lid", false, ChatFacts::muted_until(-1))
        .unwrap();
    store
        .describe_chat("2@lid", false, ChatFacts::archived(true))
        .unwrap();
    store
        .describe_chat("3@lid", false, ChatFacts::muted_until(now_ms() - 1000))
        .unwrap();
    assert_eq!(store.unread(), 2);
    store
        .describe_chat("5@lid", false, ChatFacts::unread(7))
        .unwrap();
    assert_eq!(store.unread(), 2);
    assert!(store.muted("1@lid"));
    assert!(!store.muted("3@lid"));
    let listed: Vec<String> = store
        .chats(10, "")
        .unwrap()
        .into_iter()
        .map(|c| c.id)
        .collect();
    assert!(!listed.contains(&"2@lid".to_string()));
    assert_eq!(listed.len(), 3);
}

#[test]
fn quiet_groups_count_only_when_they_name_you() {
    let store = Store::in_memory().unwrap();
    store
        .add_message(message("1", "a", "1", "", false, 10, "hi"), false, true)
        .unwrap();
    store
        .add_message(message("-5", "a", "2", "", false, 10, "all"), true, true)
        .unwrap();
    assert_eq!(store.unread(), 2);
    store.quiet_groups();
    assert_eq!(store.unread(), 1);
    store.set_mentioned("-5").unwrap();
    assert_eq!(store.unread(), 2);
    store.set_read("-5").unwrap();
    store
        .add_message(message("-5", "b", "2", "", false, 11, "more"), true, true)
        .unwrap();
    assert_eq!(store.unread(), 1);
    store.set_marked("-5", true, true).unwrap();
    assert_eq!(store.unread(), 2);
    store.set_stranger("7", true).unwrap();
    assert!(store.chat("7").unwrap().is_none());
    store.set_stranger("1", true).unwrap();
    assert_eq!(store.unread(), 1);
    assert!(store.chat("1").unwrap().unwrap().stranger);
}

#[test]
fn pinned_first_marked_counts_archived_apart() {
    let store = Store::in_memory().unwrap();
    for (chat, ts) in [("1@lid", 10), ("2@lid", 20), ("3@lid", 30)] {
        store
            .add_message(message(chat, "m", chat, "", false, ts, "x"), false, false)
            .unwrap();
    }
    let order = |store: &Store| {
        store
            .chats(10, "")
            .unwrap()
            .into_iter()
            .map(|c| c.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(order(&store), ["3@lid", "2@lid", "1@lid"]);
    store.set_pinned("1@lid", false, 100).unwrap();
    store.set_pinned("2@lid", false, 200).unwrap();
    assert_eq!(order(&store), ["2@lid", "1@lid", "3@lid"]);
    assert!(store.chat("1@lid").unwrap().unwrap().pinned);
    store.set_pinned("2@lid", false, 0).unwrap();
    assert_eq!(order(&store), ["1@lid", "3@lid", "2@lid"]);
    assert_eq!(store.unread(), 0);
    store.set_marked("3@lid", false, true).unwrap();
    assert_eq!(
        (store.unread(), store.chat("3@lid").unwrap().unwrap().marked),
        (1, true)
    );
    store.set_read("3@lid").unwrap();
    assert_eq!(store.unread(), 0);
    store
        .describe_chat("3@lid", false, ChatFacts::archived(true))
        .unwrap();
    assert_eq!(order(&store), ["1@lid", "2@lid"]);
    assert_eq!(
        store
            .archived(10)
            .unwrap()
            .into_iter()
            .map(|c| c.id)
            .collect::<Vec<_>>(),
        ["3@lid"]
    );
}

#[test]
fn a_chats_person_company_and_members_and_a_loud_group() {
    let store = Store::in_memory().unwrap();
    store.quiet_groups();
    store
        .add_message(
            message("D1", "1.0", "U1", "", false, 10, "hi"),
            false,
            false,
        )
        .unwrap();
    store
        .set_details("D1", Some("U1"), Some("Acme"), None)
        .unwrap();
    store
        .add_message(message("C1", "1.0", "U1", "", false, 10, "hi"), true, true)
        .unwrap();
    store.set_details("C1", None, None, Some(42)).unwrap();
    let (dm, channel) = (
        store.chat("D1").unwrap().unwrap(),
        store.chat("C1").unwrap().unwrap(),
    );
    assert_eq!(
        (dm.person.as_str(), dm.org.as_str(), dm.members),
        ("U1", "Acme", 0)
    );
    assert_eq!(
        (channel.person.as_str(), channel.members, channel.loud),
        ("", 42, false)
    );
    assert_eq!(store.unread(), 0);
    store.set_loud("C1", true).unwrap();
    assert_eq!(store.unread(), 1);
    assert!(store.chat("C1").unwrap().unwrap().loud);
    store.set_mention("C1", true).unwrap();
    store.set_loud("C1", false).unwrap();
    assert_eq!(store.unread(), 1);
    store.set_mention("C1", false).unwrap();
    assert_eq!(
        (store.unread(), store.chat("C1").unwrap().unwrap().unread),
        (0, 1)
    );
    store.set_person("U9", Some("Zed"), None).unwrap();
    assert_eq!(store.chats(10, "zed").unwrap()[0].person, "");
}
