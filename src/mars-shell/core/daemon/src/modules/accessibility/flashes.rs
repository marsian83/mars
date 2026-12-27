use std::collections::HashMap;
use std::time::Duration;

use tokio::time::Instant;

use crate::modules::theme::settings_file::{AccessibilitySetting, FlashColour};

const APART: Duration = Duration::from_millis(1100);
const RINGS_APART: Duration = Duration::from_secs(3);
const RING_ENDS_AFTER: Duration = Duration::from_mins(2);

#[derive(Default)]
pub(super) struct Flashes {
    on: bool,
    colour: FlashColour,
    last: Option<Instant>,
    rings_end: HashMap<String, Instant>,
    start_missed: bool,
}

impl Flashes {
    pub(super) fn follow(&mut self, chosen: AccessibilitySetting) {
        self.on = chosen.flash;
        self.colour = chosen.flash_colour;
    }

    pub(super) fn arrived(&mut self, now: Instant) -> Option<FlashColour> {
        if self.on { self.shown(now) } else { None }
    }

    pub(super) fn shown(&mut self, now: Instant) -> Option<FlashColour> {
        if self.last.is_some_and(|last| now < last + APART) {
            return None;
        }
        self.last = Some(now);
        self.start_missed = false;
        Some(self.colour)
    }

    pub(super) fn ring(&mut self, event: &str, now: Instant) -> Option<FlashColour> {
        self.rings_end.retain(|_, end| *end > now);
        let rang_already = self
            .rings_end
            .insert(event.into(), now + RING_ENDS_AFTER)
            .is_some();
        if rang_already {
            return None;
        }
        let shown = self.arrived(now);
        self.start_missed = shown.is_none();
        shown
    }

    pub(super) fn ring_stopped(&mut self, event: &str) {
        self.rings_end.remove(event);
    }

    pub(super) fn next_ring(&self, now: Instant) -> Option<Instant> {
        let apart = if self.start_missed {
            APART
        } else {
            RINGS_APART
        };
        let due = self.last.map_or(now, |last| now.max(last + apart));
        let still_rings = self.rings_end.values().any(|end| *end >= due);
        (self.on && still_rings).then_some(due)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CALL: &str = "phone-incoming-call";
    const TIMER: &str = "alarm-clock-elapsed";

    fn flashes(flash: bool) -> Flashes {
        let mut flashes = Flashes::default();
        flashes.follow(AccessibilitySetting {
            flash,
            ..AccessibilitySetting::default()
        });
        flashes
    }

    fn seconds_that_flash(flashes: &mut Flashes, start: Instant, until: Duration) -> Vec<u64> {
        let mut seconds = Vec::new();
        let mut now = start;
        while let Some(next) = flashes.next_ring(now) {
            now = next;
            if now > start + until {
                break;
            }
            if flashes.arrived(now).is_some() {
                seconds.push((now - start).as_secs());
            }
        }
        seconds
    }

    #[test]
    fn off_flashes_for_nothing_and_wakes_for_no_ring() {
        let now = Instant::now();
        let mut flashes = flashes(false);
        assert_eq!(flashes.arrived(now), None);
        assert_eq!(flashes.ring(CALL, now), None);
        assert_eq!(flashes.next_ring(now), None);
    }

    #[test]
    fn however_much_arrives_there_is_less_than_one_flash_a_second() {
        let start = Instant::now();
        let mut flashes = flashes(true);
        let flashed = (0..100)
            .filter(|tenth| {
                flashes
                    .arrived(start + Duration::from_millis(100 * tenth))
                    .is_some()
            })
            .count();
        assert_eq!(flashed, 10);
    }

    #[test]
    fn a_ring_flashes_every_three_seconds_and_ends_by_itself() {
        let start = Instant::now();
        let mut flashes = flashes(true);
        assert!(flashes.ring(CALL, start).is_some());
        let seconds = seconds_that_flash(&mut flashes, start, Duration::from_mins(5));
        assert_eq!(seconds[..3], [3, 6, 9]);
        assert_eq!(seconds.last(), Some(&120));
    }

    #[test]
    fn a_second_ring_starts_no_second_row_of_flashes() {
        let start = Instant::now();
        let mut flashes = flashes(true);
        flashes.ring(CALL, start);
        assert_eq!(flashes.ring(CALL, start + Duration::from_secs(2)), None);
        assert!(
            flashes
                .ring(TIMER, start + Duration::from_secs(2))
                .is_some()
        );
        let next = flashes.next_ring(start + Duration::from_secs(2));
        assert_eq!(next, Some(start + Duration::from_secs(5)));
        flashes.ring_stopped(CALL);
        assert!(flashes.next_ring(start + Duration::from_secs(2)).is_some());
        flashes.ring_stopped(TIMER);
        assert_eq!(flashes.next_ring(start + Duration::from_secs(2)), None);
    }

    #[test]
    fn a_ring_right_after_a_flash_flashes_as_soon_as_it_may() {
        let start = Instant::now();
        let mut flashes = flashes(true);
        flashes.arrived(start);
        let rings_at = start + Duration::from_millis(200);
        assert_eq!(flashes.ring(CALL, rings_at), None);
        let next = flashes.next_ring(rings_at);
        assert_eq!(next, Some(start + APART));
        assert!(flashes.arrived(start + APART).is_some());
        let next = flashes.next_ring(start + APART);
        assert_eq!(next, Some(start + APART + RINGS_APART));
    }

    #[test]
    fn a_second_alarm_gets_its_own_two_minutes() {
        let start = Instant::now();
        let mut flashes = flashes(true);
        flashes.ring(TIMER, start);
        let second = start + Duration::from_secs(115);
        flashes.arrived(second);
        flashes.ring(TIMER, second);
        let seconds = seconds_that_flash(&mut flashes, second, Duration::from_mins(5));
        assert_eq!(seconds.last(), Some(&120));
    }

    #[test]
    fn no_flash_comes_after_the_ring_has_ended() {
        let start = Instant::now();
        let mut flashes = flashes(true);
        flashes.ring(CALL, start);
        let late = start + Duration::from_millis(118_500);
        flashes.arrived(late);
        assert_eq!(flashes.next_ring(late), None);
    }

    #[test]
    fn a_colour_just_picked_shows_also_while_it_is_off() {
        let now = Instant::now();
        let mut flashes = flashes(false);
        assert!(flashes.shown(now).is_some());
        assert_eq!(flashes.shown(now + Duration::from_secs(1)), None);
        assert!(flashes.shown(now + APART).is_some());
    }

    #[test]
    fn turned_on_while_it_rings_it_flashes_from_then_on() {
        let start = Instant::now();
        let mut flashes = flashes(false);
        flashes.ring(CALL, start);
        flashes.follow(AccessibilitySetting {
            flash: true,
            ..AccessibilitySetting::default()
        });
        assert_eq!(flashes.next_ring(start), Some(start));
    }
}
