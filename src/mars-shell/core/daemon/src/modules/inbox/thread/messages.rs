use jiff::tz::TimeZone;
use serde_json::Value;

use super::super::look::{int, text};
use super::super::{bubble, mail};
use super::msg::{MAIL, kind};
use super::{Call, Msg, Thread};
use crate::util::py;

const POLL_COUNTS: [&str; 3] = ["votes", "chosen", "voters"];

fn same_but_poll_counts(left: &Msg, right: &Msg) -> bool {
    let not_a_count = |(key, _): &(&String, &Value)| !POLL_COUNTS.contains(&key.as_str());
    left.iter()
        .filter(not_a_count)
        .eq(right.iter().filter(not_a_count))
}

fn shown_of(chat: &Msg, account: &str, m: &Msg, tz: &TimeZone) -> Msg {
    let mut shown = bubble::shown_fields(m, py::truthy_opt(chat.get("group")), tz);
    if kind(chat) == MAIL {
        shown.insert("mail".into(), mail::mail(m, account, tz));
    }
    shown
}

impl Thread {
    pub(super) fn add(&mut self, m: Msg) {
        let id = text(&m, "id").to_string();
        if self.bubbles.contains_key(&id) {
            self.redo(&id, m);
            return;
        }
        let last = self.last.take();
        self.place(m.clone(), last.as_ref(), None);
        if self.first.is_none() {
            self.first = Some(m.clone());
        }
        self.last = Some(m);
    }

    fn known_update(&mut self, m: &Msg) {
        let id = text(m, "id");
        for known in [&mut self.first, &mut self.last].into_iter().flatten() {
            if text(known, "id") == id {
                for (k, v) in m {
                    known.insert(k.clone(), v.clone());
                }
            }
        }
    }

    pub(super) fn redo(&mut self, id: &str, mut m: Msg) {
        let b = self.bubbles.get_mut(id).expect("redone bubbles exist");
        if kind(&b.msg) == kind(&m) {
            m.extend(b.own_files.clone());
        } else {
            b.own_files.clear();
        }
        let old = &self.bubbles[id];
        if old.msg == m {
            return;
        }
        let poll_counts_changed = kind(&old.msg) == "poll"
            && py::truthy_opt(old.msg.get("options"))
            && m.get("options") == old.msg.get("options")
            && same_but_poll_counts(&m, &old.msg);
        self.known_update(&m);
        let shown = self.shown_fields(&m);
        if poll_counts_changed {
            let b = self.bubbles.get_mut(id).expect("redone bubbles exist");
            b.msg = m;
            b.shown = shown;
            return;
        }
        let album = self.dissolve(id);
        self.mades += 1;
        let b = self.bubbles.get_mut(id).expect("redone bubbles exist");
        b.msg = m;
        b.shown = shown;
        b.made = self.mades;
        if !album.is_empty() {
            self.regroup(&album);
        }
        self.want(id);
    }

    pub(in super::super) fn message(&mut self, m: Msg) {
        if self.is_replies() && text(&m, "id") == self.parent {
            return self.set_head(m);
        }
        if self.loading() && self.bubbles.is_empty() {
            return self.hold_arrival(m);
        }
        self.note_arrival(&m);
        if self.away.newer {
            return self.message_beyond(m);
        }
        let new = !self.bubbles.contains_key(text(&m, "id"));
        if let Some(mine) = self.sent_copy(&m).filter(|_| new) {
            return self.came(&mine, m);
        }
        let theirs = !py::truthy_opt(m.get("me"));
        let sender = text(&m, "sender").to_string();
        self.add(m);
        if new && theirs {
            let n = int(self.chat.get("unread")) + 1;
            self.chat.insert("unread".into(), n.into());
            self.about.said(&sender);
        }
        if self.viewer.at_bottom {
            self.read();
        }
    }

    pub(in super::super) fn deleted(&mut self, id: &str) {
        if self.is_replies() && id == self.parent {
            self.head = None;
            return;
        }
        self.forget_arrival(id);
        if !self.bubbles.contains_key(id) {
            return;
        }
        let album = self.dissolve(id);
        self.bubbles.remove(id);
        if let Some(i) = self.at(id) {
            self.items.remove(i);
        }
        if !album.is_empty() {
            let rest: Vec<String> = album.into_iter().filter(|x| x != id).collect();
            self.regroup(&rest);
        }
    }

    pub(in super::super) fn status(&mut self, id: &str, status: i64) {
        if let Some(b) = self.bubbles.get_mut(id) {
            b.msg.insert("status".into(), status.into());
            b.shown = shown_of(&self.chat, &self.account, &b.msg, &self.tz);
        }
    }

    pub(in super::super) fn follow_zone(&mut self, tz: &TimeZone) {
        self.tz = tz.clone();
        for bubble in self.bubbles.values_mut().chain(&mut self.head) {
            bubble.shown = shown_of(&self.chat, &self.account, &bubble.msg, &self.tz);
        }
        self.place_days_again();
    }

    pub(in super::super) fn message_kind(&self, id: &str) -> Option<&str> {
        self.bubbles.get(id).map(|b| kind(&b.msg))
    }

    pub(super) fn shown_fields(&self, m: &Msg) -> Msg {
        shown_of(&self.chat, &self.account, m, &self.tz)
    }

    pub(in super::super) fn history(&mut self, chat: &str) -> bool {
        if self.is_replies() || (!chat.is_empty() && chat != self.id()) {
            return false;
        }
        self.more = true;
        self.asked_phone &= self.away.jumped;
        if self.bubbles.is_empty() {
            self.start_over();
        }
        true
    }

    pub(in super::super) fn missed(&mut self) {
        if !self.away.newer {
            self.start_over();
        }
    }

    pub(super) fn start_over(&mut self) {
        self.calls.push(Call::Viewing(false));
        self.open();
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::PageKind;
    use super::*;

    fn object(value: &Value) -> Msg {
        value.as_object().unwrap().clone()
    }

    fn row(id: i64) -> Msg {
        object(&json!({"id": id.to_string(), "ts": id, "kind": "text", "text": "hello"}))
    }

    #[test]
    fn a_chat_that_missed_messages_lists_its_newest_again() {
        let chat = object(&json!({"id": "trek", "group": true}));
        let mut thread = Thread::new(chat, TimeZone::UTC);
        thread.open();
        thread.page(thread.serial, vec![row(1), row(2)], PageKind::Opening);
        thread.message(row(900));
        thread.calls.clear();

        thread.start_over();
        assert!(thread.calls.iter().any(|call| matches!(
            call,
            Call::Messages {
                before: 0,
                kind: PageKind::Opening,
                ..
            }
        )));
        thread.page(thread.serial, vec![row(899), row(900)], PageKind::Opening);
        assert!(!thread.bubbles.contains_key("2"));
        assert!(thread.bubbles.contains_key("899"));
    }
}
