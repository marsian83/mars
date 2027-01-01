use mars_install_proto::MediumCheck;
use mars_install_proto::PartitionRole;
use mars_install_proto::Request;

use super::labelled::labelled_field;
use crate::app::flow::Flow;
use crate::app::pending::Pending;
use crate::draw::Hint;
use crate::draw::Page;
use crate::draw::Para;
use crate::draw::Row;
use crate::draw::Tone;
use crate::field::Edit;
use crate::field::TextField;
use crate::format;
use crate::input::Key;
use crate::words;
use crate::words::confirm;
use crate::words::keys;

const LOST_SHOWN: usize = 4;
const SUB_INDENT: u16 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum ConfirmFocus {
    #[default]
    Word,
    Tick,
}

#[derive(Default)]
pub(crate) struct ConfirmForm {
    pub(crate) typed: TextField,
    pub(crate) paste_refused: bool,
    pub(crate) tick: bool,
    pub(crate) focus: ConfirmFocus,
}

impl ConfirmForm {
    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }
}

pub(in crate::app) enum Planned {
    Erase,
    Shrink {
        name: String,
        from_bytes: u64,
        to_bytes: u64,
    },
    Free,
}

impl Flow {
    pub(in crate::app) fn confirm_entered(&mut self) {
        self.confirm.focus = if self.typed_word().is_some() {
            ConfirmFocus::Word
        } else {
            ConfirmFocus::Tick
        };
    }

    fn typed_word(&self) -> Option<&'static str> {
        self.engine
            .plan
            .as_ref()
            .and_then(|offered| offered.plan.body.typed_word)
            .map(mars_install_proto::TypedWord::word)
    }

    fn asks_tick(&self) -> bool {
        self.engine
            .plan
            .as_ref()
            .is_some_and(|offered| offered.bitlocker_ack.is_some())
    }

    #[must_use]
    pub(in crate::app) fn planned(&self) -> Option<Planned> {
        let body = &self.engine.plan.as_ref()?.plan.body;
        let Some(beside) = &body.beside else {
            return Some(Planned::Erase);
        };
        let Some(shrink) = &beside.shrink else {
            return Some(Planned::Free);
        };
        let scanned = self
            .engine
            .machine
            .as_ref()
            .and_then(|machine| machine.disks.iter().find(|disk| disk.id == body.disk))
            .and_then(|disk| {
                disk.partitions
                    .iter()
                    .find(|part| part.number == Some(shrink.partition))
            });
        Some(Planned::Shrink {
            name: scanned.map_or_else(|| shrink.path.clone(), words::contents_name),
            from_bytes: shrink.old_size_bytes,
            to_bytes: shrink.new_size_bytes,
        })
    }

    #[must_use]
    pub(in crate::app) fn planned_mars_bytes(&self) -> u64 {
        self.engine
            .plan
            .as_ref()
            .and_then(|offered| {
                offered
                    .plan
                    .body
                    .partitions
                    .iter()
                    .find(|part| part.role == PartitionRole::Root)
            })
            .map_or(0, |root| root.size_bytes)
    }

    #[must_use]
    pub(in crate::app) fn planned_encrypt(&self) -> bool {
        self.engine
            .plan
            .as_ref()
            .is_some_and(|offered| offered.plan.body.encrypt)
    }

    pub(in crate::app) fn confirm_key(&mut self, key: &Key) {
        match (self.confirm.focus, key) {
            (_, Key::Tab | Key::BackTab | Key::Up | Key::Down)
                if self.asks_tick() && self.typed_word().is_some() =>
            {
                self.confirm.focus = match self.confirm.focus {
                    ConfirmFocus::Word => ConfirmFocus::Tick,
                    ConfirmFocus::Tick => ConfirmFocus::Word,
                };
            }
            (ConfirmFocus::Word, Key::Paste(_)) => self.confirm.paste_refused = true,
            (ConfirmFocus::Word, _) => {
                if self.confirm.typed.edit(key) == Edit::Changed {
                    self.confirm.paste_refused = false;
                    self.problem = None;
                }
            }
            (ConfirmFocus::Tick, Key::Char(' ')) => self.confirm.tick = !self.confirm.tick,
            (ConfirmFocus::Tick, _) => {}
        }
    }

    pub(in crate::app) fn confirm_proceed(&mut self) {
        let typed = self.confirm.typed.text();
        if let Some(word) = self.typed_word() {
            if typed.is_empty() {
                return;
            }
            if typed != word {
                self.why = Some(confirm::type_first(word));
                return;
            }
        }
        let asks_tick = self.asks_tick();
        if asks_tick && !self.confirm.tick {
            self.why = Some(confirm::TICK_FIRST.to_owned());
            return;
        }
        let Some(offered) = &self.engine.plan else {
            return;
        };
        let request = Request::Confirm {
            plan_id: offered.plan_id,
            plan_digest: offered.plan.digest.clone(),
            typed: typed.to_owned(),
            bitlocker_key_ack: asks_tick && self.confirm.tick,
        };
        self.problem = None;
        self.send(request, Pending::Confirm);
    }

    #[must_use]
    pub(in crate::app) fn confirm_page(&self) -> Page {
        let (Some(offered), Some(planned)) = (&self.engine.plan, self.planned()) else {
            return Page {
                rows: vec![Row::text(confirm::PLANNING, Tone::Quiet)],
                ..Page::default()
            };
        };
        let model = &offered.plan.body.model;
        let (title, line, next, verb) = match &planned {
            Planned::Erase => (
                confirm::erase(model),
                confirm::ERASE_SUB.to_owned(),
                confirm::ERASE_NEXT.to_owned(),
                confirm::erase_verb(model),
            ),
            Planned::Shrink { name, .. } => (
                confirm::shrink(name),
                confirm::shrink_sub(name),
                confirm::shrink_next(name),
                confirm::shrink_verb(name),
            ),
            Planned::Free => (
                confirm::FREE.to_owned(),
                confirm::FREE_SUB.to_owned(),
                confirm::FREE_NEXT.to_owned(),
                confirm::FREE_VERB.to_owned(),
            ),
        };
        let word = self.typed_word();
        let ready = word.is_none_or(|word| self.confirm.typed.text() == word)
            && (!self.asks_tick() || self.confirm.tick);
        let mut hints = Vec::new();
        if self.asks_tick() {
            let key = if word.is_some() {
                keys::TAB
            } else {
                keys::SPACE
            };
            hints.push(Hint::new(key, keys::TICK));
        }
        Page {
            title,
            line,
            rows: self.confirm_rows(&planned, word, &verb),
            hints,
            next: Some(Hint::new(keys::ENTER, &next).on_if(ready)),
            ..Page::default()
        }
    }

    fn confirm_rows(&self, planned: &Planned, word: Option<&str>, verb: &str) -> Vec<Row> {
        let mut rows = self.lost_rows();
        let mars = format::bytes(self.planned_mars_bytes());
        if let Planned::Shrink {
            name,
            from_bytes,
            to_bytes,
        } = planned
        {
            rows.push(Row::text(
                &confirm::shrinks(name, &format::bytes(*from_bytes), &format::bytes(*to_bytes)),
                Tone::Plain,
            ));
        }
        let encrypted = if self.planned_encrypt() {
            confirm::ENCRYPTED
        } else {
            confirm::NOT_ENCRYPTED
        };
        rows.push(Row::text(
            &format!("{} · {encrypted}", confirm::gets(&mars)),
            Tone::Plain,
        ));
        if matches!(planned, Planned::Shrink { .. }) {
            rows.push(Row::text(confirm::POWER, Tone::Quiet));
        }
        rows.push(Row::blank());
        if let Some(row) = self.medium_row() {
            rows.push(row);
        }
        if self.asks_tick() {
            let mark = if self.confirm.tick { "[x] " } else { "[ ] " };
            rows.push(
                Row::of(vec![
                    Para::text(&format!("{mark}{}", confirm::BITLOCKER), Tone::Strong),
                    Para::text(confirm::BITLOCKER_SUB, Tone::Quiet).indented(SUB_INDENT),
                ])
                .focused_if(self.confirm.focus == ConfirmFocus::Tick),
            );
        }
        if let Some(word) = word {
            rows.push(self.word_row(word, verb));
        }
        rows
    }

    fn medium_row(&self) -> Option<Row> {
        match self.engine.state.as_ref()?.medium {
            MediumCheck::Checking => Some(Row::text(confirm::MEDIUM_CHECKING, Tone::Quiet)),
            MediumCheck::Failed => Some(Row::text(confirm::MEDIUM_FAILED, Tone::Danger)),
            MediumCheck::Passed => None,
        }
    }

    fn lost_rows(&self) -> Vec<Row> {
        let Some(offered) = &self.engine.plan else {
            return Vec::new();
        };
        let lost = &offered.plan.body.lost;
        if lost.is_empty() {
            return Vec::new();
        }
        let mut rows = vec![Row::text(confirm::LOST, Tone::Danger)];
        for part in lost.iter().take(LOST_SHOWN) {
            rows.push(Row::text(
                &format!(
                    "  {}  {}",
                    words::contents_name(part),
                    format::bytes(part.size_bytes)
                ),
                Tone::Danger,
            ));
        }
        if let Some(more) = lost.get(LOST_SHOWN..).filter(|more| !more.is_empty()) {
            let bytes = more.iter().map(|part| part.size_bytes).sum();
            rows.push(Row::text(
                &format!(
                    "  {}  {}",
                    confirm::more_parts(more.len()),
                    format::bytes(bytes)
                ),
                Tone::Danger,
            ));
        }
        rows.push(Row::blank());
        rows
    }

    fn word_row(&self, word: &str, verb: &str) -> Row {
        let typed = self.confirm.typed.text();
        let near = !typed.is_empty() && typed != word && typed.to_uppercase() == word;
        let (note, tone) = if self.confirm.paste_refused {
            (confirm::NO_PASTE.to_owned(), Tone::Danger)
        } else if near {
            (confirm::capitals(word), Tone::Danger)
        } else {
            (confirm::BACK_KEEPS.to_owned(), Tone::Quiet)
        };
        labelled_field(
            &confirm::type_to(word, verb),
            &self.confirm.typed,
            false,
            None,
            Some((note, tone)),
        )
        .focused_if(self.confirm.focus == ConfirmFocus::Word)
    }
}
