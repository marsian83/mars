use mars_install_proto::Answer;
use mars_install_proto::Request;

use crate::app::flow::Flow;
use crate::app::pending::Pending;
use crate::draw::Hint;
use crate::draw::Page;
use crate::draw::Row;
use crate::draw::Tone;
use crate::input::Key;
use crate::words::common;
use crate::words::keys;
use crate::words::look;

#[derive(Default)]
pub(crate) struct LookForm {
    pub(crate) at: usize,
}

impl Flow {
    pub(in crate::app) fn look_key(&mut self, key: &Key) {
        let last = self.catalog.themes.len().saturating_sub(1);
        self.look.at = match key {
            Key::Up | Key::Left | Key::BackTab => self.look.at.saturating_sub(1),
            Key::Down | Key::Right | Key::Tab => (self.look.at + 1).min(last),
            _ => return,
        };
        self.problem = None;
    }

    pub(in crate::app) fn look_proceed(&mut self) {
        let Some(theme) = self.catalog.themes.get(self.look.at) else {
            return;
        };
        let answer = Answer::Theme {
            name: theme.id.clone(),
        };
        self.send(Request::Answer { answer }, Pending::Theme);
    }

    #[must_use]
    pub(in crate::app) fn look_page(&self) -> Page {
        let rows = self
            .catalog
            .themes
            .iter()
            .enumerate()
            .map(|(at, theme)| {
                let chosen = at == self.look.at;
                let (mark, tone) = if chosen {
                    ("(*) ", Tone::Strong)
                } else {
                    ("( ) ", Tone::Plain)
                };
                Row::text(&format!("{mark}{}", theme.name), tone).focused_if(chosen)
            })
            .collect();
        Page {
            title: look::TITLE.to_owned(),
            line: look::LINE.to_owned(),
            rows,
            hints: vec![Hint::new(keys::ARROWS, keys::PICK)],
            next: Some(Hint::new(keys::ENTER, common::NEXT)),
            ..Page::default()
        }
    }
}
