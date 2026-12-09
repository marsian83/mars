use serde::{Deserialize, Serialize};

const FROZEN_AFTER_SECS: f64 = 1.5;
pub(super) const SAMPLE_EVERY_SECS: f64 = 2.0;
const RECHECK_LOST_SECS: f64 = 0.5;
const REPORT_MOVED_SECS: f64 = 0.05;
const REPLAY_NEAR_END_SECS: f64 = 2.0;
const DROPPED_TO_SECS: f64 = 0.5;
const DROPPED_FROM_SECS: f64 = 2.0;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Clock {
    pub(super) key: String,
    pub(super) pos: f64,
    pub(super) at: f64,
    playing: bool,
    rep: Option<f64>,
    rep_at: f64,
    lost: bool,
    pub(super) ask_at: f64,
}

impl Clock {
    pub(super) fn fresh(key: String, reported: Option<f64>, playing: bool, now: f64) -> Clock {
        Clock {
            key,
            pos: reported.unwrap_or(0.0),
            at: now,
            playing,
            rep: reported,
            rep_at: now,
            lost: false,
            ask_at: 0.0,
        }
    }

    pub(super) fn still_good(&self, key: &str, playing: bool, now: f64) -> bool {
        self.key == key && self.playing == playing && now < self.ask_at
    }

    pub(super) fn estimate(&self, playing: bool, length: f64, now: f64) -> Option<f64> {
        if self.rep.is_none() && length == 0.0 {
            return None;
        }
        let since = if playing { now - self.at } else { 0.0 };
        Some(within_track(self.pos + since, length))
    }

    fn heard(&mut self, reported: Option<f64>, now: f64) {
        self.rep = reported;
        self.rep_at = now;
        self.lost = false;
    }

    fn lost_track_at(&mut self, reported: f64, now: f64) {
        self.rep = Some(reported);
        self.rep_at = now;
        self.lost = true;
    }

    fn moved_to(&self, reported: f64) -> bool {
        self.rep
            .is_none_or(|old| (reported - old).abs() > REPORT_MOVED_SECS)
    }

    pub(super) fn take_reading(
        &mut self,
        reported: Option<f64>,
        playing: bool,
        length: f64,
        now: f64,
    ) -> Option<f64> {
        let since = if self.playing { now - self.at } else { 0.0 };
        let mut estimate = self.pos + since;
        let mut sample_again = SAMPLE_EVERY_SECS;
        let played_again_from_end =
            playing && !self.playing && length != 0.0 && self.pos >= length - REPLAY_NEAR_END_SECS;
        let position = if played_again_from_end {
            self.heard(reported, now);
            0.0
        } else {
            match reported {
                None if length == 0.0 => return None,
                None => estimate,
                Some(r)
                    if self.moved_to(r) && r < DROPPED_TO_SECS && estimate > DROPPED_FROM_SECS =>
                {
                    self.lost_track_at(r, now);
                    sample_again = RECHECK_LOST_SECS;
                    estimate
                }
                Some(r) if self.moved_to(r) => {
                    self.heard(Some(r), now);
                    r
                }
                Some(r) => {
                    let frozen = now - self.rep_at > FROZEN_AFTER_SECS;
                    if playing && self.playing && !self.lost && frozen {
                        self.lost = true;
                        estimate = self.rep.unwrap_or(0.0) + (now - self.rep_at);
                    }
                    if self.lost { estimate } else { r }
                }
            }
        };
        let position = within_track(position, length);
        self.pos = position;
        self.at = now;
        self.playing = playing;
        self.ask_at = now + sample_again;
        Some(position)
    }
}

fn within_track(position: f64, length: f64) -> f64 {
    if length == 0.0 {
        position
    } else {
        position.min(length)
    }
}
