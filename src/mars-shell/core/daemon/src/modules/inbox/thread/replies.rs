use serde_json::{Value, json};

use super::super::look::{self, int, text};
use super::super::places::Maps;
use super::super::replies_rows;
use super::{Bubble, Msg, Thread};
use crate::util::py;

impl Thread {
    pub(in super::super) fn is_replies(&self) -> bool {
        !self.parent.is_empty()
    }

    pub(in super::super) fn held(&self, id: &str) -> Option<&Msg> {
        let head = self.head.as_ref().filter(|h| text(&h.msg, "id") == id);
        self.bubbles.get(id).or(head).map(|b| &b.msg)
    }

    pub(in super::super) fn set_head(&mut self, m: Msg) {
        let shown = self.shown_fields(&m);
        self.head = Some(Bubble {
            msg: m,
            shown,
            run: false,
            album_head: None,
            album_members: None,
            made: 0,
            shown_first_as: None,
            own_files: Msg::new(),
        });
    }

    pub(super) fn heads_taken(&mut self, rows: Vec<Msg>) -> Vec<Msg> {
        let (heads, replies): (Vec<Msg>, Vec<Msg>) =
            rows.into_iter().partition(|m| text(m, "id") == self.parent);
        for head in heads {
            self.set_head(head);
        }
        replies
    }

    pub(super) fn unread_from_head(&mut self) {
        if !self.is_replies() {
            return;
        }
        let unread = self
            .head
            .as_ref()
            .map_or(0, |h| int(h.msg.get("unread_replies")));
        self.chat.insert("unread".into(), unread.into());
    }

    fn replies_count(&self) -> i64 {
        let held = i64::try_from(self.bubbles.len()).unwrap_or(i64::MAX);
        self.head
            .as_ref()
            .map(|h| int(h.msg.get("replies")))
            .filter(|&count| count > 0)
            .unwrap_or(held)
    }

    pub(super) fn head_rows(&self, maps: &Maps) -> Vec<Value> {
        let mut out = Vec::new();
        if let Some(head) = &self.head {
            let mut row = self.shown_message(&self.parent, head, maps);
            row.insert("type".into(), "msg".into());
            row.insert("run".into(), false.into());
            row.insert("head".into(), true.into());
            if let Some(summary) = replies_rows::summary(&head.msg) {
                row.insert("replies".into(), summary);
            }
            out.push(Value::Object(row));
        }
        let count = self.replies_count();
        if count > 0 {
            out.push(
                json!({"id": "#count", "type": "count", "text": replies_rows::count_line(count)}),
            );
        }
        out
    }

    fn chat_name(&self) -> String {
        let name = text(&self.chat, "name");
        if look::is_channel(&self.chat) {
            format!("#{name}")
        } else {
            name.to_string()
        }
    }

    pub(in super::super) fn replies_state(&self) -> Value {
        let following = self
            .head
            .as_ref()
            .is_some_and(|h| py::truthy_opt(h.msg.get("following")));
        json!({"loading": self.loading(), "more": self.more, "older_failed": self.older_failed(), "following": following,
               "count": self.replies_count(), "chat_name": self.chat_name(),
               "typing": self.about.typing()})
    }
}

#[cfg(test)]
mod tests {
    use jiff::tz::TimeZone;
    use serde_json::json;

    use super::super::{Call, Msg, PAGE, PageKind, Thread};

    fn message(id: &str, ts: i64) -> Msg {
        json!({"id": id, "sender": "a", "name": "A", "me": false, "ts": ts, "kind": "text", "text": id})
            .as_object()
            .unwrap()
            .clone()
    }

    #[test]
    fn a_full_page_holding_the_parent_still_offers_older_replies() {
        let mut t = Thread::new(
            json!({"id": "C1"}).as_object().unwrap().clone(),
            TimeZone::UTC,
        );
        t.parent = "p".into();
        t.open();
        let mut page = vec![message("p", 1000)];
        page.extend((1..PAGE).map(|n| message(&format!("r{n}"), 1000 + i64::from(n))));
        t.page(t.serial, page, PageKind::Opening);
        assert!(t.more);
        assert_eq!(t.replies_state()["count"], i64::from(PAGE) - 1);
        assert!(
            !t.calls
                .iter()
                .any(|c| matches!(c, Call::Pins { .. } | Call::MoreHistory))
        );
    }
}
