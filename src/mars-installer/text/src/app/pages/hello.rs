use mars_install_proto::Answer;
use mars_install_proto::Request;

use crate::app::flow::Flow;
use crate::app::pending::Pending;
use crate::draw::Hint;
use crate::draw::Page;
use crate::draw::Para;
use crate::draw::Piece;
use crate::draw::Row;
use crate::draw::Tone;
use crate::input::Key;
use crate::words::LANGUAGES;
use crate::words::Language;
use crate::words::hello;
use crate::words::keys;
use crate::words::repair;

#[derive(Default)]
pub(crate) struct HelloForm {
    pub(crate) at: usize,
}

impl Flow {
    #[must_use]
    pub(in crate::app) fn language(&self) -> Language {
        self.catalog
            .languages
            .get(self.hello.at)
            .copied()
            .unwrap_or(LANGUAGES[0])
    }

    pub(in crate::app) fn hello_key(&mut self, key: &Key) {
        match key {
            Key::Char('r' | 'R') => {
                self.start_repair();
                return;
            }
            Key::Char('t' | 'T') => {
                self.try_mars();
                return;
            }
            _ => {}
        }
        let count = self.catalog.languages.len();
        let at = match key {
            Key::Left | Key::Up | Key::BackTab => self.hello.at.checked_sub(1),
            Key::Right | Key::Down | Key::Tab => Some(self.hello.at + 1).filter(|at| *at < count),
            _ => None,
        };
        let Some(at) = at else {
            return;
        };
        self.hello.at = at;
        let language = self.language();
        language.keyboard.clone_into(&mut self.keyboard.chosen);
        if self.catalog.live_zone.is_none() {
            language.zone.clone_into(&mut self.zone.chosen);
        }
    }

    fn try_mars(&mut self) {
        if !self.engine.connected {
            self.why = Some(hello::WAITING.to_owned());
            return;
        }
        self.send(Request::TryMars, Pending::TryMars);
    }

    pub(in crate::app) fn hello_proceed(&mut self) {
        if !self.engine.connected {
            self.why = Some(hello::WAITING.to_owned());
            return;
        }
        let locale = self.language().locale.to_owned();
        self.send(
            Request::Answer {
                answer: Answer::Language { locale },
            },
            Pending::Language,
        );
    }

    #[must_use]
    pub(in crate::app) fn hello_page(&self) -> Page {
        let language = self.language();
        let choice = Para::of(vec![
            Piece::new(&format!("{}: ", hello::LANGUAGE), Tone::Strong),
            Piece::new(&format!("< {} >", language.name), Tone::Plain),
        ]);
        Page {
            title: language.hello.to_owned(),
            line: hello::LINE.to_owned(),
            rows: vec![Row::of(vec![choice]).focused_if(true)],
            hints: vec![
                Hint::new(keys::ARROWS, hello::LANGUAGE),
                Hint::new(keys::REPAIR, repair::LINK),
                Hint::new(keys::TRY, hello::TRY),
            ],
            next: Some(Hint::new(keys::ENTER, hello::INSTALL).on_if(self.engine.connected)),
            ..Page::default()
        }
    }
}
