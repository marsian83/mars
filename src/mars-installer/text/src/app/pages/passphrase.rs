use mars_install_proto::Answer;
use mars_install_proto::AnswerKind;
use mars_install_proto::AnswerProblem;
use mars_install_proto::AnswerStatus;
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
    pub(crate) checked: Measured,
    pub(crate) edited_at: Option<u64>,
    pub(crate) warned: bool,
    pub(crate) focus: PassphraseFocus,
}

pub(crate) enum Measured {
    Nothing,
    Login,
    Typed(Zeroizing<String>),
}

impl Default for PassphraseForm {
    fn default() -> Self {
        Self {
            same: true,
            value: TextField::default(),
            repeat: TextField::default(),
            asked: None,
            checked: Measured::Nothing,
            edited_at: None,
            warned: false,
            focus: PassphraseFocus::Same,
        }
    }
}

impl Flow {
    fn strength(&self) -> Option<&PassphraseStrength> {
        let measured = self.engine.strength.as_ref()?;
        let current = match &self.passphrase.checked {
            Measured::Nothing => false,
            Measured::Login => self.passphrase.same,
            Measured::Typed(text) => {
                !self.passphrase.same && text.as_str() == self.passphrase.value.text()
            }
        };
        (current && Some(measured.id) == self.passphrase.asked).then_some(&measured.strength)
    }

    fn weak(&self) -> bool {
        self.strength().is_some_and(|strength| strength.weak)
    }

    fn untypable(&self) -> usize {
        if self.passphrase.same {
            return 0;
        }
        self.strength()
            .map_or(0, |strength| strength.untypable.len())
    }

    fn login_untypable(&self) -> bool {
        if !self.passphrase.same {
            return false;
        }
        let measured = self
            .strength()
            .is_some_and(|strength| !strength.untypable.is_empty());
        let held = self.engine.state.as_ref().is_some_and(|state| {
            state.passphrase_same_as_login
                && matches!(
                    state.answers.get(&AnswerKind::DiskPassphrase),
                    Some(AnswerStatus::Invalid { problems }) if problems.contains(&AnswerProblem::Untypable)
                )
        });
        measured || held
    }

    fn passphrase_kept(&self) -> bool {
        let Some(state) = &self.engine.state else {
            return false;
        };
        !self.passphrase.same
            && self.passphrase.value.is_empty()
            && !state.passphrase_same_as_login
            && state.answers.get(&AnswerKind::DiskPassphrase) == Some(&AnswerStatus::Valid)
    }

    fn passphrase_ready(&self) -> bool {
        if self.passphrase_kept() {
            return true;
        }
        let typed_twice = (self.passphrase.same && !self.login_untypable())
            || (!self.passphrase.value.is_empty()
                && self.passphrase.value.text() == self.passphrase.repeat.text());
        typed_twice && self.strength().is_some()
    }

    pub(in crate::app) fn passphrase_entered(&mut self) {
        self.measure_passphrase();
    }

    pub(in crate::app) fn passphrase_tick(&mut self) {
        let Some(edited_at) = self.passphrase.edited_at else {
            return;
        };
        if self.ticks.wrapping_sub(edited_at) < SETTLE_TICKS {
            return;
        }
        if self.strength().is_some() {
            self.passphrase.edited_at = None;
        } else {
            self.measure_passphrase();
        }
    }

    fn measure_passphrase(&mut self) {
        self.passphrase.edited_at = None;
        self.passphrase.warned = false;
        let (request, checked) = if self.passphrase.same {
            (
                Request::CheckPassphrase {
                    value: None,
                    same_as_login: true,
                },
                Measured::Login,
            )
        } else if self.passphrase.value.is_empty() {
            self.passphrase.asked = None;
            self.passphrase.checked = Measured::Nothing;
            return;
        } else {
            let value = self.passphrase.value.text().to_owned();
            (
                Request::CheckPassphrase {
                    value: Some(Secret::new(value.clone())),
                    same_as_login: false,
                },
                Measured::Typed(Zeroizing::new(value)),
            )
        };
        self.passphrase.checked = checked;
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
        if self.passphrase_kept() {
            self.forward();
            return;
        }
        if !self.passphrase_ready() {
            let why = if self.login_untypable() {
                passphrase::LOGIN_UNTYPABLE
            } else if self.passphrase.same {
                passphrase::TYPE_LOGIN
            } else {
                passphrase::TYPE_TWICE
            };
            self.why = Some(why.to_owned());
            return;
        }
        let weak = self.weak();
        let untypable = self.untypable() > 0;
        if (weak || untypable) && !self.passphrase.warned {
            self.passphrase.warned = true;
            return;
        }
        let answer = if self.passphrase.same {
            Answer::DiskPassphraseSameAsLogin { accept_weak: weak }
        } else {
            Answer::DiskPassphrase {
                value: Secret::new(self.passphrase.value.text().to_owned()),
                repeat: Secret::new(self.passphrase.repeat.text().to_owned()),
                accept_weak: weak,
                accept_untypable: untypable,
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
        if self.login_untypable() {
            rows.push(Row::text(passphrase::LOGIN_UNTYPABLE, Tone::Danger));
        }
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
        if let Some(first) = strength.feedback.first() {
            rows.push(Row::text(words::feedback_line(*first), Tone::Quiet));
        }
        if self.passphrase.warned {
            if self.weak() {
                rows.push(Row::text(passphrase::WEAK, Tone::Danger));
            }
            let untypable = self.untypable();
            if untypable > 0 {
                rows.push(Row::text(&passphrase::untypable(untypable), Tone::Danger));
            }
        }
        rows
    }
}
