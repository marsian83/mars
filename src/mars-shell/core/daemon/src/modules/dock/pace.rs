use std::time::{Duration, Instant};

pub(super) const READS_APART: Duration = Duration::from_millis(20);

#[derive(Debug, Default)]
pub(super) struct Pace {
    last_read: Option<Instant>,
}

impl Pace {
    #[must_use]
    pub(super) fn next_read(&self, now: Instant) -> Instant {
        self.last_read
            .map_or(now, |last| (last + READS_APART).max(now))
    }

    pub(super) fn read_at(&mut self, at: Instant) {
        self.last_read = Some(at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_after_a_quiet_spell_is_read_at_once() {
        let start = Instant::now();
        assert_eq!(Pace::default().next_read(start), start);
        let mut pace = Pace::default();
        pace.read_at(start);
        let later = start + READS_APART * 3;
        assert_eq!(pace.next_read(later), later);
    }

    #[test]
    fn changes_in_a_burst_wait_for_the_next_read_after_the_last_one() {
        let start = Instant::now();
        let mut pace = Pace::default();
        pace.read_at(start);
        let soon = start + READS_APART / 4;
        assert_eq!(pace.next_read(soon), start + READS_APART);
        assert_eq!(pace.next_read(start), start + READS_APART);
    }
}
