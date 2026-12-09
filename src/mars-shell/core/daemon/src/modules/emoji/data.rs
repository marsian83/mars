use std::collections::HashMap;

use crate::util::py;

mod browse;
mod groups;
mod kitchen;
mod loading;
mod scoring;
mod section;
mod state;

pub(super) use kitchen::{Kitchen, kitchen_bases, mixable, sticker_file_name};
pub(super) use loading::{load_emoji, load_kaomoji};
#[cfg(test)]
pub(super) use scoring::{frecency, score};
pub(super) use section::{Asked, Item};
pub(super) use state::{SKIN_TONES, State, int_toward_zero, load_state};

const VARIATION_SELECTOR: char = '\u{FE0F}';

#[derive(Clone, Debug)]
pub(super) struct Emoji {
    pub base: String,
    pub group: String,
    pub name: String,
    pub name_words: Vec<String>,
    pub tag_words: Vec<String>,
    pub hay: String,
    pub tones: Vec<String>,
    pub order: usize,
}

impl Emoji {
    #[must_use]
    pub(super) fn glyph(&self, tone: i64) -> &str {
        let toned = usize::try_from(tone - 1)
            .ok()
            .and_then(|index| self.tones.get(index));
        toned.unwrap_or(&self.base)
    }
}

#[derive(Clone, Debug)]
pub(super) struct Kao {
    pub text: String,
    pub section: String,
    pub name: String,
    pub hay: String,
}

#[must_use]
pub(super) fn words(text: &str) -> Vec<String> {
    let spaced = text.to_lowercase().replace([':', ',', '-'], " ");
    py::split(&spaced).into_iter().map(String::from).collect()
}

#[must_use]
pub(super) fn without_variation_selectors(glyph: &str) -> String {
    glyph.replace(VARIATION_SELECTOR, "")
}

pub(super) struct Data {
    pub emoji: Vec<Emoji>,
    pub kaomoji: Vec<Kao>,
    pub by_base: HashMap<String, usize>,
    pub by_bare_base: HashMap<String, usize>,
}

impl Data {
    #[must_use]
    pub(super) fn new(emoji: Vec<Emoji>, kaomoji: Vec<Kao>) -> Data {
        let by_base = emoji
            .iter()
            .enumerate()
            .map(|(index, emoji)| (emoji.base.clone(), index))
            .collect();
        let by_bare_base = emoji
            .iter()
            .enumerate()
            .map(|(index, emoji)| (without_variation_selectors(&emoji.base), index))
            .collect();
        Data {
            emoji,
            kaomoji,
            by_base,
            by_bare_base,
        }
    }
}
