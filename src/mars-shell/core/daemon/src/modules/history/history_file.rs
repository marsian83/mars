use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub(super) const FILE_NAME: &str = "history.json";

#[derive(Debug, Default)]
pub(super) struct HistoryFile {
    pub(super) updated: Option<i64>,
    pub(super) points: Vec<Point>,
    pub(super) undoing: Option<Undoing>,
}

#[derive(Deserialize)]
struct WrittenHistory {
    #[serde(default)]
    updated: Value,
    #[serde(default)]
    points: Vec<Value>,
    #[serde(default)]
    undoing: Value,
}

#[derive(Debug, Deserialize)]
pub(super) struct Point {
    pub(super) n: u64,
    pub(super) when: i64,
    pub(super) kind: PointKind,
    #[serde(default)]
    pub(super) changes: Vec<String>,
    #[serde(default)]
    pub(super) kernel: Option<String>,
    #[serde(default)]
    pub(super) to: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum PointKind {
    Update,
    Install,
    Remove,
    Undid,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub(super) struct Undoing {
    pub(super) n: u64,
    pub(super) before: u64,
}

impl HistoryFile {
    #[must_use]
    pub(super) fn read(boot_state: &Path) -> HistoryFile {
        let path = boot_state.join(FILE_NAME);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) => {
                if error.kind() != ErrorKind::NotFound {
                    log::info!("history: {}: {error}", path.display());
                }
                return HistoryFile::default();
            }
        };
        HistoryFile::parse(&text).unwrap_or_else(|error| {
            log::warn!("history: {} isn't a history: {error}", path.display());
            HistoryFile::default()
        })
    }

    pub(super) fn parse(text: &str) -> serde_json::Result<HistoryFile> {
        let written: WrittenHistory = serde_json::from_str(text)?;
        let points = written
            .points
            .into_iter()
            .filter_map(readable_point)
            .collect();
        Ok(HistoryFile {
            updated: written.updated.as_i64(),
            points,
            undoing: serde_json::from_value(written.undoing).ok(),
        })
    }
}

fn readable_point(written: Value) -> Option<Point> {
    match serde_json::from_value(written) {
        Ok(point) => Some(point),
        Err(error) => {
            log::warn!("history: skipped a point that isn't one: {error}");
            None
        }
    }
}
