use serde_json::{Map, Value};

use super::super::look::{self, int};

pub(super) fn asks(selectable: i64, options: usize) -> String {
    let options = i64::try_from(options).unwrap_or(i64::MAX);
    if selectable == 1 {
        "Choose one".into()
    } else if selectable <= 0 || selectable >= options {
        "Choose one or more".into()
    } else {
        format!("Choose up to {selectable}")
    }
}

pub(super) fn total(m: &Map<String, Value>) -> String {
    let votes: i64 = m
        .get("votes")
        .and_then(Value::as_array)
        .map_or(0, |votes| votes.iter().map(|v| int(Some(v))).sum());
    match votes {
        0 => "No votes yet".into(),
        1 => "1 vote".into(),
        n => format!("{n} votes"),
    }
}

pub(super) fn voter_faces(m: &Map<String, Value>) -> Vec<Value> {
    m.get("voters")
        .and_then(Value::as_array)
        .map(|options| {
            options
                .iter()
                .map(|voters| look::faces(Some(voters)).into())
                .collect()
        })
        .unwrap_or_default()
}
