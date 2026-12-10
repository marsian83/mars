use mars_install_proto::Answer;
use mars_install_proto::Request;

use crate::app::flow::Flow;
use crate::app::pending::Pending;
use crate::app::pick::PickWords;
use crate::app::pick::SHOWN;
use crate::app::pick::Shown;
use crate::catalog::Catalog;
use crate::catalog::Keyboard;
use crate::draw::Hint;
use crate::draw::Page;
use crate::draw::Row;
use crate::draw::Tone;
use crate::input::Key;
use crate::words::common;
use crate::words::keyboard;
use crate::words::keys;

const ALWAYS_SUGGESTED: [&str; 3] = ["us", "us+intl", "gb"];

fn matches(entry: &Keyboard, query: &str) -> bool {
    entry.name.to_lowercase().contains(query)
        || entry.id.contains(query)
        || entry.short.to_lowercase() == query
}

fn shown<'catalog>(
    catalog: &'catalog Catalog,
    suggested: &str,
    chosen: &str,
    query: &str,
) -> Vec<&'catalog Keyboard> {
    if !query.is_empty() {
        return catalog
            .keyboards
            .iter()
            .filter(|entry| matches(entry, query))
            .take(SHOWN)
            .collect();
    }
    let mut picks: Vec<&Keyboard> = Vec::new();
    for id in [suggested].into_iter().chain(ALWAYS_SUGGESTED) {
        if let Some(entry) = catalog.keyboard(id) {
            if !picks.contains(&entry) {
                picks.push(entry);
            }
        }
    }
    let family = catalog
        .keyboard(suggested)
        .map(|entry| entry.layout.as_str());
    for entry in &catalog.keyboards {
        if picks.len() >= SHOWN {
            break;
        }
        if Some(entry.layout.as_str()) == family && !picks.contains(&entry) {
            picks.push(entry);
        }
    }
    if let Some(entry) = catalog.keyboard(chosen) {
        if !picks.contains(&entry) {
            picks.truncate(SHOWN - 1);
            picks.push(entry);
        }
    }
    picks.truncate(SHOWN);
    picks
}

impl Flow {
    #[must_use]
    pub(in crate::app) fn chosen_keyboard(&self) -> Option<&Keyboard> {
        self.catalog.keyboard(&self.keyboard.chosen)
    }

    fn keyboards_shown(&self, query: &str) -> Vec<&Keyboard> {
        shown(
            &self.catalog,
            self.language().keyboard,
            &self.keyboard.chosen,
            query,
        )
    }

    pub(in crate::app) fn keyboard_key(&mut self, key: &Key) {
        let catalog = &self.catalog;
        let suggested = self.language().keyboard;
        let chosen = self.keyboard.chosen.clone();
        self.keyboard.press(key, |query| {
            shown(catalog, suggested, &chosen, query)
                .into_iter()
                .map(|entry| entry.id.clone())
                .collect()
        });
        self.problem = None;
    }

    pub(in crate::app) fn keyboard_proceed(&mut self) {
        let Some(chosen) = self.chosen_keyboard() else {
            return;
        };
        let answer = Answer::Keyboard {
            layout: chosen.layout.clone(),
            variant: chosen.variant.clone(),
            keymap: chosen.keymap.clone(),
        };
        self.send(Request::Answer { answer }, Pending::Keyboard);
    }

    #[must_use]
    pub(in crate::app) fn keyboard_page(&self) -> Page {
        let shown: Vec<Shown> = self
            .keyboards_shown(&self.keyboard.query())
            .into_iter()
            .map(|entry| Shown {
                id: entry.id.clone(),
                title: entry.name.clone(),
                caption: entry.short.clone(),
            })
            .collect();
        let words = PickWords {
            placeholder: keyboard::SEARCH,
            noun: keyboard::NOUN,
        };
        let mut rows = self
            .keyboard
            .rows(&shown, self.catalog.keyboards.len(), &words);
        if self
            .chosen_keyboard()
            .is_some_and(|entry| entry.starts_as_us)
        {
            rows.push(Row::blank());
            rows.push(Row::text(keyboard::STARTS_AS_US, Tone::Quiet));
        }
        Page {
            title: keyboard::TITLE.to_owned(),
            line: keyboard::LINE.to_owned(),
            rows,
            hints: vec![Hint::new(keys::ARROWS, keys::PICK)],
            next: Some(
                Hint::new(keys::ENTER, common::NEXT).on_if(self.chosen_keyboard().is_some()),
            ),
            ..Page::default()
        }
    }
}
