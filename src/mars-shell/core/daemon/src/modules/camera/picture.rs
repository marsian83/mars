use std::collections::BTreeMap;

use serde_json::{Map, Value};

use super::knob::{DEFAULT_FPS, FPS_CHOICES, KNOB_COUNT, Knob};

pub(super) const FPS_KEY: &str = "fps";
pub(super) const MIRROR_KEY: &str = "mirror";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Picture {
    values: [i64; KNOB_COUNT],
    pub fps: i64,
}

impl Default for Picture {
    fn default() -> Picture {
        let mut values = [0; KNOB_COUNT];
        for knob in Knob::ALL {
            values[knob.index()] = knob.range().neutral;
        }
        Picture {
            values,
            fps: DEFAULT_FPS,
        }
    }
}

#[must_use]
pub(super) fn is_an_fps_choice(fps: i64) -> bool {
    FPS_CHOICES.contains(&fps)
}

impl Picture {
    #[must_use]
    pub(super) fn from_numbers(numbers: &BTreeMap<String, i64>, fps: Option<i64>) -> Picture {
        let mut picture = Picture::default();
        for (key, &value) in numbers {
            if let Some(knob) = Knob::named(key) {
                picture.set(knob, value);
            }
        }
        if let Some(fps) = fps.filter(|&fps| is_an_fps_choice(fps)) {
            picture.fps = fps;
        }
        picture
    }

    #[must_use]
    pub(super) fn with(changes: &[(Knob, i64)], fps: i64) -> Picture {
        let mut picture = Picture {
            fps,
            ..Picture::default()
        };
        for &(knob, value) in changes {
            picture.set(knob, value);
        }
        picture
    }

    #[must_use]
    pub(super) fn value(&self, knob: Knob) -> i64 {
        self.values[knob.index()]
    }

    pub(super) fn set(&mut self, knob: Knob, value: i64) {
        self.values[knob.index()] = knob.clamped(value);
    }

    #[must_use]
    pub(super) fn values(&self) -> Vec<(String, i64)> {
        Knob::ALL
            .into_iter()
            .map(|knob| (knob.key().to_string(), self.value(knob)))
            .collect()
    }

    #[must_use]
    pub(super) fn values_with_fps(&self) -> Vec<(String, i64)> {
        let mut numbers = self.values();
        numbers.push((FPS_KEY.to_string(), self.fps));
        numbers
    }

    #[must_use]
    pub(super) fn values_json(&self) -> Value {
        let values: Map<String, Value> = self
            .values()
            .into_iter()
            .map(|(key, value)| (key, Value::from(value)))
            .collect();
        Value::Object(values)
    }
}
