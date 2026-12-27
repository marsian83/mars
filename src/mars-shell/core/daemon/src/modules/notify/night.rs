use std::array;

use jiff::civil::{Date, Weekday};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan, Zoned};
use serde_json::{Value, json};

use crate::mailbox::CmdError;
use crate::modules::theme::settings_file::{
    Entry, NIGHT, NIGHT_DAYS, NIGHT_FROM, NIGHT_TO, NotificationsSetting,
};
use crate::util::wall_time::WallTime;

const DAY_NAMES: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
const FROM: WallTime = WallTime {
    hour: 22,
    minute: 0,
};
const TO: WallTime = WallTime { hour: 7, minute: 0 };
const DAYS_TO_THE_SAME_WEEKDAY: i64 = 7;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct StartDays([bool; 7]);

impl StartDays {
    const EVERY: StartDays = StartDays([true; 7]);

    fn named(names: &[String]) -> Option<StartDays> {
        names
            .iter()
            .all(|name| DAY_NAMES.contains(&name.as_str()))
            .then(|| {
                StartDays(array::from_fn(|day| {
                    names.iter().any(|name| name == DAY_NAMES[day])
                }))
            })
            .filter(|days| days.0.contains(&true))
    }

    fn has(self, weekday: Weekday) -> bool {
        usize::try_from(weekday.to_monday_zero_offset()).is_ok_and(|day| self.0[day])
    }

    fn names(self) -> Vec<&'static str> {
        DAY_NAMES
            .into_iter()
            .zip(self.0)
            .filter_map(|(name, chosen)| chosen.then_some(name))
            .collect()
    }
}

const MORNING: WallTime = WallTime { hour: 8, minute: 0 };

struct Window {
    start: Timestamp,
    end: Timestamp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Night {
    on: bool,
    days: StartDays,
    from: WallTime,
    to: WallTime,
}

impl Night {
    #[must_use]
    pub(super) fn saved(setting: &NotificationsSetting) -> Night {
        let time = |text: Option<&str>| text.and_then(|text| text.parse::<WallTime>().ok());
        let from = time(setting.night_from.as_deref()).unwrap_or(FROM);
        let to = time(setting.night_to.as_deref()).unwrap_or(TO);
        let (from, to) = if from == to { (FROM, TO) } else { (from, to) };
        Night {
            on: setting.night,
            days: setting
                .night_days
                .as_deref()
                .and_then(StartDays::named)
                .unwrap_or(StartDays::EVERY),
            from,
            to,
        }
    }

    pub(super) fn entries(self, args: &Value) -> Result<Vec<(&'static str, Entry)>, CmdError> {
        let mut entries = Vec::new();
        if let Some(on) = args.get(NIGHT) {
            let on = on
                .as_bool()
                .ok_or_else(|| CmdError::bad_request(format!("{NIGHT}: true or false")))?;
            entries.push((NIGHT, Entry::Flag(on)));
        }
        if let Some(days) = args.get(NIGHT_DAYS) {
            let names: Option<Vec<String>> = days.as_array().and_then(|days| {
                days.iter()
                    .map(|day| day.as_str().map(String::from))
                    .collect()
            });
            let days = names.as_deref().and_then(StartDays::named).ok_or_else(|| {
                CmdError::bad_request(format!("{NIGHT_DAYS}: one or more of {DAY_NAMES:?}"))
            })?;
            let names = days.names().into_iter().map(String::from).collect();
            entries.push((NIGHT_DAYS, Entry::Texts(names)));
        }
        let (mut from, mut to) = (self.from, self.to);
        for (key, time) in [(NIGHT_FROM, &mut from), (NIGHT_TO, &mut to)] {
            let Some(asked) = args.get(key) else {
                continue;
            };
            *time = asked
                .as_str()
                .and_then(|text| text.parse().ok())
                .ok_or_else(|| CmdError::bad_request(format!("{key}: HH:MM")))?;
            entries.push((key, Entry::Text(time.to_string())));
        }
        if from == to {
            return Err(CmdError::bad_request(
                "a night ends at another time than it starts".into(),
            ));
        }
        Ok(entries)
    }

    #[must_use]
    pub(super) fn topic(self) -> Value {
        json!({
            "on": self.on,
            "days": self.days.names(),
            "from": self.from.to_string(),
            "to": self.to.to_string(),
        })
    }

    #[must_use]
    pub(super) fn ends(self, now: &Zoned) -> Option<Timestamp> {
        if !self.on {
            return None;
        }
        [Some(now.date()), now.date().yesterday().ok()]
            .into_iter()
            .flatten()
            .filter_map(|day| self.window(day, now.time_zone()))
            .filter(|window| (window.start..window.end).contains(&now.timestamp()))
            .map(|window| window.end)
            .max()
    }

    #[must_use]
    pub(super) fn next_start(self, now: &Zoned) -> Option<Timestamp> {
        if !self.on {
            return None;
        }
        (0..=DAYS_TO_THE_SAME_WEEKDAY)
            .filter_map(|ahead| now.date().checked_add(ahead.days()).ok())
            .filter_map(|day| self.window(day, now.time_zone()))
            .map(|window| window.start)
            .find(|start| *start > now.timestamp())
    }

    fn window(self, starts_on: Date, zone: &TimeZone) -> Option<Window> {
        if !self.days.has(starts_on.weekday()) {
            return None;
        }
        let ends_on = if self.to < self.from {
            starts_on.tomorrow().ok()?
        } else {
            starts_on
        };
        Some(Window {
            start: moment(starts_on, self.from, zone)?,
            end: moment(ends_on, self.to, zone)?,
        })
    }
}

#[must_use]
pub(super) fn next_morning(now: &Zoned) -> Option<u64> {
    let at_least = now.timestamp().checked_add(1.hour()).ok()?;
    [Some(now.date()), now.date().tomorrow().ok()]
        .into_iter()
        .flatten()
        .filter_map(|day| moment(day, MORNING, now.time_zone()))
        .find(|morning| *morning >= at_least)
        .and_then(|morning| u64::try_from(morning.as_second()).ok())
}

fn moment(day: Date, time: WallTime, zone: &TimeZone) -> Option<Timestamp> {
    let hour = i8::try_from(time.hour).ok()?;
    let minute = i8::try_from(time.minute).ok()?;
    day.at(hour, minute, 0, 0)
        .to_zoned(zone.clone())
        .ok()
        .map(|zoned| zoned.timestamp())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Zoned {
        text.parse().expect("a zoned time")
    }

    fn night(days: &[&str], from: &str, to: &str) -> Night {
        Night::saved(&NotificationsSetting {
            night: true,
            night_days: Some(days.iter().map(|day| (*day).to_string()).collect()),
            night_from: Some(from.into()),
            night_to: Some(to.into()),
            ..NotificationsSetting::default()
        })
    }

    fn end_seen_at(night: Night, now: &str) -> Option<String> {
        let now = at(now);
        night.ends(&now).map(|end| {
            end.to_zoned(now.time_zone().clone())
                .strftime("%a %H:%M")
                .to_string()
        })
    }

    #[test]
    fn a_night_runs_across_midnight_and_ends_in_the_morning() {
        let every = night(&DAY_NAMES, "22:00", "07:00");
        for (now, end) in [
            ("2027-03-03T21:59:59[Asia/Kolkata]", None),
            ("2027-03-03T22:00:00[Asia/Kolkata]", Some("Thu 07:00")),
            ("2027-03-04T00:00:00[Asia/Kolkata]", Some("Thu 07:00")),
            ("2027-03-04T06:59:59[Asia/Kolkata]", Some("Thu 07:00")),
            ("2027-03-04T07:00:00[Asia/Kolkata]", None),
        ] {
            assert_eq!(end_seen_at(every, now).as_deref(), end, "{now}");
        }
    }

    #[test]
    fn a_day_is_the_one_a_night_starts_on() {
        let friday = night(&["fri"], "22:00", "07:00");
        for (now, end) in [
            ("2027-03-05T23:00:00[Asia/Kolkata]", Some("Sat 07:00")),
            ("2027-03-06T03:00:00[Asia/Kolkata]", Some("Sat 07:00")),
            ("2027-03-06T23:00:00[Asia/Kolkata]", None),
            ("2027-03-05T03:00:00[Asia/Kolkata]", None),
        ] {
            assert_eq!(end_seen_at(friday, now).as_deref(), end, "{now}");
        }
        let start = friday.next_start(&at("2027-03-06T03:00:00[Asia/Kolkata]"));
        assert_eq!(
            start,
            Some(at("2027-03-12T22:00:00[Asia/Kolkata]").timestamp())
        );
    }

    #[test]
    fn a_quiet_time_within_one_day_stays_in_it() {
        let nap = night(&["sun"], "13:00", "15:00");
        assert_eq!(
            end_seen_at(nap, "2027-03-07T14:00:00[Asia/Kolkata]").as_deref(),
            Some("Sun 15:00")
        );
        assert_eq!(end_seen_at(nap, "2027-03-08T14:00:00[Asia/Kolkata]"), None);
    }

    #[test]
    fn the_night_the_clocks_change_ends_at_its_wall_time() {
        let every = night(&DAY_NAMES, "22:00", "07:00");
        for (now, hours) in [
            ("2027-03-27T22:00:00[Europe/Berlin]", 8),
            ("2027-10-30T22:00:00[Europe/Berlin]", 10),
        ] {
            let now = at(now);
            let end = every.ends(&now).expect("a night");
            assert_eq!(end.as_second() - now.timestamp().as_second(), hours * 3600);
            assert_eq!(end.to_zoned(now.time_zone().clone()).hour(), 7);
        }
    }

    #[test]
    fn another_time_zone_moves_the_night_with_the_wall_clock() {
        let every = night(&DAY_NAMES, "22:00", "07:00");
        let in_kolkata = at("2027-03-03T23:00:00[Asia/Kolkata]");
        assert!(every.ends(&in_kolkata).is_some());
        let zone = TimeZone::get("Europe/London").expect("a zone");
        assert_eq!(every.ends(&in_kolkata.with_time_zone(zone)), None);
    }

    #[test]
    fn a_night_switched_off_never_holds_and_never_starts() {
        let off = Night::saved(&NotificationsSetting::default());
        let now = at("2027-03-03T23:00:00[Asia/Kolkata]");
        assert_eq!((off.ends(&now), off.next_start(&now)), (None, None));
    }

    #[test]
    fn a_broken_file_falls_back_to_the_usual_night() {
        let odd = Night::saved(&NotificationsSetting {
            night: true,
            night_days: Some(vec!["friday".into()]),
            night_from: Some("late".into()),
            night_to: Some("22:00".into()),
            ..NotificationsSetting::default()
        });
        assert_eq!(
            odd.topic(),
            json!({"on": true, "days": DAY_NAMES, "from": "22:00", "to": "07:00"})
        );
    }

    #[test]
    fn a_change_needs_days_and_two_different_times() {
        let saved = Night::saved(&NotificationsSetting::default());
        for wrong in [
            json!({"night": 1}),
            json!({"night_days": []}),
            json!({"night_days": ["someday"]}),
            json!({"night_from": "7"}),
            json!({"night_from": "07:00"}),
        ] {
            assert!(saved.entries(&wrong).is_err(), "{wrong}");
        }
        let days = saved.entries(&json!({"night_days": ["sun", "fri"]}));
        assert!(matches!(
            days.as_deref(),
            Ok([(NIGHT_DAYS, Entry::Texts(names))]) if *names == ["fri", "sun"]
        ));
    }
}
