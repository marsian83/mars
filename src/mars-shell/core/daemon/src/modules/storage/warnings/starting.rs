use std::env;
use std::time::{Duration, SystemTime};

use serde_json::Value;

use super::memory::{Memory, Moment};
use crate::util::charge::Levels;

pub(super) const SETTLED_AFTER: Duration = Duration::from_mins(5);
const A_DAY: Duration = Duration::from_hours(24);
const SETTLED_AT_ONCE_VAR: &str = "MARS_STORAGE_SETTLED";

#[must_use]
pub(super) fn may_start_udisks(
    memory: &Memory,
    up_for: Duration,
    saves_power: bool,
    now: SystemTime,
) -> bool {
    let now = Moment::of(now);
    let is_settled = up_for >= SETTLED_AFTER || env::var_os(SETTLED_AT_ONCE_VAR).is_some();
    is_settled
        && !saves_power
        && memory.health_read_at.is_away_from(now, A_DAY)
        && memory.udisks_started_at.is_away_from(now, A_DAY)
}

#[must_use]
pub(super) fn saves_power(battery: &Value, levels: Levels) -> bool {
    let discharging = battery["charging"] != true;
    let level = battery["battery"].as_i64();
    discharging && level.is_some_and(|level| levels.is_low(level) || levels.saves_power(level))
}

#[cfg(test)]
mod tests {
    use std::time::UNIX_EPOCH;

    use serde_json::json;

    use super::*;

    #[test]
    fn it_is_started_once_a_day_when_nobody_read_the_drives() {
        let now = UNIX_EPOCH + A_DAY * 1000;
        let hours_ago = |hours| Moment::of(now - Duration::from_hours(hours));
        let memory = |read, started| Memory {
            health_read_at: hours_ago(read),
            udisks_started_at: hours_ago(started),
            ..Memory::default()
        };
        let may = |memory: &Memory| may_start_udisks(memory, SETTLED_AFTER, false, now);
        assert!(may(&Memory::default()));
        assert!(may(&memory(24, 24)));
        assert!(!may(&memory(6, 48)), "the drives were read today");
        assert!(!may(&memory(48, 6)), "it was tried today");
    }

    #[test]
    fn it_waits_for_a_login_to_settle_and_for_a_battery_with_room() {
        let now = UNIX_EPOCH + A_DAY * 1000;
        let may =
            |up_for, saves_power| may_start_udisks(&Memory::default(), up_for, saves_power, now);
        assert!(may(SETTLED_AFTER, false));
        assert!(!may(Duration::from_secs(299), false));
        assert!(!may(SETTLED_AFTER, true));
    }

    #[test]
    fn power_is_saved_below_either_chosen_level_and_never_while_charging() {
        let saves = |level: Value, charging: bool, levels| {
            saves_power(&json!({"battery": level, "charging": charging}), levels)
        };
        let saver_later = Levels::chosen(Some(15), Some(30));
        let saver_off = Levels::chosen(Some(15), Some(0));
        assert!(saves(json!(25), false, saver_later));
        assert!(!saves(json!(25), true, saver_later));
        assert!(!saves(json!(31), false, saver_later));
        assert!(!saves(json!(25), false, saver_off));
        assert!(saves(json!(15), false, saver_off));
        assert!(!saves(Value::Null, false, saver_later), "no battery");
    }
}
