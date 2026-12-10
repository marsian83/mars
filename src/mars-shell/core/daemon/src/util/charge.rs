use std::path::Path;

use serde_json::{Value, json};

use super::battery;

pub const CRITICAL_AT: i64 = 10;
pub const WARN_AT_CHOICES: [i64; 4] = [15, 20, 25, 30];
pub const SAVER_BELOW_CHOICES: [i64; 3] = [0, 20, 30];
pub const HOT_AT_CELSIUS: f64 = 40.0;
const REARM_MARGIN: i64 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Levels {
    pub warn_at: i64,
    pub saver_below: i64,
}

impl Default for Levels {
    fn default() -> Levels {
        Levels {
            warn_at: 20,
            saver_below: 20,
        }
    }
}

impl Levels {
    #[must_use]
    pub fn chosen(warn_at: Option<i64>, saver_below: Option<i64>) -> Levels {
        let defaults = Levels::default();
        Levels {
            warn_at: warn_at
                .filter(|level| WARN_AT_CHOICES.contains(level))
                .unwrap_or(defaults.warn_at),
            saver_below: saver_below
                .filter(|level| SAVER_BELOW_CHOICES.contains(level))
                .unwrap_or(defaults.saver_below),
        }
    }

    #[must_use]
    pub fn is_low(self, level: i64) -> bool {
        level <= self.warn_at
    }

    #[must_use]
    pub fn saves_power(self, level: i64) -> bool {
        self.saver_below > 0 && level <= self.saver_below
    }

    #[must_use]
    pub fn rearm_above(self) -> i64 {
        self.warn_at.max(self.saver_below) + REARM_MARGIN
    }
}

#[must_use]
pub fn is_critical(level: i64) -> bool {
    level <= CRITICAL_AT
}

#[must_use]
pub fn has_battery() -> bool {
    !battery::system_battery_folders(Path::new(battery::POWER_SUPPLIES)).is_empty()
}

#[must_use]
pub fn is_hot(celsius: f64) -> bool {
    celsius >= HOT_AT_CELSIUS
}

#[must_use]
pub fn shown(level: Option<i64>, charging: bool, seconds: Option<i64>, low_at: i64) -> Value {
    let discharging_at = level.filter(|_| !charging);
    json!({
        "battery": level,
        "charging": charging,
        "low": discharging_at.is_some_and(|level| level <= low_at),
        "critical": discharging_at.is_some_and(is_critical),
        "seconds": seconds,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thresholds_are_inclusive_and_charging_clears_them() {
        let levels = Levels::default();
        assert!(levels.is_low(20) && !levels.is_low(21));
        assert!(is_critical(10) && !is_critical(11));
        let warn_at = levels.warn_at;
        let v = shown(Some(15), false, Some(3600), warn_at);
        assert_eq!(
            (v["low"].clone(), v["critical"].clone()),
            (true.into(), false.into())
        );
        assert_eq!(shown(Some(5), true, None, warn_at)["low"], false);
        assert_eq!(shown(None, false, None, warn_at)["low"], false);
        assert_eq!(shown(Some(25), false, None, 30)["low"], true);
    }

    #[test]
    fn levels_off_the_list_fall_back_and_zero_turns_the_saver_off() {
        assert_eq!(Levels::chosen(Some(10), Some(15)), Levels::default());
        assert_eq!(Levels::chosen(None, Some(10)), Levels::default());
        let chosen = Levels::chosen(Some(30), Some(0));
        assert_eq!((chosen.warn_at, chosen.saver_below), (30, 0));
        assert!(!chosen.saves_power(0) && chosen.is_low(30));
        assert_eq!(chosen.rearm_above(), 35);
        assert_eq!(Levels::default().rearm_above(), 25);
    }

    #[test]
    fn a_battery_is_hot_from_forty_degrees() {
        assert!(is_hot(40.0) && is_hot(43.1));
        assert!(!is_hot(39.9));
    }
}
