use mars_install_proto::Request;
use mars_install_proto::UnfinishedAction;
use mars_install_proto::UnfinishedStage;

use crate::app::flow::Flow;
use crate::app::pending::Pending;
use crate::draw::Hint;
use crate::draw::Page;
use crate::draw::Para;
use crate::draw::Row;
use crate::draw::Tone;
use crate::input::Key;
use crate::words;
use crate::words::keys;
use crate::words::repair;
use crate::words::unfinished;

const SUB_INDENT: u16 = 4;

#[derive(Default)]
pub(crate) struct UnfinishedForm {
    pub(crate) chosen: Option<UnfinishedAction>,
    pub(crate) warned: bool,
}

impl Flow {
    fn offers(&self) -> &[UnfinishedAction] {
        self.engine
            .unfinished
            .as_ref()
            .map_or(&[], |found| found.offers.as_slice())
    }

    fn unfinished_action(&self) -> Option<UnfinishedAction> {
        let offers = self.offers();
        self.unfinished
            .chosen
            .filter(|chosen| offers.contains(chosen))
            .or_else(|| offers.first().copied())
    }

    pub(in crate::app) fn unfinished_key(&mut self, key: &Key) {
        if matches!(key, Key::Char('r' | 'R')) {
            self.start_repair();
            return;
        }
        let offers = self.offers();
        let at = self
            .unfinished_action()
            .and_then(|action| offers.iter().position(|offer| *offer == action))
            .unwrap_or(0);
        let moved = match key {
            Key::Up | Key::BackTab => at.checked_sub(1),
            Key::Down | Key::Tab => Some(at + 1),
            _ => None,
        };
        let Some(chosen) = moved.and_then(|at| offers.get(at)).copied() else {
            return;
        };
        self.unfinished.chosen = Some(chosen);
        self.unfinished.warned = false;
        self.problem = None;
    }

    pub(in crate::app) fn unfinished_proceed(&mut self) {
        let Some(action) = self.unfinished_action() else {
            return;
        };
        if action == UnfinishedAction::Remove && !self.unfinished.warned {
            self.unfinished.warned = true;
            return;
        }
        self.problem = None;
        self.unfinished.warned = false;
        self.send(Request::Unfinished { action }, Pending::Unfinished);
    }

    #[must_use]
    pub(in crate::app) fn unfinished_page(&self) -> Page {
        let found = self.engine.unfinished.as_ref();
        let stage = found.map_or(UnfinishedStage::NothingChanged, |found| found.stage);
        let action = self.unfinished_action();
        let mut rows: Vec<Row> = self
            .offers()
            .iter()
            .map(|offer| {
                let chosen = Some(*offer) == action;
                let (mark, tone) = if chosen {
                    ("(*) ", Tone::Strong)
                } else {
                    ("( ) ", Tone::Plain)
                };
                Row::of(vec![
                    Para::text(
                        &format!("{mark}{}", words::action_name(stage, *offer)),
                        tone,
                    ),
                    Para::text(words::action_line(stage, *offer), Tone::Quiet).indented(SUB_INDENT),
                ])
                .focused_if(chosen)
            })
            .collect();
        if found.is_none() || self.busy() {
            let waiting = if found.is_some() {
                unfinished::WORKING
            } else {
                unfinished::LOOKING
            };
            rows.push(Row::text(
                &format!("{} {waiting}", self.spinner()),
                Tone::Quiet,
            ));
        }
        if self.unfinished.warned {
            rows.push(Row::text(unfinished::REMOVE_WARNING, Tone::Danger));
        }
        let next = if self.unfinished.warned {
            unfinished::REMOVE_ANYWAY
        } else {
            action.map_or(words::common::NEXT, words::action_next)
        };
        Page {
            title: found.map_or_else(
                || unfinished::LOOKING.to_owned(),
                |found| unfinished::title(&found.model),
            ),
            line: found
                .map(|found| words::stage_line(found.stage).to_owned())
                .unwrap_or_default(),
            rows,
            hints: vec![
                Hint::new(keys::ARROWS, keys::PICK),
                Hint::new(keys::REPAIR, repair::LINK),
            ],
            next: Some(Hint::new(keys::ENTER, next).on_if(action.is_some())),
            ..Page::default()
        }
    }
}
