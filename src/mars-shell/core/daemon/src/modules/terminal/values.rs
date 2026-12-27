use super::choices::Chosen;
use crate::modules::theme::settings_file::{
    Entry, TERMINAL_ASK_BEFORE_CLOSING, TERMINAL_COPY_ON_SELECT, TERMINAL_CURSOR,
    TERMINAL_CURSOR_BLINK, TERMINAL_NOTIFY, TERMINAL_NOTIFY_AFTER, TERMINAL_RIGHT_CLICK,
    TERMINAL_TEXT_SIZE,
};

const SIZE_TOLERANCE: f64 = 0.01;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TextSize {
    Small,
    Default,
    Large,
    Larger,
    Other,
}

impl TextSize {
    const STOPS: [(TextSize, &'static str, f64); 4] = [
        (TextSize::Small, "small", 9.0),
        (TextSize::Default, "default", 10.0),
        (TextSize::Large, "large", 11.5),
        (TextSize::Larger, "larger", 13.5),
    ];

    pub(super) fn named(name: &str) -> Option<TextSize> {
        Self::STOPS
            .iter()
            .find(|(_, stop, _)| *stop == name)
            .map(|(size, ..)| *size)
    }

    pub(super) fn of_points(points: f64) -> TextSize {
        Self::STOPS
            .iter()
            .find(|(.., stop)| (stop - points).abs() < SIZE_TOLERANCE)
            .map_or(TextSize::Other, |(size, ..)| *size)
    }

    pub(super) fn points(self) -> Option<f64> {
        Self::STOPS
            .iter()
            .find(|(size, ..)| *size == self)
            .map(|(.., points)| *points)
    }

    pub(super) fn name(self) -> &'static str {
        Self::STOPS
            .iter()
            .find(|(size, ..)| *size == self)
            .map_or("other", |(_, name, _)| *name)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Cursor {
    Block,
    Bar,
    Underline,
    Other,
}

impl Cursor {
    pub(super) fn named(name: &str) -> Option<Cursor> {
        match name {
            "block" => Some(Cursor::Block),
            "bar" => Some(Cursor::Bar),
            "underline" => Some(Cursor::Underline),
            _ => None,
        }
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Cursor::Block => "block",
            Cursor::Bar => "bar",
            Cursor::Underline => "underline",
            Cursor::Other => "other",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RightClick {
    Menu,
    Paste,
    Other,
}

impl RightClick {
    pub(super) fn named(name: &str) -> Option<RightClick> {
        match name {
            "menu" => Some(RightClick::Menu),
            "paste" => Some(RightClick::Paste),
            _ => None,
        }
    }

    pub(super) fn of_action(action: &str) -> RightClick {
        match action {
            "context-menu" => RightClick::Menu,
            "paste" => RightClick::Paste,
            _ => RightClick::Other,
        }
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            RightClick::Menu => "menu",
            RightClick::Paste => "paste",
            RightClick::Other => "other",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each switch of the Terminal page is on or off on its own"
)]
pub(super) struct Values {
    pub(super) text_size: TextSize,
    pub(super) cursor: Cursor,
    pub(super) cursor_blink: bool,
    pub(super) copy_on_select: bool,
    pub(super) right_click: RightClick,
    pub(super) notify: bool,
    pub(super) notify_after: u64,
    pub(super) ask_before_closing: bool,
}

impl Values {
    pub(super) const MARS: Values = Values {
        text_size: TextSize::Default,
        cursor: Cursor::Block,
        cursor_blink: false,
        copy_on_select: false,
        right_click: RightClick::Menu,
        notify: true,
        notify_after: 10,
        ask_before_closing: false,
    };

    pub(super) fn entry(&self, key: &str) -> Option<Entry> {
        match key {
            TERMINAL_TEXT_SIZE => Some(Entry::Text(self.text_size.name().into())),
            TERMINAL_CURSOR => Some(Entry::Text(self.cursor.name().into())),
            TERMINAL_CURSOR_BLINK => Some(Entry::Flag(self.cursor_blink)),
            TERMINAL_COPY_ON_SELECT => Some(Entry::Flag(self.copy_on_select)),
            TERMINAL_RIGHT_CLICK => Some(Entry::Text(self.right_click.name().into())),
            TERMINAL_NOTIFY => Some(Entry::Flag(self.notify)),
            TERMINAL_NOTIFY_AFTER => i64::try_from(self.notify_after).ok().map(Entry::Integer),
            TERMINAL_ASK_BEFORE_CLOSING => Some(Entry::Flag(self.ask_before_closing)),
            _ => None,
        }
    }

    pub(super) fn with(self, chosen: &Chosen) -> Values {
        Values {
            text_size: chosen.text_size.unwrap_or(self.text_size),
            cursor: chosen.cursor.unwrap_or(self.cursor),
            cursor_blink: chosen.cursor_blink.unwrap_or(self.cursor_blink),
            copy_on_select: chosen.copy_on_select.unwrap_or(self.copy_on_select),
            right_click: chosen.right_click.unwrap_or(self.right_click),
            notify: chosen.notify.unwrap_or(self.notify),
            notify_after: chosen.notify_after.unwrap_or(self.notify_after),
            ask_before_closing: chosen.ask_before_closing.unwrap_or(self.ask_before_closing),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_font_size_between_the_stops_is_other() {
        assert_eq!(TextSize::of_points(11.5), TextSize::Large);
        assert_eq!(TextSize::of_points(10.0), TextSize::Default);
        assert_eq!(TextSize::of_points(12.0).name(), "other");
    }

    #[test]
    fn a_choice_wins_and_the_rest_stays_as_it_was() {
        let chosen = Chosen {
            cursor: Some(Cursor::Bar),
            ..Chosen::default()
        };
        let values = Values::MARS.with(&chosen);
        assert_eq!(values.cursor, Cursor::Bar);
        assert_eq!(values.notify_after, 10);
    }
}
