use super::support::message;
use crate::store::{ChatFacts, Message, Rewrite, STATUS_CHAT, Store, status};

#[test]
fn a_thread_with_a_file_is_attached() {
    let store = Store::in_memory().unwrap();
    let mail = |chat, id, ts, raw: &'static str| Message {
        kind: "mail",
        raw: Some(raw.as_bytes()),
        ..message(chat, id, "a@b", "A", false, ts, "")
    };
    store
        .add_message(mail("t1", "m1", 10, r#"{"attachments":[]}"#), false, false)
        .unwrap();
    store
        .add_message(
            mail(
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
        .add_message(mail("t2", "m3", 12, r#"{"attachments":[]}"#), false, false)
        .unwrap();
    assert!(store.has_attachments("t1").unwrap());
    assert!(!store.has_attachments("t2").unwrap());
    assert!(!store.has_attachments("t3").unwrap());
}

#[test]
fn status_posts_stay_out_of_the_chats_are_seen_and_go_after_a_day() {
    let store = Store::in_memory().unwrap();
    let poster = "7@lid";
    store
        .add_message(
            message(STATUS_CHAT, "p1", poster, "Alice", false, 100, "old"),
            true,
            true,
        )
        .unwrap();
    store
        .add_message(
            message(STATUS_CHAT, "p2", poster, "Alice", false, 200_000, "new"),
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
    store.add_message(m, false, true).unwrap();
    assert!(store.set_status(a, "m1", status::SENT).unwrap());
    assert!(store.set_status(a, "m1", status::READ).unwrap());
    assert!(!store.set_status(a, "m1", status::DELIVERED).unwrap());
    assert_eq!(
        store.message(a, "m1").unwrap().unwrap().status,
        status::READ
    );
    store
        .add_message(message(a, "m2", a, "", false, 11, "x"), false, true)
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
    store.add_message(m, false, true).unwrap();
    assert_eq!(
        store.raw(a, "m1").unwrap().unwrap(),
        (Some(b"bytes".to_vec()), String::new())
    );
    store.set_media(a, "m1", "/tmp/x.jpg").unwrap();
    assert_eq!(store.message(a, "m1").unwrap().unwrap().media, "/tmp/x.jpg");
    assert!(store.edit_message(a, "m1", "Photo: edited").unwrap());
    assert!(!store.edit_message(a, "nope", "x").unwrap());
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
    assert!(store.delete_message(a, "m1").unwrap());
    assert!(store.raw(a, "m1").unwrap().is_none());
}

#[test]
fn an_answer_keeps_what_it_quotes_and_where_it_is() {
    let store = Store::in_memory().unwrap();
    let a = "1@lid";
    store
        .add_message(message(a, "m1", a, "", false, 10, "you up?"), false, true)
        .unwrap();
    let mut answer = message(a, "m2", "", "", true, 11, "yes");
    answer.quoted = "you up?";
    answer.quoted_id = "m1";
    store.add_message(answer, false, true).unwrap();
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
fn reactions_gather_on_their_message() {
    let store = Store::in_memory().unwrap();
    let g = "9@g.us";
    store
        .add_message(message(g, "m1", "", "", true, 10, "who's in?"), true, true)
        .unwrap();
    assert!(store.set_reaction(g, "m1", "1@lid", "👍").unwrap());
    assert!(store.set_reaction(g, "m1", "2@lid", "👍").unwrap());
    assert!(store.set_reaction(g, "m1", "3@lid", "❤️").unwrap());
    assert_eq!(
        store.message(g, "m1").unwrap().unwrap().reactions,
        "👍 2 ❤️"
    );
    store.set_reaction(g, "m1", "2@lid", "❤️").unwrap();
    store.set_reaction(g, "m1", "1@lid", "").unwrap();
    assert_eq!(store.message(g, "m1").unwrap().unwrap().reactions, "❤️ 2");
    assert_eq!(store.message(g, "m1").unwrap().unwrap().reacted, "");
    store.set_reaction(g, "m1", "", "🙏").unwrap();
    assert_eq!(store.message(g, "m1").unwrap().unwrap().reacted, "🙏");
    store.set_reaction(g, "m1", "", "").unwrap();
    assert!(!store.set_reaction(g, "later", "1@lid", "😂").unwrap());
    store
        .add_message(message(g, "later", "", "", true, 11, "x"), true, false)
        .unwrap();
    assert_eq!(store.message(g, "later").unwrap().unwrap().reactions, "😂");
    store.delete_message(g, "m1").unwrap();
    assert_eq!(store.messages(g, 0, 10).unwrap().len(), 1);
}

#[test]
fn a_list_given_whole_replaces_what_was_held() {
    let store = Store::in_memory().unwrap();
    for (id, ts) in [("Dr1", 10), ("Dr2", 20)] {
        store
            .add_message(
                message("~scheduled", id, "U_ME", "", true, ts, "later"),
                true,
                false,
            )
            .unwrap();
    }
    assert!(
        store
            .rewrite(
                "~scheduled",
                "Dr2",
                Rewrite {
                    ts: 30,
                    text: "much later",
                    raw: b"{}"
                }
            )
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

fn labelled_thread(store: &Store) {
    store
        .add_message(
            message(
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
}

#[test]
fn a_mail_thread_keeps_its_labels_and_its_draft() {
    let store = Store::in_memory().unwrap();
    labelled_thread(&store);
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
}

#[test]
fn a_draft_alone_lists_apart() {
    let store = Store::in_memory().unwrap();
    labelled_thread(&store);
    store.set_draft("t2", true, "Hello").unwrap();
    let plans = ChatFacts {
        name: Some("Plans"),
        unread: Some(0),
        archived: Some(true),
        muted_until: None,
    };
    store.describe_chat("t2", true, plans).unwrap();
    store.set_kind("t2", "mail-draft", false).unwrap();
    store.set_last("t2", 50, "Draft: Hello").unwrap();
    assert_eq!(store.chat("t2").unwrap().unwrap().last, "Draft: Hello");
    assert!(store.archived(10).unwrap().is_empty());
    assert_eq!(store.chats(10, "").unwrap().len(), 1);
}

#[test]
fn a_reread_message_rewrites_the_last_line_and_refresh_last_undoes_a_set_one() {
    let store = Store::in_memory().unwrap();
    labelled_thread(&store);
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
