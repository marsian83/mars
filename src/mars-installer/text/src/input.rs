use std::sync::mpsc::Sender;

use ratatui::crossterm::event;
use ratatui::crossterm::event::Event as TerminalEvent;
use ratatui::crossterm::event::KeyCode;
use ratatui::crossterm::event::KeyEvent;
use ratatui::crossterm::event::KeyEventKind;
use ratatui::crossterm::event::KeyModifiers;

use crate::event::Event;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Key {
    Char(char),
    Backspace,
    Delete,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    Tab,
    BackTab,
    Enter,
    Escape,
    Paste(String),
    CancelInstall,
    Quit,
}

impl Key {
    #[must_use]
    fn from_terminal(pressed: KeyEvent) -> Option<Self> {
        if pressed.kind == KeyEventKind::Release {
            return None;
        }
        let control = pressed.modifiers.contains(KeyModifiers::CONTROL);
        let key = match pressed.code {
            KeyCode::Char('c' | 'd') if control => Self::Quit,
            KeyCode::Char('x') if control => Self::CancelInstall,
            KeyCode::Char(_) if control => return None,
            KeyCode::Char(typed) => Self::Char(typed),
            KeyCode::Backspace => Self::Backspace,
            KeyCode::Delete => Self::Delete,
            KeyCode::Left => Self::Left,
            KeyCode::Right => Self::Right,
            KeyCode::Up => Self::Up,
            KeyCode::Down => Self::Down,
            KeyCode::Home => Self::Home,
            KeyCode::End => Self::End,
            KeyCode::PageUp => Self::PageUp,
            KeyCode::PageDown => Self::PageDown,
            KeyCode::Tab => Self::Tab,
            KeyCode::BackTab => Self::BackTab,
            KeyCode::Enter => Self::Enter,
            KeyCode::Esc => Self::Escape,
            _ => return None,
        };
        Some(key)
    }
}

pub(crate) fn read_terminal(events: &Sender<Event>) {
    loop {
        let Ok(heard) = event::read() else {
            return;
        };
        let news = match heard {
            TerminalEvent::Key(pressed) => Key::from_terminal(pressed).map(Event::Key),
            TerminalEvent::Paste(text) => Some(Event::Key(Key::Paste(text))),
            TerminalEvent::Resize(..) => Some(Event::Resized),
            _ => None,
        };
        let Some(news) = news else {
            continue;
        };
        if events.send(news).is_err() {
            return;
        }
    }
}
