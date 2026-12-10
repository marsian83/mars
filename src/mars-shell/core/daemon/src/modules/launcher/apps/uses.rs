use std::cmp::Ordering;
use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::PoisonError;
use std::time::Duration;

use serde_json::Value;
use serde_json::json;

use crate::util::atomic_file::Link;
use crate::util::atomic_file::write_atomically;

const USE_HALF_LIFE: Duration = Duration::from_hours(72);

const STAMPS_KEPT_PER_APP: usize = 20;

static RECORDING: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, Default)]
pub(crate) struct Uses {
    stamps_by_key: Vec<(String, Vec<f64>)>,
}

impl Uses {
    #[must_use]
    pub(crate) fn load(path: &Path) -> Uses {
        Uses {
            stamps_by_key: read_stamps(path).unwrap_or_default(),
        }
    }

    pub(super) fn score(&self, key: &str, now: f64) -> f64 {
        self.stamps_by_key
            .iter()
            .find(|(k, _)| k == key)
            .map_or(0.0, |(_, stamps)| frecency(stamps, now))
    }

    pub(super) fn most_used(&self, count: usize, now: f64) -> Vec<String> {
        let mut ranked: Vec<(f64, &str)> = self
            .stamps_by_key
            .iter()
            .map(|(key, stamps)| (frecency(stamps, now), key.as_str()))
            .collect();
        ranked.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(Ordering::Equal));
        ranked
            .into_iter()
            .take(count)
            .map(|(_, key)| key.to_string())
            .collect()
    }
}

fn read_stamps(path: &Path) -> Option<Vec<(String, Vec<f64>)>> {
    let file: Value = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
    let uses = file.get("uses")?.as_object()?;
    let mut stamps_by_key = Vec::new();
    for (key, list) in uses {
        let Some(list) = list.as_array() else {
            continue;
        };
        let stamps: Vec<f64> = list.iter().map(py_float).collect::<Option<_>>()?;
        let start = stamps.len().saturating_sub(STAMPS_KEPT_PER_APP);
        stamps_by_key.push((key.clone(), stamps[start..].to_vec()));
    }
    Some(stamps_by_key)
}

#[must_use]
pub(crate) fn uses_file(state_home: &Path) -> PathBuf {
    state_home.join("mars/launcher.json")
}

pub(crate) fn record_use(file: &Path, app_id: &str, now: f64) -> io::Result<()> {
    let _one_at_a_time = RECORDING.lock().unwrap_or_else(PoisonError::into_inner);
    let mut stamps_by_key = read_stamps(file).unwrap_or_default();
    match stamps_by_key.iter_mut().find(|(key, _)| key == app_id) {
        Some((_, stamps)) => stamps.push(now),
        None => stamps_by_key.push((app_id.to_string(), vec![now])),
    }
    let uses: serde_json::Map<String, Value> = stamps_by_key
        .into_iter()
        .map(|(key, stamps)| {
            let start = stamps.len().saturating_sub(STAMPS_KEPT_PER_APP);
            (key, json!(stamps[start..]))
        })
        .collect();
    let text = json!({"uses": uses}).to_string();
    write_atomically(file, text.as_bytes(), Link::Replace)
}

fn py_float(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64(),
        Value::Bool(b) => Some(f64::from(u8::from(*b))),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn frecency(stamps: &[f64], now: f64) -> f64 {
    let half_life = USE_HALF_LIFE.as_secs_f64();
    stamps
        .iter()
        .map(|stamp| 0.5f64.powf((now - stamp) / half_life))
        .sum()
}

#[cfg(test)]
mod tests;
