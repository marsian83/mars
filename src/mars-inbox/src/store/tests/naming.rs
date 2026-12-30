use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use super::support::{message, names};
use crate::lock::lock;
use crate::store::names::title;
use crate::store::{ChatFacts, Store, fallback_name};

#[test]
fn titles_follow_saved_name_then_number_then_own_name() {
    let number = "15555550100@s.whatsapp.net";
    assert_eq!(
        title(
            &names("Alice Smith", "alice_99", number),
            "5@lid",
            false,
            false
        ),
        "Alice Smith"
    );
    assert_eq!(
        title(&names("", "alice_99", number), "5@lid", false, false),
        "+15555550100"
    );
    assert_eq!(
        title(&names("", "alice_99", number), "5@lid", true, false),
        "~\u{202f}alice_99"
    );
    assert_eq!(
        title(&names("", "alice_99", ""), "5@lid", false, false),
        "~\u{202f}alice_99"
    );
    assert_eq!(title(&names("", "", ""), "5@lid", false, false), "5");
    assert_eq!(
        title(&names("Me", "", ""), "5@lid", false, true),
        "Me (You)"
    );
    assert_eq!(title(&names("", "", ""), "5@lid", false, true), "You");
}

#[test]
fn a_chat_is_named_by_its_other_id_and_shows_what_they_call_themselves() {
    let store = Store::in_memory().unwrap();
    store.set_meta("account", "+15555550199").unwrap();
    store
        .add_message(
            message("5@lid", "m1", "5@lid", "alice_99", false, 10, "hi"),
            false,
            true,
        )
        .unwrap();
    store
        .set_person("15555550100@s.whatsapp.net", None, None)
        .unwrap();
    store
        .set_alias("15555550100@s.whatsapp.net", "5@lid")
        .unwrap();
    let chat = store.chat("5@lid").unwrap().unwrap();
    assert_eq!(
        (chat.name.as_str(), chat.about.as_str()),
        ("+15555550100", "~\u{202f}alice_99")
    );
    store
        .set_person("15555550100@s.whatsapp.net", Some("Alice Smith"), None)
        .unwrap();
    let chat = store.chat("5@lid").unwrap().unwrap();
    assert_eq!(
        (chat.name.as_str(), chat.about.as_str()),
        ("Alice Smith", "")
    );
}

#[test]
fn a_person_with_no_chat_yet_is_named_under_either_id() {
    let store = Store::in_memory().unwrap();
    store
        .set_person("15555550100@s.whatsapp.net", Some("Alice Smith"), None)
        .unwrap();
    store
        .set_alias("15555550100@s.whatsapp.net", "5@lid")
        .unwrap();
    assert!(store.chat("5@lid").unwrap().is_none());
    for id in ["5@lid", "15555550100@s.whatsapp.net"] {
        let chat = store.person_chat(id).unwrap();
        assert_eq!((chat.id.as_str(), chat.name.as_str()), (id, "Alice Smith"));
    }
    assert!(store.person_chat("9@lid").is_none());
    assert!(store.person_chat("1-2@g.us").is_none());
}

#[test]
fn your_own_chat_is_named_you() {
    let store = Store::in_memory().unwrap();
    store.set_meta("account", "+15555550199").unwrap();
    store
        .add_message(
            message("15555550199@s.whatsapp.net", "m2", "", "", true, 11, "note"),
            false,
            true,
        )
        .unwrap();
    assert_eq!(
        store
            .chat("15555550199@s.whatsapp.net")
            .unwrap()
            .unwrap()
            .name,
        "You"
    );
}

#[test]
fn a_chat_with_no_name_goes_by_its_number_or_id() {
    assert_eq!(fallback_name("155501:3@s.whatsapp.net"), "+155501");
    assert_eq!(fallback_name("1234@lid"), "1234");
}

#[test]
fn names_address_book_over_push_name_and_groups_say_who() {
    let store = Store::in_memory().unwrap();
    let g = "9@g.us";
    store
        .describe_chat(g, true, ChatFacts::named(Some("Family")))
        .unwrap();
    store
        .add_message(
            message(g, "m1", "5@lid", "alice_99", false, 10, "hello all"),
            true,
            true,
        )
        .unwrap();
    assert_eq!(store.chat(g).unwrap().unwrap().last, "alice_99: hello all");
    store
        .set_person("5@lid", Some("Alice Smith"), None)
        .unwrap();
    store
        .add_message(
            message(g, "m2", "5@lid", "alice_99", false, 11, "again"),
            true,
            true,
        )
        .unwrap();
    let chat = store.chat(g).unwrap().unwrap();
    assert_eq!(
        (chat.name.as_str(), chat.last.as_str(), chat.group),
        ("Family", "Alice: again", true)
    );
    assert_eq!(store.messages(g, 0, 10).unwrap()[0].name, "Alice Smith");
    assert_eq!(store.name_of("5@lid", "", true), "Alice Smith");
    store.set_person("5@lid", Some(""), Some("")).unwrap();
    assert_eq!(store.name_of("5@lid", "", true), "Alice Smith");
    assert_eq!(store.chats(10, "fam").unwrap().len(), 1);
    assert_eq!(store.chats(10, "zzz").unwrap().len(), 0);
    assert_eq!(store.chats(10, "%").unwrap().len(), 0);
    store
        .set_person("77@lid", Some("Alice Davies"), None)
        .unwrap();
    store
        .set_person("9177@s.whatsapp.net", Some("Alice Davies"), None)
        .unwrap();
    store.merge_chat("9177@s.whatsapp.net", "77@lid").unwrap();
    let found = store.chats(10, "alice").unwrap();
    assert_eq!(
        found
            .iter()
            .map(|c| (c.id.as_str(), c.ts))
            .collect::<Vec<_>>(),
        [("77@lid", 0), ("5@lid", 0)]
    );
    assert_eq!(store.chats(10, "").unwrap().len(), 1);
}

#[test]
fn mentions_read_as_names() {
    let store = Store::in_memory().unwrap();
    store.set_meta("account", "+15555550199").unwrap();
    store.set_meta("lid", "555000000000001").unwrap();
    store
        .set_person("111222333444555@lid", Some("Alice"), None)
        .unwrap();
    store
        .set_person("222333444555666@lid", None, Some("Frank"))
        .unwrap();
    store
        .set_person("15555550100@s.whatsapp.net", None, None)
        .unwrap();
    store
        .set_alias("15555550100@s.whatsapp.net", "333444555666777@lid")
        .unwrap();
    let text = "@111222333444555 and @222333444555666, @333444555666777 @15555550101 \
                @555000000000001 @15555550199 @999888777666555 a@12345678";
    let chat = "1@g.us";
    store
        .add_message(
            message(chat, "m", "111222333444555@lid", "", false, 10, text),
            true,
            true,
        )
        .unwrap();
    let shown = store.message(chat, "m").unwrap().unwrap();
    assert_eq!(
        shown.text,
        "@Alice and @~\u{202f}Frank, @+15555550100 @+15555550101 @You @You @999888777666555 a@12345678"
    );
    assert_eq!(shown.mentions.len(), 7);
    assert!(store.chat(chat).unwrap().unwrap().last.contains("@Alice"));
    assert_eq!(shown.mention_ids[0], "111222333444555@lid");
    assert!(shown.for_you);
}

#[test]
fn everyone_in_a_group_and_a_group_by_its_digits_read_as_names() {
    let store = Store::in_memory().unwrap();
    let chat = "1@g.us";
    store
        .describe_chat(
            "120363000000000001@g.us",
            true,
            ChatFacts::named(Some("Hikers")),
        )
        .unwrap();
    let text = "@all see @120363000000000001";
    store
        .add_message(
            message(chat, "e", "111222333444555@lid", "", false, 10, text),
            true,
            false,
        )
        .unwrap();
    let shown = store.message(chat, "e").unwrap().unwrap();
    assert_eq!(
        (shown.text.as_str(), shown.for_you),
        ("@all see @Hikers", true)
    );
    assert_eq!(shown.mention_ids, ["", "120363000000000001@g.us"]);
}

#[test]
fn all_is_only_words_in_a_chat_with_one_person() {
    let store = Store::in_memory().unwrap();
    store
        .add_message(
            message("1@lid", "a", "1@lid", "", false, 10, "@all"),
            false,
            false,
        )
        .unwrap();
    assert!(
        store
            .message("1@lid", "a")
            .unwrap()
            .unwrap()
            .mentions
            .is_empty()
    );
}

#[test]
fn a_mention_of_you_counts_even_while_muted_until_read() {
    let store = Store::in_memory().unwrap();
    store.set_meta("account", "+15555550199").unwrap();
    store.set_meta("lid", "555000000000001").unwrap();
    let chat = "1@g.us";
    store
        .describe_chat(
            chat,
            true,
            ChatFacts {
                name: Some("G"),
                muted_until: Some(-1),
                ..ChatFacts::default()
            },
        )
        .unwrap();
    store.set_read(chat).unwrap();
    assert_eq!(store.unread(), 0);
    store
        .add_message(
            message(
                chat,
                "n",
                "111222333444555@lid",
                "",
                false,
                11,
                "@555000000000001",
            ),
            true,
            true,
        )
        .unwrap();
    assert_eq!(store.unread(), 0);
    store.set_mentioned(chat).unwrap();
    assert_eq!(
        (store.unread(), store.chat(chat).unwrap().unwrap().mentioned),
        (1, true)
    );
    store.set_read(chat).unwrap();
    assert_eq!(store.unread(), 0);
}

#[test]
fn merging_two_ids_of_one_person() {
    let store = Store::in_memory().unwrap();
    let (pn, lid) = ("91@s.whatsapp.net", "7@lid");
    store
        .add_message(message(pn, "old", pn, "", false, 10, "old"), false, false)
        .unwrap();
    store.set_person(pn, Some("Alice"), None).unwrap();
    store
        .describe_chat(
            pn,
            false,
            ChatFacts {
                unread: Some(2),
                muted_until: Some(-1),
                ..ChatFacts::default()
            },
        )
        .unwrap();
    store
        .add_message(message(lid, "new", lid, "", false, 20, "new"), false, true)
        .unwrap();
    store.merge_chat(pn, lid).unwrap();
    assert!(store.chat(pn).unwrap().is_none());
    let chat = store.chat(lid).unwrap().unwrap();
    assert_eq!(
        (
            chat.name.as_str(),
            chat.unread,
            chat.last.as_str(),
            chat.muted
        ),
        ("Alice", 3, "new", true)
    );
    assert_eq!(store.messages(lid, 0, 10).unwrap().len(), 2);
    assert_eq!(store.messages(lid, 0, 10).unwrap()[0].name, "Alice");
    store
        .add_message(
            message("9@g.us", "g1", "55@lid", "", false, 30, "hi"),
            true,
            true,
        )
        .unwrap();
    assert_eq!(store.messages("9@g.us", 0, 10).unwrap()[0].name, "55");
    store.set_alias("1555@s.whatsapp.net", "55@lid").unwrap();
    assert_eq!(store.messages("9@g.us", 0, 10).unwrap()[0].name, "+1555");
    store
        .set_person("92@s.whatsapp.net", Some("Bo"), None)
        .unwrap();
    store.merge_chat("92@s.whatsapp.net", "8@lid").unwrap();
    assert!(store.chat("8@lid").unwrap().is_none());
    assert_eq!(store.name_of("8@lid", "", false), "Bo");
}

fn steps_to_look_up_one_among(others: u32) -> u64 {
    let store = Store::in_memory().unwrap();
    for other in 0..others {
        let id = format!("{other}@lid");
        store.set_person(&id, Some("Bob"), None).unwrap();
    }
    store.set_person("alice@lid", Some("Alice"), None).unwrap();
    store
        .set_alias("15555550100@s.whatsapp.net", "alice@lid")
        .unwrap();
    let steps = Arc::new(AtomicU64::new(0));
    let counted = Arc::clone(&steps);
    lock(&store.db)
        .progress_handler(
            1,
            Some(move || {
                counted.fetch_add(1, Ordering::Relaxed);
                false
            }),
        )
        .unwrap();
    for id in ["alice@lid", "15555550100@s.whatsapp.net", ""] {
        store.name_of(id, "", false);
        store.other_id(id);
    }
    steps.load(Ordering::Relaxed)
}

#[test]
fn looking_one_person_up_does_not_read_everyone_else() {
    let few = steps_to_look_up_one_among(10);
    let many = steps_to_look_up_one_among(2000);
    assert!(many < few * 2, "{few} steps among 10, {many} among 2000");
}

#[test]
fn an_empty_id_is_nobody() {
    let store = Store::in_memory().unwrap();
    store
        .set_person("15555550100@s.whatsapp.net", Some("Alice"), None)
        .unwrap();
    assert!(!store.has_number(""));
    assert_eq!(store.other_id(""), None);
}
