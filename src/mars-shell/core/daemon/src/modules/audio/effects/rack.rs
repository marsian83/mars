use serde::{Deserialize, Serialize};

mod edit;
mod preset;
mod ranges;
mod stages;

pub(super) use edit::{EditError, insert, remove, reorder, set};
pub(super) use preset::Preset;
pub(super) use ranges::ranges;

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

#[cfg(test)]
mod tests;
