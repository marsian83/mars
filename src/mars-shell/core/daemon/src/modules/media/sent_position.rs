use super::players::Status;

const POSITION_DRIFT_SECS: f64 = 0.3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Rate {
    Paused,
    Playing,
}

impl Rate {
    pub(super) fn of(status: Status) -> Rate {
        if status == Status::Playing {
            Rate::Playing
        } else {
            Rate::Paused
        }
    }
    fn per_second(self) -> f64 {
        match self {
            Rate::Paused => 0.0,
            Rate::Playing => 1.0,
        }
    }
}

pub(super) struct SentPosition {
    pub(super) player: String,
    pub(super) track: String,
    pub(super) position: Option<f64>,
    pub(super) at: f64,
    pub(super) rate: Rate,
}

impl SentPosition {
    pub(super) fn still_holds_for(&self, fresh: &SentPosition) -> bool {
        if self.player != fresh.player || self.track != fresh.track || self.rate != fresh.rate {
            return false;
        }
        match (self.position, fresh.position) {
            (Some(sent), Some(position)) => {
                let expected = sent + (fresh.at - self.at) * self.rate.per_second();
                (position - expected).abs() <= POSITION_DRIFT_SECS
            }
            (None, None) => true,
            _ => false,
        }
    }
}
