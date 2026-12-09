use serde_json::{Map, Value, json};

use super::Effect;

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
pub(crate) fn ranges() -> Value {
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

pub(super) fn clamp_numbers(kind: &str, value: &mut Value) {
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
    pub(super) fn keep_crossovers_apart(&mut self) {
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
