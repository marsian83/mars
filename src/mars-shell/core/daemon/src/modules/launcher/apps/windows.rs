use serde_json::Value;

use super::super::text::Text;

const FOCUS_HISTORY_UNKNOWN: i64 = 99;

#[must_use]
pub(crate) fn windows_of(clients: &Value) -> Vec<Value> {
    let mut list: Vec<Value> = clients
        .as_array()
        .into_iter()
        .flatten()
        .filter(|c| c.get("mapped").and_then(Value::as_bool).unwrap_or(true))
        .filter(|c| {
            c.get("title")
                .and_then(Value::as_str)
                .is_some_and(|t| !t.is_empty())
        })
        .cloned()
        .collect();
    list.sort_by_key(|c| {
        c.get("focusHistoryID")
            .and_then(Value::as_i64)
            .unwrap_or(FOCUS_HISTORY_UNKNOWN)
    });
    list
}

pub(super) struct Window {
    pub(super) address: String,
    pub(super) pid: Option<u32>,
    pub(super) title: String,
    pub(super) workspace: String,
    pub(super) app: Option<usize>,
    pub(super) name: String,
    pub(super) fields: Vec<(Text, f64)>,
}
