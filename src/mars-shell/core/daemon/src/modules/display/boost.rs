use std::time::Duration;

use tokio::time::Instant;

use super::backlight::Backlight;
use crate::util::py;

const RAMP_STEPS: u32 = 8;
const RAMP_STEP_EVERY: Duration = Duration::from_millis(25);
const STILL_OURS_WITHIN: i64 = 1;

struct Ramp {
    from: i64,
    to: i64,
    steps_done: u32,
    next_at: Instant,
}

impl Ramp {
    fn new(from: i64, to: i64) -> Ramp {
        Ramp {
            from,
            to,
            steps_done: 0,
            next_at: Instant::now() + RAMP_STEP_EVERY,
        }
    }

    fn value_at(&self, step: u32) -> i64 {
        let left = 1.0 - f64::from(step) / f64::from(RAMP_STEPS);
        let eased = 1.0 - left * left;
        py::round(self.from as f64 + (self.to - self.from) as f64 * eased)
    }
}

#[derive(Default)]
pub(super) struct Boost {
    before: Option<i64>,
    last_set: Option<i64>,
    ramp: Option<Ramp>,
}

impl Boost {
    pub(super) fn up(&mut self, backlight: &Backlight) {
        let going_back_to = self
            .ramp
            .as_ref()
            .filter(|_| self.is_ours(backlight.brightness))
            .map(|ramp| ramp.to);
        let before = *self
            .before
            .get_or_insert(going_back_to.unwrap_or(backlight.brightness));
        if before < backlight.max_brightness {
            self.ramp = Some(Ramp::new(backlight.brightness, backlight.max_brightness));
        }
    }

    pub(super) fn down(&mut self, backlight: Option<&Backlight>) {
        let (Some(before), Some(now)) = (self.before.take(), backlight.map(|b| b.brightness))
        else {
            return;
        };
        self.ramp = self.is_ours(now).then(|| Ramp::new(now, before));
    }

    fn is_ours(&self, brightness: i64) -> bool {
        self.last_set
            .is_none_or(|last| (brightness - last).abs() <= STILL_OURS_WITHIN)
    }

    #[must_use]
    pub(super) fn is_up(&self) -> bool {
        self.before.is_some()
    }

    #[must_use]
    pub(super) fn next_step_at(&self) -> Option<Instant> {
        self.ramp.as_ref().map(|ramp| ramp.next_at)
    }

    pub(super) fn take_step(&mut self) -> Option<i64> {
        let ramp = self.ramp.as_mut()?;
        ramp.steps_done += 1;
        ramp.next_at += RAMP_STEP_EVERY;
        let value = ramp.value_at(ramp.steps_done);
        if ramp.steps_done >= RAMP_STEPS {
            self.ramp = None;
        }
        self.last_set = Some(value);
        Some(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(brightness: i64) -> Backlight {
        Backlight {
            name: "intel_backlight".to_string(),
            brightness,
            max_brightness: 400,
        }
    }

    fn steps(boost: &mut Boost, count: usize) -> i64 {
        (0..count).map_while(|_| boost.take_step()).last().unwrap()
    }

    #[test]
    fn a_lightbox_reopened_on_the_way_back_still_goes_back_to_the_brightness_before_the_first() {
        let mut boost = Boost::default();
        boost.up(&at(100));
        assert_eq!(steps(&mut boost, 8), 400);
        boost.down(Some(&at(400)));
        let half_way = steps(&mut boost, 3);
        assert!((101..400).contains(&half_way));
        boost.up(&at(half_way));
        assert_eq!(steps(&mut boost, 8), 400);
        boost.down(Some(&at(400)));
        assert_eq!(steps(&mut boost, 8), 100);
    }

    #[test]
    fn a_brightness_set_on_the_way_back_is_the_one_a_reopened_lightbox_goes_back_to() {
        let mut boost = Boost::default();
        boost.up(&at(100));
        steps(&mut boost, 8);
        boost.down(Some(&at(400)));
        steps(&mut boost, 1);
        boost.up(&at(50));
        assert_eq!(steps(&mut boost, 8), 400);
        boost.down(Some(&at(400)));
        assert_eq!(steps(&mut boost, 8), 50);
    }

    #[test]
    fn a_brightness_set_on_the_way_up_ends_the_ramp_when_the_lightbox_closes() {
        let mut boost = Boost::default();
        boost.up(&at(100));
        steps(&mut boost, 2);
        boost.down(Some(&at(50)));
        assert_eq!(boost.take_step(), None);
    }
}
