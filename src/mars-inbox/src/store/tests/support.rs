use crate::store::names::Names;
use crate::store::{Message, Thread, status};

#[expect(
    clippy::too_many_arguments,
    reason = "a message's fields, in the order the tests read them"
)]
pub(super) fn message<'a>(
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

pub(super) fn names(saved: &str, own: &str, number: &str) -> Names {
    Names {
        saved: saved.to_string(),
        own: own.to_string(),
        number: number.to_string(),
    }
}

pub(super) fn thread(parent: &str, in_chat: bool) -> Thread<'_> {
    Thread { parent, in_chat }
}
