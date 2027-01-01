use std::fs;
use std::io;
use std::path::Path;

use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

use super::night_setting::Schedule;

use crate::util::date_words;

pub(super) const STATE_FILE: &str = "mars-nightlight.state";
const BARE_TIME_WITHIN_SECONDS: i64 = 24 * 60 * 60;
const WEEKDAY_WITHIN_DAYS: i32 = 7;
const WEEKDAY: &str = "%a";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Until {
    #[default]
    Never,
    Sunset,
    Sunrise,
    Time,
}

impl Until {
    fn named(name: &str) -> Until {
        match name {
            "sunset" => Until::Sunset,
            "sunrise" => Until::Sunrise,
            "time" => Until::Time,
            _ => Until::Never,
        }
    }

    fn name(self) -> Option<&'static str> {
        match self {
            Until::Never => None,
            Until::Sunset => Some("sunset"),
            Until::Sunrise => Some("sunrise"),
            Until::Time => Some("time"),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct NightState {
    pub on: bool,
    until: Option<Timestamp>,
    until_is: Until,
    until_sun: Option<Timestamp>,
    held: bool,
    sunset: Option<Timestamp>,
    sunrise: Option<Timestamp>,
    pub place_known: bool,
}

fn instant(seconds: &str) -> Option<Timestamp> {
    seconds
        .parse::<i64>()
        .ok()
        .filter(|seconds| *seconds > 0)
        .and_then(|seconds| Timestamp::from_second(seconds).ok())
}

fn seconds(at: Option<Timestamp>) -> Option<i64> {
    at.map(Timestamp::as_second)
}

impl NightState {
    #[must_use]
    pub(super) fn parse(line: &str) -> NightState {
        let mut state = NightState::default();
        for (key, value) in line
            .split_whitespace()
            .filter_map(|word| word.split_once('='))
        {
            match key {
                "on" => state.on = value == "1",
                "until" => state.until = instant(value),
                "until_is" => state.until_is = Until::named(value),
                "until_sun" => state.until_sun = instant(value),
                "held" => state.held = value == "1",
                "sunset" => state.sunset = instant(value),
                "sunrise" => state.sunrise = instant(value),
                "place" => state.place_known = value == "1",
                _ => {}
            }
        }
        if state.until.is_none() {
            state.until_is = Until::Never;
        }
        state
    }

    pub(super) fn read(runtime: &Path) -> Option<NightState> {
        match fs::read_to_string(runtime.join(STATE_FILE)) {
            Ok(text) => Some(NightState::parse(&text)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => {
                log::warn!("display: the night light's state: {error}");
                None
            }
        }
    }

    #[must_use]
    fn until_words(&self, clock: &Clock, schedule: Schedule, now: Timestamp) -> String {
        let Some(until) = self.until else {
            return String::new();
        };
        let sun = |event: &str| match self.until_sun {
            Some(at) => format!("until {event} ({})", clock.moment_of(at, now)),
            None => format!("until {event}"),
        };
        match self.until_is {
            Until::Never => String::new(),
            Until::Sunset => sun("sunset"),
            Until::Sunrise => sun("sunrise"),
            Until::Time if schedule == Schedule::Sunset && self.place_known => {
                let event = if self.on { "sunrise" } else { "sunset" };
                match clock.day_of(until, now) {
                    Some(day) => format!("until {event} ({day})"),
                    None => format!("until {event}"),
                }
            }
            Until::Time => format!("until {}", clock.moment_of(until, now)),
        }
    }

    #[must_use]
    pub(super) fn words(&self, clock: &Clock, schedule: Schedule, now: Timestamp) -> Words {
        let until = self.until_words(clock, schedule, now);
        let state = if self.on { "On" } else { "Off" };
        let stated = if until.is_empty() {
            state.to_string()
        } else {
            format!("{state} {until}")
        };
        Words { until, stated }
    }

    #[must_use]
    pub(super) fn published(state: Option<&NightState>, words: &Words) -> Value {
        let running = state.is_some();
        let state = state.copied().unwrap_or_default();
        json!({
            "running": running,
            "on": state.on,
            "held": state.held,
            "until": seconds(state.until),
            "until_is": state.until_is.name(),
            "until_words": words.until,
            "stated": words.stated,
            "until_sun": seconds(state.until_sun),
            "sunset": seconds(state.sunset),
            "sunrise": seconds(state.sunrise),
            "place_known": state.place_known,
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Words {
    pub until: String,
    pub stated: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Clock {
    zone: TimeZone,
    hours24: bool,
}

impl Clock {
    #[must_use]
    pub(super) fn new(zone: TimeZone, hours24: bool) -> Clock {
        Clock { zone, hours24 }
    }

    fn time_of(&self, at: Timestamp) -> String {
        at.to_zoned(self.zone.clone())
            .strftime(date_words::time_in(self.hours24))
            .to_string()
    }

    fn day_of(&self, at: Timestamp, now: Timestamp) -> Option<String> {
        if at.as_second().saturating_sub(now.as_second()) < BARE_TIME_WITHIN_SECONDS {
            return None;
        }
        let day = at.to_zoned(self.zone.clone()).date();
        let ahead = now
            .to_zoned(self.zone.clone())
            .date()
            .until(day)
            .map_or(i32::MAX, |span| span.get_days());
        Some(match ahead {
            1 => "tomorrow".to_string(),
            ahead if ahead < WEEKDAY_WITHIN_DAYS => day.strftime(WEEKDAY).to_string(),
            _ => day.strftime(date_words::day()).to_string(),
        })
    }

    fn moment_of(&self, at: Timestamp, now: Timestamp) -> String {
        let time = self.time_of(at);
        match self.day_of(at, now) {
            Some(day) => format!("{day} {time}"),
            None => time,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINE: &str = "on=1 until=1765080000 until_is=sunrise until_sun=1765081800 held=0 \
                        sunset=1765023120 sunrise=1765065480 place=1\n";
    const NOON: i64 = 1_765_002_600;
    const TEN_PM: i64 = 1_765_038_600;

    fn kolkata(hours24: bool) -> Clock {
        Clock::new(TimeZone::get("Asia/Kolkata").unwrap(), hours24)
    }

    fn at(second: i64) -> Timestamp {
        Timestamp::from_second(second).unwrap_or_default()
    }

    fn said(line: &str, clock: &Clock, schedule: Schedule, now: i64) -> String {
        NightState::parse(line).until_words(clock, schedule, at(now))
    }

    fn custom(line: &str, hours24: bool) -> String {
        said(line, &kolkata(hours24), Schedule::Custom, NOON)
    }

    #[test]
    fn the_state_line_becomes_the_topic() {
        let state = NightState::parse(LINE);
        let words = state.words(&kolkata(true), Schedule::Sunset, at(NOON));
        assert_eq!(
            NightState::published(Some(&state), &words),
            json!({
                "running": true, "on": true, "held": false, "until": 1_765_080_000_i64,
                "until_is": "sunrise", "until_words": "until sunrise (10:00)",
                "stated": "On until sunrise (10:00)",
                "until_sun": 1_765_081_800_i64, "sunset": 1_765_023_120_i64,
                "sunrise": 1_765_065_480_i64, "place_known": true,
            })
        );
    }

    #[test]
    fn no_state_file_is_a_light_not_running() {
        assert_eq!(
            NightState::published(None, &Words::default()),
            json!({
                "running": false, "on": false, "held": false, "until": null, "until_is": null,
                "until_words": "", "stated": "", "until_sun": null, "sunset": null,
                "sunrise": null, "place_known": false,
            })
        );
    }

    #[test]
    fn unknown_and_broken_words_are_skipped() {
        let state = NightState::parse("on=0 until=x until_is=time later=1 held=1 sunset=0 place=0");
        assert!(!state.on && state.held && !state.place_known);
        assert_eq!(state.until, None);
        assert_eq!(state.until_is, Until::Never, "no until, nothing to name");
        assert_eq!(state.sunset, None);
        let words = state.words(&kolkata(true), Schedule::Custom, at(NOON));
        assert_eq!((words.until.as_str(), words.stated.as_str()), ("", "Off"));
    }

    #[test]
    fn until_is_said_in_words_in_the_clock_people_chose() {
        let at_seven = "on=1 until=1765071000 until_is=time held=1 place=1";
        assert_eq!(custom(at_seven, true), "until 07:00");
        assert_eq!(custom(at_seven, false), "until 7:00 AM");
        let at_nine_pm = "on=0 until=1765035000 until_is=time held=0 place=1";
        assert_eq!(custom(at_nine_pm, true), "until 21:00");
        assert_eq!(custom(at_nine_pm, false), "until 9:00 PM");
        let at_midnight = "on=1 until=1796495400 until_is=time held=0 place=1";
        assert_eq!(
            said(
                at_midnight,
                &kolkata(false),
                Schedule::Custom,
                1_796_491_800
            ),
            "until 12:00 AM"
        );
        let sunset = "on=0 until=1765023120 until_is=sunset place=1";
        assert_eq!(
            said(sunset, &kolkata(true), Schedule::Sunset, NOON),
            "until sunset"
        );
        assert_eq!(
            said(LINE, &kolkata(false), Schedule::Sunset, NOON),
            "until sunrise (10:00 AM)"
        );
        let words = NightState::parse(at_seven).words(&kolkata(true), Schedule::Custom, at(NOON));
        assert_eq!(words.stated, "On until 07:00");
    }

    #[test]
    fn a_day_away_or_more_names_the_day() {
        let tomorrow = "on=1 until=1765130400 until_is=time held=1 place=1";
        assert_eq!(
            said(tomorrow, &kolkata(true), Schedule::Custom, TEN_PM),
            "until tomorrow 23:30"
        );
        let tuesday = "on=1 until=1765256280 until_is=sunrise until_sun=1765258080 place=1";
        assert_eq!(
            said(tuesday, &kolkata(true), Schedule::Sunset, TEN_PM),
            "until sunrise (Tue 10:58)"
        );
        let after_polar_night =
            "on=1 until=1768193880 until_is=sunrise until_sun=1768195680 place=1";
        assert_eq!(
            said(after_polar_night, &kolkata(false), Schedule::Sunset, TEN_PM),
            "until sunrise (12 Jan 10:58 AM)"
        );
    }

    #[test]
    fn a_polar_edge_names_the_sun_not_midnight() {
        let polar_day = "on=1 until=1765045800 until_is=time place=1";
        let polar_night = "on=0 until=1765045800 until_is=time place=1";
        let clock = kolkata(true);
        assert_eq!(
            said(polar_day, &clock, Schedule::Sunset, TEN_PM),
            "until sunrise"
        );
        assert_eq!(
            said(polar_night, &clock, Schedule::Sunset, TEN_PM),
            "until sunset"
        );
        assert_eq!(
            said(polar_day, &clock, Schedule::Custom, TEN_PM),
            "until 00:00"
        );
        let no_place = "on=1 until=1765045800 until_is=time place=0";
        assert_eq!(
            said(no_place, &clock, Schedule::Sunset, TEN_PM),
            "until 00:00",
            "Sunset mode with no place runs the custom window"
        );
    }

    #[test]
    fn the_time_is_said_in_the_zone_the_region_names() {
        let at_seven = "on=1 until=1765071000 until_is=time held=1 place=1";
        let berlin = Clock::new(TimeZone::get("Europe/Berlin").unwrap(), true);
        assert_eq!(
            said(at_seven, &berlin, Schedule::Custom, NOON),
            "until 02:30"
        );
    }
}
