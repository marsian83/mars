use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use serde_json::json;
use thiserror::Error;

use super::stages::{band, band_dynamics, bell, on, voice_gate};
use super::{BandShape, Dynamics, Effect, Stage};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Preset {
    Warm,
    Clear,
    Headphones,
    Voice,
    Clean,
    #[default]
    Flat,
}

impl Preset {
    pub(crate) const ALL: [Preset; 6] = [
        Preset::Warm,
        Preset::Clear,
        Preset::Headphones,
        Preset::Voice,
        Preset::Clean,
        Preset::Flat,
    ];

    #[must_use]
    pub(crate) fn rack(self) -> Vec<Stage> {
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
pub(crate) struct UnknownPreset(String);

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
