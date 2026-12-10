use std::sync::Condvar;
use std::sync::Mutex;
use std::sync::PoisonError;
use std::sync::mpsc::Sender;
use std::time::Duration;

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

const LOOK_FOR_PAUSE_EVERY: Duration = Duration::from_millis(50);

#[derive(Default)]
struct Gate {
    paused: bool,
    parked: bool,
}

#[derive(Default)]
pub(crate) struct KeyGate {
    gate: Mutex<Gate>,
    changed: Condvar,
}

impl KeyGate {
    pub(crate) fn pause(&self) {
        let mut gate = self.gate.lock().unwrap_or_else(PoisonError::into_inner);
        gate.paused = true;
        while !gate.parked {
            gate = self
                .changed
                .wait(gate)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    pub(crate) fn resume(&self) {
        let mut gate = self.gate.lock().unwrap_or_else(PoisonError::into_inner);
        gate.paused = false;
        self.changed.notify_all();
    }

    fn park_while_paused(&self) {
        let mut gate = self.gate.lock().unwrap_or_else(PoisonError::into_inner);
        if !gate.paused {
            return;
        }
        gate.parked = true;
        self.changed.notify_all();
        while gate.paused {
            gate = self
                .changed
                .wait(gate)
                .unwrap_or_else(PoisonError::into_inner);
        }
        gate.parked = false;
    }

    fn park_for_good(&self) {
        let mut gate = self.gate.lock().unwrap_or_else(PoisonError::into_inner);
        gate.parked = true;
        self.changed.notify_all();
    }
}

pub(crate) fn read_terminal(events: &Sender<Event>, gate: &KeyGate) {
    read_until_gone(events, gate);
    gate.park_for_good();
}

fn read_until_gone(events: &Sender<Event>, gate: &KeyGate) {
    loop {
        gate.park_while_paused();
        match event::poll(LOOK_FOR_PAUSE_EVERY) {
            Ok(true) => {}
            Ok(false) => continue,
            Err(_) => return,
        }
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
