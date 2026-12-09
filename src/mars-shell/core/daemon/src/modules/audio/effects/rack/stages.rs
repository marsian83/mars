use serde_json::Value;

use super::{Band, BandDynamics, BandShape, Dynamics, Effect, Stage};

#[must_use]
pub(super) fn starting_stage(kind: &str) -> Option<Value> {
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

pub(super) fn bell(freq: f64, gain: f64, q: f64) -> Band {
    band(BandShape::Bell, freq, gain, q)
}

pub(super) fn band(shape: BandShape, freq: f64, gain: f64, q: f64) -> Band {
    Band {
        shape,
        freq,
        gain,
        q,
    }
}

pub(super) fn band_dynamics(
    on: bool,
    threshold: f64,
    ratio: f64,
    attack: f64,
    release: f64,
) -> BandDynamics {
    BandDynamics {
        on,
        threshold,
        ratio,
        attack,
        release,
        makeup: 0.0,
    }
}

pub(super) fn on(effect: Effect) -> Stage {
    Stage { on: true, effect }
}

pub(super) fn voice_gate() -> Effect {
    Effect::Gate {
        threshold: -55.0,
        attack: 2.0,
        hold: 100.0,
        release: 150.0,
        range: -30.0,
    }
}
