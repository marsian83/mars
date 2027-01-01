use serde_json::{Value, json};

use super::super::look::{self, int, text};
use super::super::places::Maps;
use super::super::{availability, bubble, elsewhere, replies_rows};
use super::about::Doing;
use super::msg::drawn_map;
use super::{Bubble, Item, Msg, Thread};
use crate::util::py;

const FIELDS_FOLLOWING_THE_CHAT: [&str; 5] = ["name", "picture", "labels", "draft", "huddle"];

impl Thread {
    #[cfg(test)]
    pub(super) fn has_messages(&self) -> bool {
        !self.bubbles.is_empty()
    }

    pub(super) fn shown_message(&self, id: &str, b: &Bubble, maps: &Maps) -> Msg {
        let mut row = b.msg.clone();
        row.extend(b.shown.clone());
        if let Some((latitude, longitude)) = drawn_map(&b.msg) {
            row.insert("map_tiles".into(), maps.shown(latitude, longitude).into());
        }
        if let Some(asked) = self.asked_fetches.get(id) {
            row.insert("fetching".into(), true.into());
            row.insert("stamp".into(), asked.asked_for.stamp().into());
            row.remove("ticks");
            row.insert("progress".into(), asked.share().into());
        }
        row
    }

    fn row_of(&self, id: &str, maps: &Maps, now: i64) -> Value {
        let b = &self.bubbles[id];
        let mut row = self.shown_message(id, b, maps);
        row.insert("type".into(), "msg".into());
        row.insert("run".into(), b.run.into());
        if let Some(first) = &b.shown_first_as {
            row.insert("list_id".into(), first.as_str().into());
        }
        if let Some(summary) = replies_rows::summary(&b.msg) {
            row.insert("replies".into(), summary);
        }
        if !self.is_replies() && py::truthy_opt(b.msg.get("in_chat")) {
            let parent = self.bubbles.get(text(&b.msg, "parent")).map(|p| &p.msg);
            row.insert(
                "in_chat_line".into(),
                replies_rows::in_chat_line(parent).into(),
            );
            row.insert(
                "in_chat_rich".into(),
                replies_rows::in_chat_rich(parent).into(),
            );
        }
        elsewhere::dress(&mut row, &b.msg, now, &self.tz);
        availability::dress_sender(&mut row, &b.msg);
        if let Some(members) = &b.album_members {
            let grid: Vec<Value> = members
                .iter()
                .skip(1)
                .filter_map(|m| Some((m, self.bubbles.get(m)?)))
                .map(|(m, member)| Value::Object(self.shown_message(m, member, maps)))
                .collect();
            row.insert("grid".into(), grid.into());
        }
        Value::Object(row)
    }

    fn in_topic(&self, id: &str, topic: Option<i64>) -> bool {
        topic.is_none_or(|topic| {
            self.bubbles
                .get(id)
                .is_some_and(|b| int(b.msg.get("topic")) == topic)
        })
    }

    pub(in super::super) fn rows(&self, now: i64, maps: &Maps, topic: Option<i64>) -> Vec<Value> {
        let mut out: Vec<Value> = Vec::with_capacity(self.items.len() + 3);
        if self.is_replies() {
            out.extend(self.head_rows(maps));
        }
        let mut day: Option<Value> = None;
        for item in &self.items {
            match item {
                Item::Day { n, ts } => {
                    let line = json!({"id": format!("#day/{n}"), "type": "day", "text": look::day_name(*ts, now, &self.tz)});
                    if topic.is_some() {
                        day = Some(line);
                    } else {
                        out.push(line);
                    }
                }
                Item::Unread { count } => {
                    out.extend(day.take());
                    out.push(
                        json!({"id": "#unread", "type": "unread", "text": self.unread_line(*count)}),
                    );
                }
                Item::Msg(id) if self.in_topic(id, topic) => {
                    out.extend(day.take());
                    out.push(self.row_of(id, maps, now));
                }
                Item::Msg(_) => {}
            }
        }

        if let Some(typist) = self.about.typist() {
            out.push(Value::Object(self.typing_row(typist)));
        }
        out
    }

    fn typing_row(&self, typist: &Doing) -> Msg {
        let mut row = Msg::new();
        row.insert("id".into(), "#typing".into());
        row.insert("type".into(), "typing".into());
        if py::truthy_opt(self.chat.get("group")) {
            row.insert("who".into(), typist.name.as_str().into());
            row.insert("avatar".into(), typist.picture.as_str().into());
            row.insert("hue".into(), bubble::hue(&typist.person).into());
        }
        row
    }

    pub(in super::super) fn state(&self) -> Value {
        let pins: Vec<Value> = self.pins.iter().map(|pin| json!({"id": pin.id, "line": if pin.line.is_empty() { "A message" } else { &pin.line }})).collect();
        let labels = self
            .chat
            .get("labels")
            .cloned()
            .unwrap_or_else(|| json!([]));
        json!({"loading": self.loading(), "more": self.more, "older_failed": self.older_failed(), "about": self.about.text(), "typing": self.about.typing(),
               "newer": self.away.newer, "not_found": self.away.not_found, "not_reached": self.away.not_reached,
               "chat": Value::Object(self.chat.clone()), "pins": pins, "labels": labels})
    }

    pub(in super::super) fn chat_changed(&mut self, chat: &Msg) -> bool {
        let mut changed = false;
        for field in FIELDS_FOLLOWING_THE_CHAT {
            let Some(now) = chat.get(field) else {
                continue;
            };
            if field == "name" && now.as_str().is_none_or(|name| name.trim().is_empty()) {
                continue;
            }
            if self.chat.get(field) != Some(now) {
                self.chat.insert(field.into(), now.clone());
                changed = true;
            }
        }
        changed
    }

    #[cfg(test)]
    pub(super) fn snapshot(&self, now: i64) -> Value {
        let mut out = Vec::new();
        for item in &self.items {
            out.push(match item {
                Item::Day { ts, .. } => json!(["day", look::day_name(*ts, now, &self.tz)]),
                Item::Unread { count } => json!(["unread", self.unread_line(*count)]),
                Item::Msg(id) => {
                    let b = &self.bubbles[id];
                    json!([
                        "msg",
                        id,
                        b.run,
                        b.album_members.as_ref().map(|m| m[1..].to_vec())
                    ])
                }
            });
        }
        if self.about.typing() {
            out.push(json!(["typing"]));
        }
        Value::Array(out)
    }

    fn unread_line(&self, count: usize) -> String {
        let (one, many) = if self.is_replies() {
            ("reply", "replies")
        } else {
            ("message", "messages")
        };
        let noun = if count == 1 { one } else { many };
        format!("{count} unread {noun}")
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use jiff::tz::TimeZone;
    use serde_json::{Value, json};

    use super::super::{Msg, Thread};

    fn fields(value: &Value) -> Msg {
        value.as_object().unwrap().clone()
    }

    fn activity(person: &str, name: &str, what: &str, picture: &str) -> Msg {
        fields(&json!({"person": person, "name": name, "what": what, "picture": picture}))
    }

    fn typing_in(chat: &Value) -> Thread {
        let mut thread = Thread::new(fields(chat), TimeZone::UTC);
        let now = Instant::now();
        thread
            .about
            .activity(&activity("bob@demo", "Bob", "typing", "/bob.jpg"), now);
        thread
    }

    fn message(id: &str, sender: &str, name: &str) -> Msg {
        fields(&json!({
            "id": id, "sender": sender, "name": name, "me": false, "ts": 1, "kind": "text", "text": "hi"
        }))
    }

    fn row(thread: &Thread) -> Msg {
        thread.typing_row(thread.about.typist().unwrap())
    }

    #[test]
    fn an_open_chat_takes_the_name_and_picture_a_change_brings() {
        let mut thread = Thread::new(fields(&json!({"id": "1@lid", "name": "1"})), TimeZone::UTC);
        let changed =
            fields(&json!({"id": "1@lid", "name": "Bob", "picture": "/bob.jpg", "unread": 3}));
        assert!(thread.chat_changed(&changed));
        assert_eq!(thread.chat["name"], "Bob");
        assert_eq!(thread.chat["picture"], "/bob.jpg");
        assert!(!thread.chat.contains_key("unread"));
        assert!(!thread.chat_changed(&changed));
    }

    #[test]
    fn one_to_one_typing_has_no_face() {
        assert_eq!(
            Value::Object(row(&typing_in(&json!({"name": "Bob"})))),
            json!({"id": "#typing", "type": "typing"})
        );
    }

    #[test]
    fn in_a_group_the_typing_face_is_the_one_on_their_messages() {
        let mut thread = typing_in(&json!({"group": true}));
        let row = row(&thread);
        thread.add(message("1", "bob@demo", "Bob"));
        let shown = &thread.bubbles["1"].shown;
        assert_eq!(row["avatar"], "/bob.jpg");
        assert_eq!(row["who"], shown["who"]);
        assert_eq!(row["hue"], shown["hue"]);
    }

    #[test]
    fn a_message_ends_the_typing_of_its_sender_and_not_of_a_namesake() {
        let mut thread = typing_in(&json!({"group": true}));
        let now = Instant::now();
        thread
            .about
            .activity(&activity("bob2@demo", "Bob", "typing", ""), now);
        thread.message(message("1", "bob@demo", "Bob"));
        assert_eq!(thread.about.typist().unwrap().person, "bob2@demo");
    }

    #[test]
    fn a_stop_is_matched_by_person_whatever_they_were_called() {
        let mut thread = typing_in(&json!({"group": true}));
        thread
            .about
            .activity(&activity("bob@demo", "", "", ""), Instant::now());
        assert!(!thread.about.typing());
    }
}
