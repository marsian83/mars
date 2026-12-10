use crate::draw::Para;
use crate::draw::Piece;
use crate::draw::Row;
use crate::draw::Tone;
use crate::field::Edit;
use crate::field::TextField;
use crate::input::Key;
use crate::words::pick;

pub(super) const SHOWN: usize = 6;
const SEARCH_MARK: &str = "/ ";
const CHOSEN: &str = "(*) ";
const NOT_CHOSEN: &str = "( ) ";
const MARK_WIDTH: u16 = 4;

pub(crate) struct PickForm {
    pub(super) query: TextField,
    pub(super) chosen: String,
}

pub(super) struct Shown {
    pub(super) id: String,
    pub(super) title: String,
    pub(super) caption: String,
}

pub(super) struct PickWords {
    pub(super) placeholder: &'static str,
    pub(super) noun: &'static str,
}

impl PickForm {
    #[must_use]
    pub(super) fn chosen(id: &str) -> Self {
        Self {
            query: TextField::default(),
            chosen: id.to_owned(),
        }
    }

    #[must_use]
    pub(super) fn query(&self) -> String {
        self.query.text().trim().to_lowercase()
    }

    pub(super) fn press(&mut self, key: &Key, shown_for: impl Fn(&str) -> Vec<String>) {
        let by: isize = match key {
            Key::Up => -1,
            Key::Down | Key::Tab => 1,
            Key::BackTab => -1,
            _ => 0,
        };
        if by != 0 {
            let shown = shown_for(&self.query());
            self.step_choice(&shown, by);
            return;
        }
        if self.query.edit(key) != Edit::Changed {
            return;
        }
        let query = self.query();
        let shown = shown_for(&query);
        if query.is_empty() || shown.contains(&self.chosen) {
            return;
        }
        if let Some(first) = shown.first() {
            self.chosen.clone_from(first);
        }
    }

    fn step_choice(&mut self, shown: &[String], by: isize) {
        let Some(last) = shown.len().checked_sub(1) else {
            return;
        };
        let at = shown
            .iter()
            .position(|id| *id == self.chosen)
            .map_or(0, |at| at.saturating_add_signed(by).min(last));
        self.chosen.clone_from(&shown[at]);
    }

    #[must_use]
    pub(super) fn rows(&self, shown: &[Shown], total: usize, words: &PickWords) -> Vec<Row> {
        let query = self.query();
        let typed = self.query.text();
        let field = if typed.is_empty() {
            Para::of(vec![
                Piece::new(SEARCH_MARK, Tone::Strong),
                Piece::new(words.placeholder, Tone::Quiet),
            ])
            .field(Some(SEARCH_MARK.len()))
        } else {
            Para::of(vec![
                Piece::new(SEARCH_MARK, Tone::Strong),
                Piece::new(typed, Tone::Plain),
            ])
            .field(Some(SEARCH_MARK.len() + self.query.cursor_column(false)))
        };
        let mut rows = vec![Row::of(vec![field]).focused_if(true), Row::blank()];
        if shown.is_empty() {
            rows.push(Row::text(&pick::none(typed.trim()), Tone::Quiet));
            return rows;
        }
        let (count, of) = if query.is_empty() {
            (
                pick::SUGGESTED.to_owned(),
                pick::search_all(total, words.noun),
            )
        } else {
            (pick::matches(shown.len()), pick::of(total, words.noun))
        };
        rows.push(Row::of(vec![Para::of(vec![
            Piece::new(&count, Tone::Strong),
            Piece::new(&format!("  {of}"), Tone::Quiet),
        ])]));
        for entry in shown {
            let chosen = entry.id == self.chosen;
            let mark = if chosen { CHOSEN } else { NOT_CHOSEN };
            let title_tone = if chosen { Tone::Strong } else { Tone::Plain };
            rows.push(Row::of(vec![
                Para::of(vec![
                    Piece::new(mark, title_tone),
                    Piece::new(&entry.title, title_tone),
                    Piece::new(&format!("  {}", entry.caption), Tone::Quiet),
                ])
                .hanging(MARK_WIDTH),
            ]));
        }
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown_for(query: &str) -> Vec<String> {
        ["us", "us+intl", "gb", "de", "de+nodeadkeys", "fr"]
            .into_iter()
            .filter(|id| query.is_empty() || id.contains(query))
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn typing_picks_the_first_match_when_the_choice_falls_out() {
        let mut form = PickForm::chosen("us");
        form.press(&Key::Char('d'), shown_for);
        assert_eq!(form.chosen, "de");
        form.press(&Key::Char('e'), shown_for);
        assert_eq!(form.chosen, "de");
        form.press(&Key::Down, shown_for);
        assert_eq!(form.chosen, "de+nodeadkeys");
        form.press(&Key::Down, shown_for);
        assert_eq!(form.chosen, "de+nodeadkeys");
    }

    #[test]
    fn a_choice_still_shown_stays_while_typing() {
        let mut form = PickForm::chosen("us+intl");
        form.press(&Key::Char('u'), shown_for);
        assert_eq!(form.chosen, "us+intl");
        form.press(&Key::Up, shown_for);
        assert_eq!(form.chosen, "us");
        form.press(&Key::Backspace, shown_for);
        assert_eq!(form.query(), "");
    }
}
