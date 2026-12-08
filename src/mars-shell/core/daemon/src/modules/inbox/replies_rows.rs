use serde_json::{Map, Value, json};

use super::look::{self, int, text};
use super::markup;
use crate::util::py;

const MILLISECONDS_PER_SECOND: i64 = 1000;
const PARENT_WORDS_SHOWN: usize = 60;
const NO_PARENT_WORDS: &str = "replied to a thread";

pub(super) fn count_line(count: i64) -> String {
    if count == 1 {
        "1 reply".into()
    } else {
        format!("{count} replies")
    }
}

pub(super) fn summary(m: &Map<String, Value>) -> Option<Value> {
    let count = int(Some(m.get("replies")?));
    if count <= 0 {
        return Some(Value::Null);
    }
    Some(json!({
        "count": count,
        "people": look::faces(m.get("repliers")),
        "last_at": int(m.get("last_reply")) * MILLISECONDS_PER_SECOND,
        "unread": int(m.get("unread_replies")),
        "following": py::truthy_opt(m.get("following")),
    }))
}

fn parent_words(parent: &Map<String, Value>) -> Option<String> {
    let words = look::plain(text(parent, "text"));
    if words.is_empty() {
        return None;
    }
    let mut shown: String = words.chars().take(PARENT_WORDS_SHOWN).collect();
    if words.chars().count() > PARENT_WORDS_SHOWN {
        shown.push('…');
    }
    Some(shown)
}

pub(super) fn in_chat_line(parent: Option<&Map<String, Value>>) -> String {
    match parent.and_then(parent_words) {
        Some(words) => format!("{NO_PARENT_WORDS}: {words}"),
        None => NO_PARENT_WORDS.into(),
    }
}

pub(super) fn in_chat_rich(parent: Option<&Map<String, Value>>) -> String {
    let Some((parent, words)) = parent.and_then(|p| Some((p, parent_words(p)?))) else {
        return NO_PARENT_WORDS.into();
    };
    format!(
        "{NO_PARENT_WORDS}: {}",
        markup::message_rich(&words, parent)
    )
}

pub(super) fn parent_of(m: &Map<String, Value>) -> &str {
    if text(m, "origin").is_empty() {
        text(m, "parent")
    } else {
        ""
    }
}
