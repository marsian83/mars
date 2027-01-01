use serde_json::{Value, json};

use super::super::bubble::{FAILED, SENDING};
use super::super::look::text;
use super::msg::MAIL;
use super::outgoing::{Outgoing, Words, expecting_file};
use super::{Item, Msg, Thread};
use crate::util::py;

#[derive(Clone, Debug)]
pub(super) struct Expected {
    pub(super) id: String,
    pub(super) sent_id: Option<String>,
}

impl Thread {
    pub(in super::super) fn expect(
        &mut self,
        words: &Words,
        reply: &str,
        outgoing: &Outgoing,
        now: i64,
    ) -> Option<String> {
        if self.loading() && self.bubbles.is_empty() {
            return None;
        }
        self.sent_count += 1;
        let id = format!("sending-{}", self.sent_count);
        let mine = self.about_to_send(&id, words, (reply, now), outgoing);
        let own_files: Msg = mine
            .get("media")
            .map(|path| ("media".to_string(), path.clone()))
            .into_iter()
            .collect();
        if self.away.newer {
            self.start_over();
            self.set_aside(mine, own_files);
        } else {
            self.add(mine);
            if let Some(b) = self.bubbles.get_mut(&id) {
                b.own_files = own_files;
            }
        }
        self.expected.push(Expected {
            id: id.clone(),
            sent_id: None,
        });
        Some(id)
    }

    fn about_to_send(
        &self,
        id: &str,
        words: &Words,
        (reply, now): (&str, i64),
        outgoing: &Outgoing,
    ) -> Msg {
        let (quoted, quoted_id) = self
            .bubbles
            .get(reply)
            .map_or(("", ""), |b| (text(&b.msg, "text"), reply));
        let mut mine: Msg = [
            ("id", Value::from(id)),
            ("sender", "".into()),
            ("name", "".into()),
            ("me", true.into()),
            ("ts", now.into()),
            ("kind", "text".into()),
            ("text", words.shown.as_str().into()),
            ("mentions", json!(words.mentions)),
            ("status", SENDING.into()),
            ("quoted", quoted.into()),
            ("quoted_id", quoted_id.into()),
            ("as_sent", words.as_sent.as_str().into()),
            ("reply", reply.into()),
        ]
        .into_iter()
        .map(|(key, value)| (key.to_string(), value))
        .collect();
        match outgoing {
            Outgoing::Mail { everyone, files } => {
                mine.insert("kind".into(), MAIL.into());
                mine.insert("everyone".into(), (*everyone).into());
                mine.insert("files".into(), json!(files));
            }
            Outgoing::Reply { in_chat } => {
                mine.insert("parent".into(), self.parent.as_str().into());
                mine.insert("in_chat".into(), (*in_chat).into());
            }
            Outgoing::File { path } => expecting_file(&mut mine, path),
            Outgoing::ReplyFile { path, in_chat } => {
                expecting_file(&mut mine, path);
                mine.insert("parent".into(), self.parent.as_str().into());
                mine.insert("in_chat".into(), (*in_chat).into());
            }
            Outgoing::Private { group, quoted, .. } => {
                mine.insert("group".into(), group.as_str().into());
                mine.insert("quoted".into(), quoted.as_str().into());
                mine.insert("quoted_id".into(), "".into());
            }
            Outgoing::Text { .. } => {}
        }
        mine
    }

    pub(super) fn sent_copy(&self, m: &Msg) -> Option<String> {
        if !py::truthy_opt(m.get("me")) {
            return None;
        }
        let id = text(m, "id");
        if let Some(named) = self
            .expected
            .iter()
            .find(|e| e.sent_id.as_deref() == Some(id))
        {
            return Some(named.id.clone());
        }
        let words = text(m, "text").replace("@~ ", "@");
        let same_words = |e: &&Expected| {
            self.bubbles
                .get(&e.id)
                .map(|b| &b.msg)
                .or_else(|| self.unsettled(&e.id))
                .is_some_and(|m| text(m, "text") == words || text(m, "as_sent") == words)
        };
        self.expected.iter().find(same_words).map(|e| e.id.clone())
    }

    pub(super) fn came(&mut self, mine: &str, m: Msg) {
        self.expected.retain(|e| e.id != mine);
        let Some(mut bubble) = self.bubbles.remove(mine) else {
            return;
        };
        bubble.shown_first_as = Some(mine.to_string());
        let id = text(&m, "id").to_string();
        self.bubbles.insert(id.clone(), bubble);
        for item in &mut self.items {
            if matches!(item, Item::Msg(shown) if shown == mine) {
                *item = Item::Msg(id.clone());
            }
        }
        for known in [&mut self.first, &mut self.last].into_iter().flatten() {
            if text(known, "id") == mine {
                known.insert("id".into(), id.clone().into());
            }
        }
        self.redo(&id, m);
    }

    pub(in super::super) fn first_frame_made(&mut self, sending: &str, still: &str) -> bool {
        let Some(id) = self
            .bubbles
            .iter()
            .find(|(id, b)| *id == sending || b.shown_first_as.as_deref() == Some(sending))
            .map(|(id, _)| id.clone())
        else {
            return false;
        };
        let b = self.bubbles.get_mut(&id).expect("found above");
        b.own_files.insert("poster".into(), still.into());
        let m = b.msg.clone();
        self.redo(&id, m);
        true
    }

    pub(in super::super) fn sent_as(&mut self, mine: &str, message_id: &str) {
        let Some(at) = self.expected.iter().position(|e| e.id == mine) else {
            return;
        };
        if self.bubbles.contains_key(message_id) {
            self.unexpect(mine);
        } else {
            self.expected[at].sent_id = Some(message_id.to_string());
        }
    }

    pub(in super::super) fn unexpect(&mut self, mine: &str) {
        if !self.expected.iter().any(|e| e.id == mine) {
            return;
        }
        self.expected.retain(|e| e.id != mine);
        self.drop_unsettled(mine);
        self.take_out(mine);
    }

    pub(in super::super) fn not_sent(&mut self, mine: &str) {
        if !self.expected.iter().any(|e| e.id == mine) {
            return;
        }
        self.expected.retain(|e| e.id != mine);
        self.unsettled_failed(mine);
        self.status(mine, FAILED);
    }

    pub(super) fn take_out(&mut self, mine: &str) {
        self.bubbles.remove(mine);
        if let Some(at) = self.at(mine) {
            self.items.remove(at);
            let day_left_empty =
                at == self.items.len() && at > 0 && matches!(self.items[at - 1], Item::Day { .. });
            if day_left_empty {
                self.items.remove(at - 1);
            }
        }
        if self.last.as_ref().is_some_and(|m| text(m, "id") == mine) {
            self.last = self.last_shown();
        }
        if self.first.as_ref().is_some_and(|m| text(m, "id") == mine) {
            self.first = None;
        }
    }

    pub(super) fn last_shown(&self) -> Option<Msg> {
        let id = self.items.iter().rev().find_map(|item| match item {
            Item::Msg(id) => Some(id),
            Item::Day { .. } | Item::Unread { .. } => None,
        })?;
        let b = self.bubbles.get(id)?;
        let last_member = b
            .album_members
            .as_ref()
            .and_then(|members| members.last())
            .and_then(|member| self.bubbles.get(member));
        Some(last_member.unwrap_or(b).msg.clone())
    }
}

#[cfg(test)]
mod tests {

    use jiff::tz::TimeZone;
    use serde_json::{Value, json};

    use super::super::super::places::Maps;
    use super::super::{PageKind, Thread};
    use super::{Outgoing, Words};

    fn opened() -> Thread {
        let mut t = Thread::new(
            json!({"id": "a@x"}).as_object().unwrap().clone(),
            TimeZone::UTC,
        );
        t.open();
        let seed = json!({"id": "s1", "sender": "b@x", "name": "B", "me": false,
                          "ts": 1_794_728_000, "kind": "text", "text": "hi"})
        .as_object()
        .unwrap()
        .clone();
        t.page(t.serial, vec![seed], PageKind::Opening);
        t
    }

    fn words(shown: &str) -> Words {
        Words {
            shown: shown.to_string(),
            as_sent: shown.to_string(),
            mentions: Vec::new(),
        }
    }

    fn row(t: &Thread, id: &str) -> Value {
        let maps = Maps::new();
        t.rows(1_794_729_600, &maps, None)
            .into_iter()
            .find(|r| r["id"] == id)
            .unwrap()
    }

    #[test]
    fn an_image_send_shows_at_once_with_a_sending_clock() {
        let mut t = opened();
        let id = t
            .expect(
                &words("the view"),
                "",
                &Outgoing::File {
                    path: "/tmp/pic.jpg".into(),
                },
                1_794_729_000,
            )
            .expect("an open thread expects the send");
        let shown = row(&t, &id);
        assert_eq!(shown["kind"], "image");
        assert_eq!(shown["media"], "/tmp/pic.jpg");
        assert_eq!(shown["me"], true);
        assert_eq!(shown["ticks"], "sending");
    }

    #[test]
    fn a_failed_image_keeps_its_path_to_send_again() {
        let mut t = opened();
        let id = t
            .expect(
                &words(""),
                "",
                &Outgoing::File {
                    path: "/tmp/clip.mp4".into(),
                },
                1_794_729_000,
            )
            .expect("an open thread expects the send");
        assert_eq!(row(&t, &id)["kind"], "video");
        t.not_sent(&id);
        assert_eq!(row(&t, &id)["ticks"], "failed");
        let unsent = t.unsent(&id).expect("a failed file is unsent");
        assert_eq!(
            unsent.outgoing,
            Outgoing::File {
                path: "/tmp/clip.mp4".into()
            }
        );
        assert!(t.drop_unsent(&id));
    }

    #[test]
    fn a_sending_photo_shows_its_caption_and_sends_it_again_as_typed() {
        let mut t = opened();
        let id = t
            .expect(
                &words("the hills"),
                "",
                &Outgoing::File {
                    path: "/tmp/pic.jpg".into(),
                },
                1_794_729_000,
            )
            .expect("an open thread expects the send");
        assert_eq!(row(&t, &id)["caption"], "the hills");
        t.not_sent(&id);
        let unsent = t.unsent(&id).expect("a failed file is unsent");
        assert_eq!(unsent.words.shown, "the hills");
    }

    #[test]
    fn a_failed_private_reply_is_sent_again_as_one() {
        let mut t = opened();
        let private = Outgoing::Private {
            group: "trek@g".into(),
            quoted: "who has the tent?".into(),
            preview: true,
        };
        let id = t
            .expect(&words("I do"), "g7", &private, 1_794_729_000)
            .expect("an open thread expects the send");
        assert_eq!(row(&t, &id)["quoted"], "who has the tent?");
        assert_eq!(row(&t, &id)["quoted_id"], "");
        t.not_sent(&id);
        let unsent = t.unsent(&id).expect("a failed reply is unsent");
        assert_eq!(unsent.reply, "g7");
        assert_eq!(unsent.outgoing, private);
    }

    fn sent_picture(t: &mut Thread, path: &str) -> String {
        t.expect(
            &words(""),
            "",
            &Outgoing::File { path: path.into() },
            1_794_729_000,
        )
        .expect("an open thread expects the send")
    }

    #[test]
    fn the_sent_copy_keeps_the_row_and_the_local_picture() {
        let mut t = opened();
        let sending = sent_picture(&mut t, "/tmp/pic.jpg");
        t.sent_as(&sending, "m9");
        let copy = json!({"id": "m9", "sender": "a@x", "name": "A", "me": true,
                          "ts": 1_794_729_001, "kind": "image", "text": "", "media": ""})
        .as_object()
        .unwrap()
        .clone();
        t.message(copy);
        let shown = row(&t, "m9");
        assert_eq!(shown["list_id"], sending.as_str());
        assert_eq!(shown["media"], "/tmp/pic.jpg");
    }

    #[test]
    fn a_video_being_sent_shows_its_first_frame() {
        let mut t = opened();
        let sending = sent_picture(&mut t, "/tmp/clip.mp4");
        assert!(t.first_frame_made(&sending, "/cache/still.jpg"));
        assert_eq!(row(&t, &sending)["poster"], "/cache/still.jpg");
        t.sent_as(&sending, "m9");
        let copy = json!({"id": "m9", "sender": "a@x", "name": "A", "me": true,
                          "ts": 1_794_729_001, "kind": "video", "text": "",
                          "media": "/tmp/clip.mp4", "poster": "/wa/m9.poster.jpg"})
        .as_object()
        .unwrap()
        .clone();
        t.message(copy);
        assert_eq!(row(&t, "m9")["poster"], "/cache/still.jpg");
    }

    #[test]
    fn a_replaced_picture_is_fetched_again() {
        let mut t = opened();
        let picture = |media: &str| {
            json!({"id": "p1", "sender": "b@x", "name": "B", "me": false,
                   "ts": 1_794_729_001, "kind": "image", "text": "", "media": media})
            .as_object()
            .unwrap()
            .clone()
        };
        t.message(picture("/media/old.jpg"));
        t.message(picture(""));
        assert_eq!(row(&t, "p1")["media"], "");
    }
}
