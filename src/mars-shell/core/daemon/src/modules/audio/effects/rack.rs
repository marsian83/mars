use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use thiserror::Error;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum BandShape {
    Bell,
    LowShelf,
    HighShelf,
    HighPass,
    LowPass,
    Notch,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Band {
    pub shape: BandShape,
    pub freq: f64,
    pub gain: f64,
    pub q: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Dynamics {
    pub threshold: f64,
    pub ratio: f64,
    pub knee: f64,
    pub attack: f64,
    pub release: f64,
    pub makeup: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct BandDynamics {
    pub on: bool,
    pub threshold: f64,
    pub ratio: f64,
    pub attack: f64,
    pub release: f64,
    pub makeup: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum Effect {
    Width {
        side: f64,
    },
    Bass {
        amount: f64,
        up_to: f64,
    },
    Exciter {
        amount: f64,
        from: f64,
    },
    Equalizer {
        input: f64,
        bands: Vec<Band>,
    },
    Compressor(Dynamics),
    Multiband {
        low_until: f64,
        high_from: f64,
        bands: [BandDynamics; 3],
    },
    Limiter {
        input: f64,
        ceiling: f64,
        release: f64,
    },
    Gate {
        threshold: f64,
        attack: f64,
        hold: f64,
        release: f64,
        range: f64,
    },
    Noise {
        threshold: f64,
    },
    Leveler {
        target: f64,
        boost: f64,
        speed: f64,
    },
    DeEsser {
        from: f64,
        threshold: f64,
        ratio: f64,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Stage {
    pub on: bool,
    #[serde(flatten)]
    pub effect: Effect,
}

#[rustfmt::skip]
const RANGES: &[(&str, &str, f64, f64)] = &[
    ("width",      "side",      -12.0,    12.0),
    ("bass",       "amount",    -24.0,     6.0),
    ("bass",       "up_to",      40.0,   400.0),
    ("exciter",    "amount",    -24.0,     6.0),
    ("exciter",    "from",     1000.0, 12000.0),
    ("equalizer",  "input",     -24.0,    12.0),
    ("equalizer",  "freq",       20.0, 20000.0),
    ("equalizer",  "gain",      -24.0,    24.0),
    ("equalizer",  "q",           0.1,    10.0),
    ("compressor", "threshold", -60.0,     0.0),
    ("compressor", "ratio",       1.0,    20.0),
    ("compressor", "knee",        0.0,    24.0),
    ("compressor", "attack",      0.1,   200.0),
    ("compressor", "release",    10.0,  2000.0),
    ("compressor", "makeup",      0.0,    24.0),
    ("multiband",  "low_until",  40.0,  2000.0),
    ("multiband",  "high_from", 200.0, 16000.0),
    ("multiband",  "threshold", -60.0,     0.0),
    ("multiband",  "ratio",       1.0,    20.0),
    ("multiband",  "attack",      0.1,   200.0),
    ("multiband",  "release",    10.0,  2000.0),
    ("multiband",  "makeup",      0.0,    24.0),
    ("limiter",    "input",     -12.0,    12.0),
    ("limiter",    "ceiling",   -12.0,     0.0),
    ("limiter",    "release",     1.0,  1000.0),
    ("gate",       "threshold", -80.0,   -10.0),
    ("gate",       "attack",      0.1,   100.0),
    ("gate",       "hold",        0.0,   500.0),
    ("gate",       "release",    10.0,  1000.0),
    ("gate",       "range",     -90.0,     0.0),
    ("noise",      "threshold",   0.0,    99.0),
    ("leveler",    "target",    -40.0,    -6.0),
    ("leveler",    "boost",       0.0,    24.0),
    ("leveler",    "speed",      50.0,  2000.0),
    ("de_esser",   "from",     2000.0, 12000.0),
    ("de_esser",   "threshold", -60.0,     0.0),
    ("de_esser",   "ratio",       1.0,    10.0),
];

const CROSSOVER_GAP: f64 = 1.25;

#[must_use]
pub(super) fn ranges() -> Value {
    let mut by_kind = Map::new();
    for &(kind, field, min, max) in RANGES {
        let fields = by_kind
            .entry(kind)
            .or_insert_with(|| Value::Object(Map::new()));
        fields[field] = json!([min, max]);
    }
    Value::Object(by_kind)
}

fn range_of(kind: &str, field: &str) -> Option<(f64, f64)> {
    RANGES
        .iter()
        .find(|&&(k, f, _, _)| k == kind && f == field)
        .map(|&(_, _, min, max)| (min, max))
}

fn clamp_numbers(kind: &str, value: &mut Value) {
    match value {
        Value::Object(fields) => {
            for (field, inner) in fields.iter_mut() {
                match (inner.as_f64(), range_of(kind, field)) {
                    (Some(number), Some((min, max))) => *inner = json!(number.clamp(min, max)),
                    _ => clamp_numbers(kind, inner),
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|item| clamp_numbers(kind, item)),
        _ => {}
    }
}

impl Effect {
    fn keep_crossovers_apart(&mut self) {
        if let Effect::Multiband {
            low_until,
            high_from,
            ..
        } = self
        {
            *high_from = high_from.max(*low_until * CROSSOVER_GAP);
        }
    }
}

#[must_use]
fn starting_stage(kind: &str) -> Option<Value> {
    let effect = match kind {
        "width" => Effect::Width { side: 2.0 },
        "bass" => Effect::Bass {
            amount: -6.0,
            up_to: 120.0,
        },
        "exciter" => Effect::Exciter {
            amount: -12.0,
            from: 5500.0,
        },
        "equalizer" => Effect::Equalizer {
            input: 0.0,
            bands: vec![bell(1000.0, 0.0, 1.0)],
        },
        "compressor" => Effect::Compressor(Dynamics {
            threshold: -24.0,
            ratio: 2.0,
            knee: 6.0,
            attack: 10.0,
            release: 200.0,
            makeup: 3.0,
        }),
        "multiband" => Effect::Multiband {
            low_until: 230.0,
            high_from: 860.0,
            bands: [
                band_dynamics(true, -22.0, 3.0, 10.0, 150.0),
                band_dynamics(true, -20.0, 4.0, 5.0, 100.0),
                band_dynamics(false, -12.0, 1.0, 20.0, 100.0),
            ],
        },
        "limiter" => Effect::Limiter {
            input: 0.0,
            ceiling: -1.0,
            release: 30.0,
        },
        "gate" => voice_gate(),
        "noise" => Effect::Noise { threshold: 50.0 },
        "leveler" => Effect::Leveler {
            target: -18.0,
            boost: 12.0,
            speed: 400.0,
        },
        "de_esser" => Effect::DeEsser {
            from: 6500.0,
            threshold: -28.0,
            ratio: 3.0,
        },
        _ => return None,
    };
    serde_json::to_value(Stage { on: true, effect }).ok()
}

fn bell(freq: f64, gain: f64, q: f64) -> Band {
    band(BandShape::Bell, freq, gain, q)
}

fn band(shape: BandShape, freq: f64, gain: f64, q: f64) -> Band {
    Band {
        shape,
        freq,
        gain,
        q,
    }
}

fn band_dynamics(on: bool, threshold: f64, ratio: f64, attack: f64, release: f64) -> BandDynamics {
    BandDynamics {
        on,
        threshold,
        ratio,
        attack,
        release,
        makeup: 0.0,
    }
}

fn on(effect: Effect) -> Stage {
    Stage { on: true, effect }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Preset {
    Warm,
    Clear,
    Headphones,
    Voice,
    Clean,
    #[default]
    Flat,
}

impl Preset {
    pub(super) const ALL: [Preset; 6] = [
        Preset::Warm,
        Preset::Clear,
        Preset::Headphones,
        Preset::Voice,
        Preset::Clean,
        Preset::Flat,
    ];

    #[must_use]
    pub(super) fn rack(self) -> Vec<Stage> {
        match self {
            Preset::Warm => speaker_rack(SpeakerVoice::Warm),
            Preset::Clear => speaker_rack(SpeakerVoice::Clear),
            Preset::Headphones => headphones_rack(),
            Preset::Voice => voice_rack(),
            Preset::Clean => vec![on(Effect::Noise { threshold: 50.0 }), on(voice_gate())],
            Preset::Flat => Vec::new(),
        }
    }
}

impl fmt::Display for Preset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = serde_json::to_value(self)
            .ok()
            .and_then(|v| v.as_str().map(String::from))
            .unwrap_or_default();
        f.write_str(&name)
    }
}

#[derive(Debug, Error)]
#[error("no preset {0}")]
pub(super) struct UnknownPreset(String);

impl FromStr for Preset {
    type Err = UnknownPreset;

    fn from_str(name: &str) -> Result<Preset, UnknownPreset> {
        serde_json::from_value(json!(name)).map_err(|_| UnknownPreset(name.into()))
    }
}

#[derive(Clone, Copy, PartialEq)]
enum SpeakerVoice {
    Warm,
    Clear,
}

fn speaker_rack(voice: SpeakerVoice) -> Vec<Stage> {
    let clear = voice == SpeakerVoice::Clear;
    let mut bands = vec![
        band(BandShape::HighPass, 120.0, 0.0, 0.71),
        bell(243.1, 2.6, 0.4),
        band(
            BandShape::LowShelf,
            450.0,
            if clear { 5.0 } else { 6.0 },
            0.76,
        ),
        bell(879.4, -6.0, 1.74),
        bell(9040.1, 5.1, 0.47),
        band(BandShape::HighShelf, 13202.9, 6.0, 0.91),
    ];
    if clear {
        bands.extend([bell(2000.0, 1.5, 1.0), bell(7500.0, 1.5, 1.3)]);
    }
    let low_band = if clear {
        band_dynamics(true, -18.0, 4.0, 5.0, 150.0)
    } else {
        band_dynamics(true, -22.0, 3.0, 10.0, 150.0)
    };
    vec![
        on(Effect::Width { side: 3.0 }),
        on(Effect::Bass {
            amount: -6.0,
            up_to: 130.0,
        }),
        on(Effect::Equalizer { input: -8.0, bands }),
        on(Effect::Compressor(Dynamics {
            threshold: -30.0,
            ratio: 2.0,
            knee: 6.0,
            attack: 15.0,
            release: 250.0,
            makeup: if clear { 9.0 } else { 6.0 },
        })),
        on(Effect::Multiband {
            low_until: 230.0,
            high_from: 860.0,
            bands: [
                low_band,
                band_dynamics(true, -20.0, 4.0, 5.0, 100.0),
                band_dynamics(false, -12.0, 1.0, 20.0, 100.0),
            ],
        }),
        on(Effect::Limiter {
            input: 0.0,
            ceiling: -1.0,
            release: 30.0,
        }),
    ]
}

const HEADPHONE_BOOSTS: [(f64, f64); 9] = [
    (113.0, 2.0),
    (142.0, 2.0),
    (179.0, 2.0),
    (226.0, 1.0),
    (284.0, 1.0),
    (358.0, 1.0),
    (899.0, -0.5),
    (1132.0, -1.0),
    (1425.0, -0.5),
];
const HEADPHONE_BAND_Q: f64 = 4.36;
const HEADPHONE_LEVEL: f64 = -6.5;

fn headphones_rack() -> Vec<Stage> {
    let bands = HEADPHONE_BOOSTS
        .iter()
        .map(|&(freq, gain)| bell(freq, gain, HEADPHONE_BAND_Q))
        .collect();
    vec![
        on(Effect::Equalizer {
            input: HEADPHONE_LEVEL,
            bands,
        }),
        on(Effect::Exciter {
            amount: -12.0,
            from: 5500.0,
        }),
        on(Effect::Limiter {
            input: 0.0,
            ceiling: 0.0,
            release: 5.0,
        }),
    ]
}

fn voice_gate() -> Effect {
    Effect::Gate {
        threshold: -55.0,
        attack: 2.0,
        hold: 100.0,
        release: 150.0,
        range: -30.0,
    }
}

fn voice_rack() -> Vec<Stage> {
    vec![
        on(Effect::Noise { threshold: 50.0 }),
        on(voice_gate()),
        on(Effect::Equalizer {
            input: 0.0,
            bands: vec![
                band(BandShape::HighPass, 90.0, 0.0, 0.71),
                bell(220.0, -2.0, 1.0),
                bell(3500.0, 3.0, 1.0),
                band(BandShape::HighShelf, 10_000.0, 2.0, 0.7),
            ],
        }),
        on(Effect::Leveler {
            target: -18.0,
            boost: 12.0,
            speed: 400.0,
        }),
        Stage {
            on: false,
            effect: Effect::DeEsser {
                from: 6500.0,
                threshold: -28.0,
                ratio: 3.0,
            },
        },
    ]
}

#[derive(Debug, Error)]
pub(super) enum EditError {
    #[error("nothing at {0}")]
    NoSuchPath(String),
    #[error("{0} isn't a list")]
    NotAList(String),
    #[error("no effect {0}")]
    UnknownKind(String),
    #[error("that doesn't make an effect: {0}")]
    Invalid(String),
}

fn split_last(path: &str) -> Result<(&str, &str), EditError> {
    path.rsplit_once('/')
        .ok_or_else(|| EditError::NoSuchPath(path.into()))
}

fn list_at<'rack>(rack: &'rack mut Value, path: &str) -> Result<&'rack mut Vec<Value>, EditError> {
    rack.pointer_mut(path)
        .ok_or_else(|| EditError::NoSuchPath(path.into()))?
        .as_array_mut()
        .ok_or_else(|| EditError::NotAList(path.into()))
}

fn index_in(
    list: &[Value],
    segment: &str,
    path: &str,
    end_allowed: bool,
) -> Result<usize, EditError> {
    if end_allowed && segment == "-" {
        return Ok(list.len());
    }
    let limit = list.len() + usize::from(end_allowed);
    segment
        .parse::<usize>()
        .ok()
        .filter(|&index| index < limit)
        .ok_or_else(|| EditError::NoSuchPath(path.into()))
}

fn checked(mut rack: Value) -> Result<Vec<Stage>, EditError> {
    if let Value::Array(stages) = &mut rack {
        for stage in stages {
            let kind = stage["kind"].as_str().unwrap_or_default().to_string();
            clamp_numbers(&kind, stage);
        }
    }
    let mut stages: Vec<Stage> =
        serde_json::from_value(rack).map_err(|e| EditError::Invalid(e.to_string()))?;
    for stage in &mut stages {
        stage.effect.keep_crossovers_apart();
    }
    Ok(stages)
}

fn as_value(rack: &[Stage]) -> Value {
    serde_json::to_value(rack).expect("a rack is plain numbers, strings and lists")
}

pub(super) fn set(rack: &[Stage], path: &str, value: Value) -> Result<Vec<Stage>, EditError> {
    let value = match split_last(path)? {
        ("", _) => stage_from(value)?,
        _ => value,
    };
    let mut edited = as_value(rack);
    *edited
        .pointer_mut(path)
        .ok_or_else(|| EditError::NoSuchPath(path.into()))? = value;
    checked(edited)
}

pub(super) fn insert(rack: &[Stage], path: &str, value: Value) -> Result<Vec<Stage>, EditError> {
    let (parent, segment) = split_last(path)?;
    let value = if parent.is_empty() {
        stage_from(value)?
    } else {
        value
    };
    let mut edited = as_value(rack);
    let list = list_at(&mut edited, parent)?;
    let index = index_in(list, segment, path, true)?;
    list.insert(index, value);
    checked(edited)
}

fn stage_from(value: Value) -> Result<Value, EditError> {
    let kind = value["kind"].as_str().unwrap_or_default();
    let mut stage = starting_stage(kind).ok_or_else(|| EditError::UnknownKind(kind.into()))?;
    if let (Value::Object(base), Value::Object(given)) = (&mut stage, value) {
        base.extend(given);
    }
    Ok(stage)
}

pub(super) fn remove(rack: &[Stage], path: &str) -> Result<Vec<Stage>, EditError> {
    let (parent, segment) = split_last(path)?;
    let mut edited = as_value(rack);
    let list = list_at(&mut edited, parent)?;
    let index = index_in(list, segment, path, false)?;
    list.remove(index);
    checked(edited)
}

pub(super) fn reorder(rack: &[Stage], from: usize, to: usize) -> Result<Vec<Stage>, EditError> {
    if from >= rack.len() || to >= rack.len() {
        return Err(EditError::NoSuchPath(format!("/{from}")));
    }
    let mut moved = rack.to_vec();
    let stage = moved.remove(from);
    moved.insert(to, stage);
    Ok(moved)
}

#[cfg(test)]
mod tests;
