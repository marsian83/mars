use ratatui::text::Span;
use zeroize::Zeroize;
use zeroize::Zeroizing;

use crate::input::Key;

const MASK: char = '•';
const CAPACITY_BYTES: usize = 1024;

pub(crate) struct TextField {
    text: Zeroizing<String>,
    cursor: usize,
}

impl Default for TextField {
    fn default() -> Self {
        Self {
            text: Zeroizing::new(String::with_capacity(CAPACITY_BYTES)),
            cursor: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Edit {
    Changed,
    Moved,
    Ignored,
}

impl TextField {
    #[must_use]
    pub(crate) fn text(&self) -> &str {
        &self.text
    }

    #[must_use]
    pub(crate) fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub(crate) fn set(&mut self, text: &str) {
        self.text.zeroize();
        for typed in text.chars() {
            if !self.fits(typed) {
                break;
            }
            self.text.push(typed);
        }
        self.cursor = self.text.chars().count();
    }

    pub(crate) fn clear(&mut self) {
        self.set("");
    }

    fn fits(&self, typed: char) -> bool {
        self.text.len() + typed.len_utf8() <= self.text.capacity()
    }

    pub(crate) fn edit(&mut self, key: &Key) -> Edit {
        match key {
            Key::Char(typed) if !typed.is_control() && self.fits(*typed) => {
                let at = self.byte_at(self.cursor);
                self.text.insert(at, *typed);
                self.cursor += 1;
                Edit::Changed
            }
            Key::Backspace if self.cursor > 0 => {
                self.cursor -= 1;
                let at = self.byte_at(self.cursor);
                self.text.remove(at);
                Edit::Changed
            }
            Key::Delete if self.cursor < self.text.chars().count() => {
                let at = self.byte_at(self.cursor);
                self.text.remove(at);
                Edit::Changed
            }
            Key::Left if self.cursor > 0 => {
                self.cursor -= 1;
                Edit::Moved
            }
            Key::Right if self.cursor < self.text.chars().count() => {
                self.cursor += 1;
                Edit::Moved
            }
            Key::Home => {
                self.cursor = 0;
                Edit::Moved
            }
            Key::End => {
                self.cursor = self.text.chars().count();
                Edit::Moved
            }
            _ => Edit::Ignored,
        }
    }

    fn byte_at(&self, chars: usize) -> usize {
        self.text
            .char_indices()
            .nth(chars)
            .map_or(self.text.len(), |(at, _)| at)
    }

    #[must_use]
    pub(crate) fn shown(&self, masked: bool) -> String {
        if masked {
            self.text.chars().map(|_| MASK).collect()
        } else {
            self.text.as_str().to_owned()
        }
    }

    #[must_use]
    pub(crate) fn cursor_column(&self, masked: bool) -> usize {
        let before: String = self.shown(masked).chars().take(self.cursor).collect();
        Span::raw(before).width()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(keys: &[Key]) -> TextField {
        let mut field = TextField::default();
        for key in keys {
            field.edit(key);
        }
        field
    }

    #[test]
    fn typing_inserts_at_the_cursor_and_backspace_removes_before_it() {
        let field = typed(&[
            Key::Char('E'),
            Key::Char('S'),
            Key::Left,
            Key::Char('R'),
            Key::Char('A'),
            Key::End,
            Key::Char('E'),
            Key::Backspace,
            Key::Char('E'),
        ]);
        assert_eq!(field.text(), "ERASE");
        assert_eq!(field.cursor_column(false), 5);
    }

    #[test]
    fn typing_never_moves_the_text_to_a_new_buffer() {
        let mut field = TextField::default();
        let buffer = field.text().as_ptr();
        for _ in 0..CAPACITY_BYTES * 2 {
            field.edit(&Key::Char('é'));
        }
        assert_eq!(field.text().as_ptr(), buffer);
        assert_eq!(field.text().len(), CAPACITY_BYTES);
        field.set("short");
        field.clear();
        assert_eq!(field.text().as_ptr(), buffer);
    }

    #[test]
    fn a_masked_field_shows_one_dot_per_character() {
        let field = typed(&[Key::Char('p'), Key::Char('ä'), Key::Char('ß')]);
        assert_eq!(field.shown(true), "•••");
        assert_eq!(field.cursor_column(true), 3);
    }
}
