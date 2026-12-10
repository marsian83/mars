use mars_install_proto::Answer;
use mars_install_proto::PassphraseStrength;
use mars_install_proto::Request;
use mars_install_proto::Secret;
use zeroize::Zeroizing;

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
use crate::input::Key;
use crate::words;
use crate::words::common;
use crate::words::keyboard;
use crate::words::keys;
use crate::words::passphrase;

const SETTLE_TICKS: u64 = 2;
const METER_BARS: u8 = 4;
const SUB_INDENT: u16 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum PassphraseFocus {
    #[default]
    Same,
    Value,
    Repeat,
}

pub(crate) struct PassphraseForm {
    pub(crate) same: bool,
    pub(crate) value: TextField,
    pub(crate) repeat: TextField,
    pub(crate) asked: Option<u64>,
    pub(crate) checked: Zeroizing<String>,
    pub(crate) edited_at: Option<u64>,
    pub(crate) warned: bool,
    pub(crate) focus: PassphraseFocus,
}

impl Default for PassphraseForm {
    fn default() -> Self {
        Self {
            same: true,
            value: TextField::default(),
            repeat: TextField::default(),
            asked: None,
            checked: Zeroizing::default(),
            edited_at: None,
            warned: false,
            focus: PassphraseFocus::Same,
        }
    }
}

impl Flow {
    fn passphrase_value(&self) -> &str {
        if self.passphrase.same {
            self.account.password.text()
        } else {
            self.passphrase.value.text()
        }
    }

    fn passphrase_repeat(&self) -> &str {
        if self.passphrase.same {
            self.account.password.text()
        } else {
            self.passphrase.repeat.text()
        }
    }

    fn strength(&self) -> Option<&PassphraseStrength> {
        let measured = self.engine.strength.as_ref()?;
        let current = Some(measured.id) == self.passphrase.asked
            && self.passphrase.checked.as_str() == self.passphrase_value();
        current.then_some(&measured.strength)
    }

    fn only_same(&self) -> bool {
        self.passphrase.same && self.strength().is_some_and(|strength| !strength.weak)
    }

    fn weak(&self) -> bool {
        !self.only_same() && self.strength().is_some_and(|strength| strength.weak)
    }

    fn untypable(&self) -> usize {
        self.strength()
            .map_or(0, |strength| strength.untypable.len())
    }

    fn passphrase_ready(&self) -> bool {
        let value = self.passphrase_value();
        !value.is_empty() && value == self.passphrase_repeat() && self.strength().is_some()
    }

    pub(in crate::app) fn passphrase_entered(&mut self) {
        self.measure_passphrase();
    }

    pub(in crate::app) fn passphrase_tick(&mut self) {
        let Some(edited_at) = self.passphrase.edited_at else {
            return;
        };
        if self.ticks.wrapping_sub(edited_at) >= SETTLE_TICKS {
            self.measure_passphrase();
        }
    }

    fn measure_passphrase(&mut self) {
        self.passphrase.edited_at = None;
        self.passphrase.warned = false;
        let value = self.passphrase_value().to_owned();
        if value.is_empty() {
            self.passphrase.asked = None;
            self.passphrase.checked = Zeroizing::default();
            return;
        }
        let request = Request::CheckPassphrase {
            value: Secret::new(value.clone()),
        };
        self.passphrase.checked = Zeroizing::new(value);
        self.passphrase.asked = Some(self.send(request, Pending::CheckPassphrase));
    }

    fn passphrase_controls(&self) -> Vec<PassphraseFocus> {
        if self.passphrase.same {
            vec![PassphraseFocus::Same]
        } else {
            vec![
                PassphraseFocus::Same,
                PassphraseFocus::Value,
                PassphraseFocus::Repeat,
            ]
        }
    }

    pub(in crate::app) fn passphrase_key(&mut self, key: &Key) {
        let controls = self.passphrase_controls();
        let at = controls
            .iter()
            .position(|focus| *focus == self.passphrase.focus)
            .unwrap_or(0);
        let moved = match key {
            Key::Tab | Key::Down => controls.get(at + 1),
            Key::BackTab | Key::Up => at.checked_sub(1).and_then(|at| controls.get(at)),
            _ => None,
        };
        if let Some(moved) = moved {
            self.passphrase.focus = *moved;
            return;
        }
        let edit = match self.passphrase.focus {
            PassphraseFocus::Same if *key == Key::Char(' ') => {
                self.passphrase.same = !self.passphrase.same;
                if !self.passphrase.same {
                    self.passphrase.focus = PassphraseFocus::Value;
                }
                Edit::Changed
            }
            PassphraseFocus::Same => Edit::Ignored,
            PassphraseFocus::Value => self.passphrase.value.edit(key),
            PassphraseFocus::Repeat => self.passphrase.repeat.edit(key),
        };
        if edit == Edit::Changed {
            self.passphrase.edited_at = Some(self.ticks);
            self.passphrase.warned = false;
            self.problem = None;
        }
    }

    pub(in crate::app) fn passphrase_proceed(&mut self) {
        if !self.passphrase_ready() {
            let why = if self.passphrase.same {
                passphrase::TYPE_LOGIN
            } else {
                passphrase::TYPE_TWICE
            };
            self.why = Some(why.to_owned());
            return;
        }
        let untypable = self.untypable();
        if (self.weak() || untypable > 0) && !self.passphrase.warned {
            self.passphrase.warned = true;
            return;
        }
        let answer = if self.passphrase.same {
            Answer::DiskPassphraseSameAsLogin
        } else {
            Answer::DiskPassphrase {
                value: Secret::new(self.passphrase_value().to_owned()),
                repeat: Secret::new(self.passphrase_repeat().to_owned()),
                accept_weak: self.strength().is_some_and(|strength| strength.weak),
                accept_untypable: untypable > 0,
            }
        };
        self.problem = None;
        self.send(Request::Answer { answer }, Pending::Passphrase);
    }

    #[must_use]
    pub(in crate::app) fn passphrase_page(&self) -> Page {
        let keyboard_name = match self.chosen_keyboard() {
            Some(entry) if !entry.starts_as_us => entry.name.as_str(),
            _ => keyboard::US,
        };
        let next = if self.passphrase.warned {
            passphrase::ANYWAY
        } else {
            common::NEXT
        };
        let mut hints = Vec::new();
        if self.passphrase.focus == PassphraseFocus::Same {
            hints.push(Hint::new(keys::SPACE, keys::SWITCH));
        } else {
            hints.push(Hint::new(keys::TAB, keys::NEXT_FIELD));
        }
        Page {
            title: passphrase::TITLE.to_owned(),
            line: passphrase::line(keyboard_name),
            rows: self.passphrase_rows(),
            hints,
            next: Some(Hint::new(keys::ENTER, next).on_if(self.passphrase_ready())),
            ..Page::default()
        }
    }

    fn passphrase_rows(&self) -> Vec<Row> {
        let form = &self.passphrase;
        let mark = if form.same { "[x] " } else { "[ ] " };
        let mut rows = vec![
            Row::of(vec![
                Para::text(&format!("{mark}{}", passphrase::SAME), Tone::Strong),
                Para::text(passphrase::SAME_SUB, Tone::Quiet).indented(SUB_INDENT),
            ])
            .focused_if(form.focus == PassphraseFocus::Same),
        ];
        if !form.same {
            let mismatch = !form.repeat.is_empty()
                && form.value.text() != form.repeat.text()
                && form.repeat.text().chars().count() >= form.value.text().chars().count();
            let note = mismatch.then(|| (passphrase::MISMATCH.to_owned(), Tone::Danger));
            rows.push(
                labelled_field(passphrase::VALUE, &form.value, true, None, None)
                    .focused_if(form.focus == PassphraseFocus::Value),
            );
            rows.push(
                labelled_field(passphrase::REPEAT, &form.repeat, true, None, note)
                    .focused_if(form.focus == PassphraseFocus::Repeat),
            );
        }
        rows.extend(self.strength_rows());
        rows
    }

    fn strength_rows(&self) -> Vec<Row> {
        let Some(strength) = self.strength() else {
            return Vec::new();
        };
        let lit = strength.score.clamp(1, METER_BARS);
        let meter: String = (1..=METER_BARS)
            .map(|bar| if bar <= lit { '■' } else { '□' })
            .collect();
        let named = passphrase::STRENGTH
            .get(usize::from(strength.score))
            .copied()
            .unwrap_or_default();
        let mut rows = vec![
            Row::blank(),
            Row::text(&format!("{meter} {named}"), Tone::Strong),
        ];
        if !self.only_same() {
            if let Some(first) = strength.feedback.first() {
                rows.push(Row::text(words::feedback_line(*first), Tone::Quiet));
            }
        }
        if self.passphrase.warned {
            let warning = match self.untypable() {
                0 => passphrase::WEAK.to_owned(),
                count => passphrase::untypable(count),
            };
            rows.push(Row::text(&warning, Tone::Danger));
        }
        rows
    }
}
