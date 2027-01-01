use super::super::bubble::FAILED;
use super::super::look::{int, text};
use super::{Call, Item, Msg, PAGE, PageKind, Thread};
use crate::util::py;

#[derive(Clone, Debug, Default)]
pub(super) struct Away {
    pub(super) jumped: bool,
    pub(super) newer: bool,
    asked: Option<String>,
    jumps: u64,
    newer_asked: bool,
    arrived: Vec<Msg>,
    newest_ts: i64,
    pub(super) not_found: String,
    pub(super) not_reached: String,
}

#[derive(Clone, Debug)]
pub(super) struct Unsettled {
    msg: Msg,
    own_files: Msg,
}

fn is_unsettled(id: &str) -> bool {
    id.starts_with("sending-")
}

impl Thread {
    pub(in super::super) fn go_to(&mut self, id: &str) -> bool {
        if self.is_replies() || self.bubbles.contains_key(id) {
            return false;
        }
        self.away.jumps += 1;
        self.away.asked = Some(id.to_string());
        self.away.not_found.clear();
        self.away.not_reached.clear();
        self.away.arrived.clear();
        self.calls.push(Call::Around {
            serial: self.serial,
            message: id.to_string(),
            before: PAGE,
            after: PAGE,
            kind: PageKind::Jump(self.away.jumps),
        });
        true
    }

    pub(in super::super) fn latest(&mut self) -> bool {
        if !self.away.newer {
            return false;
        }
        self.start_over();
        true
    }

    pub(in super::super) fn newer(&mut self) -> bool {
        if !self.away.newer || self.away.newer_asked || self.away.asked.is_some() {
            return false;
        }
        let Some(last) = self.last_shown() else {
            return false;
        };
        self.away.newer_asked = true;
        self.away.arrived.clear();
        self.calls.push(Call::Around {
            serial: self.serial,
            message: text(&last, "id").to_string(),
            before: 0,
            after: PAGE,
            kind: PageKind::Newer,
        });
        true
    }

    pub(super) fn older_around(&self) -> Option<Call> {
        let first = self.items.iter().find_map(|item| match item {
            Item::Msg(id) => Some(id.clone()),
            Item::Day { .. } | Item::Unread { .. } => None,
        })?;
        Some(Call::Around {
            serial: self.serial,
            message: first,
            before: PAGE,
            after: 0,
            kind: PageKind::Older,
        })
    }

    pub(super) fn jump_page(&mut self, jump: u64, rows: Vec<Msg>) {
        if jump != self.away.jumps {
            return;
        }
        let Some(wanted) = self.away.asked.take() else {
            return;
        };
        let Some(older) = rows.iter().position(|m| text(m, "id") == wanted) else {
            self.away.not_found = wanted;
            return;
        };
        let newer = rows.len() - older - 1;
        let newest_ts = self
            .last
            .as_ref()
            .map_or(0, |m| int(m.get("ts")))
            .max(self.away.newest_ts);
        let before = std::mem::take(&mut self.away);
        self.clear_messages();
        self.away = Away {
            jumped: true,
            newer: newer >= PAGE as usize,
            jumps: before.jumps,
            arrived: before.arrived,
            newest_ts,
            ..Away::default()
        };
        self.viewer.at_bottom = false;
        self.more = older >= PAGE as usize;
        for m in rows {
            self.add(m);
        }
        self.calls.push(Call::Pins {
            serial: self.serial,
        });
        self.ask_phone_if_out();
        if !self.away.newer {
            self.meet_the_end();
        }
    }

    pub(super) fn jump_failed(&mut self, jump: u64) {
        if jump != self.away.jumps {
            return;
        }
        if let Some(wanted) = self.away.asked.take() {
            self.away.not_reached = wanted;
        }
    }

    pub(super) fn newer_page(&mut self, rows: Vec<Msg>) {
        self.away.newer_asked = false;
        if rows.is_empty() {
            return;
        }
        let newer: Vec<Msg> = rows
            .into_iter()
            .filter(|m| !self.bubbles.contains_key(text(m, "id")))
            .collect();
        self.away.newer = newer.len() >= PAGE as usize;
        for m in newer {
            self.add(m);
        }
        if !self.away.newer {
            self.meet_the_end();
        }
    }

    fn meet_the_end(&mut self) {
        let shown_to = self.last.as_ref().map_or(0, |m| int(m.get("ts")));
        for m in std::mem::take(&mut self.away.arrived) {
            if int(m.get("ts")) >= shown_to {
                self.add(m);
            }
        }
        self.put_unsettled_back();
    }

    pub(super) fn hold_arrival(&mut self, m: Msg) {
        self.away.arrived.push(m);
    }

    pub(super) fn take_held(&mut self) {
        self.put_unsettled_back();
        for m in std::mem::take(&mut self.away.arrived) {
            self.message(m);
        }
    }

    pub(super) fn note_arrival(&mut self, m: &Msg) {
        if self.away.asked.is_some() || self.away.newer_asked {
            self.hold_arrival(m.clone());
        }
    }

    pub(super) fn forget_arrival(&mut self, id: &str) {
        self.away.arrived.retain(|m| text(m, "id") != id);
    }

    pub(super) fn message_beyond(&mut self, m: Msg) {
        let id = text(&m, "id").to_string();
        if self.bubbles.contains_key(&id) {
            return self.redo(&id, m);
        }
        if let Some(mine) = self.sent_copy(&m) {
            self.expected.retain(|e| e.id != mine);
            self.unsettled.retain(|u| text(&u.msg, "id") != mine);
        }
        let ts = int(m.get("ts"));
        if ts <= self.away.newest_ts {
            return;
        }
        self.away.newest_ts = ts;
        if !py::truthy_opt(m.get("me")) {
            let n = int(self.chat.get("unread")) + 1;
            self.chat.insert("unread".into(), n.into());
            self.about.said(text(&m, "sender"));
        }
    }

    pub(super) fn set_unsettled_aside(&mut self) {
        let aside: Vec<Unsettled> = self
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Msg(id) if is_unsettled(id) => self.bubbles.get(id),
                _ => None,
            })
            .map(|b| Unsettled {
                msg: b.msg.clone(),
                own_files: b.own_files.clone(),
            })
            .collect();
        self.unsettled.extend(aside);
    }

    pub(super) fn set_aside(&mut self, msg: Msg, own_files: Msg) {
        self.unsettled.push(Unsettled { msg, own_files });
    }

    pub(super) fn unsettled(&self, id: &str) -> Option<&Msg> {
        self.unsettled
            .iter()
            .map(|u| &u.msg)
            .find(|m| text(m, "id") == id)
    }

    pub(super) fn drop_unsettled(&mut self, id: &str) {
        self.unsettled.retain(|u| text(&u.msg, "id") != id);
    }

    pub(super) fn unsettled_failed(&mut self, id: &str) {
        for u in &mut self.unsettled {
            if text(&u.msg, "id") == id {
                u.msg.insert("status".into(), FAILED.into());
            }
        }
    }

    fn put_unsettled_back(&mut self) {
        for Unsettled { msg, own_files } in std::mem::take(&mut self.unsettled) {
            let id = text(&msg, "id").to_string();
            let here_already = self
                .expected
                .iter()
                .find(|e| e.id == id)
                .and_then(|e| e.sent_id.as_ref())
                .is_some_and(|sent| self.bubbles.contains_key(sent));
            if here_already {
                self.expected.retain(|e| e.id != id);
                continue;
            }
            self.add(msg);
            if let Some(b) = self.bubbles.get_mut(&id) {
                b.own_files = own_files;
            }
        }
    }
}

#[cfg(test)]
mod tests;
