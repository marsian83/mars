use super::names::title;
use super::*;

fn message<'a>(
    chat: &'a str,
    id: &'a str,
    sender: &'a str,
    name: &'a str,
    me: bool,
    ts: i64,
    text: &'a str,
) -> Message<'a> {
    Message {
        chat,
        id,
        sender,
        sender_name: name,
        from_me: me,
        ts,
        kind: "text",
        text,
        quoted: "",
        quoted_id: "",
        status: status::SENT,
        raw: None,
    }
}

#[test]
fn names_as_whatsapp_gives_them() {
    // saved name; else the number; else their own name, marked; a member's own name before the number
    assert_eq!(
        title(
            "Alice Smith",
            "alice_99",
            "15555550100@s.whatsapp.net",
            "5@lid",
            false,
            false
        ),
        "Alice Smith"
    );
    assert_eq!(
        title(
            "",
            "alice_99",
            "15555550100@s.whatsapp.net",
            "5@lid",
            false,
            false
        ),
        "+15555550100"
    );
    assert_eq!(
        title(
            "",
            "alice_99",
            "15555550100@s.whatsapp.net",
            "5@lid",
            true,
            false
        ),
        "~\u{202f}alice_99"
    );
    assert_eq!(
        title("", "alice_99", "", "5@lid", false, false),
        "~\u{202f}alice_99"
    );
    assert_eq!(title("", "", "", "5@lid", false, false), "5");
    assert_eq!(title("Me", "", "", "5@lid", false, true), "Me (You)");
    assert_eq!(title("", "", "", "5@lid", false, true), "You");

    let store = Store::in_memory().unwrap();
    store.set_meta("account", "+15555550199").unwrap();
    store
        .add_message(
            &message("5@lid", "m1", "5@lid", "alice_99", false, 10, "hi"),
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
    // a name saved under their other id still names them
    store
        .set_person("15555550100@s.whatsapp.net", Some("Alice Smith"), None)
        .unwrap();
    let chat = store.chat("5@lid").unwrap().unwrap();
    assert_eq!(
        (chat.name.as_str(), chat.about.as_str()),
        ("Alice Smith", "")
    );
    // yourself
    store
        .add_message(
            &message("15555550199@s.whatsapp.net", "m2", "", "", true, 11, "note"),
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
    assert_eq!(fallback_name("155501:3@s.whatsapp.net"), "+155501");
    assert_eq!(fallback_name("1234@lid"), "1234");
}

#[test]
fn a_thread_with_a_file_is_attached() {
    let store = Store::in_memory().unwrap();
    let mail = |chat, id, ts, raw: &'static str| Message {
        kind: "mail",
        raw: Some(raw.as_bytes()),
        ..message(chat, id, "a@b", "A", false, ts, "")
    };
    store
        .add_message(&mail("t1", "m1", 10, r#"{"attachments":[]}"#), false, false)
        .unwrap();
    store
        .add_message(
            &mail(
                "t1",
                "m2",
                11,
                r#"{"attachments":[["menu.pdf","application/pdf",9]]}"#,
            ),
            false,
            false,
        )
        .unwrap();
    store
        .add_message(&mail("t2", "m3", 12, r#"{"attachments":[]}"#), false, false)
        .unwrap();
    assert!(store.has_attachments("t1").unwrap());
    assert!(!store.has_attachments("t2").unwrap());
    assert!(!store.has_attachments("t3").unwrap());
}

#[test]
fn unread_counts_and_resets() {
    let store = Store::in_memory().unwrap();
    let a = "1@lid";
    assert!(
        store
            .add_message(&message(a, "m1", a, "Alice", false, 10, "hi"), false, true)
            .unwrap()
    );
    assert!(
        store
            .add_message(
                &message(a, "m2", a, "Alice", false, 11, "there"),
                false,
                true
            )
            .unwrap()
    );
    // the same message again changes nothing
    assert!(
        !store
            .add_message(
                &message(a, "m2", a, "Alice", false, 11, "there"),
                false,
                true
            )
            .unwrap()
    );
    assert_eq!(store.unread(), 1); // chats, not messages
    let chat = store.chat(a).unwrap().unwrap();
    assert_eq!(
        (chat.name.as_str(), chat.unread, chat.last.as_str(), chat.ts),
        ("~\u{202f}Alice", 2, "there", 11)
    );
    assert_eq!(store.unread_messages(a).unwrap().len(), 2);
    // answering from any device reads the chat
    store
        .add_message(&message(a, "m3", "", "", true, 12, "yo"), false, true)
        .unwrap();
    assert_eq!(store.unread(), 0);
    assert_eq!(store.chat(a).unwrap().unwrap().last, "You: yo");
}

#[test]
fn history_does_not_count_as_unread_or_move_the_last_line_back() {
    let store = Store::in_memory().unwrap();
    let a = "1@lid";
    store
        .add_message(&message(a, "new", a, "", false, 100, "new"), false, true)
        .unwrap();
    store
        .add_message(&message(a, "old", a, "", false, 50, "old"), false, false)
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
            .add_message(&message(chat, id, chat, "", false, 10, "x"), false, true)
            .unwrap();
    }
    store
        .describe_chat("1@lid", false, None, None, Some(-1), None)
        .unwrap();
    store
        .describe_chat("2@lid", false, None, None, None, Some(true))
        .unwrap();
    store
        .describe_chat("3@lid", false, None, None, Some(now_ms() - 1000), None)
        .unwrap(); // a mute that ended
    assert_eq!(store.unread(), 2);
    // a chat the phone counts unread but has nothing here (older than the history) is left out
    store
        .describe_chat("5@lid", false, None, Some(7), None, None)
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
fn names_address_book_over_push_name_and_groups_say_who() {
    let store = Store::in_memory().unwrap();
    let g = "9@g.us";
    store
        .describe_chat(g, true, Some("Family"), None, None, None)
        .unwrap();
    store
        .add_message(
            &message(g, "m1", "5@lid", "alice_99", false, 10, "hello all"),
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
            &message(g, "m2", "5@lid", "alice_99", false, 11, "again"),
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
    // a person's name never lands on a chat row, and an empty name changes nothing
    store.set_person("5@lid", Some(""), Some("")).unwrap();
    assert_eq!(store.name_of("5@lid", "", true), "Alice Smith");
    assert_eq!(store.chats(10, "fam").unwrap().len(), 1);
    assert_eq!(store.chats(10, "zzz").unwrap().len(), 0);
    assert_eq!(store.chats(10, "%").unwrap().len(), 0);
    // a search also finds who there is no chat with yet, once, under the id they're kept by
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
            &message(chat, "m", "111222333444555@lid", "", false, 10, text),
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
    // everyone, in a group; a group of yours, by its digits
    store
        .describe_chat(
            "120363000000000001@g.us",
            true,
            Some("Hikers"),
            None,
            None,
            None,
        )
        .unwrap();
    let text = "@all see @120363000000000001";
    store
        .add_message(
            &message(chat, "e", "111222333444555@lid", "", false, 10, text),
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
    // in a chat with one person, "@all" is only words
    store
        .add_message(
            &message("1@lid", "a", "1@lid", "", false, 10, "@all"),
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
    // one that names you counts even muted, until read
    store
        .describe_chat(chat, true, Some("G"), None, Some(-1), None)
        .unwrap();
    store.set_read(chat).unwrap();
    assert_eq!(store.unread(), 0);
    store
        .add_message(
            &message(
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
fn quiet_groups_count_only_when_they_name_you() {
    let store = Store::in_memory().unwrap();
    store
        .add_message(&message("1", "a", "1", "", false, 10, "hi"), false, true)
        .unwrap();
    store
        .add_message(&message("-5", "a", "2", "", false, 10, "all"), true, true)
        .unwrap();
    assert_eq!(store.unread(), 2); // (as WhatsApp counts)
    store.quiet_groups();
    assert_eq!(store.unread(), 1);
    store.set_mentioned("-5").unwrap();
    assert_eq!(store.unread(), 2);
    store.set_read("-5").unwrap();
    store
        .add_message(&message("-5", "b", "2", "", false, 11, "more"), true, true)
        .unwrap();
    assert_eq!(store.unread(), 1);
    store.set_marked("-5", true, true).unwrap();
    assert_eq!(store.unread(), 2);
    // someone not among your contacts: shown, never counted (a chat there is: none made)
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
            .add_message(&message(chat, "m", chat, "", false, ts, "x"), false, false)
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
    // pinned first, the last pinned at the top
    store.set_pinned("1@lid", false, 100).unwrap();
    store.set_pinned("2@lid", false, 200).unwrap();
    assert_eq!(order(&store), ["2@lid", "1@lid", "3@lid"]);
    assert!(store.chat("1@lid").unwrap().unwrap().pinned);
    store.set_pinned("2@lid", false, 0).unwrap();
    assert_eq!(order(&store), ["1@lid", "3@lid", "2@lid"]);
    // marked unread counts as unread until read
    assert_eq!(store.unread(), 0);
    store.set_marked("3@lid", false, true).unwrap();
    assert_eq!(
        (store.unread(), store.chat("3@lid").unwrap().unwrap().marked),
        (1, true)
    );
    store.set_read("3@lid").unwrap();
    assert_eq!(store.unread(), 0);
    // archived: out of the list, into its own
    store
        .describe_chat("3@lid", false, None, None, None, Some(true))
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
fn receipts_keep_each_persons_first_times() {
    let store = Store::in_memory().unwrap();
    store
        .add_receipt("g@g.us", "m1", "a@lid", status::DELIVERED, 100)
        .unwrap();
    store
        .add_receipt("g@g.us", "m1", "a@lid", status::READ, 200)
        .unwrap();
    store
        .add_receipt("g@g.us", "m1", "a@lid", status::DELIVERED, 300)
        .unwrap(); // (again: kept)
    store
        .add_receipt("g@g.us", "m1", "b@lid", status::PLAYED, 150)
        .unwrap();
    let got = store.receipts("g@g.us", "m1").unwrap();
    assert_eq!(got.len(), 2);
    let a = got.iter().find(|r| r.0 == "a@lid").unwrap();
    assert_eq!((a.2, a.3, a.4), (100, 200, 0));
    let b = got.iter().find(|r| r.0 == "b@lid").unwrap();
    assert_eq!((b.2, b.3, b.4), (150, 150, 150)); // played is read and got
    assert_eq!(store.readers("g@g.us", "m1").unwrap(), 2);
    assert_eq!(store.readers("g@g.us", "m2").unwrap(), 0);
}

#[test]
fn status_posts_stay_out_of_the_chats_are_seen_and_go_after_a_day() {
    let store = Store::in_memory().unwrap();
    let poster = "7@lid";
    store
        .add_message(
            &message(STATUS_CHAT, "p1", poster, "Alice", false, 100, "old"),
            true,
            true,
        )
        .unwrap();
    store
        .add_message(
            &message(STATUS_CHAT, "p2", poster, "Alice", false, 200_000, "new"),
            true,
            true,
        )
        .unwrap();
    assert!(
        store.chats(10, "").unwrap().is_empty(),
        "a post is in no chat list"
    );
    assert_eq!(store.unread(), 0);
    assert!(store.set_seen(STATUS_CHAT, "p2").unwrap());
    assert!(!store.set_seen(STATUS_CHAT, "p2").unwrap(), "seen once");
    assert_eq!(
        store.message(STATUS_CHAT, "p2").unwrap().unwrap().status,
        status::READ
    );
    store.forget_before(STATUS_CHAT, 1000).unwrap();
    assert!(store.message(STATUS_CHAT, "p1").unwrap().is_none());
    assert!(store.message(STATUS_CHAT, "p2").unwrap().is_some());
}

#[test]
fn status_only_moves_forward() {
    let store = Store::in_memory().unwrap();
    let a = "1@lid";
    let mut m = message(a, "m1", "", "", true, 10, "hi");
    m.status = status::SENDING;
    store.add_message(&m, false, true).unwrap();
    assert!(store.set_status(a, "m1", status::SENT).unwrap());
    assert!(store.set_status(a, "m1", status::READ).unwrap());
    assert!(!store.set_status(a, "m1", status::DELIVERED).unwrap());
    assert_eq!(
        store.message(a, "m1").unwrap().unwrap().status,
        status::READ
    );
    // someone else's message has no status to move
    store
        .add_message(&message(a, "m2", a, "", false, 11, "x"), false, true)
        .unwrap();
    assert!(!store.set_status(a, "m2", status::READ).unwrap());
}

#[test]
fn edits_deletes_and_media() {
    let store = Store::in_memory().unwrap();
    let a = "1@lid";
    let mut m = message(a, "m1", a, "", false, 10, "Photo");
    m.kind = "image";
    m.raw = Some(b"bytes");
    store.add_message(&m, false, true).unwrap();
    assert_eq!(
        store.raw(a, "m1").unwrap().unwrap(),
        (Some(b"bytes".to_vec()), String::new())
    );
    store.set_media(a, "m1", "/tmp/x.jpg").unwrap();
    assert_eq!(store.message(a, "m1").unwrap().unwrap().media, "/tmp/x.jpg");
    assert!(store.edit_message(a, "m1", "Photo: edited").unwrap());
    assert!(!store.edit_message(a, "nope", "x").unwrap());
    // deleted for everyone: it stays, saying so, without what it held
    store.set_reaction(a, "m1", a, "👍").unwrap();
    assert!(store.revoke_message(a, "m1").unwrap());
    assert!(!store.revoke_message(a, "m1").unwrap());
    let left = store.message(a, "m1").unwrap().unwrap();
    assert_eq!(
        (left.kind.as_str(), left.text.as_str()),
        ("deleted", "This message was deleted")
    );
    assert_eq!(
        (left.media.as_str(), left.reactions.as_str(), left.edited),
        ("", "", false)
    );
    assert_eq!(store.raw(a, "m1").unwrap().unwrap(), (None, String::new()));
    assert_eq!(store.chat(a).unwrap().unwrap().last, "Message deleted");
    // deleted for us alone: gone
    assert!(store.delete_message(a, "m1").unwrap());
    assert!(store.raw(a, "m1").unwrap().is_none());
}

#[test]
fn an_answer_keeps_what_it_quotes_and_where_it_is() {
    let store = Store::in_memory().unwrap();
    let a = "1@lid";
    store
        .add_message(&message(a, "m1", a, "", false, 10, "you up?"), false, true)
        .unwrap();
    let mut answer = message(a, "m2", "", "", true, 11, "yes");
    answer.quoted = "you up?";
    answer.quoted_id = "m1";
    store.add_message(&answer, false, true).unwrap();
    assert!(store.revoke_message(a, "m1").unwrap());
    let shown = store.message(a, "m2").unwrap().unwrap();
    assert_eq!(
        (shown.quoted.as_str(), shown.quoted_id.as_str()),
        ("you up?", "m1")
    );
    assert!(store.revoke_message(a, "m2").unwrap());
    let shown = store.message(a, "m2").unwrap().unwrap();
    assert_eq!((shown.quoted.as_str(), shown.quoted_id.as_str()), ("", ""));
}

#[test]
fn a_voters_latest_choice_counts() {
    let store = Store::in_memory().unwrap();
    store
        .add_message(
            &message("c@s.whatsapp.net", "p1", "", "", true, 10, "Poll: lunch?"),
            false,
            true,
        )
        .unwrap();
    assert!(
        store
            .set_vote("c@s.whatsapp.net", "p1", "a@lid", &[vec![1, 2]], 200)
            .unwrap()
    );
    // an older one arriving late changes nothing
    store
        .set_vote("c@s.whatsapp.net", "p1", "a@lid", &[vec![3]], 100)
        .unwrap();
    store
        .set_vote("c@s.whatsapp.net", "p1", "", &[], 300)
        .unwrap();
    let mut votes = store.votes("c@s.whatsapp.net", "p1").unwrap();
    votes.sort();
    assert_eq!(votes[0].0, "");
    assert_eq!(votes[0].1, "You");
    assert!(votes[0].2.is_empty());
    assert_eq!(votes[1].2, vec!["0102".to_string()]);
    assert!(
        !store
            .set_vote("c@s.whatsapp.net", "nope", "a@lid", &[], 1)
            .unwrap()
    );
}

#[test]
fn reactions_gather_on_their_message() {
    let store = Store::in_memory().unwrap();
    let g = "9@g.us";
    store
        .add_message(&message(g, "m1", "", "", true, 10, "who's in?"), true, true)
        .unwrap();
    assert!(store.set_reaction(g, "m1", "1@lid", "👍").unwrap());
    assert!(store.set_reaction(g, "m1", "2@lid", "👍").unwrap());
    assert!(store.set_reaction(g, "m1", "3@lid", "❤️").unwrap());
    assert_eq!(
        store.message(g, "m1").unwrap().unwrap().reactions,
        "👍 2 ❤️"
    );
    // one changes theirs, one takes theirs back
    store.set_reaction(g, "m1", "2@lid", "❤️").unwrap();
    store.set_reaction(g, "m1", "1@lid", "").unwrap();
    assert_eq!(store.message(g, "m1").unwrap().unwrap().reactions, "❤️ 2");
    // ours, marked as ours
    assert_eq!(store.message(g, "m1").unwrap().unwrap().reacted, "");
    store.set_reaction(g, "m1", "", "🙏").unwrap();
    assert_eq!(store.message(g, "m1").unwrap().unwrap().reacted, "🙏");
    store.set_reaction(g, "m1", "", "").unwrap();
    // one to a message we don't hold is kept for when it comes, and says so
    assert!(!store.set_reaction(g, "later", "1@lid", "😂").unwrap());
    store
        .add_message(&message(g, "later", "", "", true, 11, "x"), true, false)
        .unwrap();
    assert_eq!(store.message(g, "later").unwrap().unwrap().reactions, "😂");
    store.delete_message(g, "m1").unwrap();
    assert_eq!(store.messages(g, 0, 10).unwrap().len(), 1);
}

#[test]
fn merging_two_ids_of_one_person() {
    let store = Store::in_memory().unwrap();
    let (pn, lid) = ("91@s.whatsapp.net", "7@lid");
    store
        .add_message(&message(pn, "old", pn, "", false, 10, "old"), false, false)
        .unwrap();
    store.set_person(pn, Some("Alice"), None).unwrap();
    store
        .describe_chat(pn, false, None, Some(2), Some(-1), None)
        .unwrap();
    store
        .add_message(&message(lid, "new", lid, "", false, 20, "new"), false, true)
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
    // someone with no name at all goes by their number, once we know it
    store
        .add_message(
            &message("9@g.us", "g1", "55@lid", "", false, 30, "hi"),
            true,
            true,
        )
        .unwrap();
    assert_eq!(store.messages("9@g.us", 0, 10).unwrap()[0].name, "55");
    store.set_alias("1555@s.whatsapp.net", "55@lid").unwrap();
    assert_eq!(store.messages("9@g.us", 0, 10).unwrap()[0].name, "+1555");
    // merging something we never had only carries the name
    store
        .set_person("92@s.whatsapp.net", Some("Bo"), None)
        .unwrap();
    store.merge_chat("92@s.whatsapp.net", "8@lid").unwrap();
    assert!(store.chat("8@lid").unwrap().is_none());
    assert_eq!(store.name_of("8@lid", "", false), "Bo");
}

#[test]
fn a_mail_thread_keeps_its_labels_its_draft_and_a_draft_alone_lists_apart() {
    let store = Store::in_memory().unwrap();
    store
        .add_message(
            &message(
                "t1",
                "m1",
                "alice@example.com",
                "Alice",
                false,
                10,
                "Lunch?",
            ),
            true,
            true,
        )
        .unwrap();
    store
        .set_labels("t1", &["Notes".into(), "Work/Clients".into()])
        .unwrap();
    store.set_draft("t1", true, "Friday then").unwrap();
    let chat = store.chat("t1").unwrap().unwrap();
    assert_eq!(
        (chat.labels.as_slice(), chat.draft.as_str()),
        (
            &["Notes".to_string(), "Work/Clients".to_string()][..],
            "Friday then"
        )
    );
    assert_eq!(
        (
            store.unread_labelled("Work/Clients"),
            store.unread_labelled("Work")
        ),
        (1, 0)
    );
    store.set_draft("t2", true, "Hello").unwrap();
    store
        .describe_chat("t2", true, Some("Plans"), Some(0), None, Some(true))
        .unwrap();
    store.set_kind("t2", "mail-draft", false).unwrap();
    store.set_last("t2", 50, "Draft: Hello").unwrap();
    assert_eq!(store.chat("t2").unwrap().unwrap().last, "Draft: Hello");
    assert!(store.archived(10).unwrap().is_empty());
    assert_eq!(store.chats(10, "").unwrap().len(), 1);
    assert!(store.reread("t1", "m1", "Lunch on Friday?", b"{}").unwrap());
    assert_eq!(
        store.chat("t1").unwrap().unwrap().last,
        "Alice: Lunch on Friday?"
    );
    assert!(!store.messages("t1", 0, 10).unwrap()[0].edited);
    store.set_last("t1", 99, "Draft: Friday then").unwrap();
    store.refresh_last("t1").unwrap();
    let chat = store.chat("t1").unwrap().unwrap();
    assert_eq!(
        (chat.ts, chat.last.as_str()),
        (10, "Alice: Lunch on Friday?")
    );
}

#[test]
fn replies_stay_under_their_message_and_count_apart() {
    let store = Store::in_memory().unwrap();
    store.quiet_groups();
    let c = "C1";
    store
        .add_message(
            &message(c, "100.1", "U1", "Alice", false, 100, "lunch?"),
            true,
            false,
        )
        .unwrap();
    store.set_person("U2", Some("Frank Brown"), None).unwrap();
    store
        .set_replies(c, "100.1", 2, 120, &["U2".into(), "U1".into()], Some(true))
        .unwrap();
    // a reply: in its replies, not in the chat, and never the chat's unread or last line
    assert!(
        store
            .add_reply(
                &message(c, "110.1", "U2", "Frank", false, 110, "yes"),
                "100.1",
                false,
                true,
                true
            )
            .unwrap()
    );
    assert!(
        !store
            .add_reply(
                &message(c, "110.1", "U2", "Frank", false, 110, "yes"),
                "100.1",
                false,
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
    // one sent to the chat too: in both, and it counts there
    store
        .add_reply(
            &message(c, "120.1", "U1", "Alice", false, 120, "where?"),
            "100.1",
            true,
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
    // the parent carries their summary, the repliers named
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
    // read elsewhere; then ours reads them
    store.set_replies_mentioned(c, "100.1").unwrap();
    assert_eq!(store.unread_replies(), (2, true));
    store.set_replies_read(c, "100.1", "120.1", 0).unwrap();
    assert_eq!(store.unread_replies(), (0, false));
    assert_eq!(store.replies_of(c, "100.1").unwrap().read_ts, "120.1");
    store
        .add_reply(
            &message(c, "130.1", "U2", "Frank", false, 130, "at 1"),
            "100.1",
            false,
            true,
            true,
        )
        .unwrap();
    assert_eq!(store.unread_replies(), (1, false));
    store
        .add_reply(
            &message(c, "140.1", "", "", true, 140, "ok"),
            "100.1",
            false,
            true,
            true,
        )
        .unwrap();
    assert_eq!(store.unread_replies(), (0, false));
    // unfollowed ones don't count, and the followed list puts unread ones first
    store
        .add_message(
            &message(c, "200.1", "U1", "Alice", false, 200, "another"),
            true,
            false,
        )
        .unwrap();
    store
        .set_replies(c, "200.1", 1, 210, &["U1".into()], None)
        .unwrap();
    store
        .add_reply(
            &message(c, "210.1", "U1", "Alice", false, 210, "x"),
            "200.1",
            false,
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
            &message(c, "220.1", "U1", "Alice", false, 220, "y"),
            "200.1",
            false,
            true,
            true,
        )
        .unwrap();
    store
        .set_replies(c, "100.1", 4, 300, &["U2".into()], None)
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
            &message(c, "100.1", "U1", "Alice", false, 100, "lunch?"),
            true,
            false,
        )
        .unwrap();
    store
        .add_message(
            &message(c, "200.1", "U1", "Alice", false, 200, "plans?"),
            true,
            false,
        )
        .unwrap();
    assert_eq!(store.unread_replies_in(c), (0, None));
    store.set_following(c, "100.1", true).unwrap();
    store.set_following(c, "200.1", true).unwrap();
    store
        .add_reply(
            &message(c, "150.1", "U2", "Frank", false, 150, "yes"),
            "100.1",
            false,
            true,
            true,
        )
        .unwrap();
    store
        .add_reply(
            &message(c, "250.1", "U2", "Frank", false, 250, "at 1"),
            "200.1",
            false,
            true,
            true,
        )
        .unwrap();
    store
        .add_reply(
            &message(c, "260.1", "U3", "Mei", false, 260, "me too"),
            "100.1",
            false,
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

#[test]
fn a_list_given_whole_replaces_what_was_held() {
    let store = Store::in_memory().unwrap();
    for (id, ts) in [("Dr1", 10), ("Dr2", 20)] {
        store
            .add_message(
                &message("~scheduled", id, "U_ME", "", true, ts, "later"),
                true,
                false,
            )
            .unwrap();
    }
    assert!(
        store
            .rewrite("~scheduled", "Dr2", 30, "much later", b"{}")
            .unwrap()
    );
    let row = store.message("~scheduled", "Dr2").unwrap().unwrap();
    assert_eq!(
        (row.ts, row.text.as_str(), row.edited),
        (30, "much later", false)
    );
    assert_eq!(
        store.keep_only("~scheduled", &["Dr2".to_string()]).unwrap(),
        ["Dr1"]
    );
    assert_eq!(store.messages("~scheduled", 0, 10).unwrap().len(), 1);
}

#[test]
fn a_chats_person_company_and_members_and_a_loud_group() {
    let store = Store::in_memory().unwrap();
    store.quiet_groups();
    store
        .add_message(
            &message("D1", "1.0", "U1", "", false, 10, "hi"),
            false,
            false,
        )
        .unwrap();
    store
        .set_details("D1", Some("U1"), Some("Acme"), None)
        .unwrap();
    store
        .add_message(&message("C1", "1.0", "U1", "", false, 10, "hi"), true, true)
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
    // a search's rows have them too
    store.set_person("U9", Some("Zed"), None).unwrap();
    assert_eq!(store.chats(10, "zed").unwrap()[0].person, "");
}
