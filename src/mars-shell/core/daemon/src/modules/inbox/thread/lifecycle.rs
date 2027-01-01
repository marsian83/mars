use std::collections::{HashMap, HashSet};

use jiff::tz::TimeZone;

use super::super::look::{int, text};
use super::about::About;
use super::away::Away;
use super::msg::kind;
use super::{Call, Item, Msg, PAGE, PageKind, Paging, Thread, Viewer};
use crate::util::py;

impl Thread {
    pub(in super::super) fn new(chat: Msg, tz: TimeZone) -> Thread {
        Thread {
            chat,
            parent: String::new(),
            head: None,
            account: String::new(),
            tz,
            serial: 0,
            items: Vec::new(),
            bubbles: HashMap::new(),
            first: None,
            last: None,
            more: false,
            paging: Paging::Settled,
            asked_phone: false,
            to_fetch: Vec::new(),
            fetching: 0,
            unfetchable: HashSet::new(),
            about: About::default(),
            pins: Vec::new(),
            viewer: Viewer {
                attended: true,
                at_bottom: true,
            },
            calls: Vec::new(),
            days: 0,
            mades: 0,
            expected: Vec::new(),
            unsettled: Vec::new(),
            away: Away::default(),
            sent_count: 0,
            asked_fetches: HashMap::new(),
        }
    }

    pub(in super::super) fn carry_over(&mut self, other: &Thread) {
        self.unfetchable.extend(other.unfetchable.iter().cloned());
        self.parent.clone_from(&other.parent);
        self.head.clone_from(&other.head);
    }

    pub(super) fn loading(&self) -> bool {
        self.paging == Paging::Loading
    }

    pub(super) fn older_failed(&self) -> bool {
        self.paging == Paging::OlderFailed
    }

    pub(super) fn id(&self) -> &str {
        text(&self.chat, "id")
    }

    pub(super) fn clear_messages(&mut self) {
        self.set_unsettled_aside();
        self.serial += 1;
        self.items.clear();
        self.bubbles.clear();
        self.to_fetch.clear();
        self.fetching = 0;
        self.first = None;
        self.last = None;
        self.more = false;
        self.paging = Paging::Settled;
        self.asked_phone = false;
        self.asked_fetches.clear();
        self.away = Away::default();
    }

    pub(in super::super) fn open(&mut self) {
        self.clear_messages();
        self.pins.clear();
        self.unread_from_head();
        self.about.reset(py::truthy_opt(self.chat.get("group")));
        self.viewer.at_bottom = true;
        self.paging = Paging::Loading;
        self.calls.push(Call::Messages {
            serial: self.serial,
            before: 0,
            kind: PageKind::Opening,
        });
        if !self.is_replies() {
            self.calls.push(Call::Pins {
                serial: self.serial,
            });
        }
        if self.viewer.attended {
            self.calls.push(Call::Viewing(true));
        }
    }

    pub(in super::super) fn page(&mut self, serial: u64, rows: Vec<Msg>, kind: PageKind) {
        if serial != self.serial {
            return;
        }
        match kind {
            PageKind::Jump(jump) => return self.jump_page(jump, rows),
            PageKind::Newer => return self.newer_page(rows),
            PageKind::Opening | PageKind::Older => {}
        }
        self.paging = Paging::Settled;
        let anchor = usize::from(self.away.jumped);
        self.more = rows.len() >= PAGE as usize + anchor;
        if self.away.jumped && rows.len() > anchor {
            self.asked_phone = false;
        }
        let rows = if self.is_replies() {
            self.heads_taken(rows)
        } else {
            rows
        };
        if kind == PageKind::Opening {
            self.unread_from_head();
        }
        if !rows.is_empty() || !self.bubbles.is_empty() {
            self.ask_phone_if_out();
        }
        if kind == PageKind::Opening {
            self.opening_page(rows);
        } else {
            self.older_page(rows);
        }
    }

    pub(in super::super) fn page_failed(&mut self, serial: u64, kind: PageKind) {
        if serial != self.serial {
            return;
        }
        match kind {
            PageKind::Jump(jump) => self.jump_failed(jump),
            PageKind::Older => self.paging = Paging::OlderFailed,
            PageKind::Newer | PageKind::Opening => self.page(serial, Vec::new(), kind),
        }
    }

    pub(super) fn ask_phone_if_out(&mut self) {
        if !self.more && !self.is_replies() && !self.asked_phone {
            self.asked_phone = true;
            self.calls.push(Call::MoreHistory);
        }
    }

    fn opening_page(&mut self, rows: Vec<Msg>) {
        let unread_start = unread_start(&rows, int(self.chat.get("unread")));
        for m in rows {
            self.add(m);
        }
        if let Some(start) = unread_start {
            self.mark_unread_start(&start);
        }
        self.take_held();
        self.read();
    }

    fn older_page(&mut self, rows: Vec<Msg>) {
        let anchor = self.items.first().cloned();
        let was_first = self.first.take();
        let older: Vec<Msg> = rows
            .into_iter()
            .filter(|m| !self.bubbles.contains_key(text(m, "id")))
            .collect();
        let (Some(oldest), Some(newest)) = (older.first(), older.last()) else {
            self.more = false;
            self.first = was_first;
            return;
        };
        self.first = Some(oldest.clone());
        let newest_ts = int(newest.get("ts"));
        let mut previous_id: Option<String> = None;
        for m in older {
            let id = text(&m, "id").to_string();
            let previous = previous_id
                .as_deref()
                .and_then(|previous| self.bubbles.get(previous))
                .map(|bubble| &bubble.msg);
            let placing = self.placing(&m, previous);
            self.put_bubble(m, placing, anchor.as_ref());
            previous_id = Some(id);
        }
        if let (Some(was), Some(Item::Day { .. })) = (&was_first, &anchor)
            && self.day_start(int(was.get("ts"))) == self.day_start(newest_ts)
            && let Some(i) = self.items.iter().position(|x| Some(x) == anchor.as_ref())
        {
            self.items.remove(i);
        }
    }

    pub(in super::super) fn older(&mut self) -> bool {
        if !self.more || self.loading() {
            return false;
        }
        let asking = if self.away.jumped {
            self.older_around()
        } else {
            self.first.as_ref().map(|first| Call::Messages {
                serial: self.serial,
                before: int(first.get("ts")),
                kind: PageKind::Older,
            })
        };
        let Some(asking) = asking else {
            return false;
        };
        self.paging = Paging::Loading;
        self.calls.push(asking);
        true
    }

    fn mark_unread_start(&mut self, start: &UnreadStart) {
        let Some(b) = self.bubbles.get(&start.id) else {
            return;
        };
        let shown = b.album_head.as_deref().unwrap_or(&start.id);
        if let Some(i) = self.at(shown) {
            self.items.insert(i, Item::Unread { count: start.count });
        }
    }

    pub(in super::super) fn read(&mut self) {
        let at_the_end = self.viewer.at_bottom && !self.away.newer;
        if self.viewer.attended && at_the_end && py::truthy_opt(self.chat.get("unread")) {
            self.chat.insert("unread".into(), 0.into());
            self.calls.push(Call::MarkRead);
        }
    }
}

struct UnreadStart {
    id: String,
    count: usize,
}

fn unread_start(rows: &[Msg], unread: i64) -> Option<UnreadStart> {
    let theirs: Vec<&Msg> = rows
        .iter()
        .filter(|m| !py::truthy_opt(m.get("me")) && kind(m) != "notice")
        .collect();
    if unread <= 0 || theirs.is_empty() {
        return None;
    }
    let count = usize::try_from(unread).map_or(theirs.len(), |n| n.min(theirs.len()));
    Some(UnreadStart {
        id: text(theirs[theirs.len() - count], "id").to_string(),
        count,
    })
}
