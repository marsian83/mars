use std::mem;

use super::super::look::{self, int, text};
use super::albums::groups;
use super::{Bubble, Item, Msg, Thread};
use crate::util::py;

const RUN_WITHIN_SECONDS: i64 = 300;

pub(super) struct Placing {
    new_day: bool,
    run: bool,
    album_head: Option<String>,
}

impl Thread {
    pub(super) fn day_start(&self, t: i64) -> i64 {
        look::day_start(t, &self.tz)
    }

    pub(super) fn at(&self, id: &str) -> Option<usize> {
        self.items
            .iter()
            .position(|x| matches!(x, Item::Msg(m) if m == id))
    }

    fn put(&mut self, item: Item, before: Option<&Item>) {
        match before.and_then(|b| self.items.iter().position(|x| x == b)) {
            Some(i) => self.items.insert(i, item),
            None => self.items.push(item),
        }
    }

    pub(super) fn place(&mut self, m: Msg, previous: Option<&Msg>, before: Option<&Item>) {
        let placing = self.placing(&m, previous);
        self.put_bubble(m, placing, before);
    }

    pub(super) fn placing(&self, m: &Msg, previous: Option<&Msg>) -> Placing {
        let ts = int(m.get("ts"));
        let new_day =
            previous.is_none_or(|p| self.day_start(int(p.get("ts"))) != self.day_start(ts));
        let run = !new_day
            && previous.is_some_and(|p| {
                py::truthy_opt(p.get("me")) == py::truthy_opt(m.get("me"))
                    && p.get("sender") == m.get("sender")
                    && text(p, "origin") == text(m, "origin")
                    && ts - int(p.get("ts")) < RUN_WITHIN_SECONDS
            });
        let album_head = if run && groups(m) {
            self.album_head(previous, m)
        } else {
            None
        };
        Placing {
            new_day,
            run,
            album_head,
        }
    }

    pub(super) fn put_bubble(&mut self, m: Msg, placing: Placing, before: Option<&Item>) {
        let Placing {
            new_day,
            run,
            album_head,
        } = placing;
        if new_day {
            self.days += 1;
            self.put(
                Item::Day {
                    n: self.days,
                    ts: int(m.get("ts")),
                },
                before,
            );
        }
        let id = text(&m, "id").to_string();
        self.mades += 1;
        let shown = self.shown_fields(&m);
        self.bubbles.insert(
            id.clone(),
            Bubble {
                msg: m,
                shown,
                run,
                album_head: None,
                album_members: None,
                made: self.mades,
                shown_first_as: None,
                own_files: Msg::new(),
            },
        );
        match album_head {
            Some(head) => self.join(&head, &id),
            None => self.put(Item::Msg(id.clone()), before),
        }
        self.want(&id);
    }

    pub(super) fn place_days_again(&mut self) {
        let mut previous: Option<Msg> = None;
        let mut unread: Option<Item> = None;
        for item in mem::take(&mut self.items) {
            let id = match item {
                Item::Day { .. } => continue,
                Item::Unread { .. } => {
                    unread = Some(item);
                    continue;
                }
                Item::Msg(id) => id,
            };
            let m = self.bubbles[&id].msg.clone();
            let Placing { new_day, run, .. } = self.placing(&m, previous.as_ref());
            if new_day {
                self.days += 1;
                self.items.push(Item::Day {
                    n: self.days,
                    ts: int(m.get("ts")),
                });
            }
            self.items.extend(unread.take());
            let bubble = self
                .bubbles
                .get_mut(&id)
                .expect("a listed message is a bubble");
            bubble.run = run;
            let album = bubble.album_members.as_ref();
            let last_of_album = album.and_then(|members| members.last()).cloned();
            previous = last_of_album
                .and_then(|last| self.bubbles.get(&last))
                .map(|last| last.msg.clone())
                .or(Some(m));
            self.items.push(Item::Msg(id));
        }
        self.items.extend(unread);
    }
}

#[cfg(test)]
mod tests {
    use jiff::tz::TimeZone;
    use serde_json::{Value, json};

    use super::super::PageKind;
    use super::*;

    const MIDNIGHT_IN_LONDON: i64 = 1_763_510_400;

    fn fields(value: &Value) -> Msg {
        value.as_object().unwrap().clone()
    }

    fn message(id: &str, ts: i64) -> Msg {
        fields(&json!({"id": id, "ts": ts, "sender": "bob", "kind": "text", "text": "hello"}))
    }

    #[test]
    fn a_new_zone_moves_the_days_and_the_stamps_of_an_open_chat() {
        let zone = |name: &str| TimeZone::get(name).unwrap();
        let chat = fields(&json!({"id": "trek", "unread": 1}));
        let mut thread = Thread::new(chat, zone("Europe/London"));
        thread.open();
        let (before, after) = (MIDNIGHT_IN_LONDON - 120, MIDNIGHT_IN_LONDON + 60);
        let rows = vec![message("1", before), message("2", after)];
        thread.page(thread.serial, rows, PageKind::Opening);
        let in_london = json!([
            ["day", "Yesterday"],
            ["msg", "1", false, null],
            ["day", "Today"],
            ["unread", "1 unread message"],
            ["msg", "2", false, null]
        ]);
        assert_eq!(thread.snapshot(after), in_london);

        thread.follow_zone(&zone("Europe/Berlin"));
        assert_eq!(
            thread.snapshot(after),
            json!([
                ["day", "Today"],
                ["msg", "1", false, null],
                ["unread", "1 unread message"],
                ["msg", "2", true, null]
            ])
        );
        assert_eq!(thread.bubbles["1"].shown["stamp"], "00:58");

        thread.follow_zone(&zone("Europe/London"));
        assert_eq!(thread.snapshot(after), in_london);
    }
}
