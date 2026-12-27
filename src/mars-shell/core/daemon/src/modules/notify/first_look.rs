use std::mem;
use std::time::{Duration, Instant};

use super::note::Note;

const HOLDS_POP_UPS_AT_MOST: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Look {
    #[default]
    Done,
    Until(Instant),
    GivenUp,
}

#[derive(Default)]
pub(super) struct FirstLook {
    look: Look,
    waiting: Vec<Note>,
}

impl FirstLook {
    pub(super) fn saw(&mut self, known: bool, now: Instant) {
        self.look = match self.look {
            _ if known => Look::Done,
            Look::Done => Look::Until(now + HOLDS_POP_UPS_AT_MOST),
            Look::Until(at) if at <= now => {
                log::info!(
                    "notify: nobody said who sees the screen; showing notes without knowing"
                );
                Look::GivenUp
            }
            as_it_was => as_it_was,
        };
    }

    #[must_use]
    pub(super) fn is_over(&self) -> bool {
        !matches!(self.look, Look::Until(_))
    }

    #[must_use]
    pub(super) fn ends_at(&self) -> Option<Instant> {
        match self.look {
            Look::Until(at) => Some(at),
            Look::Done | Look::GivenUp => None,
        }
    }

    pub(super) fn wait(&mut self, note: Note) {
        self.waiting.push(note);
    }

    pub(super) fn waiting(&self) -> impl Iterator<Item = &Note> {
        self.waiting.iter()
    }

    #[must_use]
    pub(super) fn waited(&mut self) -> Vec<Note> {
        mem::take(&mut self.waiting)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_screen_nobody_tells_about_holds_notes_for_three_seconds_and_not_again() {
        let t0 = Instant::now();
        let mut look = FirstLook::default();
        look.saw(false, t0);
        assert!(!look.is_over());
        assert_eq!(look.ends_at(), Some(t0 + HOLDS_POP_UPS_AT_MOST));
        look.saw(false, t0 + HOLDS_POP_UPS_AT_MOST);
        assert!(look.is_over());
        look.saw(false, t0 + 2 * HOLDS_POP_UPS_AT_MOST);
        assert!(look.is_over(), "a missing plugin can't silence Mars");
    }

    #[test]
    fn one_that_is_known_and_lost_again_is_waited_for_again() {
        let t0 = Instant::now();
        let mut look = FirstLook::default();
        look.saw(true, t0);
        assert!(look.is_over());
        look.saw(false, t0);
        assert!(!look.is_over());
        look.saw(true, t0);
        assert!(look.is_over());
    }
}
