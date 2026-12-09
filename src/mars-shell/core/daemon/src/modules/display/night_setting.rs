use std::fmt;
use std::fmt::Write as _;
use std::str::FromStr;

use serde_json::{Value, json};

use crate::mailbox::CmdError;
use crate::modules::theme::settings_file::{
    Entry, NIGHTLIGHT_FROM, NIGHTLIGHT_SCHEDULE, NIGHTLIGHT_TO, NIGHTLIGHT_WARMTH,
    NightlightSetting,
};

const FILE_HEAD: &str =
    "# Written by mars-core from settings.toml [nightlight] (Settings > Arrangement).\n";
const WARMTH_MIN: &str = "warmth_min";
const WARMTH_MAX: &str = "warmth_max";
const ASKABLE: [&str; 4] = [
    NIGHTLIGHT_SCHEDULE,
    NIGHTLIGHT_FROM,
    NIGHTLIGHT_TO,
    NIGHTLIGHT_WARMTH,
];

type Entries = Vec<(&'static str, Entry)>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Schedule {
    Off,
    Sunset,
    Custom,
}

impl Schedule {
    const ALL: [Schedule; 3] = [Schedule::Off, Schedule::Sunset, Schedule::Custom];

    #[must_use]
    pub(super) fn name(self) -> &'static str {
        match self {
            Schedule::Off => "off",
            Schedule::Sunset => "sunset",
            Schedule::Custom => "custom",
        }
    }
}

impl FromStr for Schedule {
    type Err = ();

    fn from_str(text: &str) -> Result<Schedule, ()> {
        Schedule::ALL
            .into_iter()
            .find(|schedule| schedule.name() == text)
            .ok_or(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct WallTime {
    hour: u8,
    minute: u8,
}

impl WallTime {
    const EVENING: WallTime = WallTime {
        hour: 21,
        minute: 0,
    };
    const MORNING: WallTime = WallTime { hour: 7, minute: 0 };
}

impl FromStr for WallTime {
    type Err = ();

    fn from_str(text: &str) -> Result<WallTime, ()> {
        let (hour, minute) = text.split_once(':').ok_or(())?;
        let two_digits = |part: &str| {
            (part.len() == 2 && part.bytes().all(|byte| byte.is_ascii_digit()))
                .then(|| part.parse::<u8>().ok())
                .flatten()
        };
        let (Some(hour), Some(minute)) = (two_digits(hour), two_digits(minute)) else {
            return Err(());
        };
        if hour > 23 || minute > 59 {
            return Err(());
        }
        Ok(WallTime { hour, minute })
    }
}

impl fmt::Display for WallTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02}:{:02}", self.hour, self.minute)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Kelvin(u16);

impl Kelvin {
    const WARMEST: u16 = 2700;
    const COOLEST: u16 = 5000;
    const DEFAULT: Kelvin = Kelvin(3400);

    #[must_use]
    fn of(value: i64) -> Option<Kelvin> {
        u16::try_from(value)
            .ok()
            .filter(|kelvin| (Kelvin::WARMEST..=Kelvin::COOLEST).contains(kelvin))
            .map(Kelvin)
    }

    pub(super) fn asked(value: Option<&Value>) -> Result<Kelvin, CmdError> {
        value
            .and_then(Value::as_i64)
            .and_then(Kelvin::of)
            .ok_or_else(|| {
                CmdError::bad_request(format!(
                    "warmth: whole kelvin, {} to {}",
                    Kelvin::WARMEST,
                    Kelvin::COOLEST
                ))
            })
    }

    #[must_use]
    pub(super) fn get(self) -> u16 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    latitude: f64,
    longitude: f64,
}

impl Place {
    fn of(saved: &NightlightSetting) -> Option<Place> {
        let latitude = saved.latitude.filter(|at| (-90.0..=90.0).contains(at))?;
        let longitude = saved.longitude.filter(|at| (-180.0..=180.0).contains(at))?;
        Some(Place {
            latitude,
            longitude,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct NightSetting {
    pub schedule: Schedule,
    from: WallTime,
    to: WallTime,
    warmth: Kelvin,
    place: Option<Place>,
}

impl Default for NightSetting {
    fn default() -> NightSetting {
        NightSetting::in_effect(&NightlightSetting::default())
    }
}

impl NightSetting {
    #[must_use]
    pub(super) fn in_effect(saved: &NightlightSetting) -> NightSetting {
        let time = |text: Option<&str>, default: WallTime| {
            text.and_then(|text| text.parse().ok()).unwrap_or(default)
        };
        NightSetting {
            schedule: saved
                .schedule
                .as_deref()
                .and_then(|name| name.parse().ok())
                .unwrap_or(Schedule::Custom),
            from: time(saved.from.as_deref(), WallTime::EVENING),
            to: time(saved.to.as_deref(), WallTime::MORNING),
            warmth: saved.warmth.and_then(Kelvin::of).unwrap_or(Kelvin::DEFAULT),
            place: Place::of(saved),
        }
    }

    pub(super) fn changed_by(self, args: &Value) -> Result<(NightSetting, Entries), CmdError> {
        let usage = || {
            CmdError::bad_request(
                "schedule: off, sunset or custom; from, to: HH:MM; warmth: kelvin".into(),
            )
        };
        let asked = args.as_object().ok_or_else(usage)?;
        if asked.is_empty() || asked.keys().any(|key| !ASKABLE.contains(&key.as_str())) {
            return Err(usage());
        }
        let mut changed = self;
        let mut entries = Vec::new();
        if let Some(name) = asked.get(NIGHTLIGHT_SCHEDULE) {
            changed.schedule = name
                .as_str()
                .and_then(|name| name.parse().ok())
                .ok_or_else(|| CmdError::bad_request("schedule: off, sunset or custom".into()))?;
            entries.push((
                NIGHTLIGHT_SCHEDULE,
                Entry::Text(changed.schedule.name().into()),
            ));
        }
        for (key, slot) in [
            (NIGHTLIGHT_FROM, &mut changed.from),
            (NIGHTLIGHT_TO, &mut changed.to),
        ] {
            let Some(time) = asked.get(key) else {
                continue;
            };
            *slot = time
                .as_str()
                .and_then(|text| text.parse().ok())
                .ok_or_else(|| {
                    CmdError::bad_request(format!("{key}: HH:MM, 24-hour, 00:00 to 23:59"))
                })?;
            entries.push((key, Entry::Text(slot.to_string())));
        }
        let window_asked = asked.contains_key(NIGHTLIGHT_FROM)
            || asked.contains_key(NIGHTLIGHT_TO)
            || (asked.contains_key(NIGHTLIGHT_SCHEDULE) && changed.schedule == Schedule::Custom);
        if window_asked && changed.from == changed.to {
            return Err(CmdError::bad_request(
                "from, to: two different times".into(),
            ));
        }
        if asked.contains_key(NIGHTLIGHT_WARMTH) {
            changed.warmth = Kelvin::asked(asked.get(NIGHTLIGHT_WARMTH))?;
            entries.push((
                NIGHTLIGHT_WARMTH,
                Entry::Integer(i64::from(changed.warmth.get())),
            ));
        }
        Ok((changed, entries))
    }

    #[must_use]
    pub(super) fn conf_text(&self) -> String {
        let mut text = String::from(FILE_HEAD);
        writeln!(
            text,
            "schedule={}\nfrom={}\nto={}\nwarmth={}",
            self.schedule.name(),
            self.from,
            self.to,
            self.warmth.get()
        )
        .expect("writing to a String never fails");
        if let Some(place) = self.place {
            writeln!(
                text,
                "latitude={}\nlongitude={}",
                place.latitude, place.longitude
            )
            .expect("writing to a String never fails");
        }
        text
    }

    #[must_use]
    pub(super) fn published(&self) -> Value {
        json!({
            NIGHTLIGHT_SCHEDULE: self.schedule.name(),
            NIGHTLIGHT_FROM: self.from.to_string(),
            NIGHTLIGHT_TO: self.to.to_string(),
            NIGHTLIGHT_WARMTH: self.warmth.get(),
            WARMTH_MIN: Kelvin::WARMEST,
            WARMTH_MAX: Kelvin::COOLEST,
        })
    }
}

#[cfg(test)]
mod tests;
